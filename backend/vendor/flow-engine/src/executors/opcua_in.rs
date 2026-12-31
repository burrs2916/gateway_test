//! 南向采集：OPC UA 订阅执行器（能力编号 59，`idaq-opc-ua-in`）。
//!
//! 语义（对齐能力目录 `idaq-opc-ua-in`，入 0 出 1）：
//! - 源节点：engine 按 `publishingMs` 起 IO 循环；本执行器把「订阅到的变化」逐条吐出；
//! - **一条消息一个节点值**：`{payload: {nodeId, value, statusCode, sourceTimestamp}, ts, endpoint}`；
//! - 收件箱空 → `Ok(Null)`（引擎对 Null 不路由、不改状态：订阅节点"静默在线"，不闪绿）；
//! - 会话建立/重新订阅失败 → `Err`（红点 + 进 catch，engine 退避；环境恢复后同一部署自动连回）。
//!
//! 为什么自研 UA 二进制客户端（不引 `opcua` crate）：该 crate 依赖 `openssl`/`openssl-sys`，
//! 给这个网关工程引入原生 TLS 依赖不可接受（集成环境不一定有 OpenSSL 头/库），而本节点
//! 只需要 `SecurityPolicy#None` 这一条最小充分路径。实现范围与边界**如实标注**：
//! - 支持：`opc.tcp` 明文通道、`SecurityMode None`、匿名 / 用户名口令两种身份、
//!   订阅 + 监控项（MonitoringMode=Reporting，queueSize=1 取最新值）、Pub 循环；
//! - **不支持**（明确报错，不假装成功）：签名/加密策略（Basic128Rsa15、Basic256 等）、
//!   证书校验、写节点、方法调用、历史读取；
//! - 只解码常用内置类型（布尔/整型/浮点/字符串/时间/NodeId/字节串/状态码/变体数组），
//!   遇到未覆盖的类型如实报「不支持的变体类型」，绝不猜值。
//!
//! 四层拆分（为了能真的验证）：
//! 1. **编解码层**（`Enc` / `Dec` / `Variant`）：纯函数，按 UA Part 6 二进制编码逐字段实现；
//! 2. **报文层**（`frame` / `read_message`）：UA-TCP 分块（chunk）拼装，处理 ERR 中止块；
//! 3. **会话层**（`UaSession`）：HEL→ACK、OPN→TOKEN、CreateSession→AuthToken、
//!    ActivateSession、CreateSubscription、CreateMonitoredItems、Publish 循环；
//! 4. **执行体**（`OpcUaInExec`）：配置解析、会话/收件箱单例、失败文案。
//!
//! 单测用「本地 TCP 假服务端」跑完整握手 + Pub 往返（请求按 UA 帧格式逐字段回读校验），
//! 另用**手写字节**验证通知解码——两者合起来覆盖会话序列与取值路径；真机验证边界见交付说明。

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::task::JoinHandle;

use crate::error::{FlowError, FlowResult};
use crate::graph::{NodeKind, RuntimeNode};
use crate::registry::{NodeExecutor, TransformOut};

/// 最小轮询间隔：订阅节点也要有下限，防误配把 Pub 循环打爆。
pub const MIN_PERIOD_MS: u64 = 100;
pub const DEFAULT_TIMEOUT_MS: u64 = 10_000;

// ═══════════════════════ 1. UA 二进制编解码 ═══════════════════════

mod ua {
    use super::*;

    pub const DEFAULT_PUBLISHING_MS: u64 = 500;
    pub const DEFAULT_SAMPLING_MS: u64 = 500;

    /// `SecurityPolicy#None`（明文通道）。
    pub const SECURITY_POLICY_NONE: &str = "http://opcfoundation.org/UA/SecurityPolicy#None";

    // 服务/结构体的默认二进制 NodeId（UA Part 6 NodeIds.csv 标准值）。
    pub const ID_OPEN_SECURE_CHANNEL_REQUEST: u32 = 446;
    pub const ID_OPEN_SECURE_CHANNEL_RESPONSE: u32 = 449;
    pub const ID_CREATE_SESSION_REQUEST: u32 = 461;
    pub const ID_CREATE_SESSION_RESPONSE: u32 = 464;
    pub const ID_ACTIVATE_SESSION_REQUEST: u32 = 467;
    pub const ID_ACTIVATE_SESSION_RESPONSE: u32 = 470;
    pub const ID_CREATE_SUBSCRIPTION_REQUEST: u32 = 787;
    pub const ID_CREATE_SUBSCRIPTION_RESPONSE: u32 = 790;
    pub const ID_CREATE_MONITORED_ITEMS_REQUEST: u32 = 751;
    pub const ID_CREATE_MONITORED_ITEMS_RESPONSE: u32 = 754;
    pub const ID_PUBLISH_REQUEST: u32 = 826;
    pub const ID_PUBLISH_RESPONSE: u32 = 829;
    pub const ID_SERVICE_FAULT: u32 = 397;
    pub const ID_DATA_CHANGE_NOTIFICATION: u32 = 8118;
    pub const ID_ANONYMOUS_IDENTITY_TOKEN: u32 = 321;
    pub const ID_USERNAME_IDENTITY_TOKEN: u32 = 324;

    // 属性与模式常量
    pub const ATTRIBUTE_ID_VALUE: u32 = 13;
    pub const MONITORING_MODE_REPORTING: i32 = 2;
    pub const SECURITY_MODE_NONE: i32 = 1;
    pub const REQUEST_TYPE_ISSUE: i32 = 0;
    /// DateTime(1601-01-01) 到 Unix 纪元的毫秒差。
    const FILETIME_UNIX_EPOCH_MS: i64 = 11_644_473_600_000;

    // ─────────── 节点标识 ───────────

    /// 节点标识：文本形态 `i=85` / `ns=2;i=85` / `ns=2;s=Temperature`。
    #[derive(Debug, Clone, PartialEq)]
    pub enum NodeId {
        Numeric { ns: u16, id: u32 },
        Str { ns: u16, id: String },
        Null,
    }

    impl NodeId {
        /// 文本 → NodeId。数字/字符串两种写法，其余（guid/opaque）明确不支持。
        pub fn parse(text: &str) -> FlowResult<NodeId> {
            let text = text.trim();
            if text.is_empty() {
                return Err(FlowError::Config("OPC UA nodeId 为空".into()));
            }
            let mut ns: u16 = 0;
            let mut body = text;
            if let Some(rest) = text.strip_prefix("ns=") {
                let (ns_part, tail) = rest.split_once(';').ok_or_else(|| {
                    FlowError::Config(format!("OPC UA nodeId 缺少分号：{text}（应形如 ns=2;i=85）"))
                })?;
                ns = ns_part.parse::<u16>().map_err(|_| {
                    FlowError::Config(format!("OPC UA nodeId 命名空间非法：{text}"))
                })?;
                body = tail;
            }
            if let Some(num) = body.strip_prefix("i=") {
                let id = num
                    .parse::<u32>()
                    .map_err(|_| FlowError::Config(format!("OPC UA nodeId 标识非法：{text}")))?;
                return Ok(NodeId::Numeric { ns, id });
            }
            if let Some(name) = body.strip_prefix("s=") {
                if name.is_empty() {
                    return Err(FlowError::Config(format!(
                        "OPC UA nodeId 字符串标识为空：{text}"
                    )));
                }
                return Ok(NodeId::Str {
                    ns,
                    id: name.to_string(),
                });
            }
            if body.starts_with("g=") || body.starts_with("b=") {
                return Err(FlowError::Config(format!(
                    "OPC UA nodeId 暂不支持 guid/opaque 写法：{text}（请用 i= 或 s=）"
                )));
            }
            Err(FlowError::Config(format!(
                "OPC UA nodeId 无法识别：{text}（应形如 ns=2;i=85 或 ns=2;s=Name）"
            )))
        }

        /// 规范化文本（回显到输出消息里，便于与大屏/下游对齐）。
        pub fn text(&self) -> String {
            match self {
                NodeId::Numeric { ns, id } => {
                    if *ns == 0 {
                        format!("i={id}")
                    } else {
                        format!("ns={ns};i={id}")
                    }
                }
                NodeId::Str { ns, id } => {
                    if *ns == 0 {
                        format!("s={id}")
                    } else {
                        format!("ns={ns};s={id}")
                    }
                }
                NodeId::Null => "i=0".to_string(),
            }
        }

        /// 二进制编码（含编码字节）；尽量用紧凑形式，减少字节。
        pub fn encode(&self, e: &mut Enc) {
            match self {
                NodeId::Null => {
                    e.u8(0x00); // TwoByte
                    e.u8(0);
                    e.u8(0);
                }
                NodeId::Numeric { ns, id } if *ns == 0 && *id <= 255 => {
                    e.u8(0x00); // TwoByte：encoding + identifier + namespace
                    e.u8(*id as u8);
                    e.u8(*ns as u8);
                }
                NodeId::Numeric { ns, id } if *ns <= 255 && *id <= 65535 => {
                    e.u8(0x01); // FourByte
                    e.u8(*ns as u8);
                    e.u16(*id as u16);
                }
                NodeId::Numeric { ns, id } => {
                    e.u8(0x02); // Numeric
                    e.u16(*ns);
                    e.u32(*id);
                }
                NodeId::Str { ns, id } => {
                    e.u8(0x03); // String
                    e.u16(*ns);
                    e.string(id);
                }
            }
        }

        pub fn decode(d: &mut Dec) -> FlowResult<NodeId> {
            let encoding = d.u8()?;
            match encoding {
                0x00 => {
                    // TwoByte：identifier(u8) 在前、namespace(u8) 在后；0/0 即 null NodeId
                    let id = d.u8()? as u32;
                    let ns = d.u8()? as u16;
                    if id == 0 && ns == 0 {
                        return Ok(NodeId::Null);
                    }
                    Ok(NodeId::Numeric { ns, id })
                }
                0x01 => {
                    let ns = d.u8()? as u16;
                    let id = d.u16()? as u32;
                    Ok(NodeId::Numeric { ns, id })
                }
                0x02 => {
                    let ns = d.u16()?;
                    let id = d.u32()?;
                    Ok(NodeId::Numeric { ns, id })
                }
                0x03 => {
                    let ns = d.u16()?;
                    let id = d.string()?;
                    Ok(NodeId::Str { ns, id })
                }
                0x04 | 0x05 => Err(FlowError::Runtime(format!(
                    "OPC UA 返回了不支持的 NodeId 编码 0x{encoding:02X}（guid/opaque 未实现）"
                ))),
                other => Err(FlowError::Runtime(format!(
                    "OPC UA NodeId 编码非法：0x{other:02X}"
                ))),
            }
        }
    }

