//! Tokio 任务图宿主：消息路由、部署 diff、测试探针、15s 优雅关闭。
//!
//! 一条消息只带 `from + payload`；目标端口由共享 wiring 表在**发送瞬间**决定，
//! 因此连线变化不需要重启节点。配置变化才重启对应节点。
//! 真实协议 IO 属步骤 4；本轮 Inject/Debug/Pass 已可端到端联通测试。

use std::{
    collections::BTreeSet,
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use serde_json::Value;
use tokio::sync::{broadcast, mpsc, Mutex, RwLock};
use tokio::task::JoinHandle;

use super::diff::diff_graphs;
use super::graph::{FlowGraph, NodeKind, RuntimeNode};
use super::registry::{DebugMeta, NodeExecutor, TransformOut};
use crate::error::{FlowError, FlowResult};

#[derive(Debug, Clone, Serialize)]
pub struct RoutedMessage {
    pub from: String,
    pub to: String,
    pub port: usize,
    /// 引擎级消息追踪 id（对齐 Node-RED `msg._msgid` 观测语义）：时间戳前缀 + 进程内序号。
    pub msg_id: String,
    pub payload: Value,
}

/// debug 节点捕获的调试输出（2026-12-17）。
/// 与 RoutedMessage（连线路由追踪）分通道：debug 是汇节点、无下游，路由追踪抓不到它，
/// 必须有自己的观测记录。比 Node-RED 的 debug 消息更丰富：带 flow_id 支持多流程隔离。
#[derive(Debug, Clone, Serialize)]
pub struct DebugMessage {
    /// debug 节点 id。
    pub node_id: String,
    /// 所属流程 id（Node-RED 无此维度，我们多流程互不串台的关键）。
    pub flow_id: String,
    /// 节点显示名（Node-RED `name`）。
    pub name: String,
    /// 取值来源：`payload` / `msg.<属性路径>` / `jsonata` / `full`（整条消息）。
    pub property: String,
    /// 引擎级消息追踪 id。
    pub msg_id: String,
    /// 要显示的调试值（已按配置求值）。
    pub value: Value,
    /// 捕获时刻（unix 毫秒）。
    pub ts: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct EngineStatus {
    pub running: bool,
    pub flow_id: String,
    pub node_count: usize,
    pub edge_count: usize,
    pub generation: u64,
}

/// 节点运行状态（P0-2，对齐 Node-RED `node.status({fill, shape, text})` 画布状态点）。
///
/// `state` 用色名（green/yellow/red/blue/grey）——前端画布据此渲染节点角标圆点；
/// 引擎自动产生（poll 成败/退避/错误/丢弃/启动），快照模式：`node_status_snapshot()`
/// 返回每节点最新状态，只在内容变化时更新（重播抑制由调用方按 state+text 去重）。
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct NodeStatus {
    pub node_id: String,
    pub state: String,
    /// 状态点形状（对齐 Node-RED status.shape）：dot=实心 / ring=空心环。缺省 dot。
    #[serde(default = "default_status_shape")]
    pub shape: String,
    pub text: String,
    /// 状态产生的 unix 毫秒（前端可显示"多久前"）
    pub ts: u64,
    /// 该节点最近一次**真实产出**的消息体（表 18「节点最新值」）。
    ///
    /// 运行画面据此取值：出端口为 0 的显示族节点（62 `idaq-ui-table` / 63 `idaq-ui-web`）
    /// 根本不产生路由消息，只能从状态快照读到它算出来的画面补丁；其它节点顺带受益
    /// （不必依赖 debug 游标也能拿到最新一条）。丢弃（`Drop`）不算产出，不改写本字段。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest: Option<Value>,
}

fn default_status_shape() -> String { "dot".to_string() }

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
struct Envelope {
    source: String,
    msg_id: String,
    payload: Value,
}

/// 进程内消息序号（msg_id 后缀），纯 std 无新依赖。
static MSG_SEQ: AtomicU64 = AtomicU64::new(0);

/// 生成引擎级消息 id：`{unix_ms}-{seq}`——唯一性由 (时间戳, 序号) 双轴保证。
fn next_msg_id() -> String {
    let seq = MSG_SEQ.fetch_add(1, Ordering::Relaxed);
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{ms}-{seq}")
}

#[derive(Debug)]
struct EngineContext {
    wiring: RwLock<HashMap<String, Vec<Vec<String>>>>,
    /// 错误监听表（P0-7，Node-RED catch 机制）：monitored_node_id → 监听它的 catch 节点列表。
    error_wiring: RwLock<HashMap<String, Vec<String>>>,
    /// 节点状态快照（P0-2）：node_id → 最新状态；只在 state+text 变化时覆盖。
    status_map: Mutex<HashMap<String, NodeStatus>>,
    senders: RwLock<HashMap<String, mpsc::UnboundedSender<Envelope>>>,
    shutdown: broadcast::Sender<()>,
    debug: broadcast::Sender<RoutedMessage>,
    /// 路由日志：存 (全局单调序号, 消息)。序号取代数组下标做游标——
    /// 日志满 2048 滚动 remove(0) 后，数组下标游标会永久错位收不到新消息（P0 修复 2026-12-18）。
    debug_log: Arc<Mutex<Vec<(u64, RoutedMessage)>>>,
    route_seq: AtomicU64,
    /// debug 节点捕获通道（独立 RoutedMessage：汇节点无下游路由，需单独观测）。
    debug_capture: broadcast::Sender<DebugMessage>,
    debug_capture_log: Arc<Mutex<Vec<(u64, DebugMessage)>>>,
    capture_seq: AtomicU64,
    /// debug statusType=counter 的每节点计数（Node-RED node.counter 语义）。
    debug_counters: Mutex<HashMap<String, u64>>,
    /// counter 防抖：每节点上次状态写入时刻（unix ms）。
    counter_times: Mutex<HashMap<String, u64>>,
}

/// 写入节点状态（快照去重：state+text 相同不覆盖，ts 保持首次产生时间）。
///
/// 原地改 state/text/ts，**保留 `latest`**——状态点刷新不能把画面最新值抹掉。
async fn set_node_status(ctx: &EngineContext, node_id: &str, state: &str, text: String) {
    let mut map = ctx.status_map.lock().await;
    let entry = map.entry(node_id.to_string()).or_insert_with(|| NodeStatus {
        node_id: node_id.to_string(),
        state: state.to_string(),
        shape: default_status_shape(),
        text: text.clone(),
        ts: now_ms(),
        latest: None,
    });
    if entry.state != state || entry.text != text {
        entry.state = state.to_string();
        entry.text = text;
        entry.ts = now_ms();
    }
}

/// 写入节点最新值（表 18）：每次真实产出消息时调用，状态点不变。
async fn set_node_latest(ctx: &EngineContext, node_id: &str, payload: Value) {
    let mut map = ctx.status_map.lock().await;
    let entry = map.entry(node_id.to_string()).or_insert_with(|| NodeStatus {
        node_id: node_id.to_string(),
        state: "grey".to_string(),
        shape: default_status_shape(),
        text: "待运行".to_string(),
        ts: now_ms(),
        latest: None,
    });
    entry.latest = Some(payload);
}

/// debug 节点状态写入（对齐 Node-RED status 三要素 fill/shape/text）。
/// 与 set_node_status 同款去重：三要素都相同不覆盖、ts 保持首次产生时间，保留 latest。
async fn set_debug_status(ctx: &EngineContext, node_id: &str, state: &str, shape: &str, text: String) {
    let mut map = ctx.status_map.lock().await;
    let entry = map.entry(node_id.to_string()).or_insert_with(|| NodeStatus {
        node_id: node_id.to_string(),
        state: state.to_string(),
        shape: shape.to_string(),
        text: text.clone(),
        ts: now_ms(),
        latest: None,
    });
    if entry.state != state || entry.shape != shape || entry.text != text {
        entry.state = state.to_string();
        entry.shape = shape.to_string();
        entry.text = text;
        entry.ts = now_ms();
    }
}

/// 构建 catch 错误监听表：type=="idaq-catch" 的节点读 `scope`（空=监听全部非 config 节点）。
fn build_error_wiring(graph: &FlowGraph) -> HashMap<String, Vec<String>> {
    let mut table: HashMap<String, Vec<String>> = HashMap::new();
    let catch_nodes: Vec<&RuntimeNode> = graph
        .nodes
        .iter()
        .filter(|n| {
            n.config
                .get("type")
                .and_then(|v| v.as_str())
                .map(|t| t == "idaq-catch")
                .unwrap_or(false)
        })
        .collect();
    for catch in catch_nodes {
        let scope: Vec<String> = catch
            .config
            .get("scope")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let targets: Vec<String> = if scope.is_empty() {
            graph
                .nodes
                .iter()
                .filter(|n| n.id != catch.id && n.kind != NodeKind::Config)
                .map(|n| n.id.clone())
                .collect()
        } else {
            scope
        };
        for t in targets {
            table.entry(t).or_default().push(catch.id.clone());
        }
    }
    table
}

/// 断线重连指数退避：第 n 次连续失败 → base × 2^n，封顶 60s；成功归零由调用方复位。
/// 抽成纯函数：退避策略可独立测试，不绑 IO。
fn backoff_ms(base: u64, consecutive_failures: u32) -> u64 {
    let factor = 1u64 << consecutive_failures.min(6);
    (base.saturating_mul(factor)).min(60_000)
}

fn spawn_node(
    node: RuntimeNode,
    executor: Option<Arc<dyn NodeExecutor>>,
    ctx: Arc<EngineContext>,
    flow_id: String,
) -> (String, mpsc::UnboundedSender<Envelope>, JoinHandle<()>) {
    let (tx, rx) = mpsc::unbounded_channel::<Envelope>();
    let mut shutdown = ctx.shutdown.subscribe();
    // flow 作用域上下文：执行器只拿到 node，引擎在此把流程 id 注入 deps（Node-RED flow context 语义）。
    let mut node = node;
    node.config.insert("__flow_id__".into(), serde_json::json!(flow_id));
    let id = node.id.clone();
    let io_period = executor.as_ref().and_then(|e| e.io_period_ms(&node));
    let once_delay = executor.as_ref().and_then(|e| e.once_delay_ms(&node));
    let initial_delay = executor
        .as_ref()
        .map(|e| e.initial_delay_ms(&node))
        .unwrap_or(0);
    let handle = tokio::spawn(async move {
        let mut rx = rx;
        let mut backoff_failures: u32 = 0;
        // inject once：部署后 onceDelay 先触发一次（Node-RED setTimeout → 发一次 → repeaterSetup）。
        // 与 repeat/crontab 独立：没有周期配置时也会发这一次。
        let mut once_pending = once_delay.is_some();
        let mut once_at = tokio::time::Instant::now()
            + Duration::from_millis(once_delay.unwrap_or(0));
        // 首次 poll 延时（缺省立即）；有 once 待触发时先等 once，由它把轮询接上。
        let mut polling = once_delay.is_none() && io_period.is_some();
        let mut next_poll =
            tokio::time::Instant::now() + Duration::from_millis(initial_delay);
        loop {
            tokio::select! {
                _ = shutdown.recv() => break,
                // 一次性触发（inject once）：独立于周期轮询；失败如实标红并进 catch。
                _ = tokio::time::sleep_until(once_at), if once_pending => {
                    once_pending = false;
                    let exec = executor.as_ref().expect("once implies executor");
                    match exec.fire_once(&node).await {
                        Ok(payload) => {
                            if payload.is_null() {
                                tracing::trace!(node = %node.id, "flow once empty");
                            } else {
                                let msg_id = next_msg_id();
                                set_node_status(&ctx, &node.id, "green", "触发一次".into()).await;
                                route_payload(&node, &ctx, &msg_id, TransformOut::Value(payload)).await;
                            }
                        }
                        Err(err) => {
                            tracing::warn!(node = %node.id, error = %err, "flow once trigger failed");
                            set_node_status(&ctx, &node.id, "red", err.to_string()).await;
                            route_error(&node, &ctx, &next_msg_id(), &err).await;
                        }
                    }
                    // repeaterSetup：once 发完之后才按 repeat/crontab 起周期轮询。
                    if let Some(base) = io_period {
                        polling = true;
                        next_poll = tokio::time::Instant::now() + Duration::from_millis(base);
                    }
                }
                // IO 型源节点：自持轮询（失败指数退避，不崩链路）。
                _ = tokio::time::sleep_until(next_poll), if polling => {
                    let exec = executor.as_ref().expect("io period implies executor");
                    let base = io_period.expect("checked above");
                    match exec.poll(&node).await {
                        Ok(payload) => {
                            backoff_failures = 0;
                            next_poll = tokio::time::Instant::now() + Duration::from_millis(base);
                            if payload.is_null() {
                                // 空轮询（mqtt-in 收件箱空等）：不路由、不退避、不伪装采集。
                                tracing::trace!(node = %node.id, "flow poll empty");
                            } else {
                                let msg_id = next_msg_id();
                                // P0-2：采集成功 → 绿点
                                set_node_status(&ctx, &node.id, "green", "采集成功".into()).await;
                                route_payload(&node, &ctx, &msg_id, TransformOut::Value(payload)).await;
                            }
                        }
                        Err(err) => {
                            backoff_failures += 1;
                            let wait = backoff_ms(base, backoff_failures);
                            tracing::warn!(node = %node.id, error = %err, wait_ms = wait, "flow io poll failed; backing off");
                            next_poll = tokio::time::Instant::now() + Duration::from_millis(wait);
                            // P0-2：轮询失败 → 红点（含退避时间，边缘自治不静默）
                            set_node_status(
                                &ctx,
                                &node.id,
                                "red",
                                format!("采集失败，{wait}ms 后重试"),
                            )
                            .await;
                            // P0-7：轮询失败同样进 catch 错误流（工业告警刚需），退避逻辑不变。
                            route_error(&node, &ctx, &next_msg_id(), &err).await;
                        }
                    }
                }
                // 入站消息（P0-8：inject 等源节点也接受手动探针，不再与 IO 互斥）。
                incoming = rx.recv() => {
                    let Some(envelope) = incoming else { break };
                    // inject 手动触发：把本次入站消息存到节点级 msg 暂存，
                    // 供 props 的 vt=msg 引用（Node-RED「手动注入」按钮语义）。
                    if node.kind == crate::graph::NodeKind::Inject {
                        crate::context::context().set_msg(&node.id, &envelope.payload);
                    }
                    match transform(&node, envelope.payload.clone()).await {
                        Ok((out, text)) => {
                            // P0-2：处理成功 → 绿点（变换节点活性可见）；执行器可自述更具体的文案
                            let text = text.unwrap_or_else(|| "运行中".to_string());
                            set_node_status(&ctx, &node.id, "green", text).await;
                            route_payload(&node, &ctx, &envelope.msg_id, out).await;
                        }
                        Err(err) => {
                            // P0-2：处理失败 → 红点
                            let reason = err.to_string();
                            set_node_status(&ctx, &node.id, "red", reason.clone()).await;
                            // P0-7（Node-RED catch）：transform 失败 → 错误消息投递给监听的
                            // catch 节点；原消息不再下传（绝不传 Null 污染链路）。
                            route_error(&node, &ctx, &envelope.msg_id, &err).await;
                        }
                    }
                }
            }
        }
        tracing::info!(node = %node.id, "flow node task stopped");
    });
    (id, tx, handle)
}

/// 按共享 wiring 表把消息路由到下游（发送瞬间决定端口，连线变化不重启）。
/// `Drop` 语义：边缘自治节点（死区/坏值）判定丢弃 → 不路由，只记 info 日志。
/// `Multi` 语义（P0-1，对齐 Node-RED send）：外层下标=输出端口，内层=同口多条。
/// debug 节点输出：按 Node-RED 全部去向处理——tosidebar 捕获 / console 日志 / tostatus 状态点。
async fn capture_debug(
    node: &RuntimeNode,
    ctx: &Arc<EngineContext>,
    msg_id: &str,
    value: Value,
    property: String,
    meta: DebugMeta,
) {
    // 对齐 Node-RED debugMaxLength：捕获值（字符串/数组）按上限截断，避免超大报文把捕获通道和前端撑爆。
    let value = crate::executors::debug::truncate_debug_value(
        value,
        crate::executors::debug::debug_max_length(&node.config),
    );
    // ── ① tostatus：写节点状态点（auto/msg/jsonata/counter + error/status 转发）──
    if let Some(status) = meta.status {
        let mut state = "grey".to_string();
        let mut shape = "dot".to_string();
        let mut text = status.text.clone();
        // Node-RED 合成顺序：基础值 → error 覆盖 → msg.status 覆盖（后者可盖前者）。
        if let Some(err_msg) = status.error_text {
            state = "red".to_string();
            text = err_msg;
        }
        if let Some((fill, sp, override_text)) = status.status_override {
            state = fill;
            shape = sp;
            text = override_text;
        }
        if status.kind == "counter" {
            // counter：blue/ring + 节点计数；100ms 内连发则 200ms 防抖写最新值（Node-RED 同款）。
            let (n, elapsed) = {
                let mut counters = ctx.debug_counters.lock().await;
                let n = counters.entry(node.id.clone()).or_insert(0);
                *n += 1;
                let now = now_ms();
                let mut times = ctx.counter_times.lock().await;
                let last = times.entry(node.id.clone()).or_insert(0);
                let elapsed = now.saturating_sub(*last);
                *last = now;
                (*n, elapsed)
            };
            state = "blue".to_string();
            shape = "ring".to_string();
            text = n.to_string();
            if elapsed > 100 {
                set_debug_status(ctx, &node.id, &state, &shape, text).await;
            } else {
                // 防抖：200ms 后写当时的最新计数（多次触发只留最后一次 scheduled）。
                let ctx2 = ctx.clone();
                let id2 = node.id.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    let n = {
                        let counters = ctx2.debug_counters.lock().await;
                        counters.get(&id2).copied().unwrap_or(0).to_string()
                    };
                    set_debug_status(&ctx2, &id2, "blue", "ring", n).await;
                });
            }
        } else {
            set_debug_status(ctx, &node.id, &state, &shape, text).await;
        }
    }

    // ── ② console：输出运行时日志（独立进程可采集，对齐 Node-RED node.log）──
    if meta.console {
        tracing::info!(node = %node.id, msg_id = %msg_id, value = %value, "debug console output");
    }

    // ── ③ tosidebar：写独立调试捕获通道（供 FlowDebugPanel / Agent API 回读）──
    if !meta.to_sidebar {
        return;
    }
    let flow_id = node
        .config
        .get("__flow_id__")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let name = node
        .config
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let message = DebugMessage {
        node_id: node.id.clone(),
        flow_id,
        name,
        property,
        msg_id: msg_id.to_string(),
        value,
        ts: now_ms(),
    };
    {
        let mut log = ctx.debug_capture_log.lock().await;
        let seq = ctx.capture_seq.fetch_add(1, Ordering::Relaxed) + 1;
        log.push((seq, message.clone()));
        if log.len() > 2048 {
            log.remove(0);
        }
    }
    let _ = ctx.debug_capture.send(message);
}

