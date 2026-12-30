//! http in / http response 路由发现：纯函数，输入是 flows.json 的节点定义。
//! api 只负责把命中结果投进流程并等待回包，规则本身在这里（可单测、可被其它适配复用）。

use serde_json::{Map, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpRoute {
    pub path: String,
    pub flow_id: String,
    pub node_id: String,
    /// 同流程的 http response 节点：(nodeId, 状态码)
    pub responses: Vec<(String, u16)>,
}

/// 从 flows.json 扫 http in 节点及同流程 http response 节点（按 path 排序）。
pub fn discover_http_routes(defs: &[Map<String, Value>]) -> Vec<HttpRoute> {
    let str_of = |n: &Map<String, Value>, k: &str| {
        n.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
    };
    let mut routes = Vec::new();
    for node in defs {
        if str_of(node, "type") != "http in" { continue; }
        let path = str_of(node, "url");
        if path.is_empty() { continue; }
        let flow_id = str_of(node, "z");
        let responses = defs.iter()
            .filter(|n| str_of(n, "type") == "http response" && str_of(n, "z") == flow_id)
            .map(|n| {
                let code = n.get("statusCode").and_then(Value::as_u64).unwrap_or(200).min(599) as u16;
                (str_of(n, "id"), code.max(100))
            }).collect();
        routes.push(HttpRoute { path, flow_id, node_id: str_of(node, "id"), responses });
    }
    routes.sort_by(|a, b| a.path.cmp(&b.path));
    routes
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn obj(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap()
    }

    #[test]
    fn discover_http_in_routes_and_response_status() {
        let defs = vec![
            obj(json!({ "id": "tab1", "type": "tab" })),
            obj(json!({ "id": "h1", "type": "http in", "z": "tab1", "url": "/api/temp" })),
            obj(json!({ "id": "r1", "type": "http response", "z": "tab1", "statusCode": 201 })),
        ];
        let routes = discover_http_routes(&defs);
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].path, "/api/temp");
        assert_eq!(routes[0].flow_id, "tab1");
        assert_eq!(routes[0].responses, vec![("r1".into(), 201u16)]);
    }

    #[test]
    fn response_nodes_are_scoped_to_their_own_flow() {
        let defs = vec![
            obj(json!({ "id": "h1", "type": "http in", "z": "f1", "url": "/a" })),
            obj(json!({ "id": "r1", "type": "http response", "z": "f1" })),
            obj(json!({ "id": "r2", "type": "http response", "z": "f2", "statusCode": 500 })),
            obj(json!({ "id": "h2", "type": "http in", "z": "f2", "url": "/b" })),
        ];
        let routes = discover_http_routes(&defs);
        assert_eq!(routes.iter().map(|r| r.path.as_str()).collect::<Vec<_>>(), vec!["/a", "/b"]);
        assert_eq!(routes[0].responses, vec![("r1".into(), 200u16)]);
        assert_eq!(routes[1].responses, vec![("r2".into(), 500u16)]);
    }

    #[test]
    fn routes_without_url_are_ignored() {
        let defs = vec![
            obj(json!({ "id": "h1", "type": "http in", "z": "f1" })),
            obj(json!({ "id": "h2", "type": "http in", "z": "f1", "url": "" })),
        ];
        assert!(discover_http_routes(&defs).is_empty());
    }
}
