//! 库端订阅 / 轮询式数据源入口（`idaq-db-stream`，能力编号 56）。
//!
//! 入 0 出 1：不靠上游消息驱动，由引擎的 IO 轮询循环驱动。四种订阅模型统一在这里收口：
//!
//! | `mode` | 底层 | 典型场景 |
//! |--------|------|----------|
//! | `redis-sub` | Redis Pub/Sub | 另一侧写缓存时推一条事件 |
//! | `mongo-change` | MongoDB Change Stream | 文档库新增/更新即触发流程 |
//! | `pg-notify` | PostgreSQL LISTEN/NOTIFY | 关系库端用 `NOTIFY` 推信号 |
//! | `sql-poll` | 周期查询 + 结果指纹比对 | 库端没有推送能力时的兜底 |
//!
//! 语义要点（避免「看起来在采、其实没采」）：
//! 1. 首次 poll 才打开会话（懒建），会话在节点级状态表里常驻；
//! 2. 每次 poll 同步 `try_recv` 取一条事件 → 产出 `{payload, engine, mode, channel,
//!    reconnects, elapsedMs}`；取到空就返回 `Ok(Null)`：engine 对 Null **既不路由、也不改状态**，
//!    这正是订阅节点的「静默在线」态；
//! 3. 会话断开不推假数据：清掉会话、记重连次数、按 `reconnectMs` 设下次可重连时刻，当次返回
//!    `Ok(Null)`；到达时刻后才重新打开，打开失败如实上抛（红点 + 进 catch）；
//! 4. 重连间隔由本节点自己兜（`reconnectMs`，缺省 3s），不依赖引擎退避的指数放大，
//!    保证「断线后 30 秒内重连」这条验收口径。
//!
//! `mode` 留空时按配置节点的库型推断：redis → `redis-sub`、mongodb → `mongo-change`、
//! postgresql → `pg-notify`、其余 → `sql-poll`（谁都能用的兜底）。

#[cfg(feature = "datasource-stream")]
use std::collections::HashMap;
#[cfg(feature = "datasource-stream")]
use std::sync::{Mutex, OnceLock};
#[cfg(feature = "datasource-stream")]
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde_json::Value;

use super::super::graph::{NodeKind, RuntimeNode};
use super::super::registry::{NodeExecutor, TransformOut};
use crate::error::{FlowError, FlowResult};

#[cfg(feature = "datasource-stream")]
use db_driver::{StreamSession, StreamSpec};
#[cfg(feature = "datasource-stream")]
use tokio::sync::mpsc::error::TryRecvError;

#[cfg(feature = "datasource-stream")]
use super::db_common::{db_config, timeout_of};

/// 重连间隔缺省值：3s（足够快，又不会把库打满）。
#[cfg_attr(not(feature = "datasource-stream"), allow(dead_code))]
pub(crate) const DEFAULT_RECONNECT_MS: u64 = 3_000;
/// 轮询周期缺省值：1s（订阅取件是内存操作，不需要更长）。
pub(crate) const DEFAULT_POLL_MS: u64 = 1_000;

pub struct DbStreamExec;

// ---------------------------------------------------------------- 节点级会话状态

/// 一个订阅节点在进程内的会话状态。键是节点 id，一个节点一份。
#[cfg(feature = "datasource-stream")]
struct StreamState {
    session: Option<StreamSession>,
    /// 下次允许重连的时刻（断线退避窗口）。
    not_before: Option<Instant>,
    /// 会话重建次数：首连为 0，每次断开 +1（随事件一起上报，现场可据此判断链路抖动）。
    reconnects: u64,
    /// 会话打开时记下的模式与逻辑频道，事件上报时用，避免每拍重建 spec。
    mode: String,
    channel: String,
}

#[cfg(feature = "datasource-stream")]
impl Default for StreamState {
    fn default() -> Self {
        Self {
            session: None,
            not_before: None,
            reconnects: 0,
            mode: String::new(),
            channel: String::new(),
        }
    }
}

#[cfg(feature = "datasource-stream")]
impl StreamState {
    #[cfg(test)]
    fn with_session(session: StreamSession, mode: &str, channel: &str) -> Self {
        Self {
            session: Some(session),
            not_before: None,
            reconnects: 0,
            mode: mode.to_string(),
            channel: channel.to_string(),
        }
    }

