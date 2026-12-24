//! 统一的「订阅」通路：把四种订阅模型收在一处，节点侧只填「订阅模式 + 频道」。
//!
//! | 模型 | 底层 | 典型场景 |
//! |------|------|----------|
//! | `redis-sub` | Redis Pub/Sub | 另一侧写缓存时推一条事件 |
//! | `mongo-change` | MongoDB Change Stream | 文档库新增/更新即触发流程 |
//! | `pg-notify` | PostgreSQL LISTEN/NOTIFY | 关系库端用 `NOTIFY` 推信号 |
//! | `sql-poll` | 周期查询 + 结果比对 | 库端没有推送能力时的兜底 |
//!
//! 「断线自动重连」不在这一层做——这一层只负责「打开一次会话并推事件」，
//! 重连由一个统一的 `StreamSession` 循环承担：会话结束就按间隔重建，
//! 重建次数与间隔都由调用方给，状态由节点上报。

use crate::config::DatabaseConnectionConfig;
use crate::error::DbError;
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

#[derive(Debug, Clone)]
pub enum StreamSpec {
    RedisChannel { channel: String },
    MongoChange { collection: String, filter: Option<Value> },
    PgNotify { channel: String },
    SqlPoll { sql: String, poll_ms: u64 },
}

impl StreamSpec {
    /// 从前端配置的三段（mode / channel / filter / sql / pollMs）组装。
    pub fn from_config(
        mode: &str,
        channel: &str,
        sql: &str,
        filter: Option<Value>,
        poll_ms: u64,
    ) -> Result<Self, DbError> {
        match mode.trim().to_ascii_lowercase().as_str() {
            "redis-sub" | "redis" | "channel" => {
                if channel.trim().is_empty() {
                    return Err(DbError::Config("缓存频道订阅缺少频道名".into()));
                }
                Ok(StreamSpec::RedisChannel {
                    channel: channel.trim().to_string(),
                })
            }
            "mongo-change" | "mongo" | "change-stream" => {
                if channel.trim().is_empty() {
                    return Err(DbError::Config("文档变更流缺少集合名（填在频道栏）".into()));
                }
                Ok(StreamSpec::MongoChange {
                    collection: channel.trim().to_string(),
                    filter,
                })
            }
            "pg-notify" | "pg" | "notify" => {
                if channel.trim().is_empty() {
                    return Err(DbError::Config("关系库通知订阅缺少通知名".into()));
                }
                Ok(StreamSpec::PgNotify {
                    channel: channel.trim().to_string(),
                })
            }
            "sql-poll" | "poll" => {
                if sql.trim().is_empty() {
                    return Err(DbError::Config("轮询订阅缺少 SQL".into()));
                }
                Ok(StreamSpec::SqlPoll {
                    sql: sql.trim().to_string(),
                    poll_ms: poll_ms.max(100),
                })
            }
            other => Err(DbError::Unsupported(format!(
                "未知订阅模式 {other}（可用：redis-sub / mongo-change / pg-notify / sql-poll）"
            ))),
        }
    }

