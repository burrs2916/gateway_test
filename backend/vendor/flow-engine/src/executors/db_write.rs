//! 数据库写入执行体（`idaq-db-write`，能力编号 52）。
//!
//! 一条消息进来 → 折成 1..N 行 → 合成**一条多值 INSERT**（行数多也不逐行往返）→
//! 出一条回执消息。回执是刚需：写入没有回执，下游无法判定「到底写进去没有」。
//!
//! 配置项：
//! - `db`：`idaq-db-config` 配置节点引用；
//! - `table`：目标表；
//! - `mode`：`insert`（缺省）/ `upsert` / `replace`；
//! - `fields`：`[{column, path}]`，path 相对**行对象**取（缺省同 column）；留空则按行对象
//!   自身键推导列；
//! - `keyColumns`：`upsert` / `replace` 的冲突键；
//! - `tsColumn` + `tsMode`（`msg` 缺省 / `now` / `fixed`）+ `tsValue`：时间戳列。**缺省取
//!   消息时间**（`msg.ts` / `msg.timestamp` / 行内同名列），取不到再回落当前时间；用户可
//!   用 `now` / `fixed` 覆盖；
//! - `timeout`：毫秒，缺省 15000；
//! - `onError`：`raise`（缺省，报错让 catch 接管）/ `drop`（丢消息但保持链路活性）。
//!
//! 重试：连接类错误按配置节点 `options` 的 `retryAttempts` / `retryBaseMs` 退避重试
//! （与查询节点同一策略，见 `db_common::RetryPolicy`）；数据类错误立即失败，
//! `onError=drop` 时改为丢消息 + 黄点，不把坏值继续下传。
//!
//! 方言差异：`replace` 在 SQLite 走 `INSERT OR REPLACE`、MySQL 走 `REPLACE INTO`、
//! PostgreSQL 无对应语法退化为 upsert；HTTP 通路的 GreptimeDB / ClickHouse 无 upsert，
//! 退化为普通 INSERT 并 warn（**不静默**）。

use async_trait::async_trait;
use serde_json::Value;

#[cfg(feature = "datasource-sql")]
use serde_json::Map;

use super::super::graph::{NodeKind, RuntimeNode};
use super::super::registry::{NodeExecutor, TransformOut};
use crate::error::{FlowError, FlowResult};

use super::db_common::path_get;

#[cfg(feature = "datasource-sql")]
use super::db_common::{
    db_config, fail_after_retry, timeout_of, with_retry, RetryPolicy,
};

/// 写入模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WriteMode {
    Insert,
    Upsert,
    Replace,
}

impl WriteMode {
    pub(crate) fn parse(node: &RuntimeNode) -> FlowResult<Self> {
        let raw = node
            .config
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("insert")
            .trim()
            .to_ascii_lowercase();
        match raw.as_str() {
            "" | "insert" => Ok(Self::Insert),
            "upsert" => Ok(Self::Upsert),
            "replace" => Ok(Self::Replace),
            other => Err(FlowError::Config(format!(
                "写入模式不支持：{other}（可选 insert / upsert / replace）"
            ))),
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Insert => "insert",
            Self::Upsert => "upsert",
            Self::Replace => "replace",
        }
    }
}

/// 一列的取值规则：写到哪列、从行对象哪个路径取。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FieldSpec {
    pub column: String,
    pub path: String,
}

/// 解析 `fields`。路径缺省等于列名（即「行对象里同名字段」）。
pub(crate) fn field_specs(node: &RuntimeNode) -> FlowResult<Vec<FieldSpec>> {
    let Some(items) = node.config.get("fields").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut specs = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            return Err(FlowError::Config(
                "fields 的每一项都要是 {column, path} 对象".into(),
            ));
        };
        let column = obj
            .get("column")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if column.is_empty() {
            return Err(FlowError::Config("fields 中存在空的 column".into()));
        }
        let path = obj
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .unwrap_or(&column)
            .to_string();
        specs.push(FieldSpec { column, path });
    }
    Ok(specs)
}

