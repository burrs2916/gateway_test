//! 数据源执行体公共件（idaq-db-query / idaq-db-write 共用）。
//!
//! 三件事：把 deps 里的配置节点折成连接配置、按消息路径取值、把驱动错误翻译成引擎错误。
//! 参数一律以「消息路径」声明（如 `payload.temperature`、`a.0.b`），执行体负责取真值后
//! 走驱动层的**参数绑定**通路——绝不把用户数据拼进 SQL 文本。

use std::time::Duration;

use serde_json::Value;

#[cfg(feature = "datasource-sql")]
use serde_json::Map;

#[cfg(feature = "datasource-sql")]
use db_driver::{DatabaseConnectionConfig, DatabaseType, DbError};

use super::super::graph::RuntimeNode;

#[cfg(feature = "datasource-sql")]
use crate::error::{FlowError, FlowResult};

/// 写入/查询节点的缺省超时（毫秒）。
pub const DEFAULT_TIMEOUT_MS: u64 = 15_000;
/// 超时上限：再长就该由调度器而不是节点兜底。
const MAX_TIMEOUT_MS: u64 = 600_000;

/// 从节点 deps 里取出数据库配置节点参数，折成驱动层连接配置。
///
/// 依赖解析在 `graph::build_graph` 已完成（`db: "<config-id>"` → deps），这里只做取值与
/// 缺省填充：端口缺省按库型补（sqlite 无端口），库名缺省沿用驱动层的 `database_or`。
#[cfg(feature = "datasource-sql")]
pub fn db_config(node: &RuntimeNode) -> FlowResult<DatabaseConnectionConfig> {
    let dep = pick_db_config(node).ok_or_else(|| {
        FlowError::Config(
            "缺少数据库连接配置：请在节点的 db 字段引用一个 idaq-db-config 配置节点".into(),
        )
    })?;
    let db_type = dep
        .get("dbType")
        .and_then(Value::as_str)
        .map(DatabaseType::from_str_lossy)
        .unwrap_or_default();
    let port = dep
        .get("port")
        .and_then(Value::as_u64)
        .filter(|p| *p > 0 && *p <= 65_535)
        .unwrap_or_else(|| u64::from(db_type.default_port()));

    let mut obj = Map::new();
    obj.insert("dbType".into(), Value::String(db_type.as_str().to_string()));
    if let Some(mode) = dep
        .get("connectionMode")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        obj.insert("connectionMode".into(), Value::String(mode.to_string()));
    }
    obj.insert("host".into(), Value::String(str_of(dep, "host")));
    obj.insert("port".into(), Value::from(port));
    obj.insert("username".into(), Value::String(str_of(dep, "username")));
    obj.insert("password".into(), Value::String(str_of(dep, "password")));
    obj.insert("database".into(), Value::String(str_of(dep, "database")));
    let mut options = options_of(dep);
    // 连接池参数随连接配置一起下给驱动层（驱动按这两个键建池），
    // 不在节点侧再定义一套语义——面板填的值就是最终生效的值。
    for key in ["maxConns", "acquireTimeoutMs"] {
        if let Some(text) = dep.get(key).and_then(scalar_text) {
            options.insert(key.to_string(), Value::String(text));
        }
    }
    obj.insert("options".into(), Value::Object(options));

    serde_json::from_value(Value::Object(obj)).map_err(|err| {
        FlowError::Config(format!("数据库连接配置不合法：{err}"))
    })
}

/// 节点引用的配置节点本体。deps 的键是配置节点 id，所以要先按 type 认亲，
/// 认不出时再退回「带 dbType 字段的那一个」，避免多引用（channel/broker/db）时误取。
#[cfg(feature = "datasource-sql")]
fn pick_db_config(node: &RuntimeNode) -> Option<&Map<String, Value>> {
    node.deps
        .values()
        .find(|dep| dep.get("type").and_then(Value::as_str) == Some("idaq-db-config"))
        .or_else(|| node.deps.values().find(|dep| dep.contains_key("dbType")))
}

