//! 文档库通路：连通性检查 + 文档写入 + 变更流订阅。
//!
//! 文档写入的语义与 SQL 写入刻意对齐：同一个 `idaq-db-config` 既能连关系库也能连文档库，
//! 节点上只换「集合」与「操作」，回执都带「写入多少、命中多少」，现场排障口径一致。

use crate::config::DatabaseConnectionConfig;
use crate::error::DbError;
use mongodb::bson::{doc, Document};
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(15);

fn uri(cfg: &DatabaseConnectionConfig) -> String {
    if cfg.username.is_empty() {
        format!("mongodb://{}:{}/", cfg.host, cfg.port)
    } else {
        format!(
            "mongodb://{}:{}@{}:{}/",
            cfg.username, cfg.password, cfg.host, cfg.port
        )
    }
}

async fn client(cfg: &DatabaseConnectionConfig) -> Result<mongodb::Client, DbError> {
    mongodb::Client::with_uri_str(uri(cfg))
        .await
        .map_err(|e| DbError::Connect(format!("{}: {e}", cfg.describe())))
}

pub async fn test(cfg: &DatabaseConnectionConfig) -> Result<Value, DbError> {
    let connect = async {
        let client = client(cfg).await?;
        let db_name = cfg.database_or("admin");
        client
            .database(&db_name)
            .run_command(doc! { "ping": 1 })
            .await
            .map_err(|e| DbError::Query(format!("ping 失败: {e}")))?;
        Ok::<String, DbError>(db_name)
    };
    let db_name = tokio::time::timeout(TIMEOUT, connect)
        .await
        .map_err(|_| DbError::Timeout(TIMEOUT.as_millis() as u64))??;
    Ok(serde_json::json!({
        "host": cfg.host,
        "port": cfg.port,
        "database": db_name,
        "engine": "mongodb"
    }))
}

// ---------------------------------------------------------------- 写入

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteOp {
    InsertOne,
    InsertMany,
    UpdateOne,
    UpdateMany,
    ReplaceOne,
}

