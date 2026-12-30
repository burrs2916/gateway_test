//! 集成测试：HTTP 控制面（router 级）——不起真实端口，用 tower::ServiceExt::oneshot 直接打 Router；
//! 端口用内存实现注入（不碰磁盘），验证状态码 / JSON 形状 / 鉴权 / 静态回退。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use flow_engine::manifest::CapabilityManifest;
use serde_json::{json, Map, Value};
use tower::ServiceExt;

use application::ports::{FlowRepository, StaticAsset, StaticAssets, StaticLookup};
use application::FlowRuntimeService;
use common::SecurityConfig;

fn defs() -> Vec<Map<String, Value>> {
    [
        json!({ "id": "v1", "type": "tab" }),
        json!({ "id": "in", "type": "idaq-inject", "z": "v1", "x": 0, "y": 0, "wires": [["dbg"]] }),
        json!({ "id": "dbg", "type": "idaq-debug", "z": "v1", "x": 100, "y": 0, "wires": [[]] }),
    ]
    .iter()
    .map(|v| v.as_object().cloned().unwrap())
    .collect()
}

fn manifest() -> CapabilityManifest {
    serde_json::from_value(json!({
        "schemaVersion": 1,
        "generatedBy": "test",
        "capabilityCount": 1,
        "capabilities": [{
            "type": "idaq-inject",
            "name": "注入",
            "enName": "inject",
            "family": "trigger",
            "configSchema": [
                { "key": "repeat", "type": "number", "min": 0, "max": 3600, "runtimeTunable": true }
            ],
            "defaultConfig": {}
        }]
    }))
    .unwrap()
}

struct FakeRepo {
    overrides: Mutex<Map<String, Value>>,
}

impl FlowRepository for FakeRepo {
    fn flow_defs(&self) -> Vec<Map<String, Value>> {
        defs()
    }
    fn manifest(&self) -> Option<CapabilityManifest> {
        Some(manifest())
    }
    fn flow_names(&self) -> HashMap<String, String> {
        HashMap::from([("v1".to_string(), "注入测试".to_string())])
    }
    fn runtime_overrides(&self, flow_id: &str) -> Value {
        self.overrides.lock().unwrap().get(flow_id).cloned().unwrap_or_else(|| json!({}))
    }
    fn save_runtime_overrides(&self, flow_id: &str, node_id: &str, params: &Map<String, Value>) -> Result<Value, String> {
        let mut all = self.overrides.lock().unwrap();
        let flow = all.entry(flow_id.to_string()).or_insert_with(|| json!({}));
        let node = flow.as_object_mut().unwrap().entry(node_id.to_string()).or_insert_with(|| json!({}));
        let node_map = node.as_object_mut().unwrap();
        for (k, v) in params {
            if v.is_null() { node_map.remove(k); } else { node_map.insert(k.clone(), v.clone()); }
        }
        Ok(flow.clone())
    }
}

struct FakeAssets;

impl StaticAssets for FakeAssets {
    fn resolve(&self, rel: &str) -> StaticLookup {
        match rel {
            "" | "index.html" => StaticLookup::Found(StaticAsset { path: "index.html".into(), bytes: b"<html>home</html>".to_vec() }),
            "console/console.js" => StaticLookup::Found(StaticAsset { path: "console/console.js".into(), bytes: b"/*js*/".to_vec() }),
            r if r.starts_with("..") => StaticLookup::Forbidden,
            _ => StaticLookup::NotFound,
        }
    }
}

async fn app_with(security: SecurityConfig) -> Router {
    let repo = Arc::new(FakeRepo { overrides: Mutex::new(Map::new()) });
    let svc = FlowRuntimeService::start(repo, Arc::new(FakeAssets)).await;
    api::router(Arc::new(svc), security)
}

async fn app() -> Router {
    app_with(SecurityConfig::default()).await
}

fn req(method: Method, uri: &str, body: Option<Value>) -> Request<Body> {
    let builder = Request::builder().method(method).uri(uri);
    match body {
        Some(v) => builder.header(header::CONTENT_TYPE, "application/json").body(Body::from(v.to_string())).unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    }
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, String, String) {
    let res = app.clone().oneshot(request).await.unwrap();
    let status = res.status();
    let ctype = res.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
    (status, ctype, String::from_utf8_lossy(&bytes).to_string())
}


