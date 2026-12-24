//! switch 条件路由执行器（P0-3，2026-12-03）。
//!
//! 功能语义 1:1 对齐 Node-RED `10-switch.js`：n 条规则 → n(+1) 个输出端口；
//! `checkall`（true=全部匹配各自发 / false=首个匹配即停）；规则表末尾支持
//! `else`（otherwise）兜底端口。判据取工业子集（拆解文档 §六 P0）：
//! eq/neq/lt/lte/gt/gte/btwn/cont/true/false/null/nnull/empty/nempty/istype/else。
//! 2026-12-18 补齐 JSONata：`t:"exp"` 表达式判据（整条 msg 求值，布尔化），
//! 以及 `vt/v2t:"jsonata"` 值表达式（比较值在运行时求值）。regex/head/tail/index/hask 仍按需补。
//!
//! 属性取值（前后端联动口径）：我们的 payload 即 Node-RED `msg.payload`。
//! `property` 支持 "payload"（裸值）与点路径 "payload.a.b"（对象内取值）。
//!
//! 输出 = `TransformOut::Multi`，端口下标 = 规则下标；末尾 else 兜底走最后端口。

use serde_json::Value;

use crate::graph::RuntimeNode;
use crate::registry::{NodeExecutor, TransformOut};
use crate::error::FlowResult;

pub struct SwitchExec;

/// 规则算子（对齐 Node-RED operators 表的工业子集）。
#[derive(Debug, Clone, PartialEq)]
enum Op {
    Eq, Neq, Lt, Lte, Gt, Gte,
    Btwn, Cont,
    True, False, Null, Nnull, Empty, Nempty,
    IsType(String),
    Exp,
    Else,
}

fn parse_op(t: &str, ty: Option<&str>) -> Option<Op> {
    let op = match t {
        "eq" => Op::Eq,
        "neq" => Op::Neq,
        "lt" => Op::Lt,
        "lte" => Op::Lte,
        "gt" => Op::Gt,
        "gte" => Op::Gte,
        "btwn" => Op::Btwn,
        "cont" => Op::Cont,
        "true" => Op::True,
        "false" => Op::False,
        "null" => Op::Null,
        "nnull" => Op::Nnull,
        "empty" => Op::Empty,
        "nempty" => Op::Nempty,
        "istype" => Op::IsType(ty.unwrap_or("string").to_string()),
        // Node-RED switch 的 expression 判据（界面叫 "JSONata exp"，存 t:"exp"）
        "exp" | "jsonata_exp" => Op::Exp,
        "else" => Op::Else,
        _ => return None,
    };
    Some(op)
}

/// 属性取值：裸值或点路径（payload 对象内）。找不到返回 None（对齐 Node-RED evaluate 失败 → undefined）。
fn get_property<'a>(payload: &'a Value, property: &str) -> Option<&'a Value> {
    let path = property.trim();
    let path = path.strip_prefix("payload").unwrap_or(path);
    if path.is_empty() {
        return Some(payload);
    }
    let mut cur = payload;
    for seg in path.split('.').filter(|s| !s.is_empty()) {
        cur = cur.get(seg)?;
    }
    Some(cur)
}

/// 数值比较：两侧都可转 f64 才比较（跨类型 = false，不模仿 JS 字符串强转）。
fn as_num(v: &Value) -> Option<f64> {
    v.as_f64()
}

fn num_cmp(a: &Value, b: &Value) -> Option<std::cmp::Ordering> {
    match (as_num(a), as_num(b)) {
        (Some(x), Some(y)) => x.partial_cmp(&y),
        _ => None,
    }
}

fn is_empty(v: &Value) -> bool {
    match v {
        Value::String(s) => s.is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        // null 视作空值（比 Node-RED 原实现更严格：原版 nempty(null)=true 是 JS quirk，
        // 工业链路上 null 不该被当作"有值"放行）。
        Value::Null => true,
        _ => false,
    }
}

fn is_type(v: &Value, ty: &str) -> bool {
    match ty {
        "array" => v.is_array(),
        "object" => matches!(v, Value::Object(_)),
        "json" => v.is_string() && serde_json::from_str::<Value>(v.as_str().unwrap()).is_ok(),
        "null" => v.is_null(),
        "number" => v.is_number(),
        "boolean" => v.is_boolean(),
        "string" => v.is_string(),
        _ => false,
    }
}

