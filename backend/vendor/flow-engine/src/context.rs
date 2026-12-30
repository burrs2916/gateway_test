//! 运行时上下文（Node-RED `flow` / `global` / `msg` 语义）。
//!
//! 三个作用域共用一套点路径读写：
//! - `global`：进程级，所有流程共享；
//! - `flow`：按流程 id 隔离（引擎在 spawn 时把 flow_id 注入 node.deps）；
//! - `msg`：节点级「最近一次入站消息」暂存，给源节点（inject）的 `vt=msg` 用。
//!
//! 写入口除了 Agent API / 编辑器的 change 节点（`set flow.x / global.x`），
//! 也保留直接 `set()`，供生成工程在启动时灌初值。

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use serde_json::{Map, Value};

#[derive(Debug, Default)]
pub struct FlowContext {
    global: RwLock<Map<String, Value>>,
    flow: RwLock<HashMap<String, Map<String, Value>>>,
    msg: RwLock<HashMap<String, Value>>,
    /// 实时点位快照（进程级）：采集节点 / `$setTag` 写入，`$tag` 读取。JSONata 数采专用作用域。
    tag: RwLock<Map<String, Value>>,
    /// 自定义环境变量（进程级）：应用设置面板写入，`$env` / inject vt=env 优先读这里，
    /// 未命中再回落系统环境变量（std::env::var）。对齐 Node-RED envVarList。
    env: RwLock<Map<String, Value>>,
}

static CONTEXT: OnceLock<FlowContext> = OnceLock::new();

/// 全局唯一上下文（进程内）。测试用 `clear()` 复位。
pub fn context() -> &'static FlowContext {
    CONTEXT.get_or_init(FlowContext::default)
}

/// 测试互斥：上下文是进程级单例，并行用例各自 `clear()/set()` 会互相踩（偶发失败）。
/// 凡在测试里读写 `context()` 的用例先拿这把锁，保证串行。
#[cfg(test)]
pub(crate) fn test_guard() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn get_path(root: &Map<String, Value>, path: &str) -> Option<Value> {
    let mut it = path.split('.');
    let mut cur = root.get(it.next()?)?;
    for seg in it {
        if seg.is_empty() {
            return None;
        }
        cur = cur.get(seg)?;
    }
    Some(cur.clone())
}

fn set_path(root: &mut Map<String, Value>, path: &str, value: Value) -> bool {
    let segs: Vec<&str> = path.split('.').collect();
    if segs.is_empty() || segs.iter().any(|s| s.is_empty()) {
        return false;
    }
    if segs.iter().any(|s| matches!(*s, "__proto__" | "constructor" | "prototype")) {
        return false;
    }
    let mut cur = root;
    for seg in &segs[..segs.len() - 1] {
        let entry = cur.entry((*seg).to_string()).or_insert_with(|| Value::Object(Map::new()));
        if !entry.is_object() {
            *entry = Value::Object(Map::new());
        }
        cur = entry.as_object_mut().expect("normalized above");
    }
    cur.insert(segs[segs.len() - 1].to_string(), value);
    true
}

impl FlowContext {
    pub fn get(&self, scope: &str, flow_id: &str, path: &str) -> Option<Value> {
        match scope {
            "global" => get_path(&self.global.read().unwrap(), path),
            "flow" => {
                let all = self.flow.read().unwrap();
                all.get(flow_id).and_then(|m| get_path(m, path))
            }
            "msg" => self.msg.read().unwrap().get(flow_id).cloned(),
            "tag" => get_path(&self.tag.read().unwrap(), path),
            // env 作用域：名字即路径（变量名本身不含点也支持；含点按点路径读）
            "env" => self.env.read().unwrap().get(path).cloned()
                .or_else(|| get_path(&self.env.read().unwrap(), path)),
            _ => None,
        }
    }

    pub fn set(&self, scope: &str, flow_id: &str, path: &str, value: Value) -> bool {
        match scope {
            "global" => set_path(&mut self.global.write().unwrap(), path, value),
            "flow" => {
                let mut all = self.flow.write().unwrap();
                set_path(all.entry(flow_id.to_string()).or_default(), path, value)
            }
            "msg" => {
                self.msg.write().unwrap().insert(flow_id.to_string(), value);
                true
            }
            "tag" => set_path(&mut self.tag.write().unwrap(), path, value),
            // env 变量名不允许点路径嵌套（环境变量名是扁平的），整键写入
            "env" => { self.env.write().unwrap().insert(path.to_string(), value); true },
            _ => false,
        }
    }

    pub fn delete(&self, scope: &str, flow_id: &str, path: &str) -> bool {
        fn remove_at(root: &mut Map<String, Value>, path: &str) -> bool {
            let mut it = path.split('.');
            let first = match it.next() { Some(s) if !s.is_empty() => s, _ => return false };
            let rest: Vec<&str> = it.collect();
            if rest.is_empty() {
                return root.remove(first).is_some();
            }
            let Some(entry) = root.get_mut(first).and_then(|v| v.as_object_mut()) else { return false };
            remove_at(entry, &rest.join("."))
        }
        match scope {
            "global" => remove_at(&mut self.global.write().unwrap(), path),
            "flow" => {
                let mut all = self.flow.write().unwrap();
                all.get_mut(flow_id).is_some_and(|m| remove_at(m, path))
            }
            "msg" => self.msg.write().unwrap().remove(flow_id).is_some(),
            "tag" => remove_at(&mut self.tag.write().unwrap(), path),
            "env" => self.env.write().unwrap().remove(path).is_some(),
            _ => false,
        }
    }

    /// 列出某作用域的全部键值（env 编辑器 / Context 查看器用）。
    /// flow 作用域按 flow_id 取对应流程的整表（此前误用 "__all__" 键恒空，已修）。
    pub fn all(&self, scope: &str, flow_id: &str) -> Value {
        let map = match scope {
            "env" => self.env.read().unwrap().clone(),
            "tag" => self.tag.read().unwrap().clone(),
            "global" => self.global.read().unwrap().clone(),
            "flow" => self.flow.read().unwrap().get(flow_id).cloned().unwrap_or_default(),
            _ => Map::new(),
        };
        Value::Object(map)
    }

    pub fn set_msg(&self, node_id: &str, msg: &Value) {
        self.msg.write().unwrap().insert(node_id.to_string(), msg.clone());
    }

    pub fn get_msg(&self, node_id: &str) -> Option<Value> {
        self.msg.read().unwrap().get(node_id).cloned()
    }

    pub fn clear(&self) {
        self.global.write().unwrap().clear();
        self.flow.write().unwrap().clear();
        self.msg.write().unwrap().clear();
        self.tag.write().unwrap().clear();
        self.env.write().unwrap().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn global_flow_isolation_and_dot_paths() {
        let c = FlowContext::default();
        c.set("global", "f1", "site.name", json!("A"));
        c.set("flow", "f1", "temp", json!(21));
        c.set("flow", "f2", "temp", json!(99));
        c.set("tag", "f1", "device.temp", json!(23.5));
        assert_eq!(c.get("global", "f2", "site.name"), Some(json!("A")));
        assert_eq!(c.get("flow", "f1", "temp"), Some(json!(21)));
        assert_eq!(c.get("flow", "f2", "temp"), Some(json!(99)));
        assert_eq!(c.get("flow", "f3", "temp"), None);
        assert_eq!(c.get("tag", "any", "device.temp"), Some(json!(23.5)));
        assert!(!c.set("global", "f1", "__proto__.x", json!(1)));
        c.clear();
        assert_eq!(c.get("global", "f1", "site.name"), None);
    }
}