#[tokio::test]
async fn health_is_plain_ok() {
    let app = app().await;
    let (status, _, body) = send(&app, req(Method::GET, "/health", None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, "ok");
}

#[tokio::test]
async fn list_flows_returns_snapshots_with_index_names() {
    let app = app().await;
    let (status, ctype, body) = send(&app, req(Method::GET, "/flows", None)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(ctype.starts_with("application/json"), "{ctype}");
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v[0]["id"], json!("v1"));
    assert_eq!(v[0]["name"], json!("注入测试"));
    assert_eq!(v[0]["node_count"], json!(2));
    assert_eq!(v[0]["running"], json!(true));
}

#[tokio::test]
async fn unknown_flow_status_is_404_and_deploy_is_400() {
    let app = app().await;
    let (status, _, body) = send(&app, req(Method::GET, "/flows/nope/status", None)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.contains("未运行"), "{body}");

    let (status, _, body) = send(&app, req(Method::POST, "/flows/nope/deploy", None)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("不在 flows.json 中"), "{body}");
}

#[tokio::test]
async fn patch_params_validates_and_overrides_reflect_state() {
    let app = app().await;
    // 非白名单键 → 400
    let (status, _, body) = send(&app, req(Method::PATCH, "/flows/v1/nodes/in/params", Some(json!({ "params": { "name": "x" } })))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("不允许在运行态修改"), "{body}");
    // 空 params → 400
    let (status, _, _) = send(&app, req(Method::PATCH, "/flows/v1/nodes/in/params", Some(json!({ "params": {} })))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // 合法 → 200，且 GET /overrides 能回读
    let (status, _, body) = send(&app, req(Method::PATCH, "/flows/v1/nodes/in/params", Some(json!({ "params": { "repeat": 30 } })))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["ok"], json!(true));
    assert_eq!(v["applied"]["params"]["repeat"], json!(30));

    let (status, _, body) = send(&app, req(Method::GET, "/flows/v1/overrides", None)).await;
    assert_eq!(status, StatusCode::OK);
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["overrides"]["in"]["repeat"], json!(30));
}

#[tokio::test]
async fn bearer_token_is_enforced_except_health() {
    let security = SecurityConfig { cors_origins: vec!["*".into()], auth_token: "s3cret".into() };
    let app = app_with(security).await;
    // /health 豁免
    let (status, _, _) = send(&app, req(Method::GET, "/health", None)).await;
    assert_eq!(status, StatusCode::OK);
    // 无 token → 401
    let (status, _, body) = send(&app, req(Method::GET, "/flows", None)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(body.contains("bearer"), "{body}");
    // 错误 token → 401
    let bad = Request::builder().method(Method::GET).uri("/flows").header("authorization", "Bearer wrong").body(Body::empty()).unwrap();
    assert_eq!(send(&app, bad).await.0, StatusCode::UNAUTHORIZED);
    // 正确 token → 200
    let ok = Request::builder().method(Method::GET).uri("/flows").header("authorization", "Bearer s3cret").body(Body::empty()).unwrap();
    assert_eq!(send(&app, ok).await.0, StatusCode::OK);
}

#[tokio::test]
async fn fallback_serves_static_assets_and_rejects_traversal() {
    let app = app().await;
    // 根路径 → index.html
    let (status, ctype, body) = send(&app, req(Method::GET, "/", None)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(ctype.starts_with("text/html"), "{ctype}");
    assert_eq!(body, "<html>home</html>");
    // 真实文件 → 按实际命中文件的扩展名定 content-type
    let (status, ctype, _) = send(&app, req(Method::GET, "/console/console.js", None)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(ctype.starts_with("text/javascript"), "{ctype}");
    // 未命中且无回退 → 404 JSON
    let (status, _, body) = send(&app, req(Method::GET, "/missing", None)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.contains("frontend/dist"), "{body}");
    // 路径穿越 → 403
    let (status, _, _) = send(&app, req(Method::GET, "/../secret", None)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}
