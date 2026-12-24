//! 本地文件库驱动。网关现场常用、也是离线集成验证的落点。
//!
//! rusqlite 是同步实现，统一放进阻塞线程池执行，避免占用异步运行时线程。

use crate::config::DatabaseConnectionConfig;
use crate::error::DbError;
use crate::{is_read_statement, QueryOutcome};
use rusqlite::types::ValueRef;
use rusqlite::Connection;
use serde_json::Value;

/// 打开连接并跑一条低成本语句。语句为空时用 `SELECT 1`。
pub async fn test(cfg: &DatabaseConnectionConfig, test_query: Option<&str>) -> Result<Value, DbError> {
    let path = cfg.sqlite_path();
    let sql = test_query.unwrap_or("SELECT 1").to_string();
    let out = tokio::task::spawn_blocking(move || -> Result<Value, DbError> {
        let conn = open(&path)?;
        let mut stmt = conn
            .prepare(&sql)
            .map_err(|e| DbError::Query(format!("语句无法解析: {e}")))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| DbError::Query(format!("语句无法执行: {e}")))?;
        match rows
            .next()
            .map_err(|e| DbError::Query(format!("读取结果失败: {e}")))?
        {
            Some(row) => {
                let value = cell(&row, 0)
                    .map_err(|e| DbError::Query(format!("读取首列失败: {e}")))?;
                Ok(serde_json::json!({
                    "result": value,
                    "engine": "sqlite"
                }))
            }
            None => Ok(serde_json::json!({
                "result": Value::Null,
                "engine": "sqlite"
            })),
        }
    })
    .await
    .map_err(|e| DbError::Internal(format!("阻塞任务异常: {e}")))?;
    out
}

/// 执行一条语句：读取取行集，写入取影响行数。
pub async fn execute(cfg: &DatabaseConnectionConfig, sql: &str) -> Result<QueryOutcome, DbError> {
    let path = cfg.sqlite_path();
    let sql = sql.to_string();
    let out = tokio::task::spawn_blocking(move || -> Result<QueryOutcome, DbError> {
        let conn = open(&path)?;
        if is_read_statement(&sql) {
            read(&conn, &sql)
        } else {
            let affected = conn
                .execute(&sql, [])
                .map_err(|e| DbError::Query(format!("写入失败: {e}")))?;
            Ok(QueryOutcome::affected("sqlite", affected as u64))
        }
    })
    .await
    .map_err(|e| DbError::Internal(format!("阻塞任务异常: {e}")))?;
    out
}

fn open(path: &str) -> Result<Connection, DbError> {
    Connection::open(path).map_err(|e| DbError::Connect(format!("打开 {path} 失败: {e}")))
}

/// 带参数执行：`?` 占位，参数按序绑定（不做字符串拼接）。
pub async fn execute_params(
    cfg: &DatabaseConnectionConfig,
    sql: &str,
    params: &[Value],
) -> Result<QueryOutcome, DbError> {
    let (_, placeholders) = crate::split_placeholders(sql);
    if placeholders != params.len() {
        return Err(DbError::Config(format!(
            "语句占位符 {placeholders} 个，实际参数 {} 个",
            params.len()
        )));
    }
    let path = cfg.sqlite_path();
    let sql = sql.to_string();
    let values: Vec<rusqlite::types::Value> = params.iter().map(json_to_sql).collect();
    let out = tokio::task::spawn_blocking(move || -> Result<QueryOutcome, DbError> {
        let conn = open(&path)?;
        let bound = rusqlite::params_from_iter(values.iter());
        if is_read_statement(&sql) {
            read_with(&conn, &sql, bound)
        } else {
            let affected = conn
                .execute(&sql, bound)
                .map_err(|e| DbError::Query(format!("写入失败: {e}")))?;
            Ok(QueryOutcome::affected("sqlite", affected as u64))
        }
    })
    .await
    .map_err(|e| DbError::Internal(format!("阻塞任务异常: {e}")))?;
    out
}

/// JSON → sqlite 存储类别。布尔落成 0/1（SQLite 无布尔类型）。
fn json_to_sql(value: &Value) -> rusqlite::types::Value {
    use rusqlite::types::Value as Sq;
    match value {
        Value::Null => Sq::Null,
        Value::Bool(b) => Sq::Integer(i64::from(*b)),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Sq::Integer(i)
            } else if let Some(f) = n.as_f64() {
                Sq::Real(f)
            } else {
                Sq::Null
            }
        }
        Value::String(s) => Sq::Text(s.clone()),
        other => Sq::Text(other.to_string()),
    }
}