async fn route_payload(
    node: &RuntimeNode,
    ctx: &Arc<EngineContext>,
    msg_id: &str,
    outcome: TransformOut,
) {
    // Delayed（delay 节点）：sleep 后按 Multi 展开路由（box 避开 async 递归）。
    if let TransformOut::Delayed { payload, delay_ms } = outcome {
        tokio::time::sleep(Duration::from_millis(delay_ms.min(60_000))).await;
        tracing::debug!(node = %node.id, delay_ms, "flow delayed dispatch");
        Box::pin(route_payload(node, ctx, msg_id, TransformOut::Multi(payload))).await;
        return;
    }
    // 统一展开成 (port, messages) 列表：Value → 单口单条；Multi → 按下标分端口。
    // Debug 变体（debug 汇节点）：写入独立捕获通道，不路由下游（汇节点本就无连线）。
    // 比 RoutedMessage 多带 node_id/flow_id/name/property，供调试面板按流程/节点观测。
    if let TransformOut::Debug { value, property, meta } = outcome {
        capture_debug(node, ctx, msg_id, value, property, meta).await;
        return;
    }
    let by_port: Vec<(usize, Vec<Value>)> = match outcome {
        TransformOut::Value(v) => vec![(0, vec![v])],
        TransformOut::Multi(ports) => ports
            .into_iter()
            .enumerate()
            .filter(|(_, msgs)| !msgs.is_empty())
            .collect(),
        TransformOut::Drop(reason) => {
            tracing::info!(node = %node.id, reason = %reason, "flow node dropped message (edge autonomy)");
            // P0-2：丢弃 → 黄点（边缘自治判定，不静默）
            let short = if reason.chars().count() > 40 {
                format!("{}…", reason.chars().take(40).collect::<String>())
            } else {
                reason.clone()
            };
            set_node_status(ctx, &node.id, "yellow", format!("丢弃: {short}")).await;
            return;
        }
        // Delayed 已在上面 box 分派（此分支不可达）
        TransformOut::Delayed { .. } => unreachable!("delayed handled before expansion"),
        // Debug 已在上面提前处理（此分支不可达）
        TransformOut::Debug { .. } => unreachable!("debug handled before expansion"),
    };
    // 表 18「节点最新值」：把本次真实产出的第一条消息记进状态快照（先端口 0，再顺延）。
    // 出端口为 0 的显示族节点（62/63）不产生路由消息，运行画面只能从这里读到画面补丁。
    if let Some(preview) = by_port.iter().find_map(|(_, msgs)| msgs.first()).cloned() {
        set_node_latest(ctx, &node.id, preview).await;
    }
    let targets = {
        let wiring = ctx.wiring.read().await;
        wiring.get(&node.id).cloned().unwrap_or_default()
    };
    // 声明了端口却没连线的节点才是真断线（该告警）；出端口为 0 的汇节点本来就不该有下游。
    let declared_ports = node.wires.len();
    for (port, messages) in by_port {
        let Some(target_ids) = targets.get(port) else {
            if declared_ports == 0 {
                tracing::debug!(
                    from = %node.id,
                    port,
                    "flow sink output consumed in place (no output port declared)"
                );
            } else {
                tracing::warn!(
                    from = %node.id,
                    port,
                    "flow output has no wire; messages not routed"
                );
            }
            continue;
        };
        for payload in messages {
            for target in target_ids {
                let downstream = {
                    let senders = ctx.senders.read().await;
                    senders.get(target).cloned()
                };
                let Some(sender) = downstream else {
                    tracing::warn!(from = %node.id, to = %target, "flow wire target has no live task");
                    continue;
                };
                let _ = sender.send(Envelope {
                    source: node.id.clone(),
                    msg_id: msg_id.to_string(),
                    payload: payload.clone(),
                });
                let routed = RoutedMessage {
                    from: node.id.clone(),
                    to: target.clone(),
                    port,
                    msg_id: msg_id.to_string(),
                    payload: payload.clone(),
                };
                {
                    let mut log = ctx.debug_log.lock().await;
                    let seq = ctx.route_seq.fetch_add(1, Ordering::Relaxed) + 1;
                    log.push((seq, routed.clone()));
                    if log.len() > 2048 {
                        log.remove(0);
                    }
                }
                let _ = ctx.debug.send(routed);
            }
        }
    }
}

