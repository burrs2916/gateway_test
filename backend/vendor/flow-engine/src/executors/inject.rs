//! 定时触发节点（idaq-inject）：对齐 Node-RED 20-inject 的 typed props 求值。
//!
//! 与「passthrough 占位」的区别：本执行器真产出消息——`repeat` 决定 IO 周期，
//! `props:[{p,v,vt}]` 决定每次产出什么字段。Node-RED 的全部 11 种 typedInput
//! 均已落地：
//! - 手动字面量：str / num / bool / json / date / bin
//! - 自动引用：flow / global / msg / env / jsonata
//!
//! Node-RED 对照：`evaluateNodeProperty(value, valueType, node, msg)`（util.js:660+）。
//! `flow/global` 走 crate::context 的上下文（change 节点 `set flow.x` 可写），
//! `msg` 走节点级最近一次入站消息（手动注入按钮传入），`bin` 用 Node-RED 的
//! `{"type":"Buffer","data":[...]}` JSON 形状表示二进制。

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use serde_json::{Map, Value};

use crate::context::context;
use crate::cron::CronExpr;
use crate::error::{FlowError, FlowResult};
use crate::graph::{NodeKind, RuntimeNode};
use crate::registry::{NodeExecutor, TransformOut};

/// inject 节点执行器（全局唯一，无状态；上下文在 crate::context）。
pub struct InjectExec;

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// UTC 毫秒 → ISO 8601（Z）。不引 chrono：该 crate 在生成工程里是可选 feature，
/// inject 是最基础的节点，不能依赖可选依赖。
fn iso_utc(ms: u128) -> String {
    let secs = (ms / 1000) as i64;
    let millis = ms % 1000;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Howard Hinnant 的 days→civil 算法（无依赖、纯整数）。
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn b64_value(c: u8) -> Option<u8> {
    match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// 极简 base64 解码（避免给最基础节点引入额外依赖）。Node-RED Buffer 的
/// JSON 形状是 `{type:"Buffer",data:[...]}`，我们照这个形状出。
fn decode_base64(s: &str) -> FlowResult<Vec<u8>> {
    let mut out = Vec::new();
    let mut acc: u32 = 0;
    let mut bits = 0u32;
    for c in s.bytes().filter(|c| !c.is_ascii_whitespace()) {
        if c == b'=' {
            break;
        }
        let v = b64_value(c)
            .ok_or_else(|| FlowError::Config(format!("base64 含非法字符 {}", c as char)))? as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1u32 << bits) - 1;
        }
    }
    Ok(out)
}

/// 从任意 Value 取点路径（msg 引用 / JSONata 输入共用）。
fn get_at<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    let mut it = path.split('.');
    let mut cur = root.get(it.next()?)?;
    for seg in it {
        if seg.is_empty() {
            return None;
        }
        cur = cur.get(seg)?;
    }
    Some(cur)
}

