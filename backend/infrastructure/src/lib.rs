//! 读盘层：flows.json（编辑器发布产物）与 capability-manifest.json（能力映射清单）。
//! 只读、不缓存、不写回——真源永远在编辑器侧，后端是运行镜像。

use std::path::Path;

use flow_engine::manifest::CapabilityManifest;
use serde_json::{Map, Value};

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
    nodes.into_iter().filter_map(|n| n.as_object().cloned()).collect()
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
