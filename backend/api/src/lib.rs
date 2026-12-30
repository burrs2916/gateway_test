//! HTTP 控制面：编辑器/云端/AI 都走同一套 HTTP，不再借 Tauri IPC。
//! 每个流程按 id 独立操作；CORS 放开供本地编辑器直连。

mod http_front;

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::header::{ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_METHODS, ACCESS_CONTROL_ALLOW_ORIGIN};
use axum::http::{HeaderValue, Method, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde_json::{json, Value};

use application::FlowRuntimeService;
use common::SecurityConfig;
use axum::extract::FromRef;

/// 控制面共享状态：服务 + 安全策略。
#[derive(Clone)]
pub struct ApiState {
    pub service: Arc<FlowRuntimeService>,
    pub security: Arc<SecurityConfig>,
}
// 让 State<ApiState> 能拆出 State<Arc<FlowRuntimeService>>：各 handler 仍用原签名。
impl FromRef<ApiState> for Arc<FlowRuntimeService> {
    fn from_ref(s: &ApiState) -> Self { s.service.clone() }
}

/// CORS：源白名单从配置读；"*" 放开，否则按请求的 Origin 精确匹配。
async fn cors(State(state): State<ApiState>, req: Request<Body>, next: Next) -> Response {
    let origin = req.headers().get("origin").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let allow = state.security.cors_origins.iter().any(|o| o == "*" || o == &origin);
    if req.method() == Method::OPTIONS {
        let mut b = Response::builder().status(StatusCode::NO_CONTENT)
            .header(ACCESS_CONTROL_ALLOW_METHODS, "GET, POST, PATCH, OPTIONS")
            .header(ACCESS_CONTROL_ALLOW_HEADERS, "content-type, authorization");
        if allow {
            b = b.header(ACCESS_CONTROL_ALLOW_ORIGIN, origin.as_str());
        }
        return b.body(Body::empty()).unwrap();
    }
    let mut res = next.run(req).await;
    if allow {
        res.headers_mut().insert(ACCESS_CONTROL_ALLOW_ORIGIN,
            HeaderValue::from_str(&origin).unwrap_or_else(|_| HeaderValue::from_static("*")));
    }
    res.headers_mut().insert(ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static("GET, POST, PATCH, OPTIONS"));
    res.headers_mut().insert(ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static("content-type, authorization"));
    res
}

/// token 鉴权：仅当 auth_token 非空时启用；/health 豁免，供探针与本地直连。
async fn auth(State(state): State<ApiState>, req: Request<Body>, next: Next) -> Response {
    let token = &state.security.auth_token;
    if token.is_empty() || req.uri().path() == "/health" {
        return next.run(req).await;
    }
    let ok = req.headers().get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|v| v == token)
        .unwrap_or(false);
    if !ok {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "invalid or missing bearer token" }))).into_response();
    }
    next.run(req).await
}

async fn health() -> &'static str { "ok" }

async fn list_flows(State(service): State<Arc<FlowRuntimeService>>) -> Json<Value> {
    Json(json!(service.list().await))
}

async fn flow_status(
    State(service): State<Arc<FlowRuntimeService>>,
    Path(id): Path<String>,
) -> Response {
    match service.status(&id).await {
        Some(s) => Json(json!(s)).into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({ "error": format!("流程 {id} 未运行") }))).into_response(),
    }
}

async fn deploy_flow(
    State(service): State<Arc<FlowRuntimeService>>,
    Path(id): Path<String>,
) -> Response {
    match service.deploy(&id).await {
        Ok(()) => Json(json!({ "ok": true, "flowId": id })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

async fn probe_flow(
    State(service): State<Arc<FlowRuntimeService>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    let node = body.get("nodeId").and_then(Value::as_str).unwrap_or("");
    let payload = body.get("payload").cloned().unwrap_or(Value::Null);
    if node.is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "nodeId 必填" }))).into_response();
    }
    match service.probe(&id, node, payload).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

