//! 北向上报：MQTT 发布执行器（M-C 真协议，2026-12-03）。
//!
//! 语义（对齐 TS 契约 `idaq-mqtt-out`）：
//! - 汇节点（outputs=0）：收上游消息 → 发布到 topic，消息原文不改写；
//! - 连接参数从 deps 里引用的 `idaq-broker-config` 读（host / port / clientId）；
//! - 客户端按 broker 引用 id 懒建共享池（AsyncClient clone 便宜，eventloop 各自 spawn 消费）；
//!   连接建立是异步的（rumqttc eventloop 驱动），publish 入队即返回——
//!   **不假装已送达**：eventloop 断连错误进 warn 日志，重连由 rumqttc 内建状态机承担；
//! - topic 模板：`{node}` 占位符替换为节点 id（如 `edge/{node}/sensors` → `edge/n_xxx/sensors`）。

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use rumqttc::{AsyncClient, Event, MqttOptions, Packet, QoS};
use serde_json::{json, Value};

use crate::graph::{NodeKind, RuntimeNode};
use crate::registry::{NodeExecutor, TransformOut};
use crate::error::{FlowError, FlowResult};

/// topic 模板渲染：`{node}` → 节点 id。抽纯函数可独立测试。
pub fn render_topic(template: &str, node_id: &str) -> String {
    template.replace("{node}", node_id)
}

fn broker_params(node: &RuntimeNode) -> FlowResult<(String, u16, String)> {
    let dep = node.deps.values().next().ok_or_else(|| {
        FlowError::UnknownType("缺少 idaq-broker-config 引用（broker 字段未解析到配置节点）".into())
    })?;
    let host = dep
        .get("host")
        .and_then(Value::as_str)
        .unwrap_or("127.0.0.1")
        .to_string();
    let port = dep.get("port").and_then(Value::as_f64).unwrap_or(1883.0) as u16;
    let client_id = dep
        .get("clientId")
        .and_then(Value::as_str)
        .unwrap_or("ec-001")
        .to_string();
    Ok((host, port, client_id))
}

pub struct MqttOutExec {
    /// broker 引用 id → 客户端（懒建共享池：同 broker 多节点复用一条连接）。
    clients: Mutex<HashMap<String, AsyncClient>>,
}

impl MqttOutExec {
    pub fn new() -> Self {
        Self {
            clients: Mutex::new(HashMap::new()),
        }
    }

    fn client_for(
        &self,
        ref_id: &str,
        host: &str,
        port: u16,
        client_id: &str,
    ) -> FlowResult<AsyncClient> {
        {
            let pool = self.clients.lock().expect("mqtt pool poisoned");
            if let Some(c) = pool.get(ref_id) {
                return Ok(c.clone());
            }
        }
        let mut opts = MqttOptions::new(client_id, host, port);
        opts.set_keep_alive(Duration::from_secs(30));
        let (client, mut eventloop) = AsyncClient::new(opts, 16);
        // eventloop 必须被持续 poll，连接/订阅/收发才推进；断连由 rumqttc 自动重连。
        let broker_label = ref_id.to_string();
        tokio::spawn(async move {
            loop {
                match eventloop.poll().await {
                    Ok(Event::Incoming(Packet::PubAck(_))) => {}
                    Ok(_) => {}
                    Err(err) => {
                        tracing::warn!(broker = %broker_label, error = %err, "mqtt eventloop error; auto-reconnecting");
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                }
            }
        });
        self.clients
            .lock()
            .expect("mqtt pool poisoned")
            .insert(ref_id.to_string(), client.clone());
        Ok(client)
    }
}

impl Default for MqttOutExec {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl NodeExecutor for MqttOutExec {
    fn handles(&self) -> &'static str {
        "idaq-mqtt-out"
    }
    fn kind(&self) -> NodeKind {
        NodeKind::Debug
    }

    fn transform(&self, node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
        let (host, port, client_id) = broker_params(node)?;
        let ref_id = node
            .config
            .get("broker")
            .and_then(Value::as_str)
            .unwrap_or("__default__")
            .to_string();
        let topic = render_topic(
            node.config
                .get("topic")
                .and_then(Value::as_str)
                .unwrap_or("edge/{node}/sensors"),
            &node.id,
        );
        let qos = match node
            .config
            .get("qos")
            .and_then(Value::as_f64)
            .unwrap_or(0.0) as u8
        {
            1 => QoS::AtLeastOnce,
            2 => QoS::ExactlyOnce,
            _ => QoS::AtMostOnce,
        };
        let retain = node
            .config
            .get("retain")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let client = self.client_for(&ref_id, &host, port, &client_id)?;
        let body = json!({ "node": node.id, "payload": payload }).to_string();
        // fire-and-forget：入队即返回（qos>0 时由 broker PubAck 确认，eventloop 里记日志）。
        // 发布失败经 eventloop 断连日志可见，这里不阻塞流程链路。
        let log_topic = topic.clone();
        let topic_owned = topic.clone();
        tokio::spawn(async move {
            if let Err(err) = client
                .publish(topic_owned, qos, retain, body.into_bytes())
                .await
            {
                tracing::warn!(topic = %log_topic, error = %err, "mqtt publish enqueue failed");
            }
        });
        tracing::info!(node = %node.id, topic = %topic, qos = qos as u8, retain, "mqtt publish enqueued");
        // 汇节点不改写消息：原文透传（debug 回读仍能看到北向发的内容）。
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
            id: "n_mqtt_1".into(),
            kind: NodeKind::Debug,
            wires: vec![],
            config: cfg.as_object().cloned().unwrap_or_else(Map::new),
            deps: HashMap::new(),
        }
    }

    #[test]
    fn topic_template_renders_node_placeholder() {
        assert_eq!(
            render_topic("edge/{node}/sensors", "n_1"),
            "edge/n_1/sensors"
        );
        assert_eq!(render_topic("static/topic", "n_1"), "static/topic");
    }

    #[test]
    fn missing_broker_dep_fails_loudly() {
        let exec = MqttOutExec::new();
        let n = node(json!({"type":"idaq-mqtt-out","broker":"cfg-broker-1","topic":"t"}));
        let err = exec.transform(&n, json!({"v":1})).unwrap_err();
        assert!(err.to_string().contains("idaq-broker-config"), "{err}");
    }
}
