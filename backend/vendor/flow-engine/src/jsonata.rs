//! jsonata —— 全引擎唯一的 JSONata 求值入口（2026-12-18）。
//!
//! 背景：此前 debug.rs / inject.rs 各写了一份 `eval_jsonata` + `normalize_numbers`（重复实现），
//! 而 switch/change 的 JSONata 能力一直「按需补」。本模块把求值收敛成一处，
//! 任何节点（debug/inject/switch/change/未来的 sort/split）都调用同一个函数——
//! 用户定案：「做成通用的，每个节点都可以调用它，不要每个节点实现一次」。
//!
//! 语义对齐 Node-RED：
//! - 编译用 jsonata-core 2.3.4（与 Node-RED 的 jsonata 实现同源规范）；
//! - jsonata-core 数字统一 f64 → 整值归一成 i64，保证输出 `42` 而非 `42.0`；
//! - 表达式为空 / 编译失败 / 求值失败都返回 Config 错误，绝不静默降级。
//!
//! ## Node-RED 自定义函数（2026-12-18 补齐，用户定案「没有环境不支持这回事」）
//!
//! Node-RED 在 `prepareJSONataExpression` 里用 `expr.assign(...)` 注入 4 个非标准函数；
//! jsonata-core 2.3.4 的等价能力是 `Evaluator::register_fn`（host function），本模块据此注册同名函数：
//! - `$env(name)`           → `std::env::var(name)`，未设置返回空串（对齐 Node-RED `getSetting`）；
//! - `$flowContext(path)`   → `crate::context` 的 flow 作用域（按 flow_id 隔离）；
//! - `$globalContext(path)` → `crate::context` 的 global 作用域（进程级）；
//! - `$moment([input[, fmt]])` → 对齐 Node-RED 的 moment.js 日期对象：返回带 **可调用方法** 的对象
//!   （format/toISOString/valueOf/unix/toJSON/isValid/add/subtract/startOf/endOf/year/month/...），
//!   方法由 `HostCtx::function_value` 生成并捕获本 Moment 的状态（时间戳/是否 UTC），
//!   因此 `$moment().format('YYYY-MM-DD')`、`$moment(t).add(1,'day').toISOString()` 均可直接链式调用。
//!
//! 函数手册（69 个函数 + 中文说明）在 TS 侧 `src/flowtypes/jsonataFunctions.ts`，
//! 供属性面板的表达式编辑器查询；那是「人读的手册」，本模块是「机器执行的真源」。

use std::rc::Rc;

use jsonata_core::evaluator::{Evaluator, HostCtx, HostFn, HostFnResult};
use jsonata_core::parser;
use jsonata_core::value::JMap;
use jsonata_core::value::JValue;
use serde_json::Value;

use crate::error::{FlowError, FlowResult};

/// jsonata-core 数字统一是 f64；整值归一成 i64，保证 JSON 输出是 42 而非 42.0（对齐 Node-RED）。
pub fn normalize_numbers(v: Value) -> Value {
    match v {
        Value::Number(n) => n
            .as_f64()
            .filter(|f| f.is_finite() && f.fract() == 0.0 && *f >= i64::MIN as f64 && *f <= i64::MAX as f64)
            .map(|f| Value::from(f as i64))
            .unwrap_or(Value::Number(n)),
        Value::Array(a) => Value::Array(a.into_iter().map(normalize_numbers).collect()),
        Value::Object(o) => Value::Object(
            o.into_iter().map(|(k, v)| (k, normalize_numbers(v))).collect(),
        ),
        other => other,
    }
}

// ───────────────────────── Node-RED 自定义函数（host function） ─────────────────────────

// ───────────────────── L1 数采专用函数 + L2 上下文写入（我们超越 Node-RED 的差异能力） ─────────────────────

/// 数值入参：JValue 数字或可解析数字的字符串；失败回落 default。
fn num_arg(v: Option<&JValue>, default: f64) -> f64 {
    match v {
        Some(JValue::Number(n)) => *n,
        Some(JValue::String(s)) => s.parse::<f64>().unwrap_or(default),
        _ => default,
    }
}

