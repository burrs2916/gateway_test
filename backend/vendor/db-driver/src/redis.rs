//! 缓存通路：连通性检查 + 命令执行 + 发布 + 频道订阅。
//!
//! 连接复用：Redis 的多路复用连接（`MultiplexedConnection`）本身可 Clone，一个进程
//! 只留一份、按端点做键共享即可满足「一个网关几十个节点同连一个缓存实例」的现场形态。
//! 订阅走独立连接（Pub/Sub 会独占连接），因此订阅不参与复用池。

use crate::config::DatabaseConnectionConfig;
use crate::error::DbError;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(10);

/// 命令白名单：只放读写、计数、过期与发布类。
/// 不放 `FLUSHALL`/`CONFIG`/`SHUTDOWN`/`KEYS` 这类会打断线上实例或拖垮主线程的命令——
/// 流程节点是现场可编辑的，白名单是这条通路唯一的安全边界。
pub const ALLOWED_COMMANDS: &[&str] = &[
    "GET", "SET", "SETEX", "SETNX", "DEL", "EXISTS", "INCR", "INCRBY", "DECR", "DECRBY",
    "EXPIRE", "TTL", "PTTL", "HGET", "HSET", "HDEL", "HGETALL", "HLEN", "LPUSH", "RPUSH",
    "LRANGE", "LLEN", "LPOP", "RPOP", "SADD", "SREM", "SMEMBERS", "PUBLISH", "PING", "TYPE",
    "SCAN", "DBSIZE",
];

pub fn is_allowed(command: &str) -> bool {
    let upper = command.trim().to_ascii_uppercase();
    ALLOWED_COMMANDS.iter().any(|c| *c == upper)
}

fn endpoint(cfg: &DatabaseConnectionConfig) -> String {
    if cfg.password.is_empty() {
        format!("redis://{}:{}", cfg.host, cfg.port)
    } else if cfg.username.is_empty() {
        format!("redis://:{}@{}:{}", cfg.password, cfg.host, cfg.port)
    } else {
        format!(
            "redis://{}:{}@{}:{}",
            cfg.username, cfg.password, cfg.host, cfg.port
        )
    }
}

fn connection_key(cfg: &DatabaseConnectionConfig) -> String {
    format!("{}|{}|{}", endpoint(cfg), cfg.database, cfg.option_or("pool", ""))
}

fn pool() -> &'static tokio::sync::Mutex<HashMap<String, redis::aio::MultiplexedConnection>> {
    static POOL: OnceLock<tokio::sync::Mutex<HashMap<String, redis::aio::MultiplexedConnection>>> =
        OnceLock::new();
    POOL.get_or_init(|| tokio::sync::Mutex::new(HashMap::new()))
}

/// 取一条可用的多路复用连接（首次建连后缓存，失败不缓存）。
async fn connection(
    cfg: &DatabaseConnectionConfig,
) -> Result<redis::aio::MultiplexedConnection, DbError> {
    let key = connection_key(cfg);
    if let Some(conn) = pool().lock().await.get(&key).cloned() {
        return Ok(conn);
    }
    let client = redis::Client::open(endpoint(cfg))
        .map_err(|e| DbError::Config(format!("Redis 连接串无效: {e}")))?;
    let conn = client
        .get_multiplexed_async_connection()
        .await
        .map_err(|e| DbError::Connect(format!("{}: {e}", cfg.describe())))?;
    pool().lock().await.insert(key, conn.clone());
    Ok(conn)
}

/// 清空缓存连接。连接类错误后由上层调用，下次执行会重建。
pub async fn reset() {
    pool().lock().await.clear();
}