    // ─────────── 编码器 ───────────

    /// UA 二进制编码缓冲（**小端**——UA Part 6 全部整数为小端）。
    pub struct Enc {
        pub buf: Vec<u8>,
    }

    impl Enc {
        pub fn new() -> Self {
            Self { buf: Vec::with_capacity(64) }
        }
        pub fn u8(&mut self, v: u8) {
            self.buf.push(v);
        }
        pub fn i8(&mut self, v: i8) {
            self.buf.push(v as u8);
        }
        pub fn bool(&mut self, v: bool) {
            self.buf.push(if v { 1 } else { 0 });
        }
        pub fn u16(&mut self, v: u16) {
            self.buf.extend_from_slice(&v.to_le_bytes());
        }
        pub fn u32(&mut self, v: u32) {
            self.buf.extend_from_slice(&v.to_le_bytes());
        }
        pub fn i32(&mut self, v: i32) {
            self.buf.extend_from_slice(&v.to_le_bytes());
        }
        pub fn i64(&mut self, v: i64) {
            self.buf.extend_from_slice(&v.to_le_bytes());
        }
        pub fn f64(&mut self, v: f64) {
            self.buf.extend_from_slice(&v.to_le_bytes());
        }
        /// UA String：int32 长度 + UTF-8；null 用 -1。
        pub fn string(&mut self, s: &str) {
            self.i32(s.len() as i32);
            self.buf.extend_from_slice(s.as_bytes());
        }
        pub fn null_string(&mut self) {
            self.i32(-1);
        }
        /// UA ByteString：int32 长度 + 原始字节。
        pub fn bytes(&mut self, b: &[u8]) {
            self.i32(b.len() as i32);
            self.buf.extend_from_slice(b);
        }
        pub fn null_bytes(&mut self) {
            self.i32(-1);
        }
        pub fn array_len(&mut self, n: usize) {
            self.i32(n as i32);
        }
        /// LocalizedText（两个字段都不存在 → 编码掩码 0）。
        pub fn localized_text_none(&mut self) {
            self.u8(0);
        }
        /// 空 QualifiedName：namespaceIndex=0、name=null。
        pub fn qualified_name_null(&mut self) {
            self.u16(0);
            self.null_string();
        }
        /// 空 ExtensionObject：NodeId(null) + 编码字节 0（无正文）。
        pub fn ext_obj_null(&mut self) {
            NodeId::Null.encode(self);
            self.u8(0);
        }
        /// 空 SignatureData：algorithm=null、signature=空字节串。
        pub fn signature_null(&mut self) {
            self.null_string();
            self.bytes(&[]);
        }
        /// RequestHeader。`auth` 为空 → 认证令牌用 NodeId(null)。
        pub fn request_header(&mut self, auth: Option<&NodeId>, request_id: u32) {
            match auth {
                Some(id) => id.encode(self),
                None => NodeId::Null.encode(self),
            }
            self.i64(0); // timestamp：0 = 未提供
            self.u32(request_id); // requestHandle
            self.u32(0); // returnDiagnostics：不诊断
            self.null_string(); // auditEntryId
            self.u32(10_000); // timeoutHint
            self.ext_obj_null(); // additionalHeader
        }
    }

    impl Default for Enc {
        fn default() -> Self {
            Self::new()
        }
    }

    // ─────────── 解码器 ───────────