fn read(conn: &Connection, sql: &str) -> Result<QueryOutcome, DbError> {
    read_with(conn, sql, &[] as &[&dyn rusqlite::ToSql])
}

fn read_with(
    conn: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
) -> Result<QueryOutcome, DbError> {
    let mut stmt = conn
        .prepare(sql)
        .map_err(|e| DbError::Query(format!("语句无法解析: {e}")))?;
    let columns: Vec<String> = stmt
        .column_names()
        .iter()
        .map(|name| name.to_string())
        .collect();
    let mut cursor = stmt
        .query(params)
        .map_err(|e| DbError::Query(format!("查询失败: {e}")))?;
    let mut rows: Vec<Value> = Vec::new();
    loop {
        match cursor
            .next()
            .map_err(|e| DbError::Query(format!("读取结果失败: {e}")))?
        {
            Some(row) => {
                let mut obj = serde_json::Map::with_capacity(columns.len());
                for (idx, name) in columns.iter().enumerate() {
                    let value = cell(&row, idx)
                        .map_err(|e| DbError::Query(format!("读取列 {name} 失败: {e}")))?;
                    obj.insert(name.clone(), value);
                }
                rows.push(Value::Object(obj));
            }
            None => break,
        }
    }
    Ok(QueryOutcome {
        engine: "sqlite".to_string(),
        columns,
        rows_affected: rows.len() as u64,
        rows,
    })
}

