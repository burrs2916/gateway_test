//! 关系库协议族驱动：PostgreSQL 与 MySQL（sqlx）。
//!
//! 连接池按连接串缓存，同一条链路上的多次采集复用同一条物理连接；
//! 断连后由调用方触发 [`reset_connections`] 重建池，避免继续拿坏连接。

use crate::config::DatabaseConnectionConfig;
use crate::error::DbError;
use crate::{is_read_statement, QueryOutcome};
use serde_json::Value;
use sqlx_core::column::Column;
use sqlx_core::query::query;
use sqlx_core::row::Row;
use sqlx_core::type_info::TypeInfo;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_CONNECTIONS: u32 = 4;
/// 连接池上限的硬顶：边缘设备内存有限，面板填错不能把进程拖死。
const MAX_CONNECTIONS_CAP: u32 = 64;

/// 连接池参数：面板上的 `maxConns` / `acquireTimeoutMs` 经 `options` 下到这里，
/// 缺省值与上限都在此处收口，节点侧只负责传用户填的值。
///
/// 这两个键参与池缓存的键：改了池大小必须建新池才生效，旧池留在表里自然老化
/// （`reset_connections` 或断连重连时整体清空）。
#[cfg(any(feature = "postgres", feature = "mysql"))]
fn pool_limits(cfg: &DatabaseConnectionConfig) -> (u32, Duration, String) {
    let max = cfg
        .option_or("maxConns", "")
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|n| *n > 0)
        .map(|n| n.min(MAX_CONNECTIONS_CAP))
        .unwrap_or(MAX_CONNECTIONS);
    let acquire_ms = cfg
        .option_or("acquireTimeoutMs", "")
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|ms| *ms >= 100)
        .map(|ms| ms.min(600_000))
        .unwrap_or(ACQUIRE_TIMEOUT.as_millis() as u64);
    let key = format!("{max}#{acquire_ms}");
    (max, Duration::from_millis(acquire_ms), key)
}

/// 把一列的值转成 JSON。类型名决定解码方式，解不出时退化为文本。
macro_rules! decode_cell {
    ($row:expr, $name:expr, $tname:expr) => {{
        let row = &$row;
        let name: &str = $name;
        let t: String = $tname;
        let t = t.as_str();
        if t.contains("BYTEA") || t.contains("BLOB") || t.contains("BINARY") || t == "BIT" {
            match row.try_get::<Option<Vec<u8>>, _>(name) {
                Ok(Some(v)) => Value::String(String::from_utf8_lossy(&v).to_string()),
                _ => Value::Null,
            }
        } else if t.contains("BOOL") {
            match row.try_get::<Option<bool>, _>(name) {
                Ok(Some(v)) => Value::from(v),
                _ => Value::Null,
            }
        } else if t.contains("INT") && !t.contains("POINT") {
            match row.try_get::<Option<i64>, _>(name) {
                Ok(Some(v)) => Value::from(v),
                _ => Value::Null,
            }
        } else if t.contains("FLOAT")
            || t.contains("DOUBLE")
            || t.contains("REAL")
            || t.contains("NUMERIC")
            || t.contains("DECIMAL")
            || t.contains("MONEY")
        {
            match row.try_get::<Option<f64>, _>(name) {
                Ok(Some(v)) => Value::from(v),
                _ => Value::Null,
            }
        } else if t.contains("TIMESTAMP") || t.starts_with("DATETIME") {
            if let Ok(Some(v)) = row.try_get::<Option<chrono::NaiveDateTime>, _>(name) {
                Value::String(v.format("%Y-%m-%dT%H:%M:%S%.f").to_string())
            } else if let Ok(Some(v)) = row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>(name)
            {
                Value::String(v.to_rfc3339())
            } else {
                Value::Null
            }
        } else if t == "DATE" {
            match row.try_get::<Option<chrono::NaiveDate>, _>(name) {
                Ok(Some(v)) => Value::String(v.format("%Y-%m-%d").to_string()),
                _ => Value::Null,
            }
        } else if t == "TIME" {
            match row.try_get::<Option<chrono::NaiveTime>, _>(name) {
                Ok(Some(v)) => Value::String(v.format("%H:%M:%S%.f").to_string()),
                _ => Value::Null,
            }
        } else if t.contains("JSON") {
            match row.try_get::<Option<Value>, _>(name) {
                Ok(Some(v)) => v,
                _ => Value::Null,
            }
        } else if let Ok(Some(v)) = row.try_get::<Option<uuid::Uuid>, _>(name) {
            Value::String(v.to_string())
        } else if let Ok(Some(v)) = row.try_get::<Option<String>, _>(name) {
            Value::String(v)
        } else if let Ok(Some(v)) = row.try_get::<Option<Vec<u8>>, _>(name) {
            Value::String(String::from_utf8_lossy(&v).to_string())
        } else {
            Value::Null
        }
    }};
}