/// `$scale(x, inMin, inMax, outMin, outMax)` —— 线性量程变换（4-20mA→工程量的核心）。
/// out = (x-inMin)/(inMax-inMin)*(outMax-outMin)+outMin；输入区间退化时返回 outMin，不产生 NaN/Inf。
struct ScaleFn;
impl HostFn for ScaleFn {
    fn call(&self, args: &[JValue], _ctx: &mut HostCtx<'_>) -> HostFnResult {
        let x = num_arg(args.get(0), 0.0);
        let in_min = num_arg(args.get(1), 0.0);
        let in_max = num_arg(args.get(2), 1.0);
        let out_min = num_arg(args.get(3), 0.0);
        let out_max = num_arg(args.get(4), 1.0);
        let span = in_max - in_min;
        let out = if span.abs() < f64::EPSILON { out_min } else { (x - in_min) / span * (out_max - out_min) + out_min };
        Ok(JValue::from(out))
    }
}

/// `$clamp(x, min, max)` —— 限幅（min>max 时交换，保证结果落在两者之间）。
struct ClampFn;
impl HostFn for ClampFn {
    fn call(&self, args: &[JValue], _ctx: &mut HostCtx<'_>) -> HostFnResult {
        let x = num_arg(args.get(0), 0.0);
        let mut lo = num_arg(args.get(1), f64::MIN);
        let mut hi = num_arg(args.get(2), f64::MAX);
        if lo > hi { std::mem::swap(&mut lo, &mut hi); }
        Ok(JValue::from(x.clamp(lo, hi)))
    }
}

/// `$deadband(value, prev, band)` —— 变化死区：变化未超过 band 时保持 prev（抑制抖动）。
/// 第三参可传 `true` 表示 rtb（返回是否越过死区的布尔），对齐 Node-RED RBE/deadband 语义。
struct DeadbandFn;
impl HostFn for DeadbandFn {
    fn call(&self, args: &[JValue], _ctx: &mut HostCtx<'_>) -> HostFnResult {
        let value = num_arg(args.get(0), 0.0);
        let prev = num_arg(args.get(1), 0.0);
        let band = num_arg(args.get(2), 0.0).abs();
        let changed = (value - prev).abs() >= band;
        if args.get(3).and_then(|v| v.as_bool()).unwrap_or(false) {
            return Ok(JValue::from(changed));
        }
        Ok(JValue::from(if changed { value } else { prev }))
    }
}

/// `$duration("1h30m")` / `$duration(60000)` → 毫秒数。单位 ms/s/m/h/d/w；无单位数字按毫秒。
struct DurationFn;
impl HostFn for DurationFn {
    fn call(&self, args: &[JValue], _ctx: &mut HostCtx<'_>) -> HostFnResult {
        let total = match args.first() {
            Some(JValue::Number(n)) => *n as i64,
            Some(JValue::String(s)) => {
                let t = s.trim();
                if let Ok(n) = t.parse::<i64>() { n } else { parse_duration(t).unwrap_or(0) }
            }
            _ => 0,
        };
        Ok(JValue::from(total))
    }
}
fn parse_duration(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    let (mut i, mut total, mut num) = (0usize, 0i64, 0i64);
    let mut seen = false;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_digit() { num = num * 10 + (b - b'0') as i64; i += 1; continue; }
        if b.is_ascii_whitespace() { i += 1; continue; }
        let unit_len = if i + 1 < bytes.len() && (bytes[i + 1] == b's' || bytes[i + 1] == b'm' || bytes[i + 1] == b'h' || bytes[i + 1] == b'd' || bytes[i + 1] == b'w') { 2 } else { 1 };
        let unit = &text[i..i + unit_len];
        let mult = match unit {
            "ms" => 1, "s" => 1_000, "m" | "min" => 60_000,
            "h" => 3_600_000, "d" => 86_400_000, "w" => 604_800_000, _ => return None,
        };
        total += num * mult; num = 0; seen = true; i += unit_len;
    }
    if seen || total > 0 { Some(total + num) } else { None }
}

/// `$toNumber(x, default)` —— 容错数值转换：数字直出，字符串解析，失败回落 default（默认 0）。
struct ToNumberFn;
impl HostFn for ToNumberFn {
    fn call(&self, args: &[JValue], _ctx: &mut HostCtx<'_>) -> HostFnResult {
        let default = num_arg(args.get(1), 0.0);
        Ok(JValue::from(num_arg(args.get(0), default)))
    }
}

/// `$tag(path)` —— 读实时点位快照（$setTag / 采集节点写入，按点号路径）。
struct TagReadFn { flow_id: String }
impl HostFn for TagReadFn {
    fn call(&self, args: &[JValue], _ctx: &mut HostCtx<'_>) -> HostFnResult {
        let path = args.first().and_then(|v| v.as_str()).unwrap_or("").trim();
        if path.is_empty() { return Ok(JValue::Null); }
        Ok(crate::context::context().get("tag", &self.flow_id, path)
            .map(JValue::from).unwrap_or(JValue::Null))
    }
}

