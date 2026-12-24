//! 部署差异：照 TS `src/flowtypes/diff.ts` 的语义——节点配置与连线分开比较。
//!
//! - 坐标 x/y 与 wires 变化不算「配置变更」；
//! - 连线变化只刷新路由表，不重启节点；
//! - 只有配置/kind 变化才重启该节点；新增/删除按 ID 处理。

use super::graph::{FlowGraph, RuntimeNode};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GraphDiff {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub changed_config: Vec<String>,
    pub changed_wiring: Vec<String>,
}

impl GraphDiff {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.removed.is_empty()
            && self.changed_config.is_empty()
            && self.changed_wiring.is_empty()
    }
}

fn normalized(node: &RuntimeNode) -> serde_json::Map<String, serde_json::Value> {
    let mut config = node.config.clone();
    for key in ["id", "type", "z", "x", "y", "wires", "selected"] {
        config.remove(key);
    }
    config
}

pub fn diff_graphs(old: &FlowGraph, new: &FlowGraph) -> GraphDiff {
    let old_nodes: std::collections::HashMap<_, _> =
        old.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let new_nodes: std::collections::HashMap<_, _> =
        new.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut diff = GraphDiff::default();

    for id in old_nodes.keys() {
        if !new_nodes.contains_key(id) {
            diff.removed.push((*id).to_string());
        }
    }
    for (id, node) in &new_nodes {
        let Some(previous) = old_nodes.get(id) else {
            diff.added.push((*id).to_string());
            continue;
        };
        if previous.kind != node.kind || normalized(previous) != normalized(node) {
            diff.changed_config.push((*id).to_string());
        }
        if previous.wires != node.wires {
            diff.changed_wiring.push((*id).to_string());
        }
    }
    diff
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse_flow_config, validate_config};
    use serde_json::{json, Map, Value};

    fn graph(extra: serde_json::Value) -> FlowGraph {
        let raw: Vec<Map<String, Value>> = [
            json!({"id":"v1","type":"tab"}),
            json!({
                "id":"a","type":"idaq-inject","z":"v1","x":10,"y":20,"wires":[["b"]]
            }),
            json!({
                "id":"b","type":"idaq-debug","z":"v1","x":100,"y":20,"wires":[[]]
            }),
        ]
        .iter()
        .map(|v| v.as_object().cloned().unwrap())
        .collect();
        assert!(validate_config(&raw).is_empty());
        let mut parsed = parse_flow_config(&raw, None);
        if let Some(node) = parsed.all_nodes.get_mut("a") {
            for (k, v) in extra.as_object().unwrap() {
                node.insert(k.clone(), v.clone());
            }
        }
        if let Some(node) = parsed
            .flows
            .get_mut("v1")
            .and_then(|f| f.nodes.get_mut("a"))
        {
            for (k, v) in extra.as_object().unwrap() {
                node.insert(k.clone(), v.clone());
            }
        }
        crate::build_graph(&parsed, "v1").unwrap()
    }

    #[test]
    fn coordinates_do_not_trigger_restart() {
        let old = graph(json!({}));
        let new = graph(json!({"x":999,"y":999}));
        let diff = diff_graphs(&old, &new);
        assert!(diff.changed_config.is_empty(), "{diff:?}");
        assert!(diff.changed_wiring.is_empty(), "{diff:?}");
    }

    #[test]
    fn wires_and_config_are_separated() {
        let old = graph(json!({}));
        let new = graph(json!({"wires":[[]],"payload":"tick"}));
        let diff = diff_graphs(&old, &new);
        assert_eq!(diff.changed_config, vec!["a"]);
        assert_eq!(diff.changed_wiring, vec!["a"]);
    }
}