    /// 小端游标读取器；越界一律报「报文被截断」（不静默取 0）。
    pub struct Dec<'a> {
        buf: &'a [u8],
        pos: usize,
    }

    impl<'a> Dec<'a> {
        pub fn new(buf: &'a [u8]) -> Self {
            Self { buf, pos: 0 }
        }
        pub fn pos(&self) -> usize {
            self.pos
        }
        pub fn remaining(&self) -> usize {
            self.buf.len().saturating_sub(self.pos)
        }
        fn take(&mut self, n: usize) -> FlowResult<&'a [u8]> {
            if self.remaining() < n {
                return Err(FlowError::Runtime(format!(
                    "OPC UA 报文被截断：还需 {n} 字节，实剩 {}",
                    self.remaining()
                )));
            }
            let out = &self.buf[self.pos..self.pos + n];
            self.pos += n;
            Ok(out)
        }
        pub fn u8(&mut self) -> FlowResult<u8> {
            Ok(self.take(1)?[0])
        }
        pub fn i8(&mut self) -> FlowResult<i8> {
            Ok(self.take(1)?[0] as i8)
        }
        pub fn bool(&mut self) -> FlowResult<bool> {
            Ok(self.take(1)?[0] != 0)
        }
        pub fn u16(&mut self) -> FlowResult<u16> {
            let b = self.take(2)?;
            Ok(u16::from_le_bytes([b[0], b[1]]))
        }
        pub fn u32(&mut self) -> FlowResult<u32> {
            let b = self.take(4)?;
            Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        }
        pub fn i32(&mut self) -> FlowResult<i32> {
            Ok(self.u32()? as i32)
        }
        pub fn u64(&mut self) -> FlowResult<u64> {
            let b = self.take(8)?;
            Ok(u64::from_le_bytes([
                b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
            ]))
        }
        pub fn i64(&mut self) -> FlowResult<i64> {
            Ok(self.u64()? as i64)
        }
        pub fn f32(&mut self) -> FlowResult<f32> {
            let b = self.take(4)?;
            Ok(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        }
        pub fn f64(&mut self) -> FlowResult<f64> {
            Ok(f64::from_bits(self.u64()?))
        }
        pub fn string(&mut self) -> FlowResult<String> {
            let len = self.i32()?;
            if len < 0 {
                return Ok(String::new());
            }
            let b = self.take(len as usize)?;
            Ok(String::from_utf8_lossy(b).to_string())
        }
        pub fn nullable_string(&mut self) -> FlowResult<Option<String>> {
            let len = self.i32()?;
            if len < 0 {
                return Ok(None);
            }
            let b = self.take(len as usize)?;
            Ok(Some(String::from_utf8_lossy(b).to_string()))
        }
        pub fn bytes(&mut self) -> FlowResult<Vec<u8>> {
            let len = self.i32()?;
            if len < 0 {
                return Ok(Vec::new());
            }
            Ok(self.take(len as usize)?.to_vec())
        }
        /// 数组长度：null(-1) 折成 0。
        pub fn array_len(&mut self) -> FlowResult<usize> {
            let n = self.i32()?;
            Ok(if n < 0 { 0 } else { n as usize })
        }
        pub fn skip(&mut self, n: usize) -> FlowResult<()> {
            self.take(n)?;
            Ok(())
        }
        /// LocalizedText：按掩码读可选字段，只取 Text。
        pub fn localized_text(&mut self) -> FlowResult<Option<String>> {
            let mask = self.u8()?;
            let _locale = if mask & 0x01 != 0 {
                Some(self.string()?)
            } else {
                None
            };
            let text = if mask & 0x02 != 0 {
                Some(self.string()?)
            } else {
                None
            };
            Ok(text)
        }
        /// QualifiedName：namespaceIndex + name。
        pub fn qualified_name(&mut self) -> FlowResult<(u16, Option<String>)> {
            let ns = self.u16()?;
            let name = self.nullable_string()?;
            Ok((ns, name))
        }
        /// DiagnosticInfo：按掩码递归读（只跳过，不落库）。
        pub fn diagnostic_info(&mut self) -> FlowResult<()> {
            let mask = self.u8()?;
            if mask & 0x01 != 0 {
                let _ = self.i32()?;
            }
            if mask & 0x02 != 0 {
                let _ = self.i32()?;
            }
            if mask & 0x04 != 0 {
                let _ = self.i32()?;
            }
            if mask & 0x08 != 0 {
                let _ = self.i32()?;
            }
            if mask & 0x10 != 0 {
                let _ = self.string()?;
            }
            if mask & 0x20 != 0 {
                let _ = self.u32()?;
            }
            if mask & 0x40 != 0 {
                self.diagnostic_info()?;
            }
            Ok(())
        }
        /// ExtensionObject：NodeId + 编码字节（0=无正文，1=二进制正文，2=XML）。
        /// 返回 (TypeId, Option<正文字节>)；正文按 int32 长度切片。
        pub fn extension_object(&mut self) -> FlowResult<(NodeId, Option<&'a [u8]>)> {
            let type_id = NodeId::decode(self)?;
            let encoding = self.u8()?;
            match encoding {
                0 => Ok((type_id, None)),
                1 | 2 => {
                    let len = self.i32()?;
                    if len < 0 {
                        return Ok((type_id, None));
                    }
                    let body = self.take(len as usize)?;
                    Ok((type_id, Some(body)))
                }
                other => Err(FlowError::Runtime(format!(
                    "OPC UA ExtensionObject 编码非法：0x{other:02X}"
                ))),
            }
        }
        /// ResponseHeader：Time / Handle / ServiceResult / Diagnostics / StringTable / AdditionalHeader。
        /// 返回 serviceResult，供调用方判断服务端是否拒绝。
        pub fn response_header(&mut self) -> FlowResult<u32> {
            let _timestamp = self.i64()?;
            let _handle = self.u32()?;
            let status = self.u32()?;
            self.diagnostic_info()?;
            let table_n = self.array_len()?;
            for _ in 0..table_n {
                let _ = self.string()?;
            }
            let (_id, _body) = self.extension_object()?;
            Ok(status)
        }
        /// DateTime（100ns ticks since 1601）→ Unix 毫秒。
        pub fn date_time_ms(&mut self) -> FlowResult<i64> {
            let ticks = self.i64()?;
            Ok(ticks / 10_000 - FILETIME_UNIX_EPOCH_MS)
        }
        /// Guid → 标准文本形态。
        pub fn guid(&mut self) -> FlowResult<String> {
            let b = self.take(16)?;
            Ok(format!(
                "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
                u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                u16::from_le_bytes([b[4], b[5]]),
                u16::from_le_bytes([b[6], b[7]]),
                b[8],
                b[9],
                b[10],
                b[11],
                b[12],
                b[13],
                b[14],
                b[15]
            ))
        }

        /// Variant：编码掩码低 6 位 = 内置类型，0x80 = 数组。
        pub fn variant(&mut self) -> FlowResult<Value> {
            let mask = self.u8()?;
            let type_id = mask & 0x3F;
            let is_array = mask & 0x80 != 0;
            if is_array {
                let n = self.array_len()?;
                let mut items = Vec::with_capacity(n);
                for _ in 0..n {
                    items.push(self.scalar(type_id)?);
                }
                return Ok(Value::Array(items));
            }
            self.scalar(type_id)
        }

        fn scalar(&mut self, type_id: u8) -> FlowResult<Value> {
            match type_id {
                0 => Ok(Value::Null),                       // Null
                1 => Ok(json!(self.bool()?)),               // Boolean
                2 => Ok(json!(self.i8()?)),                 // SByte
                3 => Ok(json!(self.u8()?)),                 // Byte
                4 => Ok(json!(self.i32()? as i16)),         // Int16（按 2 字节读）
                5 => Ok(json!(self.u16()?)),                // UInt16
                6 => Ok(json!(self.i32()?)),                // Int32
                7 => Ok(json!(self.u32()?)),                // UInt32
                8 => Ok(json!(self.i64()?)),                // Int64
                9 => Ok(json!(self.u64()?)),                // UInt64
                10 => Ok(json!(self.f32()? as f64)),        // Float
                11 => Ok(json!(self.f64()?)),               // Double
                12 => Ok(json!(self.string()?)),            // String
                13 => Ok(json!(self.date_time_ms()?)),      // DateTime → Unix ms
                14 => Ok(json!(self.guid()?)),              // Guid
                15 => {
                    let raw = self.bytes()?;                // ByteString → 十六进制文本
                    Ok(json!(raw.iter().map(|b| format!("{b:02x}")).collect::<String>()))
                }
                17 => Ok(json!(NodeId::decode(self)?.text())), // NodeId
                19 => Ok(json!(self.u32()?)),               // StatusCode
                20 => {
                    let (ns, name) = self.qualified_name()?; // QualifiedName
                    Ok(json!(format!("{}:{}", ns, name.unwrap_or_default())))
                }
                21 => {
                    let text = self.localized_text()?;      // LocalizedText
                    Ok(json!(text.unwrap_or_default()))
                }
                other => Err(FlowError::Runtime(format!(
                    "OPC UA 返回了不支持的变体类型 {other}（仅支持布尔/整型/浮点/字符串/时间/NodeId/字节串/状态码）"
                ))),
            }
        }

        /// DataValue：编码掩码决定后面跟哪些字段（值/状态码/两个时间戳/两个精度）。
        pub fn data_value(&mut self) -> FlowResult<DataValue> {
            let mask = self.u8()?;
            let value = if mask & 0x01 != 0 {
                Some(self.variant()?)
            } else {
                None
            };
            let status = if mask & 0x02 != 0 {
                Some(self.u32()?)
            } else {
                None
            };
            let source_ts = if mask & 0x04 != 0 {
                Some(self.date_time_ms()?)
            } else {
                None
            };
            let server_ts = if mask & 0x08 != 0 {
                Some(self.date_time_ms()?)
            } else {
                None
            };
            if mask & 0x10 != 0 {
                let _ = self.u16()?;
            }
            if mask & 0x20 != 0 {
                let _ = self.u16()?;
            }
            Ok(DataValue {
                value,
                status,
                source_ts,
                server_ts,
            })
        }
    }

    /// 一个数据值（通知里的一项）。
    #[derive(Debug, Clone, PartialEq)]
    pub struct DataValue {
        pub value: Option<Value>,
        pub status: Option<u32>,
        pub source_ts: Option<i64>,
        pub server_ts: Option<i64>,
    }

    /// 状态码文本：只对确定已知的给名字，其余一律如实打码值（不编造）。
    pub fn status_text(code: u32) -> String {
        match code {
            0x0000_0000 => "Good".to_string(),
            0x8000_0000 => "BadUnexpectedError".to_string(),
            0x8034_0000 => "BadMethodInvalid".to_string(),
            0x800B_0000 => "BadSecurityChecksFailed".to_string(),
            0x801F_0000 => "BadSessionIdInvalid".to_string(),
            0x8020_0000 => "BadSessionClosed".to_string(),
            0x8022_0000 => "BadSessionNotActivated".to_string(),
            0x803D_0000 => "BadTooManyOperations".to_string(),
            0x8074_0000 => "BadNodeIdUnknown".to_string(),
            0x8083_0000 => "BadUserAccessDenied".to_string(),
            other => {
                if other & 0x8000_0000 != 0 {
                    format!("Bad(0x{other:08X})")
                } else if other & 0x4000_0000 != 0 {
                    format!("Uncertain(0x{other:08X})")
                } else {
                    format!("0x{other:08X}")
                }
            }
        }
    }

    // ─────────── 报文层 ───────────

    /// 组一帧 UA-TCP：3 字节类型 + 1 字节分块标志 + 4 字节长度（含 8 字节头）。
    /// 除最后一块用 `F`，其余用 `C`（本实现请求体都短，一律单块 `F`）。
    pub fn frame(msg_type: &str, body: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(body.len() + 8);
        let bytes = msg_type.as_bytes();
        debug_assert_eq!(bytes.len(), 3);
        out.extend_from_slice(bytes);
        out.push(b'F');
        out.extend_from_slice(&((body.len() + 8) as u32).to_le_bytes());
        out.extend_from_slice(body);
        out
    }

    /// 收到的一条完整消息（多块已拼装）。
    pub struct Received {
        /// ACK / OPN / MSG
        pub kind: String,
        /// 服务端分配的通道 id（诊断用：通道重建后变化）
        #[allow(dead_code)]
        pub channel_id: u32,
        /// 服务端分配的安全令牌 id（诊断用）
        #[allow(dead_code)]
        pub token_id: u32,
        /// 去掉传输安全头之后的服务正文。
        pub body: Vec<u8>,
    }

    fn strip_transport_header(kind: &str, body: &[u8]) -> FlowResult<(u32, u32, Vec<u8>)> {
        let mut d = Dec::new(body);
        let channel_id = d.u32()?;
        match kind {
            "OPN" => {
                let _policy = d.string()?;
                let _sender = d.bytes()?;
                let _thumb = d.bytes()?;
                let _seq = d.u32()?;
                let _req = d.u32()?;
                let rest = body[d.pos()..].to_vec();
                Ok((channel_id, 0, rest))
            }
            "MSG" => {
                let token_id = d.u32()?;
                let _seq = d.u32()?;
                let _req = d.u32()?;
                let rest = body[d.pos()..].to_vec();
                Ok((channel_id, token_id, rest))
            }
            "ACK" => Ok((0, 0, body.to_vec())),
            other => Err(FlowError::Runtime(format!(
                "OPC UA 未预期的消息类型：{other}"
            ))),
        }
    }

    /// 读一条消息（按块拼装）。`ERR`/`ABORT` 块转成可读错误。
    /// 单条消息最多 64 块 / 16MB，防对端异常导致内存失控。
    pub async fn read_message(
        stream: &mut TcpStream,
        timeout: Duration,
    ) -> FlowResult<Received> {
        let mut kind = String::new();
        let mut channel_id = 0u32;
        let mut token_id = 0u32;
        let mut payload = Vec::new();
        for round in 0..64 {
            let mut head = [0u8; 8];
            tokio::time::timeout(timeout, stream.read_exact(&mut head))
                .await
                .map_err(|_| {
                    FlowError::Runtime(format!(
                        "OPC UA 等待应答超时（{}ms）",
                        timeout.as_millis()
                    ))
                })?
                .map_err(|e| FlowError::Runtime(format!("OPC UA 读取报文头失败：{e}")))?;
            let msg_type = String::from_utf8_lossy(&head[0..3]).to_string();
            let chunk_type = head[3] as char;
            let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
            if size < 8 || size as usize > 16 * 1024 * 1024 {
                return Err(FlowError::Runtime(format!(
                    "OPC UA 报文长度非法：{size}（类型 {msg_type}）"
                )));
            }
            let mut body = vec![0u8; size as usize - 8];
            tokio::time::timeout(timeout, stream.read_exact(&mut body))
                .await
                .map_err(|_| {
                    FlowError::Runtime(format!(
                        "OPC UA 报文体读取超时（{}ms）",
                        timeout.as_millis()
                    ))
                })?
                .map_err(|e| FlowError::Runtime(format!("OPC UA 报文体读取失败：{e}")))?;

            if msg_type == "ERR" {
                let mut d = Dec::new(&body);
                let code = d.u32()?;
                let reason = d.string()?;
                return Err(FlowError::Runtime(format!(
                    "OPC UA 服务端错误报文 0x{code:08X}：{reason}"
                )));
            }
            if chunk_type == 'A' {
                return Err(FlowError::Runtime(format!(
                    "OPC UA 对端中止报文（{msg_type}，第 {round} 块）"
                )));
            }
            if round == 0 {
                kind = msg_type.clone();
            } else if kind != msg_type {
                return Err(FlowError::Runtime(format!(
                    "OPC UA 分块类型不一致：{kind} / {msg_type}"
                )));
            }
            let (ch, tk, rest) = strip_transport_header(&msg_type, &body)?;
            channel_id = ch;
            token_id = tk;
            payload.extend_from_slice(&rest);
            if chunk_type == 'F' {
                return Ok(Received {
                    kind,
                    channel_id,
                    token_id,
                    body: payload,
                });
            }
        }
        Err(FlowError::Runtime(
            "OPC UA 报文分块过多（超过 64 块），放弃本次读取".into(),
        ))
    }

    // ─────────── 会话 ───────────

    /// 一条最小 UA 会话：明文通道 + 订阅 + 监控项。
    pub struct UaSession {
        stream: TcpStream,
        pub channel_id: u32,
        pub token_id: u32,
        seq: u32,
        request_id: u32,
        auth_token: NodeId,
        pub subscription_id: u32,
        pub endpoint: String,
        timeout: Duration,
    }

    impl UaSession {
        fn next_seq(&mut self) -> u32 {
            self.seq = self.seq.wrapping_add(1);
            self.seq
        }
        fn next_req(&mut self) -> u32 {
            self.request_id = self.request_id.wrapping_add(1);
            self.request_id
        }

        /// 建链：TCP → HEL/ACK → OPN/OPN(应答) → CreateSession → ActivateSession。
        pub async fn open(
            endpoint: &str,
            session_name: &str,
            auth: &AuthMode,
            timeout: Duration,
        ) -> FlowResult<Self> {
            let (host, port) = split_endpoint(endpoint)?;
            let addr = format!("{host}:{port}");
            let stream = tokio::time::timeout(timeout, TcpStream::connect(&addr))
                .await
                .map_err(|_| {
                    FlowError::Runtime(format!(
                        "OPC UA 连接超时 {addr}（{}ms）",
                        timeout.as_millis()
                    ))
                })?
                .map_err(|e| FlowError::Runtime(format!("OPC UA 连接失败 {addr}：{e}")))?;
            let _ = stream.set_nodelay(true);

            let mut session = Self {
                stream,
                channel_id: 0,
                token_id: 0,
                seq: 0,
                request_id: 0,
                auth_token: NodeId::Null,
                subscription_id: 0,
                endpoint: endpoint.to_string(),
                timeout,
            };
            session.hello(endpoint).await?;
            session.open_channel().await?;
            session.create_session(endpoint, session_name).await?;
            session.activate(auth).await?;
            Ok(session)
        }

        async fn write_frame(&mut self, bytes: &[u8]) -> FlowResult<()> {
            tokio::time::timeout(self.timeout, self.stream.write_all(bytes))
                .await
                .map_err(|_| {
                    FlowError::Runtime(format!(
                        "OPC UA 写入超时（{}ms，{}）",
                        self.timeout.as_millis(),
                        self.endpoint
                    ))
                })?
                .map_err(|e| {
                    FlowError::Runtime(format!("OPC UA 写入失败（{}）：{e}", self.endpoint))
                })
        }

        async fn hello(&mut self, endpoint: &str) -> FlowResult<()> {
            let mut e = Enc::new();
            e.u32(0); // protocolVersion
            e.u32(65_536); // receiveBufferSize
            e.u32(65_536); // sendBufferSize
            e.u32(0); // maxMessageSize：0 = 不限
            e.u32(0); // maxChunkCount：0 = 不限
            e.string(endpoint);
            self.write_frame(&frame("HEL", &e.buf)).await?;
            let msg = read_message(&mut self.stream, self.timeout).await?;
            if msg.kind != "ACK" {
                return Err(FlowError::Runtime(format!(
                    "OPC UA 握手未得到 ACK（收到 {}）",
                    msg.kind
                )));
            }
            Ok(())
        }

        async fn open_channel(&mut self) -> FlowResult<()> {
            let req_id = self.next_req();
            let seq = self.next_seq();
            let mut e = Enc::new();
            e.u32(0); // 首帧 secureChannelId 固定 0
            e.string(SECURITY_POLICY_NONE);
            e.null_bytes(); // senderCertificate
            e.null_bytes(); // receiverCertificateThumbprint
            e.u32(seq);
            e.u32(req_id);
            NodeId::Numeric {
                ns: 0,
                id: ID_OPEN_SECURE_CHANNEL_REQUEST,
            }
            .encode(&mut e);
            e.request_header(None, req_id);
            e.i32(REQUEST_TYPE_ISSUE);
            e.i32(SECURITY_MODE_NONE);
            e.u32(0); // clientProtocolVersion
            e.u32(3_600_000); // requestedLifetime
            self.write_frame(&frame("OPN", &e.buf)).await?;

            let msg = read_message(&mut self.stream, self.timeout).await?;
            if msg.kind != "OPN" {
                return Err(FlowError::Runtime(format!(
                    "OPC UA 打开通道未得到 OPN 应答（收到 {}）",
                    msg.kind
                )));
            }
            let mut d = Dec::new(&msg.body);
            let type_id = NodeId::decode(&mut d)?;
            expect_type_id(&type_id, ID_OPEN_SECURE_CHANNEL_RESPONSE, "OpenSecureChannel")?;
            let status = d.response_header()?;
            check_status(status, "打开安全通道")?;
            let _server_version = d.u32()?;
            let channel_id = d.u32()?;
            let token_id = d.u32()?;
            let _created = d.i64()?;
            let _lifetime = d.u32()?;
            self.channel_id = channel_id;
            self.token_id = token_id;
            Ok(())
        }

        /// 发一个服务请求，返回「ResponseHeader 之后」的正文。
        async fn service_call(
            &mut self,
            type_id: u32,
            body: &[u8],
            expected: u32,
            what: &str,
        ) -> FlowResult<Vec<u8>> {
            let seq = self.next_seq();
            let req_id = self.next_req();
            let mut e = Enc::new();
            e.u32(self.channel_id);
            e.u32(self.token_id);
            e.u32(seq);
            e.u32(req_id);
            NodeId::Numeric { ns: 0, id: type_id }.encode(&mut e);
            e.buf.extend_from_slice(body);
            self.write_frame(&frame("MSG", &e.buf)).await?;

            let msg = read_message(&mut self.stream, self.timeout).await?;
            if msg.kind != "MSG" {
                return Err(FlowError::Runtime(format!(
                    "OPC UA {what}未得到 MSG 应答（收到 {}）",
                    msg.kind
                )));
            }
            let mut d = Dec::new(&msg.body);
            let resp_id = NodeId::decode(&mut d)?;
            // ServiceFault：服务端拒绝，先把状态码翻出来再报错
            if let NodeId::Numeric { ns: 0, id } = resp_id {
                if id == ID_SERVICE_FAULT {
                    let status = d.response_header()?;
                    return Err(FlowError::Runtime(format!(
                        "OPC UA {what}被服务端拒绝：{}（0x{status:08X}）",
                        status_text(status)
                    )));
                }
            }
            expect_type_id(&resp_id, expected, what)?;
            let status = d.response_header()?;
            check_status(status, what)?;
            Ok(msg.body[d.pos()..].to_vec())
        }

        async fn create_session(&mut self, endpoint: &str, session_name: &str) -> FlowResult<()> {
            let req_id = self.request_id.wrapping_add(1);
            let mut e = Enc::new();
            e.request_header(None, req_id);
            // ApplicationDescription：客户端描述
            e.string("urn:idaq-craft:gateway"); // applicationUri
            e.string("urn:idaq-craft"); // productUri
            e.localized_text_none(); // applicationName
            e.i32(0); // applicationType = Client
            e.null_string(); // gatewayServerUri
            e.null_string(); // discoveryProfileUri
            e.array_len(0); // discoveryUrls
            e.null_string(); // serverUri
            e.string(endpoint); // endpointUrl
            e.string(session_name); // sessionName
            e.bytes(&[]); // clientNonce：None 策略可空
            e.null_bytes(); // clientCertificate
            e.f64(600_000.0); // requestedSessionTimeout
            e.u32(0); // maxResponseMessageSize
            let body = e.buf;
            let rest = self
                .service_call(
                    ID_CREATE_SESSION_REQUEST,
                    &body,
                    ID_CREATE_SESSION_RESPONSE,
                    "创建会话",
                )
                .await?;
            let mut d = Dec::new(&rest);
            let _session_id = NodeId::decode(&mut d)?;
            let token = NodeId::decode(&mut d)?;
            self.auth_token = token;
            Ok(())
        }

        async fn activate(&mut self, auth: &AuthMode) -> FlowResult<()> {
            let req_id = self.request_id.wrapping_add(1);
            let mut e = Enc::new();
            e.request_header(Some(&self.auth_token), req_id);
            e.signature_null(); // clientSignature（None 策略不签名）
            e.array_len(0); // clientSoftwareCertificates
            e.array_len(0); // localeIds
            // userIdentityToken：ExtensionObject
            match auth {
                AuthMode::Anonymous => {
                    NodeId::Numeric {
                        ns: 0,
                        id: ID_ANONYMOUS_IDENTITY_TOKEN,
                    }
                    .encode(&mut e);
                    let mut inner = Enc::new();
                    inner.string(""); // policyId
                    e.u8(1); // 二进制正文
                    e.array_len(inner.buf.len());
                    e.buf.extend_from_slice(&inner.buf);
                }
                AuthMode::UserName { user, password } => {
                    NodeId::Numeric {
                        ns: 0,
                        id: ID_USERNAME_IDENTITY_TOKEN,
                    }
                    .encode(&mut e);
                    let mut inner = Enc::new();
                    inner.string(""); // policyId（None 策略下服务端取默认）
                    inner.string(user);
                    inner.bytes(password.as_bytes()); // None 策略：明文口令
                    inner.null_string(); // encryptionAlgorithm
                    e.u8(1);
                    e.array_len(inner.buf.len());
                    e.buf.extend_from_slice(&inner.buf);
                }
            }
            e.signature_null(); // userTokenSignature
            let body = e.buf;
            self.service_call(
                ID_ACTIVATE_SESSION_REQUEST,
                &body,
                ID_ACTIVATE_SESSION_RESPONSE,
                "激活会话",
            )
            .await?;
            Ok(())
        }

        /// 建订阅（发布周期 = `publishing_ms`）。
        pub async fn create_subscription(&mut self, publishing_ms: u64) -> FlowResult<u32> {
            let req_id = self.request_id.wrapping_add(1);
            let mut e = Enc::new();
            e.request_header(Some(&self.auth_token), req_id);
            e.f64(publishing_ms as f64); // requestedPublishingInterval
            e.u32(10); // requestedLifetimeCount
            e.u32(3); // requestedMaxKeepAliveCount
            e.u32(0); // maxNotificationsPerPublish：0 = 不限
            e.bool(true); // publishingEnabled
            e.u8(0); // priority
            let rest = self
                .service_call(
                    ID_CREATE_SUBSCRIPTION_REQUEST,
                    &e.buf,
                    ID_CREATE_SUBSCRIPTION_RESPONSE,
                    "创建订阅",
                )
                .await?;
            let mut d = Dec::new(&rest);
            let subscription_id = d.u32()?;
            let _revised_publishing = d.f64()?;
            let _revised_lifetime = d.u32()?;
            let _revised_keepalive = d.u32()?;
            self.subscription_id = subscription_id;
            Ok(subscription_id)
        }

        /// 订阅监控项。`clientHandle` = 下标 + 1（1 起，避免 0 歧义）。
        pub async fn create_monitored_items(
            &mut self,
            node_ids: &[NodeId],
            sampling_ms: u64,
        ) -> FlowResult<()> {
            if node_ids.is_empty() {
                return Err(FlowError::Config("OPC UA nodeIds 为空".into()));
            }
            let req_id = self.request_id.wrapping_add(1);
            let mut e = Enc::new();
            e.request_header(Some(&self.auth_token), req_id);
            e.u32(self.subscription_id);
            e.array_len(node_ids.len());
            for (idx, node_id) in node_ids.iter().enumerate() {
                node_id.encode(&mut e); // itemToMonitor.nodeId
                e.u32(ATTRIBUTE_ID_VALUE); // attributeId = Value
                e.null_string(); // indexRange
                e.qualified_name_null(); // dataEncoding
                e.i32(MONITORING_MODE_REPORTING); // monitoringMode
                e.u32(idx as u32 + 1); // clientHandle
                e.f64(sampling_ms as f64); // samplingInterval
                e.ext_obj_null(); // filter（无死区过滤）
                e.u32(1); // queueSize：只要最新值
                e.bool(true); // discardOldest
            }
            let rest = self
                .service_call(
                    ID_CREATE_MONITORED_ITEMS_REQUEST,
                    &e.buf,
                    ID_CREATE_MONITORED_ITEMS_RESPONSE,
                    "创建监控项",
                )
                .await?;
            let mut d = Dec::new(&rest);
            let n = d.array_len()?;
            let mut failed = Vec::new();
            for idx in 0..n {
                let status = d.u32()?;
                let _item_id = d.u32()?;
                let _sampling = d.f64()?;
                let _queue = d.u32()?;
                let (_id, _body) = d.extension_object()?;
                if status != 0 {
                    let name = node_ids
                        .get(idx)
                        .map(NodeId::text)
                        .unwrap_or_else(|| format!("#{idx}"));
                    failed.push(format!("{name}: {}", status_text(status)));
                }
            }
            if !failed.is_empty() {
                return Err(FlowError::Runtime(format!(
                    "OPC UA 监控项被拒绝：{}",
                    failed.join("；")
                )));
            }
            Ok(())
        }

        /// 一次 Publish（长轮询）。返回本拍收到的数据变化。
        pub async fn publish(&mut self) -> FlowResult<Vec<Notification>> {
            let req_id = self.request_id.wrapping_add(1);
            let mut e = Enc::new();
            e.request_header(Some(&self.auth_token), req_id);
            e.array_len(0); // subscriptionAcknowledgements（不做重传确认）
            let rest = self
                .service_call(ID_PUBLISH_REQUEST, &e.buf, ID_PUBLISH_RESPONSE, "订阅发布")
                .await?;
            let mut d = Dec::new(&rest);
            let _subscription_id = d.u32()?;
            let seq_n = d.array_len()?;
            for _ in 0..seq_n {
                let _ = d.u32()?;
            }
            let _more = d.bool()?;
            // NotificationMessage
            let _sequence = d.u32()?;
            let _publish_time = d.i64()?;
            let data_n = d.array_len()?;
            let mut out = Vec::new();
            for _ in 0..data_n {
                let (type_id, body) = d.extension_object()?;
                let is_data_change = matches!(
                    type_id,
                    NodeId::Numeric { ns: 0, id } if id == ID_DATA_CHANGE_NOTIFICATION
                );
                if !is_data_change {
                    continue; // 事件/状态变化等其他通知类型本轮不消费
                }
                let Some(body) = body else {
                    continue;
                };
                let mut inner = Dec::new(body);
                let item_n = inner.array_len()?;
                for _ in 0..item_n {
                    let handle = inner.u32()?;
                    let value = inner.data_value()?;
                    out.push(Notification { handle, value });
                }
            }
            Ok(out)
        }
    }

    /// 通知项：`handle` 对应创建监控项时的 clientHandle。
    #[derive(Debug, Clone, PartialEq)]
    pub struct Notification {
        pub handle: u32,
        pub value: DataValue,
    }

    fn expect_type_id(got: &NodeId, want: u32, what: &str) -> FlowResult<()> {
        match got {
            NodeId::Numeric { ns: 0, id } if *id == want => Ok(()),
            other => Err(FlowError::Runtime(format!(
                "OPC UA {what}应答类型不符：期望 i={want}，收到 {}",
                other.text()
            ))),
        }
    }

    pub fn check_status(status: u32, what: &str) -> FlowResult<()> {
        if status == 0 {
            return Ok(());
        }
        Err(FlowError::Runtime(format!(
            "OPC UA {what}失败：{}（0x{status:08X}）",
            status_text(status)
        )))
    }

    /// `opc.tcp://host:port[/path]` → (host, port)。
    pub fn split_endpoint(endpoint: &str) -> FlowResult<(String, u16)> {
        let rest = endpoint
            .trim()
            .strip_prefix("opc.tcp://")
            .ok_or_else(|| {
                FlowError::Config(format!(
                    "OPC UA endpoint 必须以 opc.tcp:// 开头：{endpoint}"
                ))
            })?;
        let host_port = rest.split('/').next().unwrap_or(rest);
        if host_port.is_empty() {
            return Err(FlowError::Config(format!(
                "OPC UA endpoint 缺少主机：{endpoint}"
            )));
        }
        if let Some(stripped) = host_port.strip_prefix('[') {
            // [::1]:4840
            let (host, tail) = stripped.split_once(']').ok_or_else(|| {
                FlowError::Config(format!("OPC UA endpoint IPv6 写法非法：{endpoint}"))
            })?;
            let port = tail
                .strip_prefix(':')
                .map(|p| p.parse::<u16>())
                .transpose()
                .map_err(|_| FlowError::Config(format!("OPC UA endpoint 端口非法：{endpoint}")))?
                .unwrap_or(4840);
            return Ok((host.to_string(), port));
        }
        match host_port.rsplit_once(':') {
            Some((host, port)) => {
                if host.is_empty() {
                    return Err(FlowError::Config(format!(
                        "OPC UA endpoint 缺少主机：{endpoint}"
                    )));
                }
                let port = port.parse::<u16>().map_err(|_| {
                    FlowError::Config(format!("OPC UA endpoint 端口非法：{endpoint}"))
                })?;
                Ok((host.to_string(), port))
            }
            None => Ok((host_port.to_string(), 4840)),
        }
    }

    /// 身份模式。
    #[derive(Debug, Clone, PartialEq)]
    pub enum AuthMode {
        Anonymous,
        UserName { user: String, password: String },
    }
}