/// 单条规则判定（对齐 Node-RED applyRule 判据语义）。
fn rule_matches(op: &Op, subject: Option<&Value>, rule: &Value, rule2: &Value) -> bool {
    // else 兜底不看主体值（Node-RED 'else' 恒真）。
    let Some(v) = subject else {
        return matches!(op, Op::Else | Op::Null);
    };
    match op {
        Op::Eq => v == rule || as_num(v).zip(as_num(rule)).map(|(a, b)| a == b).unwrap_or(false),
        Op::Neq => v != rule && !as_num(v).zip(as_num(rule)).map(|(a, b)| a == b).unwrap_or(false),
        Op::Lt => num_cmp(v, rule).map(|o| o == std::cmp::Ordering::Less).unwrap_or(false),
        Op::Lte => num_cmp(v, rule).map(|o| o != std::cmp::Ordering::Greater).unwrap_or(false),
        Op::Gt => num_cmp(v, rule).map(|o| o == std::cmp::Ordering::Greater).unwrap_or(false),
        Op::Gte => num_cmp(v, rule).map(|o| o != std::cmp::Ordering::Less).unwrap_or(false),
        Op::Btwn => {
            // 双端区间（无序自适应，对齐 Node-RED (a>=b&&a<=c)||(a<=b&&a>=c)）
            let Some(x) = as_num(v) else { return false };
            let (Some(lo), Some(hi)) = (as_num(rule), as_num(rule2)) else { return false };
            (x >= lo && x <= hi) || (x <= lo && x >= hi)
        }
        Op::Cont => {
            let (Some(Value::String(s)), Some(Value::String(needle))) = (Some(v), Some(rule)) else {
                return false;
            };
            s.contains(needle)
        }
        Op::True => v.is_boolean() && v.as_bool().unwrap(),
        Op::False => v.is_boolean() && !v.as_bool().unwrap(),
        Op::Null => v.is_null(),
        Op::Nnull => !v.is_null(),
        Op::Empty => is_empty(v),
        Op::Nempty => !is_empty(v),
        Op::IsType(ty) => is_type(v, ty),
        // Exp 的 subject 由 transform 用 JSONata 求值后注入（布尔），这里直接读真值。
        Op::Exp => matches!(v, Value::Bool(true)),
        Op::Else => true,
    }
}

