//! 南向采集：Modbus RTU 串口轮询执行器（能力编号 58，`idaq-modbus-rtu-in`）。
//!
//! 与 `modbus_tcp.rs`（编号既有）的关系：**同一套语义，换传输层**。RTU 是
//! 「串行链路 + 二进制帧 + CRC16」，TCP 是「MBAP 头 + 无 CRC」。因此这里：
//! - 输出消息形状与 `idaq-modbus-tcp-in` **完全同构**（`{value, registers, unitId,
//!   address, ts}`），下游 `idaq-scale` / `idaq-deadband` / `idaq-db-write` 不需要
//!   为 RTU 单独适配；
//! - 工程量换算仍不在此处做（契约分工不变）。
//!
//! 分组与端口：能力编号 58 属「数据源」族、入 0 出 1 —— 源节点，engine 按 `period`
//! 起自持 IO 循环，本执行器只负责「读一次」。
//!
//! 三层拆分（为了能真的验证，而不是靠"看起来对"）：
//! 1. **纯函数帧层**：`crc16` / `build_read_request` / `expected_len` / `parse_reply`
//!    —— 无 IO、无状态，由标准向量与异常帧逐条覆盖；
//! 2. **链路抽象**：`RtuLink`（同步 trait，一帧进一帧出）。生产实现 `SerialLink`
//!    包 `serial2::SerialPort`；测试实现 `MockLink` 直接喂字节，因此**全部分支
//!    （正常 / 异常码 / CRC 错 / 超时 / 短帧）都能在不插设备的情况下验证**；
//! 3. **执行体**：配置解析 + `spawn_blocking` 把阻塞串口 IO 挪出 async 线程 +
//!    失败如实上抛（engine 的 `backoff_ms` 接手退避，本节点绝不产生假数据）。
//!
//! 失败语义（与其余采集节点一致）：串口打不开 / 帧超时 / CRC 不符 / 从站异常码
//! 一律 `Err`，engine 打红点并按指数退避重试；恢复后自动连回（短连接，每次
//! poll 重开）。

use std::io;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::error::{FlowError, FlowResult};
use crate::graph::{NodeKind, RuntimeNode};
use crate::registry::{NodeExecutor, TransformOut};

/// 一次读请求允许的最大数量（Modbus 规范：读寄存器 125、读位 2000）。
pub const MAX_QUANTITY_REGISTERS: u16 = 125;
pub const MAX_QUANTITY_BITS: u16 = 2000;
/// 单次读请求最小间隔：防误配把串口打爆（115200 波特下一次读也要数毫秒）。
pub const MIN_PERIOD_MS: u64 = 50;

// ───────────────────────── 帧层（纯函数） ─────────────────────────

/// Modbus CRC16：初值 0xFFFF，反射多项式 0xA001。帧内按**低字节在前**追加。
pub fn crc16(bytes: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for b in bytes {
        crc ^= *b as u16;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xA001;
            } else {
                crc >>= 1;
            }
        }
    }
    crc
}

/// 把 `body`（从站地址 + 功能码 + 数据）补上 CRC，得到可上线的完整帧。
fn with_crc(body: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(body.len() + 2);
    frame.extend_from_slice(body);
    let crc = crc16(body);
    frame.push((crc & 0xFF) as u8);
    frame.push((crc >> 8) as u8);
    frame
}

/// 组读请求帧：`slave | fc | start(hi,lo) | qty(hi,lo) | crc(lo,hi)`。
pub fn build_read_request(slave: u8, fc: u8, start: u16, qty: u16) -> Vec<u8> {
    let mut body = Vec::with_capacity(6);
    body.push(slave);
    body.push(fc);
    body.extend_from_slice(&start.to_be_bytes());
    body.extend_from_slice(&qty.to_be_bytes());
    with_crc(&body)
}

/// 请求的字节数上限（`quantity` 的合法区间）。
pub fn max_quantity(fc: u8) -> u16 {
    match fc {
        0x01 | 0x02 => MAX_QUANTITY_BITS,
        _ => MAX_QUANTITY_REGISTERS,
    }
}