/// `keyColumns`（upsert / replace 的冲突键）。
pub(crate) fn key_columns(node: &RuntimeNode) -> Vec<String> {
    node.config
        .get("keyColumns")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// 把消息折成待写入的行。
///
/// 规则：消息带 `payload` 包裹（且内层是对象 / 对象数组）时自动解包——这样
/// 「上游节点原样传出 `{payload: {...}, topic: ...}`」和「直接把行对象当消息」两种写法
/// 都能用；否则消息本身是行对象（1 行），或消息是对象数组（N 行）。
pub(crate) fn rows_of(payload: &Value) -> FlowResult<Vec<Value>> {
    let data = unwrap_payload(payload);
    match data {
        Value::Object(_) => Ok(vec![data.clone()]),
        Value::Array(items) => {
            let mut rows = Vec::with_capacity(items.len());
            for item in items {
                if !item.is_object() {
                    return Err(FlowError::Config(
                        "写入节点的 payload 数组里只能放对象（一行一个对象）".into(),
                    ));
                }
                rows.push(item.clone());
            }
            Ok(rows)
        }
        _ => Err(FlowError::Config(
            "写入节点要求 payload 为对象或对象数组".into(),
        )),
    }
}

fn unwrap_payload(payload: &Value) -> &Value {
    let Value::Object(map) = payload else {
        return payload;
    };
    let Some(inner) = map.get("payload") else {
        return payload;
    };
    match inner {
        Value::Object(_) => inner,
        Value::Array(items) if !items.is_empty() && items.iter().all(Value::is_object) => inner,
        _ => payload,
    }
}

/// 列清单：`fields` 优先（顺序即 SQL 顺序）；留空则按首行键推导。
pub(crate) fn resolve_columns(specs: &[FieldSpec], rows: &[Value]) -> FlowResult<Vec<String>> {
    if !specs.is_empty() {
        return Ok(specs.iter().map(|s| s.column.clone()).collect());
    }
    let Some(Value::Object(first)) = rows.first() else {
        return Err(FlowError::Config("写入节点无法从 payload 推导列".into()));
    };
    if first.is_empty() {
        return Err(FlowError::Config("写入节点的 payload 没有任何字段".into()));
    }
    Ok(first.keys().cloned().collect())
}

/// 行内取值：先按声明路径取；取不到时容忍多写一层 `payload.` 前缀。
fn row_value(row: &Value, path: &str) -> Value {
    let direct = path_get(row, path);
    if !direct.is_null() {
        return direct;
    }
    match path.strip_prefix("payload.") {
        Some(rest) => path_get(row, rest),
        None => direct,
    }
}

/// 时间戳取值：`fixed` 用配置值，`now` 用当前时间，`msg`（缺省）优先消息时间。
pub(crate) fn timestamp_of(
    ts_mode: &str,
    ts_value: Option<&str>,
    row: &Value,
    msg: &Value,
    now: &str,
) -> String {
    match ts_mode.trim().to_ascii_lowercase().as_str() {
        "fixed" => match ts_value.map(str::trim).filter(|s| !s.is_empty()) {
            Some(value) => value.to_string(),
            None => now.to_string(),
        },
        "now" => now.to_string(),
        // 缺省 msg：行内同名列 → 消息顶层时间 → 当前时间。
        _ => {
            for key in ["ts", "timestamp", "time", "createdAt"] {
                if let Some(text) = normalize_ts(row.get(key)) {
                    return text;
                }
            }
            for key in ["timestamp", "ts"] {
                if let Some(text) = normalize_ts(msg.get(key)) {
                    return text;
                }
            }
            now.to_string()
        }
    }
}

fn normalize_ts(value: Option<&Value>) -> Option<String> {
    let value = value?;
    match value {
        Value::String(s) => {
            let s = s.trim();
            (!s.is_empty()).then(|| s.to_string())
        }
        Value::Number(n) => {
            let millis = if let Some(ms) = n.as_i64() {
                if ms > 100_000_000_000 {
                    ms
                } else {
                    ms * 1000
                }
            } else {
                return None;
            };
            #[cfg(feature = "datasource-sql")]
            {
                let dt = chrono::DateTime::from_timestamp_millis(millis)?;
                Some(
                    dt.with_timezone(&chrono::Local)
                        .format("%Y-%m-%d %H:%M:%S%.3f")
                        .to_string(),
                )
            }
            #[cfg(not(feature = "datasource-sql"))]
            {
                let _ = millis;
                None
            }
        }
        _ => None,
    }
}

/// 当前本地时间，格式 `YYYY-MM-DD HH:MM:SS.mmm`（空格分隔，MySQL DATETIME 与
/// PostgreSQL timestamp 都能直接吃）。未启用数据库执行体时返回空串——该档位不会执行节点。
pub(crate) fn now_string() -> String {
    #[cfg(feature = "datasource-sql")]
    {
        chrono::Local::now()
            .format("%Y-%m-%d %H:%M:%S%.3f")
            .to_string()
    }
    #[cfg(not(feature = "datasource-sql"))]
    {
        String::new()
    }
}

/// SQL 方言：决定标识符引号与 upsert 语法。
#[cfg(feature = "datasource-sql")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SqlDialect {
    Sqlite,
    Postgres,
    Mysql,
}