impl NodeExecutor for SwitchExec {
    fn handles(&self) -> &'static str {
        "idaq-switch"
    }

    fn kind(&self) -> crate::graph::NodeKind {
        crate::graph::NodeKind::Pass
    }

    fn transform(&self, node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
        let flow_id = node.config.get("__flow_id__").and_then(|v| v.as_str()).unwrap_or("default");
        let property = node
            .config
            .get("property")
            .and_then(|v| v.as_str())
            .unwrap_or("payload");
        let checkall = node
            .config
            .get("checkall")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let rules = node
            .config
            .get("rules")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        let base_subject = get_property(&payload, property);
        let mut ports: Vec<Vec<Value>> = Vec::new();
        let mut any_sent = false;

        for rule in &rules {
            let obj = rule.as_object().cloned().unwrap_or_default();
            let t = obj.get("t").and_then(|v| v.as_str()).unwrap_or("");
            let ty = obj.get("ty").and_then(|v| v.as_str());
            let op = parse_op(t, ty).unwrap_or(Op::Else);
            let vt = obj.get("vt").and_then(|v| v.as_str()).unwrap_or("");
            let v2t = obj.get("v2t").and_then(|v| v.as_str()).unwrap_or("");
            let raw_v = obj.get("v").cloned().unwrap_or(Value::Null);
            let raw_v2 = obj.get("v2").cloned().unwrap_or(Value::Null);

            // 表达式判据（Node-RED t:"exp"）：v 本身就是表达式文本，对整条 msg 求值并布尔化。
            // 注意：Exp 时 v 不当「比较值」用，所以下面 rv 求值只在非 Exp 时发生。
            let is_exp = matches!(op, Op::Exp);
            let exp_value = if is_exp {
                let expr = raw_v.as_str().unwrap_or("");
                Some(Value::Bool(crate::jsonata::eval_as_bool_scoped(expr, &payload, "switch", flow_id)?))
            } else { None };
            let subject = exp_value.as_ref().or(base_subject);

            // 值表达式（Node-RED vt/v2t:"jsonata"）：比较值在运行时对整条 msg 求值。
            // 用 as_str() 取表达式原文，避免 to_string() 给字符串值套引号。
            let rv = if vt == "jsonata" && !is_exp {
                crate::jsonata::eval_scoped(raw_v.as_str().unwrap_or(""), &payload, "switch", flow_id)?
            } else { raw_v };
            let rv2 = if v2t == "jsonata" {
                crate::jsonata::eval_scoped(raw_v2.as_str().unwrap_or(""), &payload, "switch", flow_id)?
            } else { raw_v2 };

            if matches!(op, Op::Else) {
                // else 兜底（对齐 Node-RED otherwise）：只有前面没有任何端口发出过才走。
                if any_sent {
                    ports.push(vec![]);
                } else {
                    ports.push(vec![payload.clone()]);
                }
                continue;
            }

            let matched = rule_matches(&op, subject, &rv, &rv2);
            let should_send = matched && (checkall || !any_sent);
            if should_send {
                ports.push(vec![payload.clone()]);
                any_sent = true;
            } else {
                // 未命中 / checkall=false 时已发过（首个匹配即停）：端口保持对齐、不发。
                ports.push(vec![]);
            }
        }

        tracing::debug!(node = %node.id, ports = ports.len(), "flow switch evaluated");
        Ok(TransformOut::Multi(ports))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    fn node(config: serde_json::Map<String, Value>) -> RuntimeNode {
        RuntimeNode {
            id: "sw".into(),
            kind: crate::graph::NodeKind::Pass,
            wires: vec![vec![]],
            config,
            deps: HashMap::new(),
        }
    }

    fn switch_node(rules: Value, checkall: bool) -> RuntimeNode {
        let mut cfg = serde_json::Map::new();
        cfg.insert("rules".into(), rules);
        cfg.insert("checkall".into(), json!(checkall));
        node(cfg)
    }

    /// JSONata 表达式判据（t:"exp"）与值表达式（vt:"jsonata"），2026-12-18。
    #[test]
    fn jsonata_expression_rule_and_value() {
        // 场景A：exp 判据——表达式对整条 msg 求值，payload.temp > 30 为真 → 口0发
        let rules = json!([
            {"t": "exp", "v": "payload.temp > 30"},
            {"t": "exp", "v": "payload.temp > 50"},
            {"t": "else"}
        ]);
        let out = ChangeExecStub::switch_out(
            &switch_node(rules, true), json!({"payload": {"temp": 35}}));
        let ports = match out { TransformOut::Multi(p) => p, other => panic!("{other:?}") };
        assert_eq!(ports.len(), 3);
        assert_eq!(ports[0], vec![json!({"payload": {"temp": 35}})]);
        assert!(ports[1].is_empty(), "temp 不 > 50");
        assert!(ports[2].is_empty(), "前面已发，else 不走");

        // 场景B：值表达式 vt:"jsonata"——property 指向数字字段 threshold=32，
        // 比较值用表达式 "payload.limit"（=32）求值，eq 判据应命中。
        let mut cfg = serde_json::Map::new();
        cfg.insert("rules".into(), json!([
            {"t": "eq", "v": "payload.limit", "vt": "jsonata"},
            {"t": "else"}
        ]));
        cfg.insert("checkall".into(), json!(true));
        cfg.insert("property".into(), json!("threshold"));
        let n2 = node(cfg);
        let out2 = ChangeExecStub::switch_out(
            &n2, json!({"payload": {"limit": 32}, "threshold": 32}));
        let ports2 = match out2 { TransformOut::Multi(p) => p, other => panic!("{other:?}") };
        assert_eq!(ports2[0], vec![json!({"payload": {"limit": 32}, "threshold": 32})],
            "eval('payload.limit')=32 应等于 threshold=32");
        assert!(ports2[1].is_empty());
    }

    /// 小工具：让本测试用统一方式取 Multi 输出（避免重复 match）。
    struct ChangeExecStub;
    impl ChangeExecStub {
        fn switch_out(n: &RuntimeNode, msg: Value) -> TransformOut {
            SwitchExec.transform(n, msg).unwrap()
        }
    }

    #[test]
    fn alarm_routes_to_second_port() {
        // 规则1: payload < 10（正常区）→ 口0；规则2: else 兜底（报警）→ 口1
        let rules = json!([
            {"t": "lt", "v": 10},
            {"t": "else"}
        ]);
        let exec = SwitchExec;
        // 值 3 → 口0（<10 命中），else 兜底条件是"前面端口空"——口0 非空 → else 不发
        let out = exec.transform(&switch_node(rules.clone(), true), json!(3)).unwrap();
        let TransformOut::Multi(ports) = out else { panic!() };
        assert_eq!(ports[0], vec![json!(3)]);
        assert!(ports[1].is_empty(), "else 只在前口全空时兜底");

        // 值 87 → 口0 空，else 兜底 → 口1（报警分流核心语义）
        let out = exec.transform(&switch_node(rules, true), json!(87)).unwrap();
        let TransformOut::Multi(ports) = out else { panic!() };
        assert!(ports[0].is_empty());
        assert_eq!(ports[1], vec![json!(87)]);
    }

    #[test]
    fn between_and_object_path() {
        // 属性路径 payload.temp 区间 [18, 26] → 口0
        let mut cfg = serde_json::Map::new();
        cfg.insert(
            "rules".into(),
            json!([{"t": "btwn", "v": 18, "v2": 26}]),
        );
        cfg.insert("property".into(), json!("payload.temp"));
        let exec = SwitchExec;
        let out = exec.transform(&node(cfg), json!({"temp": 22.5})).unwrap();
        let TransformOut::Multi(ports) = out else { panic!() };
        assert_eq!(ports.len(), 1);
        assert_eq!(ports[0], vec![json!({"temp": 22.5})], "路由不拷贝改写，原 msg 下发");
    }

    #[test]
    fn checkall_false_stops_at_first_match() {
        // 两条规则都命中（<100 与 <10），checkall=false → 只发首个匹配口
        let rules = json!([
            {"t": "lt", "v": 100},
            {"t": "lt", "v": 10}
        ]);
        let exec = SwitchExec;
        let out = exec.transform(&switch_node(rules, false), json!(5)).unwrap();
        let TransformOut::Multi(ports) = out else { panic!() };
        assert_eq!(ports[0], vec![json!(5)]);
        assert!(ports[1].is_empty(), "checkall=false 首个匹配后停发");
    }

    #[test]
    fn checkall_true_fans_out_all_matches() {
        let rules = json!([
            {"t": "lt", "v": 100},
            {"t": "lt", "v": 10}
        ]);
        let exec = SwitchExec;
        let out = exec.transform(&switch_node(rules, true), json!(5)).unwrap();
        let TransformOut::Multi(ports) = out else { panic!() };
        assert_eq!(ports[0], vec![json!(5)]);
        assert_eq!(ports[1], vec![json!(5)], "checkall=true 全部匹配各自发");
    }

    #[test]
    fn type_and_null_semantics() {
        let rules = json!([
            {"t": "istype", "ty": "number"},
            {"t": "null"},
            {"t": "nempty"}
        ]);
        let exec = SwitchExec;
        // 数字 5：口0 命中、口1 不中、口2 命中（非空值）
        let out = exec.transform(&switch_node(rules.clone(), true), json!(5)).unwrap();
        let TransformOut::Multi(ports) = out else { panic!() };
        assert_eq!(ports[0].len(), 1);
        assert!(ports[1].is_empty());
        assert_eq!(ports[2].len(), 1);

        // null：口0 不中（非 number）、口1 命中、口2 不中（空值）
        let out = exec.transform(&switch_node(rules, true), json!(null)).unwrap();
        let TransformOut::Multi(ports) = out else { panic!() };
        assert!(ports[0].is_empty());
        assert_eq!(ports[1].len(), 1);
        assert!(ports[2].is_empty());
    }

    #[test]
    fn missing_property_counts_as_null() {
        // 属性不存在 → 视作 null（对齐 Node-RED evaluate 失败 → undefined ≈ null 判据）
        let rules = json!([{"t": "null"}]);
        let mut cfg = serde_json::Map::new();
        cfg.insert("rules".into(), rules);
        cfg.insert("property".into(), json!("payload.missing"));
        let exec = SwitchExec;
        let out = exec.transform(&node(cfg), json!({"other": 1})).unwrap();
        let TransformOut::Multi(ports) = out else { panic!() };
        assert_eq!(ports[0].len(), 1, "缺失属性按 null 判据命中");
    }
}