/// 该功能码读 `qty` 个量的数据字节数（不含从站地址/功能码/字节数字段与 CRC）。
fn payload_bytes(fc: u8, qty: u16) -> usize {
    match fc {
        0x01 | 0x02 => (qty as usize + 7) / 8,
        _ => qty as usize * 2,
    }
}

/// 正常应答帧的**总长**（含 CRC）；不支持的功能码返回 `None`。
pub fn expected_len(fc: u8, qty: u16) -> Option<usize> {
    match fc {
        0x01 | 0x02 | 0x03 | 0x04 => Some(1 + 1 + 1 + payload_bytes(fc, qty) + 2),
        _ => None,
    }
}

/// 一次读请求的解析结果。位功能码与寄存器功能码统一到 `registers`（位按 LSB 优先
/// 打包成 u16），另附 `bits` 便于按位消费——这样两种功能码的下游体验一致。
#[derive(Debug, Clone, PartialEq)]
pub struct RtuReadout {
    /// 位功能码（01/02）的逐位结果；寄存器功能码为空。
    pub bits: Vec<bool>,
    /// 寄存器值（位功能码为按 LSB 优先打包后的 u16）。
    pub registers: Vec<u16>,
}

impl RtuReadout {
    /// 首值：寄存器为首个寄存器；位为首位（0/1）。空结果返回 0，与 TCP 版一致。
    pub fn first_value(&self) -> u64 {
        if let Some(v) = self.registers.first() {
            return *v as u64;
        }
        0
    }
}

/// 解析从站应答帧。`slave` / `fc` / `qty` 来自请求，用于校验回显与长度。
///
/// 关键判据（任何一条不符都报错，不"尽量解析"）：
/// 1. 帧长 ≥ 5（异常帧最短）；
/// 2. 从站地址回显一致；
/// 3. 功能码最高位 = 异常应答 → 取 `frame[2]` 作 exception code；
/// 4. 功能码回显一致；
/// 5. 字节数字段与实际数据、与 `qty` 期望三者一致；
/// 6. 末尾两字节 CRC 与重算值一致（低字节在前）。
pub fn parse_reply(frame: &[u8], slave: u8, fc: u8, qty: u16) -> Result<RtuReadout, String> {
    if frame.len() < 5 {
        return Err(format!(
            "应答帧过短：{} 字节（至少 5 字节）",
            frame.len()
        ));
    }
    if frame[0] != slave {
        return Err(format!(
            "从站地址不符：请求 {slave}，应答 {}",
            frame[0]
        ));
    }
    if frame[1] & 0x80 != 0 {
        let code = frame[2];
        let name = match code {
            0x01 => "非法功能码",
            0x02 => "非法数据地址",
            0x03 => "非法数据值",
            0x04 => "从站设备故障",
            0x05 => "确认（处理中）",
            0x06 => "从站忙",
            0x08 => "存储奇偶校验错",
            0x0A => "网关路径不可用",
            0x0B => "网关目标无响应",
            _ => "未定义异常",
        };
        return Err(format!("从站异常响应 0x{code:02X}（{name}）"));
    }
    if frame[1] != fc {
        return Err(format!("功能码不符：请求 0x{fc:02X}，应答 0x{:02X}", frame[1]));
    }
    let byte_count = frame[2] as usize;
    let want_payload = payload_bytes(fc, qty);
    if byte_count != want_payload {
        return Err(format!(
            "字节数不符：应答 {byte_count}，期望 {want_payload}（qty={qty}）"
        ));
    }
    let want_len = 1 + 1 + 1 + byte_count + 2;
    if frame.len() != want_len {
        return Err(format!(
            "帧长不符：应答 {} 字节，期望 {want_len} 字节",
            frame.len()
        ));
    }
    let split = frame.len() - 2;
    let got = u16::from_le_bytes([frame[split], frame[split + 1]]);
    let calc = crc16(&frame[..split]);
    if got != calc {
        return Err(format!("CRC 校验失败：帧内 0x{got:04X}，重算 0x{calc:04X}"));
    }

    let data = &frame[3..split];
    let mut bits = Vec::new();
    let mut registers = Vec::new();
    match fc {
        0x01 | 0x02 => {
            for i in 0..qty as usize {
                let byte = data[i / 8];
                bits.push(byte & (1 << (i % 8)) != 0);
            }
            // 位打包成 u16（LSB 优先），让下游按寄存器处理时也有值可读。
            for chunk in (0..qty as usize).step_by(16) {
                let mut packed: u16 = 0;
                for i in chunk..(chunk + 16).min(qty as usize) {
                    if bits[i] {
                        packed |= 1 << (i - chunk);
                    }
                }
                registers.push(packed);
            }
        }
        0x03 | 0x04 => {
            for i in 0..qty as usize {
                registers.push(u16::from_be_bytes([data[i * 2], data[i * 2 + 1]]));
            }
        }
        other => return Err(format!("不支持的功能码 0x{other:02X}")),
    }
    Ok(RtuReadout { bits, registers })
}

