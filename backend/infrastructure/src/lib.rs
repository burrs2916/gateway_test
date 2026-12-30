//! 读盘层（端口实现）：
//! - 只读：`gateway/flows.json`（编辑器发布产物）、`gateway/capability-manifest.json`（能力映射清单）、
//!   `gateway/flows.index.json`（流程索引，取流程名）；
//! - 唯一写点：`gateway/runtime-overrides.json`（运行态调参，独立于会被发布覆盖的 flows.json）；
//! - 静态资源：`frontend/dist`（SPA 回退 + 路径穿越防护）。
//!
//! 真源永远在编辑器侧，后端只是运行镜像。

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use application::ports::{FlowRepository, StaticAsset, StaticAssets, StaticLookup};
use flow_engine::manifest::CapabilityManifest;
use serde_json::{Map, Value};

/// 读盘版流程仓库：根 = 工程根（flows.json / frontend/dist 都相对它）。
pub struct FileFlowRepository {
    root: String,
}

impl FileFlowRepository {
    pub fn new(root: impl Into<String>) -> Self {
        Self { root: root.into() }
    }
}

impl FlowRepository for FileFlowRepository {
    fn flow_defs(&self) -> Vec<Map<String, Value>> {
        load_flow_defs(&self.root)
    }

    fn manifest(&self) -> Option<CapabilityManifest> {
        load_manifest(&self.root)
    }

    fn flow_names(&self) -> HashMap<String, String> {
        load_flow_names(&self.root)
    }

    fn runtime_overrides(&self, flow_id: &str) -> Value {
        load_runtime_overrides(&self.root)
            .get(flow_id)
            .cloned()
            .unwrap_or_else(|| Value::Object(Map::new()))
    }

    fn save_runtime_overrides(&self, flow_id: &str, node_id: &str, params: &Map<String, Value>) -> Result<Value, String> {
        write_runtime_overrides(&self.root, flow_id, node_id, params)
    }
}

/// 读盘版静态资源：`frontend/dist` 只读视图。
pub struct FsStaticAssets {
    dist: PathBuf,
}

impl FsStaticAssets {
    pub fn new(root: &str) -> Self {
        Self { dist: Path::new(root).join("frontend").join("dist") }
    }
}

impl StaticAssets for FsStaticAssets {
    fn resolve(&self, rel: &str) -> StaticLookup {
        let rel = if rel.is_empty() { "index.html" } else { rel };
        // 路径穿越防护：只允许纯普通段（拒绝 .. / 绝对路径 / 盘符前缀），再叠加 starts_with 兜底。
        let pure = Path::new(rel).components().all(|c| matches!(c, Component::Normal(_)));
        let mut file = self.dist.join(rel);
        if !pure || !file.starts_with(&self.dist) {
            return StaticLookup::Forbidden;
        }
        if !file.is_file() {
            file = self.dist.join("index.html");
        }
        let Ok(bytes) = std::fs::read(&file) else { return StaticLookup::NotFound; };
        let path = file.strip_prefix(&self.dist)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| "index.html".to_string());
        StaticLookup::Found(StaticAsset { path, bytes })
    }
}

/// 读 flows.json 并叠加上运行态覆盖（gateway/runtime-overrides.json）。
pub fn load_flow_defs(root: &str) -> Vec<Map<String, Value>> {
    let path = Path::new(root).join("gateway/flows.json");
    let Ok(raw) = std::fs::read_to_string(&path) else {
        tracing::warn!(path = %path.display(), "flows.json 不在场，引擎空跑（先在编辑器发布流程）");
        return Vec::new();
    };
    let Ok(Value::Array(nodes)) = serde_json::from_str::<Value>(&raw) else {
        tracing::warn!(path = %path.display(), "flows.json 非法（需顶层数组），引擎空跑");
        return Vec::new();
    };
    let mut defs: Vec<Map<String, Value>> = nodes.into_iter().filter_map(|n| n.as_object().cloned()).collect();
    apply_runtime_overrides(root, &mut defs);
    defs
}

