//! 北向上报：Kafka 生产执行器（编号 61，`idaq-kafka-out`）。
//!
//! 语义（对齐能力目录 `idaq-kafka-out`，入 1 出 0）：
//! - 汇节点：收上游消息 → 生产到 `topic`，上游消息原文不改写（debug 回读仍可见）；
//! - 连接参数从 deps 里引用的 `idaq-broker-config` 读（host / port），也允许节点上直接写
//!   `brokers`（`h1:9092,h2:9092`）；多台 broker 依次尝试，第一个连上的当引导节点；
//! - **真 Kafka 线协议**（不引 librdkafka/rdkafka 原生依赖）：
//!   `Metadata(v1)` 查 topic 分区与 leader → 连 leader 发 `Produce(v1)` +
//!   `MessageSet(magic 1, CRC32-IEEE)`；`acks=0` 不等回执（如实上报「无回执」）；
//! - `batchSize`：入站 `payload` 是数组时，一次 Produce 请求最多打 `batchSize` 条消息
//!   （同一 partition 的 MessageSet 内多条），不是逐条发 N 次请求；
//! - 失败一律 `FlowError::Runtime`（网络/对端协议不合法，环境故障）或
//!   `FlowError::Config`（用户写错），由 engine 退避重试；本节点不自持重连状态机。
//!
//! 为什么手写协议：`rdkafka` 要 librdkafka C 库、`kafka` crate 依赖 tokio 之外的一堆
//! 组件且不在离线缓存里。这里只实现「查元数据 + 单分区生产」这一条最小充分路径，
//! 字节格式按 Kafka 协议文档（Metadata v1 / Produce v1 / MessageSet magic 1）逐字段构造，
//! 由单测用字节向量与 mock broker 双向验证。

use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::error::{FlowError, FlowResult};
use crate::graph::{NodeKind, RuntimeNode};
use crate::registry::{NodeExecutor, TransformOut};

/// 单次 Produce 请求最多带多少条消息（`batchSize` 上限，防一次请求超大）。
pub const MAX_BATCH: usize = 1000;
/// 缺省请求超时（毫秒）：Metadata + Produce 各自独立计时。
pub const DEFAULT_TIMEOUT_MS: u64 = 5000;
const MESSAGE_MAGIC_V1: u8 = 1;

// ───────────────────────── CRC32-IEEE（MessageSet 的 crc 字段）─────────────────────────