/// 错误消息投递（P0-7，对齐 Node-RED catch 语义）：
/// 形状 `{error: {source: {id, type, name}, message}}`；无监听 catch 时保留 warn（不静默）。
async fn route_error(node: &RuntimeNode, ctx: &Arc<EngineContext>, msg_id: &str, err: &FlowError) {
    let ty = node
        .config
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    let name = node
        .config
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let error_msg = serde_json::json!({
        "error": {
            "source": {"id": node.id, "type": ty, "name": name},
            "message": err.to_string(),
        }
    });
    let listeners = ctx
        .error_wiring
        .read()
        .await
        .get(&node.id)
        .cloned()
        .unwrap_or_default();
    if listeners.is_empty() {
        tracing::warn!(
            node = %node.id, node_type = %ty, error = %err,
            "flow executor failed and no catch node is listening"
        );
        return;
    }
    for catch_id in listeners {
        let sender = {
            let senders = ctx.senders.read().await;
            senders.get(&catch_id).cloned()
        };
        let Some(sender) = sender else {
            tracing::warn!(from = %node.id, to = %catch_id, "flow catch target has no live task");
            continue;
        };
        let _ = sender.send(Envelope {
            source: node.id.clone(),
            msg_id: msg_id.to_string(),
            payload: error_msg.clone(),
        });
        let routed = RoutedMessage {
            from: node.id.clone(),
            to: catch_id,
            port: 0,
            msg_id: msg_id.to_string(),
            payload: error_msg.clone(),
        };
        {
            let mut log = ctx.debug_log.lock().await;
            let seq = ctx.route_seq.fetch_add(1, Ordering::Relaxed) + 1;
            log.push((seq, routed.clone()));
            if log.len() > 2048 {
                log.remove(0);
            }
        }
        let _ = ctx.debug.send(routed);
    }
}

/// 执行分发走 registry（E2-M-B/M-C）：查到执行器 → 交给它变换（可 Drop）；查不到 →
/// Unsupported 兜底（透传 + warn，绝不伪装已生效）。Config 类节点不进任务图，不会走到这里。
///
/// 返回（变换产物, 执行器自述的成功状态文案）；文案为 None 时引擎沿用「运行中」。
async fn transform(
    node: &RuntimeNode,
    payload: Value,
) -> FlowResult<(TransformOut, Option<String>)> {
    let ty = node
        .config
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    match crate::registry::builtin().get(ty) {
        Some(exec) => {
            let out = exec.transform_async(node, payload).await?;
            let text = exec.success_status(node, &out);
            Ok((out, text))
        }
        None => {
            tracing::warn!(
                node = %node.id,
                node_type = %ty,
                "flow node has no real runtime implementation yet; passing through"
            );
            Ok((TransformOut::Value(payload), None))
        }
    }
}

pub struct FlowEngine {
    flow_id: String,
    ctx: Arc<EngineContext>,
    tasks: HashMap<String, JoinHandle<()>>,
    graph: FlowGraph,
    generation: u64,
    running: bool,
}

impl FlowEngine {
    pub async fn start(graph: FlowGraph) -> FlowResult<Self> {
        let (shutdown, _) = broadcast::channel(4);
        let (debug, _) = broadcast::channel(256);
        let (debug_capture, _) = broadcast::channel(256);
        let ctx = Arc::new(EngineContext {
            wiring: RwLock::new(graph.wiring.clone()),
            error_wiring: RwLock::new(build_error_wiring(&graph)),
            status_map: Mutex::new(HashMap::new()),
            senders: RwLock::new(HashMap::new()),
            shutdown,
            debug,
            debug_log: Arc::new(Mutex::new(Vec::new())),
            route_seq: AtomicU64::new(0),
            debug_capture,
            debug_capture_log: Arc::new(Mutex::new(Vec::new())),
            capture_seq: AtomicU64::new(0),
            debug_counters: Mutex::new(HashMap::new()),
            counter_times: Mutex::new(HashMap::new()),
        });
        let mut engine = Self {
            flow_id: graph.id.clone(),
            ctx,
            tasks: HashMap::new(),
            graph,
            generation: 0,
            running: true,
        };
        let ids = engine.graph.node_ids();
        engine.restart_nodes(&ids).await;
        Ok(engine)
    }

    async fn restart_nodes(&mut self, ids: &[String]) {
        for id in ids {
            let Some(node) = self.graph.nodes.iter().find(|n| &n.id == id).cloned() else {
                continue;
            };
            if node.kind == NodeKind::Config {
                continue;
            }
            if let Some(old) = self.tasks.remove(id) {
                old.abort();
            }
            // P0-2：重启即标记已部署（蓝点），同步写入避免快照空窗。
            set_node_status(&self.ctx, id, "blue", "已部署".into()).await;
            let ty = node
                .config
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let executor = crate::registry::builtin().get(ty);
            let (node_id, tx, handle) = spawn_node(node, executor, self.ctx.clone(), self.flow_id.clone());
            self.tasks.insert(node_id.clone(), handle);
            self.ctx.senders.write().await.insert(node_id, tx);
        }
    }

    /// 部署新图：只重启配置变更节点；连线变更刷新共享路由表；删除节点 abort 任务。
    pub async fn deploy(&mut self, graph: FlowGraph) -> FlowResult<Vec<String>> {
        let diff = diff_graphs(&self.graph, &graph);
        let mut restart: BTreeSet<String> = diff.added.iter().cloned().collect();
        for id in diff.changed_config.iter() {
            restart.insert(id.clone());
        }
        // 停止后重新 deploy 属于冷启动：diff 全空，但任务表已清空，必须全量拉起。
        if !self.running {
            restart.extend(graph.node_ids());
        }

        for id in &diff.removed {
            if let Some(handle) = self.tasks.remove(id) {
                handle.abort();
            }
            self.ctx.senders.write().await.remove(id);
        }
        *self.ctx.wiring.write().await = graph.wiring.clone();
        *self.ctx.error_wiring.write().await = build_error_wiring(&graph);
        self.graph = graph;
        let restart_list: Vec<String> = restart.into_iter().collect();
        self.restart_nodes(&restart_list).await;
        self.generation += 1;
        self.running = true;
        Ok(restart_list)
    }

    /// 测试探针：把一条消息直接投进任意节点（模拟 inject 按钮 / Agent API 联通测试）。
    pub async fn emit(&self, node_id: &str, payload: Value) -> FlowResult<()> {
        self.emit_with_msg_id(node_id, payload).await.map(|_| ())
    }

    /// 运行态改单个节点的配置键（节点按钮 toggle 的即时语义，对齐 Node-RED：点了立刻生效，
    /// 不等重新部署）。只改内存里的运行时配置并重建该节点任务；不动它的状态点（toggle
    /// 不该把调试计数/状态文字冲成「已部署」），也不写任何工程文件。
    pub async fn patch_node_config(
        &mut self,
        node_id: &str,
        patch: &serde_json::Map<String, Value>,
    ) -> FlowResult<()> {
        let Some(idx) = self.graph.nodes.iter().position(|n| n.id == node_id) else {
            return Err(FlowError::Config(format!("节点 {node_id} 不存在")));
        };
        for (k, v) in patch {
            self.graph.nodes[idx].config.insert(k.clone(), v.clone());
        }
        let node = self.graph.nodes[idx].clone();
        if node.kind == NodeKind::Config {
            return Ok(());
        }
        if let Some(old) = self.tasks.remove(node_id) {
            old.abort();
        }
        let ty = node
            .config
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let executor = crate::registry::builtin().get(ty);
        let (id, tx, handle) = spawn_node(node, executor, self.ctx.clone(), self.flow_id.clone());
        self.tasks.insert(id, handle);
        self.ctx.senders.write().await.insert(node_id.to_string(), tx);
        Ok(())
    }

    /// 与 emit 同源，但返回本次投递的 msg_id——供 HTTP 入口等需要「发出请求→等对应响应」
    /// 的场景按 msg_id 从路由日志里认领回包（msg_id 沿整条连线链透传，不被 transform 改写）。
    pub async fn emit_with_msg_id(&self, node_id: &str, payload: Value) -> FlowResult<String> {
        if !self.running {
            return Err(FlowError::Stopped(node_id.to_string()));
        }
        let sender = {
            let senders = self.ctx.senders.read().await;
            senders.get(node_id).cloned()
        };
        let sender = sender.ok_or_else(|| FlowError::Stopped(node_id.to_string()))?;
        let msg_id = next_msg_id();
        sender
            .send(Envelope {
                source: "__probe__".into(),
                msg_id: msg_id.clone(),
                payload,
            })
            .map_err(|_| FlowError::Stopped(node_id.to_string()))?;
        Ok(msg_id)
    }

