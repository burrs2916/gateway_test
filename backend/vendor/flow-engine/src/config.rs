//! FlowNodeDef[] 的结构闸与解析器。
//!
//! 逐段镜像 `src/flowtypes/validate.ts` + `parse.ts`（Node-RED parseConfig 语义）：
//! 第一轮容器（tab / subflow），第二轮按有无 x/y 分实例与全局配置，link in/out 折算 wires，
//! 第三轮配置节点 `_users` 反向引用与 z 悬空匿名 tab 兜底。

use std::collections::{BTreeSet, HashMap, HashSet};

use serde::Serialize;
use serde_json::{Map, Value};

use crate::error::FlowDefect;

pub type Node = Map<String, Value>;

/// 引擎认识的内建类型（镜像 `src/flowtypes/capabilityCatalog.ts` 的 MVP 集 + Node-RED 基础设施节点）。
/// 未列入的类型不会被静默当成配置节点；协议真实现属于步骤 4，这里只占位。
pub const BUILTIN_TYPES: &[&str] = &[
    "idaq-inject",
    "idaq-debug",
    "idaq-modbus-tcp-in",
    "idaq-scale",
    "idaq-deadband",
    "idaq-mqtt-out",
    "idaq-ui-value",
    "idaq-ui-chart",
    "idaq-ui-status",
    "idaq-spatial-screen",
    "idaq-channel-config",
    "idaq-broker-config",
    "tab",
    "subflow",
    "group",
    "link in",
    "link out",
];