// ───────────────────────── 链路抽象 ─────────────────────────

/// 一帧进一帧出的串行链路。抽成 trait 的目的是让**超时、短帧、异常码、CRC 错**
/// 这些真实故障都能在无设备环境下被验证。
pub trait RtuLink {
    /// 发送请求帧，返回收到的原始字节（可能短于 / 长于期望，交由帧层裁决）。
    fn exchange(&mut self, request: &[u8]) -> io::Result<Vec<u8>>;
}

/// 生产链路：`serial2` 阻塞串口。读长度靠「先读 2 字节头，再按功能码决定剩余」，
/// 因此正常应答与 5 字节异常应答都能收全，不会把异常帧当短帧丢掉。
pub struct SerialLink {
    port: serial2::SerialPort,
}

impl SerialLink {
    pub fn open(
        path: &str,
        baud: u32,
        parity: &str,
        data_bits: u8,
        stop_bits: u8,
        read_timeout: Duration,
    ) -> io::Result<Self> {
        use serial2::{CharSize, Parity, StopBits};

        let parity = match parity.to_ascii_lowercase().as_str() {
            "none" | "" => Parity::None,
            "even" => Parity::Even,
            "odd" => Parity::Odd,
            other => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("parity 非法: {other:?}（可选 none/even/odd）"),
                ))
            }
        };
        let char_size = match data_bits {
            5 => CharSize::Bits5,
            6 => CharSize::Bits6,
            7 => CharSize::Bits7,
            8 => CharSize::Bits8,
            other => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("dataBits 非法: {other}（可选 5/6/7/8）"),
                ))
            }
        };
        let stop = match stop_bits {
            1 => StopBits::One,
            2 => StopBits::Two,
            other => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("stopBits 非法: {other}（可选 1/2）"),
                ))
            }
        };

        let mut port = serial2::SerialPort::open(path, |mut settings: serial2::Settings| {
            settings.set_raw();
            settings.set_baud_rate(baud)?;
            settings.set_char_size(char_size);
            settings.set_parity(parity);
            settings.set_stop_bits(stop);
            Ok(settings)
        })?;
        port.set_read_timeout(read_timeout)?;
        port.set_write_timeout(read_timeout)?;
        // 丢掉上电/上一次轮询残留的半帧，避免首帧 CRC 错。
        let _ = port.discard_input_buffer();
        Ok(Self { port })
    }
}

impl RtuLink for SerialLink {
    fn exchange(&mut self, request: &[u8]) -> io::Result<Vec<u8>> {
        self.port.write_all(request)?;
        self.port.flush()?;

        let mut frame = Vec::with_capacity(256);
        // 头 2 字节：从站地址 + 功能码（异常时最高位为 1）。
        let mut head = [0u8; 2];
        self.port.read_exact(&mut head)?;
        frame.extend_from_slice(&head);

        if head[1] & 0x80 != 0 {
            // 异常应答固定 5 字节：再读 异常码 + CRC(2)。
            let mut tail = [0u8; 3];
            self.port.read_exact(&mut tail)?;
            frame.extend_from_slice(&tail);
            return Ok(frame);
        }

        let mut bc = [0u8; 1];
        self.port.read_exact(&mut bc)?;
        frame.push(bc[0]);
        let mut body = vec![0u8; bc[0] as usize + 2];
        self.port.read_exact(&mut body)?;
        frame.extend_from_slice(&body);
        Ok(frame)
    }
}