#[cfg(feature = "datasource-sql")]
fn str_of(node: &Map<String, Value>, key: &str) -> String {
    node.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

#[cfg(feature = "datasource-sql")]
fn options_of(node: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    let Some(Value::Object(raw)) = node.get("options") else {
        return out;
    };
    for (key, value) in raw {
        // 只收标量选项：对象/数组形式的选项驱动层用不到，静默跳过而不改变语义。
        if let Some(text) = scalar_text(value) {
            out.insert(key.clone(), Value::String(text));
        }
    }
    out
}

/// 标量值转文本；对象/数组/Null 返回 `None`（连接选项只承载标量）。
#[cfg(feature = "datasource-sql")]
fn scalar_text(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// 按消息路径取值。`payload.temp` / `$.payload.temp` / `a.0.b`（数组下标）；
/// 空路径取整条消息；路径不存在返回 Null（写入节点据此判定「该列留空」）。
pub fn path_get(root: &Value, path: &str) -> Value {
    let path = path.trim();
    if path.is_empty() || path == "$" {
        return root.clone();
    }
    let body = path.strip_prefix("$.").unwrap_or(path);
    let body = body.trim_start_matches('.');
    if body.is_empty() {
        return root.clone();
    }
    let mut cursor = root;
    for seg in body.split('.') {
        if seg.is_empty() {
            continue;
        }
        cursor = match cursor {
            Value::Object(map) => match map.get(seg) {
                Some(next) => next,
                None => return Value::Null,
            },
            Value::Array(items) => match seg.parse::<usize>().ok().and_then(|i| items.get(i)) {
                Some(next) => next,
                None => return Value::Null,
            },
            _ => return Value::Null,
        };
    }
    cursor.clone()
}

/// 按一组消息路径批量取值（SQL 占位符按声明顺序一一对应）。
pub fn collect_params(msg: &Value, paths: &[String]) -> Vec<Value> {
    paths.iter().map(|path| path_get(msg, path)).collect()
}

/// 标量值转文本；对象/数组/Null 返回 `None`。
///
/// 与上面 `scalar_text` 同名但不受 feature 门控：53–57 的模板/字段展开都要用它，
/// 而生成工程可以逐档关闭数据源执行体，纯文本能力不该随档位消失。
pub fn scalar_text_of(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// `${...}` 模板展开：`${payload.device}` 取消息路径；取不到替换为空串（不吞掉其余文本）。
///
/// 未闭合的 `${` 原样保留——宁可把用户写的字留在测点名/对象名里，也不静默吃掉。
pub fn expand_template(template: &str, msg: &Value) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find('}') {
            Some(end) => {
                let path = after[..end].trim();
                if let Some(text) = scalar_text_of(&path_get(msg, path)) {
                    out.push_str(&text);
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// 节点 `timeout`（毫秒），缺省 [`DEFAULT_TIMEOUT_MS`]，上限 10 分钟。
pub fn timeout_of(node: &RuntimeNode) -> Duration {
    let ms = node
        .config
        .get("timeout")
        .and_then(Value::as_u64)
        .filter(|ms| *ms > 0)
        .unwrap_or(DEFAULT_TIMEOUT_MS)
        .min(MAX_TIMEOUT_MS);
    Duration::from_millis(ms)
}

/// 连接类错误的退避重试策略。
///
/// 只作用于驱动标记为**可重试**的错误（连接失败 / 超时 / 内部异常）；数据类错误（语法、
/// 约束、不支持）立即失败——两类错误的处置完全不同，混在一起会不停重连而没有结果。
///
/// 策略从配置节点的 `options` 读（`retryAttempts` 总尝试次数、`retryBaseMs` 首次退避），
/// 面板不动：`options` 本来就是自由 json，现场要调就填这两个键，不填走缺省。
#[cfg(feature = "datasource-sql")]
#[derive(Debug, Clone, Copy)]
pub struct RetryPolicy {
    /// 总尝试次数（含首次），至少 1。
    pub attempts: u32,
    /// 首次退避基准（毫秒）；第 n 次重试等待 `base × 2^(n-1)`，单次封顶 5s。
    pub base_ms: u64,
}

/// 缺省总尝试次数：首次 + 2 次重试。边缘现场的网络抖动通常一次退避内恢复。
#[cfg(feature = "datasource-sql")]
pub const DEFAULT_RETRY_ATTEMPTS: u32 = 3;
/// 缺省退避基准（毫秒）。
#[cfg(feature = "datasource-sql")]
pub const DEFAULT_RETRY_BASE_MS: u64 = 250;
/// 尝试次数上限：再多次就是配置错了，不该让一条消息在节点里卡几十秒。
#[cfg(feature = "datasource-sql")]
const MAX_RETRY_ATTEMPTS: u32 = 10;
/// 单次退避上限（毫秒）。
#[cfg(feature = "datasource-sql")]
const MAX_RETRY_DELAY_MS: u64 = 5_000;

#[cfg(feature = "datasource-sql")]
impl RetryPolicy {
    /// 从连接配置的 `options` 取策略：数字/字符串都认，非法值退回缺省。
    pub fn of(cfg: &DatabaseConnectionConfig) -> Self {
        let attempts = cfg
            .option_or("retryAttempts", "")
            .trim()
            .parse::<u32>()
            .ok()
            .unwrap_or(DEFAULT_RETRY_ATTEMPTS)
            .clamp(1, MAX_RETRY_ATTEMPTS);
        let base_ms = cfg
            .option_or("retryBaseMs", "")
            .trim()
            .parse::<u64>()
            .ok()
            .unwrap_or(DEFAULT_RETRY_BASE_MS)
            .clamp(1, MAX_RETRY_DELAY_MS);
        Self { attempts, base_ms }
    }

    /// 第 `retry_index` 次重试（0 基）前的等待毫秒数。
    pub fn delay_ms(&self, retry_index: u32) -> u64 {
        let factor = 1u64 << retry_index.min(6);
        (self.base_ms.saturating_mul(factor)).min(MAX_RETRY_DELAY_MS)
    }

    fn is_noop(&self) -> bool {
        self.attempts <= 1
    }
}

/// 重试耗尽的失败摘要：错误本体 + 实际尝试次数 + 累计退避时长。
///
/// 三者一起进状态文案，现场一眼看出是「连不上且已重试过」还是「语句本身有问题」。
#[cfg(feature = "datasource-sql")]
#[derive(Debug)]
pub struct RetryFailure {
    pub error: DbError,
    pub attempts: u32,
    pub waited_ms: u64,
}

/// 按策略执行一次数据库操作，可重试错误走指数退避。
///
/// 每次重试前 `reset_connections()`：失败的那条连接可能已被半关闭，复用它会立刻再失败一次，
/// 清池后驱动按需重建（懒建），这就是「恢复后自动连回」的实现方式——不需要重新部署。
#[cfg(feature = "datasource-sql")]
pub async fn with_retry<T, F, Fut>(policy: RetryPolicy, mut op: F) -> Result<T, RetryFailure>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, DbError>>,
{
    let mut attempt: u32 = 1;
    let mut waited_ms: u64 = 0;
    loop {
        match op().await {
            Ok(value) => return Ok(value),
            Err(err) => {
                let retryable = err.retryable() && !policy.is_noop();
                if !retryable {
                    // 数据类错误（或策略禁用重试）：不重试，但连接类错误仍要清池，
                    // 否则下一轮消息会继续撞同一条坏连接。
                    if err.retryable() {
                        db_driver::reset_connections().await;
                    }
                    return Err(RetryFailure {
                        error: err,
                        attempts: attempt,
                        waited_ms,
                    });
                }
                if attempt >= policy.attempts {
                    db_driver::reset_connections().await;
                    return Err(RetryFailure {
                        error: err,
                        attempts: attempt,
                        waited_ms,
                    });
                }
                let delay = policy.delay_ms(attempt - 1);
                tracing::warn!(
                    attempt,
                    attempts = policy.attempts,
                    delay_ms = delay,
                    error = %err.message(),
                    "flow db operation failed; backing off"
                );
                db_driver::reset_connections().await;
                tokio::time::sleep(Duration::from_millis(delay)).await;
                waited_ms = waited_ms.saturating_add(delay);
                attempt += 1;
            }
        }
    }
}

/// 重试耗尽 → 引擎错误。文案带尝试次数与累计退避，便于现场区分故障性质。
#[cfg(feature = "datasource-sql")]
pub fn fail_after_retry(failure: RetryFailure) -> FlowError {
    let RetryFailure {
        error,
        attempts,
        waited_ms,
    } = failure;
    let base = format!("数据库操作失败：{}", error.message());
    if attempts > 1 {
        FlowError::Config(format!(
            "{base}（已尝试 {attempts} 次，累计退避 {waited_ms}ms）"
        ))
    } else {
        FlowError::Config(base)
    }
}

#[cfg(all(test, feature = "datasource-sql"))]
mod tests {
    use super::*;
    use crate::graph::NodeKind;
    use serde_json::json;
    use std::collections::HashMap;

    fn node_with(deps: Vec<(&str, Value)>, config: Value) -> RuntimeNode {
        let config = match config {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        RuntimeNode {
            id: "n1".into(),
            kind: NodeKind::Pass,
            wires: vec![vec![]],
            config,
            deps: deps
                .into_iter()
                .map(|(id, value)| {
                    let map = match value {
                        Value::Object(m) => m,
                        _ => Map::new(),
                    };
                    (id.to_string(), map)
                })
                .collect::<HashMap<_, _>>(),
        }
    }

    #[test]
    fn config_node_is_folded_into_connection_config() {
        let node = node_with(
            vec![(
                "cfg-1",
                json!({
                    "id": "cfg-1",
                    "type": "idaq-db-config",
                    "dbType": "sqlite",
                    "database": "/tmp/idaq-e2e.db"
                }),
            )],
            json!({}),
        );
        let cfg = db_config(&node).expect("配置应可用");
        assert_eq!(cfg.db_type, DatabaseType::Sqlite);
        assert_eq!(cfg.database, "/tmp/idaq-e2e.db");
        // sqlite 无端口，缺省 0；不能因为缺 port 就报错。
        assert_eq!(cfg.port, 0);
    }

    #[test]
    fn missing_config_reference_is_a_config_error() {
        let node = node_with(vec![], json!({}));
        let err = db_config(&node).expect_err("缺配置必须报错");
        assert!(err.to_string().contains("idaq-db-config"), "错误文案要指明怎么补");
    }

    #[test]
    fn port_defaults_follow_db_type() {
        let node = node_with(
            vec![(
                "cfg-1",
                json!({
                    "id": "cfg-1",
                    "type": "idaq-db-config",
                    "dbType": "postgresql",
                    "host": "10.0.0.5",
                    "database": "plant"
                }),
            )],
            json!({}),
        );
        let cfg = db_config(&node).expect("配置应可用");
        assert_eq!(cfg.port, 5432, "缺省端口应跟随库型");
        assert_eq!(cfg.host, "10.0.0.5");
    }

    #[test]
    fn pool_fields_ride_into_options() {
        // 面板上的连接池参数不能在折叠时丢掉：驱动只看 options，丢了就是「填了不生效」。
        let node = node_with(
            vec![(
                "cfg-1",
                json!({
                    "id": "cfg-1",
                    "type": "idaq-db-config",
                    "dbType": "mysql",
                    "maxConns": 9,
                    "acquireTimeoutMs": 3000,
                    "options": {"ssl-mode": "DISABLED", "nested": {"drop": 1}},
                }),
            )],
            json!({}),
        );
        let cfg = db_config(&node).expect("配置应可用");
        assert_eq!(cfg.option_or("maxConns", ""), "9");
        assert_eq!(cfg.option_or("acquireTimeoutMs", ""), "3000");
        assert_eq!(cfg.option_or("ssl-mode", ""), "DISABLED");
        assert!(
            !cfg.options.contains_key("nested"),
            "对象形式的选项驱动层用不到，应当被跳过"
        );
    }

    #[test]
    fn path_get_handles_objects_arrays_and_roots() {
        let msg = json!({
            "payload": {"temp": 21.5, "list": [{"v": 1}, {"v": 2}]},
            "topic": "sensor/1"
        });
        assert_eq!(path_get(&msg, ""), msg);
        assert_eq!(path_get(&msg, "payload.temp"), json!(21.5));
        assert_eq!(path_get(&msg, "$.payload.temp"), json!(21.5));
        assert_eq!(path_get(&msg, "payload.list.1.v"), json!(2));
        assert_eq!(path_get(&msg, "topic"), json!("sensor/1"));
        assert_eq!(path_get(&msg, "payload.missing"), Value::Null);
        assert_eq!(path_get(&msg, "payload.list.9.v"), Value::Null);
    }

    #[test]
    fn collect_params_keeps_declared_order() {
        let msg = json!({"payload": {"a": 1, "b": "x"}});
        let params = collect_params(
            &msg,
            &["payload.b".to_string(), "payload.a".to_string()],
        );
        assert_eq!(params, vec![json!("x"), json!(1)]);
    }

    #[test]
    fn timeout_is_clamped_and_defaulted() {
        let node = node_with(vec![], json!({}));
        assert_eq!(timeout_of(&node).as_millis() as u64, DEFAULT_TIMEOUT_MS);
        let node = node_with(vec![], json!({"timeout": 3_000}));
        assert_eq!(timeout_of(&node).as_millis() as u64, 3_000);
        let node = node_with(vec![], json!({"timeout": 9_999_999}));
        assert_eq!(timeout_of(&node).as_millis() as u64, MAX_TIMEOUT_MS);
    }
}