/// Redis 应答转 JSON。二进制安全的 bulk string 先按 UTF-8 解，解不开则退成十六进制，
/// 保证「现场看到一个值」而不是把整条消息判为失败。
fn to_json(v: redis::Value) -> Value {
    match v {
        redis::Value::Nil => Value::Null,
        redis::Value::Int(i) => Value::from(i),
        redis::Value::Double(f) => Value::from(f),
        redis::Value::Boolean(b) => Value::from(b),
        redis::Value::Okay => Value::from("OK"),
        redis::Value::SimpleString(s) => Value::from(s),
        redis::Value::BigNumber(n) => Value::from(n.to_string()),
        redis::Value::BulkString(bytes) => match String::from_utf8(bytes.clone()) {
            Ok(s) => Value::from(s),
            Err(_) => Value::from(hex_encode(&bytes)),
        },
        redis::Value::VerbatimString { text, .. } => Value::from(text),
        redis::Value::Array(items) => Value::Array(items.into_iter().map(to_json).collect()),
        redis::Value::Set(items) => Value::Array(items.into_iter().map(to_json).collect()),
        redis::Value::Map(pairs) => {
            let mut map = serde_json::Map::new();
            for (k, val) in pairs {
                let key = match to_json(k) {
                    Value::String(s) => s,
                    other => other.to_string(),
                };
                map.insert(key, to_json(val));
            }
            Value::Object(map)
        }
        redis::Value::Attribute { data, .. } => to_json(*data),
        other => Value::from(format!("{other:?}")),
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

pub async fn test(cfg: &DatabaseConnectionConfig) -> Result<Value, DbError> {
    let ping = async {
        let mut conn = connection(cfg).await?;
        redis::cmd("PING")
            .query_async::<String>(&mut conn)
            .await
            .map_err(|e| DbError::Query(format!("PING 失败: {e}")))
    };
    let result = tokio::time::timeout(TIMEOUT, ping)
        .await
        .map_err(|_| DbError::Timeout(TIMEOUT.as_millis() as u64))??;
    Ok(serde_json::json!({
        "result": result,
        "host": cfg.host,
        "port": cfg.port,
        "engine": "redis"
    }))
}

/// 执行一条白名单命令。`args` 第 0 项是命令名，其余是参数（已由调用方按模板展开）。
pub async fn command(
    cfg: &DatabaseConnectionConfig,
    args: &[String],
    timeout: Duration,
) -> Result<Value, DbError> {
    let Some(name) = args.first() else {
        return Err(DbError::Config("缓存命令为空".into()));
    };
    if !is_allowed(name) {
        return Err(DbError::Unsupported(format!(
            "缓存命令 {name} 不在白名单内（可用：{}）",
            ALLOWED_COMMANDS.join(" / ")
        )));
    }
    let work = async {
        let mut conn = connection(cfg).await?;
        let mut cmd = redis::cmd(&name.trim().to_ascii_uppercase());
        for a in &args[1..] {
            cmd.arg(a);
        }
        let raw: redis::Value = cmd
            .query_async(&mut conn)
            .await
            .map_err(|e| DbError::Query(format!("{name} 执行失败: {e}")))?;
        Ok::<Value, DbError>(to_json(raw))
    };
    tokio::time::timeout(timeout, work)
        .await
        .map_err(|_| DbError::Timeout(timeout.as_millis() as u64))?
}

/// 发布一条消息，返回收到该消息的订阅端数量。
pub async fn publish(
    cfg: &DatabaseConnectionConfig,
    channel: &str,
    payload: &str,
    timeout: Duration,
) -> Result<i64, DbError> {
    let work = async {
        let mut conn = connection(cfg).await?;
        redis::cmd("PUBLISH")
            .arg(channel)
            .arg(payload)
            .query_async::<i64>(&mut conn)
            .await
            .map_err(|e| DbError::Query(format!("PUBLISH 失败: {e}")))
    };
    tokio::time::timeout(timeout, work)
        .await
        .map_err(|_| DbError::Timeout(timeout.as_millis() as u64))?
}

/// 一次订阅会话。`rx` 每收到一条消息产出一个 JSON：
/// `{"channel": "...", "payload": ..., "payloadAs": "text|number|json"}`。
pub struct Subscription {
    pub rx: tokio::sync::mpsc::UnboundedReceiver<Value>,
}

/// 订阅一个频道。断线由调用方（引擎节点）按自己的重连间隔重建订阅——
/// 这里只做一次订阅并在连接断开时让接收端自然结束（`rx.recv()` 返回 None）。
pub async fn subscribe(
    cfg: &DatabaseConnectionConfig,
    channel: &str,
    timeout: Duration,
) -> Result<Subscription, DbError> {
    let client = redis::Client::open(endpoint(cfg))
        .map_err(|e| DbError::Config(format!("Redis 连接串无效: {e}")))?;
    let mut pubsub = tokio::time::timeout(timeout, client.get_async_pubsub())
        .await
        .map_err(|_| DbError::Timeout(timeout.as_millis() as u64))?
        .map_err(|e| DbError::Connect(format!("{}: {e}", cfg.describe())))?;
    tokio::time::timeout(timeout, pubsub.subscribe(channel))
        .await
        .map_err(|_| DbError::Timeout(timeout.as_millis() as u64))?
        .map_err(|e| DbError::Query(format!("SUBSCRIBE {channel} 失败: {e}")))?;

    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let channel_name = channel.to_string();
    tokio::spawn(async move {
        use futures_util::StreamExt;
        let mut stream = pubsub.on_message();
        while let Some(msg) = stream.next().await {
            let payload: String = msg.get_payload().unwrap_or_default();
            // 载荷能当 JSON/数字用时按结构化给，下游取值路径才好写（payload.temp）。
            let parsed = match serde_json::from_str::<Value>(&payload) {
                Ok(v) if v.is_object() || v.is_array() => {
                    serde_json::json!({"channel": channel_name, "payload": v, "payloadAs": "json"})
                }
                _ => match payload.parse::<f64>() {
                    Ok(n) => serde_json::json!({
                        "channel": channel_name,
                        "payload": n,
                        "payloadAs": "number",
                        "raw": payload
                    }),
                    Err(_) => serde_json::json!({
                        "channel": channel_name,
                        "payload": payload,
                        "payloadAs": "text"
                    }),
                },
            };
            if tx.send(parsed).is_err() {
                // 下游已断开（节点被删或引擎停）：结束消费任务，不留悬挂连接。
                break;
            }
        }
    });
    Ok(Subscription { rx })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DatabaseType;

    fn cfg(username: &str, password: &str) -> DatabaseConnectionConfig {
        DatabaseConnectionConfig {
            db_type: DatabaseType::Redis,
            host: "10.0.0.9".to_string(),
            port: 6379,
            username: username.to_string(),
            password: password.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn endpoint_covers_three_auth_shapes() {
        assert_eq!(endpoint(&cfg("", "")), "redis://10.0.0.9:6379");
        assert_eq!(endpoint(&cfg("", "pw")), "redis://:pw@10.0.0.9:6379");
        assert_eq!(endpoint(&cfg("u", "pw")), "redis://u:pw@10.0.0.9:6379");
    }

    #[test]
    fn malformed_endpoint_is_config_error() {
        let bad = DatabaseConnectionConfig {
            db_type: DatabaseType::Redis,
            host: "".to_string(),
            port: 0,
            ..Default::default()
        };
        // 空主机在 redis 连接串解析阶段即失败，必须落到 Config 而不是伪装成连接失败。
        assert!(redis::Client::open(endpoint(&bad)).is_err());
    }

    #[test]
    fn whitelist_blocks_dangerous_commands() {
        assert!(is_allowed("set"));
        assert!(is_allowed(" HSET "));
        assert!(!is_allowed("flushall"));
        assert!(!is_allowed("config"));
        assert!(!is_allowed("shutdown"));
        assert!(!is_allowed("keys"));
    }

    #[test]
    fn replies_convert_to_json() {
        assert_eq!(to_json(redis::Value::Nil), Value::Null);
        assert_eq!(to_json(redis::Value::Int(3)), serde_json::json!(3));
        assert_eq!(to_json(redis::Value::Okay), serde_json::json!("OK"));
        assert_eq!(
            to_json(redis::Value::BulkString(b"23.5".to_vec())),
            serde_json::json!("23.5")
        );
        assert_eq!(
            to_json(redis::Value::BulkString(vec![0xff, 0x01])),
            serde_json::json!("ff01")
        );
        assert_eq!(
            to_json(redis::Value::Array(vec![
                redis::Value::Int(1),
                redis::Value::Nil
            ])),
            serde_json::json!([1, null])
        );
        assert_eq!(
            to_json(redis::Value::Map(vec![(
                redis::Value::BulkString(b"temp".to_vec()),
                redis::Value::BulkString(b"23".to_vec())
            )])),
            serde_json::json!({"temp": "23"})
        );
    }

    #[tokio::test]
    async fn rejects_unlisted_command_before_connecting() {
        // 白名单在取连接之前判，命令不对时不该去连库（也保证单测不依赖真实实例）。
        let err = command(&cfg("", ""), &["flushall".to_string()], TIMEOUT)
            .await
            .unwrap_err();
        assert!(matches!(err, DbError::Unsupported(_)));
    }

    #[tokio::test]
    async fn empty_command_is_config_error() {
        let err = command(&cfg("", ""), &[], TIMEOUT).await.unwrap_err();
        assert!(matches!(err, DbError::Config(_)));
    }

    #[test]
    fn connection_key_is_stable_per_endpoint() {
        assert_eq!(connection_key(&cfg("", "")), "redis://10.0.0.9:6379||");
    }
}