use ua::{AuthMode, Dec, Enc, NodeId, UaSession, DEFAULT_PUBLISHING_MS, DEFAULT_SAMPLING_MS};

// ═══════════════════════ 2. 配置解析 ═══════════════════════

fn cfg_str(node: &RuntimeNode, key: &str) -> Option<String> {
    node.config
        .get(key)
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn cfg_u64(node: &RuntimeNode, key: &str, default: u64) -> u64 {
    node.config
        .get(key)
        .and_then(Value::as_f64)
        .map(|v| v.max(0.0) as u64)
        .unwrap_or(default)
}

/// `nodeIds`：JSON 数组 / 逗号（换行、分号）分隔的裸文本 / JSON 字符串数组（递归）。
pub fn node_ids_of(node: &RuntimeNode) -> FlowResult<Vec<NodeId>> {
    let raw = node.config.get("nodeIds");
    let mut texts: Vec<String> = Vec::new();
    match raw {
        Some(Value::Array(items)) => {
            for item in items {
                match item {
                    Value::String(s) => texts.push(s.clone()),
                    Value::Object(map) => {
                        // 允许 [{nodeId: "ns=2;s=X"}] 形态
                        if let Some(s) = map.get("nodeId").and_then(Value::as_str) {
                            texts.push(s.to_string());
                        } else {
                            return Err(FlowError::Config(
                                "OPC UA nodeIds 数组元素缺少 nodeId 字段".into(),
                            ));
                        }
                    }
                    other => {
                        return Err(FlowError::Config(format!(
                            "OPC UA nodeIds 数组元素类型不支持：{other}"
                        )))
                    }
                }
            }
        }
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.starts_with('[') {
                // JSON 字符串里再放一个数组
                let items: Vec<Value> = serde_json::from_str(trimmed).map_err(|e| {
                    FlowError::Config(format!("OPC UA nodeIds 不是合法 JSON 数组：{e}"))
                })?;
                for item in items {
                    let s = item.as_str().ok_or_else(|| {
                        FlowError::Config("OPC UA nodeIds JSON 数组里出现非字符串元素".into())
                    })?;
                    texts.push(s.to_string());
                }
            } else {
                // 分号不能当分隔符：`ns=2;i=5` 里就有分号
                for part in trimmed.split([',', '\n']).map(str::trim) {
                    if !part.is_empty() {
                        texts.push(part.to_string());
                    }
                }
            }
        }
        Some(other) => {
            return Err(FlowError::Config(format!(
                "OPC UA nodeIds 字段类型不支持：{other}"
            )))
        }
        None => return Err(FlowError::Config("OPC UA nodeIds 未配置".into())),
    }
    if texts.is_empty() {
        return Err(FlowError::Config("OPC UA nodeIds 为空".into()));
    }
    texts.iter().map(|t| NodeId::parse(t)).collect()
}