/// 一条 props 的值求值。`vt` 是 Node-RED typedInput 的类型名。
pub fn evaluate_prop_value(
    vt: &str,
    raw: &Value,
    msg: Option<&Value>,
    flow_id: &str,
) -> FlowResult<Value> {
    match vt {
        "str" => Ok(match raw {
            Value::String(s) => Value::String(s.clone()),
            Value::Null => Value::String(String::new()),
            other => Value::String(other.to_string()),
        }),
        "num" => {
            let n = match raw {
                Value::Number(n) => n.clone(),
                Value::String(s) => serde_json::Number::from_f64(
                    s.trim().parse::<f64>().map_err(|_| {
                        FlowError::Config(format!("注入值 \"{s}\" 不是数字"))
                    })?,
                )
                .ok_or_else(|| FlowError::Config(format!("注入值 \"{s}\" 不是有限数字")))?,
                _ => return Err(FlowError::Config("注入值不是数字".into())),
            };
            Ok(Value::Number(n))
        }
        "bool" => match raw {
            Value::Bool(b) => Ok(Value::Bool(*b)),
            Value::String(s) if s.eq_ignore_ascii_case("true") => Ok(Value::Bool(true)),
            Value::String(s) if s.eq_ignore_ascii_case("false") => Ok(Value::Bool(false)),
            _ => Err(FlowError::Config("注入值不是布尔（填 true / false）".into())),
        },
        "json" => match raw {
            Value::String(s) => serde_json::from_str(s)
                .map_err(|e| FlowError::Config(format!("注入 JSON 解析失败：{e}"))),
            other => Ok(other.clone()),
        },
        // 手动：当前时间（空/ms 毫秒戳，s 秒，iso UTC 串）
        "date" => {
            let ms = now_ms();
            match raw.as_str().unwrap_or("") {
                "" | "ms" => Ok(Value::from(ms as u64)),
                "s" => Ok(Value::from((ms / 1000) as u64)),
                "iso" => Ok(Value::String(iso_utc(ms))),
                other => Err(FlowError::Config(format!(
                    "不支持的日期格式 \"{other}\"；当前支持留空/ms/s/iso"
                ))),
            }
        }
        // 手动：Buffer。已有 Buffer 形状原样透传；字符串按 base64 解码。
        "bin" => bin_value(raw),
        // 自动：flow / global 上下文（change 节点 `set flow.x / global.x` 写入）
        "flow" | "global" => {
            let path = raw.as_str().unwrap_or("").trim();
            if path.is_empty() {
                return Err(FlowError::Config(format!("{vt} 引用路径不能为空")));
            }
            context()
                .get(vt, flow_id, path)
                .ok_or_else(|| FlowError::Config(format!("{vt} 上下文 {path} 尚未设置")))
        }
        // 自动：本次入站 msg 的属性（手动注入按钮传进来的消息）
        "msg" => {
            let path = raw.as_str().unwrap_or("").trim();
            if path.is_empty() {
                return Err(FlowError::Config("msg 引用路径不能为空".into()));
            }
            msg.and_then(|m| get_at(m, path))
                .cloned()
                .ok_or_else(|| FlowError::Config(format!("msg.{path} 不存在")))
        }
        // 自动：环境变量（对齐 Node-RED RED.util.evaluateEnvProperty）
        "env" => env_value(raw),
        // 自动：JSONata 表达式（对本次 msg 求值）
        "jsonata" => {
            let expr = raw.as_str().unwrap_or("").trim();
            if expr.is_empty() {
                return Err(FlowError::Config("JSONata 表达式不能为空".into()));
            }
            Ok(crate::jsonata::eval_scoped(expr, msg.cloned().as_ref().unwrap_or(&Value::Null), "inject", flow_id)?)
        }
        other => Err(FlowError::Config(format!("未知注入类型 {other}"))),
    }
}

/// 读一个环境变量：先读应用内自定义 env，未命中回落进程环境变量。
fn env_lookup(name: &str) -> Option<Value> {
    crate::context::context()
        .get("env", "", name)
        .or_else(|| std::env::var(name).ok().map(Value::String))
}

/// 对齐 Node-RED `RED.util.evaluateEnvProperty`：
/// - `${NAME}` → 整段取该变量（保留原类型）；
/// - `前缀${A}中段${B}后缀` → 混合插值，逐段替换成字符串；
/// - `NAME` → 直接取该变量；
/// 未定义的变量给空串（Node-RED 同款，不抛错）。
fn env_value(raw: &Value) -> FlowResult<Value> {
    let text = raw.as_str().unwrap_or("").trim();
    if text.is_empty() {
        return Err(FlowError::Config("环境变量名不能为空".into()));
    }
    let as_text = |v: Value| match v {
        Value::String(s) => s,
        other => other.to_string(),
    };
    // 整段 `${NAME}`（内部不允许再出现 `}`，与 Node-RED /^\${[^}]+}$/ 一致）
    if let Some(inner) = text.strip_prefix("${").and_then(|s| s.strip_suffix('}')) {
        if !inner.is_empty() && !inner.contains('}') {
            return Ok(env_lookup(inner).unwrap_or(Value::String(String::new())));
        }
    }
    if text.contains("${") {
        // 混合插值：FOO${ENV_VAR}BAR
        let mut out = String::new();
        let mut rest = text;
        while let Some(start) = rest.find("${") {
            out.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            let Some(end) = after.find('}') else {
                // 没闭合的 `${` 原样保留
                out.push_str(&rest[start..]);
                rest = "";
                break;
            };
            let name = &after[..end];
            if let Some(v) = env_lookup(name) {
                out.push_str(&as_text(v));
            }
            rest = &after[end + 1..];
        }
        out.push_str(rest);
        return Ok(Value::String(out));
    }
    Ok(env_lookup(text).unwrap_or(Value::String(String::new())))
}