/// CRC32 IEEE 802.3（多项式 0xEDB88320，反射）。Kafka MessageSet v0/v1 的 `crc` 就是这个。
pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for byte in data {
        crc ^= *byte as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

// ───────────────────────── 编码助手（大端，Kafka 全部大端）─────────────────────────

fn put_i16(out: &mut Vec<u8>, v: i16) {
    out.extend_from_slice(&v.to_be_bytes());
}
fn put_i32(out: &mut Vec<u8>, v: i32) {
    out.extend_from_slice(&v.to_be_bytes());
}
fn put_i64(out: &mut Vec<u8>, v: i64) {
    out.extend_from_slice(&v.to_be_bytes());
}
#[cfg_attr(not(test), allow(dead_code))]
fn put_bool(out: &mut Vec<u8>, v: bool) {
    out.push(if v { 1 } else { 0 });
}
/// Kafka 的「string」= int16 长度 + UTF-8；长度 -1 表示 null。
fn put_string(out: &mut Vec<u8>, s: &str) {
    put_i16(out, s.len() as i16);
    out.extend_from_slice(s.as_bytes());
}
#[cfg_attr(not(test), allow(dead_code))]
fn put_nullable_string(out: &mut Vec<u8>, s: Option<&str>) {
    match s {
        Some(v) => put_string(out, v),
        None => put_i16(out, -1),
    }
}
/// Kafka 的「bytes」= int32 长度 + 原始字节；长度 -1 表示 null。
fn put_bytes(out: &mut Vec<u8>, b: Option<&[u8]>) {
    match b {
        Some(v) => {
            put_i32(out, v.len() as i32);
            out.extend_from_slice(v);
        }
        None => put_i32(out, -1),
    }
}
fn put_array_len(out: &mut Vec<u8>, n: usize) {
    put_i32(out, n as i32);
}

// ───────────────────────── 解码助手 ─────────────────────────

/// 大端游标读取器：越界一律报「响应被截断」，不静默取 0。
pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }
    pub fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }
    fn take(&mut self, n: usize) -> FlowResult<&'a [u8]> {
        if self.remaining() < n {
            return Err(FlowError::Runtime(format!(
                "Kafka 响应被截断：还需 {n} 字节，实剩 {}",
                self.remaining()
            )));
        }
        let out = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(out)
    }
    pub fn i8(&mut self) -> FlowResult<i8> {
        Ok(self.take(1)?[0] as i8)
    }
    pub fn i16(&mut self) -> FlowResult<i16> {
        let b = self.take(2)?;
        Ok(i16::from_be_bytes([b[0], b[1]]))
    }
    pub fn i32(&mut self) -> FlowResult<i32> {
        let b = self.take(4)?;
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    pub fn i64(&mut self) -> FlowResult<i64> {
        let b = self.take(8)?;
        Ok(i64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
    pub fn bool(&mut self) -> FlowResult<bool> {
        Ok(self.i8()? != 0)
    }
    pub fn string(&mut self) -> FlowResult<String> {
        let len = self.i16()?;
        if len < 0 {
            return Ok(String::new());
        }
        let b = self.take(len as usize)?;
        Ok(String::from_utf8_lossy(b).to_string())
    }
    pub fn nullable_string(&mut self) -> FlowResult<Option<String>> {
        let len = self.i16()?;
        if len < 0 {
            return Ok(None);
        }
        let b = self.take(len as usize)?;
        Ok(Some(String::from_utf8_lossy(b).to_string()))
    }
    /// 数组长度：负数（通常 -1 = null 数组）一律折成 0，避免上层再判 null。
    pub fn array_len(&mut self) -> FlowResult<usize> {
        let n = self.i32()?;
        Ok(if n < 0 { 0 } else { n as usize })
    }
}

// ───────────────────────── Metadata(v1) ─────────────────────────

/// 请求帧封装：`[size i32][api_key i16][api_version i16][correlation_id i32][client_id string][body]`。
/// size 覆盖 header 之后到 body 末尾的全部字节（Kafka 帧格式，size 在最前）。
fn frame(api_key: i16, api_version: i16, correlation_id: i32, client_id: &str, body: &[u8]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(body.len() + client_id.len() + 10);
    put_i16(&mut payload, api_key);
    put_i16(&mut payload, api_version);
    put_i32(&mut payload, correlation_id);
    put_string(&mut payload, client_id);
    payload.extend_from_slice(body);

    let mut out = Vec::with_capacity(payload.len() + 4);
    put_i32(&mut out, payload.len() as i32);
    out.extend_from_slice(&payload);
    out
}

/// Metadata 请求（api_key=3, version=1）。只查一个 topic，最省字节。
/// body 只有 topics 数组；client_id 属于请求头，不进 body。
pub fn build_metadata_request(correlation_id: i32, client_id: &str, topic: &str) -> Vec<u8> {
    let mut body = Vec::new();
    put_array_len(&mut body, 1);
    put_string(&mut body, topic);
    frame(3, 1, correlation_id, client_id, &body)
}

/// Metadata 应答里我们真正需要的东西：分区 → (leader 节点, 错误码)。
#[derive(Debug, Clone, PartialEq)]
pub struct MetadataTopic {
    pub error_code: i16,
    pub partitions: Vec<MetadataPartition>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MetadataPartition {
    pub partition: i32,
    pub leader: i32,
    pub error_code: i16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MetadataResponse {
    pub correlation_id: i32,
    pub brokers: Vec<Broker>,
    pub controller_id: i32,
    pub topics: Vec<MetadataTopic>,
    pub topic_name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Broker {
    pub node_id: i32,
    pub host: String,
    pub port: i32,
}

/// 解析 Metadata(v1) 应答。逐层按协议字段顺序读，任何截断/结构不符都如实报错。
pub fn parse_metadata_response(buf: &[u8]) -> FlowResult<MetadataResponse> {
    let mut r = Reader::new(buf);
    let correlation_id = r.i32()?;
    let broker_n = r.array_len()?;
    let mut brokers = Vec::with_capacity(broker_n);
    for _ in 0..broker_n {
        let node_id = r.i32()?;
        let host = r.string()?;
        let port = r.i32()?;
        let _rack = r.nullable_string()?; // v1 起才有 rack
        brokers.push(Broker {
            node_id,
            host,
            port,
        });
    }
    let controller_id = r.i32()?;
    let topic_n = r.array_len()?;
    let mut topics = Vec::with_capacity(topic_n);
    for _ in 0..topic_n {
        let error_code = r.i16()?;
        let _name = r.string()?;
        let _is_internal = r.bool()?;
        let part_n = r.array_len()?;
        let mut partitions = Vec::with_capacity(part_n);
        for _ in 0..part_n {
            let p_error = r.i16()?;
            let partition = r.i32()?;
            let leader = r.i32()?;
            let replica_n = r.array_len()?;
            for _ in 0..replica_n {
                let _ = r.i32()?;
            }
            let isr_n = r.array_len()?;
            for _ in 0..isr_n {
                let _ = r.i32()?;
            }
            partitions.push(MetadataPartition {
                partition,
                leader,
                error_code: p_error,
            });
        }
        topics.push(MetadataTopic {
            error_code,
            partitions,
        });
    }
    Ok(MetadataResponse {
        correlation_id,
        brokers,
        controller_id,
        topics,
        topic_name: String::new(),
    })
}

// ───────────────────────── Produce(v1) + MessageSet(magic 1) ─────────────────────────

/// 一条待生产的消息（key/value 都按 null 表示）。
pub struct KafkaMessage<'a> {
    pub key: Option<&'a [u8]>,
    pub value: &'a [u8],
    pub timestamp_ms: i64,
}

/// 组装单条 MessageSet v1 消息（offset 固定 0，由 broker 分配）：
/// `crc(i32) magic(i8) attributes(i8) timestamp(i64) key(bytes) value(bytes)`，
/// crc 覆盖 magic 之后的全部字节。
pub fn encode_message(msg: &KafkaMessage<'_>) -> Vec<u8> {
    let mut tail = Vec::with_capacity(msg.value.len() + 32);
    tail.push(MESSAGE_MAGIC_V1);
    tail.push(0); // attributes：无压缩、非事务
    put_i64(&mut tail, msg.timestamp_ms);
    put_bytes(&mut tail, msg.key);
    put_bytes(&mut tail, Some(msg.value));

    let crc = crc32_ieee(&tail);
    let mut out = Vec::with_capacity(tail.len() + 4);
    put_i32(&mut out, crc as i32);
    out.extend_from_slice(&tail);
    out
}

/// 把多条消息包成一个 MessageSet（每条前加 offset int64 + message_size int32）。
pub fn encode_message_set(msgs: &[KafkaMessage<'_>]) -> Vec<u8> {
    let mut out = Vec::new();
    for msg in msgs {
        let body = encode_message(msg);
        put_i64(&mut out, 0); // 生产请求的 offset 由 broker 覆盖
        put_i32(&mut out, body.len() as i32);
        out.extend_from_slice(&body);
    }
    out
}

/// Produce 请求（api_key=0, version=1）。
pub fn build_produce_request(
    correlation_id: i32,
    client_id: &str,
    acks: i16,
    timeout_ms: i32,
    topic: &str,
    partition: i32,
    message_set: &[u8],
) -> Vec<u8> {
    let mut body = Vec::new();
    put_i16(&mut body, acks);
    put_i32(&mut body, timeout_ms);
    put_array_len(&mut body, 1); // 一个 topic
    put_string(&mut body, topic);
    put_array_len(&mut body, 1); // 一个 partition
    put_i32(&mut body, partition);
    put_bytes(&mut body, Some(message_set));
    frame(0, 1, correlation_id, client_id, &body)
}

/// Produce 应答里单个分区的结果。
#[derive(Debug, Clone, PartialEq)]
pub struct ProducePartitionResult {
    pub partition: i32,
    pub error_code: i16,
    pub base_offset: i64,
    pub log_append_time: i64,
}

/// 解析 Produce(v1) 应答：`responses[topic][partition] → {error_code, base_offset, log_append_time}`。
pub fn parse_produce_response(buf: &[u8]) -> FlowResult<(i32, Vec<ProducePartitionResult>)> {
    let mut r = Reader::new(buf);
    let correlation_id = r.i32()?;
    let topic_n = r.array_len()?;
    let mut out = Vec::new();
    for _ in 0..topic_n {
        let _topic = r.string()?;
        let part_n = r.array_len()?;
        for _ in 0..part_n {
            let partition = r.i32()?;
            let error_code = r.i16()?;
            let base_offset = r.i64()?;
            let log_append_time = r.i64()?;
            out.push(ProducePartitionResult {
                partition,
                error_code,
                base_offset,
                log_append_time,
            });
        }
    }
    Ok((correlation_id, out))
}

// ───────────────────────── 错误码文案 ─────────────────────────

/// Kafka 错误码 → 中文说明（覆盖到常见北向生产故障，其余给码值）。
pub fn error_text(code: i16) -> &'static str {
    match code {
        0 => "无错误",
        -1 => "服务端未知错误",
        1 => "offset 越界",
        3 => "topic 或分区不存在",
        5 => "leader 未就绪",
        6 => "该节点不是该分区的 leader",
        7 => "请求超时",
        9 => "副本不足",
        10 => "消息体过大（超过 broker 上限）",
        17 => "topic 名非法",
        18 => "记录批次损坏（CRC 不符）",
        19 => "非法的 required_acks",
        29 => "topic 未授权（ACL 拒绝）",
        35 => "broker 不支持该协议版本",
        36 => "topic 已存在",
        _ => "未定义的 Kafka 错误",
    }
}

fn check_error(code: i16, peer: &str, what: &str) -> FlowResult<()> {
    if code == 0 {
        return Ok(());
    }
    Err(FlowError::Runtime(format!(
        "Kafka {what}失败（{peer}）：错误码 {code}（{}）",
        error_text(code)
    )))
}

// ───────────────────────── 配置解析 ─────────────────────────

/// broker 地址：`host:port` 或纯 `host`（缺省 9092）。
pub fn parse_broker(entry: &str) -> FlowResult<(String, u16)> {
    let entry = entry.trim();
    if entry.is_empty() {
        return Err(FlowError::Config("Kafka broker 地址为空".into()));
    }
    // IPv6 字面量：[::1]:9092
    if let Some(rest) = entry.strip_prefix('[') {
        if let Some(idx) = rest.find(']') {
            let host = rest[..idx].to_string();
            let port = rest[idx + 1..]
                .strip_prefix(':')
                .map(|p| p.parse::<u16>())
                .transpose()
                .map_err(|_| FlowError::Config(format!("Kafka broker 端口非法：{entry}")))?
                .unwrap_or(9092);
            return Ok((host, port));
        }
        return Err(FlowError::Config(format!("Kafka broker 地址非法：{entry}")));
    }
    match entry.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') => {
            let port = port
                .parse::<u16>()
                .map_err(|_| FlowError::Config(format!("Kafka broker 端口非法：{entry}")))?;
            Ok((host.to_string(), port))
        }
        _ => Ok((entry.to_string(), 9092)),
    }
}

/// `brokers` 允许三种写法：逗号/分号分隔字符串、JSON 数组、字符串数组。
pub fn brokers_of(node: &RuntimeNode) -> FlowResult<Vec<(String, u16)>> {
    let raw = node.config.get("brokers");
    let mut out = Vec::new();
    match raw {
        Some(Value::Array(items)) => {
            for item in items {
                let text = crate::executors::db_common::scalar_text_of(item).ok_or_else(|| {
                    FlowError::Config("Kafka brokers 数组里出现非标量元素".into())
                })?;
                out.push(parse_broker(&text)?);
            }
        }
        Some(value) => {
            let text = crate::executors::db_common::scalar_text_of(value)
                .ok_or_else(|| FlowError::Config("Kafka brokers 字段不是字符串".into()))?;
            for part in text.split([',', ';', '\n']).map(str::trim) {
                if !part.is_empty() {
                    out.push(parse_broker(part)?);
                }
            }
        }
        None => {
            // 没写 brokers → 退回 deps 里的 idaq-broker-config（host/port）
            if let Some(dep) = node.deps.values().next() {
                let host = dep
                    .get("host")
                    .and_then(Value::as_str)
                    .unwrap_or("127.0.0.1")
                    .to_string();
                let port = dep.get("port").and_then(Value::as_f64).unwrap_or(9092.0) as u16;
                out.push((host, port));
            }
        }
    }
    if out.is_empty() {
        return Err(FlowError::Config(
            "Kafka brokers 未配置（写出 host:9092，或引用 idaq-broker-config）".into(),
        ));
    }
    Ok(out)
}

/// `acks`：接受 `0`/`1`/`-1`（数字或字符串），也接受 `all`/`none`/`leader`。
pub fn acks_of(node: &RuntimeNode) -> FlowResult<i16> {
    let raw = node.config.get("acks");
    match raw {
        None => Ok(1),
        Some(value) => {
            if let Some(n) = value.as_i64() {
                return match n {
                    -1 | 0 | 1 => Ok(n as i16),
                    _ => Err(FlowError::Config(format!(
                        "Kafka acks 只能是 -1/0/1，收到 {n}"
                    ))),
                };
            }
            if let Some(s) = value.as_str() {
                return match s.trim().to_ascii_lowercase().as_str() {
                    "-1" | "all" => Ok(-1),
                    "0" | "none" => Ok(0),
                    "1" | "leader" => Ok(1),
                    other => Err(FlowError::Config(format!(
                        "Kafka acks 只能是 -1/0/1（或 all/none/leader），收到 {other}"
                    ))),
                };
            }
            Err(FlowError::Config("Kafka acks 字段类型不支持".into()))
        }
    }
}

fn timeout_ms_of(node: &RuntimeNode) -> u64 {
    node.config
        .get("timeout")
        .and_then(Value::as_u64)
        .filter(|ms| *ms > 0)
        .unwrap_or(DEFAULT_TIMEOUT_MS)
}

fn batch_size_of(node: &RuntimeNode) -> usize {
    let n = node
        .config
        .get("batchSize")
        .and_then(Value::as_u64)
        .unwrap_or(1) as usize;
    n.clamp(1, MAX_BATCH)
}

fn topic_of(node: &RuntimeNode) -> FlowResult<String> {
    let topic = node
        .config
        .get("topic")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if topic.is_empty() {
        return Err(FlowError::Config("Kafka topic 未配置".into()));
    }
    Ok(topic.to_string())
}

// ───────────────────────── 连接与请求往返 ─────────────────────────

async fn connect(
    host: &str,
    port: u16,
    timeout: Duration,
) -> FlowResult<TcpStream> {
    let addr = format!("{host}:{port}");
    let stream = tokio::time::timeout(timeout, TcpStream::connect(&addr))
        .await
        .map_err(|_| {
            FlowError::Runtime(format!(
                "Kafka 连接超时 {addr}（{}ms）",
                timeout.as_millis()
            ))
        })?
        .map_err(|e| FlowError::Runtime(format!("Kafka 连接失败 {addr}：{e}")))?;
    stream
        .set_nodelay(true)
        .map_err(|e| FlowError::Runtime(format!("Kafka 连接设置 TCP_NODELAY 失败 {addr}：{e}")))?;
    Ok(stream)
}

/// 发一个请求、读长度前缀（int32）的应答体。`expect_body=false` 用于 `acks=0`（无回执）。
async fn roundtrip(
    stream: &mut TcpStream,
    request: &[u8],
    timeout: Duration,
    peer: &str,
    expect_body: bool,
) -> FlowResult<Vec<u8>> {
    tokio::time::timeout(timeout, stream.write_all(request))
        .await
        .map_err(|_| FlowError::Runtime(format!("Kafka 写入超时（{peer}）")))?
        .map_err(|e| FlowError::Runtime(format!("Kafka 写入失败（{peer}）：{e}")))?;
    if !expect_body {
        return Ok(Vec::new());
    }
    let mut len_buf = [0u8; 4];
    tokio::time::timeout(timeout, stream.read_exact(&mut len_buf))
        .await
        .map_err(|_| FlowError::Runtime(format!("Kafka 等待应答超时（{peer}）")))?
        .map_err(|e| FlowError::Runtime(format!("Kafka 读取应答头失败（{peer}）：{e}")))?;
    let len = i32::from_be_bytes(len_buf);
    if len < 0 || len as usize > 64 * 1024 * 1024 {
        return Err(FlowError::Runtime(format!(
            "Kafka 应答长度非法（{peer}）：{len}"
        )));
    }
    let mut body = vec![0u8; len as usize];
    tokio::time::timeout(timeout, stream.read_exact(&mut body))
        .await
        .map_err(|_| FlowError::Runtime(format!("Kafka 应答体读取超时（{peer}）")))?
        .map_err(|e| FlowError::Runtime(format!("Kafka 应答体读取失败（{peer}）：{e}")))?;
    Ok(body)
}

/// 一次生产的结果。
#[derive(Debug, Clone, PartialEq)]
pub struct ProduceOutcome {
    pub topic: String,
    pub partition: i32,
    pub base_offset: i64,
    pub broker: String,
    pub messages: usize,
    pub acks: i16,
}

/// 完整生产流程：连引导 broker → Metadata 找 leader → 连 leader → Produce。
///
/// 引导 broker 依次尝试（第一台连不上就换下一台），leader 连不上则直接报错（不瞎猜分区）。
pub async fn produce_once(
    brokers: &[(String, u16)],
    topic: &str,
    acks: i16,
    timeout: Duration,
    client_id: &str,
    partition: Option<i32>,
    messages: &[KafkaMessage<'_>],
) -> FlowResult<ProduceOutcome> {
    let mut last_err: Option<FlowError> = None;
    let mut metadata: Option<(Broker, MetadataResponse)> = None;
    for (host, port) in brokers {
        let peer = format!("{host}:{port}");
        match connect(host, *port, timeout).await {
            Ok(mut stream) => {
                let req = build_metadata_request(1, client_id, topic);
                match roundtrip(&mut stream, &req, timeout, &peer, true).await {
                    Ok(body) => match parse_metadata_response(&body) {
                        Ok(resp) => {
                            // 先看 topic 级错误，再挑 leader
                            let mut picked: Option<(Broker, MetadataResponse)> = None;
                            if let Some(t) = resp.topics.first() {
                                if t.error_code != 0 {
                                    return Err(FlowError::Runtime(format!(
                                        "Kafka 查询元数据失败（{peer}）：topic {topic} 错误码 {}（{}）",
                                        t.error_code,
                                        error_text(t.error_code)
                                    )));
                                }
                                let want = partition.unwrap_or_else(|| {
                                    t.partitions
                                        .iter()
                                        .find(|p| p.error_code == 0)
                                        .map(|p| p.partition)
                                        .unwrap_or(0)
                                });
                                let part = t
                                    .partitions
                                    .iter()
                                    .find(|p| p.partition == want)
                                    .ok_or_else(|| {
                                        FlowError::Runtime(format!(
                                            "Kafka 元数据里没有分区 {want}（topic {topic}，{peer}）"
                                        ))
                                    })?;
                                if part.error_code != 0 {
                                    return Err(FlowError::Runtime(format!(
                                        "Kafka 分区 {} 不可用（{peer}）：错误码 {}（{}）",
                                        part.partition,
                                        part.error_code,
                                        error_text(part.error_code)
                                    )));
                                }
                                if let Some(b) = resp.brokers.iter().find(|b| b.node_id == part.leader)
                                {
                                    picked = Some((b.clone(), resp.clone()));
                                }
                            }
                            match picked {
                                Some(p) => {
                                    metadata = Some(p);
                                    break;
                                }
                                None => {
                                    last_err = Some(FlowError::Runtime(format!(
                                        "Kafka 元数据缺少可用 leader（topic {topic}，{peer}）"
                                    )));
                                }
                            }
                        }
                        Err(e) => last_err = Some(e),
                    },
                    Err(e) => last_err = Some(e),
                }
            }
            Err(e) => last_err = Some(e),
        }
    }
    let (leader, meta) = metadata.ok_or_else(|| {
        last_err.unwrap_or_else(|| FlowError::Runtime("Kafka 无可连接的 broker".into()))
    })?;
    let partition = partition.unwrap_or_else(|| {
        meta.topics
            .first()
            .and_then(|t| t.partitions.iter().find(|p| p.error_code == 0))
            .map(|p| p.partition)
            .unwrap_or(0)
    });
    let leader_peer = format!("{}:{}", leader.host, leader.port);
    let mut stream = connect(&leader.host, leader.port as u16, timeout).await?;
    let message_set = encode_message_set(messages);
    let req = build_produce_request(
        2,
        client_id,
        acks,
        timeout.as_millis() as i32,
        topic,
        partition,
        &message_set,
    );
    let body = roundtrip(&mut stream, &req, timeout, &leader_peer, acks != 0).await?;
    let base_offset = if acks == 0 {
        -1
    } else {
        let (_cid, results) = parse_produce_response(&body)?;
        let result = results
            .iter()
            .find(|r| r.partition == partition)
            .ok_or_else(|| {
                FlowError::Runtime(format!(
                    "Kafka 生产应答缺少分区 {partition}（{leader_peer}）"
                ))
            })?;
        check_error(result.error_code, &leader_peer, "生产")?;
        result.base_offset
    };
    Ok(ProduceOutcome {
        topic: topic.to_string(),
        partition,
        base_offset,
        broker: leader_peer,
        messages: messages.len(),
        acks,
    })
}

// ───────────────────────── 消息体：payload → 若干条 Kafka 消息 ─────────────────────────

/// 把入站 payload 拆成若干「要发送的 JSON 文本」：数组 → 每元素一条（截断到 batch）；
/// 其余 → 整条消息一条。返回的 String 由调用方持有，再借给 `KafkaMessage`。
pub fn bodies_of(payload: &Value, whole: &Value, batch: usize) -> Vec<String> {
    match payload {
        Value::Array(items) if !items.is_empty() => items
            .iter()
            .take(batch)
            .map(|item| serde_json::to_string(item).unwrap_or_else(|_| "null".into()))
            .collect(),
        _ => vec![serde_json::to_string(whole).unwrap_or_else(|_| "null".into())],
    }
}

/// 从消息里取 key（`keyPath` 为空则不设 key）。
pub fn key_of(whole: &Value, key_path: &str) -> Option<String> {
    if key_path.trim().is_empty() {
        return None;
    }
    let value = crate::executors::db_common::path_get(whole, key_path);
    crate::executors::db_common::scalar_text_of(&value)
}

fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// ───────────────────────── 执行体 ─────────────────────────

pub struct KafkaOutExec;

impl KafkaOutExec {
    pub fn new() -> Self {
        Self
    }
}

impl Default for KafkaOutExec {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl NodeExecutor for KafkaOutExec {
    fn handles(&self) -> &'static str {
        "idaq-kafka-out"
    }
    fn kind(&self) -> NodeKind {
        NodeKind::Debug
    }

    fn transform(&self, _node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
        // 同步入口只为测试/探针存在：真生产必须走异步入口（会拿不到 IO 结果）。
        Ok(TransformOut::Value(payload))
    }

    async fn transform_async(
        &self,
        node: &RuntimeNode,
        payload: Value,
    ) -> FlowResult<TransformOut> {
        let brokers = brokers_of(node)?;
        let topic = topic_of(node)?;
        let acks = acks_of(node)?;
        let timeout = Duration::from_millis(timeout_ms_of(node));
        let batch = batch_size_of(node);
        let key_path = node
            .config
            .get("keyPath")
            .and_then(Value::as_str)
            .unwrap_or("");
        let partition = node
            .config
            .get("partition")
            .and_then(Value::as_i64)
            .map(|v| v as i32);

        let inner = payload.get("payload").cloned().unwrap_or_else(|| payload.clone());
        let bodies = bodies_of(&inner, &payload, batch);
        let key = key_of(&payload, key_path);
        let ts = now_ms();
        let messages: Vec<KafkaMessage<'_>> = bodies
            .iter()
            .map(|body| KafkaMessage {
                key: key.as_deref().map(str::as_bytes),
                value: body.as_bytes(),
                timestamp_ms: ts,
            })
            .collect();

        let client_id = format!("idaq-{}", node.id);
        let outcome = produce_once(
            &brokers,
            &topic,
            acks,
            timeout,
            &client_id,
            partition,
            &messages,
        )
        .await?;
        tracing::info!(
            node = %node.id,
            topic = %outcome.topic,
            partition = outcome.partition,
            offset = outcome.base_offset,
            broker = %outcome.broker,
            "kafka produced"
        );
        // 汇节点不改写业务消息：把生产回执作为附加字段挂上去（对象消息才挂），
        // 让状态文案与 debug 回读都能看到 topic@partition/offset（与 53–57 一致的做法）。
        let mut out = payload;
        if let Value::Object(map) = &mut out {
            map.insert(
                "kafka".to_string(),
                json!({
                    "topic": outcome.topic,
                    "partition": outcome.partition,
                    "offset": outcome.base_offset,
                    "broker": outcome.broker,
                    "messages": outcome.messages,
                    "acks": outcome.acks,
                }),
            );
        }
        Ok(TransformOut::Value(out))
    }

    fn success_status(&self, _node: &RuntimeNode, out: &TransformOut) -> Option<String> {
        let TransformOut::Value(value) = out else {
            return None;
        };
        let kafka = value.get("kafka")?;
        let topic = kafka.get("topic").and_then(Value::as_str)?;
        let partition = kafka.get("partition").and_then(Value::as_i64)?;
        let messages = kafka.get("messages").and_then(Value::as_u64).unwrap_or(1);
        let acks = kafka.get("acks").and_then(Value::as_i64).unwrap_or(1);
        if acks == 0 {
            return Some(format!("已发送 {topic}@{partition}（{messages} 条，acks=0 无回执）"));
        }
        let offset = kafka.get("offset").and_then(Value::as_i64).unwrap_or(-1);
        Some(format!("已发送 {topic}@{partition} offset={offset}（{messages} 条）"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Map;
    use std::collections::HashMap;

    fn node(cfg: Value) -> RuntimeNode {
        RuntimeNode {
            id: "n_kafka_1".into(),
            kind: NodeKind::Debug,
            wires: vec![],
            config: cfg.as_object().cloned().unwrap_or_else(Map::new),
            deps: HashMap::new(),
        }
    }

    #[test]
    fn crc32_matches_standard_vector() {
        // 权威向量："123456789" → 0xCBF43926
        assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32_ieee(b""), 0);
    }

    #[test]
    fn metadata_request_bytes_are_exact() {
        let req = build_metadata_request(1, "idaq-n1", "plant.meter");
        // [size][api_key=3][version=1][cid=1][client_id][topics=[topic]]
        let mut payload = Vec::new();
        payload.extend_from_slice(&3i16.to_be_bytes());
        payload.extend_from_slice(&1i16.to_be_bytes());
        payload.extend_from_slice(&1i32.to_be_bytes());
        payload.extend_from_slice(&7i16.to_be_bytes());
        payload.extend_from_slice(b"idaq-n1");
        payload.extend_from_slice(&1i32.to_be_bytes());
        payload.extend_from_slice(&11i16.to_be_bytes());
        payload.extend_from_slice(b"plant.meter");
        let mut expect = (payload.len() as i32).to_be_bytes().to_vec();
        expect.extend_from_slice(&payload);
        assert_eq!(req, expect);
        // size 字段必须等于其后全部字节数
        assert_eq!(
            i32::from_be_bytes(req[0..4].try_into().unwrap()) as usize,
            req.len() - 4
        );
    }

    #[test]
    fn message_set_layout_is_crc_then_magic_then_payload() {
        let value = br#"{"v":1}"#;
        let msg = KafkaMessage {
            key: Some(b"D1"),
            value,
            timestamp_ms: 1_700_000_000_000,
        };
        let body = encode_message(&msg);
        let crc = i32::from_be_bytes([body[0], body[1], body[2], body[3]]) as u32;
        assert_eq!(crc, crc32_ieee(&body[4..]), "crc 必须覆盖 magic 之后全部字节");
        assert_eq!(body[4], MESSAGE_MAGIC_V1);
        assert_eq!(body[5], 0, "attributes 无压缩");
        let ts = i64::from_be_bytes([body[6], body[7], body[8], body[9], body[10], body[11], body[12], body[13]]);
        assert_eq!(ts, 1_700_000_000_000);
        // key/value 都是 Kafka bytes（int32 长度）；key: 4+2、"D1"；value: 4+len
        assert_eq!(&body[14..18], &2i32.to_be_bytes());
        assert_eq!(&body[18..20], b"D1");
        assert_eq!(&body[20..24], &(value.len() as i32).to_be_bytes());
        assert_eq!(&body[24..24 + value.len()], value);

        // MessageSet：offset(8) + size(4) + message(nullptr key 时少 2+2 字节)
        let set = encode_message_set(&[msg_key_none(value)]);
        let single = encode_message(&msg_key_none(value));
        assert_eq!(set.len(), 8 + 4 + single.len());
        assert_eq!(i64::from_be_bytes(set[0..8].try_into().unwrap()), 0);
        assert_eq!(
            i32::from_be_bytes(set[8..12].try_into().unwrap()) as usize,
            single.len()
        );
    }

    fn msg_key_none(value: &[u8]) -> KafkaMessage<'_> {
        KafkaMessage {
            key: None,
            value,
            timestamp_ms: 1,
        }
    }

    #[test]
    fn metadata_response_parses_real_shape() {
        let mut buf = Vec::new();
        put_i32(&mut buf, 1); // correlation
        put_array_len(&mut buf, 1);
        put_i32(&mut buf, 11); // node_id
        put_string(&mut buf, "kafka-1");
        put_i32(&mut buf, 9092);
        put_nullable_string(&mut buf, None);
        put_i32(&mut buf, 11); // controller
        put_array_len(&mut buf, 1);
        put_i16(&mut buf, 0); // topic error
        put_string(&mut buf, "plant.meter");
        put_bool(&mut buf, false);
        put_array_len(&mut buf, 2);
        for (pid, leader) in [(0i32, 11i32), (1, 12)] {
            put_i16(&mut buf, 0);
            put_i32(&mut buf, pid);
            put_i32(&mut buf, leader);
            put_array_len(&mut buf, 1);
            put_i32(&mut buf, leader);
            put_array_len(&mut buf, 1);
            put_i32(&mut buf, leader);
        }
        let resp = parse_metadata_response(&buf).unwrap();
        assert_eq!(resp.correlation_id, 1);
        assert_eq!(resp.brokers.len(), 1);
        assert_eq!(resp.brokers[0].host, "kafka-1");
        assert_eq!(resp.topics[0].partitions.len(), 2);
        assert_eq!(resp.topics[0].partitions[1].leader, 12);
    }

    #[test]
    fn truncated_metadata_response_fails_loudly() {
        let buf = vec![0u8, 0, 0, 1];
        let err = parse_metadata_response(&buf).unwrap_err();
        assert!(err.to_string().contains("截断"), "{err}");
    }

    #[test]
    fn produce_response_parses_offset_and_error() {
        let mut buf = Vec::new();
        put_i32(&mut buf, 2);
        put_array_len(&mut buf, 1);
        put_string(&mut buf, "plant.meter");
        put_array_len(&mut buf, 1);
        put_i32(&mut buf, 0);
        put_i16(&mut buf, 0);
        put_i64(&mut buf, 42);
        put_i64(&mut buf, -1);
        let (cid, results) = parse_produce_response(&buf).unwrap();
        assert_eq!(cid, 2);
        assert_eq!(results[0].base_offset, 42);
        assert_eq!(results[0].log_append_time, -1);

        // 错误码也能读出来
        let mut bad = Vec::new();
        put_i32(&mut bad, 2);
        put_array_len(&mut bad, 1);
        put_string(&mut bad, "plant.meter");
        put_array_len(&mut bad, 1);
        put_i32(&mut bad, 0);
        put_i16(&mut bad, 6);
        put_i64(&mut bad, -1);
        put_i64(&mut bad, -1);
        let (_cid, results) = parse_produce_response(&bad).unwrap();
        assert_eq!(error_text(results[0].error_code), "该节点不是该分区的 leader");
    }

    #[test]
    fn broker_parsing_covers_forms() {
        assert_eq!(parse_broker("kafka:9092").unwrap(), ("kafka".into(), 9092));
        assert_eq!(parse_broker("kafka").unwrap(), ("kafka".into(), 9092));
        assert_eq!(parse_broker("[::1]:9093").unwrap(), ("::1".into(), 9093));
        assert!(parse_broker("kafka:notaport").is_err());
        assert!(parse_broker("").is_err());
    }

    #[test]
    fn brokers_accept_string_and_array_and_deps() {
        let n = node(json!({"brokers": "a:9092, b:9093"}));
        assert_eq!(
            brokers_of(&n).unwrap(),
            vec![("a".into(), 9092), ("b".into(), 9093)]
        );
        let n = node(json!({"brokers": ["a:9092"]}));
        assert_eq!(brokers_of(&n).unwrap(), vec![("a".into(), 9092)]);
        let n = node(json!({}));
        assert!(brokers_of(&n).is_err(), "既无 brokers 又无 deps 必须报错");
        let mut n = node(json!({}));
        n.deps.insert(
            "cfg-broker".into(),
            Map::from_iter([
                ("host".to_string(), json!("10.0.0.9")),
                ("port".to_string(), json!(9092)),
            ]),
        );
        assert_eq!(brokers_of(&n).unwrap(), vec![("10.0.0.9".into(), 9092)]);
    }

    #[test]
    fn acks_accept_numbers_and_aliases() {
        assert_eq!(acks_of(&node(json!({}))).unwrap(), 1);
        assert_eq!(acks_of(&node(json!({"acks": 0}))).unwrap(), 0);
        assert_eq!(acks_of(&node(json!({"acks": -1}))).unwrap(), -1);
        assert_eq!(acks_of(&node(json!({"acks": "all"}))).unwrap(), -1);
        assert_eq!(acks_of(&node(json!({"acks": "none"}))).unwrap(), 0);
        assert!(acks_of(&node(json!({"acks": 7}))).is_err());
        assert!(acks_of(&node(json!({"acks": "quorum"}))).is_err());
    }

    #[test]
    fn batch_and_topic_and_timeout_defaults() {
        assert_eq!(batch_size_of(&node(json!({}))), 1);
        assert_eq!(batch_size_of(&node(json!({"batchSize": 0}))), 1);
        assert_eq!(batch_size_of(&node(json!({"batchSize": 99999}))), MAX_BATCH);
        assert_eq!(timeout_ms_of(&node(json!({}))), DEFAULT_TIMEOUT_MS);
        assert!(topic_of(&node(json!({}))).is_err());
        assert_eq!(topic_of(&node(json!({"topic": " t "}))).unwrap(), "t");
    }

    #[test]
    fn bodies_split_arrays_and_truncate_to_batch() {
        let whole = json!({"payload": [{"v":1},{"v":2},{"v":3}], "topic":"x"});
        let inner = whole.get("payload").unwrap();
        let bodies = bodies_of(inner, &whole, 2);
        assert_eq!(bodies, vec!["{\"v\":1}", "{\"v\":2}"]);
        // 非数组：整条消息一条
        let whole = json!({"payload": 7});
        let bodies = bodies_of(whole.get("payload").unwrap(), &whole, 10);
        assert_eq!(bodies, vec![r#"{"payload":7}"#]);
    }

    #[test]
    fn key_is_taken_from_path_when_configured() {
        let msg = json!({"payload": {"device":"D1", "n": 3}});
        assert_eq!(key_of(&msg, "payload.device"), Some("D1".into()));
        assert_eq!(key_of(&msg, "payload.n"), Some("3".into()));
        assert_eq!(key_of(&msg, ""), None);
        assert_eq!(key_of(&msg, "payload.missing"), None);
    }

    #[test]
    fn success_status_reports_offset_or_no_receipt() {
        let exec = KafkaOutExec::new();
        let msg = json!({
            "payload": 1,
            "kafka": {"topic":"t","partition":0,"offset":42,"broker":"k:9092","messages":3,"acks":1}
        });
        let text = exec
            .success_status(&node(json!({})), &TransformOut::Value(msg))
            .expect("应自述状态文案");
        assert_eq!(text, "已发送 t@0 offset=42（3 条）");
        let msg = json!({
            "payload": 1,
            "kafka": {"topic":"t","partition":2,"offset":-1,"broker":"k:9092","messages":1,"acks":0}
        });
        let text = exec
            .success_status(&node(json!({})), &TransformOut::Value(msg))
            .unwrap();
        assert!(text.contains("无回执"), "{text}");
        // 没有回执字段（例如非对象消息）时不编造文案
        assert!(exec
            .success_status(&node(json!({})), &TransformOut::Value(json!({"payload": 1})))
            .is_none());
    }

    // ── mock broker：真 TCP 收字节、真解析、真回响应 ──

    async fn mock_broker() -> (String, u16, tokio::task::JoinHandle<Vec<u8>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            let mut produced = Vec::new();
            for round in 0..2 {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut len_buf = [0u8; 4];
                sock.read_exact(&mut len_buf).await.unwrap();
                let len = i32::from_be_bytes(len_buf) as usize;
                let mut req = vec![0u8; len];
                sock.read_exact(&mut req).await.unwrap();
                let api_key = i16::from_be_bytes([req[0], req[1]]);
                if round == 0 {
                    assert_eq!(api_key, 3, "第一个请求必须是 Metadata");
                    let mut resp = Vec::new();
                    put_i32(&mut resp, i32::from_be_bytes([req[4], req[5], req[6], req[7]]));
                    put_array_len(&mut resp, 1);
                    put_i32(&mut resp, 1);
                    put_string(&mut resp, "127.0.0.1");
                    put_i32(&mut resp, port as i32);
                    put_nullable_string(&mut resp, None);
                    put_i32(&mut resp, 1);
                    put_array_len(&mut resp, 1);
                    put_i16(&mut resp, 0);
                    put_string(&mut resp, "plant.meter");
                    put_bool(&mut resp, false);
                    put_array_len(&mut resp, 1);
                    put_i16(&mut resp, 0);
                    put_i32(&mut resp, 0);
                    put_i32(&mut resp, 1);
                    put_array_len(&mut resp, 1);
                    put_i32(&mut resp, 1);
                    put_array_len(&mut resp, 1);
                    put_i32(&mut resp, 1);
                    sock.write_all(&(resp.len() as i32).to_be_bytes()).await.unwrap();
                    sock.write_all(&resp).await.unwrap();
                } else {
                    assert_eq!(api_key, 0, "第二个请求必须是 Produce");
                    produced = req;
                    let mut resp = Vec::new();
                    put_i32(&mut resp, 2);
                    put_array_len(&mut resp, 1);
                    put_string(&mut resp, "plant.meter");
                    put_array_len(&mut resp, 1);
                    put_i32(&mut resp, 0);
                    put_i16(&mut resp, 0);
                    put_i64(&mut resp, 7);
                    put_i64(&mut resp, -1);
                    sock.write_all(&(resp.len() as i32).to_be_bytes()).await.unwrap();
                    sock.write_all(&resp).await.unwrap();
                }
            }
            produced
        });
        ("127.0.0.1".to_string(), port, handle)
    }

    #[tokio::test]
    async fn produce_round_trip_against_mock_broker() {
        let (host, port, handle) = mock_broker().await;
        let body = br#"{"v":1}"#;
        let msg = KafkaMessage {
            key: Some(b"D1"),
            value: body,
            timestamp_ms: 1,
        };
        let outcome = produce_once(
            &[(host.clone(), port)],
            "plant.meter",
            1,
            Duration::from_secs(5),
            "idaq-n1",
            None,
            &[msg],
        )
        .await
        .unwrap();
        assert_eq!(outcome.partition, 0);
        assert_eq!(outcome.base_offset, 7);
        assert_eq!(outcome.messages, 1);
        assert_eq!(outcome.broker, format!("{host}:{port}"));

        let req = handle.await.unwrap();
        // Produce 请求里能找回原始 key/value
        let pos = req.windows(2).position(|w| w == b"D1").expect("key 应出现在请求字节里");
        assert_eq!(&req[pos..pos + 2], b"D1");
        assert!(req.windows(body.len()).any(|w| w == body), "payload 应原样在请求里");
    }

    #[tokio::test]
    async fn unreachable_broker_reports_runtime_error() {
        // 绑一个端口再关掉：确保连接被拒
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let msg_body = b"x";
        let msg = KafkaMessage {
            key: None,
            value: msg_body,
            timestamp_ms: 1,
        };
        let err = produce_once(
            &[("127.0.0.1".to_string(), port)],
            "t",
            1,
            Duration::from_millis(500),
            "idaq-n1",
            None,
            &[msg],
        )
        .await
        .unwrap_err();
        let text = err.to_string();
        assert!(text.contains("连接失败") || text.contains("超时"), "{text}");
    }
}