/// `$setFlowContext(path, value)` / `$setGlobalContext` / `$setTag` —— 上下文写入（Node-RED 只能读，我们可写）。
/// 返回写入的值本身，便于 `$setFlowContext('x', $sum(...))` 直接参与表达式。
struct CtxWriteFn { scope: &'static str, flow_id: String }
impl HostFn for CtxWriteFn {
    fn call(&self, args: &[JValue], _ctx: &mut HostCtx<'_>) -> HostFnResult {
        let path = args.first().and_then(|v| v.as_str()).unwrap_or("").trim();
        let value = args.get(1).cloned().unwrap_or(JValue::Null);
        if path.is_empty() { return Ok(value); }
        let serde_v: Value = (&value).into();
        crate::context::context().set(self.scope, &self.flow_id, path, normalize_numbers(serde_v));
        Ok(value)
    }
}

/// `$env(name)` —— 读进程环境变量；Node-RED `getSetting` 未定义时返回空串。
struct EnvFn;
impl HostFn for EnvFn {
    fn call(&self, args: &[JValue], _ctx: &mut HostCtx<'_>) -> HostFnResult {
        let name = args.first().and_then(|v| v.as_str()).unwrap_or("").trim();
        if name.is_empty() {
            return Ok(JValue::string(""));
        }
        // 先读应用内自定义 env（设置面板写入），未命中再回落进程环境变量（对齐 Node-RED envVarList）
        let val = crate::context::context().get("env", "", name)
            .and_then(|v| v.as_str().map(|s| s.to_string()))
            .or_else(|| std::env::var(name).ok())
            .unwrap_or_default();
        Ok(JValue::string(val))
    }
}

/// 从上下文作用域读值；Node-RED 未命中返回空串（`node.context().flow.get` → ""）。
struct ContextFn {
    scope: &'static str,
    flow_id: String,
}
impl HostFn for ContextFn {
    fn call(&self, args: &[JValue], _ctx: &mut HostCtx<'_>) -> HostFnResult {
        let path = args.first().and_then(|v| v.as_str()).unwrap_or("").trim();
        if path.is_empty() {
            return Ok(JValue::string(""));
        }
        let found = crate::context::context().get(self.scope, &self.flow_id, path);
        Ok(found.map(JValue::from).unwrap_or_else(|| JValue::string("")))
    }
}

/// `$moment(input[, format])` —— 返回一个带可调用方法的日期对象。
///
/// 状态存在对象内部：`__ms`（Unix 毫秒）、`__utc`（是否 UTC）、`__valid`。
/// 每个方法是一个捕获了这份状态的 host function，故 `obj.add(...)` 返回的新对象继续可链式调用。
struct MomentFn;
impl HostFn for MomentFn {
    fn call(&self, args: &[JValue], ctx: &mut HostCtx<'_>) -> HostFnResult {
        let ms = moment_ms(args);
        Ok(make_moment(ctx, ms, false))
    }
}

/// 解析 moment 入参为 Unix 毫秒。支持：无参=现在；毫秒数；ISO 8601 字符串；
/// 常见日期格式（由 `format` 第二参给出）。解析失败回落到「无效 Moment」（Node-RED 亦返回对象，isValid=false）。
fn moment_ms(args: &[JValue]) -> i64 {
    use chrono::{DateTime, TimeZone, Utc};
    let now = Utc::now().timestamp_millis();
    let Some(first) = args.first() else { return now };
    match first {
        JValue::Number(n) => (*n as i64),
        JValue::String(s) => {
            let text = s.as_ref().trim();
            if text.is_empty() { return now; }
            // 全数字串按时间戳
            if let Ok(ms) = text.parse::<i64>() { return ms; }
            // 标准 RFC3339 / ISO8601
            if let Ok(dt) = DateTime::parse_from_rfc3339(text) { return dt.with_timezone(&Utc).timestamp_millis(); }
            // 常见无时区格式
            for fmt in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M:%S", "%Y-%m-%d", "%Y/%m/%d"] {
                if let Ok(naive) = chrono::NaiveDateTime::parse_from_str(text, fmt) {
                    return Utc.from_utc_datetime(&naive).timestamp_millis();
                }
                if let Ok(day) = chrono::NaiveDate::parse_from_str(text, fmt) {
                    if let Some(dt) = day.and_hms_opt(0, 0, 0) {
                        return Utc.from_utc_datetime(&dt).timestamp_millis();
                    }
                }
            }
            // 自定义 format（Node-RED 第二参）
            if let Some(fmt_v) = args.get(1).and_then(|v| v.as_str()) {
                if let Ok(naive) = chrono::NaiveDateTime::parse_from_str(text, fmt_v) {
                    return Utc.from_utc_datetime(&naive).timestamp_millis();
                }
                if let Ok(day) = chrono::NaiveDate::parse_from_str(text, fmt_v) {
                    if let Some(dt) = day.and_hms_opt(0, 0, 0) {
                        return Utc.from_utc_datetime(&dt).timestamp_millis();
                    }
                }
            }
            // 解析不了：返回一个明显不可能的哨兵，isValid() 判 false（对齐 moment 的 Invalid Date）
            i64::MIN
        }
        _ => now,
    }
}