/// Buffer 取值，兼容三种口径：
/// - Node-RED 已编码的 `{type:"Buffer", data:[...]}` → 原样透传；
/// - Node-RED typedInput 存的 JSON 字节数组（`"[104,105]"` 或数组值）→ 字节；
/// - JSON 字符串（`"\"hi\""`）→ 按 UTF-8 取字节（Node-RED `Buffer.from(string)`）；
/// - 其它字符串 → 按 base64 解码（本编辑器历史口径）。
fn bin_value(raw: &Value) -> FlowResult<Value> {
    let bytes_to_value = |data: Vec<u8>| {
        serde_json::json!({ "type": "Buffer", "data": data })
    };
    let array_to_bytes = |arr: &[Value]| -> FlowResult<Vec<u8>> {
        arr.iter()
            .map(|v| {
                v.as_u64()
                    .filter(|n| *n <= 255)
                    .map(|n| n as u8)
                    .ok_or_else(|| FlowError::Config("bin 字节数组元素必须是 0~255 的整数".into()))
            })
            .collect()
    };
    match raw {
        Value::Object(o)
            if o.get("type").and_then(|v| v.as_str()) == Some("Buffer")
                && o.get("data").is_some_and(|v| v.is_array()) =>
        {
            Ok(raw.clone())
        }
        Value::Array(arr) => Ok(bytes_to_value(array_to_bytes(arr)?)),
        Value::String(s) => {
            let trimmed = s.trim();
            if let Ok(parsed) = serde_json::from_str::<Value>(trimmed) {
                match parsed {
                    Value::Array(arr) => return Ok(bytes_to_value(array_to_bytes(&arr)?)),
                    Value::String(inner) => return Ok(bytes_to_value(inner.into_bytes())),
                    _ => {}
                }
            }
            Ok(bytes_to_value(decode_base64(s)?))
        }
        _ => Err(FlowError::Config(
            "bin 类型需要 base64 字符串、JSON 字节数组或 Buffer 对象".into(),
        )),
    }
}