// ───────────────────────── 配置解析 ─────────────────────────

fn cfg_str(node: &RuntimeNode, key: &str) -> Option<String> {
    node.config.get(key).and_then(Value::as_str).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn cfg_u64(node: &RuntimeNode, key: &str, default: u64) -> u64 {
    node.config.get(key).and_then(Value::as_f64).map(|v| v.max(0.0) as u64).unwrap_or(default)
}

/// 起始地址：契约是 text（"0"），容忍数字与 `0x` 前缀（与 TCP 版同一判据）。
pub fn start_address(node: &RuntimeNode) -> FlowResult<u16> {
    let raw = match node.config.get("startAddress") {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Null) | None => "0".to_string(),
        Some(other) => {
            return Err(FlowError::Config(format!(
                "startAddress 类型非法：{other}"
            )))
        }
    };
    let hex_body = raw.trim_start_matches("0x").trim_start_matches("0X");
    if hex_body.len() != raw.len() {
        u16::from_str_radix(hex_body, 16)
            .map_err(|_| FlowError::Config(format!("startAddress 非法: {raw:?}")))
    } else {
        raw.parse::<u16>()
            .map_err(|_| FlowError::Config(format!("startAddress 非法: {raw:?}")))
    }
}

/// 功能码：只接受 01/02（读位）与 03/04（读寄存器）。
pub fn function_code(node: &RuntimeNode) -> FlowResult<u8> {
    let fc = cfg_u64(node, "functionCode", 4) as u8;
    match fc {
        1 | 2 | 3 | 4 => Ok(fc),
        other => Err(FlowError::Config(format!(
            "functionCode 非法: {other}（可选 1/2/3/4）"
        ))),
    }
}

/// 一次性读的完整参数（打开串口所需的一切）。
#[derive(Debug, Clone)]
pub struct RtuParams {
    pub port: String,
    pub baud: u32,
    pub parity: String,
    pub data_bits: u8,
    pub stop_bits: u8,
    pub slave: u8,
    pub fc: u8,
    pub start: u16,
    pub qty: u16,
    pub timeout_ms: u64,
}

impl RtuParams {
    pub fn from_node(node: &RuntimeNode) -> FlowResult<Self> {
        let port = cfg_str(node, "serialPort").ok_or_else(|| {
            FlowError::Config("serialPort 未配置（例：/dev/ttyUSB0 或 COM3）".into())
        })?;
        let slave = cfg_u64(node, "slaveId", 1);
        if slave == 0 || slave > 247 {
            return Err(FlowError::Config(format!(
                "slaveId 超出范围: {slave}（1–247）"
            )));
        }
        let fc = function_code(node)?;
        let qty = cfg_u64(node, "quantity", 1) as u16;
        let max = max_quantity(fc);
        if qty == 0 || qty > max {
            return Err(FlowError::Config(format!(
                "quantity 超出范围: {qty}（功能码 0x{fc:02X} 允许 1–{max}）"
            )));
        }
        Ok(Self {
            port,
            baud: cfg_u64(node, "baudRate", 9600).max(1) as u32,
            parity: cfg_str(node, "parity").unwrap_or_else(|| "none".into()),
            data_bits: cfg_u64(node, "dataBits", 8) as u8,
            stop_bits: cfg_u64(node, "stopBits", 1) as u8,
            slave: slave as u8,
            fc,
            start: start_address(node)?,
            qty,
            timeout_ms: cfg_u64(node, "timeout", 1000).clamp(50, 60_000),
        })
    }

    pub fn open_link(&self) -> io::Result<SerialLink> {
        SerialLink::open(
            &self.port,
            self.baud,
            &self.parity,
            self.data_bits,
            self.stop_bits,
            Duration::from_millis(self.timeout_ms),
        )
    }