impl WriteOp {
    pub fn from_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "insertmany" | "insert_many" | "many" | "batch" => WriteOp::InsertMany,
            "updateone" | "update_one" | "update" | "set" => WriteOp::UpdateOne,
            "updatemany" | "update_many" => WriteOp::UpdateMany,
            "replaceone" | "replace_one" | "replace" => WriteOp::ReplaceOne,
            _ => WriteOp::InsertOne,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            WriteOp::InsertOne => "insertOne",
            WriteOp::InsertMany => "insertMany",
            WriteOp::UpdateOne => "updateOne",
            WriteOp::UpdateMany => "updateMany",
            WriteOp::ReplaceOne => "replaceOne",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteReceipt {
    pub inserted: u64,
    pub matched: u64,
    pub modified: u64,
    pub upserted: u64,
}

fn to_document(value: &Value, what: &str) -> Result<Document, DbError> {
    mongodb::bson::to_document(value)
        .map_err(|e| DbError::Config(format!("{what} 不是合法文档: {e}")))
}

/// 写入一批文档。
///
/// - 插入类：`docs` 逐条写入（`insertMany` 合并为一次请求）；
/// - 更新类：`docs[0]` 当「要写的字段」，`filter` 当「命哪些行」；没给 filter 时
///   退化成按 `_id` 命中（文档自带 `_id` 才能定位，否则报配置错误而不是静默全表更新）。
pub async fn write_documents(
    cfg: &DatabaseConnectionConfig,
    collection: &str,
    op: WriteOp,
    docs: Vec<Value>,
    filter: Option<Value>,
    upsert: bool,
    timeout: Duration,
) -> Result<WriteReceipt, DbError> {
    if collection.trim().is_empty() {
        return Err(DbError::Config("文档写入缺少集合名".into()));
    }
    if docs.is_empty() {
        return Err(DbError::Config("文档写入没有可写的文档".into()));
    }

    let work = async {
        let client = client(cfg).await?;
        let db = client.database(&cfg.database_or("admin"));
        let coll = db.collection::<Document>(collection.trim());
        let mut receipt = WriteReceipt::default();

        match op {
            WriteOp::InsertOne => {
                let document = to_document(&docs[0], "写入文档")?;
                coll.insert_one(document)
                    .await
                    .map_err(|e| DbError::Query(format!("insertOne 失败: {e}")))?;
                receipt.inserted = 1;
            }
            WriteOp::InsertMany => {
                let mut batch = Vec::with_capacity(docs.len());
                for d in &docs {
                    batch.push(to_document(d, "写入文档")?);
                }
                let count = batch.len() as u64;
                coll.insert_many(batch)
                    .await
                    .map_err(|e| DbError::Query(format!("insertMany 失败: {e}")))?;
                receipt.inserted = count;
            }
            WriteOp::ReplaceOne => {
                let document = to_document(&docs[0], "替换文档")?;
                let condition = filter_of(&docs, filter)?;
                let options = mongodb::options::ReplaceOptions::builder().upsert(upsert).build();
                let result = coll
                    .replace_one(condition, document)
                    .with_options(options)
                    .await
                    .map_err(|e| DbError::Query(format!("replaceOne 失败: {e}")))?;
                receipt.matched = result.matched_count;
                receipt.modified = result.modified_count;
                receipt.upserted = result.upserted_id.map(|_| 1).unwrap_or(0);
            }
            WriteOp::UpdateOne | WriteOp::UpdateMany => {
                let condition = filter_of(&docs, filter)?;
                // 更新语义统一按 `$set`：上游消息里带什么字段就更新什么字段，
                // 不想覆盖的字段留在库里不动——这是现场最常用的口径。
                let mut set = to_document(&docs[0], "更新文档")?;
                set.remove("_id");
                if set.is_empty() {
                    return Err(DbError::Config("更新文档没有任何字段（全被 _id 过滤掉了）".into()));
                }
                let update = doc! { "$set": set };
                let options = mongodb::options::UpdateOptions::builder().upsert(upsert).build();
                if op == WriteOp::UpdateOne {
                    let result = coll
                        .update_one(condition, update)
                        .with_options(options)
                        .await
                        .map_err(|e| DbError::Query(format!("updateOne 失败: {e}")))?;
                    receipt.matched = result.matched_count;
                    receipt.modified = result.modified_count;
                    receipt.upserted = result.upserted_id.map(|_| 1).unwrap_or(0);
                } else {
                    let result = coll
                        .update_many(condition, update)
                        .with_options(options)
                        .await
                        .map_err(|e| DbError::Query(format!("updateMany 失败: {e}")))?;
                    receipt.matched = result.matched_count;
                    receipt.modified = result.modified_count;
                    receipt.upserted = result.upserted_id.map(|_| 1).unwrap_or(0);
                }
            }
        }
        Ok::<WriteReceipt, DbError>(receipt)
    };

    tokio::time::timeout(timeout, work)
        .await
        .map_err(|_| DbError::Timeout(timeout.as_millis() as u64))?
}

/// 更新类的命中条件：显式 `filter` 优先；否则取文档里的 `_id`；
/// 两者都没有就报配置错误——不能让一条配置疏忽变成「更新整张集合」。
fn filter_of(docs: &[Value], filter: Option<Value>) -> Result<Document, DbError> {
    if let Some(f) = filter {
        return to_document(&f, "过滤条件");
    }
    match docs.first().and_then(|d| d.get("_id")) {
        Some(id) => Ok(doc! { "_id": bson_of(id) }),
        None => Err(DbError::Config(
            "更新/替换需要过滤条件：给 filter，或让消息里带 _id".into(),
        )),
    }
}

/// JSON 标量转 BSON 值（只处理 `_id` 常见的字符串与数字）。
fn bson_of(v: &Value) -> mongodb::bson::Bson {
    match v {
        Value::String(s) => mongodb::bson::Bson::String(s.clone()),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                mongodb::bson::Bson::Int64(i)
            } else if let Some(f) = n.as_f64() {
                mongodb::bson::Bson::Double(f)
            } else {
                mongodb::bson::Bson::String(n.to_string())
            }
        }
        Value::Bool(b) => mongodb::bson::Bson::Boolean(*b),
        other => mongodb::bson::Bson::String(other.to_string()),
    }
}

// ---------------------------------------------------------------- 变更流

/// 一次变更流会话。事件形状：`{"operationType":"insert|update|...","documentKey":{...},"fullDocument":{...}}`。
pub struct ChangeStream {
    pub rx: tokio::sync::mpsc::UnboundedReceiver<Value>,
}

/// 订阅集合变更流。断线时接收端自然结束，由调用方按重连间隔重建。
pub async fn change_stream(
    cfg: &DatabaseConnectionConfig,
    collection: &str,
    filter: Option<Value>,
    timeout: Duration,
) -> Result<ChangeStream, DbError> {
    if collection.trim().is_empty() {
        return Err(DbError::Config("变更流订阅缺少集合名".into()));
    }
    let client = client(cfg).await?;
    let db = client.database(&cfg.database_or("admin"));
    let coll = db.collection::<Document>(collection.trim());

    let pipeline = match filter {
        Some(Value::Array(stages)) => {
            let mut parsed = Vec::with_capacity(stages.len());
            for s in &stages {
                parsed.push(to_document(s, "变更流管道阶段")?);
            }
            parsed
        }
        _ => Vec::new(),
    };

    // `watch()` 返回 builder，`.pipeline()` 仍返回 builder，真正发请求是 `.await` 那一步；
    // 所以超时要把整个 await 包起来，而不是包一个已经落地的 Result。
    let watch = coll.watch().pipeline(pipeline);
    let mut stream = tokio::time::timeout(timeout, watch)
        .await
        .map_err(|_| DbError::Timeout(timeout.as_millis() as u64))?
        .map_err(|e| DbError::Connect(format!("打开变更流失败: {e}")))?;

    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        use futures_util::StreamExt;
        while let Some(event) = stream.next().await {
            let Ok(event) = event else {
                // 变更流自身的错误（如集合被删）：结束会话，交给上层重建。
                break;
            };
            let payload = match mongodb::bson::to_bson(&event) {
                Ok(b) => bson_to_json(&b),
                Err(_) => Value::Null,
            };
            if tx.send(payload).is_err() {
                break;
            }
        }
    });
    Ok(ChangeStream { rx })
}