#[cfg(feature = "datasource-sql")]
impl SqlDialect {
    /// 库型 + GreptimeDB 接入模式 → 方言；`None` = 走 HTTP 通路，无 upsert 语法。
    pub(crate) fn of(cfg: &db_driver::DatabaseConnectionConfig) -> Option<Self> {
        use db_driver::{DatabaseType, GreptimeDBConnectionMode};
        match cfg.db_type {
            DatabaseType::Sqlite => Some(Self::Sqlite),
            DatabaseType::Postgresql => Some(Self::Postgres),
            DatabaseType::Mysql => Some(Self::Mysql),
            DatabaseType::GreptimeDB => match cfg.mode() {
                GreptimeDBConnectionMode::Postgresql => Some(Self::Postgres),
                GreptimeDBConnectionMode::Mysql => Some(Self::Mysql),
                GreptimeDBConnectionMode::HttpSql | GreptimeDBConnectionMode::HttpPromql => None,
            },
            _ => None,
        }
    }

    fn quote(self, ident: &str) -> String {
        match self {
            Self::Mysql => format!("`{}`", ident.replace('`', "``")),
            _ => format!("\"{}\"", ident.replace('"', "\"\"")),
        }
    }
}

/// 渲染多值 INSERT（含方言化的 upsert / replace 后缀）。
///
/// 返回 `(sql, warn)`：`warn` 非空表示当前库型无法表达该写入模式、已退化为普通 INSERT，
/// 由调用方写日志（不静默降级）。
#[cfg(feature = "datasource-sql")]
pub(crate) fn render_write_sql(
    dialect: Option<SqlDialect>,
    mode: WriteMode,
    table: &str,
    columns: &[String],
    keys: &[String],
    row_count: usize,
) -> FlowResult<(String, Option<String>)> {
    if table.trim().is_empty() {
        return Err(FlowError::Config("写入节点缺少目标表名（table）".into()));
    }
    if columns.is_empty() {
        return Err(FlowError::Config("写入节点没有可写入的列".into()));
    }
    if row_count == 0 {
        return Err(FlowError::Config("写入节点没有可写入的行".into()));
    }
    let mut warn: Option<String> = None;

    let quote = |ident: &str| match dialect {
        Some(d) => d.quote(ident),
        None => ident.to_string(),
    };
    let col_list = columns.iter().map(|c| quote(c)).collect::<Vec<_>>().join(", ");
    let one_row = format!(
        "({})",
        vec!["?"; columns.len()].join(", ")
    );
    let values = vec![one_row; row_count].join(", ");

    let mut head = String::from("INSERT INTO");
    if let (Some(SqlDialect::Sqlite), WriteMode::Replace) = (dialect, mode) {
        head = "INSERT OR REPLACE INTO".to_string();
    } else if let (Some(SqlDialect::Mysql), WriteMode::Replace) = (dialect, mode) {
        head = "REPLACE INTO".to_string();
    }

    let mut sql = format!("{head} {} ({col_list}) VALUES {values}", table.trim());

    if mode == WriteMode::Insert {
        return Ok((sql, None));
    }
    // 已经用方言原生 replace 语法表达完，不需要冲突子句。
    if head != "INSERT INTO" {
        return Ok((sql, None));
    }

    let key_list = keys.iter().map(|k| quote(k)).collect::<Vec<_>>();
    let non_key: Vec<&String> = columns.iter().filter(|c| !keys.iter().any(|k| k == *c)).collect();

    match dialect {
        Some(SqlDialect::Sqlite) | Some(SqlDialect::Postgres) => {
            if key_list.is_empty() {
                if mode == WriteMode::Upsert {
                    return Err(FlowError::Config(
                        "upsert 模式需要 keyColumns 指定冲突键".into(),
                    ));
                }
                warn = Some(
                    "当前库型没有 replace 语法且未配置 keyColumns，已退化为普通 INSERT".into(),
                );
                return Ok((sql, warn));
            }
            let action = if non_key.is_empty() {
                "DO NOTHING".to_string()
            } else {
                let set = non_key
                    .iter()
                    .map(|c| format!("{} = excluded.{}", quote(c.as_str()), quote(c.as_str())))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("DO UPDATE SET {set}")
            };
            sql.push_str(&format!(
                " ON CONFLICT ({}) {action}",
                key_list.join(", ")
            ));
        }
        Some(SqlDialect::Mysql) => {
            let set = if non_key.is_empty() {
                // 全部列都是键：写一个恒等赋值保持语法成立。
                match columns.first() {
                    Some(c) => format!("{} = VALUES({})", quote(c.as_str()), quote(c.as_str())),
                    None => return Err(FlowError::Config("写入节点没有可写入的列".into())),
                }
            } else {
                non_key
                    .iter()
                    .map(|c| format!("{} = VALUES({})", quote(c.as_str()), quote(c.as_str())))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            sql.push_str(&format!(" ON DUPLICATE KEY UPDATE {set}"));
        }
        None => {
            warn = Some(format!(
                "当前库型不支持 {}，已退化为普通 INSERT（重复行可能被数据库拒绝或产生重复）",
                mode.as_str()
            ));
        }
    }
    Ok((sql, warn))
}

pub struct DbWriteExec;

#[async_trait]
impl NodeExecutor for DbWriteExec {
    fn handles(&self) -> &'static str {
        "idaq-db-write"
    }

    fn kind(&self) -> NodeKind {
        NodeKind::Pass
    }

    fn transform(&self, _node: &RuntimeNode, _payload: Value) -> FlowResult<TransformOut> {
        Err(FlowError::Config(
            "数据库写入为异步执行体，只能经异步入口调用".into(),
        ))
    }

    async fn transform_async(
        &self,
        node: &RuntimeNode,
        payload: Value,
    ) -> FlowResult<TransformOut> {
        let mode = WriteMode::parse(node)?;
        let table = node
            .config
            .get("table")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if table.is_empty() {
            return Err(FlowError::Config("写入节点缺少目标表名（table）".into()));
        }
        let rows = rows_of(&payload)?;
        if rows.is_empty() {
            return Ok(TransformOut::Drop(
                "写入跳过：payload 为空数组，没有数据可写".into(),
            ));
        }
        let specs = field_specs(node)?;
        let mut columns = resolve_columns(&specs, &rows)?;
        let keys = key_columns(node);

        let ts_column = node
            .config
            .get("tsColumn")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(col) = &ts_column {
            if !columns.iter().any(|c| c == col) {
                columns.push(col.clone());
            }
        }
        let ts_mode = node
            .config
            .get("tsMode")
            .and_then(Value::as_str)
            .unwrap_or("msg");
        let ts_value = node.config.get("tsValue").and_then(Value::as_str);
        let on_error = node
            .config
            .get("onError")
            .and_then(Value::as_str)
            .unwrap_or("raise")
            .trim()
            .to_ascii_lowercase();

        let now = now_string();

        let mut params: Vec<Value> = Vec::with_capacity(rows.len() * columns.len());
        for row in &rows {
            for column in &columns {
                let value = match &ts_column {
                    Some(ts) if ts == column => {
                        Value::String(timestamp_of(ts_mode, ts_value, row, &payload, &now))
                    }
                    _ => match specs.iter().find(|spec| &spec.column == column) {
                        Some(spec) => row_value(row, &spec.path),
                        // 推导列：行内同名键；某行缺这个键就写 NULL（列集合由首行定）。
                        None => row.get(column).cloned().unwrap_or(Value::Null),
                    },
                };
                params.push(value);
            }
        }

        #[cfg(feature = "datasource-sql")]
        {
            let cfg = db_config(node)?;
            let dialect = SqlDialect::of(&cfg);
            let (sql, warn) = render_write_sql(dialect, mode, &table, &columns, &keys, rows.len())?;
            if let Some(warn) = warn {
                tracing::warn!(node = %node.id, mode = %mode.as_str(), warn = %warn, "flow db write degraded");
            }
            let policy = RetryPolicy::of(&cfg);
            let timeout = timeout_of(node);
            let started = std::time::Instant::now();
            // 连接类错误退避重试；数据类错误立即失败（见 RetryPolicy 说明）。
            let outcome = match with_retry(policy, || {
                db_driver::execute_sql_params_with_timeout(&cfg, &sql, &params, timeout)
            })
            .await
            {
                Ok(outcome) => outcome,
                Err(failure) => {
                    let message = fail_after_retry(failure).to_string();
                    if on_error == "drop" {
                        tracing::warn!(node = %node.id, error = %message, "flow db write dropped");
                        return Ok(TransformOut::Drop(message));
                    }
                    return Err(FlowError::Config(message));
                }
            };
            let elapsed_ms = started.elapsed().as_millis() as u64;
            let mut out = match payload {
                Value::Object(map) => map,
                _ => Map::new(),
            };
            out.insert(
                "payload".into(),
                serde_json::json!({
                    "table": table,
                    "mode": mode.as_str(),
                    "rows": rows.len() as u64,
                    "rowsAffected": outcome.rows_affected,
                }),
            );
            out.insert("engine".into(), Value::String(outcome.engine.clone()));
            out.insert("rowCount".into(), Value::from(rows.len() as u64));
            out.insert("rowsAffected".into(), Value::from(outcome.rows_affected));
            out.insert("elapsedMs".into(), Value::from(elapsed_ms));
            Ok(TransformOut::Value(Value::Object(out)))
        }
        #[cfg(not(feature = "datasource-sql"))]
        {
            let _ = (
                &mode, &rows, &columns, &keys, &params, &on_error, &table,
            );
            Err(FlowError::Config(
                "当前构建未启用数据库执行体（datasource-sql）".into(),
            ))
        }
    }

    fn success_status(&self, _node: &RuntimeNode, out: &TransformOut) -> Option<String> {
        match out {
            TransformOut::Value(value) => {
                let affected = value
                    .get("rowsAffected")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let elapsed = value.get("elapsedMs").and_then(Value::as_u64).unwrap_or(0);
                Some(format!("写入成功 {affected} 行 · {elapsed}ms"))
            }
            TransformOut::Drop(reason) => Some(format!("写入跳过：{reason}")),
            _ => None,
        }
    }
}