/// 构造 Moment 对象：内部状态 + 一组捕获该状态的可调用方法。
fn make_moment(ctx: &mut HostCtx<'_>, ms: i64, utc: bool) -> JValue {
    let valid = ms != i64::MIN;
    let mut method = |f: Rc<dyn HostFn>| ctx.function_value(f);
    let mut map = JMap::from_iter([
        ("__ms".to_string(), JValue::from(if valid { ms } else { 0 })),
        ("__utc".to_string(), JValue::from(utc)),
        ("__valid".to_string(), JValue::from(valid)),
    ]);
    // 读取/格式化类
    map.insert("format".into(), method(Rc::new(MomentMethod { op: "format".into(), ms, utc, valid })));
    map.insert("toISOString".into(), method(Rc::new(MomentMethod { op: "toISOString".into(), ms, utc, valid })));
    map.insert("toJSON".into(), method(Rc::new(MomentMethod { op: "toJSON".into(), ms, utc, valid })));
    map.insert("valueOf".into(), method(Rc::new(MomentMethod { op: "valueOf".into(), ms, utc, valid })));
    map.insert("unix".into(), method(Rc::new(MomentMethod { op: "unix".into(), ms, utc, valid })));
    map.insert("isValid".into(), method(Rc::new(MomentMethod { op: "isValid".into(), ms, utc, valid })));
    map.insert("year".into(), method(Rc::new(MomentMethod { op: "year".into(), ms, utc, valid })));
    map.insert("month".into(), method(Rc::new(MomentMethod { op: "month".into(), ms, utc, valid })));
    map.insert("date".into(), method(Rc::new(MomentMethod { op: "date".into(), ms, utc, valid })));
    map.insert("hour".into(), method(Rc::new(MomentMethod { op: "hour".into(), ms, utc, valid })));
    map.insert("minute".into(), method(Rc::new(MomentMethod { op: "minute".into(), ms, utc, valid })));
    map.insert("second".into(), method(Rc::new(MomentMethod { op: "second".into(), ms, utc, valid })));
    // 变换类：返回新的 Moment 对象（继续可链式调用）
    map.insert("add".into(), method(Rc::new(MomentOp { op: "add".into(), ms, utc, valid })));
    map.insert("subtract".into(), method(Rc::new(MomentOp { op: "subtract".into(), ms, utc, valid })));
    map.insert("startOf".into(), method(Rc::new(MomentOp { op: "startOf".into(), ms, utc, valid })));
    map.insert("endOf".into(), method(Rc::new(MomentOp { op: "endOf".into(), ms, utc, valid })));
    map.insert("utc".into(), method(Rc::new(MomentOp { op: "utc".into(), ms, utc, valid })));
    map.insert("local".into(), method(Rc::new(MomentOp { op: "local".into(), ms, utc, valid })));
    JValue::Object(Rc::new(map))
}