    pub fn subscribe_debug(&self) -> broadcast::Receiver<RoutedMessage> {
        self.ctx.debug.subscribe()
    }

    /// 路由日志增量回读。cursor 是全局单调序号（不是数组下标——下标会被 2048 滚动打乱）。
    /// 返回下一个游标（最后一条的序号）与该序号之后的所有消息；无新消息返回原 cursor。
    /// 游标大于当前最大序号 = 引擎已重建（流程重部署后序号归零）的过期游标：从头回读，
    /// 否则客户端会永远停在旧游标上、再也收不到新消息。
    pub async fn debug_since(&self, cursor: usize) -> (usize, Vec<RoutedMessage>) {
        let log = self.ctx.debug_log.lock().await;
        let last = log.last().map_or(0, |(seq, _)| *seq);
        let after = if cursor as u64 > last { 0 } else { cursor as u64 };
        let messages: Vec<RoutedMessage> = log
            .iter()
            .filter(|(seq, _)| *seq > after)
            .map(|(_, m)| m.clone())
            .collect();
        let next = last.max(after);
        (next as usize, messages)
    }

    /// debug 节点捕获消息订阅（实时 broadcast）。
    pub fn subscribe_debug_capture(&self) -> broadcast::Receiver<DebugMessage> {
        self.ctx.debug_capture.subscribe()
    }

    /// debug 节点捕获消息增量回读（cursor 语义同 debug_since：全局单调序号）。
    pub async fn debug_capture_since(&self, cursor: usize) -> (usize, Vec<DebugMessage>) {
        let log = self.ctx.debug_capture_log.lock().await;
        let last = log.last().map_or(0, |(seq, _)| *seq);
        let after = if cursor as u64 > last { 0 } else { cursor as u64 };
        let messages: Vec<DebugMessage> = log
            .iter()
            .filter(|(seq, _)| *seq > after)
            .map(|(_, m)| m.clone())
            .collect();
        let next = last.max(after);
        (next as usize, messages)
    }

    /// 节点状态快照（P0-2，对齐 Node-RED 画布状态点）：每节点最新状态，
    /// 轮询模式（编辑器试运行 Tauri command / 网关 GET /nodes/status 共用）。
    pub async fn node_status_snapshot(&self) -> Vec<NodeStatus> {
        let mut list: Vec<NodeStatus> = self.ctx.status_map.lock().await.values().cloned().collect();
        list.sort_by(|a, b| a.node_id.cmp(&b.node_id));
        list
    }

    pub fn status(&self) -> EngineStatus {
        EngineStatus {
            running: self.running,
            flow_id: self.flow_id.clone(),
            node_count: self
                .graph
                .nodes
                .iter()
                .filter(|n| n.kind != NodeKind::Config)
                .count(),
            edge_count: self.graph.edge_count(),
            generation: self.generation,
        }
    }

    /// 15s close timeout：到点强杀残留任务，绝不让 deploy 卡死在关不停的节点上。
    pub async fn stop(&mut self) -> FlowResult<()> {
        let _ = self.ctx.shutdown.send(());
        let handles: Vec<(String, JoinHandle<()>)> = self.tasks.drain().collect();
        for (id, mut handle) in handles {
            if tokio::time::timeout(Duration::from_secs(15), &mut handle)
                .await
                .is_err()
            {
                tracing::warn!(node = %id, "flow node close timed out after 15s; aborting");
                handle.abort();
                let _ = handle.await;
            }
        }
        self.ctx.senders.write().await.clear();
        self.running = false;
        Ok(())
    }
}

