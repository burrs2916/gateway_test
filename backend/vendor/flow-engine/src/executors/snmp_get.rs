//! 南向采集：SNMP GET 轮询执行器（能力编号 60，`idaq-snmp-get`）。
//!
//! 为什么自研而不引 `snmp` crate：现有实现要么绑 openssl（本工程不允许引入原生
//! 依赖），要么只支持 v3 的加密路径。我们需要的只是 **v1/v2c 的 GET + BER 编解码**
//! ——协议本身很小（RFC 1157 / RFC 3416），自己写反而能把每条字节讲清楚、可测。
//!
//! 分层：
//! 1. **BER 编解码**（纯函数）：长度短/长形式、INTEGER 补码、OID base-128、TLV；
//!    请求帧与标准示例逐字节对齐（`get_request_is_byte_exact`）；
//! 2. **语法层**：`parse_response` 把应答解成 `SnmpResponse`，error-status 翻译成
//!    中文可读原因（否则现场只看到 "2" 完全没法排查）；
//! 3. **传输抽象**：`SnmpTransport`（一包进一包出）。生产是 UDP（`UdpTransport`），
//!    测试是 mock —— 因此**超时重试、丢包、错误码、值类型**全部可在无 agent 环境下验证，
//!    并且另有一条用真实 `UdpSocket` 起 mock agent 的**真 UDP 往返**用例；
//! 4. **执行体**：按 `period` 轮询；`retries` 次内失败照实上抛（engine 退避 + 红点），
//!    绝不返回上一次的旧值冒充本次采集。
//!
//! 输出：`{ payload: { "<oid>": <value>, ... }, ts, host, errorStatus }`。
//! `payload` 用「OID → 值」的扁平对象，下游 `idaq-change` / `idaq-db-write` /
//! `idaq-ui-value` 都能直接按 OID 取值，不需要再解一层数组。

use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Map, Value};

use crate::error::{FlowError, FlowResult};
use crate::graph::{NodeKind, RuntimeNode};
use crate::registry::{NodeExecutor, TransformOut};

/// UDP 轮询下限：SNMP agent 很脆，1s 一次足够现场用，也防误配。
pub const MIN_PERIOD_MS: u64 = 1000;

// ───────────────────────── BER 编码 ─────────────────────────

/// BER 长度：<128 短形式；否则 0x80|字节数 + 大端字节（够用，不做不定长）。
pub fn push_len(len: usize, out: &mut Vec<u8>) {
    if len < 0x80 {
        out.push(len as u8);
    } else {
        let mut bytes = Vec::new();
        let mut n = len;
        while n > 0 {
            bytes.push((n & 0xFF) as u8);
            n >>= 8;
        }
        bytes.reverse();
        out.push(0x80 | bytes.len() as u8);
        out.extend_from_slice(&bytes);
    }
}

fn tlv(tag: u8, body: &[u8], out: &mut Vec<u8>) {
    out.push(tag);
    push_len(body.len(), out);
    out.extend_from_slice(body);
}

/// INTEGER（0x02）：最短补码编码。
///
/// 做法：先取 i64 的 8 字节补码，再从高位逐个剔除「冗余符号字节」
/// （`00 0x` 或 `FF 1x` 形式），保证 `0 → 00`、`127 → 7F`、`128 → 00 80`、
/// `-1 → FF`。这样不用为负数单独写一条容易出错的路径。
pub fn push_int(v: i64, out: &mut Vec<u8>) {
    let raw = v.to_be_bytes();
    let mut start = 0;
    while start < 7 {
        let redundant = (raw[start] == 0x00 && raw[start + 1] & 0x80 == 0)
            || (raw[start] == 0xFF && raw[start + 1] & 0x80 != 0);
        if !redundant {
            break;
        }
        start += 1;
    }
    tlv(0x02, &raw[start..], out);
}

/// OCTET STRING（0x04）。
pub fn push_octets(bytes: &[u8], out: &mut Vec<u8>) {
    tlv(0x04, bytes, out);
}

/// NULL（0x05）。
pub fn push_null(out: &mut Vec<u8>) {
    tlv(0x05, &[], out);
}

/// OID（0x06）：首字节 40*arc0+arc1，其余 arc 走 base-128（末字节最高位 0）。
pub fn encode_oid(oid: &str) -> Result<Vec<u8>, String> {
    let parts: Vec<i64> = oid
        .trim()
        .trim_start_matches('.')
        .split('.')
        .map(|p| p.trim().parse::<i64>())
        .collect::<Result<_, _>>()
        .map_err(|_| format!("OID 非法（含非数字段）：{oid:?}"))?;
    if parts.len() < 2 {
        return Err(format!("OID 至少需要两段：{oid:?}"));
    }
    if !(0..=2).contains(&parts[0]) {
        return Err(format!("OID 首段必须是 0/1/2：{oid:?}"));
    }
    if parts[1] < 0 || parts[1] > 39 {
        return Err(format!("OID 次段必须在 0–39：{oid:?}"));
    }
    let mut body = vec![(40 * parts[0] + parts[1]) as u8];
    for arc in &parts[2..] {
        if *arc < 0 {
            return Err(format!("OID 段不能为负：{oid:?}"));
        }
        if *arc == 0 {
            body.push(0);
            continue;
        }
        let mut chunks = Vec::new();
        let mut n = *arc as u64;
        while n > 0 {
            chunks.push((n & 0x7F) as u8);
            n >>= 7;
        }
        chunks.reverse();
        let last = chunks.len() - 1;
        for (i, c) in chunks.iter().enumerate() {
            body.push(if i == last { *c } else { c | 0x80 });
        }
    }
    let mut out = Vec::new();
    tlv(0x06, &body, &mut out);
    Ok(out)
}

