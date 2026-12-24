//! 数据库驱动共享模块。
//!
//! 两条入口：`test_connection` 供编辑器做连通性检查，`execute_sql` 供流程节点做真实读写。
//! 同一份实现同时被主应用命令面与 flow-engine 执行体复用，避免「编辑器能测、网关不能写」的错位。

use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

pub mod config;
pub mod error;

#[cfg(feature = "http-sql")]
mod http_sql;
#[cfg(any(feature = "postgres", feature = "mysql"))]
mod sql;
#[cfg(feature = "sqlite")]
mod sqlite;
#[cfg(feature = "redis")]
pub mod redis;
#[cfg(feature = "mongodb")]
pub mod mongo;
#[cfg(feature = "http-sql")]
pub mod tsdb;
#[cfg(all(feature = "s3", feature = "http-sql"))]
pub mod s3;
#[cfg(any(
    all(feature = "sqlite", feature = "postgres"),
    feature = "redis",
    feature = "mongodb"
))]
pub mod stream;

pub use config::{DatabaseConnectionConfig, DatabaseType, GreptimeDBConnectionMode};
pub use error::DbError;

#[cfg(feature = "redis")]
pub use redis::{command as redis_command, publish as redis_publish, subscribe as redis_subscribe, Subscription as RedisSubscription};
#[cfg(feature = "mongodb")]
pub use mongo::{change_stream as mongo_change_stream, write_documents as mongo_write_documents, ChangeStream, WriteOp as MongoWriteOp, WriteReceipt};
#[cfg(feature = "http-sql")]
pub use tsdb::{FieldValue, LinePoint, Precision, TsWriteOutcome};
#[cfg(all(feature = "s3", feature = "http-sql"))]
pub use s3::{put_object, PutOutcome, S3Target};
#[cfg(any(
    all(feature = "sqlite", feature = "postgres"),
    feature = "redis",
    feature = "mongodb"
))]
pub use stream::{open as open_stream, StreamEvent, StreamSession, StreamSpec};

/// 一次执行的结果。列名与行集平铺，便于下游表格与解析节点直接消费。
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryOutcome {
    pub engine: String,
    pub columns: Vec<String>,
    pub rows: Vec<Value>,
    pub rows_affected: u64,
}

impl QueryOutcome {
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// 写入类结果：没有行集，只有影响行数。
    pub fn affected(engine: &str, rows_affected: u64) -> Self {
        Self {
            engine: engine.to_string(),
            columns: Vec::new(),
            rows: Vec::new(),
            rows_affected,
        }
    }
}

/// 语句是否属于读取类。读取走取行集，写入走影响行数，两条路径在同一入口内分流。
pub fn is_read_statement(sql: &str) -> bool {
    let mut s = sql.trim_start();
    // 跳过前导行注释与块注释，避免注释开头的语句被误判。
    loop {
        if let Some(rest) = s.strip_prefix("--") {
            s = match rest.find('\n') {
                Some(i) => rest[i + 1..].trim_start(),
                None => "",
            };
            continue;
        }
        if let Some(rest) = s.strip_prefix("/*") {
            s = match rest.find("*/") {
                Some(i) => rest[i + 2..].trim_start(),
                None => "",
            };
            continue;
        }
        break;
    }
    let head: String = s
        .chars()
        .take(12)
        .collect::<String>()
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    matches!(
        head.as_str(),
        "SELECT" | "WITH" | "SHOW" | "DESC" | "DESCRIBE" | "EXPLAIN" | "PRAGMA" | "VALUES" | "TABLE"
    )
}