    /// 断开会话：记重连次数与退避窗口。`gap` 由 `reconnectMs` 给。
    fn drop_session(&mut self, gap: Duration) {
        if let Some(session) = self.session.take() {
            // 会话任务可能还在等 IO；主动 abort，避免重连后两份消费者抢同一条流。
            session.done.abort();
        }
        self.reconnects = self.reconnects.saturating_add(1);
        self.not_before = Some(Instant::now() + gap);
    }
}

#[cfg(feature = "datasource-stream")]
static STREAMS: OnceLock<Mutex<HashMap<String, StreamState>>> = OnceLock::new();

#[cfg(feature = "datasource-stream")]
fn streams() -> &'static Mutex<HashMap<String, StreamState>> {
    STREAMS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 一次 poll 的决策结果：持锁算出来，出锁再执行（锁绝不跨 await）。
#[cfg(feature = "datasource-stream")]
enum PollStep {
    /// 收到一条事件（附带上报用的模式/频道/重连次数）。
    Event {
        value: Value,
        mode: String,
        channel: String,
        reconnects: u64,
    },
    /// 空轮询：会话在但此刻没事件 / 还在重连退避窗口内。
    Idle,
    /// 没有会话且已过退避窗口 → 需要打开。
    NeedOpen,
}

// ---------------------------------------------------------------- 纯函数（可单测）

/// `mode` 留空时按库型推断：谁都离不开一个兜底，所以非推送型库走 `sql-poll`。
#[cfg_attr(not(feature = "datasource-stream"), allow(dead_code))]
fn mode_of(node: &RuntimeNode, db_type: &str) -> String {
    let configured = node
        .config
        .get("mode")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if !configured.is_empty() {
        return configured;
    }
    match db_type.trim().to_ascii_lowercase().as_str() {
        "redis" => "redis-sub".to_string(),
        "mongodb" | "mongo" => "mongo-change".to_string(),
        "postgresql" | "postgres" | "pg" => "pg-notify".to_string(),
        _ => "sql-poll".to_string(),
    }
}

/// 事件消息里的引擎名：现场看状态栏就知道是哪种订阅在跑。
#[cfg_attr(not(feature = "datasource-stream"), allow(dead_code))]
fn engine_of(mode: &str) -> &'static str {
    match mode {
        "redis-sub" => "redis",
        "mongo-change" => "mongodb",
        "pg-notify" => "postgresql",
        _ => "sql",
    }
}

#[cfg_attr(not(feature = "datasource-stream"), allow(dead_code))]
fn reconnect_ms_of(node: &RuntimeNode) -> u64 {
    node.config
        .get("reconnectMs")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_RECONNECT_MS)
        .max(100)
}

fn poll_ms_of(node: &RuntimeNode) -> u64 {
    node.config
        .get("pollMs")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_POLL_MS)
        .max(50)
}

/// 订阅过滤条件：既吃对象（面板保存的形态），也吃 JSON 字符串（手填的形态）。
#[cfg(feature = "datasource-stream")]
fn filter_of(node: &RuntimeNode) -> FlowResult<Option<Value>> {
    match node.config.get("filter") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(map)) if map.is_empty() => Ok(None),
        Some(Value::Object(_)) => Ok(node.config.get("filter").cloned()),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::String(s)) => serde_json::from_str::<Value>(s.trim())
            .map(Some)
            .map_err(|e| FlowError::Config(format!("filter 不是合法 JSON：{}（{e}）", s.trim()))),
        Some(other) => Err(FlowError::Config(format!("filter 必须是 JSON 对象：{other}"))),
    }
}

/// 静态配置读成一条 spec：缺字段的报配置错误，未知模式报不支持（都在驱动层裁决）。
#[cfg(feature = "datasource-stream")]
fn spec_of(node: &RuntimeNode, db_type: &str) -> FlowResult<StreamSpec> {
    let mode = mode_of(node, db_type);
    let channel = node
        .config
        .get("channel")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let sql = node
        .config
        .get("sql")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let filter = filter_of(node)?;
    StreamSpec::from_config(&mode, &channel, &sql, filter, poll_ms_of(node))
        .map_err(|e| FlowError::Config(e.message()))
}

impl DbStreamExec {
    pub fn new() -> Self {
        Self
    }

