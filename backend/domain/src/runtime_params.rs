//! 运行态调参规则：白名单 = capability-manifest.json 里标了 `runtimeTunable: true` 的字段；
//! 逐参校验类型/范围。规则在 domain（纯函数），application 只负责「找节点 → 调规则 → 落盘 → 重载」。

use serde_json::{Map, Value};

/// 生产可调字段：`runtimeTunable: true` 且不是 `schedule`（调度类是编辑器专属，运行态不可改）。
pub fn writable_fields(schema: &[Value]) -> Vec<&Value> {
    schema.iter()
        .filter(|f| f.get("runtimeTunable").and_then(Value::as_bool) == Some(true))
        .filter(|f| f.get("type").and_then(Value::as_str) != Some("schedule"))
        .collect()
}

/// 校验整包参数，返回清洗后的参数表（值为 null 原样保留 = 清除该键覆盖，恢复编辑器默认）。
pub fn validate_runtime_params(
    ty: &str,
    schema: &[Value],
    params: &Map<String, Value>,
) -> Result<Map<String, Value>, String> {
    let writable = writable_fields(schema);
    if writable.is_empty() {
        return Err(format!("类型 {ty} 没有生产可调参数"));
    }
    let allowed: Vec<&str> = writable.iter().filter_map(|f| f.get("key").and_then(Value::as_str)).collect();
    let mut clean = Map::new();
    for (key, value) in params {
        let field = writable.iter()
            .find(|f| f.get("key").and_then(Value::as_str) == Some(key.as_str()))
            .ok_or_else(|| format!("参数 {key} 不允许在运行态修改（{ty} 仅允许：{}）", allowed.join(" / ")))?;
        validate_param(key, field, value)?;
        clean.insert(key.clone(), value.clone());
    }
    Ok(clean)
}

/// 单参数校验：number/slider 走 min/max；toggle 需布尔；text/typed-input/select 需字符串；
/// list-editor 需数组；null = 清除覆盖（恢复默认）。
fn validate_param(key: &str, field: &Value, value: &Value) -> Result<(), String> {
    if value.is_null() { return Ok(()); }
    let ty = field.get("type").and_then(Value::as_str).unwrap_or("");
    match ty {
        "number" | "slider" => {
            let n = value.as_f64().ok_or_else(|| format!("参数 {key} 需为数值"))?;
            if let Some(min) = field.get("min").and_then(Value::as_f64) {
                if n < min { return Err(format!("参数 {key} 不能小于 {min}")); }
            }
            if let Some(max) = field.get("max").and_then(Value::as_f64) {
                if n > max { return Err(format!("参数 {key} 不能大于 {max}")); }
            }
        }
        "toggle" => { if !value.is_boolean() { return Err(format!("参数 {key} 需为布尔值")); } }
        "text" | "textarea" | "typed-input" | "select" => {
            if !value.is_string() { return Err(format!("参数 {key} 需为字符串")); }
        }
        "list-editor" => { if !value.is_array() { return Err(format!("参数 {key} 需为数组")); } }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema() -> Vec<Value> {
        vec![
            json!({ "key": "repeat", "type": "number", "min": 0, "max": 3600, "runtimeTunable": true }),
            json!({ "key": "once", "type": "toggle", "runtimeTunable": true }),
            json!({ "key": "payload", "type": "text", "runtimeTunable": true }),
            json!({ "key": "tags", "type": "list-editor", "runtimeTunable": true }),
            json!({ "key": "cron", "type": "schedule", "runtimeTunable": true }),
            json!({ "key": "name", "type": "text" }),
        ]
    }

    fn params(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap()
    }

    #[test]
    fn writable_fields_only_tunable_and_not_schedule() {
        let fields = schema();
        let keys: Vec<&str> = writable_fields(&fields).iter().filter_map(|f| f["key"].as_str()).collect();
        assert_eq!(keys, vec!["repeat", "once", "payload", "tags"]);
    }

    #[test]
    fn accepts_valid_values_and_passes_null_through() {
        let clean = validate_runtime_params(
            "idaq-inject",
            &schema(),
            &params(json!({ "repeat": 30, "once": true, "payload": "hi", "tags": ["a"] })),
        )
        .unwrap();
        assert_eq!(clean["repeat"], json!(30));
        assert_eq!(clean["once"], json!(true));
        assert_eq!(clean["tags"], json!(["a"]));
        // null = 清除覆盖：原样保留在清洗结果里（由仓储层删除该键）
        let cleared = validate_runtime_params("idaq-inject", &schema(), &params(json!({ "once": null }))).unwrap();
        assert!(cleared["once"].is_null());
    }

    #[test]
    fn rejects_unknown_and_non_tunable_keys() {
        let err = validate_runtime_params("idaq-inject", &schema(), &params(json!({ "name": "x" }))).unwrap_err();
        assert!(err.contains("不允许在运行态修改"), "{err}");
        assert!(err.contains("idaq-inject"), "{err}");
        let err = validate_runtime_params("idaq-inject", &schema(), &params(json!({ "cron": "* * * * *" }))).unwrap_err();
        assert!(err.contains("不允许在运行态修改"), "{err}");
    }

    #[test]
    fn rejects_out_of_range_and_wrong_types() {
        let err = validate_runtime_params("idaq-inject", &schema(), &params(json!({ "repeat": 9999 }))).unwrap_err();
        assert_eq!(err, "参数 repeat 不能大于 3600");
        let err = validate_runtime_params("idaq-inject", &schema(), &params(json!({ "repeat": -1 }))).unwrap_err();
        assert_eq!(err, "参数 repeat 不能小于 0");
        let err = validate_runtime_params("idaq-inject", &schema(), &params(json!({ "repeat": "30" }))).unwrap_err();
        assert_eq!(err, "参数 repeat 需为数值");
        let err = validate_runtime_params("idaq-inject", &schema(), &params(json!({ "once": 1 }))).unwrap_err();
        assert_eq!(err, "参数 once 需为布尔值");
        let err = validate_runtime_params("idaq-inject", &schema(), &params(json!({ "payload": 1 }))).unwrap_err();
        assert_eq!(err, "参数 payload 需为字符串");
        let err = validate_runtime_params("idaq-inject", &schema(), &params(json!({ "tags": "a" }))).unwrap_err();
        assert_eq!(err, "参数 tags 需为数组");
    }

    #[test]
    fn type_without_tunable_fields_is_rejected() {
        let err = validate_runtime_params("idaq-debug", &[json!({ "key": "name", "type": "text" })], &params(json!({ "name": "x" }))).unwrap_err();
        assert_eq!(err, "类型 idaq-debug 没有生产可调参数");
    }
}