/// 把语句切成「占位符之间的文本段」，并返回占位符个数。
///
/// 占位符统一写作 `?`（sqlite/pg/mysql 都是可移植写法，pg 由驱动换成 `$n`）。
/// 单引号与双引号内的 `?` 属于字面量，不计占位符；反斜杠转义的引号不透出。
pub fn split_placeholders(sql: &str) -> (Vec<String>, usize) {
    let mut segments: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut count = 0usize;
    let mut prev: Option<char> = None;
    for ch in sql.chars() {
        let escaped = prev == Some('\\');
        match ch {
            '\'' if !in_double && !escaped => {
                in_single = !in_single;
                current.push(ch);
            }
            '"' if !in_single && !escaped => {
                in_double = !in_double;
                current.push(ch);
            }
            '?' if !in_single && !in_double => {
                segments.push(std::mem::take(&mut current));
                count += 1;
            }
            _ => current.push(ch),
        }
        prev = Some(ch);
    }
    if count == 0 {
        return (vec![sql.to_string()], 0);
    }
    segments.push(current);
    (segments, count)
}

/// 把 JSON 参数渲染成行内字面量，供没有服务端绑定协议的通路（GreptimeDB / ClickHouse 的
/// HTTP 端点）使用。字符串按单引号包裹并把 `'` 与 `\` 转义——**这是显式记录的降级路径**：
/// 只有 HTTP SQL 端点没有参数协议，SQL 协议族一律走服务端绑定，不做字符串拼接。
pub fn render_literals(sql: &str, params: &[Value]) -> Result<String, DbError> {
    let (segments, placeholders) = split_placeholders(sql);
    if placeholders != params.len() {
        return Err(DbError::Config(format!(
            "语句占位符 {placeholders} 个，实际参数 {} 个",
            params.len()
        )));
    }
    let mut out = String::with_capacity(sql.len() + params.len() * 8);
    for (idx, seg) in segments.iter().enumerate() {
        out.push_str(seg);
        let Some(value) = params.get(idx) else { break };
        out.push_str(&literal_of(value));
    }
    Ok(out)
}

fn literal_of(value: &Value) -> String {
    match value {
        Value::Null => "NULL".to_string(),
        Value::Bool(b) => {
            if *b {
                "TRUE".to_string()
            } else {
                "FALSE".to_string()
            }
        }
        Value::Number(n) => n.to_string(),
        Value::String(s) => format!("'{}'", s.replace('\\', "\\\\").replace('\'', "''")),
        other => format!("'{}'", other.to_string().replace('\'', "''")),
    }
}

