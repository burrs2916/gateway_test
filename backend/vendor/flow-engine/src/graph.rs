//! 单个 tab 的 FlowNodeDef[] → 可执行 Tokio 任务图。
//!
//! 节点不跑 JS：kind 决定任务行为，wires 决定路由。kind 不再硬编码 match——
//! 分类查 `registry::builtin()`（E2-M-B，2026-12-03）：新增协议 = 注册执行器一行，
//! 本文件零改动。未登记类型保持 `Unsupported` 身份透传 + warn。

use std::collections::HashMap;

use serde::Serialize;

use super::config::{str_field, wires_of, Node, ParsedFlow};
use super::registry;
use crate::error::{FlowError, FlowResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum NodeKind {
    Inject,
    Debug,
    /// 运行画面显示节点：流程末端汇节点，消息在这里被画面面板消费。
    Display,
    Pass,
    /// 已登记但尚未实现真实 IO 的协议/AI/边缘节点：透传 + warn，绝不伪装已生效。
    Unsupported,
    /// 全局配置节点：只承载共享参数，不进任务图。
    Config,
}

/// 类型 → 分类：查缺省执行器注册表（内建 + 运行期登记）。
/// 保留为具名函数：graph 测试与 validate 的错误文案都引用它，别内联成 registry 调用。
pub fn classify_type(ty: &str) -> NodeKind {
    registry::builtin().kind_of(ty)
}

#[derive(Debug, Clone)]
pub struct RuntimeNode {
    pub id: String,
    pub kind: NodeKind,
    pub wires: Vec<Vec<String>>,
    pub config: Node,
    /// 节点引用的共享配置节点参数镜像（如 `channel: "cfg-1"` → deps["cfg-1"] = {host,port,…}）。
    /// 执行器从这里读连接参数，不用再回查 ParsedFlow（build_graph 时一次解析进图）。
    pub deps: HashMap<String, Node>,
}

#[derive(Debug, Clone)]
pub struct FlowGraph {
    pub id: String,
    pub nodes: Vec<RuntimeNode>,
    pub wiring: HashMap<String, Vec<Vec<String>>>,
}

impl FlowGraph {
    pub fn node_ids(&self) -> Vec<String> {
        self.nodes.iter().map(|n| n.id.clone()).collect()
    }

    pub fn edge_count(&self) -> usize {
        self.wiring
            .values()
            .flat_map(|outs| outs.iter())
            .map(|targets| targets.len())
            .sum()
    }
}

pub fn build_graph(parsed: &ParsedFlow, flow_id: &str) -> FlowResult<FlowGraph> {
    let tab = parsed
        .flows
        .get(flow_id)
        .ok_or_else(|| FlowError::UnknownFlow(flow_id.to_string()))?;

    let mut nodes: Vec<RuntimeNode> = Vec::new();
    let mut routable: std::collections::HashSet<String> = std::collections::HashSet::new();
    // 禁用节点集合（Node-RED `d` 属性语义）：不入图不执行，但 wires 保留、
    // 指向它的连线不算悬空（重新启用即恢复）。
    let mut disabled: std::collections::HashSet<String> = std::collections::HashSet::new();
    // 共享配置节点总表：tab 级 + 全局（无 z 的 config 节点），供实例节点解析引用。
    let mut config_table: HashMap<String, Node> = parsed.configs.clone();
    for (id, def) in &tab.configs {
        config_table.insert(id.clone(), def.clone());
    }

    // configs 先入图（Config 只做参数镜像，不参与路由）；再是实例节点。
    for (id, def) in tab.configs.iter().chain(tab.nodes.iter()) {
        let ty = str_field(def, "type").unwrap_or_default();
        let kind = classify_type(&ty);
        let wires = wires_of(def);
        if kind != NodeKind::Config {
            routable.insert(id.clone());
        }
        // `d: true`（Node-RED 禁用）：实例节点不入任务图。
        if def.get("d").and_then(|v| v.as_bool()).unwrap_or(false) && kind != NodeKind::Config {
            disabled.insert(id.clone());
            continue;
        }
        // 解析 config 引用：契约里 `channel`（采集通道）/`broker`（MQTT Broker）/`db`（数据库连接）
        // 承载 config 节点 id。执行器从 deps 读解析后的参数，不回查 ParsedFlow。
        let mut deps: HashMap<String, Node> = HashMap::new();
        for key in ["channel", "broker", "db"] {
            if let Some(ref_id) = str_field(def, key) {
                if let Some(cfg) = config_table.get(&ref_id) {
                    deps.insert(ref_id, cfg.clone());
                }
            }
        }
        nodes.push(RuntimeNode {
            id: id.clone(),
            kind,
            wires,
            config: def.clone(),
            deps,
        });
    }

    for node in &nodes {
        for (port, targets) in node.wires.iter().enumerate() {
            for target in targets {
                // 禁用节点是合法目标（不入图、wiring 里自然无路由），不算悬空线。
                if !routable.contains(target) && !disabled.contains(target) {
                    return Err(FlowError::WireTarget(
                        node.id.clone(),
                        format!("{port}:{target}"),
                    ));
                }
            }
        }
    }

    // 指向禁用节点的连线从路由表剔除（消息不走禁用节点，重新部署恢复）。
    let wiring = nodes
        .iter()
        .map(|n| {
            let wires: Vec<Vec<String>> = n
                .wires
                .iter()
                .map(|port| {
                    port.iter()
                        .filter(|t| !disabled.contains(*t))
                        .cloned()
                        .collect()
                })
                .collect();
            (n.id.clone(), wires)
        })
        .collect();

    Ok(FlowGraph {
        id: flow_id.to_string(),
        nodes,
        wiring,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse_flow_config, validate_config};
    use serde_json::json;

    fn config() -> Vec<Node> {
        [
            json!({"id":"v1","type":"tab"}),
            json!({"id":"cfg","type":"idaq-broker-config"}),
            json!({
                "id":"in","type":"idaq-inject","z":"v1","x":0,"y":0,
                "wires":[["scale"]],"broker":"cfg"
            }),
            json!({
                "id":"scale","type":"idaq-scale","z":"v1","x":100,"y":0,
                "wires":[["dbg"]],"factor":2
            }),
            json!({"id":"dbg","type":"idaq-debug","z":"v1","x":200,"y":0,"wires":[[]]}),
        ]
        .iter()
        .map(|v| v.as_object().cloned().unwrap())
        .collect()
    }

    #[test]
    fn build_graph_maps_kinds_and_wiring() {
        let config = config();
        assert!(validate_config(&config).is_empty());
        let parsed = parse_flow_config(&config, None);
        let graph = build_graph(&parsed, "v1").unwrap();
        // cfg 无 z ⇒ 顶层全局配置节点，不进 tab 任务图（只通过属性引用）。
        assert_eq!(graph.nodes.len(), 3);
        assert_eq!(graph.edge_count(), 2);
        let kinds: HashMap<_, _> = graph
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n.kind))
            .collect();
        assert!(!kinds.contains_key("cfg"));
        assert_eq!(kinds["in"], NodeKind::Inject);
        assert_eq!(kinds["scale"], NodeKind::Pass);
        assert_eq!(kinds["dbg"], NodeKind::Debug);
        let inject = graph.nodes.iter().find(|n| n.id == "in").unwrap();
        assert_eq!(inject.config["broker"], json!("cfg"));
    }

    #[test]
    fn disabled_nodes_are_excluded_but_wires_stay_valid() {
        // Node-RED `d` 语义：禁用节点不入图、指向它的连线不算悬空、消息不走它。
        let config: Vec<Node> = vec![
            json!({"id":"v1","type":"tab"}),
            json!({"id":"in","type":"idaq-inject","z":"v1","x":0,"y":0,"wires":[["off","live"]]}),
            json!({"id":"off","type":"idaq-scale","z":"v1","x":100,"y":0,"wires":[["dbg"]],"d":true,"factor":2}),
            json!({"id":"live","type":"idaq-scale","z":"v1","x":100,"y":60,"wires":[["dbg"]],"factor":3}),
            json!({"id":"dbg","type":"idaq-debug","z":"v1","x":200,"y":0,"wires":[[]]}),
        ]
        .iter()
        .map(|v| v.as_object().cloned().unwrap())
        .collect();
        let parsed = parse_flow_config(&config, None);
        let graph = build_graph(&parsed, "v1").unwrap();
        // off 被剔除：3 个节点（in/live/dbg）
        assert_eq!(graph.nodes.len(), 3);
        // in 的 wiring 指向 off 的目标已被剔除
        let in_wires = graph.wiring.get("in").unwrap();
        assert_eq!(in_wires[0], vec!["live".to_string()], "禁用目标从路由表剔除");
        // build 不报 WireTarget（禁用是合法目标）
        assert_eq!(graph.edge_count(), 2);
    }

    #[test]
    fn display_nodes_are_flow_sinks_not_a_separate_editor() {
        let raw: Vec<Node> = [
            json!({"id":"v1","type":"tab"}),
            json!({
                "id":"in","type":"idaq-inject","z":"v1","x":0,"y":0,"wires":[["ui"]]
            }),
            json!({
                "id":"ui","type":"idaq-ui-value","z":"v1","x":100,"y":0,
                "wires":[[]],"field":"payload.value","panel":"默认画面"
            }),
        ]
        .iter()
        .map(|v| v.as_object().cloned().unwrap())
        .collect();
        let parsed = parse_flow_config(&raw, None);
        let graph = build_graph(&parsed, "v1").unwrap();
        let kinds: HashMap<_, _> = graph
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n.kind))
            .collect();
        assert_eq!(kinds["ui"], NodeKind::Display);
        assert_eq!(graph.wiring["ui"], vec![Vec::<String>::new()]);
    }

    #[test]
    fn build_graph_rejects_wire_into_config_node() {
        let mut config = config();
        if let Some(node) = config
            .iter_mut()
            .find(|n| str_field(n, "id").as_deref() == Some("dbg"))
        {
            node.insert("wires".into(), json!([["cfg"]]));
        }
        let parsed = parse_flow_config(&config, None);
        let err = build_graph(&parsed, "v1").unwrap_err();
        assert!(matches!(err, FlowError::WireTarget(..)), "{err:?}");
        assert_eq!(
            err.to_string(),
            "wire target is not a routable node: dbg -> 0:cfg"
        );
    }
}
