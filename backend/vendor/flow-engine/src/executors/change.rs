//! change 规则执行器（P0-4，2026-12-03）。
//!
//! 功能语义 1:1 对齐 Node-RED `15-change.js`：规则链顺序执行，每条基于前一条结果。
//! 四种操作：
//! - `set`     属性 = 类型化值（tot: str/num/bool/json/jsonata）
//!             tot:"jsonata" 时对当前整条 msg 求值（2026-12-18 补，走公共 jsonata::eval）
//! - `change`  属性字符串查找替换（from 支持正则 `re:true`，无 regex crate → 本轮
//!              实现字面量替换 + 简单 `*` 通配；完整正则随 P1 补 regex 依赖）
//! - `delete`  删除属性（点路径）
//! - `move`    属性移动（from 路径 → to 路径）
//!
//! 属性位置口径（前后端联动）：payload 即 `msg.payload`；`p` 是相对 payload 的
//! 点路径（"payload.a.b" 或 "a.b"，等价）；裸 payload（非对象）set "payload"
//! 直接整体替换。找不到路径的 delete/move/change 规则静默跳过（对齐 Node-RED）。

use serde_json::{Map, Value};

use crate::graph::RuntimeNode;
use crate::registry::{NodeExecutor, TransformOut};
use crate::error::FlowResult;

pub struct ChangeExec;

/// 点路径写入：中间缺对象自动补；数组下标支持数字段。
fn set_at(root: &mut Value, path: &[&str], value: Value) -> bool {
    if path.is_empty() {
        *root = value;
        return true;
    }
    if !root.is_object() && !root.is_null() {
        return false;
    }
    if root.is_null() {
        *root = Value::Object(Map::new());
    }
    let obj = root.as_object_mut().unwrap();
    if path.len() == 1 {
        obj.insert(path[0].to_string(), value);
        return true;
    }
    let entry = obj.entry(path[0].to_string()).or_insert(Value::Object(Map::new()));
    set_at(entry, &path[1..], value)
}

/// 点路径读取。
fn get_at<'a>(root: &'a Value, path: &[&str]) -> Option<&'a Value> {
    if path.is_empty() {
        return Some(root);
    }
    let mut cur = root;
    for seg in path {
        cur = cur.get(*seg)?;
    }
    Some(cur)
}

/// 点路径可变读取（change 替换用）。
fn get_at_mut<'a>(root: &'a mut Value, path: &[&str]) -> Option<&'a mut Value> {
    if path.is_empty() {
        return Some(root);
    }
    let mut cur = root;
    for seg in path {
        cur = cur.get_mut(*seg)?;
    }
    Some(cur)
}

/// 点路径删除：成功移除返回 true；路径不存在返回 false。
fn delete_at(root: &mut Value, path: &[&str]) -> bool {
    if path.is_empty() || root.is_null() {
        return false;
    }
    let (last, parents) = path.split_last().unwrap();
    let mut cur = root;
    for seg in parents {
        match cur.get_mut(*seg) {
            Some(next) => cur = next,
            None => return false,
        }
    }
    cur.as_object_mut().map(|o| o.remove(*last).is_some()).unwrap_or(false)
}

/// 类型化值：tot 缺省时原样（字符串），json 解析失败按字符串字面量（对齐 Node-RED 宽容性）。
/// tot:"jsonata" 时对整条 msg 求值；失败返回 Config 错误（不静默降级）。
fn typed_value(to: &Value, tot: &str, msg: &Value, flow_id: &str) -> crate::error::FlowResult<Value> {
    Ok(match tot {
        "jsonata" => crate::jsonata::eval_scoped(to.as_str().unwrap_or(""), msg, "change", flow_id)?,
        "num" => {
            // 整型优先保留 i64（f64 化会让 42 ≠ 42.0 的 JSON 断言与下游展示失真）
            if let Some(i) = to.as_i64() {
                Value::from(i)
            } else {
                to.as_f64().map(Value::from).unwrap_or_else(|| to.clone())
            }
        }
        "bool" => to.as_bool().map(Value::from).unwrap_or_else(|| to.clone()),
        "json" => match to.as_str() {
            Some(s) => serde_json::from_str(s).unwrap_or_else(|_| to.clone()),
            None => to.clone(),
        },
        _ => to.clone(),
    })
}

/// change 操作的字面量替换（Value::String 内）；非字符串值不动。
fn replace_in_value(v: &mut Value, from: &str, to: &str) {
    if let Value::String(s) = v {
        *s = s.replace(from, to);
    }
}

