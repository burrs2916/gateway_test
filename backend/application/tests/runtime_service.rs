//! 集成测试：用例层（FlowRuntimeService）——只依赖端口 trait，注入内存实现即可验证，
//! 不需要任何磁盘文件；引擎是真实 flow-engine 实例（idaq-inject → idaq-debug）。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use application::ports::{FlowRepository, StaticAsset, StaticAssets, StaticLookup};
use application::FlowRuntimeService;
use flow_engine::manifest::CapabilityManifest;
use serde_json::{json, Map, Value};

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
        "capabilityCount": 2,
        "capabilities": [
            {
                "type": "idaq-inject",
                "name": "注入",
                "enName": "inject",
                "family": "trigger",
                "configSchema": [
                    { "key": "repeat", "type": "number", "min": 0, "max": 3600, "runtimeTunable": true },
                    { "key": "name", "type": "text" }
                ],
                "defaultConfig": {}
            },
            {
                "type": "idaq-debug",
                "name": "调试",
                "enName": "debug",
                "family": "output",
                "configSchema": [],
                "defaultConfig": {}
            }
        ]
    }))
    .unwrap()
}

struct FakeRepo {
    defs: Vec<Map<String, Value>>,
    manifest: Option<CapabilityManifest>,
    names: HashMap<String, String>,
    overrides: Mutex<Map<String, Value>>,
    saves: Mutex<usize>,
}

impl FakeRepo {
    fn new(with_manifest: bool) -> Arc<Self> {
        Arc::new(Self {
            defs: defs(),
            manifest: if with_manifest { Some(manifest()) } else { None },
            names: HashMap::from([("v1".to_string(), "注入测试".to_string())]),
            overrides: Mutex::new(Map::new()),
            saves: Mutex::new(0),
        })
    }
}

impl FlowRepository for FakeRepo {
    fn flow_defs(&self) -> Vec<Map<String, Value>> {
        self.defs.clone()
    }
    fn manifest(&self) -> Option<CapabilityManifest> {
        self.manifest.clone()
    }
    fn flow_names(&self) -> HashMap<String, String> {
        self.names.clone()
    }
    fn runtime_overrides(&self, flow_id: &str) -> Value {
        self.overrides.lock().unwrap().get(flow_id).cloned().unwrap_or_else(|| json!({}))
    }
    fn save_runtime_overrides(&self, flow_id: &str, node_id: &str, params: &Map<String, Value>) -> Result<Value, String> {
        *self.saves.lock().unwrap() += 1;
        let mut all = self.overrides.lock().unwrap();
        let flow = all.entry(flow_id.to_string()).or_insert_with(|| json!({}));
        let flow_map = flow.as_object_mut().unwrap();
        let node = flow_map.entry(node_id.to_string()).or_insert_with(|| json!({}));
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
            "index.html" => StaticLookup::Found(StaticAsset { path: "index.html".into(), bytes: b"<html>ok</html>".to_vec() }),
            _ => StaticLookup::NotFound,
        }
    }
}

async fn service(repo: Arc<FakeRepo>) -> FlowRuntimeService {
    FlowRuntimeService::start(repo, Arc::new(FakeAssets)).await
}

fn params(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap()
}

#[tokio::test]
async fn start_exposes_flows_with_index_names_and_counts() {
    let repo = FakeRepo::new(true);
    let svc = service(repo.clone()).await;
    let list = svc.list().await;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, "v1");
    assert_eq!(list[0].name, "注入测试", "name 来自 flows.index.json，不是 flow_id 的复读");
    assert_eq!(list[0].node_count, 2);
    assert_eq!(list[0].edge_count, 1);
    assert!(list[0].running);
    assert!(svc.status("v1").await.is_some());
    assert!(svc.status("nope").await.is_none());
}