pub fn builtin_types() -> HashSet<String> {
    BUILTIN_TYPES.iter().map(|s| s.to_string()).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ContainerKind {
    Tab,
    Subflow,
}

#[derive(Debug, Clone)]
pub struct FlowContainer {
    pub id: String,
    pub kind: ContainerKind,
    pub def: Node,
    pub nodes: HashMap<String, Node>,
    pub configs: HashMap<String, Node>,
    pub groups: HashMap<String, Node>,
    pub instances: Vec<Node>,
}

impl FlowContainer {
    fn new(def: Node, kind: ContainerKind) -> Self {
        let id = str_field(&def, "id").unwrap_or_default();
        Self {
            id,
            kind,
            def,
            nodes: HashMap::new(),
            configs: HashMap::new(),
            groups: HashMap::new(),
            instances: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ParsedFlow {
    pub all_nodes: HashMap<String, Node>,
    pub flows: HashMap<String, FlowContainer>,
    pub subflows: HashMap<String, FlowContainer>,
    pub configs: HashMap<String, Node>,
    pub missing_types: Vec<String>,
}

pub fn str_field(node: &Node, key: &str) -> Option<String> {
    node.get(key).and_then(Value::as_str).map(str::to_string)
}

pub fn has_xy(node: &Node) -> bool {
    matches!(node.get("x"), Some(Value::Number(_)))
        && matches!(node.get("y"), Some(Value::Number(_)))
}

pub fn wires_of(node: &Node) -> Vec<Vec<String>> {
    node.get("wires")
        .and_then(Value::as_array)
        .map(|outs| {
            outs.iter()
                .map(|out| {
                    out.as_array()
                        .map(|ids| {
                            ids.iter()
                                .filter_map(Value::as_str)
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default()
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn links_of(node: &Node) -> Vec<String> {
    // 宽容解析：契约形态是 JSON 数组；TS 目录 text 字段承载的是字符串形
    // `"[\"li\"]"`——两种都吃（字符串可解析则取数组，否则忽略）。
    match node.get("links") {
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        Some(Value::String(s)) => serde_json::from_str::<Vec<String>>(s).unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn subflow_instance_id(ty: &str) -> Option<String> {
    ty.strip_prefix("subflow:")
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn is_reserved_id(id: &str) -> bool {
    matches!(id, "__proto__" | "constructor" | "prototype")
}

fn is_container(ty: &str) -> bool {
    matches!(ty, "tab" | "subflow" | "group")
}

fn push_missing(flow: &mut ParsedFlow, ty: &str) {
    if !flow.missing_types.iter().any(|t| t == ty) {
        flow.missing_types.push(ty.to_string());
    }
}

fn append_user(node: &mut Node, user: &str) {
    let entry = node
        .entry("_users")
        .or_insert_with(|| Value::Array(Vec::new()));
    if let Some(users) = entry.as_array_mut() {
        if !users.iter().any(|v| v.as_str() == Some(user)) {
            users.push(Value::String(user.to_string()));
        }
    }
}

/// 结构闸：只返回缺陷，绝不 panic（与 TS `validateFlowConfig` 同一契约）。
pub fn validate_config(config: &[Node]) -> Vec<FlowDefect> {
    let mut defects = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut tabs: HashSet<String> = HashSet::new();
    let mut subflows: HashSet<String> = HashSet::new();
    let mut config_ids: HashSet<String> = HashSet::new();

    for (index, node) in config.iter().enumerate() {
        let path = format!("nodes[{index}]");
        let id = str_field(node, "id").unwrap_or_default();
        if id.is_empty() || is_reserved_id(&id) {
            defects.push(FlowDefect::new(
                "invalid_flow_id",
                path.clone(),
                "id is missing or uses a reserved key",
            ));
        } else if !seen.insert(id.clone()) {
            defects.push(FlowDefect::new(
                "invalid_flow_id",
                path.clone(),
                format!("duplicate id: {id}"),
            ));
        }
        let ty = str_field(node, "type").unwrap_or_default();
        if ty.is_empty() {
            defects.push(FlowDefect::new(
                "invalid_flow_type",
                path.clone(),
                "type is missing",
            ));
        }
        match ty.as_str() {
            "tab" => {
                tabs.insert(id.clone());
            }
            "subflow" => {
                subflows.insert(id.clone());
            }
            _ if !has_xy(node) && !is_container(&ty) => {
                config_ids.insert(id.clone());
            }
            _ => {}
        }
    }

    for (index, node) in config.iter().enumerate() {
        let path = format!("nodes[{index}]");
        let id = str_field(node, "id").unwrap_or_default();
        let ty = str_field(node, "type").unwrap_or_default();
        if is_container(&ty) {
            continue;
        }
        if let Some(subflow_id) = subflow_instance_id(&ty) {
            if !subflows.contains(&subflow_id) {
                defects.push(FlowDefect::new(
                    "invalid_subflow_instance",
                    path.clone(),
                    format!("subflow instance references undefined subflow: {subflow_id}"),
                ));
            }
        }
        for (port, targets) in wires_of(node).into_iter().enumerate() {
            for target in targets {
                if target.is_empty() || is_reserved_id(&target) {
                    defects.push(FlowDefect::new(
                        "invalid_wire",
                        format!("{path}.wires[{port}]"),
                        "wire target id is missing or reserved",
                    ));
                } else if config_ids.contains(&target) {
                    defects.push(FlowDefect::new(
                        "invalid_wire",
                        format!("{path}.wires[{port}]"),
                        format!("wire target is a global config node, not routable: {target}"),
                    ));
                }
            }
        }
    }

    defects
}

/// 镜像 Node-RED parseConfig：容器 → 实例/配置 → link 折算 → _users/匿名 tab。
pub fn parse_flow_config(config: &[Node], known_types: Option<&HashSet<String>>) -> ParsedFlow {
    let mut flow = ParsedFlow::default();
    let mut ids: Vec<String> = Vec::new();

    for (index, node) in config.iter().enumerate() {
        let id = str_field(node, "id").unwrap_or_else(|| format!("__invalid_{index}"));
        flow.all_nodes.insert(id.clone(), node.clone());
        ids.push(id);
    }

    // ── 第一轮：容器归类 ──
    let defs: Vec<Node> = flow.all_nodes.values().cloned().collect();
    for node in defs {
        let id = str_field(&node, "id").unwrap_or_default();
        match str_field(&node, "type").as_deref() {
            Some("tab") => {
                flow.flows
                    .insert(id, FlowContainer::new(node, ContainerKind::Tab));
            }
            Some("subflow") => {
                flow.subflows
                    .insert(id, FlowContainer::new(node, ContainerKind::Subflow));
            }
            _ => {}
        }
    }

    // ── 第一轮半：匿名 tab 兜底（编辑器 store 只存实例节点，不存 tab 容器）──
    // 编辑器的 flowStore.flows 是纯 FlowNodeDef[]（每个节点带 z = 视图 id），
    // 没有 type:"tab" 的容器节点；若不强建，second round 里所有实例节点都
    // `flow.flows.get_mut(&z)` 落空 → 掉进全局 configs → tab.nodes 为空 →
    // build_graph 的 routable 为空 → 每条链首条 wire 报 WireTarget，deploy 永远失败。
    // 只给「有 x/y 的实例节点」的 z 建匿名 tab（配置节点无 z 归属，保持全局 config）。
    // 已显式声明的 tab 不动，尊重真源。
    let mut implicit_zs: Vec<String> = Vec::new();
    for node in config {
        let ty = str_field(node, "type").unwrap_or_default();
        if is_container(&ty) || !has_xy(node) {
            continue;
        }
        if let Some(z) = str_field(node, "z") {
            if !z.is_empty() && !flow.flows.contains_key(&z) && !flow.subflows.contains_key(&z) {
                implicit_zs.push(z);
            }
        }
    }
    implicit_zs.sort();
    implicit_zs.dedup();
    for z in implicit_zs {
        let def = serde_json::json!({"id": z, "type": "tab", "label": z});
        let def = def.as_object().cloned().unwrap_or_default();
        flow.flows.insert(z, FlowContainer::new(def, ContainerKind::Tab));
    }

    // ── 第二轮：实例 / 配置归类 + missingTypes + link in/out 折算 ──
    let mut link_wires: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut link_out_ids: Vec<String> = Vec::new();

    for id in &ids {
        let mut node = flow.all_nodes.get(id).cloned().unwrap_or_default();
        let ty = str_field(&node, "type").unwrap_or_default();
        if is_container(&ty) {
            continue;
        }

        let subflow_id = subflow_instance_id(&ty);
        if let Some(ref sf) = subflow_id {
            if !flow.subflows.contains_key(sf) {
                push_missing(&mut flow, &ty);
            }
        } else if let Some(known) = known_types {
            if !known.contains(&ty) {
                push_missing(&mut flow, &ty);
            }
        }

        let z = str_field(&node, "z").unwrap_or_default();
        let positioned = has_xy(&node);

        if let Some(sf) = subflow_id {
            node.insert("subflow".into(), Value::String(sf.clone()));
            if flow.subflows.contains_key(&sf) && positioned {
                if let Some(container) = flow.subflows.get_mut(&sf) {
                    container.instances.push(node.clone());
                }
            }
        }

        if positioned {
            if let Some(container) = flow.flows.get_mut(&z) {
                container.nodes.insert(id.clone(), node.clone());
            } else if let Some(container) = flow.subflows.get_mut(&z) {
                container.nodes.insert(id.clone(), node.clone());
            }
        } else if let Some(container) = flow.flows.get_mut(&z) {
            container.configs.insert(id.clone(), node.clone());
        } else if let Some(container) = flow.subflows.get_mut(&z) {
            container.configs.insert(id.clone(), node.clone());
        } else {
            node.insert("_users".into(), Value::Array(Vec::new()));
            flow.configs.insert(id.clone(), node.clone());
        }

        if ty == "link in" {
            for target in links_of(&node) {
                link_wires.entry(target).or_default().insert(id.clone());
            }
        } else if ty == "link out" {
            for target in links_of(&node) {
                link_wires.entry(id.clone()).or_default().insert(target);
            }
            link_out_ids.push(id.clone());
        }

        flow.all_nodes.insert(id.clone(), node);
    }

    for id in &link_out_ids {
        let targets: Vec<Value> = link_wires
            .get(id)
            .map(|set| set.iter().cloned().map(Value::String).collect())
            .unwrap_or_default();
        let wires = Value::Array(vec![Value::Array(targets)]);
        if let Some(node) = flow.all_nodes.get_mut(id) {
            node.insert("wires".into(), wires.clone());
        }
        for container in flow.flows.values_mut().chain(flow.subflows.values_mut()) {
            if let Some(node) = container.nodes.get_mut(id) {
                node.insert("wires".into(), wires.clone());
            }
        }
    }

    // group 归类
    for id in &ids {
        let node = flow.all_nodes.get(id).cloned().unwrap_or_default();
        if str_field(&node, "type").as_deref() != Some("group") {
            continue;
        }
        let z = str_field(&node, "z").unwrap_or_default();
        if let Some(container) = flow.flows.get_mut(&z) {
            container.groups.insert(id.clone(), node);
        } else if let Some(container) = flow.subflows.get_mut(&z) {
            container.groups.insert(id.clone(), node);
        }
    }

    // ── 第三轮：配置节点 _users + z 悬空匿名 tab 兜底 ──
    for id in &ids {
        let node = flow.all_nodes.get(id).cloned().unwrap_or_default();
        let ty = str_field(&node, "type").unwrap_or_default();
        if is_container(&ty) {
            continue;
        }
        for (key, value) in &node {
            if matches!(key.as_str(), "id" | "wires" | "type" | "subflow" | "_users") {
                continue;
            }
            if let Some(target) = value.as_str() {
                if let Some(config) = flow.configs.get_mut(target) {
                    append_user(config, id);
                }
            }
        }

        let z = str_field(&node, "z").unwrap_or_default();
        if z.is_empty() || flow.flows.contains_key(&z) || flow.subflows.contains_key(&z) {
            continue;
        }
        let mut def = Node::new();
        def.insert("id".into(), Value::String(z.clone()));
        def.insert("type".into(), Value::String("tab".into()));
        let tab = flow
            .flows
            .entry(z.clone())
            .or_insert_with(|| FlowContainer::new(def, ContainerKind::Tab));
        if has_xy(&node) {
            tab.nodes.insert(id.clone(), node);
        } else {
            tab.configs.insert(id.clone(), node);
        }
    }

    flow
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn node(value: serde_json::Value) -> Node {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn validate_rejects_reserved_and_duplicate_ids() {
        let config = vec![
            node(json!({"id": "constructor", "type": "idaq-inject", "z": "v1", "x": 1, "y": 1})),
            node(json!({"id": "dup", "type": "tab"})),
            node(json!({"id": "dup", "type": "idaq-debug", "z": "v1", "x": 2, "y": 1})),
        ];
        let defects = validate_config(&config);
        assert_eq!(
            defects
                .iter()
                .filter(|d| d.code == "invalid_flow_id")
                .count(),
            2
        );
    }

    #[test]
    fn validate_accepts_config_node_reference_as_property_not_wire() {
        let config = vec![
            node(json!({"id": "cfg", "type": "idaq-broker-config"})),
            node(json!({
                "id": "n1", "type": "idaq-mqtt-out", "z": "v1", "x": 1, "y": 1,
                "wires": [[]], "broker": "cfg"
            })),
            node(json!({"id": "v1", "type": "tab", "label": "flow"})),
        ];
        let defects = validate_config(&config);
        assert!(defects.is_empty(), "{defects:?}");
    }

    #[test]
    fn parse_synthesizes_anonymous_tab_when_no_tab_node() {
        // 编辑器 store 只存实例节点（带 z=视图 id），没有 tab 容器节点。
        // 修复前：所有节点掉进全局 configs，tab.nodes 空 → build_graph WireTarget 失败。
        // 修复后：按 z 自动建匿名 tab，inject→debug 链可路由、可部署。
        let config = vec![
            node(json!({
                "id": "inj", "type": "idaq-inject", "z": "view-1",
                "x": 80, "y": 80, "wires": [["dbg"]]
            })),
            node(json!({
                "id": "dbg", "type": "idaq-debug", "z": "view-1",
                "x": 380, "y": 80, "wires": []
            })),
        ];
        let parsed = parse_flow_config(&config, None);
        assert!(parsed.flows.contains_key("view-1"), "应按 z 自动建匿名 tab");
        assert_eq!(parsed.flows["view-1"].nodes.len(), 2, "两个实例节点都应归到该 tab");
        let graph = crate::graph::build_graph(&parsed, "view-1").expect("无 tab 节点也应能建图");
        assert_eq!(graph.edge_count(), 1, "inject→debug 一条边");
    }

    #[test]
    fn parse_multi_view_without_tab_nodes_all_flows_routable() {
        // 模拟编辑器真实场景：三个视图、每视图多条 inject→debug 链，全量 config 无 tab 节点。
        // 修复前：每个视图首条 wire 都报 WireTarget（deploy_all 必失败）。
        // 修复后：三个视图各自建匿名 tab，所有链可路由，deploy_all 可逐流程建图。
        let mut config = vec![];
        for (vi, view) in ["view-1", "view-2", "view-3"].iter().enumerate() {
            for k in 0..3 {
                let y = (k * 100) as i64;
                let inj = format!("{}-inj{}", view, k);
                let dbg = format!("{}-dbg{}", view, k);
                config.push(node(json!({
                    "id": inj, "type": "idaq-inject", "z": view,
                    "x": 80, "y": y, "wires": [[dbg]]
                })));
                config.push(node(json!({
                    "id": dbg, "type": "idaq-debug", "z": view,
                    "x": 380, "y": y, "wires": []
                })));
            }
            let _ = vi;
        }
        let parsed = parse_flow_config(&config, None);
        assert_eq!(parsed.flows.len(), 3, "三个视图各建一个匿名 tab");
        for view in ["view-1", "view-2", "view-3"] {
            assert_eq!(parsed.flows[view].nodes.len(), 6, "{view} 应有 6 个实例节点");
            let graph = crate::graph::build_graph(&parsed, view)
                .unwrap_or_else(|e| panic!("{view} 应能建图: {e}"));
            assert_eq!(graph.edge_count(), 3, "{view} 三条 inject→debug 链");
        }
    }

    #[test]
    fn parse_classifies_tab_config_instance_and_link_out() {
        let config = vec![
            node(json!({"id": "v1", "type": "tab"})),
            node(json!({"id": "cfg", "type": "idaq-broker-config"})),
            node(json!({
                "id": "n1", "type": "idaq-inject", "z": "v1", "x": 10, "y": 20,
                "wires": [["lo"]]
            })),
            node(json!({
                "id": "lo", "type": "link out", "z": "v1", "x": 30, "y": 20,
                "links": ["li"], "wires": []
            })),
            node(json!({
                "id": "li", "type": "link in", "z": "v2", "x": 50, "y": 20,
                "links": [], "wires": []
            })),
            node(json!({"id": "v2", "type": "tab"})),
        ];
        let parsed = parse_flow_config(&config, Some(&builtin_types()));
        assert!(
            parsed.missing_types.is_empty(),
            "{:?}",
            parsed.missing_types
        );
        assert_eq!(parsed.flows["v1"].nodes.len(), 2);
        assert_eq!(parsed.flows["v1"].configs.len(), 0);
        assert_eq!(
            parsed.configs["cfg"]["_users"].as_array().map(|a| a.len()),
            Some(0)
        );
        assert_eq!(parsed.all_nodes["lo"]["wires"], json!([["li"]]));
    }

    #[test]
    fn wires_of_tolerates_ragged_arrays() {
        let node = node(json!({"wires": [["a", 3], null, "b"]}));
        assert_eq!(
            wires_of(&node),
            vec![vec!["a".to_string()], Vec::new(), Vec::new()]
        );
    }
}