/// 身份：`authMode` = anonymous | username（缺省 anonymous）。
pub fn auth_of(node: &RuntimeNode) -> FlowResult<AuthMode> {
    let mode = cfg_str(node, "authMode").unwrap_or_else(|| "anonymous".to_string());
    match mode.to_ascii_lowercase().as_str() {
        "anonymous" | "anon" | "none" | "" => Ok(AuthMode::Anonymous),
        "username" | "user" | "password" => {
            let user = cfg_str(node, "username")
                .ok_or_else(|| FlowError::Config("OPC UA 用户名认证缺少 username".into()))?;
            let password = node
                .config
                .get("password")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            Ok(AuthMode::UserName { user, password })
        }
        other => Err(FlowError::Config(format!(
            "OPC UA authMode 只能是 anonymous/username，收到 {other}"
        ))),
    }
}

/// 安全策略：只支持 None，其余明确报错（不假装能连）。
pub fn security_policy_of(node: &RuntimeNode) -> FlowResult<String> {
    let policy = cfg_str(node, "securityPolicy").unwrap_or_else(|| "none".to_string());
    let normalized = policy.to_ascii_lowercase().replace([' ', '_', '-'], "");
    match normalized.as_str() {
        "none" | "securitypolicynone" => Ok(ua::SECURITY_POLICY_NONE.to_string()),
        other => Err(FlowError::Config(format!(
            "OPC UA securityPolicy 仅支持 None（收到 {other}）：签名/加密策略未实现"
        ))),
    }
}