macro_rules! json_cell {
    ($row:expr, $col:expr) => {{
        let row = &$row;
        let col = $col;
        decode_cell!(row, col.name(), col.type_info().name().to_ascii_uppercase())
    }};
}

macro_rules! first_cell {
    ($row:expr) => {{
        let row = &$row;
        match row.columns().first() {
            Some(col) => json_cell!(*row, col),
            None => Value::Null,
        }
    }};
}

/// 行集 → QueryOutcome（列名来自首行，空结果集没有列名可读）。
macro_rules! read_outcome {
    ($rows:expr, $engine:literal) => {{
        let rows = $rows;
        let columns: Vec<String> = rows
            .first()
            .map(|row| row.columns().iter().map(|c| c.name().to_string()).collect())
            .unwrap_or_default();
        let mut out_rows: Vec<Value> = Vec::with_capacity(rows.len());
        for row in &rows {
            let mut obj = serde_json::Map::with_capacity(columns.len());
            for col in row.columns() {
                let value = json_cell!(row, col);
                obj.insert(col.name().to_string(), value);
            }
            out_rows.push(Value::Object(obj));
        }
        let affected = out_rows.len() as u64;
        Ok(QueryOutcome {
            engine: $engine.to_string(),
            columns,
            rows: out_rows,
            rows_affected: affected,
        })
    }};
}

/// JSON 参数 → 驱动绑定值。类型明确的按原类型绑，其余对象/数组退化为 JSON 文本。
macro_rules! push_bind_json {
    ($builder:expr, $value:expr) => {{
        match $value {
            Value::Null => {
                $builder.push_bind(Option::<String>::None);
            }
            Value::Bool(b) => {
                $builder.push_bind(*b);
            }
            Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    $builder.push_bind(i);
                } else if let Some(f) = n.as_f64() {
                    $builder.push_bind(f);
                } else {
                    $builder.push_bind(Option::<String>::None);
                }
            }
            Value::String(s) => {
                $builder.push_bind(s.clone());
            }
            other => {
                $builder.push_bind(other.to_string());
            }
        }
    }};
}

/// 一条语句的执行体：无参数走 `query(sql)`，有参数走 QueryBuilder 服务端绑定
/// （`?` 占位由驱动换成各自方言的占位符，绝不拼接字符串）。
macro_rules! sql_execute {
    ($dialect:ty, $pool:expr, $sql:expr, $params:expr, $engine:literal) => {{
        let sql: &str = $sql;
        let params: &[Value] = $params;
        let pool = $pool;
        if params.is_empty() {
            if is_read_statement(sql) {
                let rows = query(sql)
                    .fetch_all(&pool)
                    .await
                    .map_err(|e| DbError::Query(format!("{sql}: {e}")))?;
                read_outcome!(rows, $engine)
            } else {
                let result = query(sql)
                    .execute(&pool)
                    .await
                    .map_err(|e| DbError::Query(format!("{sql}: {e}")))?;
                Ok(QueryOutcome::affected($engine, result.rows_affected()))
            }
        } else {
            let (segments, placeholders) = crate::split_placeholders(sql);
            if placeholders != params.len() {
                return Err(DbError::Config(format!(
                    "语句占位符 {placeholders} 个，实际参数 {} 个",
                    params.len()
                )));
            }
            let mut builder = sqlx_core::query_builder::QueryBuilder::<$dialect>::new("");
            for (idx, seg) in segments.iter().enumerate() {
                builder.push(seg.as_str());
                if let Some(value) = params.get(idx) {
                    push_bind_json!(&mut builder, value);
                }
            }
            let mut builder = builder;
            let built = builder.build();
            if is_read_statement(sql) {
                let rows = built
                    .fetch_all(&pool)
                    .await
                    .map_err(|e| DbError::Query(format!("{sql}: {e}")))?;
                read_outcome!(rows, $engine)
            } else {
                let result = built
                    .execute(&pool)
                    .await
                    .map_err(|e| DbError::Query(format!("{sql}: {e}")))?;
                Ok(QueryOutcome::affected($engine, result.rows_affected()))
            }
        }
    }};
}