/// 流程名索引：gateway/flows.index.json 的 flows[] → flowId → name（缺失/非法 = 空表）。
pub fn load_flow_names(root: &str) -> HashMap<String, String> {
    let path = Path::new(root).join("gateway/flows.index.json");
    let Ok(raw) = std::fs::read_to_string(&path) else { return HashMap::new(); };
    let Ok(doc) = serde_json::from_str::<Value>(&raw) else {
        tracing::warn!(path = %path.display(), "flows.index.json 非法，忽略（流程名回退为 id）");
        return HashMap::new();
    };
    doc.get("flows").and_then(Value::as_array).map(|flows| {
        flows.iter().filter_map(|f| {
            let id = f.get("id").and_then(Value::as_str)?;
            let name = f.get("name").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or(id);
            Some((id.to_string(), name.to_string()))
        }).collect()
    }).unwrap_or_default()
}

/// 运行态覆盖文件路径：gateway/runtime-overrides.json（独立于 flows.json —— 发布产物会被覆盖写）。
pub fn runtime_overrides_path(root: &str) -> PathBuf {
    Path::new(root).join("gateway/runtime-overrides.json")
}

/// 读覆盖表：{ flowId: { nodeId: { key: value } } }；文件不在/非法 = 空表。
pub fn load_runtime_overrides(root: &str) -> Map<String, Value> {
    let path = runtime_overrides_path(root);
    let Ok(raw) = std::fs::read_to_string(&path) else { return Map::new(); };
    let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(&raw) else {
        tracing::warn!(path = %path.display(), "runtime-overrides.json 非法，忽略");
        return Map::new();
    };
    obj.get("flows").and_then(Value::as_object).cloned().unwrap_or_default()
}

fn apply_runtime_overrides(root: &str, defs: &mut [Map<String, Value>]) {
    let flows = load_runtime_overrides(root);
    if flows.is_empty() { return; }
    for def in defs.iter_mut() {
        let id = def.get("id").and_then(Value::as_str).map(|s| s.to_string());
        let z = def.get("z").and_then(Value::as_str).map(|s| s.to_string());
        if let (Some(id), Some(z)) = (id, z) {
            if let Some(params) = flows.get(&z).and_then(|v| v.get(&id)).and_then(Value::as_object) {
                for (k, v) in params { def.insert(k.clone(), v.clone()); }
            }
        }
    }
}

/// 写覆盖（merge）：params 里值为 null 表示清除该键；空节点/空流程自动清理。返回该流程覆盖表。
pub fn write_runtime_overrides(root: &str, flow_id: &str, node_id: &str, params: &Map<String, Value>) -> Result<Value, String> {
    let path = runtime_overrides_path(root);
    let mut flows = load_runtime_overrides(root);
    let flow_entry = flows.entry(flow_id.to_string()).or_insert_with(|| Value::Object(Map::new()));
    let flow_map = flow_entry.as_object_mut().ok_or_else(|| "runtime-overrides.json 的 flows 结构非法".to_string())?;
    let node_entry = flow_map.entry(node_id.to_string()).or_insert_with(|| Value::Object(Map::new()));
    let node_map = node_entry.as_object_mut().ok_or_else(|| "runtime-overrides.json 的节点结构非法".to_string())?;
    for (k, v) in params {
        if v.is_null() { node_map.remove(k); } else { node_map.insert(k.clone(), v.clone()); }
    }
    if node_map.is_empty() { flow_map.remove(node_id); }
    if flow_map.is_empty() { flows.remove(flow_id); }
    let doc = serde_json::json!({ "flows": Value::Object(flows.clone()) });
    if let Some(parent) = path.parent() { let _ = std::fs::create_dir_all(parent); }
    let text = serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())? + "\n";
    std::fs::write(&path, text).map_err(|e| format!("写 {} 失败：{e}", path.display()))?;
    Ok(flows.get(flow_id).cloned().unwrap_or_else(|| Value::Object(Map::new())))
}

pub fn load_manifest(root: &str) -> Option<CapabilityManifest> {
    let path = Path::new(root).join("gateway/capability-manifest.json");
    let raw = std::fs::read_to_string(&path).ok()?;
    match serde_json::from_str::<CapabilityManifest>(&raw) {
        Ok(m) => Some(m),
        Err(e) => {
            tracing::warn!(path = %path.display(), error = %e, "能力清单非法，跳过类型白名单校验");
            None
        }
    }
}