/// 请求报文：`version`（0=v1 / 1=v2c）、community、一组 OID（值一律 NULL）、request-id。
/// 组装顺序严格照 RFC 1157 的 `Message`，否则 agent 会静默丢弃。
pub fn encode_get_request(
    version: i32,
    community: &str,
    oids: &[String],
    request_id: i32,
) -> Result<Vec<u8>, String> {
    if oids.is_empty() {
        return Err("oids 为空：至少配置一个 OID".into());
    }
    let mut varbinds = Vec::new();
    for oid in oids {
        let mut vb = Vec::new();
        vb.extend_from_slice(&encode_oid(oid)?);
        push_null(&mut vb);
        tlv(0x30, &vb, &mut varbinds);
    }
    let mut vb_list = Vec::new();
    tlv(0x30, &varbinds, &mut vb_list);

    let mut pdu_body = Vec::new();
    push_int(request_id as i64, &mut pdu_body);
    push_int(0, &mut pdu_body); // error-status
    push_int(0, &mut pdu_body); // error-index
    pdu_body.extend_from_slice(&vb_list);
    let mut pdu = Vec::new();
    tlv(0xA0, &pdu_body, &mut pdu); // [0] GetRequest

    let mut msg_body = Vec::new();
    push_int(version as i64, &mut msg_body);
    push_octets(community.as_bytes(), &mut msg_body);
    msg_body.extend_from_slice(&pdu);

    let mut msg = Vec::new();
    tlv(0x30, &msg_body, &mut msg);
    Ok(msg)
}

// ───────────────────────── BER 解码 ─────────────────────────

struct Cursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }
    fn left(&self) -> usize {
        self.buf.len() - self.pos
    }
    fn u8(&mut self) -> Result<u8, String> {
        let b = *self.buf.get(self.pos).ok_or("报文提前结束")?;
        self.pos += 1;
        Ok(b)
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.left() < n {
            return Err(format!("报文截断：需要 {n} 字节，剩 {}", self.left()));
        }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn len(&mut self) -> Result<usize, String> {
        let first = self.u8()?;
        if first & 0x80 == 0 {
            return Ok(first as usize);
        }
        let n = (first & 0x7F) as usize;
        if n == 0 || n > 4 {
            return Err(format!("不支持的长度形式：0x{first:02X}"));
        }
        let mut v = 0usize;
        for b in self.take(n)? {
            v = (v << 8) | *b as usize;
        }
        Ok(v)
    }
    /// 读一个完整 TLV，返回 (tag, body)。
    fn tlv(&mut self) -> Result<(u8, &'a [u8]), String> {
        let tag = self.u8()?;
        let len = self.len()?;
        let body = self.take(len)?;
        Ok((tag, body))
    }
}

/// 解 INTEGER（含负数补码）。
fn decode_int(body: &[u8]) -> Result<i64, String> {
    if body.is_empty() {
        return Err("INTEGER 长度 0".into());
    }
    if body.len() > 8 {
        return Err(format!("INTEGER 过长：{} 字节", body.len()));
    }
    let mut v: i64 = if body[0] & 0x80 != 0 { -1 } else { 0 };
    for b in body {
        v = (v << 8) | *b as i64;
    }
    Ok(v)
}

/// 解 OID 文本（`1.3.6.1...`）。首字节拆成两段，其余 base-128 累积。
pub fn decode_oid(body: &[u8]) -> Result<String, String> {
    if body.is_empty() {
        return Err("OID 长度 0".into());
    }
    let first = body[0] as u32;
    let (a0, a1) = if first < 40 {
        (0, first)
    } else if first < 80 {
        (1, first - 40)
    } else {
        (2, first - 80)
    };
    let mut parts = vec![a0 as u64, a1 as u64];
    let mut acc: u64 = 0;
    let mut pending = false;
    for b in &body[1..] {
        acc = (acc << 7) | (b & 0x7F) as u64;
        pending = true;
        if b & 0x80 == 0 {
            parts.push(acc);
            acc = 0;
            pending = false;
        }
    }
    if pending {
        return Err("OID 末段不完整（最高位未清）".into());
    }
    Ok(parts
        .iter()
        .map(|p| p.to_string())
        .collect::<Vec<_>>()
        .join("."))
}

/// SNMP 值（RFC 3416 的通用类型子集）。
#[derive(Debug, Clone, PartialEq)]
pub enum SnmpValue {
    Int(i64),
    /// Counter32 / Gauge32 / TimeTicks / Counter64（无符号语义）
    Unsigned(u64),
    Octets(Vec<u8>),
    Oid(String),
    Ip(String),
    Null,
    /// 未覆盖的类型：原样保留 tag 与载荷，不假装能解释。
    Unknown { tag: u8, body: Vec<u8> },
}

impl SnmpValue {
    fn decode(tag: u8, body: &[u8]) -> Result<Self, String> {
        Ok(match tag {
            0x02 => Self::Int(decode_int(body)?),
            0x41 | 0x42 | 0x43 | 0x46 => {
                let v = decode_int(body)?;
                Self::Unsigned(if v < 0 { 0 } else { v as u64 })
            }
            0x04 => Self::Octets(body.to_vec()),
            0x06 => Self::Oid(decode_oid(body)?),
            0x40 => {
                if body.len() != 4 {
                    return Err(format!("IpAddress 必须 4 字节，实得 {}", body.len()));
                }
                Self::Ip(format!("{}.{}.{}.{}", body[0], body[1], body[2], body[3]))
            }
            0x05 => Self::Null,
            other => Self::Unknown {
                tag: other,
                body: body.to_vec(),
            },
        })
    }