pub fn set_msg_property(msg: &mut Map<String, Value>, path: &str, value: Value) -> FlowResult<()> {
    let segs: Vec<&str> = path.split('.').collect();
    if segs.is_empty() || segs.iter().any(|s| s.is_empty()) {
        return Err(FlowError::Config(format!("属性名 \"{path}\" 不合法（空段）")));
    }
    if segs.iter().any(|s| matches!(*s, "__proto__" | "constructor" | "prototype")) {
        return Err(FlowError::Config(format!("属性名 \"{path}\" 含禁用键")));
    }
    let mut cur = msg;
    for seg in &segs[..segs.len() - 1] {
        let entry = cur
            .entry((*seg).to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if !entry.is_object() {
            *entry = Value::Object(Map::new());
        }
        cur = entry.as_object_mut().expect("just normalized to object");
    }
    cur.insert(segs[segs.len() - 1].to_string(), value);
    Ok(())
}

/// 按 props 构造注入消息；`inbound` 是手动注入传进来的消息（可为 None）。
pub fn build_inject_msg(node: &RuntimeNode, inbound: Option<&Value>) -> FlowResult<Value> {
    let flow_id = node
        .config
        .get("__flow_id__")
        .and_then(|v| v.as_str())
        .unwrap_or("default");
    // Node-RED 同款 `__user_inject_props__`：手动注入请求可携带一组 `[{p,v,vt}]`，
    // 本次注入改用这些属性（编辑器属性面板「立即注入」把表单当前值带过来，未保存也生效）。
    // 该控制字段本身不能混进注入出来的消息（Node-RED 同样 delete）。
    let user_props: Option<Vec<Value>> = inbound
        .and_then(|v| v.get("__user_inject_props__"))
        .and_then(|v| v.as_array())
        .cloned();
    let cleaned_inbound: Option<Value> = inbound.map(|v| match v {
        Value::Object(m) if m.contains_key("__user_inject_props__") => {
            let mut m = m.clone();
            m.remove("__user_inject_props__");
            Value::Object(m)
        }
        other => other.clone(),
    });
    let effective_msg = cleaned_inbound.clone().or_else(|| context().get_msg(&node.id));
    let config_props = node.config.get("props").and_then(|v| v.as_array());
    let Some(props) = user_props.as_ref().or(config_props) else {
        return Ok(cleaned_inbound.unwrap_or_else(|| serde_json::json!({
            "payload": node.config.get("payload").cloned().unwrap_or(Value::Null),
            "topic": node.config.get("topic").cloned().unwrap_or(Value::Null),
        })));
    };
    let mut msg = Map::new();
    for prop in props {
        let Some(obj) = prop.as_object() else { continue };
        let path = obj.get("p").and_then(|v| v.as_str()).unwrap_or("payload");
        let vt = obj.get("vt").and_then(|v| v.as_str()).unwrap_or("str");
        let raw = obj.get("v").cloned().unwrap_or(Value::Null);
        let value = evaluate_prop_value(vt, &raw, effective_msg.as_ref(), flow_id)?;
        set_msg_property(&mut msg, path, value)?;
    }
    Ok(Value::Object(msg))
}

#[async_trait]
impl NodeExecutor for InjectExec {
    fn handles(&self) -> &'static str {
        "idaq-inject"
    }

    fn kind(&self) -> NodeKind {
        NodeKind::Inject
    }

    /// 手动探针（编辑器「注入一次」按钮 / Agent API flow_probe）：
    /// 用配置里的 props 产出消息；`vt=msg` 从本次入站消息取值。
    fn transform(&self, node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
        tracing::info!(node = %node.id, payload = %payload, "flow inject manual");
        Ok(TransformOut::Value(build_inject_msg(node, Some(&payload))?))
    }

    fn io_period_ms(&self, node: &RuntimeNode) -> Option<u64> {
        // crontab 模式：引擎以 1s 粒度调用 poll，命中判定与去重在 poll 内完成。
        if node
            .config
            .get("crontab")
            .and_then(|v| v.as_str())
            .is_some_and(|s| !s.trim().is_empty())
        {
            return Some(1000);
        }
        // repeat 对齐 Node-RED：单位=秒。兼容旧数据——历史默认值 5000 是毫秒，
        // 阈值 >1000 视为旧毫秒值原样采用；<=1000 视为新秒值 ×1000。
        let raw = node.config.get("repeat")?.as_f64()?;
        if raw <= 0.0 || !raw.is_finite() {
            return None;
        }
        let ms = if raw > 1000.0 {
            raw as u64
        } else {
            (raw * 1000.0) as u64
        };
        (ms > 0 && ms <= 2_147_483_000).then_some(ms)
    }

    /// Node-RED `once`：部署后 onceDelay 秒先发一次，与 repeat/crontab 独立可叠加。
    fn once_delay_ms(&self, node: &RuntimeNode) -> Option<u64> {
        let once = node
            .config
            .get("once")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !once {
            return None;
        }
        let delay_sec = node
            .config
            .get("onceDelay")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.1);
        Some((delay_sec * 1000.0).max(1.0) as u64)
    }

    /// once 触发与定时触发同一条求值路径（props → msg），但不受 crontab 命中约束。
    async fn fire_once(&self, node: &RuntimeNode) -> FlowResult<Value> {
        build_inject_msg(node, None)
    }

    async fn poll(&self, node: &RuntimeNode) -> FlowResult<Value> {
        let crontab = node
            .config
            .get("crontab")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty());
        let Some(expr) = crontab else {
            return build_inject_msg(node, None);
        };
        // 非法表达式如实报错（引擎退避+红点可见），绝不静默降级成周期注入。
        let cron = CronExpr::parse(expr)?;
        // 去重时间片（flow 上下文）：5 段 cron 按分钟、6 段（含秒）按秒——
        // 之前一律按分钟，`*/5 * * * * *` 会被压成每分钟一次（Node-RED cronosjs 是每 5 秒一次）。
        let flow_id = node
            .config
            .get("__flow_id__")
            .and_then(|v| v.as_str())
            .unwrap_or("default");
        let key = format!("__cron_last_{}", node.id);
        let since = context().get("flow", flow_id, &key).and_then(|v| v.as_i64());
        // 未命中：空轮询，引擎不路由、不退避（对齐 mqtt 收件箱空等语义）。
        let Some(slot) = cron.last_hit_slot(since) else {
            return Ok(Value::Null);
        };
        context().set("flow", flow_id, &key, serde_json::json!(slot));
        build_inject_msg(node, None)
    }
}