/// 单格取值。字节列按 UTF-8 有损解码，保证 JSON 可承载。
fn cell(row: &rusqlite::Row<'_>, idx: usize) -> rusqlite::Result<Value> {
    Ok(match row.get_ref(idx)? {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(v) => Value::from(v),
        ValueRef::Real(v) => Value::from(v),
        ValueRef::Text(bytes) => Value::String(String::from_utf8_lossy(bytes).to_string()),
        ValueRef::Blob(bytes) => Value::String(String::from_utf8_lossy(bytes).to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DatabaseType;

    fn memory_cfg() -> DatabaseConnectionConfig {
        DatabaseConnectionConfig {
            db_type: DatabaseType::Sqlite,
            database: ":memory:".to_string(),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn write_then_read_roundtrip() {
        let dir = std::env::temp_dir().join(format!("db-driver-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("roundtrip.db");
        let _ = std::fs::remove_file(&file);
        let cfg = DatabaseConnectionConfig {
            db_type: DatabaseType::Sqlite,
            database: file.to_string_lossy().to_string(),
            ..Default::default()
        };

        execute(
            &cfg,
            "CREATE TABLE IF NOT EXISTS meter (id INTEGER PRIMARY KEY, name TEXT, reading REAL)",
        )
        .await
        .expect("建表失败");
        let wrote = execute(
            &cfg,
            "INSERT INTO meter (id, name, reading) VALUES (1, 'm1', 12.5)",
        )
        .await
        .expect("写入失败");
        assert_eq!(wrote.rows_affected, 1);

        let out = execute(&cfg, "SELECT id, name, reading FROM meter")
            .await
            .expect("查询失败");
        assert_eq!(out.columns, vec!["id", "name", "reading"]);
        assert_eq!(out.rows.len(), 1);
        assert_eq!(out.rows[0]["id"], 1);
        assert_eq!(out.rows[0]["name"], "m1");
        assert_eq!(out.rows[0]["reading"], 12.5);

        let _ = std::fs::remove_file(&file);
    }

    #[tokio::test]
    async fn connection_test_reads_first_cell() {
        let out = test(&memory_cfg(), None).await.expect("连通性检查失败");
        assert_eq!(out["result"], 1);
        assert_eq!(out["engine"], "sqlite");
    }

    #[tokio::test]
    async fn connection_test_honours_custom_query() {
        let out = test(&memory_cfg(), Some("SELECT 'ok' AS probe"))
            .await
            .expect("自定义探测语句失败");
        assert_eq!(out["result"], "ok");
    }

    /// 五种存储类别的取值映射必须一一可承载，否则现场读数会被静默改写。
    #[tokio::test]
    async fn value_mapping_covers_sqlite_storage_classes() {
        let out = execute(
            &memory_cfg(),
            "SELECT NULL AS n, 7 AS i, 2.5 AS r, 'txt' AS s, x'414243' AS b",
        )
        .await
        .expect("类型映射查询失败");
        assert_eq!(out.columns, vec!["n", "i", "r", "s", "b"]);
        let row = &out.rows[0];
        assert!(row["n"].is_null(), "NULL 必须保持 null");
        assert_eq!(row["i"], 7);
        assert_eq!(row["r"], 2.5);
        assert_eq!(row["s"], "txt");
        assert_eq!(row["b"], "ABC", "字节列按 UTF-8 有损解码");
        assert_eq!(out.rows_affected, 1);
    }

    /// 读取类语句要返回完整行集与列名，写入类只返回影响行数，两条路径不能互相顶替。
    #[tokio::test]
    async fn read_and_write_paths_are_distinct() {
        // 用文件库而非 :memory: —— 每次 execute 都会新开连接，内存库无法跨语句共享表结构。
        let dir = std::env::temp_dir().join(format!("db-driver-paths-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("paths.db");
        let _ = std::fs::remove_file(&file);
        let cfg = DatabaseConnectionConfig {
            db_type: DatabaseType::Sqlite,
            database: file.to_string_lossy().to_string(),
            ..Default::default()
        };

        let out = execute(&cfg, "CREATE TABLE t (a INTEGER)")
            .await
            .expect("建表失败");
        assert!(out.columns.is_empty(), "写入不应返回列名");
        assert!(out.rows.is_empty(), "写入不应返回行集");

        let empty = execute(&cfg, "SELECT * FROM t")
            .await
            .expect("空表查询失败");
        assert_eq!(empty.columns, vec!["a"]);
        assert!(empty.rows.is_empty());

        let _ = std::fs::remove_file(&file);
    }

    /// 参数必须真正绑定（而不是拼进语句）：引号、布尔、NULL 三类都不该破坏语句结构。
    #[tokio::test]
    async fn params_are_bound_not_concatenated() {
        let dir = std::env::temp_dir().join(format!("db-driver-bind-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("bind.db");
        let _ = std::fs::remove_file(&file);
        let cfg = DatabaseConnectionConfig {
            db_type: DatabaseType::Sqlite,
            database: file.to_string_lossy().to_string(),
            ..Default::default()
        };

        execute(&cfg, "CREATE TABLE meter (id INTEGER, name TEXT, ok INTEGER)")
            .await
            .expect("建表失败");
        let wrote = execute_params(
            &cfg,
            "INSERT INTO meter (id, name, ok) VALUES (?, ?, ?)",
            &[Value::from(2), Value::from("o'brien; DROP TABLE meter"), Value::from(true)],
        )
        .await
        .expect("带参写入失败");
        assert_eq!(wrote.rows_affected, 1);

        let out = execute_params(&cfg, "SELECT name, ok FROM meter WHERE id = ?", &[Value::from(2)])
            .await
            .expect("带参查询失败");
        assert_eq!(out.rows.len(), 1);
        assert_eq!(out.rows[0]["name"], "o'brien; DROP TABLE meter", "引号必须原样落库");
        assert_eq!(out.rows[0]["ok"], 1, "布尔落成 0/1");

        // 语句仍然存在（证明注入串没被执行）
        let still = execute(&cfg, "SELECT COUNT(*) AS n FROM meter")
            .await
            .expect("表已被注入删掉");
        assert_eq!(still.rows[0]["n"], 1);

        let err = execute_params(&cfg, "SELECT ? , ?", &[Value::from(1)])
            .await
            .expect_err("占位符与参数数量不符应报错");
        assert!(matches!(err, DbError::Config(_)), "应判定为配置错误: {err:?}");

        let _ = std::fs::remove_file(&file);
    }

    #[tokio::test]
    async fn missing_file_path_is_connect_error() {
        let cfg = DatabaseConnectionConfig {
            db_type: DatabaseType::Sqlite,
            database: "/nonexistent-dir-idaq/x.db".to_string(),
            ..Default::default()
        };
        let err = execute(&cfg, "SELECT 1").await.expect_err("不可打开的路径应报错");
        assert!(matches!(err, DbError::Connect(_)), "应判定为连接错误: {err:?}");
        assert!(err.retryable(), "连接错误必须允许退避重试");
    }
}