#[cfg(all(test, feature = "datasource-sql"))]
mod tests {
    use super::*;
    use crate::graph::NodeKind;
    use serde_json::json;
    use std::collections::HashMap;

    fn runtime_node(config: Value, db_config_node: Option<Value>) -> RuntimeNode {
        let config = match config {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        let mut deps = HashMap::new();
        if let Some(Value::Object(cfg)) = db_config_node {
            deps.insert("cfg-1".to_string(), cfg);
        }
        RuntimeNode {
            id: "w1".into(),
            kind: NodeKind::Pass,
            wires: vec![vec![]],
            config,
            deps,
        }
    }

    fn sqlite_dep(path: &str) -> Value {
        json!({
            "id": "cfg-1",
            "type": "idaq-db-config",
            "dbType": "sqlite",
            "database": path
        })
    }

    // ── 纯函数：SQL 渲染 ──

    fn cols(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn multi_row_insert_uses_one_statement() {
        let (sql, warn) = render_write_sql(
            Some(SqlDialect::Sqlite),
            WriteMode::Insert,
            "meter",
            &cols(&["ts", "v"]),
            &[],
            3,
        )
        .expect("渲染应成功");
        assert_eq!(
            sql,
            "INSERT INTO meter (\"ts\", \"v\") VALUES (?, ?), (?, ?), (?, ?)"
        );
        assert!(warn.is_none());
    }

    #[test]
    fn replace_uses_dialect_native_syntax() {
        let (sqlite, _) = render_write_sql(
            Some(SqlDialect::Sqlite),
            WriteMode::Replace,
            "meter",
            &cols(&["id", "v"]),
            &[],
            1,
        )
        .unwrap();
        assert!(sqlite.starts_with("INSERT OR REPLACE INTO meter"));

        let (mysql, _) = render_write_sql(
            Some(SqlDialect::Mysql),
            WriteMode::Replace,
            "meter",
            &cols(&["id", "v"]),
            &[],
            1,
        )
        .unwrap();
        assert_eq!(mysql, "REPLACE INTO meter (`id`, `v`) VALUES (?, ?)");

        // PostgreSQL 无 REPLACE：无键时退化为普通 INSERT 并给出 warn。
        let (pg, warn) = render_write_sql(
            Some(SqlDialect::Postgres),
            WriteMode::Replace,
            "meter",
            &["id".to_string(), "v".to_string()],
            &[],
            1,
        )
        .unwrap();
        assert!(pg.starts_with("INSERT INTO meter"));
        assert!(warn.is_some(), "退化必须给出说明，不能静默");
    }

    #[test]
    fn upsert_builds_conflict_clause_per_dialect() {
        let (pg, _) = render_write_sql(
            Some(SqlDialect::Postgres),
            WriteMode::Upsert,
            "meter",
            &cols(&["id", "v"]),
            &cols(&["id"]),
            1,
        )
        .unwrap();
        assert!(pg.ends_with("ON CONFLICT (\"id\") DO UPDATE SET \"v\" = excluded.\"v\""), "{pg}");

        let (mysql, _) = render_write_sql(
            Some(SqlDialect::Mysql),
            WriteMode::Upsert,
            "meter",
            &cols(&["id", "v"]),
            &cols(&["id"]),
            1,
        )
        .unwrap();
        assert!(mysql.ends_with("ON DUPLICATE KEY UPDATE `v` = VALUES(`v`)"), "{mysql}");
    }

    #[test]
    fn upsert_without_keys_is_a_config_error() {
        let err = render_write_sql(
            Some(SqlDialect::Sqlite),
            WriteMode::Upsert,
            "meter",
            &cols(&["id", "v"]),
            &[],
            1,
        )
        .expect_err("upsert 缺冲突键必须报错");
        assert!(err.to_string().contains("keyColumns"));
    }

    #[test]
    fn http_dialect_degrades_with_warning() {
        let (sql, warn) = render_write_sql(
            None,
            WriteMode::Upsert,
            "meter",
            &cols(&["id", "v"]),
            &cols(&["id"]),
            1,
        )
        .unwrap();
        assert_eq!(sql, "INSERT INTO meter (id, v) VALUES (?, ?)");
        assert!(warn.is_some());
    }

    #[test]
    fn all_key_columns_fall_back_to_do_nothing() {
        let (pg, _) = render_write_sql(
            Some(SqlDialect::Postgres),
            WriteMode::Upsert,
            "meter",
            &cols(&["id"]),
            &cols(&["id"]),
            1,
        )
        .unwrap();
        assert!(pg.ends_with("ON CONFLICT (\"id\") DO NOTHING"), "{pg}");
    }

    // ── 纯函数：行与时间戳 ──

    #[test]
    fn rows_unwrap_payload_envelope_and_arrays() {
        let rows = rows_of(&json!({"payload": {"a": 1}})).unwrap();
        assert_eq!(rows, vec![json!({"a": 1})], "带 payload 包裹要自动解包");

        let rows = rows_of(&json!({"payload": [{"a": 1}, {"a": 2}]})).unwrap();
        assert_eq!(rows.len(), 2);

        let rows = rows_of(&json!({"a": 1, "b": 2})).unwrap();
        assert_eq!(rows, vec![json!({"a": 1, "b": 2})], "裸行对象直接可用");

        assert!(rows_of(&json!({"payload": [1, 2]})).is_ok(), "标量数组退回整条消息为一行");
        assert!(rows_of(&json!(5)).is_err(), "标量消息必须报错而不是写一行空数据");
    }

    #[test]
    fn columns_prefer_fields_then_first_row_keys() {
        let specs = vec![
            FieldSpec { column: "c1".into(), path: "payload.temp".into() },
            FieldSpec { column: "c2".into(), path: "c2".into() },
        ];
        let columns = resolve_columns(&specs, &[json!({"x": 1})]).unwrap();
        assert_eq!(columns, cols(&["c1", "c2"]));

        let columns = resolve_columns(&[], &[json!({"x": 1, "y": 2})]).unwrap();
        assert_eq!(columns, cols(&["x", "y"]));
    }

    #[test]
    fn timestamp_defaults_to_message_time_and_can_be_overridden() {
        let row = json!({"ts": "2026-12-14 08:00:00.000"});
        let msg = json!({"payload": {"a": 1}});
        assert_eq!(
            timestamp_of("msg", None, &row, &msg, "NOW"),
            "2026-12-14 08:00:00.000",
            "缺省取消息（行内）时间"
        );

        let msg = json!({"timestamp": "2026-12-14 09:30:00"});
        assert_eq!(timestamp_of("", None, &json!({"a": 1}), &msg, "NOW"), "2026-12-14 09:30:00");

        assert_eq!(timestamp_of("now", None, &row, &msg, "NOW"), "NOW", "now 覆盖消息时间");
        assert_eq!(
            timestamp_of("fixed", Some("2020-01-01 00:00:00"), &row, &msg, "NOW"),
            "2020-01-01 00:00:00",
            "fixed 覆盖一切"
        );
        // 消息没有时间：回落当前时间，而不是留空。
        assert_eq!(timestamp_of("msg", None, &json!({"a": 1}), &json!({"payload": 1}), "NOW"), "NOW");
    }

    // ── 真写库 ──

    #[tokio::test]
    async fn single_row_write_reports_receipt() {
        let path = "/tmp/idaq-craft-db-write-single.db";
        let _ = std::fs::remove_file(path);
        let setup = runtime_node(json!({}), Some(sqlite_dep(path)));
        let cfg = db_config(&setup).unwrap();
        db_driver::execute_sql(&cfg, "CREATE TABLE meter (id INTEGER PRIMARY KEY, v REAL)")
            .await
            .expect("建表应成功");

        let node = runtime_node(
            json!({
                "table": "meter",
                "mode": "insert",
                "fields": [
                    {"column": "id", "path": "payload.id"},
                    {"column": "v", "path": "payload.v"}
                ]
            }),
            Some(sqlite_dep(path)),
        );
        let out = DbWriteExec
            .transform_async(&node, json!({"payload": {"id": 1, "v": 21.5}}))
            .await
            .expect("写入应成功");
        let TransformOut::Value(value) = out else {
            panic!("写入应产出回执");
        };
        assert_eq!(value.get("rowsAffected"), Some(&json!(1)));
        assert_eq!(
            value.get("payload").and_then(|p| p.get("table")),
            Some(&json!("meter"))
        );
        let status = DbWriteExec
            .success_status(&node, &TransformOut::Value(value))
            .expect("写入执行体应自述状态文案");
        assert!(status.starts_with("写入成功 1 行"), "{status}");
        let _ = std::fs::remove_file(path);
    }

    #[tokio::test]
    async fn multi_row_payload_is_written_in_one_statement() {
        let path = "/tmp/idaq-craft-db-write-multi.db";
        let _ = std::fs::remove_file(path);
        let setup = runtime_node(json!({}), Some(sqlite_dep(path)));
        let cfg = db_config(&setup).unwrap();
        db_driver::execute_sql(
            &cfg,
            "CREATE TABLE meter (ts TEXT, v REAL)",
        )
        .await
        .expect("建表应成功");

        let node = runtime_node(
            json!({
                "table": "meter",
                "fields": [
                    {"column": "ts", "path": "payload.ts"},
                    {"column": "v", "path": "payload.v"}
                ],
                "tsColumn": "ts"
            }),
            Some(sqlite_dep(path)),
        );
        let out = DbWriteExec
            .transform_async(
                &node,
                json!({
                    "timestamp": "2026-12-14 10:00:00.000",
                    "payload": [{"v": 1.0}, {"v": 2.0}, {"v": 3.0}]
                }),
            )
            .await
            .expect("批量写入应成功");
        let TransformOut::Value(value) = out else {
            panic!("写入应产出回执");
        };
        assert_eq!(value.get("rowCount"), Some(&json!(3)));
        assert_eq!(value.get("rowsAffected"), Some(&json!(3)));

        // 回读比对：行数与时间戳列都落对了。
        let back = db_driver::execute_sql(&cfg, "SELECT ts, v FROM meter ORDER BY v")
            .await
            .expect("回读应成功");
        assert_eq!(back.row_count(), 3);
        assert_eq!(
            back.rows[0].get("ts").and_then(Value::as_str),
            Some("2026-12-14 10:00:00.000"),
            "时间戳列缺省取消息时间"
        );
        let _ = std::fs::remove_file(path);
    }

    #[tokio::test]
    async fn upsert_updates_existing_row() {
        let path = "/tmp/idaq-craft-db-write-upsert.db";
        let _ = std::fs::remove_file(path);
        let setup = runtime_node(json!({}), Some(sqlite_dep(path)));
        let cfg = db_config(&setup).unwrap();
        db_driver::execute_sql(&cfg, "CREATE TABLE meter (id INTEGER PRIMARY KEY, v REAL)")
            .await
            .expect("建表应成功");

        let node = runtime_node(
            json!({
                "table": "meter",
                "mode": "upsert",
                "keyColumns": ["id"],
                "fields": [
                    {"column": "id", "path": "id"},
                    {"column": "v", "path": "v"}
                ]
            }),
            Some(sqlite_dep(path)),
        );
        for v in [1.0, 2.0] {
            DbWriteExec
                .transform_async(&node, json!({"id": 7, "v": v}))
                .await
                .expect("upsert 应成功");
        }
        let back = db_driver::execute_sql(&cfg, "SELECT v FROM meter WHERE id = 7")
            .await
            .expect("回读应成功");
        assert_eq!(back.row_count(), 1, "upsert 不能产生重复行");
        assert_eq!(back.rows[0].get("v").and_then(Value::as_f64), Some(2.0));
        let _ = std::fs::remove_file(path);
    }

    #[tokio::test]
    async fn on_error_drop_keeps_flow_alive() {
        let path = "/tmp/idaq-craft-db-write-drop.db";
        let _ = std::fs::remove_file(path);
        let setup = runtime_node(json!({}), Some(sqlite_dep(path)));
        let cfg = db_config(&setup).unwrap();
        db_driver::execute_sql(&cfg, "CREATE TABLE meter (id INTEGER PRIMARY KEY)")
            .await
            .expect("建表应成功");

        let node = runtime_node(
            json!({"table": "no_such_table", "onError": "drop"}),
            Some(sqlite_dep(path)),
        );
        let out = DbWriteExec
            .transform_async(&node, json!({"id": 1}))
            .await
            .expect("onError=drop 不应把错误抛给引擎");
        match out {
            TransformOut::Drop(reason) => assert!(!reason.is_empty(), "丢弃要带原因，不能静默"),
            other => panic!("应丢弃，实际 {other:?}"),
        }
        let _ = std::fs::remove_file(path);
    }
}