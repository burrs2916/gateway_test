//! 数据源族端到端验收（真库、真链路、真回读）。
//!
//! 这三个用例对应方案里的验收条款，**不以「没报错」作为通过标准**：
//!
//! 1. `timer_drives_query_then_write_and_reads_back`：建两张表，定时投递触发查询一张、
//!    写入另一张，最后回读比对 **行数与字段类型**（不只是行数）。
//! 2. `disconnect_turns_red_with_backoff_then_recovers_without_redeploy`：把库搬走制造
//!    真实连接失败 → 节点转红、状态文案带重试次数与累计退避；库放回后**同一部署内**
//!    自动连回（不重启引擎、不重新部署）。
//! 3. `retryable_and_data_errors_are_separated`：连接类错误标记可重试、数据类错误不重试
//!    ——两类混在一起会不停重连而没有结果。
//!
//! 定时器说明：引擎的周期源也是节点（`io_period_ms` + `poll`），数据源节点本身不是源节点，
//! 现场由上游（inject / modbus-in / mqtt-in）驱动。这里用定间隔 `emit` 模拟上游定时投递，
//! 与真实部署的触发方式一致，不改变节点语义。

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::config::parse_flow_config;
use crate::engine::FlowEngine;
use crate::graph::build_graph;

/// 独立临时目录（按用例名 + 进程号隔离，避免并行用例互相踩）。
fn work_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("idaq-db-e2e-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("临时目录应可建");
    dir
}

/// 把 json 节点数组转成引擎要求的 `Map` 数组。
fn as_maps(raw: &[Value]) -> Vec<serde_json::Map<String, Value>> {
    raw.iter()
        .map(|v| v.as_object().cloned().expect("节点必须是对象"))
        .collect()
}

/// 建库：走共享驱动 crate（同核制——建表与断言用的是执行体同一份驱动实现）。
async fn setup_db(db_path: &Path, statements: &[&str]) {
    let cfg = db_driver::DatabaseConnectionConfig {
        db_type: db_driver::DatabaseType::Sqlite,
        database: db_path.to_string_lossy().to_string(),
        ..Default::default()
    };
    for sql in statements {
        db_driver::execute_sql(&cfg, sql)
            .await
            .unwrap_or_else(|err| panic!("建库语句失败 `{sql}`: {}", err.message()));
    }
    db_driver::reset_connections().await;
}

/// 直接查库做旁证（绕开引擎链路，验证「库里真的写进去了」）。
async fn direct_rows(db_path: &Path, sql: &str) -> Vec<Value> {
    let cfg = db_driver::DatabaseConnectionConfig {
        db_type: db_driver::DatabaseType::Sqlite,
        database: db_path.to_string_lossy().to_string(),
        ..Default::default()
    };
    let outcome = db_driver::execute_sql(&cfg, sql)
        .await
        .unwrap_or_else(|err| panic!("旁证查询失败 `{sql}`: {}", err.message()));
    outcome.rows
}

/// 等一条来自指定节点的调试消息（超时即失败，不静默靠 assert 兜底）。
async fn next_from(
    debug: &mut tokio::sync::broadcast::Receiver<crate::engine::RoutedMessage>,
    from: &str,
) -> crate::engine::RoutedMessage {
    loop {
        let message = tokio::time::timeout(Duration::from_secs(10), debug.recv())
            .await
            .unwrap_or_else(|_| panic!("等待节点 {from} 的消息超时"))
            .expect("调试广播不应关闭");
        if message.from == from {
            return message;
        }
    }
}

fn status_of(snapshot: &[crate::engine::NodeStatus], node_id: &str) -> crate::engine::NodeStatus {
    snapshot
        .iter()
        .find(|s| s.node_id == node_id)
        .cloned()
        .unwrap_or_else(|| panic!("节点 {node_id} 应有状态"))
}

