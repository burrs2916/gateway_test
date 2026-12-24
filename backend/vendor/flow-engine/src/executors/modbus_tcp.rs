//! 南向采集：Modbus TCP 轮询执行器（M-C 真协议，2026-12-03）。
//!
//! 语义（对齐 TS 契约 `idaq-modbus-tcp-in`）：
//! - 源节点（inputs=0）：engine 按 `pollInterval` 起自持 IO 循环，本执行器只管"读一次"；
//! - 连接参数从 deps 里引用的 `idaq-channel-config` 读（host / port / timeout）；
//! - MVP 每次轮询短连接（读断线重连天然成立，退避归 engine 的 backoff_ms）；
//!   长连接池属后续优化，不伪装已做；
//! - MVP 读 holding registers（功能码 03）；输入寄存器等随类型包阶段扩展；
//! - 产出 `{ value: 首寄存器原始值, registers: [...], unitId, address, ts }`，
//!   缩放/死区交给下游 `idaq-scale` / `idaq-deadband`——本节点不做工程量换算。

use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::graph::{NodeKind, RuntimeNode};
use crate::registry::{NodeExecutor, TransformOut};
use crate::error::{FlowError, FlowResult};

pub struct ModbusTcpInExec;

impl ModbusTcpInExec {
    fn node_num(node: &RuntimeNode, key: &str, default: u16) -> u16 {
        node.config
            .get(key)
            .and_then(Value::as_f64)
            .map(|v| v as u16)
            .unwrap_or(default)
    }

    /// 起始寄存器：契约是 text 字段（"0"），容忍数字与 0x 前缀。
    fn start_address(node: &RuntimeNode) -> FlowResult<u16> {
        let raw = node
            .config
            .get("startAddress")
            .map(|v| match v {
                Value::String(s) => s.trim().to_string(),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            })
            .unwrap_or_default();
        let s = raw.trim_start_matches("0x").trim_start_matches("0X");
        if s.len() != raw.len() {
            // 显式 0x 前缀：按十六进制
            u16::from_str_radix(s, 16)
                .map_err(|_| FlowError::UnknownType(format!("startAddress 非法: {raw:?}")))
        } else {
            raw.parse::<u16>()
                .map_err(|_| FlowError::UnknownType(format!("startAddress 非法: {raw:?}")))
        }
    }

    fn channel_params(node: &RuntimeNode) -> FlowResult<(String, u16, u64)> {
        let dep = node.deps.values().next().ok_or_else(|| {
            FlowError::UnknownType(
                "缺少 idaq-channel-config 引用（channel 字段未解析到配置节点）".into(),
            )
        })?;
        let host = dep
            .get("host")
            .and_then(Value::as_str)
            .unwrap_or("127.0.0.1")
            .to_string();
        let port = dep.get("port").and_then(Value::as_f64).unwrap_or(502.0) as u16;
        let timeout_ms = dep.get("timeout").and_then(Value::as_f64).unwrap_or(3000.0) as u64;
        Ok((host, port, timeout_ms))
    }
}