/// 连通性检查。`test_query` 为空时按库型选择一条低成本语句。
pub async fn test_connection(
    cfg: &DatabaseConnectionConfig,
    test_query: Option<&str>,
) -> Result<Value, DbError> {
    match cfg.db_type {
        DatabaseType::Sqlite => {
            #[cfg(feature = "sqlite")]
            {
                return sqlite::test(cfg, test_query).await;
            }
            #[cfg(not(feature = "sqlite"))]
            return Err(DbError::FeatureDisabled(
                "当前构建未启用本地文件库驱动（sqlite）".to_string(),
            ));
        }
        DatabaseType::Postgresql => {
            #[cfg(feature = "postgres")]
            {
                return sql::test_postgres(cfg, test_query).await;
            }
            #[cfg(not(feature = "postgres"))]
            return Err(DbError::FeatureDisabled(
                "当前构建未启用 PostgreSQL 驱动（postgres）".to_string(),
            ));
        }
        DatabaseType::Mysql => {
            #[cfg(feature = "mysql")]
            {
                return sql::test_mysql(cfg, test_query).await;
            }
            #[cfg(not(feature = "mysql"))]
            return Err(DbError::FeatureDisabled(
                "当前构建未启用 MySQL 驱动（mysql）".to_string(),
            ));
        }
        DatabaseType::GreptimeDB => {
            let mode = cfg.mode();
            match mode {
                GreptimeDBConnectionMode::Postgresql => {
                    #[cfg(feature = "postgres")]
                    {
                        return sql::test_postgres(cfg, test_query).await;
                    }
                    #[cfg(not(feature = "postgres"))]
                    return Err(DbError::FeatureDisabled(
                        "当前构建未启用 PostgreSQL 驱动，GreptimeDB 的 PostgreSQL 模式不可用"
                            .to_string(),
                    ));
                }
                GreptimeDBConnectionMode::Mysql => {
                    #[cfg(feature = "mysql")]
                    {
                        return sql::test_mysql(cfg, test_query).await;
                    }
                    #[cfg(not(feature = "mysql"))]
                    return Err(DbError::FeatureDisabled(
                        "当前构建未启用 MySQL 驱动，GreptimeDB 的 MySQL 模式不可用".to_string(),
                    ));
                }
                GreptimeDBConnectionMode::HttpSql | GreptimeDBConnectionMode::HttpPromql => {
                    #[cfg(feature = "http-sql")]
                    {
                        return http_sql::test_greptime(cfg, test_query).await;
                    }
                    #[cfg(not(feature = "http-sql"))]
                    return Err(DbError::FeatureDisabled(
                        "当前构建未启用 HTTP 协议族驱动（http-sql）".to_string(),
                    ));
                }
            }
        }
        DatabaseType::ClickHouse => {
            #[cfg(feature = "http-sql")]
            {
                return http_sql::test_clickhouse(cfg).await;
            }
            #[cfg(not(feature = "http-sql"))]
            return Err(DbError::FeatureDisabled(
                "当前构建未启用 HTTP 协议族驱动（http-sql）".to_string(),
            ));
        }
        DatabaseType::InfluxDB => {
            #[cfg(feature = "http-sql")]
            {
                return http_sql::test_influx(cfg).await;
            }
            #[cfg(not(feature = "http-sql"))]
            return Err(DbError::FeatureDisabled(
                "当前构建未启用 HTTP 协议族驱动（http-sql）".to_string(),
            ));
        }
        DatabaseType::Redis => {
            #[cfg(feature = "redis")]
            {
                return redis::test(cfg).await;
            }
            #[cfg(not(feature = "redis"))]
            return Err(DbError::FeatureDisabled(
                "当前构建未启用缓存通路驱动（redis）".to_string(),
            ));
        }
        DatabaseType::Mongodb => {
            #[cfg(feature = "mongodb")]
            {
                return mongo::test(cfg).await;
            }
            #[cfg(not(feature = "mongodb"))]
            return Err(DbError::FeatureDisabled(
                "当前构建未启用文档库驱动（mongodb）".to_string(),
            ));
        }
        DatabaseType::S3 => {
            #[cfg(all(feature = "s3", feature = "http-sql"))]
            {
                return s3::test(cfg).await;
            }
            #[cfg(not(all(feature = "s3", feature = "http-sql")))]
            return Err(DbError::FeatureDisabled(
                "当前构建未启用对象存储通路驱动（s3）".to_string(),
            ));
        }
    }
}