    /// 组帧 + 交换 + 解析。链路由调用方给，便于测试注入。
    ///
    /// 三类失败各有明确文案，不互相掩盖：链路 IO → 「串口读写失败」；
    /// 帧不合法 → 「应答不合法」并打印**收到的原始字节**（现场排查全靠这一行）；
    /// 从站异常码 → 「应答不合法（…）：从站异常响应 0x…（非法数据地址）」。
    pub fn read_once(&self, link: &mut dyn RtuLink) -> FlowResult<RtuReadout> {
        let req = build_read_request(self.slave, self.fc, self.start, self.qty);
        let frame = link.exchange(&req).map_err(|e| {
            FlowError::Runtime(format!(
                "串口读写失败 {}（slave={} fc=0x{:02X} addr={} qty={}）：{e}",
                self.port, self.slave, self.fc, self.start, self.qty
            ))
        })?;
        parse_reply(&frame, self.slave, self.fc, self.qty).map_err(|why| {
            FlowError::Runtime(format!(
                "Modbus RTU {} 应答不合法（收到 {}）：{why}",
                self.port_describe(),
                hex_frame(&frame)
            ))
        })
    }

    fn port_describe(&self) -> String {
        format!("{}@{}", self.port, self.baud)
    }
}

fn hex_frame(frame: &[u8]) -> String {
    frame
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// 把一次读结果转成消息对象：与 `idaq-modbus-tcp-in` 同构。
pub fn message_of(p: &RtuParams, out: &RtuReadout, ts: u64) -> Value {
    let mut msg = json!({
        "value": out.first_value(),
        "registers": out.registers,
        "unitId": p.slave,
        "address": p.start,
        "ts": ts,
        "functionCode": p.fc,
        "port": p.port,
    });
    if !out.bits.is_empty() {
        msg["bits"] = json!(out.bits);
    }
    msg
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// ───────────────────────── 执行体 ─────────────────────────

pub struct ModbusRtuInExec;

#[async_trait]
impl NodeExecutor for ModbusRtuInExec {
    fn handles(&self) -> &'static str {
        "idaq-modbus-rtu-in"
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
        let params = RtuParams::from_node(node)?;
        let job = params.clone();
        // 串口是阻塞设备：整个「开端口 → 写 → 读 → 关」放进阻塞线程池，
        // 不占 async worker；超时由 read_timeout 保证，不会永久挂住。
        let out = tokio::task::spawn_blocking(move || {
            let mut link = job
                .open_link()
                .map_err(|e| FlowError::Runtime(format!("串口打开失败 {}：{e}", job.port)))?;
            job.read_once(&mut link)
        })
        .await
        .map_err(|e| FlowError::Runtime(format!("串口任务异常退出：{e}")))??;
        Ok(message_of(&params, &out, now_ms()))
    }

    fn transform(&self, _node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
        // 源节点不该收到入站消息；收到就透传（与 modbus-tcp-in 一致）。
        Ok(TransformOut::Value(payload))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Map;
    use std::collections::HashMap;

    fn node(cfg: Value) -> RuntimeNode {
        RuntimeNode {
            id: "rtu1".into(),
            kind: NodeKind::Inject,
            wires: vec![vec![]],
            config: cfg.as_object().cloned().unwrap_or_else(Map::new),
            deps: HashMap::new(),
        }
    }

    fn params(cfg: Value) -> RtuParams {
        RtuParams::from_node(&node(cfg)).expect("配置应可解析")
    }

    /// 回放预置应答的链路：既能喂合法帧，也能制造 IO 失败（超时/断线）。
    struct MockLink {
        reply: Result<Vec<u8>, std::io::ErrorKind>,
        seen: Vec<u8>,
        calls: usize,
    }

    impl MockLink {
        fn ok(bytes: &[u8]) -> Self {
            Self {
                reply: Ok(bytes.to_vec()),
                seen: Vec::new(),
                calls: 0,
            }
        }
        fn fail(kind: std::io::ErrorKind) -> Self {
            Self {
                reply: Err(kind),
                seen: Vec::new(),
                calls: 0,
            }
        }
    }

    impl RtuLink for MockLink {
        fn exchange(&mut self, request: &[u8]) -> io::Result<Vec<u8>> {
            self.calls += 1;
            self.seen = request.to_vec();
            match &self.reply {
                Ok(v) => Ok(v.clone()),
                Err(k) => Err(io::Error::new(*k, "mock failure")),
            }
        }
    }

    // Modicon Modbus 协议手册的经典示例：请求帧的 CRC 必须一字不差。
    #[test]
    fn crc_matches_modicon_manual_vectors() {
        assert_eq!(crc16(&[0x01, 0x03, 0x00, 0x00, 0x00, 0x0A]), 0xCDC5);
        assert_eq!(crc16(&[0x11, 0x03, 0x00, 0x6B, 0x00, 0x03]), 0x8776);
        assert_eq!(crc16(&[0x01, 0x06, 0x00, 0x01, 0x00, 0x17]), 0x0498);
        assert_eq!(crc16(&[0x01, 0x01, 0x00, 0x00, 0x00, 0x08]), 0xCC3D);
    }

    #[test]
    fn request_frame_is_byte_exact() {
        // 低字节在前：C5 CD / 76 87 是手册原文。
        assert_eq!(
            build_read_request(0x01, 0x03, 0x0000, 10),
            vec![0x01, 0x03, 0x00, 0x00, 0x00, 0x0A, 0xC5, 0xCD]
        );
        assert_eq!(
            build_read_request(0x11, 0x03, 0x006B, 3),
            vec![0x11, 0x03, 0x00, 0x6B, 0x00, 0x03, 0x76, 0x87]
        );
    }

    #[test]
    fn expected_len_covers_registers_bits_and_rejects_unknown_fc() {
        assert_eq!(expected_len(0x03, 10), Some(1 + 1 + 1 + 20 + 2));
        assert_eq!(expected_len(0x04, 1), Some(7));
        assert_eq!(expected_len(0x01, 8), Some(1 + 1 + 1 + 1 + 2));
        assert_eq!(expected_len(0x02, 9), Some(1 + 1 + 1 + 2 + 2));
        assert_eq!(expected_len(0x06, 1), None, "写功能码不是采集节点的事");
    }

    #[test]
    fn parse_registers_reply() {
        // 01 03 04 00 64 01 2C BB A1：两个寄存器 100 / 300。
        let frame = [0x01, 0x03, 0x04, 0x00, 0x64, 0x01, 0x2C, 0xBB, 0xA1];
        let out = parse_reply(&frame, 0x01, 0x03, 2).expect("合法应答");
        assert_eq!(out.registers, vec![100, 300]);
        assert!(out.bits.is_empty());
        assert_eq!(out.first_value(), 100);
    }

    #[test]
    fn parse_bits_reply_packs_lsb_first() {
        // 01 01 02 A5 91 03 00：10 位，字节 A5=1010_0101、91=1001_0001（取低 2 位），
        // CRC 低字节在前（crc16("01 01 02 A5 91") = 0x0003）。
        let frame = [0x01, 0x01, 0x02, 0xA5, 0x91, 0x03, 0x00];
        let out = parse_reply(&frame, 0x01, 0x01, 10).expect("合法应答");
        assert_eq!(
            out.bits,
            vec![true, false, true, false, false, true, false, true, true, false],
            "LSB 优先：A5 的 8 位 + 91 的低 2 位"
        );
        assert_eq!(
            out.registers,
            vec![0x01A5],
            "10 位打包成一个 u16（LSB 优先），下游按寄存器处理时也有值"
        );
        assert_eq!(out.first_value(), 0x01A5, "打包值即 value");
    }

    #[test]
    fn parse_reports_slave_exception_with_readable_name() {
        // 01 83 02 C0 F1：功能码最高位置 1 → 异常 0x02（非法数据地址）。
        let frame = [0x01, 0x83, 0x02, 0xC0, 0xF1];
        let err = parse_reply(&frame, 0x01, 0x03, 1).unwrap_err();
        assert!(err.contains("非法数据地址"), "{err}");
        assert!(err.contains("0x02"), "{err}");
    }

    #[test]
    fn parse_rejects_field_mismatches() {
        let good = [0x01, 0x03, 0x04, 0x00, 0x64, 0x01, 0x2C, 0xBB, 0xA1];

        let mut bad_crc = good;
        bad_crc[8] = 0x00;
        assert!(parse_reply(&bad_crc, 0x01, 0x03, 2)
            .unwrap_err()
            .contains("CRC 校验失败"));

        assert!(parse_reply(&good, 0x02, 0x03, 2)
            .unwrap_err()
            .contains("从站地址不符"));
        assert!(parse_reply(&good, 0x01, 0x04, 2)
            .unwrap_err()
            .contains("功能码不符"));
        assert!(parse_reply(&good, 0x01, 0x03, 3)
            .unwrap_err()
            .contains("字节数不符"));
        assert!(parse_reply(&good[..6], 0x01, 0x03, 2)
            .unwrap_err()
            .contains("帧长不符"));
        assert!(parse_reply(&good[..3], 0x01, 0x03, 2)
            .unwrap_err()
            .contains("过短"));
    }

    #[test]
    fn read_once_sends_expected_request_and_returns_values() {
        let p = params(json!({
            "type": "idaq-modbus-rtu-in",
            "serialPort": "/dev/ttyUSB0",
            "baudRate": 19200,
            "parity": "even",
            "dataBits": 7,
            "stopBits": 2,
            "slaveId": 0x11,
            "functionCode": 3,
            "startAddress": "0x6B",
            "quantity": 3,
            "period": 2000,
            "timeout": 800
        }));
        assert_eq!(p.slave, 0x11);
        assert_eq!(p.baud, 19200);
        assert_eq!(p.parity, "even");
        assert_eq!(p.data_bits, 7);
        assert_eq!(p.stop_bits, 2);
        assert_eq!(p.start, 0x6B);
        assert_eq!(p.qty, 3);
        assert_eq!(p.timeout_ms, 800);

        // 手册示例的应答：slave 0x11 fc 03 bytecount 06, 数据 0x02 0x2B / 0x00 0x00 / 0x00 0x64
        let mut body = vec![0x11, 0x03, 0x06, 0x02, 0x2B, 0x00, 0x00, 0x00, 0x64];
        let crc = crc16(&body);
        body.push((crc & 0xFF) as u8);
        body.push((crc >> 8) as u8);

        let mut link = MockLink::ok(&body);
        let out = p.read_once(&mut link).expect("读成功");
        assert_eq!(link.calls, 1);
        assert_eq!(link.seen, build_read_request(0x11, 0x03, 0x6B, 3));
        assert_eq!(out.registers, vec![0x022B, 0x0000, 0x0064]);
        assert_eq!(out.first_value(), 0x022B);
    }

    #[test]
    fn read_once_maps_link_io_error_to_runtime_error() {
        let p = params(json!({
            "type": "idaq-modbus-rtu-in",
            "serialPort": "/dev/ttyUSB9",
            "slaveId": 1,
            "functionCode": 4,
            "quantity": 2
        }));
        let mut link = MockLink::fail(io::ErrorKind::TimedOut);
        let err = p.read_once(&mut link).unwrap_err();
        assert!(matches!(err, FlowError::Runtime(_)), "{err}");
        assert!(err.to_string().contains("/dev/ttyUSB9"), "{err}");
        assert!(err.to_string().contains("串口读写失败"), "{err}");
    }

    #[test]
    fn read_once_reports_illegal_reply_with_raw_bytes() {
        let p = params(json!({
            "type": "idaq-modbus-rtu-in",
            "serialPort": "/dev/ttyUSB0",
            "slaveId": 1,
            "functionCode": 3,
            "quantity": 1
        }));
        // 应答被电磁干扰截断：只有 5 字节但声称 2 字节数据。
        let mut link = MockLink::ok(&[0x01, 0x03, 0x02, 0x00]);
        let err = p.read_once(&mut link).unwrap_err();
        let text = err.to_string();
        assert!(text.contains("应答不合法"), "{text}");
        assert!(text.contains("01 03 02 00"), "必须打印收到的原始字节: {text}");
    }

    #[test]
    fn params_reject_bad_config() {
        let missing_port = RtuParams::from_node(&node(json!({"type":"idaq-modbus-rtu-in"})))
            .unwrap_err()
            .to_string();
        assert!(missing_port.contains("serialPort"), "{missing_port}");

        for (cfg, hint) in [
            (json!({"serialPort":"/dev/x","slaveId":0}), "slaveId"),
            (json!({"serialPort":"/dev/x","slaveId":248}), "slaveId"),
            (json!({"serialPort":"/dev/x","functionCode":6}), "functionCode"),
            (json!({"serialPort":"/dev/x","functionCode":3,"quantity":0}), "quantity"),
            (json!({"serialPort":"/dev/x","functionCode":3,"quantity":126}), "quantity"),
            (json!({"serialPort":"/dev/x","functionCode":1,"quantity":2001}), "quantity"),
            (json!({"serialPort":"/dev/x","startAddress":"zz"}), "startAddress"),
        ] {
            let err = RtuParams::from_node(&node(cfg.clone()))
                .unwrap_err()
                .to_string();
            assert!(err.contains(hint), "cfg={cfg} 期望提示 {hint}，实得 {err}");
        }
    }

    #[test]
    fn io_period_follows_period_with_floor() {
        let exec = ModbusRtuInExec;
        assert_eq!(
            exec.io_period_ms(&node(json!({"type":"idaq-modbus-rtu-in","period":1000}))),
            Some(1000)
        );
        assert_eq!(
            exec.io_period_ms(&node(json!({"type":"idaq-modbus-rtu-in","period":1}))),
            Some(MIN_PERIOD_MS),
            "下限防误配打爆串口"
        );
        assert_eq!(
            exec.io_period_ms(&node(json!({"type":"idaq-modbus-rtu-in"}))),
            None,
            "未配置周期则不进 IO 循环"
        );
    }

    #[test]
    fn message_shape_matches_tcp_variant() {
        let p = params(json!({
            "type": "idaq-modbus-rtu-in",
            "serialPort": "/dev/ttyUSB0",
            "slaveId": 3,
            "functionCode": 3,
            "startAddress": "16",
            "quantity": 2
        }));
        let out = RtuReadout {
            bits: vec![],
            registers: vec![7, 8],
        };
        let msg = message_of(&p, &out, 1_766_000_000_000);
        for key in ["value", "registers", "unitId", "address", "ts"] {
            assert!(msg.get(key).is_some(), "与 modbus-tcp-in 同构缺少 {key}");
        }
        assert_eq!(msg["value"], json!(7));
        assert_eq!(msg["unitId"], json!(3));
        assert_eq!(msg["address"], json!(16));
        assert_eq!(msg["registers"], json!([7, 8]));
        assert!(msg.get("bits").is_none(), "寄存器读不该带 bits");

        let bit_out = RtuReadout {
            bits: vec![true, false],
            registers: vec![1],
        };
        let bit_msg = message_of(&p, &bit_out, 0);
        assert_eq!(bit_msg["bits"], json!([true, false]));
    }

    #[test]
    fn open_link_validates_serial_settings_before_touching_device() {
        // 非法 parity / dataBits / stopBits 必须在打开设备前就被拒（错误种类 InvalidInput）。
        for (parity, data_bits, stop_bits, hint) in [
            ("mark", 8u8, 1u8, "parity"),
            ("none", 9, 1, "dataBits"),
            ("none", 8, 3, "stopBits"),
        ] {
            let err = SerialLink::open(
                "/dev/definitely-not-a-port",
                9600,
                parity,
                data_bits,
                stop_bits,
                Duration::from_millis(100),
            )
            .err()
            .expect("应报错");
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
            assert!(err.to_string().contains(hint), "{hint} -> {err}");
        }
    }

    #[tokio::test]
    async fn poll_fails_loudly_on_unopenable_port() {
        // 真实路径不存在：poll 必须抛错（engine 退避 + 红点），绝不产出假数据。
        let exec = ModbusRtuInExec;
        let err = exec
            .poll(&node(json!({
                "type": "idaq-modbus-rtu-in",
                "serialPort": "/dev/idaq-no-such-port",
                "slaveId": 1,
                "functionCode": 3,
                "quantity": 1
            })))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("串口打开失败"), "{err}");
    }
}