// ═══════════════════════ 3. 会话与收件箱单例 ═══════════════════════

/// 一个节点的运行态：会话活性 + 收件箱 + 后台 Pub 任务。
struct SessionState {
    alive: Arc<AtomicBool>,
    inbox: Arc<Mutex<VecDeque<Value>>>,
    task: JoinHandle<()>,
}

static SESSIONS: OnceLock<Mutex<HashMap<String, SessionState>>> = OnceLock::new();

fn sessions() -> &'static Mutex<HashMap<String, SessionState>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

impl SessionState {
    fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst) && !self.task.is_finished()
    }
    fn drop_now(self) {
        self.alive.store(false, Ordering::SeqCst);
        self.task.abort();
    }
}

fn take_dead(node_id: &str) {
    if let Some(state) = sessions().lock().expect("opcua sessions poisoned").remove(node_id) {
        state.drop_now();
    }
}

/// 建链 + 订阅 + 起 Pub 循环。失败如实上抛（调用方转 Err，引擎退避）。
async fn establish(
    node: &RuntimeNode,
    endpoint: &str,
    auth: &AuthMode,
    node_ids: &[NodeId],
    publishing_ms: u64,
    sampling_ms: u64,
    timeout: Duration,
) -> FlowResult<()> {
    let mut session = UaSession::open(endpoint, &format!("idaq-{}", node.id), auth, timeout).await?;
    session.create_subscription(publishing_ms).await?;
    session.create_monitored_items(node_ids, sampling_ms).await?;

    let alive = Arc::new(AtomicBool::new(true));
    let inbox: Arc<Mutex<VecDeque<Value>>> = Arc::new(Mutex::new(VecDeque::new()));
    let node_texts: Vec<String> = node_ids.iter().map(NodeId::text).collect();
    let node_texts_task = node_texts.clone();
    let alive_task = alive.clone();
    let inbox_task = inbox.clone();
    let endpoint_owned = endpoint.to_string();
    let node_id_owned = node.id.clone();

    let task = tokio::spawn(async move {
        loop {
            let result = session.publish().await;
            match result {
                Ok(notifications) => {
                    if !alive_task.load(Ordering::SeqCst) {
                        break;
                    }
                    if notifications.is_empty() {
                        continue; // KeepAlive 拍：无变化，继续 Pub
                    }
                    let mut queue = inbox_task.lock().expect("opcua inbox poisoned");
                    for item in notifications {
                        let idx = item.handle.saturating_sub(1) as usize;
                        let node_text = node_texts_task
                            .get(idx)
                            .cloned()
                            .unwrap_or_else(|| format!("handle={}", item.handle));
                        let status = item.value.status.unwrap_or(0);
                        let message = json!({
                            "payload": {
                                "nodeId": node_text,
                                "value": item.value.value.clone().unwrap_or(Value::Null),
                                "statusCode": status,
                                "statusText": ua::status_text(status),
                                "good": status == 0,
                                "sourceTimestamp": item.value.source_ts,
                                "serverTimestamp": item.value.server_ts,
                            },
                            "ts": item.value.source_ts.or(item.value.server_ts).unwrap_or(0),
                            "endpoint": endpoint_owned,
                        });
                        if queue.len() < 512 {
                            queue.push_back(message);
                        } else {
                            // 队列满：丢最旧的一条（采集实时性优先，且不静默增长内存）
                            queue.pop_front();
                            queue.push_back(message);
                            tracing::warn!(
                                node = %node_id_owned,
                                "opcua inbox overflow; dropping oldest sample"
                            );
                        }
                    }
                }
                Err(err) => {
                    tracing::warn!(node = %node_id_owned, error = %err, "opcua publish failed; session closing");
                    alive_task.store(false, Ordering::SeqCst);
                    break;
                }
            }
        }
    });

    let state = SessionState {
        alive,
        inbox,
        task,
    };
    let old = sessions()
        .lock()
        .expect("opcua sessions poisoned")
        .insert(node.id.clone(), state);
    if let Some(old) = old {
        old.drop_now(); // 旧会话必须掐掉，否则两份订阅抢同一条流
    }
    Ok(())
}

// ═══════════════════════ 4. 执行体 ═══════════════════════

pub struct OpcUaInExec;

impl OpcUaInExec {
    pub fn new() -> Self {
        Self
    }
}

impl Default for OpcUaInExec {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl NodeExecutor for OpcUaInExec {
    fn handles(&self) -> &'static str {
        "idaq-opc-ua-in"
    }
    fn kind(&self) -> NodeKind {
        NodeKind::Inject
    }

    /// 手动探针：入站消息恒等透传（源节点试跑下游链路用）。
    fn transform(&self, _node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
        Ok(TransformOut::Value(payload))
    }

    fn io_period_ms(&self, node: &RuntimeNode) -> Option<u64> {
        Some(cfg_u64(node, "publishingMs", DEFAULT_PUBLISHING_MS).max(MIN_PERIOD_MS))
    }

    async fn poll(&self, node: &RuntimeNode) -> FlowResult<Value> {
        let endpoint = cfg_str(node, "endpoint").ok_or_else(|| {
            FlowError::Config("OPC UA endpoint 未配置（应形如 opc.tcp://127.0.0.1:4840）".into())
        })?;
        let _policy = security_policy_of(node)?;
        let auth = auth_of(node)?;
        let node_ids = node_ids_of(node)?;
        let publishing_ms = cfg_u64(node, "publishingMs", DEFAULT_PUBLISHING_MS).max(MIN_PERIOD_MS);
        let sampling_ms = cfg_u64(node, "samplingMs", DEFAULT_SAMPLING_MS);
        let timeout = Duration::from_millis(
            cfg_u64(node, "timeout", DEFAULT_TIMEOUT_MS).max(1000),
        );

        // 活会话？直接取一条；否则摘掉死会话再建。
        let needs_establish = {
            let guard = sessions().lock().expect("opcua sessions poisoned");
            match guard.get(&node.id) {
                Some(state) => !state.is_alive(),
                None => true,
            }
        };
        if needs_establish {
            take_dead(&node.id);
            establish(
                node,
                &endpoint,
                &auth,
                &node_ids,
                publishing_ms,
                sampling_ms,
                timeout,
            )
            .await?;
        }

        let message = {
            let guard = sessions().lock().expect("opcua sessions poisoned");
            let state = guard.get(&node.id).ok_or_else(|| {
                FlowError::Runtime("OPC UA 会话建立后消失（内部状态不一致）".into())
            })?;
            let popped = state
                .inbox
                .lock()
                .expect("opcua inbox poisoned")
                .pop_front();
            popped
        };
        match message {
            Some(m) => Ok(m),
            // 空轮询：engine 对 Null 不路由、不改状态（订阅节点静默在线，不闪绿）
            None => Ok(Value::Null),
        }
    }
}