/// 执行一条语句。读取返回行集，写入返回影响行数。
pub async fn execute_sql(
    cfg: &DatabaseConnectionConfig,
    sql: &str,
) -> Result<QueryOutcome, DbError> {
    if sql.trim().is_empty() {
        return Err(DbError::Config("语句为空".to_string()));
    }
    match cfg.db_type {
        DatabaseType::Sqlite => {
            #[cfg(feature = "sqlite")]
            {
                return sqlite::execute(cfg, sql).await;
            }
            #[cfg(not(feature = "sqlite"))]
            return Err(DbError::FeatureDisabled(
                "当前构建未启用本地文件库驱动（sqlite）".to_string(),
            ));
        }
        DatabaseType::Postgresql => {
            #[cfg(feature = "postgres")]
            {
                return sql::execute_postgres(cfg, sql).await;
            }
            #[cfg(not(feature = "postgres"))]
            return Err(DbError::FeatureDisabled(
                "当前构建未启用 PostgreSQL 驱动（postgres）".to_string(),
            ));
        }
        DatabaseType::Mysql => {
            #[cfg(feature = "mysql")]
            {
                return sql::execute_mysql(cfg, sql).await;
            }
            #[cfg(not(feature = "mysql"))]
            return Err(DbError::FeatureDisabled(
                "当前构建未启用 MySQL 驱动（mysql）".to_string(),
            ));
        }
        DatabaseType::GreptimeDB => match cfg.mode() {
            GreptimeDBConnectionMode::Postgresql => {
                #[cfg(feature = "postgres")]
                {
                    return sql::execute_postgres(cfg, sql).await;
                }
                #[cfg(not(feature = "postgres"))]
                return Err(DbError::FeatureDisabled(
                    "当前构建未启用 PostgreSQL 驱动，GreptimeDB 的 PostgreSQL 模式不可用"
                        .to_string(),
                ));
            }
            GreptimeDBConnectionMode::Mysql => {
                #[cfg(feature = "mysql")]
                {
                    return sql::execute_mysql(cfg, sql).await;
                }
                #[cfg(not(feature = "mysql"))]
                return Err(DbError::FeatureDisabled(
                    "当前构建未启用 MySQL 驱动，GreptimeDB 的 MySQL 模式不可用".to_string(),
                ));
            }
            GreptimeDBConnectionMode::HttpSql | GreptimeDBConnectionMode::HttpPromql => {
                #[cfg(feature = "http-sql")]
                {
                    return http_sql::execute_greptime(cfg, sql).await;
                }
                #[cfg(not(feature = "http-sql"))]
                return Err(DbError::FeatureDisabled(
                    "当前构建未启用 HTTP 协议族驱动（http-sql）".to_string(),
                ));
            }
        },
        DatabaseType::ClickHouse => {
            #[cfg(feature = "http-sql")]
            {
                return http_sql::execute_clickhouse(cfg, sql).await;
            }
            #[cfg(not(feature = "http-sql"))]
            return Err(DbError::FeatureDisabled(
                "当前构建未启用 HTTP 协议族驱动（http-sql）".to_string(),
            ));
        }
        DatabaseType::InfluxDB => Err(DbError::Unsupported(
            "InfluxDB 的查询请走 Flux 接口；写入与批量读回请用 idaq-tsdb-write / idaq-db-stream 节点".to_string(),
        )),
        // Redis 与 MongoDB 不是 SQL 协议族，SQL 入口只承担连通性检查（见 test_connection）。
        // 命令式读写走各自的通路：idaq-redis-cmd / idaq-mongo-write / idaq-db-stream。
        DatabaseType::Redis => Err(DbError::Unsupported(
            "Redis 不支持 SQL 语句：读写请用 idaq-redis-cmd 节点，订阅请用 idaq-db-stream 节点".to_string(),
        )),
        DatabaseType::Mongodb => Err(DbError::Unsupported(
            "MongoDB 不支持 SQL 语句：写入请用 idaq-mongo-write 节点，变更订阅请用 idaq-db-stream 节点".to_string(),
        )),
        DatabaseType::S3 => Err(DbError::Unsupported(
            "S3 对象存储不支持 SQL 语句：上传请用 idaq-s3-put 节点".to_string(),
        )),
    }
}

/// 带超时的执行。流程节点必须给每次外部调用独立的超时，否则一条慢语句会拖住整条采集链。
pub async fn execute_sql_with_timeout(
    cfg: &DatabaseConnectionConfig,
    sql: &str,
    timeout: Duration,
) -> Result<QueryOutcome, DbError> {
    match tokio::time::timeout(timeout, execute_sql(cfg, sql)).await {
        Ok(result) => result,
        Err(_) => Err(DbError::Timeout(timeout.as_millis() as u64)),
    }
}