#[tokio::test]
async fn runtime_params_are_validated_persisted_and_reloaded() {
    let repo = FakeRepo::new(true);
    let svc = service(repo.clone()).await;

    let out = svc.set_node_params("v1", "in", &params(json!({ "repeat": 30 }))).await.unwrap();
    assert_eq!(out["params"]["repeat"], json!(30));
    assert_eq!(out["overrides"]["in"]["repeat"], json!(30));
    assert_eq!(*repo.saves.lock().unwrap(), 1);
    assert_eq!(svc.overrides("v1").await["in"]["repeat"], json!(30));
    // 重载后流程仍在运行
    assert!(svc.status("v1").await.unwrap().running);

    // 非白名单键
    let err = svc.set_node_params("v1", "in", &params(json!({ "name": "x" }))).await.unwrap_err();
    assert!(err.contains("不允许在运行态修改"), "{err}");
    // 越界
    let err = svc.set_node_params("v1", "in", &params(json!({ "repeat": 9999 }))).await.unwrap_err();
    assert_eq!(err, "参数 repeat 不能大于 3600");
    // 节点不属于该流程
    let err = svc.set_node_params("other", "in", &params(json!({ "repeat": 1 }))).await.unwrap_err();
    assert_eq!(err, "节点 in 不属于流程 other");
    // 节点不存在
    let err = svc.set_node_params("v1", "ghost", &params(json!({ "repeat": 1 }))).await.unwrap_err();
    assert_eq!(err, "节点 ghost 不在 flows.json 中");
    // 校验失败不落盘
    assert_eq!(*repo.saves.lock().unwrap(), 1);
}

#[tokio::test]
async fn params_without_manifest_are_rejected() {
    let repo = FakeRepo::new(false);
    let svc = service(repo).await;
    let err = svc.set_node_params("v1", "in", &params(json!({ "repeat": 1 }))).await.unwrap_err();
    assert_eq!(err, "capability-manifest.json 不在场，无法校验可调参数");
    assert!(svc.manifest().is_none());
}

#[tokio::test]
async fn deploy_rejects_unknown_flow() {
    let svc = service(FakeRepo::new(true)).await;
    let err = svc.deploy("ghost").await.unwrap_err();
    assert_eq!(err, "流程 ghost 不在 flows.json 中");
}

#[tokio::test]
async fn inject_reaches_debug_node_through_real_engine() {
    let svc = service(FakeRepo::new(true)).await;
    svc.probe("v1", "in", json!({})).await.unwrap();
    // 引擎内部异步投递：轮询到 debug 捕获出现为止（上限 3s）
    let mut captured = Vec::new();
    for _ in 0..150 {
        let (_, msgs) = svc.debug_capture_since("v1", 0).await.unwrap();
        if !msgs.is_empty() {
            captured = msgs;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(!captured.is_empty(), "inject → debug 应产生捕获消息");
    assert_eq!(captured[0]["node_id"], json!("dbg"));
}

#[tokio::test]
async fn http_routes_are_discovered_from_repository_defs() {
    // 带 http in 节点的定义：引擎能否编译该节点不影响路由发现（发现是 domain 的纯函数）
    let mut repo = FakeRepo::new(true);
    {
        let r = Arc::get_mut(&mut repo).expect("唯一持有者");
        r.defs.push(json!({ "id": "h1", "type": "http in", "z": "v1", "url": "/api/temp" }).as_object().unwrap().clone());
        r.defs.push(json!({ "id": "r1", "type": "http response", "z": "v1" }).as_object().unwrap().clone());
    }
    let svc = service(repo).await;
    let routes = svc.http_routes();
    assert_eq!(routes.len(), 1);
    assert_eq!(routes[0].path, "/api/temp");
    assert_eq!(routes[0].flow_id, "v1");
    assert_eq!(routes[0].responses, vec![("r1".into(), 200u16)]);
}

#[tokio::test]
async fn static_asset_lookup_goes_through_port() {
    let svc = service(FakeRepo::new(true)).await;
    match svc.static_asset("index.html") {
        StaticLookup::Found(a) => assert_eq!(a.bytes, b"<html>ok</html>"),
        other => panic!("expected Found, got {other:?}"),
    }
    assert_eq!(svc.static_asset("missing"), StaticLookup::NotFound);
}