// ═══════════════════════ 5. 单测 ═══════════════════════

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Map;
    use std::collections::HashMap;

    fn node(cfg: Value) -> RuntimeNode {
        node_with_id("n_opc_1", cfg)
    }

    /// 指定节点 id：全局 SESSIONS 按节点 id 建键，并行跑的两个网络用例必须各用各的 id，
    /// 否则会互相顶掉会话（一个用例的 poll 拿到另一个假服务端的数据）。
    fn node_with_id(id: &str, cfg: Value) -> RuntimeNode {
        RuntimeNode {
            id: id.into(),
            kind: NodeKind::Inject,
            wires: vec![vec![]],
            config: cfg.as_object().cloned().unwrap_or_else(Map::new),
            deps: HashMap::new(),
        }
    }

    #[test]
    fn node_id_text_parsing_covers_forms() {
        assert_eq!(
            NodeId::parse("i=85").unwrap(),
            NodeId::Numeric { ns: 0, id: 85 }
        );
        assert_eq!(
            NodeId::parse("ns=2;i=1234").unwrap(),
            NodeId::Numeric { ns: 2, id: 1234 }
        );
        assert_eq!(
            NodeId::parse("ns=3;s=Temperature").unwrap(),
            NodeId::Str {
                ns: 3,
                id: "Temperature".into()
            }
        );
        assert_eq!(NodeId::parse("i=85").unwrap().text(), "i=85");
        assert_eq!(NodeId::parse("ns=2;s=X").unwrap().text(), "ns=2;s=X");
        assert!(NodeId::parse("ns=2").is_err());
        assert!(NodeId::parse("ns=x;i=1").is_err());
        assert!(NodeId::parse("i=abc").is_err());
        assert!(NodeId::parse("ns=2;g=abc").is_err());
        assert!(NodeId::parse("weird").is_err());
        assert!(NodeId::parse("  ").is_err());
    }

    #[test]
    fn node_id_encoding_roundtrip() {
        for id in [
            NodeId::Numeric { ns: 0, id: 85 },
            NodeId::Numeric { ns: 2, id: 4000 },
            NodeId::Numeric { ns: 300, id: 70_000 },
            NodeId::Str {
                ns: 4,
                id: "Devices/D1".into(),
            },
            NodeId::Null,
        ] {
            let mut e = Enc::new();
            id.encode(&mut e);
            let mut d = Dec::new(&e.buf);
            let got = NodeId::decode(&mut d).unwrap();
            assert_eq!(got, id, "往返一致（{}）", id.text());
        }
    }

    #[test]
    fn variant_decodes_common_types() {
        // Double
        let mut e = Enc::new();
        e.u8(11);
        e.f64(21.5);
        assert_eq!(Dec::new(&e.buf).variant().unwrap(), json!(21.5));

        // Int32
        let mut e = Enc::new();
        e.u8(6);
        e.i32(-7);
        assert_eq!(Dec::new(&e.buf).variant().unwrap(), json!(-7));

        // String
        let mut e = Enc::new();
        e.u8(12);
        e.string("运行");
        assert_eq!(Dec::new(&e.buf).variant().unwrap(), json!("运行"));

        // Boolean
        let mut e = Enc::new();
        e.u8(1);
        e.bool(true);
        assert_eq!(Dec::new(&e.buf).variant().unwrap(), json!(true));

        // Int32 数组
        let mut e = Enc::new();
        e.u8(0x80 | 6);
        e.array_len(3);
        for v in [1i32, 2, 3] {
            e.i32(v);
        }
        assert_eq!(Dec::new(&e.buf).variant().unwrap(), json!([1, 2, 3]));

        // DateTime：Unix 纪元 +1s = 0x01D... 用已知值验证换算
        let mut e = Enc::new();
        e.u8(13);
        // 1601-01-01 起 11644473600s + 1s，单位 100ns
        e.i64((11_644_473_600i64 + 1) * 10_000_000);
        assert_eq!(Dec::new(&e.buf).variant().unwrap(), json!(1000));

        // 不支持的变体类型要报错，不猜值
        let mut e = Enc::new();
        e.u8(22);
        let err = Dec::new(&e.buf).variant().unwrap_err();
        assert!(err.to_string().contains("不支持的变体类型"), "{err}");
    }

    #[test]
    fn data_value_decodes_mask_fields() {
        // mask=0x07：值(0x01) + 状态码(0x02) + 源时间戳(0x04)；0x08 才是服务端时间戳
        let mut e = Enc::new();
        e.u8(0x07);
        e.u8(11); // Variant: Double
        e.f64(3.5);
        e.u32(0);
        e.i64((11_644_473_600i64 + 5) * 10_000_000); // Unix 纪元 +5s
        let dv = Dec::new(&e.buf).data_value().unwrap();
        assert_eq!(dv.value, Some(json!(3.5)));
        assert_eq!(dv.status, Some(0));
        assert_eq!(dv.source_ts, Some(5000));
        assert_eq!(dv.server_ts, None);
    }

    #[test]
    fn response_header_reads_status_and_skips_diagnostics() {
        let mut e = Enc::new();
        e.i64(0);
        e.u32(7);
        e.u32(0x8034_0000);
        e.u8(0); // DiagnosticInfo 无字段
        e.array_len(0);
        e.ext_obj_null();
        let mut d = Dec::new(&e.buf);
        let status = d.response_header().unwrap();
        assert_eq!(status, 0x8034_0000);
        assert_eq!(ua::status_text(status), "BadMethodInvalid");
        assert_eq!(d.remaining(), 0, "ResponseHeader 必须刚好读完");
    }

    #[test]
    fn publish_notification_decodes_handwritten_bytes() {
        // 手写一段 PublishResponse 正文（ResponseHeader 之后）：
        // subscriptionId=1, availableSeq=[], more=false,
        // NotificationMessage{ seq=9, publishTime=0, data=[DataChangeNotification{ 2 项 }] }
        let mut body = Enc::new();
        body.u32(1);
        body.array_len(0);
        body.bool(false);
        body.u32(9);
        body.i64(0);
        body.array_len(1);
        // ExtensionObject: TypeId i=8118（FourByte）+ 二进制正文
        body.u8(0x01);
        body.u8(0);
        body.u16(8118);
        body.u8(1);
        let mut inner = Enc::new();
        inner.array_len(2);
        // 第 1 项：handle=1, mask=0x01 + Double 21.5
        inner.u32(1);
        inner.u8(0x01);
        inner.u8(11);
        inner.f64(21.5);
        // 第 2 项：handle=2, mask=0x05（值 + 源时间戳）+ Boolean false
        inner.u32(2);
        inner.u8(0x05);
        inner.u8(1);
        inner.bool(false);
        inner.i64((11_644_473_600i64 + 1) * 10_000_000); // Unix 纪元 +1s
        body.array_len(inner.buf.len());
        body.buf.extend_from_slice(&inner.buf);

        // 直接复用 session 的解析逻辑：手工解码（与 publish 内部同构）
        let mut d = Dec::new(&body.buf);
        assert_eq!(d.u32().unwrap(), 1);
        assert_eq!(d.array_len().unwrap(), 0);
        assert!(!d.bool().unwrap());
        assert_eq!(d.u32().unwrap(), 9);
        assert_eq!(d.i64().unwrap(), 0);
        assert_eq!(d.array_len().unwrap(), 1);
        let (type_id, inner_bytes) = d.extension_object().unwrap();
        assert!(matches!(type_id, NodeId::Numeric { ns: 0, id } if id == 8118));
        let mut i = Dec::new(inner_bytes.unwrap());
        assert_eq!(i.array_len().unwrap(), 2);
        let h1 = i.u32().unwrap();
        let v1 = i.data_value().unwrap();
        assert_eq!((h1, v1.value), (1, Some(json!(21.5))));
        let h2 = i.u32().unwrap();
        let v2 = i.data_value().unwrap();
        assert_eq!((h2, v2.value), (2, Some(json!(false))));
        assert_eq!(v2.source_ts, Some(1000));
    }

    #[test]
    fn status_text_marks_bad_uncertain_and_unknown() {
        assert_eq!(ua::status_text(0), "Good");
        assert_eq!(ua::status_text(0x8000_0000), "BadUnexpectedError");
        assert!(ua::status_text(0x8123_4567).starts_with("Bad(0x81234567"));
        assert!(ua::status_text(0x4123_4567).starts_with("Uncertain"));
    }

    #[test]
    fn endpoint_parsing_covers_forms() {
        assert_eq!(
            ua::split_endpoint("opc.tcp://127.0.0.1:4840").unwrap(),
            ("127.0.0.1".into(), 4840)
        );
        assert_eq!(
            ua::split_endpoint("opc.tcp://plc.local:4840/ua").unwrap(),
            ("plc.local".into(), 4840)
        );
        assert_eq!(
            ua::split_endpoint("opc.tcp://plc.local").unwrap(),
            ("plc.local".into(), 4840)
        );
        assert_eq!(
            ua::split_endpoint("opc.tcp://[::1]:4841").unwrap(),
            ("::1".into(), 4841)
        );
        assert!(ua::split_endpoint("http://x").is_err());
        assert!(ua::split_endpoint("opc.tcp://:4840").is_err());
        assert!(ua::split_endpoint("opc.tcp://x:notaport").is_err());
    }

    #[test]
    fn config_guards_reject_unsupported_security_and_bad_auth() {
        let n = node(json!({"securityPolicy": "Basic256Sha256"}));
        let err = security_policy_of(&n).unwrap_err();
        assert!(err.to_string().contains("仅支持 None"), "{err}");
        let n = node(json!({"securityPolicy": "None"}));
        assert!(security_policy_of(&n).is_ok());

        let n = node(json!({"authMode": "username"}));
        assert!(auth_of(&n).is_err(), "用户名模式缺 username 必须报错");
        let n = node(json!({"authMode": "username", "username": "op", "password": "p"}));
        assert_eq!(
            auth_of(&n).unwrap(),
            AuthMode::UserName {
                user: "op".into(),
                password: "p".into()
            }
        );
        let n = node(json!({"authMode": "kerberos"}));
        assert!(auth_of(&n).is_err());
    }

    #[test]
    fn node_ids_accept_array_text_and_json_string() {
        let n = node(json!({"nodeIds": ["ns=2;s=A", "ns=2;i=5"]}));
        assert_eq!(node_ids_of(&n).unwrap().len(), 2);

        let n = node(json!({"nodeIds": "ns=2;s=A, ns=2;i=5"}));
        assert_eq!(node_ids_of(&n).unwrap().len(), 2);

        let n = node(json!({"nodeIds": r#"["ns=2;s=A"]"#}));
        assert_eq!(node_ids_of(&n).unwrap(), vec![NodeId::parse("ns=2;s=A").unwrap()]);

        let n = node(json!({"nodeIds": [{"nodeId": "ns=2;s=A"}]}));
        assert_eq!(node_ids_of(&n).unwrap().len(), 1);

        assert!(node_ids_of(&node(json!({}))).is_err(), "未配置必须报错");
        assert!(node_ids_of(&node(json!({"nodeIds": []}))).is_err());
        assert!(node_ids_of(&node(json!({"nodeIds": ["bad"]}))).is_err());
        assert!(node_ids_of(&node(json!({"nodeIds": "[1,2]"}))).is_err());
    }

    #[test]
    fn io_period_has_floor() {
        let exec = OpcUaInExec::new();
        assert_eq!(
            exec.io_period_ms(&node(json!({"publishingMs": 10}))),
            Some(MIN_PERIOD_MS)
        );
        assert_eq!(
            exec.io_period_ms(&node(json!({"publishingMs": 2000}))),
            Some(2000)
        );
        assert_eq!(exec.io_period_ms(&node(json!({}))), Some(DEFAULT_PUBLISHING_MS));
    }

    #[tokio::test]
    async fn poll_without_endpoint_fails_loudly() {
        let exec = OpcUaInExec::new();
        let err = exec.poll(&node(json!({}))).await.unwrap_err();
        assert!(err.to_string().contains("endpoint"), "{err}");
    }

    // ─────── 假服务端：完整握手 + 一次 Pub 往返 ───────

    /// 假服务端：按 UA 帧格式读请求、逐字段校验，再按顺序回 ACK / OPN / 各服务应答 /
    /// 一条带 DataChange 的 Publish 应答；之后持续回 KeepAlive，直到客户端断开。
    /// 返回 (host, port, 客户端请求的服务 NodeId 序列, 服务端任务)。
    async fn fake_server(
    ) -> (
        String,
        u16,
        Arc<Mutex<Vec<u32>>>,
        tokio::task::JoinHandle<()>,
    ) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen: Arc<Mutex<Vec<u32>>> = Arc::new(Mutex::new(Vec::new()));
        let seen_srv = seen.clone();
        let handle = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();

            // 读一帧：返回 (类型, 去掉传输头后的正文)
            async fn read_frame(
                sock: &mut tokio::net::TcpStream,
            ) -> (String, Vec<u8>) {
                let mut head = [0u8; 8];
                sock.read_exact(&mut head).await.unwrap();
                let kind = String::from_utf8_lossy(&head[0..3]).to_string();
                let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
                let mut body = vec![0u8; size - 8];
                sock.read_exact(&mut body).await.unwrap();
                let mut d = Dec::new(&body);
                let _channel = d.u32().unwrap();
                let rest = match kind.as_str() {
                    "OPN" => {
                        let _policy = d.string().unwrap();
                        let _sender = d.bytes().unwrap();
                        let _thumb = d.bytes().unwrap();
                        let _seq = d.u32().unwrap();
                        let _req = d.u32().unwrap();
                        body[d.pos()..].to_vec()
                    }
                    "MSG" => {
                        let _token = d.u32().unwrap();
                        let _seq = d.u32().unwrap();
                        let _req = d.u32().unwrap();
                        body[d.pos()..].to_vec()
                    }
                    _ => body[d.pos()..].to_vec(),
                };
                (kind, rest)
            }

            /// 标准 ResponseHeader：时间/句柄/Good/空诊断/空字符串表/空附加头。
            fn resp_header(e: &mut Enc, handle: u32) {
                e.i64(0);
                e.u32(handle);
                e.u32(0);
                e.u8(0);
                e.array_len(0);
                e.ext_obj_null();
            }

            async fn reply(sock: &mut tokio::net::TcpStream, kind: &str, body: &[u8]) {
                sock.write_all(&ua::frame(kind, body)).await.unwrap();
            }

            // HEL → ACK
            let (kind, _) = read_frame(&mut sock).await;
            assert_eq!(kind, "HEL");
            let mut ack = Enc::new();
            ack.u32(0);
            ack.u32(65_536);
            ack.u32(65_536);
            ack.u32(0);
            ack.u32(0);
            reply(&mut sock, "ACK", &ack.buf).await;

            // OPN → 回 ChannelSecurityToken
            let (kind, rest) = read_frame(&mut sock).await;
            assert_eq!(kind, "OPN");
            {
                let mut d = Dec::new(&rest);
                let type_id = NodeId::decode(&mut d).unwrap();
                assert_eq!(type_id, NodeId::Numeric { ns: 0, id: 446 });
                // 请求头逐字段可读（无需断言具体值，能连续解出即编码结构正确）
                let _auth = NodeId::decode(&mut d).unwrap();
                let _ts = d.i64().unwrap();
                let _handle = d.u32().unwrap();
            }
            let mut opn = Enc::new();
            opn.u32(0); // channelId（假服务端自定）
            opn.string(ua::SECURITY_POLICY_NONE);
            opn.null_bytes();
            opn.null_bytes();
            opn.u32(1); // seq
            opn.u32(1); // reqId
            NodeId::Numeric { ns: 0, id: 449 }.encode(&mut opn);
            resp_header(&mut opn, 0);
            opn.u32(0);
            opn.u32(77); // channelId
            opn.u32(88); // tokenId
            opn.i64(0);
            opn.u32(3_600_000);
            opn.null_bytes(); // serverNonce
            reply(&mut sock, "OPN", &opn.buf).await;

            // MSG：按顺序应答 CreateSession / ActivateSession / CreateSubscription /
            // CreateMonitoredItems / Publish
            let responders: [(u32, u32); 5] = [
                (461, 464),
                (467, 470),
                (787, 790),
                (751, 754),
                (826, 829),
            ];
            for (req_id, resp_id) in responders {
                let (kind, rest) = read_frame(&mut sock).await;
                assert_eq!(kind, "MSG");
                let mut d = Dec::new(&rest);
                let type_id = NodeId::decode(&mut d).unwrap();
                let got = match type_id {
                    NodeId::Numeric { id, .. } => id,
                    other => panic!("意外类型 {}", other.text()),
                };
                assert_eq!(got, req_id, "请求顺序/类型必须与服务端预期一致");
                seen_srv.lock().unwrap().push(got);

                let mut e = Enc::new();
                e.u32(77); // channelId
                e.u32(88); // tokenId
                e.u32(1);
                e.u32(1);
                NodeId::Numeric { ns: 0, id: resp_id }.encode(&mut e);
                resp_header(&mut e, 0);
                match resp_id {
                    464 => {
                        // CreateSessionResponse：sessionId + authenticationToken
                        NodeId::Numeric { ns: 1, id: 900 }.encode(&mut e);
                        NodeId::Numeric { ns: 1, id: 901 }.encode(&mut e);
                        e.f64(600_000.0);
                        e.bytes(&[]);
                        e.null_bytes();
                        e.array_len(0);
                        e.array_len(0);
                        e.signature_null();
                        e.u32(0);
                    }
                    470 => {
                        // ActivateSessionResponse：serverNonce + results + diagnostics
                        e.bytes(&[]);
                        e.array_len(0);
                        e.array_len(0);
                    }
                    790 => {
                        e.u32(5); // subscriptionId
                        e.f64(500.0);
                        e.u32(10);
                        e.u32(3);
                    }
                    754 => {
                        e.array_len(1);
                        e.u32(0); // statusCode
                        e.u32(1001); // monitoredItemId
                        e.f64(500.0);
                        e.u32(1);
                        e.ext_obj_null();
                        e.array_len(0);
                    }
                    _ => {
                        // PublishResponse
                        e.u32(5);
                        e.array_len(0);
                        e.bool(false);
                        e.u32(1);
                        e.i64(0);
                        e.array_len(1);
                        NodeId::Numeric { ns: 0, id: 8118 }.encode(&mut e);
                        let mut inner = Enc::new();
                        inner.array_len(1);
                        inner.u32(1); // clientHandle
                        inner.u8(0x07); // 值 + 状态码 + 源时间戳
                        inner.u8(11); // Double
                        inner.f64(42.5);
                        inner.u32(0);
                        inner.i64((11_644_473_600i64 + 1) * 10_000_000); // Unix 纪元 +1s
                        e.u8(1);
                        e.array_len(inner.buf.len());
                        e.buf.extend_from_slice(&inner.buf);
                        e.array_len(0);
                        e.array_len(0);
                    }
                }
                reply(&mut sock, "MSG", &e.buf).await;
            }

            // 订阅建立后客户端会不断发 Publish：一直回 KeepAlive（无通知）直到它断开。
            loop {
                let mut head = [0u8; 8];
                if sock.read_exact(&mut head).await.is_err() {
                    break;
                }
                let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
                let mut body = vec![0u8; size.saturating_sub(8)];
                if sock.read_exact(&mut body).await.is_err() {
                    break;
                }
                let mut e = Enc::new();
                e.u32(77);
                e.u32(88);
                e.u32(1);
                e.u32(1);
                NodeId::Numeric { ns: 0, id: 829 }.encode(&mut e);
                resp_header(&mut e, 0);
                e.u32(5); // subscriptionId
                e.array_len(0); // availableSequenceNumbers
                e.bool(false); // moreNotifications
                e.u32(2); // sequenceNumber
                e.i64(0);
                e.array_len(0); // 无通知
                e.array_len(0);
                e.array_len(0);
                reply(&mut sock, "MSG", &e.buf).await;
            }
        });
        ("127.0.0.1".to_string(), port, seen, handle)
    }

    #[tokio::test]
    async fn poll_runs_full_handshake_and_returns_notification() {
        let (host, port, seen, handle) = fake_server().await;
        let endpoint = format!("opc.tcp://{host}:{port}");
        let exec = OpcUaInExec::new();
        let n = node_with_id("n_opc_poll", json!({
            "endpoint": endpoint,
            "nodeIds": ["ns=2;s=Temperature"],
            "publishingMs": 200,
            "samplingMs": 100,
            "timeout": 5000,
        }));
        // 首次 poll 建链；归一化 Pub 循环在后台跑，稍等它取回通知
        let first = exec.poll(&n).await;
        // 首次可能返回 Null（后台还没推到），再 poll 几次直到拿到值
        let mut got = match first {
            Ok(v) => v,
            Err(e) => panic!("建链失败：{e}"),
        };
        for _ in 0..20 {
            if !got.is_null() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
            got = exec.poll(&n).await.expect("poll 应成功");
        }
        assert!(!got.is_null(), "应收到一条 DataChange 通知");
        assert_eq!(got["payload"]["nodeId"], "ns=2;s=Temperature");
        assert_eq!(got["payload"]["value"], 42.5);
        assert_eq!(got["payload"]["statusCode"], 0);
        assert_eq!(got["payload"]["good"], true);
        assert_eq!(got["payload"]["sourceTimestamp"], 1000);
        assert_eq!(got["endpoint"], endpoint);

        // 服务端看到的请求序列必须是 5 个标准服务
        let ids: Vec<u32> = seen.lock().unwrap().clone();
        assert_eq!(ids, vec![461, 467, 787, 751, 826], "服务顺序：建会话→激活→建订阅→建监控项→发布");

        // 收件箱空后 poll 返回 Null（静默在线），不造假数据
        let mut empty = exec.poll(&n).await.expect("poll 应成功");
        for _ in 0..10 {
            if empty.is_null() {
                break;
            }
            empty = exec.poll(&n).await.unwrap();
        }
        assert!(empty.is_null(), "无新变化时必须返回 Null");
        // 收尾：掐掉会话（等价于部署停止），服务端读失败后正常退出
        take_dead(&n.id);
        tokio::time::timeout(Duration::from_secs(2), handle)
            .await
            .expect("服务端应随连接关闭退出")
            .expect("服务端任务不应 panic");
    }

    #[tokio::test]
    async fn refused_connection_reports_runtime_error() {
        // 绑端口再关：确保 connect 被拒
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let exec = OpcUaInExec::new();
        let n = node_with_id("n_opc_refused", json!({
            "endpoint": format!("opc.tcp://127.0.0.1:{port}"),
            "nodeIds": ["ns=2;s=A"],
            "timeout": 800,
        }));
        let err = exec.poll(&n).await.unwrap_err();
        let text = err.to_string();
        assert!(text.contains("连接失败") || text.contains("超时"), "{text}");
    }
}