pub fn executor() -> Arc<dyn NodeExecutor> {
    Arc::new(InjectExec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn inject_node(mut config: Map<String, Value>, flow_id: &str) -> RuntimeNode {
        config.insert("__flow_id__".into(), serde_json::json!(flow_id));
        RuntimeNode {
            id: "inj".into(),
            kind: NodeKind::Inject,
            wires: vec![vec![]],
            config,
            deps: HashMap::new(),
        }
    }

    // 用例①：手动字面量——str/num/bool/json/bin，一次注入多个属性
    #[tokio::test]
    async fn case1_manual_literal_props() {
        let cfg = Map::from_iter([(
            "props".into(),
            serde_json::json!([
                {"p": "payload", "v": 42, "vt": "num"},
                {"p": "topic", "v": "sensor/1", "vt": "str"},
                {"p": "alarm", "v": true, "vt": "bool"},
                {"p": "meta", "v": "{\"k\":1}", "vt": "json"},
                {"p": "sample.temp", "v": 23, "vt": "num"},
                {"p": "raw", "v": "aGk=", "vt": "bin"}
            ]),
        )]);
        let out = InjectExec.poll(&inject_node(cfg, "f1")).await.unwrap();
        assert_eq!(
            out,
            serde_json::json!({
                "payload": 42,
                "topic": "sensor/1",
                "alarm": true,
                "meta": {"k": 1},
                "sample": {"temp": 23},
                "raw": {"type": "Buffer", "data": [104, 105]}
            })
        );
    }

    // 用例②：自动取值——date / env / flow / global / msg / jsonata
    // Node-RED 同款 `__user_inject_props__`：本次注入改用请求携带的属性，且控制字段不进消息。
    #[tokio::test]
    async fn user_inject_props_override_config_props() {
        let _guard = crate::context::test_guard();
        context().clear();
        let node = inject_node(
            Map::from_iter([(
                "props".into(),
                serde_json::json!([{"p": "payload", "v": "from-config", "vt": "str"}]),
            )]),
            "f1",
        );
        // 属性面板当前表单值（未保存）优先于已部署配置
        let inbound = serde_json::json!({
            "__user_inject_props__": [
                {"p": "payload", "v": "from-form", "vt": "str"},
                {"p": "topic", "v": "t/1", "vt": "str"}
            ]
        });
        let msg = build_inject_msg(&node, Some(&inbound)).unwrap();
        assert_eq!(msg, serde_json::json!({"payload": "from-form", "topic": "t/1"}));
        assert!(msg.get("__user_inject_props__").is_none(), "控制字段不能混进注入消息");
        // vt=msg 求值时也看不到控制字段
        let inbound2 = serde_json::json!({
            "__user_inject_props__": [{"p": "echo", "v": "__user_inject_props__", "vt": "msg"}],
            "other": 1
        });
        assert!(build_inject_msg(&node, Some(&inbound2)).is_err());
        // 没有控制字段时照常读配置 props
        let plain = build_inject_msg(&node, Some(&serde_json::json!({}))).unwrap();
        assert_eq!(plain, serde_json::json!({"payload": "from-config"}));
    }

    // 用例②：自动取值——date / env / flow / global / msg / jsonata
    #[tokio::test]
    async fn case2_automatic_values() {
        let _guard = crate::context::test_guard();
        context().clear();
        let ms = evaluate_prop_value("date", &Value::Null, None, "f1").unwrap();
        assert!(ms.as_u64().unwrap() > 1_700_000_000_000);
        let iso = evaluate_prop_value("date", &serde_json::json!("iso"), None, "f1").unwrap();
        assert_eq!(iso.as_str().unwrap().len(), 24);

        std::env::set_var("IDAQ_INJECT_TEST_ENV", "from-env");
        assert_eq!(
            evaluate_prop_value("env", &serde_json::json!("IDAQ_INJECT_TEST_ENV"), None, "f1").unwrap(),
            serde_json::json!("from-env")
        );
        std::env::remove_var("IDAQ_INJECT_TEST_ENV");

        context().set("global", "f1", "device.id", serde_json::json!("GW-7"));
        assert_eq!(
            evaluate_prop_value("global", &serde_json::json!("device.id"), None, "f1").unwrap(),
            serde_json::json!("GW-7")
        );
        context().set("flow", "f1", "count", serde_json::json!(3));
        assert_eq!(
            evaluate_prop_value("flow", &serde_json::json!("count"), None, "f1").unwrap(),
            serde_json::json!(3)
        );
        assert!(evaluate_prop_value("flow", &serde_json::json!("count"), None, "f2").is_err());

        let msg = serde_json::json!({"payload": {"temp": 21}});
        assert_eq!(
            evaluate_prop_value("msg", &serde_json::json!("payload.temp"), Some(&msg), "f1").unwrap(),
            serde_json::json!(21)
        );
        let ja = evaluate_prop_value("jsonata", &serde_json::json!("payload.temp * 2"), Some(&msg), "f1").unwrap();
        assert_eq!(ja, serde_json::json!(42));
        context().clear();
    }

    // 用例③：失败可见 + 旧数据兼容 + 手动注入走 props
    #[tokio::test]
    async fn case3_errors_legacy_and_manual() {
        let _guard = crate::context::test_guard();
        context().clear();
        assert!(evaluate_prop_value("flow", &serde_json::json!("missing"), None, "f1").is_err());
        assert!(evaluate_prop_value("jsonata", &serde_json::json!("payload.["), None, "f1").is_err());
        let legacy = inject_node(
            Map::from_iter([
                ("payload".into(), serde_json::json!("hello")),
                ("topic".into(), serde_json::json!("t1")),
            ]),
            "f1",
        );
        assert_eq!(
            InjectExec.poll(&legacy).await.unwrap(),
            serde_json::json!({"payload": "hello", "topic": "t1"})
        );

        let cfg = Map::from_iter([(
            "props".into(),
            serde_json::json!([
                {"p": "payload", "v": "payload.temp", "vt": "msg"},
                {"p": "who", "v": "device.id", "vt": "global"}
            ]),
        )]);
        let node = inject_node(cfg, "f1");
        context().set("global", "f1", "device.id", serde_json::json!("GW-7"));
        let out = InjectExec
            .transform(&node, serde_json::json!({"payload": {"temp": 18}}))
            .unwrap();
        let TransformOut::Value(v) = out else { panic!("expect Value") };
        assert_eq!(v, serde_json::json!({"payload": 18, "who": "GW-7"}));
        context().clear();
    }

    #[test]
    fn period_and_once_delay() {
        let exec = InjectExec;
        let n = inject_node(Map::from_iter([("repeat".into(), serde_json::json!(5000))]), "f1");
        assert_eq!(exec.io_period_ms(&n), Some(5000));
        let n = inject_node(Map::from_iter([("repeat".into(), serde_json::json!(0))]), "f1");
        assert_eq!(exec.io_period_ms(&n), None);
        let n = inject_node(
            Map::from_iter([
                ("once".into(), serde_json::json!(true)),
                ("onceDelay".into(), serde_json::json!(2.5)),
            ]),
            "f1",
        );
        assert_eq!(exec.once_delay_ms(&n), Some(2500));
        // once 不再借用「首次 poll 延时」通道：没有 repeat/crontab 时 io_period 仍是 None。
        assert_eq!(exec.io_period_ms(&n), None);
        assert_eq!(exec.initial_delay_ms(&n), 0);
        let off = inject_node(Map::from_iter([("once".into(), serde_json::json!(false))]), "f1");
        assert_eq!(exec.once_delay_ms(&off), None);
    }

    // 用例④：repeat 单位对齐 Node-RED（秒）；旧毫秒数据兼容；cron 走 1s 检查。
    #[test]
    fn repeat_seconds_and_cron_period() {
        let exec = InjectExec;
        let sec5 = inject_node(Map::from_iter([("repeat".into(), serde_json::json!(5))]), "f1");
        assert_eq!(exec.io_period_ms(&sec5), Some(5000), "repeat=5 应解释为 5 秒");
        let legacy = inject_node(Map::from_iter([("repeat".into(), serde_json::json!(5000))]), "f1");
        assert_eq!(exec.io_period_ms(&legacy), Some(5000), "旧毫秒值 5000 原样兼容");
        let zero = inject_node(Map::from_iter([("repeat".into(), serde_json::json!(0))]), "f1");
        assert_eq!(exec.io_period_ms(&zero), None);
        let cron = inject_node(
            Map::from_iter([("crontab".into(), serde_json::json!("*/5 * * * *"))]),
            "f1",
        );
        assert_eq!(exec.io_period_ms(&cron), Some(1000), "cron 模式 1s 粒度检查");
    }

    // 用例⑤：cron 命中注入、同分钟去重、非法表达式如实报错。
    #[tokio::test]
    async fn cron_fires_once_per_minute_and_reports_bad_expr() {
        let _guard = crate::context::test_guard();
        context().clear();
        let props = serde_json::json!([{"p": "payload", "v": "tick", "vt": "str"}]);
        let tick = serde_json::json!({"payload": "tick"});

        // 5 段 cron：按分钟去重（本分钟触发过 → 空轮询；上一分钟触发过 → 本分钟触发）
        let five = inject_node(
            Map::from_iter([("crontab".into(), serde_json::json!("* * * * *")), ("props".into(), props.clone())]),
            "f1",
        );
        let minute = chrono::Local::now().timestamp().div_euclid(60);
        context().set("flow", "f1", "__cron_last_inj", serde_json::json!(minute));
        assert!(InjectExec.poll(&five).await.unwrap().is_null(), "5 段：同一分钟只触发一次");
        context().set("flow", "f1", "__cron_last_inj", serde_json::json!(minute - 1));
        assert_eq!(InjectExec.poll(&five).await.unwrap(), tick, "5 段：新的一分钟应触发");

        // 6 段 cron（含秒）：按秒去重——上一秒触发过 → 本秒触发；同一秒内再 poll → 空轮询
        let six = inject_node(
            Map::from_iter([("crontab".into(), serde_json::json!("* * * * * *")), ("props".into(), props)]),
            "f1",
        );
        let sec = chrono::Local::now().timestamp();
        context().set("flow", "f1", "__cron_last_inj", serde_json::json!(sec - 1));
        assert_eq!(InjectExec.poll(&six).await.unwrap(), tick, "6 段：每秒都命中");
        if chrono::Local::now().timestamp() == sec {
            assert!(InjectExec.poll(&six).await.unwrap().is_null(), "6 段：同一秒只触发一次");
        }

        let bad = inject_node(
            Map::from_iter([("crontab".into(), serde_json::json!("bad expr"))]),
            "f1",
        );
        assert!(InjectExec.poll(&bad).await.is_err(), "非法 cron 应报 Config 错误");
        context().clear();
    }

    // env：${VAR} 整段取值、混合插值、裸名直取、未定义给空串（Node-RED evaluateEnvProperty 口径）
    #[tokio::test]
    async fn env_supports_braces_and_mixed_interpolation() {
        let _guard = crate::context::test_guard();
        context().clear();
        std::env::set_var("IDAQ_INJ_ENV_A", "alpha");
        std::env::set_var("IDAQ_INJ_ENV_B", "beta");
        let ev = |v: &str| evaluate_prop_value("env", &serde_json::json!(v), None, "f1");
        assert_eq!(ev("IDAQ_INJ_ENV_A").unwrap(), serde_json::json!("alpha"));
        assert_eq!(ev("${IDAQ_INJ_ENV_A}").unwrap(), serde_json::json!("alpha"));
        assert_eq!(
            ev("x-${IDAQ_INJ_ENV_A}-${IDAQ_INJ_ENV_B}-y").unwrap(),
            serde_json::json!("x-alpha-beta-y")
        );
        // 未定义变量：Node-RED 同款给空串，不报错
        assert_eq!(ev("${IDAQ_INJ_ENV_MISSING}").unwrap(), serde_json::json!(""));
        assert_eq!(ev("IDAQ_INJ_ENV_MISSING").unwrap(), serde_json::json!(""));
        assert_eq!(
            ev("a${IDAQ_INJ_ENV_MISSING}b").unwrap(),
            serde_json::json!("ab")
        );
        // 应用内自定义 env 优先于进程环境变量（${VAR} 也走同一查找）
        context().set("env", "", "IDAQ_INJ_ENV_A", serde_json::json!("app-alpha"));
        assert_eq!(ev("${IDAQ_INJ_ENV_A}").unwrap(), serde_json::json!("app-alpha"));
        assert_eq!(ev("v=${IDAQ_INJ_ENV_A}").unwrap(), serde_json::json!("v=app-alpha"));
        // 空名报错；没闭合的 ${ 原样保留
        assert!(ev("  ").is_err());
        assert_eq!(ev("a${b").unwrap(), serde_json::json!("a${b"));
        std::env::remove_var("IDAQ_INJ_ENV_A");
        std::env::remove_var("IDAQ_INJ_ENV_B");
        context().clear();
    }

    // bin：Node-RED 的 JSON 字节数组 / JSON 字符串 / Buffer 对象，以及本编辑器历史 base64 字符串
    #[tokio::test]
    async fn bin_accepts_node_red_shapes() {
        let _guard = crate::context::test_guard();
        let bin = |raw: Value| evaluate_prop_value("bin", &raw, None, "f1");
        let expect = serde_json::json!({"type": "Buffer", "data": [104, 105]});
        assert_eq!(bin(serde_json::json!("aGk=")).unwrap(), expect, "base64 字符串");
        assert_eq!(bin(serde_json::json!("[104,105]")).unwrap(), expect, "JSON 数组字符串（Node-RED typedInput 存法）");
        assert_eq!(bin(serde_json::json!([104, 105])).unwrap(), expect, "JSON 数组值");
        assert_eq!(bin(serde_json::json!("\"hi\"")).unwrap(), expect, "JSON 字符串按 UTF-8 取字节");
        assert_eq!(bin(expect.clone()).unwrap(), expect, "Buffer 对象原样透传");
        assert!(bin(serde_json::json!("[104,300]")).is_err(), "越界字节应报错");
        assert!(bin(serde_json::json!(42)).is_err(), "数字不是合法 bin 取值");
    }
}