/// 带参数执行一条语句：`sql` 里用 `?` 占位，参数按顺序绑定。
///
/// 绑定而不是拼接：sqlite 走 rusqlite 绑定，PostgreSQL/MySQL 走 sqlx 绑定；只有
/// GreptimeDB/ClickHouse 的 HTTP 端点没有参数协议，退化为转义字面量（见 [`render_literals`]）。
pub async fn execute_sql_params(
    cfg: &DatabaseConnectionConfig,
    sql: &str,
    params: &[Value],
) -> Result<QueryOutcome, DbError> {
    if sql.trim().is_empty() {
        return Err(DbError::Config("语句为空".to_string()));
    }
    if params.is_empty() {
        return execute_sql(cfg, sql).await;
    }
    // 占位符与参数数量先对齐，否则驱动只会报一条含糊的「参数个数不对」。
    let (_, placeholders) = split_placeholders(sql);
    if placeholders != params.len() {
        return Err(DbError::Config(format!(
            "语句占位符 {placeholders} 个，实际参数 {} 个",
            params.len()
        )));
    }
    match cfg.db_type {
        DatabaseType::Sqlite => {
            #[cfg(feature = "sqlite")]
            {
                return sqlite::execute_params(cfg, sql, params).await;
            }
            #[cfg(not(feature = "sqlite"))]
            return Err(DbError::FeatureDisabled(
                "当前构建未启用本地文件库驱动（sqlite）".to_string(),
            ));
        }
        DatabaseType::Postgresql => {
            #[cfg(feature = "postgres")]
            {
                return sql::execute_postgres_params(cfg, sql, params).await;
            }
            #[cfg(not(feature = "postgres"))]
            return Err(DbError::FeatureDisabled(
                "当前构建未启用 PostgreSQL 驱动（postgres）".to_string(),
            ));
        }
        DatabaseType::Mysql => {
            #[cfg(feature = "mysql")]
            {
                return sql::execute_mysql_params(cfg, sql, params).await;
            }
            #[cfg(not(feature = "mysql"))]
            return Err(DbError::FeatureDisabled(
                "当前构建未启用 MySQL 驱动（mysql）".to_string(),
            ));
        }
        DatabaseType::GreptimeDB => match cfg.mode() {
            GreptimeDBConnectionMode::Postgresql => {
                #[cfg(feature = "postgres")]
                {
                    return sql::execute_postgres_params(cfg, sql, params).await;
                }
                #[cfg(not(feature = "postgres"))]
                return Err(DbError::FeatureDisabled(
                    "当前构建未启用 PostgreSQL 驱动，GreptimeDB 的 PostgreSQL 模式不可用".to_string(),
                ));
            }
            GreptimeDBConnectionMode::Mysql => {
                #[cfg(feature = "mysql")]
                {
                    return sql::execute_mysql_params(cfg, sql, params).await;
                }
                #[cfg(not(feature = "mysql"))]
                return Err(DbError::FeatureDisabled(
                    "当前构建未启用 MySQL 驱动，GreptimeDB 的 MySQL 模式不可用".to_string(),
                ));
            }
            GreptimeDBConnectionMode::HttpSql | GreptimeDBConnectionMode::HttpPromql => {
                #[cfg(feature = "http-sql")]
                {
                    return http_sql::execute_greptime_params(cfg, sql, params).await;
                }
                #[cfg(not(feature = "http-sql"))]
                return Err(DbError::FeatureDisabled(
                    "当前构建未启用 HTTP 协议族驱动（http-sql）".to_string(),
                ));
            }
        },
        DatabaseType::ClickHouse => {
            #[cfg(feature = "http-sql")]
            {
                return http_sql::execute_clickhouse_params(cfg, sql, params).await;
            }
            #[cfg(not(feature = "http-sql"))]
            return Err(DbError::FeatureDisabled(
                "当前构建未启用 HTTP 协议族驱动（http-sql）".to_string(),
            ));
        }
        DatabaseType::InfluxDB => Err(DbError::Unsupported(
            "InfluxDB 的查询请走 Flux 接口；写入与批量读回请用 idaq-tsdb-write / idaq-db-stream 节点".to_string(),
        )),
        DatabaseType::Redis => Err(DbError::Unsupported(
            "Redis 不支持 SQL 语句：读写请用 idaq-redis-cmd 节点，订阅请用 idaq-db-stream 节点".to_string(),
        )),
        DatabaseType::Mongodb => Err(DbError::Unsupported(
            "MongoDB 不支持 SQL 语句：写入请用 idaq-mongo-write 节点，变更订阅请用 idaq-db-stream 节点".to_string(),
        )),
        DatabaseType::S3 => Err(DbError::Unsupported(
            "S3 对象存储不支持 SQL 语句：上传请用 idaq-s3-put 节点".to_string(),
        )),
    }
}