/// 清空缓存的连接池。调用方在遇到连接类错误后调用，下次执行会重建。
pub async fn reset_connections() {
    #[cfg(feature = "postgres")]
    {
        let drained: Vec<sqlx_postgres::PgPool> = match pg_pools().lock() {
            Ok(mut guard) => guard.drain().map(|(_, pool)| pool).collect(),
            Err(e) => {
                let mut guard = e.into_inner();
                guard.drain().map(|(_, pool)| pool).collect()
            }
        };
        for pool in drained {
            pool.close().await;
        }
    }
    #[cfg(feature = "mysql")]
    {
        let drained: Vec<sqlx_mysql::MySqlPool> = match mysql_pools().lock() {
            Ok(mut guard) => guard.drain().map(|(_, pool)| pool).collect(),
            Err(e) => {
                let mut guard = e.into_inner();
                guard.drain().map(|(_, pool)| pool).collect()
            }
        };
        for pool in drained {
            pool.close().await;
        }
    }
}

// ---------------------------------------------------------------- PostgreSQL

#[cfg(feature = "postgres")]
fn pg_pools() -> &'static Mutex<HashMap<String, sqlx_postgres::PgPool>> {
    static POOLS: OnceLock<Mutex<HashMap<String, sqlx_postgres::PgPool>>> = OnceLock::new();
    POOLS.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(feature = "postgres")]
async fn pg_pool(cfg: &DatabaseConnectionConfig) -> Result<sqlx_postgres::PgPool, DbError> {
    let (max_conns, acquire_timeout, limits) = pool_limits(cfg);
    let connect_url = cfg.postgres_url();
    let url = format!("{connect_url}|{limits}");
    {
        let guard = match pg_pools().lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        if let Some(pool) = guard.get(&url) {
            return Ok(pool.clone());
        }
    }
    let pool = sqlx_postgres::PgPoolOptions::new()
        .max_connections(max_conns)
        .acquire_timeout(acquire_timeout)
        .connect(&connect_url)
        .await
        .map_err(|e| DbError::Connect(format!("{}: {e}", cfg.describe())))?;
    {
        let mut guard = match pg_pools().lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        guard.insert(url, pool.clone());
    }
    Ok(pool)
}

#[cfg(feature = "postgres")]
pub async fn test_postgres(
    cfg: &DatabaseConnectionConfig,
    test_query: Option<&str>,
) -> Result<Value, DbError> {
    let pool = pg_pool(cfg).await?;
    let sql = test_query.unwrap_or("SELECT 1");
    let row = query(sql)
        .fetch_one(&pool)
        .await
        .map_err(|e| DbError::Query(format!("{sql}: {e}")))?;
    Ok(serde_json::json!({
        "result": first_cell!(row),
        "engine": "postgresql"
    }))
}

#[cfg(feature = "postgres")]
pub async fn execute_postgres(
    cfg: &DatabaseConnectionConfig,
    sql: &str,
) -> Result<QueryOutcome, DbError> {
    execute_postgres_params(cfg, sql, &[]).await
}

#[cfg(feature = "postgres")]
pub async fn execute_postgres_params(
    cfg: &DatabaseConnectionConfig,
    sql: &str,
    params: &[Value],
) -> Result<QueryOutcome, DbError> {
    let pool = pg_pool(cfg).await?;
    sql_execute!(sqlx_postgres::Postgres, pool, sql, params, "postgresql")
}

// ---------------------------------------------------------------- MySQL

