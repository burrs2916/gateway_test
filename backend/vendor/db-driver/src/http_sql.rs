//! HTTP 协议族驱动：GreptimeDB（HTTP SQL / PromQL）、ClickHouse、InfluxDB 健康检查。
//!
//! 这一族不上连接池，每次调用自建客户端，超时由调用方给。

use crate::config::{DatabaseConnectionConfig, GreptimeDBConnectionMode};
use crate::error::DbError;
use crate::{is_read_statement, QueryOutcome};
use serde_json::Value;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const QUERY_TIMEOUT: Duration = Duration::from_secs(30);

fn client(timeout: Duration) -> Result<reqwest::Client, DbError> {
    reqwest::Client::builder()
        .timeout(timeout)
        .build()
        .map_err(|e| DbError::Internal(format!("HTTP 客户端创建失败: {e}")))
}

fn with_auth(
    req: reqwest::RequestBuilder,
    cfg: &DatabaseConnectionConfig,
) -> reqwest::RequestBuilder {
    if cfg.username.is_empty() {
        req
    } else {
        req.basic_auth(&cfg.username, Some(&cfg.password))
    }
}

async fn status_error(resp: reqwest::Response) -> DbError {
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    let trimmed = body.trim();
    let detail = if trimmed.is_empty() {
        String::new()
    } else {
        // 服务端正文一般很短，截断避免把整页 HTML 塞进状态栏。
        let brief: String = trimmed.chars().take(300).collect();
        format!(" - {brief}")
    };
    if status.is_server_error() {
        DbError::Connect(format!("HTTP {}{}", status.as_u16(), detail))
    } else {
        DbError::Query(format!("HTTP {}{}", status.as_u16(), detail))
    }
}

// ---------------------------------------------------------------- GreptimeDB

fn greptime_base(cfg: &DatabaseConnectionConfig) -> (&'static str, String) {
    match cfg.mode() {
        GreptimeDBConnectionMode::HttpPromql => {
            ("greptimedb-http-promql", cfg.greptime_promql_url())
        }
        _ => ("greptimedb-http-sql", cfg.greptime_sql_url()),
    }
}

/// GreptimeDB 的 SQL 与 PromQL 都走 HTTP。健康检查只打 `/v1/health`。
pub async fn test_greptime(
    cfg: &DatabaseConnectionConfig,
    test_query: Option<&str>,
) -> Result<Value, DbError> {
    let (engine, _) = greptime_base(cfg);
    match (cfg.mode(), test_query) {
        (GreptimeDBConnectionMode::HttpPromql, _) => {
            let sql = test_query.unwrap_or("up");
            let out = execute_promql(cfg, sql).await?;
            Ok(serde_json::json!({
                "result": out.rows.first().cloned().unwrap_or(Value::Null),
                "engine": engine
            }))
        }
        (_, Some(sql)) => {
            let out = execute_greptime_sql(cfg, sql).await?;
            Ok(serde_json::json!({
                "result": out.rows.first().cloned().unwrap_or(Value::Null),
                "engine": engine
            }))
        }
        (_, None) => {
            let client = client(CONNECT_TIMEOUT)?;
            let url = format!("http://{}:{}/v1/health", cfg.host, cfg.port);
            let resp = with_auth(client.get(&url), cfg)
                .send()
                .await
                .map_err(|e| DbError::Connect(format!("{e}")))?;
            if !resp.status().is_success() {
                return Err(status_error(resp).await);
            }
            let body: Value = resp.json().await.unwrap_or(Value::Null);
            Ok(serde_json::json!({
                "health": body,
                "engine": engine
            }))
        }
    }
}

pub async fn execute_greptime(
    cfg: &DatabaseConnectionConfig,
    sql: &str,
) -> Result<QueryOutcome, DbError> {
    match cfg.mode() {
        GreptimeDBConnectionMode::HttpPromql => execute_promql(cfg, sql).await,
        _ => execute_greptime_sql(cfg, sql).await,
    }
}

/// 带参数执行：HTTP SQL 端点没有参数协议，退化为转义字面量（显式降级，不静默拼接）。
pub async fn execute_greptime_params(
    cfg: &DatabaseConnectionConfig,
    sql: &str,
    params: &[serde_json::Value],
) -> Result<QueryOutcome, DbError> {
    let sql = crate::render_literals(sql, params)?;
    execute_greptime(cfg, &sql).await
}