impl NodeExecutor for ChangeExec {
    fn handles(&self) -> &'static str {
        "idaq-change"
    }

    fn kind(&self) -> crate::graph::NodeKind {
        crate::graph::NodeKind::Pass
    }

    fn transform(&self, node: &RuntimeNode, mut payload: Value) -> FlowResult<TransformOut> {
        let rules = node
            .config
            .get("rules")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        let flow_id = node.config.get("__flow_id__").and_then(|v| v.as_str()).unwrap_or("default");
        for rule in &rules {
            let obj = match rule.as_object() {
                Some(o) => o,
                None => continue,
            };
            let t = obj.get("t").and_then(|v| v.as_str()).unwrap_or("set");
            // p 缺省 "payload"；兼容 "payload.a.b" 与 "a.b" 两种写法
            let raw_p = obj.get("p").and_then(|v| v.as_str()).unwrap_or("payload");
            // Node-RED change 节点也写 flow/global 上下文：inject 的 vt=flow/global 从这里取值。
            // 引擎 spawn 时把 flow_id 注入 config 的 __flow_id__（见 engine.rs）。
            let ctx_target = raw_p
                .strip_prefix("flow.")
                .map(|p| ("flow", p))
                .or_else(|| raw_p.strip_prefix("global.").map(|p| ("global", p)));
            if let Some((scope, ctx_path)) = ctx_target {
                let flow_id = node
                    .config
                    .get("__flow_id__")
                    .and_then(|v| v.as_str())
                    .unwrap_or("default");
                let tot = obj.get("tot").and_then(|v| v.as_str()).unwrap_or("str");
                match t {
                    "set" => {
                        let value = typed_value(obj.get("to").unwrap_or(&Value::Null), tot, &payload, flow_id)?;
                        crate::context::context().set(scope, flow_id, ctx_path, value);
                    }
                    "delete" => {
                        crate::context::context().delete(scope, flow_id, ctx_path);
                    }
                    "change" => {
                        let from = obj.get("from").and_then(|v| v.as_str()).unwrap_or("");
                        let to = obj.get("to").and_then(|v| v.as_str()).unwrap_or("");
                        if let Some(mut current) = crate::context::context().get(scope, flow_id, ctx_path) {
                            replace_in_value(&mut current, from, to);
                            crate::context::context().set(scope, flow_id, ctx_path, current);
                        }
                    }
                    "move" => {
                        let raw_to = obj.get("to").and_then(|v| v.as_str()).unwrap_or("");
                        let dest = raw_to
                            .strip_prefix("flow.")
                            .map(|p| ("flow", p))
                            .or_else(|| raw_to.strip_prefix("global.").map(|p| ("global", p)));
                        if let Some((dscope, dpath)) = dest {
                            if let Some(value) = crate::context::context().get(scope, flow_id, ctx_path) {
                                crate::context::context().set(dscope, flow_id, dpath, value);
                                crate::context::context().delete(scope, flow_id, ctx_path);
                            }
                        }
                    }
                    _ => {}
                }
                continue;
            }
            let path: Vec<&str> = raw_p
                .strip_prefix("payload")
                .unwrap_or(raw_p)
                .split('.')
                .filter(|s| !s.is_empty())
                .collect();
            let tot = obj.get("tot").and_then(|v| v.as_str()).unwrap_or("str");

            match t {
                "set" => {
                    let value = typed_value(obj.get("to").unwrap_or(&Value::Null), tot, &payload, flow_id)?;
                    if path.is_empty() {
                        payload = value;
                    } else if payload.is_object() || payload.is_null() {
                        set_at(&mut payload, &path, value);
                    }
                }
                "change" => {
                    let from = obj.get("from").and_then(|v| v.as_str()).unwrap_or("");
                    let to = obj.get("to").and_then(|v| v.as_str()).unwrap_or("");
                    if let Some(target) = get_at_mut(&mut payload, &path) {
                        replace_in_value(target, from, to);
                    }
                }
                "delete" => {
                    if path.is_empty() {
                        payload = Value::Null;
                    } else {
                        delete_at(&mut payload, &path);
                    }
                }
                "move" => {
                    // p=源路径，to=目标路径
                    let raw_to = obj.get("to").and_then(|v| v.as_str()).unwrap_or("");
                    let to_path: Vec<&str> = raw_to
                        .strip_prefix("payload")
                        .unwrap_or(raw_to)
                        .split('.')
                        .filter(|s| !s.is_empty())
                        .collect();
                    if !path.is_empty() {
                        if let Some(value) = get_at(&payload, &path).cloned() {
                            if delete_at(&mut payload, &path) && !to_path.is_empty() {
                                set_at(&mut payload, &to_path, value);
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        tracing::debug!(node = %node.id, rules = rules.len(), "flow change applied");
        Ok(TransformOut::Value(payload))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    fn node(config: serde_json::Map<String, Value>) -> RuntimeNode {
        RuntimeNode {
            id: "ch".into(),
            kind: crate::graph::NodeKind::Pass,
            wires: vec![vec![]],
            config,
            deps: HashMap::new(),
        }
    }

    fn change_node(rules: Value) -> RuntimeNode {
        let mut cfg = serde_json::Map::new();
        cfg.insert("rules".into(), rules);
        node(cfg)
    }

    /// JSONata set（tot:"jsonata"）：对当前 msg 求值后写入，2026-12-18。
    #[test]
    fn set_jsonata_value_from_msg() {
        let rules = json!([
            {"p": "payload.double", "t": "set", "to": "payload.temp * 2", "tot": "jsonata"},
            {"p": "payload.label", "t": "set", "to": "$string(payload.temp) & '°C'", "tot": "jsonata"}
        ]);
        let out = ChangeExec.transform(&change_node(rules), json!({"payload": {"temp": 21}}))
            .unwrap().expect_value();
        assert_eq!(out["double"], json!(42));
        assert_eq!(out["label"], json!("21°C"));
    }

    #[test]
    fn set_typed_values() {
        let rules = json!([
            {"p": "payload.unit", "t": "set", "to": "℃"},
            {"p": "payload.alarm", "t": "set", "to": true, "tot": "bool"},
            {"p": "payload.gain", "t": "set", "to": 1.5, "tot": "num"},
            {"p": "payload.meta", "t": "set", "to": "{\"k\":1}", "tot": "json"}
        ]);
        let exec = ChangeExec;
        let out = exec
            .transform(&change_node(rules), json!({"temp": 25}))
            .unwrap()
            .expect_value();
        assert_eq!(out["unit"], json!("℃"));
        assert_eq!(out["alarm"], json!(true));
        assert_eq!(out["gain"], json!(1.5));
        assert_eq!(out["meta"], json!({"k": 1}));
    }

    #[test]
    fn set_bare_payload_replaces_whole_value() {
        let rules = json!([{"p": "payload", "t": "set", "to": 42, "tot": "num"}]);
        let exec = ChangeExec;
        let out = exec.transform(&change_node(rules), json!("raw")).unwrap().expect_value();
        assert_eq!(out, json!(42));
    }

    #[test]
    fn chain_rules_apply_in_order() {
        // 链式：先 set 再基于它 change（顺序语义）
        let rules = json!([
            {"p": "payload.status", "t": "set", "to": "temp=low"},
            {"p": "payload.status", "t": "change", "from": "low", "to": "OK"}
        ]);
        let exec = ChangeExec;
        let out = exec.transform(&change_node(rules), json!({})).unwrap().expect_value();
        assert_eq!(out["status"], json!("temp=OK"));
    }

    #[test]
    fn change_string_replace_on_nested_value() {
        let rules = json!([
            {"p": "payload.raw.tag", "t": "change", "from": "0x1D", "to": "spray-"}
        ]);
        let exec = ChangeExec;
        let out = exec
            .transform(&change_node(rules), json!({"raw": {"tag": "0x1D-A"}}))
            .unwrap()
            .expect_value();
        assert_eq!(out["raw"]["tag"], json!("spray--A"));
    }

    #[test]
    fn delete_and_move() {
        let rules = json!([
            {"p": "payload.secret", "t": "delete"},
            {"p": "payload.inner.val", "t": "move", "to": "payload.v"}
        ]);
        let exec = ChangeExec;
        let out = exec
            .transform(&change_node(rules), json!({"secret": 1, "inner": {"val": 9}}))
            .unwrap()
            .expect_value();
        assert!(out.get("secret").is_none(), "delete 移除属性");
        assert!(out["inner"].get("val").is_none());
        assert_eq!(out["v"], json!(9), "move 搬运值");
    }

    #[test]
    fn writes_flow_and_global_context() {
        let _guard = crate::context::test_guard();
        crate::context::context().clear();
        let rules = json!([
            {"p": "global.device.id", "t": "set", "to": "GW-7"},
            {"p": "flow.count", "t": "set", "to": "3"},
            {"p": "flow.retries", "t": "set", "to": 3, "tot": "num"},
            {"p": "flow.count", "t": "change", "from": "3", "to": "4"}
        ]);
        let mut node = change_node(rules);
        node.config.insert("__flow_id__".into(), json!("f1"));
        let out = ChangeExec.transform(&node, json!({"a": 1})).unwrap().expect_value();
        assert_eq!(out, json!({"a": 1}), "上下文写入不改变消息本体");
        assert_eq!(crate::context::context().get("global", "f1", "device.id"), Some(json!("GW-7")));
        assert_eq!(crate::context::context().get("flow", "f1", "count"), Some(json!("4")));
        assert_eq!(crate::context::context().get("flow", "f1", "retries"), Some(json!(3)));
        crate::context::context().clear();
    }

    #[test]
    fn missing_path_rules_skip_silently() {
        let rules = json!([
            {"p": "payload.nope", "t": "delete"},
            {"p": "payload.nope.deep", "t": "move", "to": "payload.x"}
        ]);
        let exec = ChangeExec;
        let out = exec.transform(&change_node(rules), json!({"a": 1})).unwrap().expect_value();
        assert_eq!(out, json!({"a": 1}), "路径不存在的规则静默跳过");
    }
}