    /// 持锁算决策：同步取一条事件、判断退避窗口、或标记需要打开。
    #[cfg(feature = "datasource-stream")]
    fn step(&self, node: &RuntimeNode, gap: Duration) -> PollStep {
        let mut table = streams().lock().expect("stream table poisoned");
        let state = table.entry(node.id.clone()).or_default();
        if let Some(session) = state.session.as_mut() {
            match session.rx.try_recv() {
                Ok(value) => PollStep::Event {
                    value,
                    mode: state.mode.clone(),
                    channel: state.channel.clone(),
                    reconnects: state.reconnects,
                },
                // 会话在、此刻没事件：静默在线。
                Err(TryRecvError::Empty) => PollStep::Idle,
                Err(TryRecvError::Disconnected) => {
                    tracing::warn!(
                        node = %node.id,
                        mode = %state.mode,
                        channel = %state.channel,
                        "数据库订阅会话断开，按 reconnectMs 重连"
                    );
                    state.drop_session(gap);
                    PollStep::Idle
                }
            }
        } else if state.not_before.is_some_and(|t| Instant::now() < t) {
            PollStep::Idle
        } else {
            PollStep::NeedOpen
        }
    }

    /// 打开会话并安装到状态表。失败时设置退避窗口后如实上抛。
    #[cfg(feature = "datasource-stream")]
    async fn open_session(&self, node: &RuntimeNode, gap: Duration) -> FlowResult<()> {
        let cfg = db_config(node)?;
        let db_type = cfg.db_type.as_str().to_string();
        let spec = spec_of(node, &db_type)?;
        let mode = spec.mode().to_string();
        let channel = spec.channel();
        let timeout = timeout_of(node);
        match db_driver::open_stream(&cfg, &spec, timeout).await {
            Ok(session) => {
                let mut table = streams().lock().expect("stream table poisoned");
                let state = table.entry(node.id.clone()).or_default();
                state.session = Some(session);
                state.not_before = None;
                state.mode = mode.clone();
                state.channel = channel.clone();
                tracing::info!(
                    node = %node.id,
                    mode = %mode,
                    channel = %channel,
                    "数据库订阅会话已建立"
                );
                Ok(())
            }
            Err(err) => {
                let mut table = streams().lock().expect("stream table poisoned");
                let state = table.entry(node.id.clone()).or_default();
                state.not_before = Some(Instant::now() + gap);
                state.reconnects = state.reconnects.saturating_add(1);
                state.mode = mode.clone();
                state.channel = channel.clone();
                let reconnects = state.reconnects;
                drop(table);
                Err(FlowError::Config(format!(
                    "订阅打开失败（{mode}/{channel}，第 {reconnects} 次）：{}，{}ms 后重连",
                    err.message(),
                    gap.as_millis()
                )))
            }
        }
    }
}

impl Default for DbStreamExec {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl NodeExecutor for DbStreamExec {
    fn handles(&self) -> &'static str {
        "idaq-db-stream"
    }

    fn kind(&self) -> NodeKind {
        NodeKind::Inject
    }

    /// 手动探针：源节点的入站消息直接测下游链路（与 56 的「自己出消息」不冲突）。
    fn transform(&self, _node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
        Ok(TransformOut::Value(payload))
    }

    fn io_period_ms(&self, node: &RuntimeNode) -> Option<u64> {
        Some(poll_ms_of(node))
    }

    async fn poll(&self, node: &RuntimeNode) -> FlowResult<Value> {
        #[cfg(feature = "datasource-stream")]
        {
            let started = Instant::now();
            let gap = Duration::from_millis(reconnect_ms_of(node));
            match self.step(node, gap) {
                PollStep::Event {
                    value,
                    mode,
                    channel,
                    reconnects,
                } => Ok(serde_json::json!({
                    "payload": value,
                    "engine": engine_of(&mode),
                    "mode": mode,
                    "channel": channel,
                    "reconnects": reconnects,
                    "elapsedMs": started.elapsed().as_millis() as u64,
                })),
                PollStep::Idle => Ok(Value::Null),
                PollStep::NeedOpen => {
                    // 先开会话：开成功后当拍仍返回 Null（事件下一拍才可能到），
                    // 打开失败如实上抛，红点 + 进 catch。
                    self.open_session(node, gap).await?;
                    Ok(Value::Null)
                }
            }
        }
        #[cfg(not(feature = "datasource-stream"))]
        {
            let _ = node;
            Err(FlowError::Config(
                "当前构建未启用库端订阅执行体（datasource-stream）".into(),
            ))
        }
    }
}

