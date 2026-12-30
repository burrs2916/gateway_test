//! 集成测试：读盘适配器（端口实现）——真实文件系统上的 flows.json / 覆盖表 / 流程索引 / 静态资源。

use std::path::{Path, PathBuf};

use application::ports::{FlowRepository, StaticAssets, StaticLookup};
use infrastructure::{
    load_flow_defs, load_flow_names, write_runtime_overrides, FileFlowRepository, FsStaticAssets,
};
use serde_json::{json, Map, Value};

fn tmp_root(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idaq-gw-it-{}-{}", std::process::id(), tag));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("gateway")).unwrap();
    dir
}

fn write(path: &Path, body: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, body).unwrap();
}

fn params(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap()
}

#[test]
fn flow_defs_are_overlaid_with_runtime_overrides() {
    let root = tmp_root("defs");
    write(
        &root.join("gateway/flows.json"),
        &json!([
            { "id": "in", "type": "idaq-inject", "z": "v1", "repeat": 5 },
            { "id": "dbg", "type": "idaq-debug", "z": "v1" },
        ])
        .to_string(),
    );
    write_runtime_overrides(root.to_str().unwrap(), "v1", "in", &params(json!({ "repeat": 30 }))).unwrap();

    let defs = load_flow_defs(root.to_str().unwrap());
    let inject = defs.iter().find(|d| d["id"] == "in").unwrap();
    assert_eq!(inject["repeat"], json!(30));
    // 未被覆盖的节点保持原样
    assert_eq!(defs.iter().find(|d| d["id"] == "dbg").unwrap().get("repeat"), None);

    // 端口实现与自由函数同源
    let repo = FileFlowRepository::new(root.to_str().unwrap());
    assert_eq!(repo.runtime_overrides("v1")["in"]["repeat"], json!(30));
    assert_eq!(repo.runtime_overrides("missing"), json!({}));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn overrides_merge_clear_and_clean_up_empty_entries() {
    let root = tmp_root("overrides");
    let r = root.to_str().unwrap();
    write_runtime_overrides(r, "v1", "in", &params(json!({ "repeat": 30 }))).unwrap();
    let flow = write_runtime_overrides(r, "v1", "in", &params(json!({ "payload": "hi" }))).unwrap();
    assert_eq!(flow["in"], json!({ "repeat": 30, "payload": "hi" }));

    // null = 清除该键
    let flow = write_runtime_overrides(r, "v1", "in", &params(json!({ "repeat": null }))).unwrap();
    assert_eq!(flow["in"], json!({ "payload": "hi" }));

    // 清到空 → 节点/流程条目自动清理，文件里 flows 为空对象
    let flow = write_runtime_overrides(r, "v1", "in", &params(json!({ "payload": null }))).unwrap();
    assert_eq!(flow, json!({}));
    let raw: Value = serde_json::from_str(&std::fs::read_to_string(root.join("gateway/runtime-overrides.json")).unwrap()).unwrap();
    assert_eq!(raw, json!({ "flows": {} }));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn flow_names_come_from_index_and_fall_back_to_id() {
    let root = tmp_root("names");
    write(
        &root.join("gateway/flows.index.json"),
        &json!({
            "schema": "idaq.gateway.flows-index/v1",
            "flows": [
                { "id": "f1", "name": "温度采集" },
                { "id": "f2", "name": "  " },
                { "name": "缺 id 的条目" },
            ]
        })
        .to_string(),
    );
    let names = load_flow_names(root.to_str().unwrap());
    assert_eq!(names.get("f1").map(String::as_str), Some("温度采集"));
    assert_eq!(names.get("f2").map(String::as_str), Some("f2"));
    assert_eq!(names.len(), 2);
    let _ = std::fs::remove_dir_all(&root);
    assert!(load_flow_names(root.to_str().unwrap()).is_empty());
}

#[test]
fn static_assets_serve_files_with_spa_fallback_and_reject_traversal() {
    let root = tmp_root("static");
    write(&root.join("frontend/dist/index.html"), "<html>home</html>");
    write(&root.join("frontend/dist/console/console.js"), "console.log(1)");
    let assets = FsStaticAssets::new(root.to_str().unwrap());

    // 空路径 → index.html
    match assets.resolve("") {
        StaticLookup::Found(a) => {
            assert_eq!(a.path, "index.html");
            assert_eq!(a.bytes, b"<html>home</html>");
        }
        other => panic!("expected Found, got {other:?}"),
    }
    // 真实文件：路径相对 dist（决定 content-type）
    match assets.resolve("console/console.js") {
        StaticLookup::Found(a) => assert_eq!(a.path, "console/console.js"),
        other => panic!("expected Found, got {other:?}"),
    }
    // SPA 回退：不存在的路径落到 index.html
    match assets.resolve("screens/1/") {
        StaticLookup::Found(a) => assert_eq!(a.path, "index.html"),
        other => panic!("expected Found, got {other:?}"),
    }
    // 路径穿越：一律 Forbidden
    for bad in ["../secret", "console/../../secret", "/etc/passwd"] {
        assert_eq!(assets.resolve(bad), StaticLookup::Forbidden, "rel={bad}");
    }
    // dist 不在场 → NotFound
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(assets.resolve("index.html"), StaticLookup::NotFound);
}
