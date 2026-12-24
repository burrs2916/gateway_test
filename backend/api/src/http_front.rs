//! HTTP 入口 + 静态前端托管：把 flows.json 里的 http in 节点变成真实端点，
//! 让编译出的网关像 Node-RED 一样可被浏览器/外部系统直接访问。
//! 请求 → emit 进 http in 节点（带 msg_id）→ 按同一 msg_id 从路由日志认领 http response 回包。

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Map, Value};

use application::FlowRuntimeService;
use infrastructure;

const RESPONSE_WAIT_MS: u64 = 5000;

#[derive(Clone, Debug)]
pub struct HttpRoute {
    pub path: String,
    pub flow_id: String,
    pub node_id: String,
    pub responses: Vec<(String, u16)>,
}

/// 从 flows.json 扫 http in 节点及同流程 http response 节点。
pub fn discover_routes(defs: &[Map<String, Value>]) -> Vec<HttpRoute> {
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

/// fallback：先匹配 http in 端点，再回退静态前端。
pub async fn entry(
    State(service): State<Arc<FlowRuntimeService>>,
    req: Request<Body>,
) -> Response {
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let query = req.uri().query().unwrap_or_default().to_string();
    let headers = req.headers().clone();
    let body_bytes = axum::body::to_bytes(req.into_body(), 1024 * 1024).await.unwrap_or_default();
    let routes = discover_routes(&infrastructure::load_flow_defs(service.root()));
    if let Some(route) = routes.iter().find(|r| r.path == path).cloned() {
        return run_flow(&service, &route, &method, &path, &query, &headers, &body_bytes).await;
    }
    serve_static(&service, &path).await
}

async fn run_flow(
    service: &FlowRuntimeService,
    route: &HttpRoute,
    method: &Method,
    path: &str,
    query: &str,
    headers: &HeaderMap,
    body: &[u8],
) -> Response {
    let body_val: Value = if body.is_empty() { Value::Null }
        else { serde_json::from_slice(body).unwrap_or_else(|_| json!(String::from_utf8_lossy(body).to_string())) };
    let mut req_obj = Map::new();
    req_obj.insert("method".into(), json!(method.as_str()));
    req_obj.insert("path".into(), json!(path));
    req_obj.insert("query".into(), json!(query));
    let mut h = Map::new();
    for (k, v) in headers.iter() {
        if let Ok(s) = v.to_str() { h.insert(k.as_str().to_string(), json!(s)); }
    }
    req_obj.insert("headers".into(), Value::Object(h));
    let mut msg = Map::new();
    msg.insert("payload".into(), body_val);
    msg.insert("req".into(), Value::Object(req_obj));

    let msg_id = match service.emit_traced(&route.flow_id, &route.node_id, Value::Object(msg)).await {
        Ok(id) => id,
        Err(e) => return (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    };
    let started = std::time::Instant::now();
    loop {
        let (_, routed) = match service.route_since(&route.flow_id, 0).await {
            Ok(v) => v,
            Err(e) => return (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
        };
        if let Some(hit) = routed.iter().find(|r| {
            r.msg_id == msg_id && route.responses.iter().any(|(id, _)| *id == r.to)
        }) {
            let code = route.responses.iter().find(|(id, _)| *id == hit.to)
                .map(|(_, c)| *c).unwrap_or(200);
            return (StatusCode::from_u16(code).unwrap_or(StatusCode::OK), Json(hit.payload.clone())).into_response();
        }
        if started.elapsed() >= Duration::from_millis(RESPONSE_WAIT_MS) {
            return (StatusCode::GATEWAY_TIMEOUT, Json(json!({
                "error": "流程未在超时内产生 http response", "msg_id": msg_id
            }))).into_response();
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// 静态前端：读 frontend/dist，路径穿越防护，SPA 回退 index.html。
async fn serve_static(service: &FlowRuntimeService, path: &str) -> Response {
    let rel = path.trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };
    let base = Path::new(service.root()).join("frontend").join("dist");
    let mut file = base.join(rel);
    if !file.starts_with(&base) { return StatusCode::FORBIDDEN.into_response(); }
    if !file.is_file() { file = base.join("index.html"); }
    if !file.is_file() {
        return (StatusCode::NOT_FOUND, Json(json!({
            "error": "未匹配 http in 端点，且 frontend/dist 不在场",
            "hint": "在流程里加 http in 节点并设 url，或构建前端到 frontend/dist"
        }))).into_response();
    }
    let Ok(bytes) = std::fs::read(&file) else { return StatusCode::INTERNAL_SERVER_ERROR.into_response(); };
    Response::builder().status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type(&file))
        .body(Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discover_http_in_routes_and_response_status() {
        let defs: Vec<Map<String, Value>> = vec![
            json!({ "id": "tab1", "type": "tab" }).as_object().unwrap().clone(),
            json!({ "id": "h1", "type": "http in", "z": "tab1", "url": "/api/temp" }).as_object().unwrap().clone(),
            json!({ "id": "r1", "type": "http response", "z": "tab1", "statusCode": 201 }).as_object().unwrap().clone(),
        ];
        let routes = discover_routes(&defs);
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].path, "/api/temp");
        assert_eq!(routes[0].responses, vec![("r1".into(), 201u16)]);
    }
    #[test]
    fn content_type_mapping() {
        assert_eq!(content_type(Path::new("a.js")), "text/javascript; charset=utf-8");
        assert_eq!(content_type(Path::new("a.xyz")), "application/octet-stream");
    }
}