#[cfg(all(test, feature = "datasource-stream"))]
mod tests {
    use super::*;
    use crate::graph::NodeKind;
    use serde_json::json;
    use std::collections::HashMap as StdHashMap;

    fn stream_node(config: Value) -> RuntimeNode {
        let config = match config {
            Value::Object(map) => map,
            _ => serde_json::Map::new(),
        };
        RuntimeNode {
            id: "st1".into(),
            kind: NodeKind::Inject,
            wires: vec![vec![]],
            config,
            deps: StdHashMap::new(),
        }
    }

    fn db_node(config: Value, db_type: &str) -> RuntimeNode {
        let mut node = stream_node(config);
        node.deps = StdHashMap::from_iter([(
            "cfg-db".to_string(),
            serde_json::Map::from_iter([
                ("id".to_string(), json!("cfg-db")),
                ("type".to_string(), json!("idaq-db-config")),
                ("dbType".to_string(), json!(db_type)),
                ("host".to_string(), json!("127.0.0.1")),
                ("port".to_string(), json!(6379)),
                ("database".to_string(), json!("0")),
            ]),
        )]);
        node
    }

    fn fake_session() -> StreamSession {
        let (_tx, rx) = tokio::sync::mpsc::unbounded_channel();
        StreamSession {
            rx,
            done: tokio::spawn(async {}),
        }
    }

    #[test]
    fn mode_defaults_follow_db_type() {
        let node = stream_node(json!({}));
        assert_eq!(mode_of(&node, "redis"), "redis-sub");
        assert_eq!(mode_of(&node, "mongodb"), "mongo-change");
        assert_eq!(mode_of(&node, "postgresql"), "pg-notify");
        assert_eq!(mode_of(&node, "mysql"), "sql-poll");
        // 显式配置优先，不被库型覆盖
        let node = stream_node(json!({"mode": "sql-poll"}));
        assert_eq!(mode_of(&node, "redis"), "sql-poll");
    }

    #[test]
    fn periods_have_sane_floor() {
        assert_eq!(poll_ms_of(&stream_node(json!({}))), DEFAULT_POLL_MS);
        assert_eq!(poll_ms_of(&stream_node(json!({"pollMs": 5}))), 50);
        assert_eq!(reconnect_ms_of(&stream_node(json!({}))), DEFAULT_RECONNECT_MS);
        assert_eq!(reconnect_ms_of(&stream_node(json!({"reconnectMs": 0}))), 100);
    }

    #[test]
    fn engine_names_are_stable() {
        assert_eq!(engine_of("redis-sub"), "redis");
        assert_eq!(engine_of("mongo-change"), "mongodb");
        assert_eq!(engine_of("pg-notify"), "postgresql");
        assert_eq!(engine_of("sql-poll"), "sql");
    }

    #[test]
    fn spec_requires_channel_and_sql_per_mode() {
        // redis-sub 缺频道名 → 配置错误，且文案指名频道
        let node = stream_node(json!({"mode": "redis-sub"}));
        let err = spec_of(&node, "redis").expect_err("缺频道必须报错");
        assert!(err.to_string().contains("频道"), "实际：{err}");

        // sql-poll 缺 SQL → 配置错误
        let node = stream_node(json!({"mode": "sql-poll"}));
        let err = spec_of(&node, "mysql").expect_err("缺 SQL 必须报错");
        assert!(err.to_string().contains("SQL"), "实际：{err}");

        // 齐全时组出正确的 spec
        let node = stream_node(json!({"mode": "redis-sub", "channel": "plant:events"}));
        let spec = spec_of(&node, "redis").expect("应能组出 spec");
        assert_eq!(spec.mode(), "redis-sub");
        assert_eq!(spec.channel(), "plant:events");
    }