    pub fn mode(&self) -> &'static str {
        match self {
            StreamSpec::RedisChannel { .. } => "redis-sub",
            StreamSpec::MongoChange { .. } => "mongo-change",
            StreamSpec::PgNotify { .. } => "pg-notify",
            StreamSpec::SqlPoll { .. } => "sql-poll",
        }
    }

    /// 事件里回报的「频道」：订阅模式各自的逻辑目标名。
    pub fn channel(&self) -> String {
        match self {
            StreamSpec::RedisChannel { channel }
            | StreamSpec::PgNotify { channel }
            | StreamSpec::MongoChange {
                collection: channel, ..
            } => channel.clone(),
            StreamSpec::SqlPoll { .. } => "sql-poll".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamEvent {
    pub mode: String,
    pub channel: String,
    pub payload: Value,
    /// 会话重建次数：0 表示首连，>0 表示断线后重连上来（状态栏可据此提示）。
    pub reconnects: u64,
}

/// 一次订阅会话的事件来源。
pub struct StreamSession {
    pub rx: tokio::sync::mpsc::UnboundedReceiver<Value>,
    /// 会话结束（连接断开）时该句柄对应的任务退出；调用方据此重建。
    pub done: tokio::task::JoinHandle<()>,
}

/// 打开一次会话。返回的事件用 `StreamEvent` 包装由上层做，本层只出裸 `Value`。
pub async fn open(
    cfg: &DatabaseConnectionConfig,
    spec: &StreamSpec,
    timeout: Duration,
) -> Result<StreamSession, DbError> {
    match spec {
        StreamSpec::RedisChannel { channel } => {
            #[cfg(feature = "redis")]
            {
                let sub = crate::redis::subscribe(cfg, channel, timeout).await?;
                let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
                let mut inner = sub.rx;
                let done = tokio::spawn(async move {
                    while let Some(v) = inner.recv().await {
                        if tx.send(v).is_err() {
                            break;
                        }
                    }
                });
                Ok(StreamSession { rx, done })
            }
            #[cfg(not(feature = "redis"))]
            {
                let _ = channel;
                Err(DbError::FeatureDisabled(
                    "当前编译档位未启用缓存通路（redis feature）".into(),
                ))
            }
        }
        StreamSpec::MongoChange { collection, filter } => {
            #[cfg(feature = "mongodb")]
            {
                let stream = crate::mongo::change_stream(cfg, collection, filter.clone(), timeout).await?;
                let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
                let mut inner = stream.rx;
                let done = tokio::spawn(async move {
                    while let Some(v) = inner.recv().await {
                        if tx.send(v).is_err() {
                            break;
                        }
                    }
                });
                Ok(StreamSession { rx, done })
            }
            #[cfg(not(feature = "mongodb"))]
            {
                let _ = (collection, filter);
                Err(DbError::FeatureDisabled(
                    "当前编译档位未启用文档库通路（mongodb feature）".into(),
                ))
            }
        }
        StreamSpec::PgNotify { channel } => {
            #[cfg(feature = "postgres")]
            {
                open_pg_notify(cfg, channel, timeout).await
            }
            #[cfg(not(feature = "postgres"))]
            {
                let _ = channel;
                Err(DbError::FeatureDisabled(
                    "当前编译档位未启用关系库通知（postgres feature）".into(),
                ))
            }
        }
        StreamSpec::SqlPoll { sql, poll_ms } => open_sql_poll(cfg, sql, *poll_ms),
    }
}

/// PostgreSQL 的 LISTEN/NOTIFY。通知的载荷是文本，这里按 JSON → 数字 → 原文三级解析。
#[cfg(feature = "postgres")]
async fn open_pg_notify(
    cfg: &DatabaseConnectionConfig,
    channel: &str,
    timeout: Duration,
) -> Result<StreamSession, DbError> {
    let mut listener = tokio::time::timeout(
        timeout,
        sqlx_postgres::PgListener::connect(&cfg.postgres_url()),
    )
    .await
    .map_err(|_| DbError::Timeout(timeout.as_millis() as u64))?
    .map_err(|e| DbError::Connect(format!("{}: {e}", cfg.describe())))?;

    tokio::time::timeout(timeout, listener.listen(channel))
        .await
        .map_err(|_| DbError::Timeout(timeout.as_millis() as u64))?
        .map_err(|e| DbError::Query(format!("LISTEN {channel} 失败: {e}")))?;

    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let channel_name = channel.to_string();
    let done = tokio::spawn(async move {
        loop {
            let notification = match listener.recv().await {
                Ok(n) => n,
                Err(_) => break, // 连接断了：结束会话，交给上层重连。
            };
            let raw = notification.payload().to_string();
            let parsed = match serde_json::from_str::<Value>(&raw) {
                Ok(v) => serde_json::json!({"channel": channel_name, "payload": v, "payloadAs": "json"}),
                Err(_) => match raw.parse::<f64>() {
                    Ok(n) => serde_json::json!({
                        "channel": channel_name,
                        "payload": n,
                        "payloadAs": "number",
                        "raw": raw
                    }),
                    Err(_) => serde_json::json!({
                        "channel": channel_name,
                        "payload": raw,
                        "payloadAs": "text"
                    }),
                },
            };
            if tx.send(parsed).is_err() {
                break;
            }
        }
    });
    Ok(StreamSession { rx, done })
}

/// 轮询兜底：周期查一次，只有结果变了才推事件。
///
/// 「变了才推」是刻意的：库端没有推送能力时，若每拍都推，下游会被同一份快照刷屏，
/// 而现场真正关心的是「这次和上次不一样」。
fn open_sql_poll(
    cfg: &DatabaseConnectionConfig,
    sql: &str,
    poll_ms: u64,
) -> Result<StreamSession, DbError> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let cfg = cfg.clone();
    let sql = sql.to_string();
    let done = tokio::spawn(async move {
        let mut last = String::new();
        let mut ticker = tokio::time::interval(Duration::from_millis(poll_ms.max(100)));
        loop {
            ticker.tick().await;
            let outcome = crate::execute_sql(&cfg, &sql).await;
            match outcome {
                Ok(out) => {
                    let snapshot = serde_json::json!({
                        "columns": out.columns,
                        "rows": out.rows,
                        "rowCount": out.rows.len(),
                    });
                    let fingerprint = snapshot.to_string();
                    if fingerprint != last {
                        last = fingerprint;
                        let event = serde_json::json!({
                            "channel": "sql-poll",
                            "payload": snapshot,
                            "payloadAs": "rows",
                            "changed": true
                        });
                        if tx.send(event).is_err() {
                            break;
                        }
                    }
                }
                Err(e) => {
                    // 查询失败不推假数据；给一条带错误的事件，让状态栏能说清为什么没数据。
                    let event = serde_json::json!({
                        "channel": "sql-poll",
                        "payload": Value::Null,
                        "error": e.message(),
                        "retryable": e.retryable()
                    });
                    if tx.send(event).is_err() {
                        break;
                    }
                    // 失败后按轮询周期继续试，交给上层退避策略统一处理。
                }
            }
        }
    });
    Ok(StreamSession { rx, done })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_parses_four_modes() {
        let redis = StreamSpec::from_config("redis-sub", "meter:live", "", None, 0).unwrap();
        assert_eq!(redis.mode(), "redis-sub");
        assert_eq!(redis.channel(), "meter:live");

        let mongo = StreamSpec::from_config("mongo-change", "meter", "", None, 0).unwrap();
        assert_eq!(mongo.mode(), "mongo-change");

        let pg = StreamSpec::from_config("pg-notify", "meter_changed", "", None, 0).unwrap();
        assert_eq!(pg.mode(), "pg-notify");

        let poll = StreamSpec::from_config("sql-poll", "", "SELECT 1", None, 0).unwrap();
        assert_eq!(poll.mode(), "sql-poll");
        assert_eq!(poll.channel(), "sql-poll");
    }

    #[test]
    fn missing_fields_are_config_errors() {
        assert!(StreamSpec::from_config("redis-sub", "  ", "", None, 0).is_err());
        assert!(StreamSpec::from_config("mongo-change", "", "", None, 0).is_err());
        assert!(StreamSpec::from_config("pg-notify", "", "", None, 0).is_err());
        assert!(StreamSpec::from_config("sql-poll", "", "  ", None, 0).is_err());
    }

    #[test]
    fn unknown_mode_is_unsupported() {
        let err = StreamSpec::from_config("mqtt", "c", "", None, 0).unwrap_err();
        assert!(matches!(err, DbError::Unsupported(_)));
        assert!(err.message().contains("redis-sub"));
    }

    #[test]
    fn poll_interval_has_floor() {
        match StreamSpec::from_config("sql-poll", "", "SELECT 1", None, 5).unwrap() {
            StreamSpec::SqlPoll { poll_ms, .. } => assert_eq!(poll_ms, 100),
            _ => panic!("应为轮询模式"),
        }
    }
}