async fn flow_debug(
    State(service): State<Arc<FlowRuntimeService>>,
    Path(id): Path<String>,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Response {
    let cursor: usize = q.get("cursor").and_then(|s| s.parse().ok()).unwrap_or(0);
    let node = q.get("nodeId").cloned();
    match service.debug_capture_since(&id, cursor).await {
        Ok((next, captured)) => {
            let debug: Vec<Value> = match node {
                Some(n) => captured.into_iter().filter(|m| m.get("node_id").and_then(Value::as_str) == Some(n.as_str())).collect(),
                None => captured,
            };
            Json(json!({ "cursor": next, "debug": debug })).into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

async fn get_overrides(
    State(service): State<Arc<FlowRuntimeService>>,
    Path(id): Path<String>,
) -> Json<Value> {
    Json(json!({ "flowId": id, "overrides": service.overrides(&id).await }))
}

/// 运行态调参（2026-12-29）：只允许 capability-manifest.json 里标了 runtimeTunable 的字段；
/// 写入 gateway/runtime-overrides.json 并重载该流程（不碰 flows.json —— 那是编辑器发布产物）。
/// params 里值为 null 表示清除该键覆盖（恢复编辑器默认）。
async fn set_node_params(
    State(service): State<Arc<FlowRuntimeService>>,
    Path((id, node_id)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> Response {
    let params = match body.get("params").and_then(Value::as_object) {
        Some(p) if !p.is_empty() => p.clone(),
        _ => return (StatusCode::BAD_REQUEST, Json(json!({ "error": "params 必填（对象，至少一个键；值为 null 表示清除覆盖）" }))).into_response(),
    };
    match service.set_node_params(&id, &node_id, &params).await {
        Ok(applied) => Json(json!({ "ok": true, "flowId": id, "nodeId": node_id, "applied": applied })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

async fn nodes_status(State(service): State<Arc<FlowRuntimeService>>) -> Json<Value> {
    Json(json!(service.node_status().await))
}

async fn manifest(State(service): State<Arc<FlowRuntimeService>>) -> Json<Value> {
    match service.manifest() {
        Some(m) => Json(json!(m)),
        None => Json(json!({ "error": "capability-manifest.json 不在场" })),
    }
}

/// SSE：实时推送节点最新画面补丁（前端 EventSource 直接订阅）。
async fn ui_stream(
    State(service): State<Arc<FlowRuntimeService>>,
    Path(id): Path<String>,
) -> Response {
    let stream = async_stream::stream! {
        let mut last: Option<String> = None;
        loop {
            match service.ui_snapshot(&id).await {
                Ok(statuses) => {
                    let ui: Vec<Value> = statuses.into_iter()
                        .filter_map(|s| s.latest)
                        .filter_map(|v| serde_json::to_value(v).ok())
                        .collect();
                    let payload = serde_json::to_string(&ui).unwrap_or_else(|_| "[]".into());
                    if last.as_deref() != Some(payload.as_str()) {
                        last = Some(payload.clone());
                        yield Ok::<_, std::convert::Infallible>(format!("data: {payload}\n\n"));
                    }
                }
                Err(e) => { yield Ok::<_, std::convert::Infallible>(format!("event: error\ndata: {e}\n\n")); }
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
    };
    Response::builder()
        .header("content-type", "text/event-stream")
        .header("cache-control", "no-cache")
        .body(Body::from_stream(stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

pub fn router(service: Arc<FlowRuntimeService>, security: SecurityConfig) -> Router {
    let state = ApiState { service, security: Arc::new(security) };
    Router::new()
        .route("/health", get(health))
        .route("/flows", get(list_flows))
        .route("/flows/:id/status", get(flow_status))
        .route("/flows/:id/deploy", post(deploy_flow))
        .route("/flows/:id/probe", post(probe_flow))
        .route("/flows/:id/debug", get(flow_debug))
        .route("/flows/:id/nodes/:nodeId/params", patch(set_node_params))
        .route("/flows/:id/overrides", get(get_overrides))
        .route("/nodes/status", get(nodes_status))
        .route("/manifest", get(manifest))
        .route("/flows/:id/ui/stream", get(ui_stream))
        // fallback：未命中控制面的请求 → http in 端点 / 静态前端（Node-RED 式可直接访问）。
        .fallback(http_front::entry)
        .layer(middleware::from_fn_with_state(state.clone(), auth))
        .layer(middleware::from_fn_with_state(state.clone(), cors))
        .with_state(state)
}