    pub fn to_json(&self) -> Value {
        match self {
            Self::Int(v) => json!(v),
            Self::Unsigned(v) => json!(v),
            Self::Octets(bytes) => match std::str::from_utf8(bytes) {
                Ok(s) if !s.chars().any(|c| c.is_control() && c != '\n' && c != '\t') => {
                    json!(s)
                }
                // 二进制/控制字符：给十六进制，避免把乱码塞进下游
                _ => json!(format!(
                    "0x{}",
                    bytes.iter().map(|b| format!("{b:02X}")).collect::<String>()
                )),
            },
            Self::Oid(s) => json!(s),
            Self::Ip(s) => json!(s),
            Self::Null => Value::Null,
            Self::Unknown { tag, body } => json!({
                "unsupportedTag": tag,
                "hex": body.iter().map(|b| format!("{b:02X}")).collect::<String>()
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct VarBind {
    pub oid: String,
    pub value: SnmpValue,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SnmpResponse {
    pub version: i32,
    pub community: String,
    /// PDU 标签：0xA2 = GetResponse，0xA2 masked 的其它（0xA2/0xA1/0xA3…）
    pub pdu_tag: u8,
    pub request_id: i32,
    pub error_status: i32,
    pub error_index: i32,
    pub varbinds: Vec<VarBind>,
}

impl SnmpResponse {
    /// error-status 的中文原因（RFC 3416 §3）。0 表示无错。
    pub fn error_text(&self) -> Option<String> {
        let name = match self.error_status {
            0 => return None,
            1 => "tooBig（应答太大）",
            2 => "noSuchName（OID 不存在）",
            3 => "badValue",
            4 => "readOnly",
            5 => "genErr（agent 内部错误）",
            6 => "noAccess",
            7 => "wrongType",
            8 => "wrongLength",
            9 => "wrongEncoding",
            10 => "wrongValue",
            11 => "noCreation",
            12 => "inconsistentValue",
            13 => "resourceUnavailable",
            14 => "commitFailed",
            15 => "undoFailed",
            16 => "authorizationError",
            17 => "notWritable",
            18 => "inconsistentName",
            other => {
                return Some(format!(
                    "error-status {other}（未定义），error-index {}",
                    self.error_index
                ))
            }
        };
        Some(format!(
            "{name} @ index {}",
            if self.error_index > 0 {
                self.error_index
            } else {
                0
            }
        ))
    }
}

/// 解一完整 SNMP 应答报文。任何字段不合法都报错并指出位置——不"尽力解析"。
pub fn parse_response(bytes: &[u8]) -> Result<SnmpResponse, String> {
    let mut c = Cursor::new(bytes);
    let (tag, msg) = c.tlv()?;
    if tag != 0x30 {
        return Err(format!("报文首标签应为 SEQUENCE(0x30)，实为 0x{tag:02X}"));
    }
    let mut m = Cursor::new(msg);
    let (vt, vb) = m.tlv()?;
    if vt != 0x02 {
        return Err(format!("version 标签应为 0x02，实为 0x{vt:02X}"));
    }
    let version = decode_int(vb)? as i32;
    let (ct, cb) = m.tlv()?;
    if ct != 0x04 {
        return Err(format!("community 标签应为 0x04，实为 0x{ct:02X}"));
    }
    let community = String::from_utf8_lossy(cb).to_string();
    let (pt, pb) = m.tlv()?;
    if pt & 0xE0 != 0xA0 {
        return Err(format!("PDU 标签应为 0xA0–0xA3，实为 0x{pt:02X}"));
    }
    let mut p = Cursor::new(pb);
    let (rt, rb) = p.tlv()?;
    if rt != 0x02 {
        return Err("request-id 应为 INTEGER".into());
    }
    let request_id = decode_int(rb)? as i32;
    let (et, eb) = p.tlv()?;
    if et != 0x02 {
        return Err("error-status 应为 INTEGER".into());
    }
    let error_status = decode_int(eb)? as i32;
    let (it, ib) = p.tlv()?;
    if it != 0x02 {
        return Err("error-index 应为 INTEGER".into());
    }
    let error_index = decode_int(ib)? as i32;
    let (lt, lb) = p.tlv()?;
    if lt != 0x30 {
        return Err("variable-bindings 应为 SEQUENCE".into());
    }
    let mut vbl = Cursor::new(lb);
    let mut varbinds = Vec::new();
    while vbl.left() > 0 {
        let (bt, bb) = vbl.tlv()?;
        if bt != 0x30 {
            return Err(format!("varbind 应为 SEQUENCE，实为 0x{bt:02X}"));
        }
        let mut v = Cursor::new(bb);
        let (ot, ob) = v.tlv()?;
        if ot != 0x06 {
            return Err("varbind.name 应为 OID".into());
        }
        let oid = decode_oid(ob)?;
        let (vt2, vbody) = v.tlv()?;
        let value = SnmpValue::decode(vt2, vbody)?;
        varbinds.push(VarBind { oid, value });
    }
    Ok(SnmpResponse {
        version,
        community,
        pdu_tag: pt,
        request_id,
        error_status,
        error_index,
        varbinds,
    })
}

// ───────────────────────── 传输 ─────────────────────────

/// 一包进一包出。抽象出来是为了让「超时 / 丢包 / 乱序 / 错误码」都能被验证。
#[async_trait]
pub trait SnmpTransport {
    async fn request(&self, packet: &[u8]) -> io::Result<Vec<u8>>;
}

/// 生产传输：UDP 短连接。每次请求新建 socket（UDP 无连接，开销可忽略），
/// 这样源端口变化不会让 agent 的状态表堆积。
pub struct UdpTransport {
    pub target: SocketAddr,
    pub timeout: Duration,
}

#[async_trait]
impl SnmpTransport for UdpTransport {
    async fn request(&self, packet: &[u8]) -> io::Result<Vec<u8>> {
        let bind: SocketAddr = if self.target.is_ipv4() {
            "0.0.0.0:0".parse().expect("固定串")
        } else {
            "[::]:0".parse().expect("固定串")
        };
        let sock = tokio::net::UdpSocket::bind(bind).await?;
        sock.connect(self.target).await?;
        sock.send(packet).await?;
        let mut buf = vec![0u8; 65_535];
        let n = tokio::time::timeout(self.timeout, sock.recv(&mut buf))
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "SNMP 应答超时"))??;
        buf.truncate(n);
        Ok(buf)
    }
}

// ───────────────────────── 配置与执行 ─────────────────────────

/// request-id 用全局递增计数器：同一 agent 上多节点/多轮询不会撞号（撞号会让
/// 迟到的旧应答被误当成本次结果）。
static REQUEST_ID: AtomicI32 = AtomicI32::new(1);

fn next_request_id() -> i32 {
    let id = REQUEST_ID.fetch_add(1, Ordering::Relaxed);
    if id <= 0 || id == i32::MAX {
        REQUEST_ID.store(2, Ordering::Relaxed);
        return 1;
    }
    id
}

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

/// `oids` 兼容三种写法：JSON 数组、JSON 字符串、逗号/换行分隔的裸文本（jsonBox 里
/// 用户很容易直接粘清单）。
pub fn oids_of(node: &RuntimeNode) -> FlowResult<Vec<String>> {
    let raw = node.config.get("oids").cloned().unwrap_or(Value::Null);
    let list: Vec<String> = match raw {
        Value::Null => Vec::new(),
        Value::Array(arr) => arr
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
            .filter(|s| !s.is_empty())
            .collect(),
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                Vec::new()
            } else if trimmed.starts_with('[') {
                // jsonBox 里存了 JSON 文本
                let parsed: Value = serde_json::from_str(trimmed)
                    .map_err(|e| FlowError::Config(format!("oids 不是合法 JSON：{e}")))?;
                return oids_of(&RuntimeNode {
                    config: Map::from_iter([("oids".to_string(), parsed)]),
                    ..node.clone()
                });
            } else {
                trimmed
                    .split(|c| c == ',' || c == '\n' || c == '\r' || c == ';')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            }
        }
        other => {
            return Err(FlowError::Config(format!(
                "oids 类型非法（应为数组或文本）：{other}"
            )))
        }
    };
    if list.is_empty() {
        return Err(FlowError::Config(
            "oids 为空：至少配置一个 OID（例：1.3.6.1.2.1.1.1.0）".into(),
        ));
    }
    // 提前校验语法，别等到发报文时才失败。
    for oid in &list {
        encode_oid(oid).map_err(FlowError::Config)?;
    }
    Ok(list)
}

#[derive(Debug, Clone)]
pub struct SnmpParams {
    pub target: SocketAddr,
    pub version: i32,
    pub community: String,
    pub oids: Vec<String>,
    pub timeout: Duration,
    pub retries: u32,
}

impl SnmpParams {
    pub fn from_node(node: &RuntimeNode) -> FlowResult<Self> {
        let host = cfg_str(node, "host").ok_or_else(|| {
            FlowError::Config("host 未配置（SNMP agent 的地址）".into())
        })?;
        let port = cfg_u64(node, "port", 161);
        let target: SocketAddr = format!("{host}:{port}").parse().map_err(|_| {
            FlowError::Config(format!("host/port 非法：{host}:{port}"))
        })?;
        let version = match cfg_str(node, "version")
            .unwrap_or_else(|| "v2c".into())
            .to_ascii_lowercase()
            .as_str()
        {
            "v1" | "1" | "v1c" => 0,
            "v2c" | "2" | "v2" | "2c" => 1,
            other => {
                return Err(FlowError::Config(format!(
                    "version 非法: {other:?}（只支持 v1 / v2c；v3 需要认证加密，未实现）"
                )))
            }
        };
        Ok(Self {
            target,
            version,
            community: cfg_str(node, "community").unwrap_or_else(|| "public".into()),
            oids: oids_of(node)?,
            timeout: Duration::from_millis(cfg_u64(node, "timeout", 2000).clamp(100, 60_000)),
            retries: cfg_u64(node, "retries", 2).min(10) as u32,
        })
    }

    /// 一次 GET（含重试）。返回 (响应, 实际尝试次数)。
    ///
    /// 重试只针对**传输失败**（超时/ICMP 不可达）；协议层错误（error-status 非 0、
    /// 报文不合法）不重试——那不是链路问题，重发只会得到同样结果。
    pub async fn get_once<T: SnmpTransport + ?Sized>(
        &self,
        transport: &T,
    ) -> FlowResult<(SnmpResponse, u32)> {
        let request_id = next_request_id();
        let packet = encode_get_request(self.version, &self.community, &self.oids, request_id)
            .map_err(FlowError::Config)?;
        let attempts = self.retries.saturating_add(1);
        let mut last: Option<io::Error> = None;
        for attempt in 1..=attempts {
            match transport.request(&packet).await {
                Ok(bytes) => {
                    let rsp = parse_response(&bytes).map_err(|why| {
                        FlowError::Runtime(format!(
                            "SNMP 应答不合法（{}，第 {attempt} 次）：{why}",
                            self.target
                        ))
                    })?;
                    if let Some(text) = rsp.error_text() {
                        return Err(FlowError::Runtime(format!(
                            "SNMP agent {} 返回错误：{text}",
                            self.target
                        )));
                    }
                    if rsp.request_id != request_id {
                        // 迟到的旧应答：不采信，按传输失败重试（这正是 request-id 存在的意义）
                        last = Some(io::Error::new(
                            io::ErrorKind::InvalidData,
                            format!(
                                "request-id 不匹配：期望 {request_id}，收到 {}",
                                rsp.request_id
                            ),
                        ));
                        continue;
                    }
                    if rsp.varbinds.is_empty() {
                        return Err(FlowError::Runtime(format!(
                            "SNMP agent {} 应答无 varbind",
                            self.target
                        )));
                    }
                    return Ok((rsp, attempt));
                }
                Err(e) => last = Some(e),
            }
        }
        let e = last.unwrap_or_else(|| io::Error::other("未知传输错误"));
        Err(FlowError::Runtime(format!(
            "SNMP 请求失败 {}（已尝试 {attempts} 次，每次超时 {}ms）：{e}",
            self.target,
            self.timeout.as_millis()
        )))
    }
}

/// 应答 → 消息：`payload` 为「OID → 值」对象。
pub fn message_of(p: &SnmpParams, rsp: &SnmpResponse, attempts: u32, ts: u64) -> Value {
    let mut payload = Map::new();
    for vb in &rsp.varbinds {
        payload.insert(vb.oid.clone(), vb.value.to_json());
    }
    json!({
        "payload": Value::Object(payload),
        "ts": ts,
        "host": p.target.to_string(),
        "attempts": attempts,
        "errorStatus": rsp.error_status,
    })
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub struct SnmpGetExec;

#[async_trait]
impl NodeExecutor for SnmpGetExec {
    fn handles(&self) -> &'static str {
        "idaq-snmp-get"
    }
    fn kind(&self) -> NodeKind {
        NodeKind::Inject
    }

    fn io_period_ms(&self, node: &RuntimeNode) -> Option<u64> {
        node.config
            .get("period")
            .and_then(Value::as_f64)
            .map(|v| (v as u64).max(MIN_PERIOD_MS))
    }

    async fn poll(&self, node: &RuntimeNode) -> FlowResult<Value> {
        let p = SnmpParams::from_node(node)?;
        let transport = UdpTransport {
            target: p.target,
            timeout: p.timeout,
        };
        let (rsp, attempts) = p.get_once(&transport).await?;
        Ok(message_of(&p, &rsp, attempts, now_ms()))
    }

    fn transform(&self, _node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
        Ok(TransformOut::Value(payload))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    // ── 报文构造辅助（测试专用；生产侧只解不组，除非是请求） ──

    fn value_tlv_octets(s: &str) -> Vec<u8> {
        let mut v = Vec::new();
        push_octets(s.as_bytes(), &mut v);
        v
    }

    fn value_tlv_unsigned(tag: u8, v: u64) -> Vec<u8> {
        let mut out = Vec::new();
        let body = &v.to_be_bytes()[8 - 4..]; // 4 字节无符号
        tlv(tag, body, &mut out);
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn build_response(
        version: i32,
        community: &str,
        request_id: i32,
        pdu_tag: u8,
        error_status: i32,
        error_index: i32,
        varbinds: &[(String, Vec<u8>)],
    ) -> Vec<u8> {
        let mut vbs = Vec::new();
        for (oid, val) in varbinds {
            let mut vb = Vec::new();
            vb.extend_from_slice(&encode_oid(oid).unwrap());
            vb.extend_from_slice(val);
            tlv(0x30, &vb, &mut vbs);
        }
        let mut vb_list = Vec::new();
        tlv(0x30, &vbs, &mut vb_list);

        let mut pdu_body = Vec::new();
        push_int(request_id as i64, &mut pdu_body);
        push_int(error_status as i64, &mut pdu_body);
        push_int(error_index as i64, &mut pdu_body);
        pdu_body.extend_from_slice(&vb_list);
        let mut pdu = Vec::new();
        tlv(pdu_tag, &pdu_body, &mut pdu);

        let mut body = Vec::new();
        push_int(version as i64, &mut body);
        push_octets(community.as_bytes(), &mut body);
        body.extend_from_slice(&pdu);
        let mut out = Vec::new();
        tlv(0x30, &body, &mut out);
        out
    }

    /// 从请求报文里取 request-id：请求与应答的 PDU 前三字段同构，
    /// 直接用生产解析器取，顺带验证「我们发出的请求自己也能解」。
    fn request_id_of(packet: &[u8]) -> i32 {
        parse_response(packet).expect("请求报文应符合同一语法").request_id
    }

    type Replier = Box<dyn Fn(&[u8], usize) -> Result<Vec<u8>, io::ErrorKind> + Send + Sync>;

    struct MockTransport {
        replier: Replier,
        calls: Mutex<usize>,
        seen: Mutex<Vec<Vec<u8>>>,
    }

    impl MockTransport {
        fn new(f: impl Fn(&[u8], usize) -> Result<Vec<u8>, io::ErrorKind> + Send + Sync + 'static) -> Self {
            Self {
                replier: Box::new(f),
                calls: Mutex::new(0),
                seen: Mutex::new(Vec::new()),
            }
        }
        fn call_count(&self) -> usize {
            *self.calls.lock().unwrap()
        }
        fn packets(&self) -> Vec<Vec<u8>> {
            self.seen.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl SnmpTransport for MockTransport {
        async fn request(&self, packet: &[u8]) -> io::Result<Vec<u8>> {
            let n = {
                let mut c = self.calls.lock().unwrap();
                *c += 1;
                *c
            };
            self.seen.lock().unwrap().push(packet.to_vec());
            (self.replier)(packet, n).map_err(|k| io::Error::new(k, "mock transport failure"))
        }
    }

    fn node(cfg: Value) -> RuntimeNode {
        RuntimeNode {
            id: "snmp1".into(),
            kind: NodeKind::Inject,
            wires: vec![vec![]],
            config: cfg.as_object().cloned().unwrap_or_else(Map::new),
            deps: Default::default(),
        }
    }

    // ── BER 编解码 ──

    #[test]
    fn length_encodes_short_and_long_forms() {
        for (len, want) in [
            (0usize, vec![0x00]),
            (127, vec![0x7F]),
            (128, vec![0x81, 0x80]),
            (255, vec![0x81, 0xFF]),
            (256, vec![0x82, 0x01, 0x00]),
            (65535, vec![0x82, 0xFF, 0xFF]),
        ] {
            let mut out = Vec::new();
            push_len(len, &mut out);
            assert_eq!(out, want, "len={len}");

            // 解码回同一长度
            let mut c = Cursor::new(&out);
            assert_eq!(c.len().unwrap(), len, "解码 len={len}");
            assert_eq!(c.left(), 0);
        }
    }

    #[test]
    fn integer_encoding_is_minimal_twos_complement() {
        for (v, want) in [
            (0i64, vec![0x02, 0x01, 0x00]),
            (1, vec![0x02, 0x01, 0x01]),
            (127, vec![0x02, 0x01, 0x7F]),
            (128, vec![0x02, 0x02, 0x00, 0x80]),
            (255, vec![0x02, 0x02, 0x00, 0xFF]),
            (-1, vec![0x02, 0x01, 0xFF]),
            (-128, vec![0x02, 0x01, 0x80]),
            (-129, vec![0x02, 0x02, 0xFF, 0x7F]),
        ] {
            let mut out = Vec::new();
            push_int(v, &mut out);
            assert_eq!(out, want, "v={v}");
            // 与解码互逆
            let mut c = Cursor::new(&out);
            let (tag, body) = c.tlv().unwrap();
            assert_eq!(tag, 0x02);
            assert_eq!(decode_int(body).unwrap(), v, "roundtrip v={v}");
        }
    }

    #[test]
    fn oid_roundtrip_and_rejects_bad_input() {
        for oid in [
            "1.3.6.1.2.1.1.1.0",
            "1.3.6.1.4.1.2021.10.1.3.1",
            "0.0",
            "2.39.99",
            "1.3.6.1.2.1.1.3.0",
        ] {
            let encoded = encode_oid(oid).unwrap();
            let mut c = Cursor::new(&encoded);
            let (tag, body) = c.tlv().unwrap();
            assert_eq!(tag, 0x06);
            assert_eq!(decode_oid(body).unwrap(), oid, "roundtrip {oid}");
        }
        // 首字节 = 40*1+3 = 0x2B：sysDescr 的经典前缀
        assert_eq!(
            encode_oid("1.3.6.1").unwrap(),
            vec![0x06, 0x03, 0x2B, 0x06, 0x01]
        );
        for bad in ["", "1", "3.0.1", "1.40.1", "1.3.x.1", "-1.3.6"] {
            assert!(encode_oid(bad).is_err(), "{bad:?} 应被拒");
        }
    }

    #[test]
    fn get_request_is_byte_exact() {
        // 与 RFC 1157 报文逐字节对照（v2c / public / sysDescr.0 / request-id 1）
        let got = encode_get_request(1, "public", &["1.3.6.1.2.1.1.1.0".to_string()], 1).unwrap();
        let want: Vec<u8> = [
            0x30, 0x26, 0x02, 0x01, 0x01, 0x04, 0x06, 0x70, 0x75, 0x62, 0x6c, 0x69, 0x63, 0xa0,
            0x19, 0x02, 0x01, 0x01, 0x02, 0x01, 0x00, 0x02, 0x01, 0x00, 0x30, 0x0e, 0x30, 0x0c,
            0x06, 0x08, 0x2b, 0x06, 0x01, 0x02, 0x01, 0x01, 0x01, 0x00, 0x05, 0x00,
        ]
        .to_vec();
        assert_eq!(hex(&got), hex(&want));
        assert!(encode_get_request(1, "public", &[], 1).is_err(), "空 oids 应拒");
    }

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(" ")
    }

    // ── 应答解析 ──

    #[test]
    fn parse_response_decodes_octets_and_unsigned() {
        // sysDescr 字符串
        let resp = build_response(
            1,
            "public",
            1,
            0xA2,
            0,
            0,
            &[(
                "1.3.6.1.2.1.1.1.0".to_string(),
                value_tlv_octets("IDAQ edge gateway"),
            )],
        );
        let parsed = parse_response(&resp).unwrap();
        assert_eq!(parsed.version, 1);
        assert_eq!(parsed.community, "public");
        assert_eq!(parsed.pdu_tag, 0xA2);
        assert_eq!(parsed.request_id, 1);
        assert!(parsed.error_text().is_none());
        assert_eq!(
            parsed.varbinds[0].value,
            SnmpValue::Octets(b"IDAQ edge gateway".to_vec())
        );
        assert_eq!(parsed.varbinds[0].oid, "1.3.6.1.2.1.1.1.0");

        // sysUpTime（TimeTicks = 0x43，0x00012345 = 74565）
        let resp2 = build_response(
            1,
            "public",
            7,
            0xA2,
            0,
            0,
            &[("1.3.6.1.2.1.1.3.0".to_string(), value_tlv_unsigned(0x43, 74565))],
        );
        let p2 = parse_response(&resp2).unwrap();
        assert_eq!(p2.varbinds[0].value, SnmpValue::Unsigned(74565));
        assert_eq!(p2.varbinds[0].value.to_json(), json!(74565));
    }

    #[test]
    fn parse_response_decodes_ip_and_negative_integer() {
        let ip = {
            let mut out = Vec::new();
            tlv(0x40, &[192, 168, 1, 10], &mut out);
            out
        };
        let neg = {
            let mut out = Vec::new();
            push_int(-3, &mut out);
            out
        };
        let resp = build_response(
            0,
            "public",
            2,
            0xA2,
            0,
            0,
            &[
                ("1.3.6.1.2.1.4.20.1.1.1".to_string(), ip),
                ("1.3.6.1.2.1.99.1.0".to_string(), neg),
            ],
        );
        let p = parse_response(&resp).unwrap();
        assert_eq!(p.varbinds[0].value, SnmpValue::Ip("192.168.1.10".into()));
        assert_eq!(p.varbinds[0].value.to_json(), json!("192.168.1.10"));
        assert_eq!(p.varbinds[1].value, SnmpValue::Int(-3));
    }

    #[test]
    fn parse_reports_error_status_readably() {
        // 复用真实字节：noSuchName(2) @ index 1
        let err_frame: Vec<u8> = [
            0x30, 0x26, 0x02, 0x01, 0x01, 0x04, 0x06, 0x70, 0x75, 0x62, 0x6c, 0x69, 0x63, 0xa2,
            0x19, 0x02, 0x01, 0x01, 0x02, 0x01, 0x02, 0x02, 0x01, 0x01, 0x30, 0x0e, 0x30, 0x0c,
            0x06, 0x08, 0x2b, 0x06, 0x01, 0x02, 0x01, 0x01, 0x01, 0x00, 0x05, 0x00,
        ]
        .to_vec();
        let p = parse_response(&err_frame).unwrap();
        assert_eq!(p.error_status, 2);
        let text = p.error_text().expect("非 0 必须有文案");
        assert!(text.contains("noSuchName"), "{text}");
        assert!(text.contains("index 1"), "{text}");
    }

    #[test]
    fn parse_rejects_malformed_frames() {
        let good = build_response(
            1,
            "public",
            1,
            0xA2,
            0,
            0,
            &[("1.3.6.1.2.1.1.1.0".to_string(), value_tlv_octets("x"))],
        );
        assert!(parse_response(&good).is_ok());

        // 首标签不是 SEQUENCE
        assert!(parse_response(&[0x31, 0x00]).unwrap_err().contains("SEQUENCE"));
        // 截断
        assert!(parse_response(&good[..good.len() - 5])
            .unwrap_err()
            .contains("截断"));
        // 空报文
        assert!(parse_response(&[]).is_err());
        // OID 末段最高位未清
        assert!(decode_oid(&[0x2B, 0x86]).unwrap_err().contains("不完整"));
        // IpAddress 长度不为 4
        let mut bad_ip = Vec::new();
        tlv(0x40, &[1, 2, 3], &mut bad_ip);
        assert!(SnmpValue::decode(0x40, &[1, 2, 3]).is_err());
        assert!(bad_ip.len() > 3);
    }

    // ── get_once：重试与错误升级 ──

    #[tokio::test]
    async fn get_once_succeeds_and_reports_attempts() {
        let transport = MockTransport::new(|packet: &[u8], _n| {
            let rid = request_id_of(packet);
            Ok(build_response(
                1,
                "public",
                rid,
                0xA2,
                0,
                0,
                &[(
                    "1.3.6.1.2.1.1.1.0".to_string(),
                    value_tlv_octets("edge"),
                )],
            ))
        });
        let p = SnmpParams::from_node(&node(json!({
            "type": "idaq-snmp-get",
            "host": "127.0.0.1",
            "port": 1161,
            "version": "v2c",
            "community": "public",
            "oids": ["1.3.6.1.2.1.1.1.0"],
            "retries": 2
        })))
        .unwrap();
        let (rsp, attempts) = p.get_once(&transport).await.unwrap();
        assert_eq!(attempts, 1);
        assert_eq!(rsp.varbinds[0].value, SnmpValue::Octets(b"edge".to_vec()));
        assert_eq!(transport.call_count(), 1);
        // 发出的请求能被自己解析回来（交叉验证）
        assert_eq!(
            request_id_of(&transport.packets()[0]),
            rsp.request_id
        );
    }

    #[tokio::test]
    async fn get_once_retries_on_timeout_then_fails_loudly() {
        let transport = MockTransport::new(|_p, _n| Err(io::ErrorKind::TimedOut));
        let p = SnmpParams::from_node(&node(json!({
            "type": "idaq-snmp-get",
            "host": "10.1.2.3",
            "port": 161,
            "oids": "1.3.6.1.2.1.1.1.0",
            "timeout": 300,
            "retries": 2
        })))
        .unwrap();
        let err = p.get_once(&transport).await.unwrap_err();
        let text = err.to_string();
        assert_eq!(transport.call_count(), 3, "retries=2 → 总共 3 次");
        assert!(text.contains("已尝试 3 次"), "{text}");
        assert!(text.contains("10.1.2.3:161"), "{text}");
        assert!(text.contains("300ms"), "{text}");
    }

    #[tokio::test]
    async fn get_once_retries_on_stale_request_id_and_rejects_bad_status() {
        // 第 1 次返回 request-id 不匹配的旧包 → 重试；第 2 次正常。
        let transport = MockTransport::new(|packet: &[u8], n| {
            let rid = request_id_of(packet);
            if n == 1 {
                Ok(build_response(
                    1,
                    "public",
                    rid + 1000,
                    0xA2,
                    0,
                    0,
                    &[("1.3.6.1.2.1.1.1.0".to_string(), value_tlv_octets("old"))],
                ))
            } else {
                Ok(build_response(
                    1,
                    "public",
                    rid,
                    0xA2,
                    0,
                    0,
                    &[("1.3.6.1.2.1.1.1.0".to_string(), value_tlv_octets("new"))],
                ))
            }
        });
        let p = SnmpParams::from_node(&node(json!({
            "type": "idaq-snmp-get",
            "host": "127.0.0.1",
            "oids": ["1.3.6.1.2.1.1.1.0"],
            "retries": 2
        })))
        .unwrap();
        let (rsp, attempts) = p.get_once(&transport).await.unwrap();
        assert_eq!(attempts, 2);
        assert_eq!(rsp.varbinds[0].value, SnmpValue::Octets(b"new".to_vec()));

        // error-status 非 0：不重试，直接报可读错误
        let failing = MockTransport::new(|packet: &[u8], _n| {
            let rid = request_id_of(packet);
            Ok(build_response(
                1,
                "public",
                rid,
                0xA2,
                2,
                0,
                &[("1.3.6.1.2.1.1.1.0".to_string(), value_tlv_null())],
            ))
        });
        let err = p.get_once(&failing).await.unwrap_err().to_string();
        assert!(err.contains("noSuchName"), "{err}");
        assert_eq!(failing.call_count(), 1, "协议错误不该重试");
    }

    fn value_tlv_null() -> Vec<u8> {
        let mut v = Vec::new();
        push_null(&mut v);
        v
    }

    // ── 真实 UDP 往返 ──

    #[tokio::test]
    async fn poll_does_real_udp_roundtrip_against_mock_agent() {
        // 起一个最小 SNMP agent：收请求 → 按 request-id 应答两个 varbind。
        let agent = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let addr = agent.local_addr().unwrap();
        tokio::spawn(async move {
            let mut buf = vec![0u8; 1500];
            loop {
                let Ok((n, peer)) = agent.recv_from(&mut buf).await else {
                    return;
                };
                let req = &buf[..n];
                let Ok(parsed) = parse_response(req) else {
                    return;
                };
                let vbs = vec![
                    (
                        parsed.varbinds[0].oid.clone(),
                        value_tlv_octets("IDAQ edge gateway"),
                    ),
                    (
                        "1.3.6.1.2.1.1.3.0".to_string(),
                        value_tlv_unsigned(0x43, 0x00012345),
                    ),
                ];
                let rsp = build_response(1, "public", parsed.request_id, 0xA2, 0, 0, &vbs);
                let _ = agent.send_to(&rsp, peer).await;
            }
        });

        let exec = SnmpGetExec;
        let msg = exec
            .poll(&node(json!({
                "type": "idaq-snmp-get",
                "host": "127.0.0.1",
                "port": addr.port(),
                "version": "v2c",
                "community": "public",
                "oids": ["1.3.6.1.2.1.1.1.0"],
                "period": 5000,
                "timeout": 1000,
                "retries": 1
            })))
            .await
            .unwrap();

        assert_eq!(msg["payload"]["1.3.6.1.2.1.1.1.0"], json!("IDAQ edge gateway"));
        assert_eq!(msg["payload"]["1.3.6.1.2.1.1.3.0"], json!(74565));
        assert_eq!(msg["attempts"], json!(1));
        assert_eq!(msg["host"], json!(addr.to_string()));
        assert_eq!(msg["errorStatus"], json!(0));
    }

    #[tokio::test]
    async fn poll_fails_loudly_when_agent_silent() {
        // 绑一个 socket 但从不回包：poll 必须超时报错，不能返回旧值或 null。
        let silent = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let port = silent.local_addr().unwrap().port();
        let exec = SnmpGetExec;
        let err = exec
            .poll(&node(json!({
                "type": "idaq-snmp-get",
                "host": "127.0.0.1",
                "port": port,
                "oids": ["1.3.6.1.2.1.1.1.0"],
                "timeout": 200,
                "retries": 1
            })))
            .await
            .unwrap_err();
        let text = err.to_string();
        assert!(text.contains("SNMP 请求失败"), "{text}");
        assert!(text.contains("已尝试 2 次"), "{text}");
    }

    // ── 配置 ──

    #[test]
    fn oids_accept_array_text_and_json_string() {
        let cases = [
            json!(["1.3.6.1.2.1.1.1.0", "1.3.6.1.2.1.1.3.0"]),
            json!("1.3.6.1.2.1.1.1.0, 1.3.6.1.2.1.1.3.0"),
            json!("1.3.6.1.2.1.1.1.0\n1.3.6.1.2.1.1.3.0"),
            json!("[\"1.3.6.1.2.1.1.1.0\",\"1.3.6.1.2.1.1.3.0\"]"),
        ];
        for raw in cases {
            let got = oids_of(&node(json!({"type":"idaq-snmp-get","oids": raw.clone()})))
                .unwrap_or_else(|e| panic!("{raw} -> {e}"));
            assert_eq!(
                got,
                vec![
                    "1.3.6.1.2.1.1.1.0".to_string(),
                    "1.3.6.1.2.1.1.3.0".to_string()
                ],
                "{raw}"
            );
        }
        for bad in [json!([]), json!(""), json!("not-an-oid"), json!(12)] {
            assert!(
                oids_of(&node(json!({"type":"idaq-snmp-get","oids": bad.clone()}))).is_err(),
                "{bad} 应被拒"
            );
        }
    }

    #[test]
    fn params_reject_bad_config() {
        let no_host = SnmpParams::from_node(&node(json!({"type":"idaq-snmp-get"})).clone())
            .unwrap_err()
            .to_string();
        assert!(no_host.contains("host"), "{no_host}");

        let bad_ver = SnmpParams::from_node(&node(json!({
            "host":"127.0.0.1","oids":["1.3.6.1.2.1.1.1.0"],"version":"v3"
        })))
        .unwrap_err()
        .to_string();
        assert!(bad_ver.contains("version"), "{bad_ver}");
        assert!(bad_ver.contains("v3"), "必须说明 v3 不支持: {bad_ver}");

        let bad_host = SnmpParams::from_node(&node(json!({
            "host":"not a host","oids":["1.3.6.1.2.1.1.1.0"]
        })))
        .unwrap_err()
        .to_string();
        assert!(bad_host.contains("host/port"), "{bad_host}");
    }

    #[test]
    fn version_aliases_map_to_wire_numbers() {
        for (text, wire) in [("v1", 0), ("1", 0), ("v2c", 1), ("2", 1), ("V2C", 1)] {
            let p = SnmpParams::from_node(&node(json!({
                "host":"127.0.0.1","oids":["1.3.6.1.2.1.1.1.0"],"version": text
            })))
            .unwrap();
            assert_eq!(p.version, wire, "{text}");
        }
    }

    #[test]
    fn io_period_has_floor() {
        let exec = SnmpGetExec;
        assert_eq!(
            exec.io_period_ms(&node(json!({"type":"idaq-snmp-get","period":5000}))),
            Some(5000)
        );
        assert_eq!(
            exec.io_period_ms(&node(json!({"type":"idaq-snmp-get","period":10}))),
            Some(MIN_PERIOD_MS)
        );
        assert_eq!(
            exec.io_period_ms(&node(json!({"type":"idaq-snmp-get"}))),
            None
        );
    }
}