/// BSON → JSON。`ObjectId` 这类 JSON 没有的类型转成十六进制串，便于下游当字符串键用。
fn bson_to_json(b: &mongodb::bson::Bson) -> Value {
    use mongodb::bson::Bson;
    match b {
        Bson::Null | Bson::Undefined => Value::Null,
        Bson::Boolean(v) => Value::from(*v),
        Bson::Int32(v) => Value::from(*v),
        Bson::Int64(v) => Value::from(*v),
        Bson::Double(v) => Value::from(*v),
        Bson::String(v) => Value::from(v.clone()),
        Bson::ObjectId(v) => Value::from(v.to_hex()),
        Bson::DateTime(v) => Value::from(v.timestamp_millis()),
        Bson::Array(items) => Value::Array(items.iter().map(bson_to_json).collect()),
        Bson::Document(d) => {
            let mut map = serde_json::Map::new();
            for (k, v) in d.iter() {
                map.insert(k.clone(), bson_to_json(v));
            }
            Value::Object(map)
        }
        other => match other.clone().into_relaxed_extjson() {
            Value::Null => Value::Null,
            v => v,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DatabaseType;

    fn cfg(username: &str, password: &str, database: &str) -> DatabaseConnectionConfig {
        DatabaseConnectionConfig {
            db_type: DatabaseType::Mongodb,
            host: "10.0.0.9".to_string(),
            port: 27017,
            username: username.to_string(),
            password: password.to_string(),
            database: database.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn uri_without_credentials() {
        assert_eq!(uri(&cfg("", "", "")), "mongodb://10.0.0.9:27017/");
    }

    #[test]
    fn uri_with_credentials() {
        assert_eq!(uri(&cfg("u", "pw", "meter")), "mongodb://u:pw@10.0.0.9:27017/");
    }

    #[test]
    fn empty_database_falls_back_to_admin() {
        assert_eq!(cfg("", "", "").database_or("admin"), "admin");
        assert_eq!(cfg("", "", "meter").database_or("admin"), "meter");
    }

    #[test]
    fn write_op_names_round_trip() {
        for (s, op) in [
            ("insertOne", WriteOp::InsertOne),
            ("insertMany", WriteOp::InsertMany),
            ("updateOne", WriteOp::UpdateOne),
            ("updateMany", WriteOp::UpdateMany),
            ("replaceOne", WriteOp::ReplaceOne),
        ] {
            assert_eq!(WriteOp::from_lossy(s), op);
            assert_eq!(op.as_str(), s);
        }
        assert_eq!(WriteOp::from_lossy(""), WriteOp::InsertOne);
    }

    #[test]
    fn update_without_filter_needs_id() {
        let err = filter_of(&[serde_json::json!({"temp": 1})], None).unwrap_err();
        assert!(matches!(err, DbError::Config(_)));

        let with_id = filter_of(&[serde_json::json!({"_id": "abc"})], None).unwrap();
        assert_eq!(with_id, doc! { "_id": "abc" });

        let explicit = filter_of(&[serde_json::json!({})], Some(serde_json::json!({"dev": "D1"}))).unwrap();
        assert_eq!(explicit, doc! { "dev": "D1" });
    }

    #[test]
    fn bson_values_survive_json_round_trip() {
        assert_eq!(
            bson_to_json(&mongodb::bson::Bson::Int64(7)),
            serde_json::json!(7)
        );
        assert_eq!(
            bson_to_json(&mongodb::bson::Bson::ObjectId(
                mongodb::bson::oid::ObjectId::parse_str("507f1f77bcf86cd799439011").unwrap()
            )),
            serde_json::json!("507f1f77bcf86cd799439011")
        );
        assert_eq!(
            bson_to_json(&mongodb::bson::Bson::Document(doc! {"a": 1})),
            serde_json::json!({"a": 1})
        );
    }

    #[tokio::test]
    async fn empty_collection_is_config_error() {
        let err = write_documents(
            &cfg("", "", "meter"),
            "",
            WriteOp::InsertOne,
            vec![serde_json::json!({"a": 1})],
            None,
            false,
            TIMEOUT,
        )
        .await
        .unwrap_err();
        assert!(matches!(err, DbError::Config(_)));
    }
}