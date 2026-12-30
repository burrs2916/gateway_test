//! HTTP 入口 + 静态前端托管：把 flows.json 里的 http in 节点变成真实端点，
//! 让编译出的网关像 Node-RED 一样可被浏览器/外部系统直接访问。
//! 请求 → emit 进 http in 节点（带 msg_id）→ 按同一 msg_id 从路由日志认领 http response 回包。
//!
//! 本文件只做 HTTP 适配（读请求、挑状态码、定 content-type）：
//! 路由规则在 domain::http_routes，静态文件读取在端口 StaticAssets（由 system 注入）。

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Map, Value};

use application::ports::StaticLookup;
use application::FlowRuntimeService;
use domain::HttpRoute;

const RESPONSE_WAIT_MS: u64 = 5000;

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
    if let Some(route) = service.http_routes().into_iter().find(|r| r.path == path) {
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

/// 静态前端：取 frontend/dist 下的文件（越界/回退由端口实现判定），content-type 按实际命中文件定。
async fn serve_static(service: &FlowRuntimeService, path: &str) -> Response {
    let rel = path.trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };
    match service.static_asset(rel) {
        StaticLookup::Forbidden => StatusCode::FORBIDDEN.into_response(),
        StaticLookup::NotFound => (StatusCode::NOT_FOUND, Json(json!({
            "error": "未匹配 http in 端点，且 frontend/dist 不在场",
            "hint": "在流程里加 http in 节点并设 url，或构建前端到 frontend/dist"
        }))).into_response(),
        StaticLookup::Found(asset) => Response::builder().status(StatusCode::OK)
            .header(header::CONTENT_TYPE, content_type(Path::new(&asset.path)))
            .body(Body::from(asset.bytes))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
    }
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
    fn content_type_mapping() {
        assert_eq!(content_type(Path::new("a.js")), "text/javascript; charset=utf-8");
        assert_eq!(content_type(Path::new("console/console.css")), "text/css; charset=utf-8");
        assert_eq!(content_type(Path::new("a.xyz")), "application/octet-stream");
    }
}