#[cfg(feature = "mysql")]
fn mysql_pools() -> &'static Mutex<HashMap<String, sqlx_mysql::MySqlPool>> {
    static POOLS: OnceLock<Mutex<HashMap<String, sqlx_mysql::MySqlPool>>> = OnceLock::new();
    POOLS.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(feature = "mysql")]
async fn mysql_pool(cfg: &DatabaseConnectionConfig) -> Result<sqlx_mysql::MySqlPool, DbError> {
    let (max_conns, acquire_timeout, limits) = pool_limits(cfg);
    let connect_url = cfg.mysql_url();
    let url = format!("{connect_url}|{limits}");
    {
        let guard = match mysql_pools().lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        if let Some(pool) = guard.get(&url) {
            return Ok(pool.clone());
        }
    }
    let pool = sqlx_mysql::MySqlPoolOptions::new()
        .max_connections(max_conns)
        .acquire_timeout(acquire_timeout)
        .connect(&connect_url)
        .await
        .map_err(|e| DbError::Connect(format!("{}: {e}", cfg.describe())))?;
    {
        let mut guard = match mysql_pools().lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        guard.insert(url, pool.clone());
    }
    Ok(pool)
}

#[cfg(feature = "mysql")]
pub async fn test_mysql(
    cfg: &DatabaseConnectionConfig,
    test_query: Option<&str>,
) -> Result<Value, DbError> {
    let pool = mysql_pool(cfg).await?;
    let sql = test_query.unwrap_or("SELECT 1");
    let row = query(sql)
        .fetch_one(&pool)
        .await
        .map_err(|e| DbError::Query(format!("{sql}: {e}")))?;
    Ok(serde_json::json!({
        "result": first_cell!(row),
        "engine": "mysql"
    }))
}

#[cfg(feature = "mysql")]
pub async fn execute_mysql(
    cfg: &DatabaseConnectionConfig,
    sql: &str,
) -> Result<QueryOutcome, DbError> {
    execute_mysql_params(cfg, sql, &[]).await
}

#[cfg(feature = "mysql")]
pub async fn execute_mysql_params(
    cfg: &DatabaseConnectionConfig,
    sql: &str,
    params: &[Value],
) -> Result<QueryOutcome, DbError> {
    let pool = mysql_pool(cfg).await?;
    sql_execute!(sqlx_mysql::MySql, pool, sql, params, "mysql")
}
#[cfg(all(test, any(feature = "postgres", feature = "mysql")))]
mod tests {
    use super::*;

    fn cfg(options: &[(&str, &str)]) -> DatabaseConnectionConfig {
        let mut base = DatabaseConnectionConfig::default();
        base.options = options
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        base
    }

    #[test]
    fn pool_limits_default_when_unset() {
        let (max, acquire, limits) = pool_limits(&cfg(&[]));
        assert_eq!(max, MAX_CONNECTIONS);
        assert_eq!(acquire, ACQUIRE_TIMEOUT);
        assert_eq!(limits, "4#10000");
    }

    #[test]
    fn pool_limits_follow_options_and_clamp() {
        let (max, acquire, limits) = pool_limits(&cfg(&[
            ("maxConns", "8"),
            ("acquireTimeoutMs", "2500"),
        ]));
        assert_eq!(max, 8);
        assert_eq!(acquire, Duration::from_millis(2_500));
        assert_eq!(limits, "8#2500", "池参数要进缓存键，否则改大改小都不生效");

        // 越界与脏值都收口到安全区，不把进程拖死
        assert_eq!(pool_limits(&cfg(&[("maxConns", "9999")])).0, MAX_CONNECTIONS_CAP);
        assert_eq!(pool_limits(&cfg(&[("maxConns", "0")])).0, MAX_CONNECTIONS);
        assert_eq!(pool_limits(&cfg(&[("maxConns", "abc")])).0, MAX_CONNECTIONS);
        assert_eq!(pool_limits(&cfg(&[("acquireTimeoutMs", "10")])).1, ACQUIRE_TIMEOUT);
        assert_eq!(
            pool_limits(&cfg(&[("acquireTimeoutMs", "99999999")])).1,
            Duration::from_millis(600_000)
        );
    }
}