impl Drop for FlowEngine {
    fn drop(&mut self) {
        let _ = self.ctx.shutdown.send(());
        for (_, handle) in self.tasks.drain() {
            handle.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build_graph, parse_flow_config};
    use serde_json::json;

    fn graph(wires: serde_json::Value) -> FlowGraph {
        let raw: Vec<_> = [
            json!({"id":"v1","type":"tab"}),
            json!({"id":"in","type":"idaq-inject","z":"v1","x":0,"y":0,"wires":wires}),
            json!({"id":"dbg","type":"idaq-debug","z":"v1","x":100,"y":0,"wires":[[]]}),
            json!({"id":"alt","type":"idaq-debug","z":"v1","x":100,"y":80,"wires":[[]]}),
        ]
        .iter()
        .map(|v| v.as_object().cloned().unwrap())
        .collect();
        let parsed = parse_flow_config(&raw, None);
        build_graph(&parsed, "v1").unwrap()
    }

    /// dbg 节点带自定义配置（tostatus/console 等属性）的图。
    fn graph_debug_with(dbg_config: serde_json::Value) -> FlowGraph {
        let mut dbg = json!({"id":"dbg","type":"idaq-debug","z":"v1","x":100,"y":0,"wires":[[]]});
        if let (Some(obj), Some(cfg)) = (dbg.as_object_mut(), dbg_config.as_object()) {
            for (k, v) in cfg {
                obj.insert(k.clone(), v.clone());
            }
        }
        let raw: Vec<_> = [
            json!({"id":"v1","type":"tab"}),
            dbg,
        ]
        .iter()
        .map(|v| v.as_object().cloned().unwrap())
        .collect();
        let parsed = parse_flow_config(&raw, None);
        build_graph(&parsed, "v1").unwrap()
    }

    #[tokio::test]
    async fn emit_with_msg_id_propagates_through_route() {
        let mut engine = FlowEngine::start(graph(json!([["dbg"]]))).await.unwrap();
        let id = engine.emit_with_msg_id("in", json!({"temperature": 7})).await.unwrap();
        assert!(!id.is_empty(), "返回的 msg_id 不能为空");
        // 路由由节点任务异步完成：轮询等待（旧写法 emit 后立刻回读，必然读到空日志）。
        let mut hit = None;
        for _ in 0..100 {
            let (_, routed) = engine.debug_since(0).await;
            hit = routed.into_iter().find(|r| r.msg_id == id);
            if hit.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let hit = hit.expect("路由日志里必须能用同一 msg_id 认领到回包");
        assert_eq!(hit.payload, json!({"temperature": 7}));
        engine.stop().await.unwrap();
    }

    /// inject `once` 独立语义（Node-RED 20-inject.js）：没有 repeat/crontab 也要在
    /// onceDelay 后发一次；旧实现只在有 io_period 时才轮询，once 永远不触发。
    #[tokio::test]
    async fn inject_once_fires_without_repeat() {
        let raw: Vec<_> = [
            json!({"id":"v1","type":"tab"}),
            json!({
                "id":"in","type":"idaq-inject","z":"v1","x":0,"y":0,
                "once":true,"onceDelay":0.05,
                "props":[{"p":"payload","v":"boot","vt":"str"}],
                "wires":[["dbg"]]
            }),
            json!({"id":"dbg","type":"idaq-debug","z":"v1","x":100,"y":0,"wires":[[]]}),
        ]
        .iter()
        .map(|v| v.as_object().cloned().unwrap())
        .collect();
        let parsed = parse_flow_config(&raw, None);
        let g = build_graph(&parsed, "v1").unwrap();
        let mut engine = FlowEngine::start(g).await.unwrap();
        let mut debug = engine.subscribe_debug();
        let routed = tokio::time::timeout(Duration::from_secs(2), debug.recv())
            .await
            .expect("once 应独立触发（无 repeat/crontab）")
            .expect("debug channel closed");
        assert_eq!(routed.from, "in");
        assert_eq!(routed.to, "dbg");
        assert_eq!(routed.payload, json!({"payload": "boot"}));
        engine.stop().await.unwrap();
    }

    /// debug `active=false`（Node-RED 21-debug.js）：只停侧栏捕获，tostatus 状态点照常。
    #[tokio::test]
    async fn debug_active_false_keeps_status_but_stops_sidebar() {
        let cfg = json!({
            "active": false,
            "tostatus": true,
            "statusType": "msg",
            "statusVal": "payload"
        });
        let mut engine = FlowEngine::start(graph_debug_with(cfg)).await.unwrap();
        let mut capture = engine.subscribe_debug_capture();
        engine.emit("dbg", json!({"payload": 5})).await.unwrap();
        let mut ok = false;
        for _ in 0..20 {
            let snap = engine.node_status_snapshot().await;
            if snap.iter().any(|s| s.node_id == "dbg" && s.text == "5") {
                ok = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(ok, "active=false 时 tostatus 状态点仍应写入");
        assert!(capture.try_recv().is_err(), "active=false 不应写调试侧栏捕获通道");
        engine.stop().await.unwrap();
    }

    /// 节点按钮 toggle 的运行时语义（Node-RED 同款）：运行态改配置立刻生效，不等重新部署。
    #[tokio::test]
    async fn patch_node_config_toggles_debug_active_live() {
        let cfg = json!({"active": true, "tosidebar": true});
        let mut engine = FlowEngine::start(graph_debug_with(cfg)).await.unwrap();
        let mut capture = engine.subscribe_debug_capture();
        engine.emit("dbg", json!({"payload": 1})).await.unwrap();
        let first = tokio::time::timeout(Duration::from_secs(2), capture.recv())
            .await
            .expect("启用时应捕获")
            .unwrap();
        assert_eq!(first.value, json!(1));

        // 运行态关掉：不重新部署，下一条立刻不再进调试侧栏
        engine
            .patch_node_config("dbg", json!({"active": false}).as_object().unwrap())
            .await
            .unwrap();
        engine.emit("dbg", json!({"payload": 2})).await.unwrap();
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert!(capture.try_recv().is_err(), "active=false 后不应再写调试侧栏");

        // 再打开：恢复捕获
        engine
            .patch_node_config("dbg", json!({"active": true}).as_object().unwrap())
            .await
            .unwrap();
        engine.emit("dbg", json!({"payload": 3})).await.unwrap();
        let again = tokio::time::timeout(Duration::from_secs(2), capture.recv())
            .await
            .expect("重新启用后应捕获")
            .unwrap();
        assert_eq!(again.value, json!(3));

        // 不存在的节点如实报错（不静默）
        assert!(engine
            .patch_node_config("nope", json!({"active": true}).as_object().unwrap())
            .await
            .is_err());
        engine.stop().await.unwrap();
    }

    #[tokio::test]
    async fn emit_routes_to_configured_port() {
        let mut engine = FlowEngine::start(graph(json!([["dbg"]]))).await.unwrap();
        let mut debug = engine.subscribe_debug();
        engine.emit("in", json!({"temperature": 42})).await.unwrap();
        let routed = tokio::time::timeout(Duration::from_secs(2), debug.recv())
            .await
            .expect("routed message timeout")
            .expect("debug channel closed");
        assert_eq!(routed.from, "in");
        assert_eq!(routed.to, "dbg");
        assert_eq!(routed.port, 0);
        assert_eq!(routed.payload, json!({"temperature": 42}));
        assert_eq!(engine.status().edge_count, 1);
        engine.stop().await.unwrap();
        assert!(!engine.status().running);
    }

    #[tokio::test]
    async fn debug_node_capture_reaches_dedicated_channel() {
        let mut engine = FlowEngine::start(graph(json!([["dbg"]]))).await.unwrap();
        let mut capture = engine.subscribe_debug_capture();
        // 直接向 debug 汇节点投递（flow_probe 同款）：应被捕获，且不产生连线路由
        engine
            .emit("dbg", json!({"payload": {"temp": 26}, "topic": "t1"}))
            .await
            .unwrap();
        let msg = tokio::time::timeout(Duration::from_secs(2), capture.recv())
            .await
            .expect("debug capture timeout")
            .expect("capture channel closed");
        assert_eq!(msg.node_id, "dbg");
        assert_eq!(msg.flow_id, "v1");
        assert_eq!(msg.value, json!({"temp": 26}));
        assert_eq!(msg.property, "msg.payload");
        assert!(!msg.msg_id.is_empty());
        // 增量回读与 broadcast 一致
        let (cursor, log) = engine.debug_capture_since(0).await;
        assert_eq!(cursor, 1);
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].node_id, "dbg");
        assert_eq!(log[0].value, json!({"temp": 26}));
        // debug 捕获不写连线路由通道（汇节点无下游）
        let (_, routed) = engine.debug_since(0).await;
        assert!(routed.is_empty());
        engine.stop().await.unwrap();
    }

    /// P0 回归（2026-12-18）：日志满 2048 滚动后，数组下标游标会永久卡死收不到新消息。
    /// 游标改为全局单调序号后，滚动不影响增量回读：发 2100 条，取前 2050 条游标，
    /// 再发 5 条，必须能拿到这 5 条且序号递增。
    #[tokio::test]
    async fn debug_capture_cursor_survives_ring_overflow() {
        let mut engine = FlowEngine::start(graph(json!([["dbg"]]))).await.unwrap();
        // 投递 2100 条（超过 2048 上限，触发 remove(0) 滚动）
        for i in 0..2100 {
            engine.emit("dbg", json!({"payload": i})).await.unwrap();
        }
        // 等异步任务处理完：轮询直到日志回读条数稳定在 2048
        let mut cursor = 0usize;
        for _ in 0..200 {
            let (next, log) = engine.debug_capture_since(cursor).await;
            cursor = next;
            if log.len() == 2048 && cursor >= 2100 { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let (c1, log1) = engine.debug_capture_since(cursor).await;
        assert!(log1.is_empty(), "游标已到最新，不应再返回旧消息");
        assert_eq!(c1, cursor, "无新消息时游标保持不变");

        // 滚动后再发 5 条：必须能增量拿到，且游标推进
        for i in 2100..2105 {
            engine.emit("dbg", json!({"payload": i})).await.unwrap();
        }
        let mut got = Vec::new();
        let mut c2 = cursor;
        for _ in 0..100 {
            let (next, log) = engine.debug_capture_since(c2).await;
            c2 = next;
            got.extend(log);
            if got.len() >= 5 { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(got.len(), 5, "滚动后仍能拿到全部 5 条新消息");
        assert!(c2 > c1, "游标必须随新消息推进（旧实现会永久卡在 2048）");
        let vals: Vec<i64> = got.iter().filter_map(|m| m.value.as_i64()).collect();
        assert_eq!(vals, vec![2100, 2101, 2102, 2103, 2104]);
        engine.stop().await.unwrap();
    }

    /// 回归（2026-12-31）：流程重部署（运行态调参 PATCH / deploy）会重建引擎，捕获序号归零。
    /// 客户端手里还是旧游标（> 新引擎最大序号）时必须视为过期游标从头回读——
    /// 否则调试输出在重部署后永远静默（网关控制台实测：PATCH 后 cursor=19 再也拿不到消息）。
    #[tokio::test]
    async fn debug_capture_stale_cursor_after_restart_replays() {
        let mut engine = FlowEngine::start(graph(json!([["dbg"]]))).await.unwrap();
        for i in 0..5 {
            engine.emit("dbg", json!({"payload": i})).await.unwrap();
        }
        let mut cursor = 0usize;
        for _ in 0..100 {
            let (next, log) = engine.debug_capture_since(cursor).await;
            cursor = next;
            if cursor >= 5 { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(cursor, 5, "旧引擎游标推进到 5");
        engine.stop().await.unwrap();

        // 重部署 = 新引擎实例：序号从 1 重新开始
        let mut engine = FlowEngine::start(graph(json!([["dbg"]]))).await.unwrap();
        engine.emit("dbg", json!({"payload": "after-restart"})).await.unwrap();
        let mut got = Vec::new();
        let mut c = cursor;
        for _ in 0..100 {
            let (next, log) = engine.debug_capture_since(c).await;
            c = next;
            got.extend(log);
            if !got.is_empty() { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(got.len(), 1, "过期游标必须从头回读，不能静默");
        assert_eq!(got[0].value, json!("after-restart"));
        assert_eq!(c, 1, "游标回到新引擎的序号");
        engine.stop().await.unwrap();
    }

    /// 同上：路由日志（debug_since）在引擎重建后同样回读过期游标。
    #[tokio::test]
    async fn debug_route_stale_cursor_after_restart_replays() {
        let mut engine = FlowEngine::start(graph(json!([["dbg"]]))).await.unwrap();
        for i in 0..3 {
            engine.emit("in", json!({"payload": i})).await.unwrap();
        }
        let mut cursor = 0usize;
        for _ in 0..100 {
            let (next, log) = engine.debug_since(cursor).await;
            cursor = next;
            if log.len() >= 3 { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        engine.stop().await.unwrap();

        let mut engine = FlowEngine::start(graph(json!([["dbg"]]))).await.unwrap();
        engine.emit("in", json!({"payload": "after-restart"})).await.unwrap();
        let mut got = Vec::new();
        let mut c = cursor;
        for _ in 0..100 {
            let (next, log) = engine.debug_since(c).await;
            c = next;
            got.extend(log);
            if !got.is_empty() { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(got.len(), 1, "过期游标必须从头回读");
        assert_eq!(got[0].payload, json!({"payload": "after-restart"}));
        engine.stop().await.unwrap();
    }

    /// P0 回归：路由日志（空间大屏绑定消费）同样在滚动后不丢游标。
    #[tokio::test]
    async fn debug_route_cursor_survives_ring_overflow() {
        let mut engine = FlowEngine::start(graph(json!([["dbg"]]))).await.unwrap();
        // inject → debug 的连线路由：emit 到 in，路由到 dbg
        for i in 0..2100 {
            engine.emit("in", json!({"payload": i})).await.unwrap();
        }
        let mut cursor = 0usize;
        for _ in 0..200 {
            let (next, log) = engine.debug_since(cursor).await;
            cursor = next;
            if log.len() == 2048 && cursor >= 2100 { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        for i in 2100..2105 {
            engine.emit("in", json!({"payload": i})).await.unwrap();
        }
        let mut got = 0usize;
        let mut c2 = cursor;
        for _ in 0..100 {
            let (next, log) = engine.debug_since(c2).await;
            c2 = next;
            got += log.len();
            if got >= 5 { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(got >= 5, "路由日志滚动后仍能增量拿到新消息");
        assert!(c2 > cursor, "路由游标必须推进");
        engine.stop().await.unwrap();
    }

    #[tokio::test]
    async fn debug_tostatus_counter_writes_node_status() {
        let cfg = json!({"tostatus": true, "statusType": "counter"});
        let mut engine = FlowEngine::start(graph_debug_with(cfg)).await.unwrap();
        for _ in 0..2 {
            engine.emit("dbg", json!({"payload": 1})).await.unwrap();
        }
        // 等异步任务处理完两条
        let mut text = String::new();
        for _ in 0..20 {
            let snap = engine.node_status_snapshot().await;
            if let Some(s) = snap.iter().find(|s| s.node_id == "dbg") {
                if s.text == "2" { text = s.text.clone(); break; }
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let snap = engine.node_status_snapshot().await;
        let st = snap.iter().find(|s| s.node_id == "dbg").expect("debug status");
        assert_eq!(st.state, "blue");
        assert_eq!(st.shape, "ring"); // Node-RED counter = blue/ring
        assert_eq!(st.text, "2");
        engine.stop().await.unwrap();
    }

    /// P2（2026-12-18）：auto + msg.status 覆盖 msg.error —— 状态合成顺序对齐 Node-RED。
    #[tokio::test]
    async fn debug_status_override_covers_error_with_shape() {
        let cfg = json!({"tostatus": true, "statusType": "auto"});
        let mut engine = FlowEngine::start(graph_debug_with(cfg)).await.unwrap();
        engine.emit("dbg", json!({
            "payload": "x",
            "error": {"message": "boom"},
            "status": {"fill": "yellow", "shape": "dot", "text": "注意"}
        })).await.unwrap();
        let mut found = false;
        for _ in 0..20 {
            let snap = engine.node_status_snapshot().await;
            if let Some(st) = snap.iter().find(|s| s.node_id == "dbg") {
                if st.state == "yellow" && st.shape == "dot" && st.text == "注意" { found = true; break; }
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let st = engine.node_status_snapshot().await.into_iter().find(|s| s.node_id == "dbg").unwrap();
        assert!(found, "msg.status 应覆盖 error：state={} shape={} text={}", st.state, st.shape, st.text);
        engine.stop().await.unwrap();
    }

    #[tokio::test]
    async fn debug_tosidebar_off_no_capture_but_status_written() {
        let cfg = json!({"tosidebar": false, "tostatus": true, "statusType": "msg", "statusVal": "payload.code"});
        let mut engine = FlowEngine::start(graph_debug_with(cfg)).await.unwrap();
        let mut capture = engine.subscribe_debug_capture();
        engine.emit("dbg", json!({"payload": {"code": 404}})).await.unwrap();
        // 状态应写入
        let mut ok = false;
        for _ in 0..20 {
            let snap = engine.node_status_snapshot().await;
            if snap.iter().any(|s| s.node_id == "dbg" && s.text == "404") { ok = true; break; }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(ok, "tostatus msg 应写节点状态");
        // 捕获通道应无消息（tosidebar=false）
        assert!(capture.try_recv().is_err(), "tosidebar=false 不应写捕获通道");
        engine.stop().await.unwrap();
    }

    #[tokio::test]
    async fn wiring_change_is_hot_without_restart() {
        let mut engine = FlowEngine::start(graph(json!([["dbg"]]))).await.unwrap();
        let mut debug = engine.subscribe_debug();
        engine.deploy(graph(json!([["alt"]]))).await.unwrap();
        assert_eq!(engine.status().generation, 1);
        engine.emit("in", json!(1)).await.unwrap();
        let routed = tokio::time::timeout(Duration::from_secs(2), debug.recv())
            .await
            .expect("routed message timeout")
            .unwrap();
        assert_eq!(routed.to, "alt");
        let (_, log) = engine.debug_since(0).await;
        assert_eq!(log.len(), 1);
        engine.stop().await.unwrap();
    }

    #[tokio::test]
    async fn redeploy_after_stop_cold_starts_tasks() {
        let mut engine = FlowEngine::start(graph(json!([["dbg"]]))).await.unwrap();
        engine.stop().await.unwrap();
        engine.deploy(graph(json!([["dbg"]]))).await.unwrap();
        let mut debug = engine.subscribe_debug();
        engine.emit("in", json!(7)).await.unwrap();
        let routed = tokio::time::timeout(Duration::from_secs(2), debug.recv())
            .await
            .expect("routed message timeout")
            .unwrap();
        assert_eq!(routed.payload, json!(7));
        engine.stop().await.unwrap();
    }

    // ── P0-1 msg 契约：Multi 多端口多消息 + msg_id 追踪 ──

    fn multi_graph(wires: serde_json::Value) -> FlowGraph {
        let raw: Vec<_> = [
            json!({"id":"v1","type":"tab"}),
            json!({"id":"in","type":"idaq-inject","z":"v1","x":0,"y":0,"wires":[["probe"]]}),
            json!({"id":"probe","type":"idaq-test-multi","z":"v1","x":50,"y":0,"wires":wires}),
            json!({"id":"a","type":"idaq-debug","z":"v1","x":100,"y":0,"wires":[[]]}),
            json!({"id":"b","type":"idaq-debug","z":"v1","x":100,"y":80,"wires":[[]]}),
        ]
        .iter()
        .map(|v| v.as_object().cloned().unwrap())
        .collect();
        let parsed = parse_flow_config(&raw, None);
        build_graph(&parsed, "v1").unwrap()
    }

    /// 注册一个临时 Multi 执行器：输入一个数 n，端口0 发 n，端口1 发 n*10（同口两条：n*100, n*1000）。
    struct MultiProbe;
    #[async_trait::async_trait]
    impl NodeExecutor for MultiProbe {
        fn handles(&self) -> &'static str {
            "idaq-test-multi"
        }
        fn kind(&self) -> NodeKind {
            NodeKind::Pass
        }
        fn transform(&self, _node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
            let n = payload.as_i64().unwrap_or(0);
            Ok(TransformOut::Multi(vec![
                vec![json!(n)],
                vec![json!(n * 10), json!(n * 100)],
            ]))
        }
    }

    #[tokio::test]
    async fn multi_output_routes_by_port_with_msg_id() {
        crate::registry::builtin().register(Arc::new(MultiProbe));
        // in → [a, b]：端口0→a，端口1→b
        let mut engine = FlowEngine::start(multi_graph(json!([["a"], ["b"]]))).await.unwrap();
        let mut debug = engine.subscribe_debug();
        engine.emit("in", json!(3)).await.unwrap();
        let mut routed = Vec::new();
        for _ in 0..4 {
            routed.push(
                tokio::time::timeout(Duration::from_secs(2), debug.recv())
                    .await
                    .expect("routed message timeout")
                    .unwrap(),
            );
        }
        // 只看 probe 节点的出站路由（in→probe 的入站路由也进 debug 频道）
        let out: Vec<_> = routed.iter().filter(|m| m.from == "probe").collect();
        // 端口0 → a（1 条）；端口1 → b（2 条，保序）
        let to_a: Vec<_> = out.iter().filter(|m| m.to == "a").collect();
        let to_b: Vec<_> = out.iter().filter(|m| m.to == "b").collect();
        assert_eq!(to_a.len(), 1, "端口0 应只发 1 条到 a");
        assert_eq!(to_a[0].port, 0);
        assert_eq!(to_a[0].payload, json!(3));
        assert_eq!(to_b.len(), 2, "端口1 应发 2 条到 b（Node-RED send 数组语义）");
        assert_eq!(to_b[0].payload, json!(30));
        assert_eq!(to_b[1].payload, json!(300));
        // msg_id 同源追踪：同一次 transform 的三条下游消息共享同一 msg_id
        let ids: std::collections::BTreeSet<_> = out.iter().map(|m| m.msg_id.clone()).collect();
        assert_eq!(ids.len(), 1, "同源消息应共享 msg_id: {ids:?}");
        assert!(ids.iter().next().unwrap().contains('-'), "msg_id 形如 {{ms}}-{{seq}}");
        engine.stop().await.unwrap();
    }

    #[tokio::test]
    async fn multi_empty_port_sends_nothing() {
        struct EmptyProbe;
        #[async_trait::async_trait]
        impl NodeExecutor for EmptyProbe {
            fn handles(&self) -> &'static str {
                "idaq-test-multi-empty"
            }
            fn kind(&self) -> NodeKind {
                NodeKind::Pass
            }
            fn transform(&self, _node: &RuntimeNode, _payload: Value) -> FlowResult<TransformOut> {
                Ok(TransformOut::Multi(vec![vec![], vec![json!("only-port1")]]))
            }
        }
        crate::registry::builtin().register(Arc::new(EmptyProbe));
        // probe2 挂 EmptyProbe：in → probe2 → [a, b]，端口0 应空（a 无消息）、端口1 发到 b。
        let raw: Vec<_> = [
            json!({"id":"v1","type":"tab"}),
            json!({"id":"in","type":"idaq-inject","z":"v1","x":0,"y":0,"wires":[["probe2"]]}),
            json!({"id":"probe2","type":"idaq-test-multi-empty","z":"v1","x":50,"y":0,"wires":[["a"],["b"]]}),
            json!({"id":"a","type":"idaq-debug","z":"v1","x":100,"y":0,"wires":[[]]}),
            json!({"id":"b","type":"idaq-debug","z":"v1","x":100,"y":80,"wires":[[]]}),
        ]
        .iter()
        .map(|v| v.as_object().cloned().unwrap())
        .collect();
        let parsed = crate::parse_flow_config(&raw, None);
        let graph = crate::build_graph(&parsed, "v1").unwrap();
        let mut engine = FlowEngine::start(graph).await.unwrap();
        let mut debug = engine.subscribe_debug();
        engine.emit("in", json!(0)).await.unwrap();
        let mut routed = Vec::new();
        for _ in 0..2 {
            routed.push(
                tokio::time::timeout(Duration::from_secs(2), debug.recv())
                    .await
                    .expect("routed message timeout")
                    .unwrap(),
            );
        }
        let out: Vec<_> = routed.iter().filter(|m| m.from == "probe2").collect();
        assert_eq!(out.len(), 1, "端口0 空不发，probe2 只出 1 条");
        assert_eq!(out[0].to, "b", "唯一消息应到 b");
        assert_eq!(out[0].port, 1);
        assert_eq!(out[0].payload, json!("only-port1"));
        engine.stop().await.unwrap();
    }

    // ── P0-7 catch 错误路由 ──

    /// 恒 Err 执行器（探针）：模拟节点故障。
    struct FailingProbe;
    #[async_trait::async_trait]
    impl NodeExecutor for FailingProbe {
        fn handles(&self) -> &'static str {
            "idaq-test-failing"
        }
        fn kind(&self) -> NodeKind {
            NodeKind::Pass
        }
        fn transform(&self, _node: &RuntimeNode, _payload: Value) -> FlowResult<TransformOut> {
            Err(FlowError::UnknownType("boom".into()))
        }
    }

    #[tokio::test]
    async fn transform_error_routes_to_catch_node() {
        crate::registry::builtin().register(Arc::new(FailingProbe));
        // in → bad（恒 Err）→ 原无下游；catch（scope 默认=全部）→ dbg
        let raw: Vec<_> = [
            json!({"id":"v1","type":"tab"}),
            json!({"id":"in","type":"idaq-inject","z":"v1","x":0,"y":0,"wires":[["bad"]]}),
            json!({"id":"bad","type":"idaq-test-failing","z":"v1","x":50,"y":0,"wires":[["dbg2"]]}),
            json!({"id":"cap","type":"idaq-catch","z":"v1","x":50,"y":80,"wires":[["dbg2"]]}),
            json!({"id":"dbg2","type":"idaq-debug","z":"v1","x":100,"y":0,"wires":[[]]}),
        ]
        .iter()
        .map(|v| v.as_object().cloned().unwrap())
        .collect();
        let parsed = crate::parse_flow_config(&raw, None);
        let graph = crate::build_graph(&parsed, "v1").unwrap();
        let mut engine = FlowEngine::start(graph).await.unwrap();
        let mut debug = engine.subscribe_debug();
        engine.emit("in", json!(1)).await.unwrap();

        // catch 应收到错误消息并透传到 dbg2（in→bad、bad→cap、cap→dbg2 共 3 条路由记录）
        let mut got_error = None;
        for _ in 0..3 {
            let m = tokio::time::timeout(Duration::from_secs(2), debug.recv())
                .await
                .expect("routed message timeout")
                .unwrap();
            if m.to == "cap" {
                got_error = Some(m);
            }
        }
        let msg = got_error.expect("catch 应收到错误消息");
        let source = msg.payload["error"]["source"].clone();
        assert_eq!(source["id"], json!("bad"));
        assert_eq!(source["type"], json!("idaq-test-failing"));
        assert!(
            msg.payload["error"]["message"]
                .as_str()
                .unwrap()
                .contains("boom"),
            "错误消息应带原因: {}",
            msg.payload["error"]["message"]
        );
        // 原消息不得以 Null 形态污染 dbg2（bad 无成功出站路由）
        let (_, log) = engine.debug_since(0).await;
        assert!(
            log.iter().all(|m| m.from != "bad" || m.to != "dbg2"),
            "故障节点的原消息不应继续下传"
        );
        engine.stop().await.unwrap();
    }

    #[tokio::test]
    async fn catch_scope_limits_monitored_nodes() {
        crate::registry::builtin().register(Arc::new(FailingProbe));
        // catch 只监听 other（scope 数组），bad 故障不应路由到 catch
        let raw: Vec<_> = [
            json!({"id":"v1","type":"tab"}),
            json!({"id":"in","type":"idaq-inject","z":"v1","x":0,"y":0,"wires":[["bad"]]}),
            json!({"id":"bad","type":"idaq-test-failing","z":"v1","x":50,"y":0,"wires":[[]]}),
            json!({"id":"other","type":"idaq-test-failing","z":"v1","x":50,"y":40,"wires":[[]]}),
            json!({"id":"cap","type":"idaq-catch","z":"v1","x":50,"y":80,"wires":[["dbg3"]],"scope":["other"]}),
            json!({"id":"dbg3","type":"idaq-debug","z":"v1","x":100,"y":80,"wires":[[]]}),
        ]
        .iter()
        .map(|v| v.as_object().cloned().unwrap())
        .collect();
        let parsed = crate::parse_flow_config(&raw, None);
        let graph = crate::build_graph(&parsed, "v1").unwrap();
        let mut engine = FlowEngine::start(graph).await.unwrap();
        let mut debug = engine.subscribe_debug();
        engine.emit("in", json!(1)).await.unwrap();
        // bad 故障：scope 只含 other → 错误不应路由到 cap。
        // debug 频道会先收到 in→bad 的正常路由记录，过滤只看进 cap 的。
        let mut reached_cap = false;
        for _ in 0..3 {
            let m = tokio::time::timeout(Duration::from_millis(300), debug.recv()).await;
            match m {
                Ok(Ok(msg)) if msg.to == "cap" => {
                    reached_cap = true;
                    break;
                }
                Ok(Ok(_)) => continue,
                _ => break, // 超时且未收到进 cap 的消息 = 正确
            }
        }
        assert!(!reached_cap, "scope 限定后 bad 的错误不应进 catch");
        engine.stop().await.unwrap();
    }

    // ── P0-2 节点状态广播（画布状态点快照） ──

    #[tokio::test]
    async fn node_status_reflects_deploy_and_errors() {
        crate::registry::builtin().register(Arc::new(FailingProbe));
        // in → bad（恒 Err）；bad 无成功路径 → red；in 正常 → green
        let raw: Vec<_> = [
            json!({"id":"v1","type":"tab"}),
            json!({"id":"in","type":"idaq-inject","z":"v1","x":0,"y":0,"wires":[["bad"]]}),
            json!({"id":"bad","type":"idaq-test-failing","z":"v1","x":50,"y":0,"wires":[[]]}),
        ]
        .iter()
        .map(|v| v.as_object().cloned().unwrap())
        .collect();
        let parsed = crate::parse_flow_config(&raw, None);
        let graph = crate::build_graph(&parsed, "v1").unwrap();
        let mut engine = FlowEngine::start(graph).await.unwrap();

        // 部署后：两节点都有状态（blue/green 活性）
        let snapshot = engine.node_status_snapshot().await;
        assert_eq!(snapshot.len(), 2, "每个进图节点都应有状态快照: {snapshot:?}");
        assert!(
            snapshot.iter().all(|s| ["blue", "green"].contains(&s.state.as_str())),
            "部署初期状态应为 blue/green: {snapshot:?}"
        );

        // 触发 bad 故障 → red；in 转发成功 → green
        engine.emit("in", json!(1)).await.unwrap();
        // 等消息流经
        tokio::time::sleep(Duration::from_millis(100)).await;
        let snapshot = engine.node_status_snapshot().await;
        let bad = snapshot.iter().find(|s| s.node_id == "bad").unwrap();
        assert_eq!(bad.state, "red", "故障节点应为红点: {snapshot:?}");
        assert!(
            bad.text.contains("boom") || !bad.text.is_empty(),
            "红点应带错误原因: {bad:?}"
        );
        let in_status = snapshot.iter().find(|s| s.node_id == "in").unwrap();
        assert_eq!(in_status.state, "green", "正常转发节点应为绿点");

        // 快照去重：ts 稳定（同状态不重置）
        let ts_before = bad.ts;
        tokio::time::sleep(Duration::from_millis(30)).await;
        let bad2 = engine
            .node_status_snapshot()
            .await
            .into_iter()
            .find(|s| s.node_id == "bad")
            .unwrap();
        assert_eq!(bad2.ts, ts_before, "同状态快照不应重置时间戳");
        engine.stop().await.unwrap();
    }

    #[tokio::test]
    async fn drop_marks_yellow_status() {
        // deadband 丢弃 → 黄点
        let raw: Vec<_> = [
            json!({"id":"v1","type":"tab"}),
            json!({"id":"in","type":"idaq-inject","z":"v1","x":0,"y":0,"wires":[["db"]]}),
            json!({"id":"db","type":"idaq-deadband","z":"v1","x":50,"y":0,"wires":[[]],
                   "min":0,"max":10,"deadband":0,"dropInvalid":true}),
        ]
        .iter()
        .map(|v| v.as_object().cloned().unwrap())
        .collect();
        let parsed = crate::parse_flow_config(&raw, None);
        let graph = crate::build_graph(&parsed, "v1").unwrap();
        let mut engine = FlowEngine::start(graph).await.unwrap();
        // 99 超量程 → deadband drop → 黄点
        engine.emit("in", json!(99)).await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        let snapshot = engine.node_status_snapshot().await;
        let db = snapshot.iter().find(|s| s.node_id == "db").unwrap();
        assert_eq!(db.state, "yellow", "丢弃应标黄点: {snapshot:?}");
        assert!(db.text.contains("丢弃"), "黄点应带丢弃原因: {db:?}");
        engine.stop().await.unwrap();
    }

    // ── P1 link 跨 tab 连线（parse 折算 wires，同 tab 焊接路由） ──

    #[tokio::test]
    async fn link_out_in_are_wired_via_parsed_links() {
        // in → link-out --links--> link-in → dbg：parse 层折算后消息应穿链
        let raw: Vec<_> = [
            json!({"id":"v1","type":"tab"}),
            json!({"id":"in","type":"idaq-inject","z":"v1","x":0,"y":0,"wires":[["lo"]]}),
            json!({"id":"lo","type":"link out","z":"v1","x":50,"y":0,"links":["li"],"wires":[]}),
            json!({"id":"li","type":"link in","z":"v1","x":80,"y":0,"links":[],"wires":[["dbg5"]]}),
            json!({"id":"dbg5","type":"idaq-debug","z":"v1","x":100,"y":0,"wires":[[]]}),
        ]
        .iter()
        .map(|v| v.as_object().cloned().unwrap())
        .collect();
        let parsed = crate::parse_flow_config(&raw, None);
        let graph = crate::build_graph(&parsed, "v1").unwrap();
        // link-out 的 wires 已被折算成 [["li"]]
        let lo_wires = graph.wiring.get("lo").unwrap();
        assert_eq!(lo_wires[0], vec!["li".to_string()], "links 折算成 wires");
        let mut engine = FlowEngine::start(graph).await.unwrap();
        let mut debug = engine.subscribe_debug();
        engine.emit("in", json!(9)).await.unwrap();
        let mut reached = None;
        while reached.is_none() {
            let m = tokio::time::timeout(Duration::from_secs(2), debug.recv())
                .await
                .expect("timeout")
                .unwrap();
            if m.to == "dbg5" {
                reached = Some(m);
            }
        }
        assert_eq!(reached.expect("消息应穿 link 链").payload, json!(9));
        engine.stop().await.unwrap();
    }

    #[tokio::test]
    async fn delayed_output_routes_after_delay() {
        // probe 返回 Delayed{200ms}：emit 后先无消息，200ms 后到达
        struct SlowProbe;
        #[async_trait::async_trait]
        impl NodeExecutor for SlowProbe {
            fn handles(&self) -> &'static str {
                "idaq-test-delayed"
            }
            fn kind(&self) -> NodeKind {
                NodeKind::Pass
            }
            fn transform(&self, _node: &RuntimeNode, payload: Value) -> FlowResult<TransformOut> {
                Ok(TransformOut::Delayed { payload: vec![vec![payload]], delay_ms: 200 })
            }
        }
        crate::registry::builtin().register(Arc::new(SlowProbe));
        let raw: Vec<_> = [
            json!({"id":"v1","type":"tab"}),
            json!({"id":"in","type":"idaq-inject","z":"v1","x":0,"y":0,"wires":[["slow"]]}),
            json!({"id":"slow","type":"idaq-test-delayed","z":"v1","x":50,"y":0,"wires":[["dbg4"]]}),
            json!({"id":"dbg4","type":"idaq-debug","z":"v1","x":100,"y":0,"wires":[[]]}),
        ]
        .iter()
        .map(|v| v.as_object().cloned().unwrap())
        .collect();
        let parsed = crate::parse_flow_config(&raw, None);
        let graph = crate::build_graph(&parsed, "v1").unwrap();
        let mut engine = FlowEngine::start(graph).await.unwrap();
        let mut debug = engine.subscribe_debug();
        let t0 = std::time::Instant::now();
        engine.emit("in", json!(1)).await.unwrap();
        // 收到 slow→dbg4 的路由（跳过 in→slow 记录）
        let mut routed = None;
        while routed.is_none() {
            let m = tokio::time::timeout(Duration::from_secs(2), debug.recv())
                .await
                .expect("timeout")
                .unwrap();
            if m.from == "slow" {
                routed = Some(m);
            }
        }
        assert!(
            t0.elapsed() >= Duration::from_millis(190),
            "延时路由应等 ≥200ms，实际 {:?}",
            t0.elapsed()
        );
        assert_eq!(routed.unwrap().payload, json!(1));
        engine.stop().await.unwrap();
    }

    /// 数据源族走异步分发：inject → db-write → db-query → debug 全链跑通，
    /// 节点自述状态（「写入成功 N 行」「查询成功 N 行」）与回读数据都要对得上。
    #[cfg(feature = "datasource-sql")]
    #[tokio::test]
    async fn db_nodes_run_through_async_dispatch() {
        let dir = std::env::temp_dir().join(format!("idaq-engine-db-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("flow.db");
        let _ = std::fs::remove_file(&db_path);
        let db_path = db_path.to_string_lossy().to_string();

        let cfg = db_driver::DatabaseConnectionConfig {
            db_type: db_driver::DatabaseType::Sqlite,
            database: db_path.clone(),
            ..Default::default()
        };
        db_driver::execute_sql(&cfg, "CREATE TABLE meter (ts TEXT, v REAL)")
            .await
            .expect("建表应成功");
        db_driver::reset_connections().await;

        let raw: Vec<_> = [
            json!({"id":"v1","type":"tab"}),
            json!({"id":"dbc","type":"idaq-db-config","dbType":"sqlite","database":db_path}),
            json!({"id":"in","type":"idaq-inject","z":"v1","x":0,"y":0,"wires":[["w"]]}),
            json!({
                "id":"w","type":"idaq-db-write","z":"v1","x":100,"y":0,
                "db":"dbc","table":"meter",
                "fields":[{"column":"ts","path":"payload.ts"},{"column":"v","path":"payload.v"}],
                "tsColumn":"ts","wires":[["q"]]
            }),
            json!({
                "id":"q","type":"idaq-db-query","z":"v1","x":200,"y":0,
                "db":"dbc","sql":"SELECT v FROM meter ORDER BY v",
                "output":"rows","wires":[["dbg"]]
            }),
            json!({"id":"dbg","type":"idaq-debug","z":"v1","x":300,"y":0,"wires":[[]]}),
        ]
        .iter()
        .map(|v| v.as_object().cloned().unwrap())
        .collect();
        let parsed = parse_flow_config(&raw, None);
        let graph = build_graph(&parsed, "v1").unwrap();
        let mut engine = FlowEngine::start(graph).await.unwrap();
        let mut debug = engine.subscribe_debug();

        engine
            .emit(
                "in",
                json!({"timestamp": "2026-12-14 11:00:00.000", "payload": {"v": 4.5}}),
            )
            .await
            .unwrap();

        let mut routed = None;
        while routed.is_none() {
            let message = tokio::time::timeout(Duration::from_secs(5), debug.recv())
                .await
                .expect("db 链路超时")
                .unwrap();
            if message.from == "q" {
                routed = Some(message);
            }
        }
        let routed = routed.unwrap();
        assert_eq!(routed.to, "dbg");
        assert_eq!(routed.payload.get("payload"), Some(&json!([{"v": 4.5}])));
        assert_eq!(routed.payload.get("rowCount"), Some(&json!(1)));

        let snapshot = engine.node_status_snapshot().await;
        let by_id = |id: &str| snapshot.iter().find(|s| s.node_id == id).cloned();
        let write = by_id("w").expect("写入节点应有状态");
        assert_eq!(write.state, "green");
        assert!(write.text.starts_with("写入成功 1 行"), "{}", write.text);
        let read = by_id("q").expect("查询节点应有状态");
        assert_eq!(read.state, "green");
        assert!(read.text.starts_with("查询成功 1 行"), "{}", read.text);

        engine.stop().await.unwrap();
        let _ = std::fs::remove_file(&db_path);
    }

    // ── 表 18「节点最新值」：出 0 端口的显示汇靠 NodeStatus.latest 供画面读取 ──

    /// 62 `idaq-ui-table` 是出 0 端口的汇节点：消息进来后既不路由也不报错，
    /// 表格补丁必须能从状态快照读出来（否则运行画面永远拿不到表数据）。
    #[tokio::test]
    async fn display_sink_publishes_latest_without_routing() {
        let raw: Vec<_> = [
            json!({"id":"v1","type":"tab"}),
            json!({"id":"in","type":"idaq-inject","z":"v1","x":0,"y":0,"wires":[["tbl"]]}),
            json!({"id":"tbl","type":"idaq-ui-table","z":"v1","x":100,"y":0,"wires":[],
                   "columns":[{"key":"temp","label":"温度","unit":"℃","precision":1}]}),
        ]
        .iter()
        .map(|v| v.as_object().cloned().unwrap())
        .collect();
        let parsed = parse_flow_config(&raw, None);
        let graph = build_graph(&parsed, "v1").unwrap();
        assert!(
            graph.nodes.iter().find(|n| n.id == "tbl").unwrap().wires.is_empty(),
            "汇节点应声明 0 出端口"
        );
        let mut engine = FlowEngine::start(graph).await.unwrap();
        engine
            .emit("in", json!({"payload": [{"temp": 21.5}, {"temp": 22.0}]}))
            .await
            .unwrap();
        // 汇节点没有下游，只能靠轮询快照确认产出。
        let mut latest = None;
        for _ in 0..40 {
            let snapshot = engine.node_status_snapshot().await;
            if let Some(entry) = snapshot.iter().find(|s| s.node_id == "tbl") {
                if entry.latest.is_some() {
                    latest = Some(entry.clone());
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let entry = latest.expect("汇节点应把产出写进 latest");
        let table = entry.latest.unwrap();
        assert_eq!(table["ui"]["kind"], "table");
        assert_eq!(table["total"], 2);
        assert_eq!(table["columns"][0]["field"], "temp");
        assert_eq!(table["columns"][0]["header"], "温度");
        assert_eq!(table["data"][1]["temp"], 22.0);
        assert_eq!(entry.state, "green");
        assert!(
            entry.text.starts_with("表格 2 行"),
            "状态文案应报行数：{}",
            entry.text
        );
        // 出 0 端口不该产生任何路由记录（debug 里只有 in→tbl 这一条）
        let (_, log) = engine.debug_since(0).await;
        assert_eq!(log.iter().filter(|m| m.from == "tbl").count(), 0);
        engine.stop().await.unwrap();
    }

    /// 63 `idaq-ui-web` 同理：产出是最终地址，画面 iframe 直接取 latest.url。
    #[tokio::test]
    async fn web_sink_latest_carries_final_url() {
        let raw: Vec<_> = [
            json!({"id":"v1","type":"tab"}),
            json!({"id":"in","type":"idaq-inject","z":"v1","x":0,"y":0,"wires":[["web"]]}),
            json!({"id":"web","type":"idaq-ui-web","z":"v1","x":100,"y":0,"wires":[],
                   "urlTemplate":"http://bi.local/graph?device=${payload.device}",
                   "refreshMs":5000}),
        ]
        .iter()
        .map(|v| v.as_object().cloned().unwrap())
        .collect();
        let parsed = parse_flow_config(&raw, None);
        let graph = build_graph(&parsed, "v1").unwrap();
        let mut engine = FlowEngine::start(graph).await.unwrap();
        engine
            .emit("in", json!({"payload": {"device": "pump-1"}}))
            .await
            .unwrap();
        let mut url = None;
        for _ in 0..40 {
            let snapshot = engine.node_status_snapshot().await;
            if let Some(entry) = snapshot.iter().find(|s| s.node_id == "web") {
                if let Some(latest) = entry.latest.as_ref() {
                    url = latest.get("url").and_then(Value::as_str).map(String::from);
                    if url.is_some() {
                        break;
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert_eq!(
            url.as_deref(),
            Some("http://bi.local/graph?device=pump-1"),
            "画面 iframe 地址应由 latest.url 给出"
        );
        engine.stop().await.unwrap();
    }

    /// 64 `idaq-ui-event`：入 0 出 1，宿主 emit 驱动，端口 0 下发进流程。
    #[tokio::test]
    async fn ui_event_entry_feeds_flow_from_port_zero() {
        let raw: Vec<_> = [
            json!({"id":"v1","type":"tab"}),
            json!({"id":"ev","type":"idaq-ui-event","z":"v1","x":0,"y":0,"wires":[["dbg"]],
                   "channel":"screen1","component":"btn-start"}),
            json!({"id":"dbg","type":"idaq-debug","z":"v1","x":100,"y":0,"wires":[[]]}),
        ]
        .iter()
        .map(|v| v.as_object().cloned().unwrap())
        .collect();
        let parsed = parse_flow_config(&raw, None);
        let graph = build_graph(&parsed, "v1").unwrap();
        let mut engine = FlowEngine::start(graph).await.unwrap();
        let mut debug = engine.subscribe_debug();
        engine
            .emit("ev", json!({"eventType": "click", "params": {"cmd": "start"}}))
            .await
            .unwrap();
        let routed = tokio::time::timeout(Duration::from_secs(2), debug.recv())
            .await
            .expect("事件路由超时")
            .expect("debug 频道关闭");
        assert_eq!(routed.from, "ev");
        assert_eq!(routed.to, "dbg");
        assert_eq!(routed.port, 0);
        assert_eq!(routed.payload["event"]["eventType"], "click");
        assert_eq!(routed.payload["event"]["component"], "btn-start");
        assert_eq!(routed.payload["payload"]["cmd"], "start");
        let snapshot = engine.node_status_snapshot().await;
        let entry = snapshot.iter().find(|s| s.node_id == "ev").unwrap();
        assert_eq!(entry.state, "green");
        assert!(
            entry.text.starts_with("事件 click"),
            "事件节点状态文案：{}",
            entry.text
        );
        engine.stop().await.unwrap();
    }

    /// 状态刷新不得抹掉 latest：同节点先出表再报个红点，latest 仍在（画面不该闪空）。
    #[tokio::test]
    async fn latest_survives_status_refresh() {
        let raw: Vec<_> = [
            json!({"id":"v1","type":"tab"}),
            json!({"id":"in","type":"idaq-inject","z":"v1","x":0,"y":0,"wires":[["tbl"]]}),
            json!({"id":"tbl","type":"idaq-ui-table","z":"v1","x":100,"y":0,"wires":[]}),
        ]
        .iter()
        .map(|v| v.as_object().cloned().unwrap())
        .collect();
        let parsed = parse_flow_config(&raw, None);
        let graph = build_graph(&parsed, "v1").unwrap();
        let mut engine = FlowEngine::start(graph).await.unwrap();
        engine
            .emit("in", json!({"payload": [{"a": 1}]}))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(150)).await;
        let first = engine
            .node_status_snapshot()
            .await
            .into_iter()
            .find(|s| s.node_id == "tbl")
            .expect("应有状态");
        assert!(first.latest.is_some(), "首轮应写入 latest");
        // 再发一条不同的数据：latest 应更新为新值（旧值不能被"去重"逻辑留住）
        engine
            .emit("in", json!({"payload": [{"a": 1}, {"a": 2}]}))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(150)).await;
        let second = engine
            .node_status_snapshot()
            .await
            .into_iter()
            .find(|s| s.node_id == "tbl")
            .expect("应有状态");
        let latest = second.latest.expect("latest 不能被状态刷新抹掉");
        assert_eq!(latest["total"], 2, "latest 应反映最新一次产出");
        engine.stop().await.unwrap();
    }
}