async fn execute_greptime_sql(
    cfg: &DatabaseConnectionConfig,
    sql: &str,
) -> Result<QueryOutcome, DbError> {
    let client = client(QUERY_TIMEOUT)?;
    let url = cfg.greptime_sql_url();
    let req = client
        .post(&url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .form(&[("sql", sql)]);
    let resp = with_auth(req, cfg)
        .send()
        .await
        .map_err(|e| DbError::Connect(format!("{e}")))?;
    if !resp.status().is_success() {
        return Err(status_error(resp).await);
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|e| DbError::Query(format!("响应不是合法 JSON: {e}")))?;
    greptime_outcome("greptimedb-http-sql", &body)
}

fn greptime_outcome(engine: &str, body: &Value) -> Result<QueryOutcome, DbError> {
    if let Some(code) = body.get("code").and_then(Value::as_i64) {
        if code != 0 {
            let msg = body
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("服务端返回非零状态码");
            return Err(DbError::Query(format!("{msg}（code={code}）")));
        }
    }
    if let Some(records) = body
        .get("output")
        .and_then(Value::as_array)
        .and_then(|outs| outs.iter().find_map(|o| o.get("records")))
    {
        let columns: Vec<String> = records
            .get("schema")
            .and_then(|s| s.get("column_schemas"))
            .and_then(Value::as_array)
            .map(|schemas| {
                schemas
                    .iter()
                    .map(|c| {
                        c.get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string()
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut rows: Vec<Value> = Vec::new();
        if let Some(raw_rows) = records.get("rows").and_then(Value::as_array) {
            for raw in raw_rows {
                let cells = match raw.as_array() {
                    Some(cells) => cells,
                    None => continue,
                };
                let mut obj = serde_json::Map::with_capacity(columns.len());
                for (idx, name) in columns.iter().enumerate() {
                    obj.insert(
                        name.clone(),
                        cells.get(idx).cloned().unwrap_or(Value::Null),
                    );
                }
                rows.push(Value::Object(obj));
            }
        }
        let affected = rows.len() as u64;
        return Ok(QueryOutcome {
            engine: engine.to_string(),
            columns,
            rows,
            rows_affected: affected,
        });
    }
    let affected = body
        .get("affectedrows")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    Ok(QueryOutcome::affected(engine, affected))
}

async fn execute_promql(
    cfg: &DatabaseConnectionConfig,
    query: &str,
) -> Result<QueryOutcome, DbError> {
    let client = client(QUERY_TIMEOUT)?;
    let (engine, url) = greptime_base(cfg);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let start = now.saturating_sub(3600).to_string();
    let end = now.to_string();
    let req = client.get(&url).query(&[
        ("query", query),
        ("start", start.as_str()),
        ("end", end.as_str()),
        ("step", "60"),
    ]);
    let resp = with_auth(req, cfg)
        .send()
        .await
        .map_err(|e| DbError::Connect(format!("{e}")))?;
    if !resp.status().is_success() {
        return Err(status_error(resp).await);
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|e| DbError::Query(format!("响应不是合法 JSON: {e}")))?;
    if let Some(code) = body.get("code").and_then(Value::as_i64) {
        if code != 0 {
            let msg = body
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("服务端返回非零状态码");
            return Err(DbError::Query(format!("{msg}（code={code}）")));
        }
    }
    let data = body.get("data").cloned().unwrap_or(Value::Null);
    Ok(QueryOutcome {
        engine: engine.to_string(),
        columns: vec!["resultType".to_string(), "result".to_string()],
        rows: vec![serde_json::json!({
            "resultType": data.get("resultType").cloned().unwrap_or(Value::Null),
            "result": data.get("result").cloned().unwrap_or(Value::Null),
        })],
        rows_affected: 1,
    })
}

// ---------------------------------------------------------------- ClickHouse

/// ClickHouse 走 HTTP 接口，`/?query=` 传语句。读取自动补 `FORMAT JSON` 以便拿列名与行集。
pub async fn test_clickhouse(cfg: &DatabaseConnectionConfig) -> Result<Value, DbError> {
    let client = client(CONNECT_TIMEOUT)?;
    let url = format!("{}?query=SELECT%201", cfg.clickhouse_url());
    let resp = with_auth(client.get(&url), cfg)
        .send()
        .await
        .map_err(|e| DbError::Connect(format!("{e}")))?;
    if !resp.status().is_success() {
        return Err(status_error(resp).await);
    }
    let body = resp.text().await.unwrap_or_default();
    Ok(serde_json::json!({
        "result": body.trim(),
        "engine": "clickhouse"
    }))
}

/// 带参数执行：同 GreptimeDB，HTTP 端点无参数协议，退化为转义字面量。
pub async fn execute_clickhouse_params(
    cfg: &DatabaseConnectionConfig,
    sql: &str,
    params: &[serde_json::Value],
) -> Result<QueryOutcome, DbError> {
    let sql = crate::render_literals(sql, params)?;
    execute_clickhouse(cfg, &sql).await
}

pub async fn execute_clickhouse(
    cfg: &DatabaseConnectionConfig,
    sql: &str,
) -> Result<QueryOutcome, DbError> {
    let client = client(QUERY_TIMEOUT)?;
    let read = is_read_statement(sql);
    let mut statement = sql.to_string();
    if read && !has_format_clause(sql) {
        statement.push_str(" FORMAT JSON");
    }
    let url = format!(
        "{}?query={}",
        cfg.clickhouse_url(),
        urlencoding::encode(&statement)
    );
    let resp = with_auth(client.get(&url), cfg)
        .send()
        .await
        .map_err(|e| DbError::Connect(format!("{e}")))?;
    if !resp.status().is_success() {
        return Err(status_error(resp).await);
    }
    let written = resp
        .headers()
        .get("x-clickhouse-summary")
        .and_then(|v| v.to_str().ok())
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .and_then(|v| {
            v.get("written_rows")
                .and_then(Value::as_str)
                .and_then(|s| s.parse::<u64>().ok())
        })
        .unwrap_or(0);
    let body = resp
        .text()
        .await
        .map_err(|e| DbError::Query(format!("读取响应失败: {e}")))?;
    if !read {
        return Ok(QueryOutcome::affected("clickhouse", written));
    }
    clickhouse_outcome(&body)
}

fn has_format_clause(sql: &str) -> bool {
    sql.split_whitespace()
        .any(|word| word.eq_ignore_ascii_case("format"))
}

fn clickhouse_outcome(body: &str) -> Result<QueryOutcome, DbError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Ok(QueryOutcome::affected("clickhouse", 0));
    }
    let parsed: Value = serde_json::from_str(trimmed).map_err(|e| {
        DbError::Query(format!(
            "响应不是 ClickHouse JSON：{e}；正文片段：{}",
            trimmed.chars().take(200).collect::<String>()
        ))
    })?;
    let columns: Vec<String> = parsed
        .get("meta")
        .and_then(Value::as_array)
        .map(|metas| {
            metas
                .iter()
                .map(|m| {
                    m.get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default();
    let rows: Vec<Value> = parsed
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let affected = rows.len() as u64;
    Ok(QueryOutcome {
        engine: "clickhouse".to_string(),
        columns,
        rows,
        rows_affected: affected,
    })
}

// ---------------------------------------------------------------- InfluxDB

/// InfluxDB 1.x/2.x 都有 `/health`，连通性检查只验证服务可达。
pub async fn test_influx(cfg: &DatabaseConnectionConfig) -> Result<Value, DbError> {
    let client = client(CONNECT_TIMEOUT)?;
    let url = format!("http://{}:{}/health", cfg.host, cfg.port);
    let resp = with_auth(client.get(&url), cfg)
        .send()
        .await
        .map_err(|e| DbError::Connect(format!("{e}")))?;
    if !resp.status().is_success() {
        return Err(status_error(resp).await);
    }
    let body: Value = resp.json().await.unwrap_or(Value::Null);
    Ok(serde_json::json!({
        "health": body,
        "engine": "influxdb"
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greptime_records_become_named_rows() {
        let body = serde_json::json!({
            "code": 0,
            "output": [{
                "records": {
                    "schema": {"column_schemas": [{"name": "ts"}, {"name": "val"}]},
                    "rows": [[1, 2.5], [2, 3.5]]
                }
            }],
            "execution_time_ms": 3
        });
        let out = greptime_outcome("greptimedb-http-sql", &body).expect("解析失败");
        assert_eq!(out.columns, vec!["ts", "val"]);
        assert_eq!(out.rows.len(), 2);
        assert_eq!(out.rows[1]["val"], 3.5);
    }

    #[test]
    fn greptime_error_code_surfaces_message() {
        let body = serde_json::json!({"code": 1004, "error": "Table not found"});
        let err = greptime_outcome("greptimedb-http-sql", &body).expect_err("应报错");
        assert!(err.message().contains("Table not found"));
    }

    #[test]
    fn clickhouse_json_parsed() {
        let body = r#"{"meta":[{"name":"a","type":"UInt8"}],"data":[{"a":1}],"rows":1}"#;
        let out = clickhouse_outcome(body).expect("解析失败");
        assert_eq!(out.columns, vec!["a"]);
        assert_eq!(out.rows[0]["a"], 1);
    }

    #[test]
    fn format_clause_is_detected() {
        assert!(has_format_clause("SELECT 1 FORMAT JSON"));
        assert!(!has_format_clause("SELECT * FROM meter"));
    }
}