/// 读取/格式化类方法：只产出标量。
struct MomentMethod { op: String, ms: i64, utc: bool, valid: bool }
impl HostFn for MomentMethod {
    fn call(&self, args: &[JValue], _ctx: &mut HostCtx<'_>) -> HostFnResult {
        use chrono::{Datelike, TimeZone, Timelike, Utc};
        if self.op == "isValid" {
            return Ok(JValue::from(self.valid));
        }
        if !self.valid {
            return Ok(JValue::string("Invalid date"));
        }
        let dt: chrono::DateTime<Utc> = Utc.timestamp_millis_opt(self.ms).single().unwrap();
        let day = if self.utc { dt.date_naive() } else { dt.date_naive() };
        let result = match self.op.as_str() {
                        "valueOf" => JValue::from(self.ms),
            "unix" => JValue::from(self.ms / 1000),
            "year" => JValue::from(day.year() as i64),
            "month" => JValue::from(day.month0() as i64), // moment 月从 0 起
            "date" => JValue::from(day.day() as i64),
            "hour" => JValue::from(dt.hour() as i64),
            "minute" => JValue::from(dt.minute() as i64),
            "second" => JValue::from(dt.second() as i64),
            "toISOString" => JValue::string(dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
            "toJSON" => JValue::string(dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
            "format" => {
                let pattern = args.first().and_then(|v| v.as_str()).unwrap_or("%Y-%m-%dT%H:%M:%S%:z");
                JValue::string(moment_format(&dt, pattern))
            }
            _ => JValue::string(""),
        };
        Ok(result)
    }
}

/// moment 格式符 → chrono 格式符（覆盖常用子集，逐字符映射，未知原样保留）。
fn moment_format(dt: &chrono::DateTime<chrono::Utc>, pattern: &str) -> String {
    use chrono::{Datelike, Timelike};
    let mut out = String::new();
    let bytes = pattern.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let ch = bytes[i] as char;
        let next = bytes.get(i + 1).copied().map(|b| b as char);
        let two = |a: char, b: char| ch == a && next == Some(b);
        if two('Y', 'Y') {
            // 连续 YYYY / YY
            let mut n = 0; while bytes.get(i + n).copied() == Some(b'Y') { n += 1; }
            let y = dt.year();
            out.push_str(&if n >= 4 { format!("{y:04}") } else { format!("{:02}", y % 100) });
            i += n;
        } else if two('M', 'M') {
            let mut n = 0; while bytes.get(i + n).copied() == Some(b'M') { n += 1; }
            let m = dt.month();
            if n >= 4 { out.push_str(&format!("{:02}-{:02}", m, dt.day())); }
            else if n == 3 { out.push_str(&format!("{:02}-{:02}", m, dt.day())); }
            else { out.push_str(&format!("{:02}", m)); }
            i += n;
        } else if two('D', 'D') {
            let mut n = 0; while bytes.get(i + n).copied() == Some(b'D') { n += 1; }
            let d = dt.day();
            if n >= 4 { out.push_str(&format!("{:02}-{:02}", dt.month(), d)); }
            else { out.push_str(&format!("{:02}", d)); }
            i += n;
        } else if two('H', 'H') {
            let mut n = 0; while bytes.get(i + n).copied() == Some(b'H') { n += 1; }
            out.push_str(&format!("{:02}", dt.hour())); i += n;
        } else if two('m', 'm') {
            let mut n = 0; while bytes.get(i + n).copied() == Some(b'm') { n += 1; }
            out.push_str(&format!("{:02}", dt.minute())); i += n;
        } else if two('s', 's') {
            let mut n = 0; while bytes.get(i + n).copied() == Some(b's') { n += 1; }
            out.push_str(&format!("{:02}", dt.second())); i += n;
        } else {
            out.push(ch);
            i += 1;
        }
    }
    out
}

/// 变换类方法：产出新的 Moment（继续可链式调用）。
struct MomentOp { op: String, ms: i64, utc: bool, valid: bool }
impl HostFn for MomentOp {
    fn call(&self, args: &[JValue], ctx: &mut HostCtx<'_>) -> HostFnResult {
        use chrono::{Datelike, Duration, TimeZone, Timelike, Utc};
        if !self.valid { return Ok(make_moment(ctx, i64::MIN, self.utc)); }
        let mut ms = self.ms;
        let mut utc = self.utc;
        match self.op.as_str() {
            "utc" => utc = true,
            "local" => utc = false,
            "add" | "subtract" => {
                if let (Some(n), Some(unit)) = (
                    args.first().and_then(|v| v.as_f64()),
                    args.get(1).and_then(|v| v.as_str()),
                ) {
                    let sign = if self.op == "add" { 1.0 } else { -1.0 };
                    let delta = match unit.to_ascii_lowercase().as_str() {
                        "ms" | "millisecond" | "milliseconds" => n,
                        "s" | "second" | "seconds" => n * 1000.0,
                        "m" | "minute" | "minutes" => n * 60_000.0,
                        "h" | "hour" | "hours" => n * 3_600_000.0,
                        "d" | "day" | "days" => n * 86_400_000.0,
                        "w" | "week" | "weeks" => n * 604_800_000.0,
                        _ => 0.0,
                    };
                    ms += (delta * sign) as i64;
                }
            }
            "startOf" | "endOf" => {
                let unit = args.first().and_then(|v| v.as_str()).unwrap_or("day").to_ascii_lowercase();
                let dt = Utc.timestamp_millis_opt(ms).unwrap();
                let floored = match unit.as_str() {
                    "year" => Utc.with_ymd_and_hms(dt.year(), 1, 1, 0, 0, 0).single().map(|d| {
                        if self.op == "endOf" { d + Duration::days(365) - Duration::milliseconds(1) } else { d }
                    }),
                    "month" => {
                        let first = Utc.with_ymd_and_hms(dt.year(), dt.month(), 1, 0, 0, 0).single();
                        first.and_then(|d| {
                            if self.op == "endOf" {
                                let next = if dt.month() == 12 {
                                    Utc.with_ymd_and_hms(dt.year() + 1, 1, 1, 0, 0, 0).single()
                                } else { Utc.with_ymd_and_hms(dt.year(), dt.month() + 1, 1, 0, 0, 0).single() };
                                Some(next.map(|n| n - Duration::milliseconds(1)).unwrap_or(d))
                            } else { Some(d) }
                        })
                    }
                    "day" => Utc.with_ymd_and_hms(dt.year(), dt.month(), dt.day(), 0, 0, 0).single().map(|d| {
                        if self.op == "endOf" { d + Duration::days(1) - Duration::milliseconds(1) } else { d }
                    }),
                    "hour" => Utc.with_ymd_and_hms(dt.year(), dt.month(), dt.day(), dt.hour(), 0, 0).single().map(|d| {
                        if self.op == "endOf" { d + Duration::hours(1) - Duration::milliseconds(1) } else { d }
                    }),
                    _ => None,
                };
                if let Some(d) = floored { ms = d.timestamp_millis(); }
            }
            _ => {}
        }
        Ok(make_moment(ctx, ms, utc))
    }
}

/// 建一个注入了 4 个 Node-RED 自定义函数的 Evaluator。
/// 稳定性护栏：表达式可能来自外部 AI / 用户输入，必须有资源上限，防死循环 / 巨序列拖垮引擎。
/// 与 Node-RED 无限制相比这是我们的健壮性超越；常量集中在此，便于统一调。
const EVAL_TIMEOUT_MS: u64 = 2_000;
const EVAL_MAX_STACK_DEPTH: usize = 2_000;
const EVAL_MAX_SEQUENCE_LENGTH: usize = 10_000;

fn evaluator_with_host_fns(flow_id: &str) -> Evaluator {
    let opts = jsonata_core::evaluator::EvaluatorOptions {
        timeout_ms: Some(EVAL_TIMEOUT_MS),
        cancel: None,
        max_stack_depth: Some(EVAL_MAX_STACK_DEPTH),
        max_sequence_length: Some(EVAL_MAX_SEQUENCE_LENGTH),
    };
    let mut ev = Evaluator::with_options(jsonata_core::evaluator::Context::new(), opts);
    // register_fn 只接受非内置名；这 4 个都不是 jsonata-core 内置函数，故不会冲突。
    let _ = ev.register_fn("env", EnvFn);
    let _ = ev.register_fn("flowContext", ContextFn { scope: "flow", flow_id: flow_id.to_string() });
    let _ = ev.register_fn("globalContext", ContextFn { scope: "global", flow_id: flow_id.to_string() });
    let _ = ev.register_fn("moment", MomentFn);
    // L1 数采专用
    let _ = ev.register_fn("scale", ScaleFn);
    let _ = ev.register_fn("clamp", ClampFn);
    let _ = ev.register_fn("deadband", DeadbandFn);
    let _ = ev.register_fn("duration", DurationFn);
    let _ = ev.register_fn("toNumber", ToNumberFn);
    let _ = ev.register_fn("tag", TagReadFn { flow_id: flow_id.to_string() });
    // L2 上下文写入
    let _ = ev.register_fn("setFlowContext", CtxWriteFn { scope: "flow", flow_id: flow_id.to_string() });
    let _ = ev.register_fn("setGlobalContext", CtxWriteFn { scope: "global", flow_id: flow_id.to_string() });
    let _ = ev.register_fn("setTag", CtxWriteFn { scope: "tag", flow_id: flow_id.to_string() });
    ev
}

/// 求值一条 JSONata 表达式（对整条 msg 求值）。
///
/// `context` 仅用于错误信息前缀（如 "debug" / "switch" / "change"），方便用户定位是哪个节点的表达式写错。
pub fn eval(expr: &str, msg: &Value, context: &str) -> FlowResult<Value> {
    eval_scoped(expr, msg, context, "default")
}

/// 带 flow_id 的求值：`$flowContext` 按该流程隔离读取上下文。
pub fn eval_scoped(expr: &str, msg: &Value, context: &str, flow_id: &str) -> FlowResult<Value> {
    let expr = expr.trim();
    if expr.is_empty() {
        return Err(FlowError::Config(format!("{context} JSONata 表达式不能为空")));
    }
    let ast = parser::parse(expr)
        .map_err(|e| FlowError::Config(format!("{context} JSONata 编译失败：{e:?}")))?;
    let data: JValue = msg.clone().into();
    let mut ev = evaluator_with_host_fns(flow_id);
    let result = ev
        .evaluate(&ast, &data)
        .map_err(|e| FlowError::Config(format!("{context} JSONata 求值失败：{e:?}")))?;
    let serde_v: Value = (&result).into();
    Ok(normalize_numbers(serde_v))
}

/// 求值并把结果转成一个「布尔判据」（switch 表达式判据用，对齐 Node-RED 真值语义）。
/// 布尔直出；数字 0/非 0；字符串 "true"/"false" 解析；其余非空即真。
pub fn eval_as_bool(expr: &str, msg: &Value, context: &str) -> FlowResult<bool> {
    eval_as_bool_scoped(expr, msg, context, "default")
}

/// 带 flow_id 的布尔判据求值。
pub fn eval_as_bool_scoped(expr: &str, msg: &Value, context: &str, flow_id: &str) -> FlowResult<bool> {
    let v = eval_scoped(expr, msg, context, flow_id)?;
    Ok(match v {
        Value::Bool(b) => b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        Value::String(s) => matches!(s.to_ascii_lowercase().as_str(), "true" | "1" | "yes"),
        Value::Null => false,
        other => !other.to_string().is_empty(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn eval_numbers_normalized_and_bool_coercion() {
        let msg = json!({"payload": {"temp": 21, "name": "x"}});
        assert_eq!(eval("payload.temp * 2", &msg, "test").unwrap(), json!(42));
        assert_eq!(eval("$string(payload.temp) & '°C'", &msg, "test").unwrap(), json!("21°C"));
        assert_eq!(eval_as_bool("payload.temp > 20", &msg, "test").unwrap(), true);
        assert_eq!(eval_as_bool("payload.temp > 30", &msg, "test").unwrap(), false);
        assert_eq!(eval_as_bool("false", &msg, "test").unwrap(), false);
    }

    #[test]
    fn eval_empty_and_invalid_are_config_errors() {
        let msg = json!({});
        assert!(eval("", &msg, "debug").is_err());
        assert!(eval("payload.[", &msg, "switch").is_err());
        let e = eval("payload.[", &msg, "switch").unwrap_err().to_string();
        assert!(e.contains("switch"), "错误信息应带节点上下文，实测: {e}");
    }

    #[test]
    fn host_env_context_and_moment_functions() {
        let ctx = crate::context::context();
        ctx.clear();
        ctx.set("global", "default", "site.name", json!("PlantA"));
        ctx.set("flow", "f1", "setpoint", json!(88));
        let msg = json!({});

        // $globalContext / $flowContext 读上下文（缺值空串，对齐 Node-RED）
        assert_eq!(eval("$globalContext('site.name')", &msg, "t").unwrap(), json!("PlantA"));
        assert_eq!(eval_scoped("$flowContext('setpoint')", &msg, "t", "f1").unwrap(), json!(88));
        assert_eq!(eval_scoped("$flowContext('setpoint')", &msg, "t", "f2").unwrap(), json!(""));
        assert_eq!(eval("$flowContext('missing.x')", &msg, "t").unwrap(), json!(""));

        // $env：设置一个必然存在的变量
        std::env::set_var("IDAQ_JSONATA_TEST_ENV", "yes");
        assert_eq!(eval("$env('IDAQ_JSONATA_TEST_ENV')", &msg, "t").unwrap(), json!("yes"));
        assert_eq!(eval("$env('IDAQ_JSONATA_TEST_MISSING_XYZ')", &msg, "t").unwrap(), json!(""));
        // 应用内自定义 env 优先于系统变量（第二批，用户定案「env 要有设置入口」）
        ctx.set("env", "", "IDAQ_JSONATA_TEST_ENV", json!("from-app"));
        assert_eq!(eval("$env('IDAQ_JSONATA_TEST_ENV')", &msg, "t").unwrap(), json!("from-app"));
        ctx.delete("env", "", "IDAQ_JSONATA_TEST_ENV");
        assert_eq!(eval("$env('IDAQ_JSONATA_TEST_ENV')", &msg, "t").unwrap(), json!("yes"));
        std::env::remove_var("IDAQ_JSONATA_TEST_ENV");

        // $moment：固定时间戳 2020-01-02T03:04:05Z = 1577934245000
        let t = 1577934245000i64;
        assert_eq!(eval(&format!("$moment({t}).format('YYYY-MM-DD')"), &msg, "t").unwrap(), json!("2020-01-02"));
        assert_eq!(eval(&format!("$moment({t}).year()"), &msg, "t").unwrap(), json!(2020));
        assert_eq!(eval(&format!("$moment({t}).add(1,'day').format('YYYY-MM-DD')"), &msg, "t").unwrap(), json!("2020-01-03"));
        assert_eq!(eval("$moment('bad-date').isValid()", &msg, "t").unwrap(), json!(false));
        assert_eq!(eval(&format!("$moment({t}).valueOf()"), &msg, "t").unwrap(), json!(t));

        // ── L1 数采专用函数 ──
        // 量程变换 4-20mA → 0-100
        assert_eq!(eval("$scale(12, 4, 20, 0, 100)", &msg, "t").unwrap(), json!(50));
        assert_eq!(eval("$scale(4, 4, 4, 0, 100)", &msg, "t").unwrap(), json!(0)); // 退化不产生 NaN
        // 限幅
        assert_eq!(eval("$clamp(120, 0, 100)", &msg, "t").unwrap(), json!(100));
        assert_eq!(eval("$clamp(-5, 0, 100)", &msg, "t").unwrap(), json!(0));
        assert_eq!(eval("$clamp(5, 100, 0)", &msg, "t").unwrap(), json!(5)); // min>max 交换
        // 死区
        assert_eq!(eval("$deadband(20, 19, 2)", &msg, "t").unwrap(), json!(19)); // 未越界保持 prev
        assert_eq!(eval("$deadband(22, 19, 2)", &msg, "t").unwrap(), json!(22)); // 越界取新值
        assert_eq!(eval("$deadband(22, 19, 2, true)", &msg, "t").unwrap(), json!(true));
        // duration
        assert_eq!(eval("$duration('1h30m')", &msg, "t").unwrap(), json!(5_400_000));
        assert_eq!(eval("$duration('15s')", &msg, "t").unwrap(), json!(15_000));
        assert_eq!(eval("$duration(250)", &msg, "t").unwrap(), json!(250));
        // toNumber
        assert_eq!(eval("$toNumber('3.14')", &msg, "t").unwrap(), json!(3.14));
        assert_eq!(eval("$toNumber('bad', 9)", &msg, "t").unwrap(), json!(9));
        // 护栏：超长序列被拒（不拖垮引擎），而不是无限 expansion
        let huge = format!("[0..{}]", EVAL_MAX_SEQUENCE_LENGTH + 500);
        assert!(eval(&huge, &msg, "t").is_err(), "超长序列应被护栏拒绝");
        let ctx = crate::context::context();
        ctx.clear();
        // L2 写入闭环：setTag → tag 读；setFlowContext → flowContext 读
        assert_eq!(eval_scoped("$setTag('device.temp', 36.5)", &msg, "t", "f1").unwrap(), json!(36.5));
        assert_eq!(eval_scoped("$tag('device.temp')", &msg, "t", "f1").unwrap(), json!(36.5));
        assert_eq!(eval_scoped("$setFlowContext('cnt', 7)", &msg, "t", "f1").unwrap(), json!(7));
        assert_eq!(eval_scoped("$flowContext('cnt')", &msg, "t", "f1").unwrap(), json!(7));
        assert_eq!(eval_scoped("$flowContext('cnt')", &msg, "t", "f2").unwrap(), json!("")); // 流程隔离
        assert_eq!(eval_scoped("$setGlobalContext('site', 'B')", &msg, "t", "f1").unwrap(), json!("B"));
        assert_eq!(eval("$globalContext('site')", &msg, "t").unwrap(), json!("B"));
        ctx.clear();
    }
}