    #[test]
    fn filter_accepts_object_and_json_string_only() {
        let node = stream_node(json!({"filter": {"status": "ok"}}));
        assert_eq!(filter_of(&node).unwrap(), Some(json!({"status": "ok"})));

        let node = stream_node(json!({"filter": "{\"a\":1}"}));
        assert_eq!(filter_of(&node).unwrap(), Some(json!({"a": 1})));

        // 空容器视为「不设过滤」，不是「过滤成空集」
        assert_eq!(filter_of(&stream_node(json!({"filter": ""}))).unwrap(), None);
        assert_eq!(filter_of(&stream_node(json!({"filter": {}}))).unwrap(), None);

        let node = stream_node(json!({"filter": "not json"}));
        assert!(filter_of(&node).is_err());
    }

    #[tokio::test]
    async fn queued_event_is_emitted_then_idle_is_null() {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let session = StreamSession {
            rx,
            done: tokio::spawn(async {}),
        };
        tx.send(json!({"id": 7})).unwrap();
        streams().lock().unwrap().insert(
            "q-node".into(),
            StreamState::with_session(session, "redis-sub", "plant:events"),
        );

        let exec = DbStreamExec::new();
        let mut node = stream_node(json!({"mode": "redis-sub", "channel": "plant:events"}));
        node.id = "q-node".into();

        let first = exec.poll(&node).await.expect("取事件不应失败");
        assert_eq!(first.get("payload").unwrap(), &json!({"id": 7}));
        assert_eq!(first.get("engine").unwrap(), &json!("redis"));
        assert_eq!(first.get("mode").unwrap(), &json!("redis-sub"));
        assert_eq!(first.get("channel").unwrap(), &json!("plant:events"));
        assert_eq!(first.get("reconnects").unwrap(), &json!(0));

        // 队列空 → Null（引擎对 Null 不路由、不改状态）
        let second = exec.poll(&node).await.expect("空轮询不应失败");
        assert!(second.is_null(), "空轮询必须是 Null，实际 {second}");

        streams().lock().unwrap().remove("q-node");
    }

    #[tokio::test]
    async fn disconnect_marks_backoff_and_never_fakes_data() {
        let session = fake_session();
        streams().lock().unwrap().insert(
            "d-node".into(),
            StreamState::with_session(session, "mongo-change", "meters"),
        );
        let exec = DbStreamExec::new();
        let mut node = stream_node(json!({"mode": "mongo-change", "channel": "meters"}));
        node.id = "d-node".into();

        // 对端关闭 → try_recv 报 Disconnected：清会话、设退避、当拍 Null（绝不造假数据）
        let got = exec.poll(&node).await.expect("断开当拍不应报错");
        assert!(got.is_null());
        {
            let table = streams().lock().unwrap();
            let state = table.get("d-node").expect("状态应保留");
            assert!(state.session.is_none(), "会话必须被清掉");
            assert_eq!(state.reconnects, 1, "重连次数应 +1");
            assert!(state.not_before.is_some(), "必须设置退避窗口");
        }
        streams().lock().unwrap().remove("d-node");
    }

    #[tokio::test]
    async fn open_without_db_config_is_config_error() {
        // 没有配置节点引用 → 打开阶段必须明确报配置错误，而不是静默空转
        let exec = DbStreamExec::new();
        let mut node = stream_node(json!({"mode": "redis-sub", "channel": "c"}));
        node.id = "noconf-node".into();
        let err = exec.poll(&node).await.expect_err("缺配置节点必须报错");
        assert!(
            err.to_string().contains("配置节点") || err.to_string().contains("db"),
            "实际：{err}"
        );
        streams().lock().unwrap().remove("noconf-node");
    }

    #[tokio::test]
    async fn reopen_failure_reports_backoff_window() {
        // 有配置节点但指向不可达地址：打开失败要报「第 N 次 / Nms 后重连」
        let exec = DbStreamExec::new();
        let mut node = db_node(
            json!({"mode": "redis-sub", "channel": "c", "reconnectMs": 200}),
            "redis",
        );
        node.id = "fail-node".into();
        node.deps.get_mut("cfg-db").unwrap().insert(
            "port".to_string(),
            json!(1), // 必然连不上的端口
        );
        let err = exec
            .poll(&node)
            .await
            .expect_err("连不上必须如实报错");
        let text = err.to_string();
        assert!(text.contains("订阅打开失败"), "实际：{text}");
        assert!(text.contains("200ms 后重连"), "实际：{text}");
        streams().lock().unwrap().remove("fail-node");
    }
}