#[async_trait]
impl NodeExecutor for ModbusTcpInExec {
    fn handles(&self) -> &'static str {
        "idaq-modbus-tcp-in"
    }
    fn kind(&self) -> NodeKind {
        NodeKind::Inject
    }

    fn io_period_ms(&self, node: &RuntimeNode) -> Option<u64> {
        node.config
            .get("pollInterval")
            .and_then(Value::as_f64)
            .map(|v| (v as u64).max(100))
    }

    async fn poll(&self, node: &RuntimeNode) -> FlowResult<Value> {
        use tokio_modbus::client::tcp;
        use tokio_modbus::prelude::*;

        let (host, port, timeout_ms) = Self::channel_params(node)?;
        let unit_id = Self::node_num(node, "unitId", 1);
        let start = Self::start_address(node)?;
        let quantity = Self::node_num(node, "quantity", 1).max(1);

        let addr: std::net::SocketAddr = format!("{host}:{port}")
            .parse()
            .map_err(|_| FlowError::UnknownType(format!("host 非法: {host}:{port}")))?;
        let slave = Slave(unit_id as u8);
        // 短连接 + 超时：连接失败如实上抛（engine 退避），绝不假装读到了数据。
        let mut ctx = tokio::time::timeout(
            Duration::from_millis(timeout_ms),
            tcp::connect_slave(addr, slave),
        )
        .await
        .map_err(|_| FlowError::UnknownType(format!("连接超时 {host}:{port}")))?
        .map_err(|e| FlowError::UnknownType(format!("Modbus 连接失败 {host}:{port}: {e}")))?;

        // 0.16 双层结果：外层 transport Error，内层从站 ExceptionCode（如实转成可读错误）。
        let rsp: Vec<u16> = tokio::time::timeout(
            Duration::from_millis(timeout_ms),
            ctx.read_holding_registers(start, quantity),
        )
        .await
        .map_err(|_| FlowError::UnknownType(format!("Modbus 读取超时 @{start}×{quantity}")))?
        .map_err(|e| FlowError::UnknownType(format!("Modbus 传输失败: {e}")))?
        .map_err(|code| {
            FlowError::UnknownType(format!("Modbus 从站异常响应 (exception {code:?})"))
        })?;

        let value = rsp.first().copied().unwrap_or(0);
        Ok(json!({
            "value": value,
            "registers": rsp,
            "unitId": unit_id,
            "address": start,
            "ts": std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0),
        }))
    }

    fn transform(&self, _node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
        // 源节点不该收到入站消息；收到就透传，不做二次变换。
        Ok(TransformOut::Value(payload))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Map;
    use std::collections::HashMap;

    fn node(cfg: Value, deps: HashMap<String, Value>) -> RuntimeNode {
        RuntimeNode {
            id: "m1".into(),
            kind: NodeKind::Inject,
            wires: vec![vec![]],
            config: cfg.as_object().cloned().unwrap_or_else(Map::new),
            deps: deps
                .into_iter()
                .map(|(k, v)| (k, v.as_object().cloned().unwrap_or_default()))
                .collect(),
        }
    }

    #[test]
    fn start_address_accepts_text_hex_and_number() {
        let exec = ModbusTcpInExec;
        for (raw, want) in [("0", 0u16), ("16", 16u16), ("0x10", 16u16), ("0X1F", 31u16)] {
            let n = node(
                json!({"type":"idaq-modbus-tcp-in","startAddress":raw}),
                HashMap::new(),
            );
            assert_eq!(
                ModbusTcpInExec::start_address(&n).unwrap(),
                want,
                "startAddress {raw:?}"
            );
        }
        let bad = node(
            json!({"type":"idaq-modbus-tcp-in","startAddress":"abc"}),
            HashMap::new(),
        );
        assert!(ModbusTcpInExec::start_address(&bad).is_err());
    }

    #[test]
    fn io_period_follows_config_with_floor() {
        let exec = ModbusTcpInExec;
        let n = node(
            json!({"type":"idaq-modbus-tcp-in","pollInterval":5000}),
            HashMap::new(),
        );
        assert_eq!(exec.io_period_ms(&n), Some(5000));
        let tiny = node(
            json!({"type":"idaq-modbus-tcp-in","pollInterval":10}),
            HashMap::new(),
        );
        assert_eq!(
            exec.io_period_ms(&tiny),
            Some(100),
            "下限 100ms 防误配打爆从站"
        );
        let none = node(json!({"type":"idaq-modbus-tcp-in"}), HashMap::new());
        assert_eq!(exec.io_period_ms(&none), None);
    }

    #[tokio::test]
    async fn poll_fails_loudly_when_no_channel_dep() {
        let exec = ModbusTcpInExec;
        let n = node(json!({"type":"idaq-modbus-tcp-in"}), HashMap::new());
        let err = exec.poll(&n).await.unwrap_err();
        assert!(err.to_string().contains("idaq-channel-config"), "{err}");
    }

    #[tokio::test]
    async fn poll_fails_fast_on_closed_port() {
        // 端口 1 在本机几乎必然拒绝连接：验证"失败如实上抛、不伪装成功"。
        let exec = ModbusTcpInExec;
        let mut deps = HashMap::new();
        deps.insert(
            "cfg-channel-1".to_string(),
            json!({"host":"127.0.0.1","port":1,"timeout":300}),
        );
        let n = node(
            json!({"type":"idaq-modbus-tcp-in","unitId":1,"startAddress":"0","quantity":1,"pollInterval":500}),
            deps,
        );
        let err = exec.poll(&n).await.unwrap_err();
        assert!(
            err.to_string().contains("127.0.0.1:1")
                || err.to_string().contains("失败")
                || err.to_string().contains("超时"),
            "{err}"
        );
    }
}