#[tokio::test]
async fn timer_drives_query_then_write_and_reads_back() {
    let dir = work_dir("two-tables");
    let db_path = dir.join("flow.db");
    setup_db(
        &db_path,
        &[
            // 查询源表：四种类型齐全（整数 / 实数 / 文本 / 布尔位置用整数模拟）。
            "CREATE TABLE meter_src (id INTEGER PRIMARY KEY, v REAL, flag INTEGER, label TEXT)",
            // 写入目标表：多一列 ts（写入节点按消息时间自动落）。
            "CREATE TABLE meter_sink (ts TEXT, id INTEGER, v REAL, flag INTEGER, label TEXT)",
            "INSERT INTO meter_src (id, v, flag, label) VALUES (1, 1.25, 1, 'a')",
            "INSERT INTO meter_src (id, v, flag, label) VALUES (2, 2.5, 0, 'b')",
            "INSERT INTO meter_src (id, v, flag, label) VALUES (3, 3.75, 1, 'c')",
        ],
    )
    .await;
    let db_text = db_path.to_string_lossy().to_string();

    let raw = vec![
        json!({"id":"v1","type":"tab"}),
        json!({"id":"dbc","type":"idaq-db-config","dbType":"sqlite","database":db_text}),
        // 定时触发：上游按 id 递增投递（模拟 1s 轮询）。
        json!({"id":"tick","type":"idaq-inject","z":"v1","x":0,"y":0,"wires":[["q"]]}),
        // 查询一张表：参数走绑定，不拼串。
        json!({
            "id":"q","type":"idaq-db-query","z":"v1","x":100,"y":0,
            "db":"dbc",
            "sql":"SELECT id, v, flag, label FROM meter_src WHERE id = ?",
            "params":["payload.from"],
            "output":"rows",
            "wires":[["w"]]
        }),
        // 写入另一张表：字段按消息路径映射，时间戳列缺省取消息时间。
        json!({
            "id":"w","type":"idaq-db-write","z":"v1","x":200,"y":0,
            "db":"dbc",
            "table":"meter_sink",
            "mode":"insert",
            "fields":[
                {"column":"id","path":"id"},
                {"column":"v","path":"v"},
                {"column":"flag","path":"flag"},
                {"column":"label","path":"label"}
            ],
            "tsColumn":"ts",
            "wires":[["r"]]
        }),
        // 回读另一张表：连字段类型一起取回，用于比对而非只看行数。
        json!({
            "id":"r","type":"idaq-db-query","z":"v1","x":300,"y":0,
            "db":"dbc",
            "sql":"SELECT id, v, typeof(v) AS v_type, flag, typeof(flag) AS flag_type, label, typeof(label) AS label_type, ts FROM meter_sink ORDER BY ts, id",
            "output":"rows",
            "wires":[["dbg"]]
        }),
        json!({"id":"dbg","type":"idaq-debug","z":"v1","x":400,"y":0,"wires":[[]]}),
    ];

    let parsed = parse_flow_config(&as_maps(&raw), None);
    let graph = build_graph(&parsed, "v1").expect("图应可建");
    let mut engine = FlowEngine::start(graph).await.expect("引擎应启动");
    let mut debug = engine.subscribe_debug();

    // 三拍定时投递：from=1（1 行）→ 2（2 行）→ 3（3 行）。
    let mut last = Value::Null;
    for tick in 1..=3u64 {
        engine
            .emit(
                "tick",
                json!({
                    "timestamp": format!("2026-12-14 12:00:0{tick}.000"),
                    "payload": { "from": tick }
                }),
            )
            .await
            .expect("投递应成功");
        let readback = next_from(&mut debug, "r").await;
        last = readback.payload;
        assert_eq!(
            last.get("rowCount"),
            Some(&json!(tick)),
            "第 {tick} 拍回读行数应为 {tick}"
        );
    }

    // ① 回读值比对：id / v / label 与源表逐行一致，v 保持实数精度。
    let rows = last
        .get("payload")
        .and_then(Value::as_array)
        .expect("回读 payload 应是行数组");
    let ids: Vec<i64> = rows.iter().map(|r| r["id"].as_i64().unwrap()).collect();
    assert_eq!(ids, vec![1, 2, 3], "回读 id 应逐行一致");
    let values: Vec<f64> = rows.iter().map(|r| r["v"].as_f64().unwrap()).collect();
    assert_eq!(values, vec![1.25, 2.5, 3.75], "回读 v 应保持实数精度");
    let labels: Vec<&str> = rows.iter().map(|r| r["label"].as_str().unwrap()).collect();
    assert_eq!(labels, vec!["a", "b", "c"], "回读 label 应逐行一致");

    // ② 字段类型比对：源表与写入表的列类型必须一致（typeof 由库端给出，不是我方声称）。
    for row in rows {
        assert_eq!(row["v_type"], json!("real"), "v 落库应为 real");
        assert_eq!(row["flag_type"], json!("integer"), "flag 落库应为 integer");
        assert_eq!(row["label_type"], json!("text"), "label 落库应为 text");
    }
    let src_types = direct_rows(
        &db_path,
        "SELECT typeof(v) AS v_type, typeof(flag) AS flag_type, typeof(label) AS label_type FROM meter_src ORDER BY id LIMIT 1",
    )
    .await;
    assert_eq!(
        src_types[0]["v_type"],
        json!("real"),
        "源表 v 类型应为 real（两侧口径一致才叫一致）"
    );
    assert_eq!(src_types[0]["flag_type"], json!("integer"));
    assert_eq!(src_types[0]["label_type"], json!("text"));

    // ③ 时间戳缺省取消息时间（用户未配置 tsMode，应以投递时间落库）。
    let ts = rows[0]["ts"].as_str().unwrap_or_default();
    assert_eq!(ts, "2026-12-14 12:00:01.000", "缺省应取消息时间落库");

    // ④ 旁证：库里真实行数（不依赖回读消息自我证明）。
    let counted = direct_rows(&db_path, "SELECT COUNT(*) AS n FROM meter_sink").await;
    assert_eq!(counted[0]["n"], json!(3), "目标表应真有三行");

    // ⑤ 节点状态：查询/写入均为绿点，且文案含**本条消息**的实际行数。
    // 每拍写 1 行（目标表累计 3 行），所以写入文案是「1 行」、回读文案是「3 行」——
    // 两者口径不同但都对，写进状态的是本条处理量、不是累计量。
    let snapshot = engine.node_status_snapshot().await;
    let write = status_of(&snapshot, "w");
    assert_eq!(write.state, "green", "{write:?}");
    assert!(write.text.starts_with("写入成功 1 行"), "{}", write.text);
    let read = status_of(&snapshot, "r");
    assert_eq!(read.state, "green", "{read:?}");
    assert!(read.text.starts_with("查询成功 3 行"), "{}", read.text);

    engine.stop().await.expect("引擎应可停");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn disconnect_turns_red_with_backoff_then_recovers_without_redeploy() {
    let dir = work_dir("disconnect");
    // 库放在可整体搬走的子目录里：删目录 = 真实「库不见了」，不是伪造错误类型。
    let vol = dir.join("vol");
    std::fs::create_dir_all(&vol).unwrap();
    let db_path = vol.join("flow.db");
    setup_db(
        &db_path,
        &[
            "CREATE TABLE meter (id INTEGER PRIMARY KEY, v REAL)",
            "INSERT INTO meter (id, v) VALUES (1, 1.5)",
        ],
    )
    .await;
    let db_text = db_path.to_string_lossy().to_string();

    let raw = vec![
        json!({"id":"v1","type":"tab"}),
        // 重试策略写进 options：总 3 次尝试、首次退避 120ms（面板无需新增字段）。
        json!({
            "id":"dbc","type":"idaq-db-config","dbType":"sqlite","database":db_text,
            "options":{"retryAttempts":3,"retryBaseMs":120}
        }),
        json!({"id":"tick","type":"idaq-inject","z":"v1","x":0,"y":0,"wires":[["q"]]}),
        json!({
            "id":"q","type":"idaq-db-query","z":"v1","x":100,"y":0,
            "db":"dbc","sql":"SELECT id, v FROM meter ORDER BY id",
            "output":"rows","wires":[["dbg"]]
        }),
        json!({"id":"dbg","type":"idaq-debug","z":"v1","x":200,"y":0,"wires":[[]]}),
    ];
    let parsed = parse_flow_config(&as_maps(&raw), None);
    let graph = build_graph(&parsed, "v1").expect("图应可建");
    let mut engine = FlowEngine::start(graph).await.expect("引擎应启动");
    let mut debug = engine.subscribe_debug();

    // 第一拍：库在 → 绿点 1 行。
    engine.emit("tick", json!({"payload": {}})).await.unwrap();
    let ok = next_from(&mut debug, "q").await;
    assert_eq!(ok.payload.get("rowCount"), Some(&json!(1)));

    // 断连：把库目录整个搬走 → 打开失败（驱动映射为连接类错误，可重试）。
    std::fs::remove_dir_all(&vol).expect("临时目录应可删");

    let started = Instant::now();
    engine.emit("tick", json!({"payload": {}})).await.unwrap();
    // 失败时没有消息下传，改等状态转红（有阶段上限，不无限等）。
    let mut red = None;
    for _ in 0..100 {
        let snapshot = engine.node_status_snapshot().await;
        let q = status_of(&snapshot, "q");
        if q.state == "red" {
            red = Some(q);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let elapsed = started.elapsed();
    let red = red.expect("断连后节点必须转红，不能保持绿色");

    // 退避证据：3 次尝试 → 退避 120 + 240 = 360ms（文案与实测耗时都要对得上）。
    assert!(
        red.text.contains("已尝试 3 次"),
        "状态文案应带尝试次数: {}",
        red.text
    );
    assert!(
        red.text.contains("累计退避 360ms"),
        "状态文案应带累计退避: {}",
        red.text
    );
    assert!(
        elapsed >= Duration::from_millis(360),
        "实际耗时应覆盖退避时间，实测 {}ms",
        elapsed.as_millis()
    );
    // 错误性质要对：这是连接类错误，不是把语句写错了。
    assert!(
        red.text.contains("连接失败") || red.text.contains("打开"),
        "应报连接类错误: {}",
        red.text
    );

    // 恢复：库放回（服务恢复）→ 同一部署内下一拍自动连回，不重启引擎。
    std::fs::create_dir_all(&vol).expect("恢复时目录重建");
    setup_db(
        &db_path,
        &[
            "CREATE TABLE meter (id INTEGER PRIMARY KEY, v REAL)",
            "INSERT INTO meter (id, v) VALUES (1, 1.5)",
            "INSERT INTO meter (id, v) VALUES (2, 2.5)",
        ],
    )
    .await;
    engine.emit("tick", json!({"payload": {}})).await.unwrap();
    let recovered = next_from(&mut debug, "q").await;
    assert_eq!(
        recovered.payload.get("rowCount"),
        Some(&json!(2)),
        "恢复后应自动连回并读到新增行"
    );
    let snapshot = engine.node_status_snapshot().await;
    let q = status_of(&snapshot, "q");
    assert_eq!(q.state, "green", "恢复后应转回绿点: {q:?}");

    // 再拍一次：证明池没被上一次失败毒化（不是「第一次重连成功、第二次又炸」）。
    engine.emit("tick", json!({"payload": {}})).await.unwrap();
    let again = next_from(&mut debug, "q").await;
    assert_eq!(again.payload.get("rowCount"), Some(&json!(2)));

    engine.stop().await.ok();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn retryable_and_data_errors_are_separated() {
    // 连接类：真发一次 TCP 连接到现在没监听的 5432，错误必须标记可重试。
    let closed = db_driver::DatabaseConnectionConfig {
        db_type: db_driver::DatabaseType::Postgresql,
        host: "127.0.0.1".into(),
        port: 5432,
        database: "probe".into(),
        username: "probe".into(),
        password: "probe".into(),
        ..Default::default()
    };
    let err = db_driver::test_connection_with_timeout(&closed, None, Duration::from_secs(2))
        .await
        .expect_err("没有服务监听时应连接失败");
    assert!(err.retryable(), "连接失败应标记可重试: {}", err.message());

    // 数据类：库在但语句有语法错 → 不该重试（重试只会重复报同一个错）。
    let dir = work_dir("error-classes");
    let db_path = dir.join("flow.db");
    setup_db(&db_path, &["CREATE TABLE t (id INTEGER)"]).await;
    let cfg = db_driver::DatabaseConnectionConfig {
        db_type: db_driver::DatabaseType::Sqlite,
        database: db_path.to_string_lossy().to_string(),
        ..Default::default()
    };
    let err = db_driver::execute_sql(&cfg, "SELEC broken")
        .await
        .expect_err("语法错误应失败");
    assert!(!err.retryable(), "数据类错误不该重试: {}", err.message());

    // 重试策略本身：退避指数增长、次数受 options 控制、非法值退回缺省。
    let mut policy_cfg = cfg.clone();
    policy_cfg
        .options
        .insert("retryAttempts".into(), "4".into());
    policy_cfg.options.insert("retryBaseMs".into(), "100".into());
    let policy = super::db_common::RetryPolicy::of(&policy_cfg);
    assert_eq!(policy.attempts, 4);
    assert_eq!(policy.base_ms, 100);
    assert_eq!(policy.delay_ms(0), 100);
    assert_eq!(policy.delay_ms(1), 200);
    assert_eq!(policy.delay_ms(2), 400);
    assert_eq!(policy.delay_ms(9), 5_000, "单次退避应封顶 5s");

    let mut bogus = cfg.clone();
    bogus.options.insert("retryAttempts".into(), "abc".into());
    let policy = super::db_common::RetryPolicy::of(&bogus);
    assert_eq!(policy.attempts, super::db_common::DEFAULT_RETRY_ATTEMPTS);
    assert_eq!(policy.base_ms, super::db_common::DEFAULT_RETRY_BASE_MS);

    // 数据类错误穿透 with_retry：只尝试 1 次、不退避。
    let attempts = std::cell::Cell::new(0u32);
    let result =
        super::db_common::with_retry(policy, || {
            attempts.set(attempts.get() + 1);
            async { Err::<(), db_driver::DbError>(db_driver::DbError::Query("语法错误".into())) }
        })
        .await;
    let failure = result.expect_err("应失败");
    assert_eq!(failure.attempts, 1, "数据类错误不该重试");
    assert_eq!(failure.waited_ms, 0);
    assert_eq!(attempts.get(), 1);

    db_driver::reset_connections().await;
    let _ = std::fs::remove_dir_all(&dir);
}