/// 带参数 + 带超时。流程节点里每次外部调用都必须独立超时，慢语句不能拖住采集链。
pub async fn execute_sql_params_with_timeout(
    cfg: &DatabaseConnectionConfig,
    sql: &str,
    params: &[Value],
    timeout: Duration,
) -> Result<QueryOutcome, DbError> {
    match tokio::time::timeout(timeout, execute_sql_params(cfg, sql, params)).await {
        Ok(result) => result,
        Err(_) => Err(DbError::Timeout(timeout.as_millis() as u64)),
    }
}

/// 清空缓存的连接池。遇到连接类错误后由调用方触发，下次执行会重建池。
pub async fn reset_connections() {
    #[cfg(any(feature = "postgres", feature = "mysql"))]
    sql::reset_connections().await;
    #[cfg(feature = "redis")]
    redis::reset().await;
}

pub async fn test_connection_with_timeout(
    cfg: &DatabaseConnectionConfig,
    test_query: Option<&str>,
    timeout: Duration,
) -> Result<Value, DbError> {
    match tokio::time::timeout(timeout, test_connection(cfg, test_query)).await {
        Ok(result) => result,
        Err(_) => Err(DbError::Timeout(timeout.as_millis() as u64)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_statements_are_recognized() {
        for sql in [
            "SELECT 1",
            "  select * from t",
            "-- 注释\nSELECT 1",
            "/* 说明 */ show tables",
            "WITH x AS (SELECT 1) SELECT * FROM x",
            "PRAGMA table_info(t)",
            "DESC meter",
        ] {
            assert!(is_read_statement(sql), "应判定为读取: {sql}");
        }
        for sql in [
            "INSERT INTO t VALUES (1)",
            "update t set a = 1",
            "DELETE FROM t",
            "CREATE TABLE t (a int)",
            "DROP TABLE t",
        ] {
            assert!(!is_read_statement(sql), "应判定为写入: {sql}");
        }
    }

    #[tokio::test]
    async fn empty_sql_is_rejected() {
        let cfg = DatabaseConnectionConfig::default();
        let err = execute_sql(&cfg, "   ").await.expect_err("空语句应报错");
        assert!(matches!(err, DbError::Config(_)));
    }

    #[test]
    fn placeholders_split_outside_quotes() {
        let (segs, n) = split_placeholders("INSERT INTO t (a,b,c) VALUES (?, ?, ?)");
        assert_eq!(n, 3);
        assert_eq!(segs.len(), 4, "n 个占位符必须切出 n+1 段");
        assert_eq!(segs[0], "INSERT INTO t (a,b,c) VALUES (");
        assert_eq!(segs[1], ", ");
        assert_eq!(segs[3], ")");

        // 引号里的问号不是占位符
        let (segs, n) = split_placeholders("SELECT '?' AS q, \"?\" AS r, 1");
        assert_eq!(n, 0);
        assert_eq!(segs, vec!["SELECT '?' AS q, \"?\" AS r, 1"]);

        // 引号内的占位符与真占位符混排
        let (segs, n) = split_placeholders("SELECT * FROM t WHERE a = '?' AND b = ?");
        assert_eq!(n, 1);
        assert_eq!(segs[0], "SELECT * FROM t WHERE a = '?' AND b = ");
    }

    #[test]
    fn literals_escape_strings_and_reject_count_mismatch() {
        let sql = "INSERT INTO t VALUES (?, ?, ?, ?)";
        let rendered = render_literals(
            sql,
            &[
                Value::from(1),
                Value::from(2.5),
                Value::String("it's".to_string()),
                Value::Null,
            ],
        )
        .expect("渲染失败");
        assert_eq!(
            rendered,
            "INSERT INTO t VALUES (1, 2.5, 'it''s', NULL)",
            "字符串必须转义单引号，数值与 NULL 直出"
        );

        let err = render_literals("SELECT ?", &[]).expect_err("数量不匹配应报错");
        assert!(matches!(err, DbError::Config(_)));
    }
}