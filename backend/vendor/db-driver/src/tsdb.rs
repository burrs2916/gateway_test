//! 时序库写入通路：InfluxDB / GreptimeDB 的行协议，ClickHouse 的多值 INSERT。
//!
//! 与 `sql.rs` 的分工：SQL 通路负责「查」，这里负责「按时间序列的行语义写」。
//! 两条通路的连接配置同源（同一个 `DatabaseConnectionConfig`），所以一个 `idaq-db-config`
//! 既能被查询节点用，也能被时序写入节点用。
//!
//! 行协议（InfluxDB line protocol）的三条硬规则，解析端不认识就会丢数据，这里逐条守住：
//! 1. measurement / tag key / tag value / field key 里的逗号、等号、空格必须反斜杠转义；
//! 2. 字符串字段值必须双引号包裹，内部的引号与反斜杠要转义；
//! 3. 整数字段必须带 `i` 后缀，无符号整数带 `u`；浮点不能是 NaN/Inf（InfluxDB 直接拒收）。

use crate::config::{DatabaseConnectionConfig, DatabaseType};
use crate::error::DbError;
use serde::Serialize;
use std::time::Duration;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

// ---------------------------------------------------------------- 数据模型

/// 时序测点的一个字段值。类型必须显式区分：行协议靠后缀区分整数与浮点，
/// 数字一律当浮点会被查询端按 double 读，趋势图上出现精度毛刺。
#[derive(Debug, Clone, PartialEq)]
pub enum FieldValue {
    Float(f64),
    Int(i64),
    UInt(u64),
    Str(String),
    Bool(bool),
}

impl FieldValue {
    /// 行协议里的字段值字面量（含字符串引号与整数后缀）。
    pub fn render(&self) -> Result<String, DbError> {
        Ok(match self {
            FieldValue::Float(v) => {
                if !v.is_finite() {
                    return Err(DbError::Query(format!("浮点字段不接受 NaN/Inf: {v}")));
                }
                format!("{v}")
            }
            FieldValue::Int(v) => format!("{v}i"),
            FieldValue::UInt(v) => format!("{v}u"),
            FieldValue::Bool(v) => v.to_string(),
            FieldValue::Str(s) => format!("\"{}\"", escape_field_str(s)),
        })
    }
}

/// 一行测点。`timestamp` 统一按 **epoch 毫秒** 存放，写出时按 `Precision` 换算——
/// 上游消息时间、`now` 与固定值三条来源都在毫秒口径汇合，避免各节点各写一套单位。
#[derive(Debug, Clone)]
pub struct LinePoint {
    pub measurement: String,
    pub tags: Vec<(String, String)>,
    pub fields: Vec<(String, FieldValue)>,
    pub timestamp: Option<i64>,
}

impl LinePoint {
    pub fn new(measurement: impl Into<String>) -> Self {
        Self {
            measurement: measurement.into(),
            tags: Vec::new(),
            fields: Vec::new(),
            timestamp: None,
        }
    }

    pub fn tag(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.tags.push((key.into(), value.into()));
        self
    }

    pub fn field(mut self, key: impl Into<String>, value: FieldValue) -> Self {
        self.fields.push((key.into(), value));
        self
    }

    pub fn at(mut self, timestamp_ms: i64) -> Self {
        self.timestamp = Some(timestamp_ms);
        self
    }
}

/// 行协议时间戳精度。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Precision {
    Ns,
    Us,
    Ms,
    S,
}

impl Precision {
    pub fn as_str(self) -> &'static str {
        match self {
            Precision::Ns => "ns",
            Precision::Us => "us",
            Precision::Ms => "ms",
            Precision::S => "s",
        }
    }

    pub fn from_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "ns" | "nanosecond" | "nanoseconds" => Precision::Ns,
            "us" | "µs" | "microsecond" | "microseconds" => Precision::Us,
            "s" | "sec" | "second" | "seconds" => Precision::S,
            _ => Precision::Ms,
        }
    }

    /// 把 epoch 毫秒换算成本精度的计数。
    pub fn from_millis(self, ms: i64) -> i64 {
        match self {
            Precision::Ns => ms.saturating_mul(1_000_000),
            Precision::Us => ms.saturating_mul(1_000),
            Precision::Ms => ms,
            Precision::S => ms / 1_000,
        }
    }
}

// ---------------------------------------------------------------- 转义与渲染

/// measurement 名转义：只处理逗号与空格（等号在 measurement 里合法）。
fn escape_measurement(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c == ',' || c == ' ' {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// tag 键值转义：逗号、等号、空格都要转义。
fn escape_tag(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c == ',' || c == '=' || c == ' ' {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// 字段键转义：与 tag 同理，等号在字段键里也需要转义。
fn escape_field_key(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c == ',' || c == '=' || c == ' ' {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// 字符串字段值转义：只需处理双引号与反斜杠。
fn escape_field_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c == '"' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// 单行渲染。measurement 为空时整行无意义，直接报配置错误（不静默丢点）。
pub fn render_line(point: &LinePoint, precision: Precision) -> Result<String, DbError> {
    if point.measurement.trim().is_empty() {
        return Err(DbError::Config("时序写入缺少 measurement（measurement 模板解析为空）".into()));
    }
    if point.fields.is_empty() {
        return Err(DbError::Config("时序写入缺少字段（fields 为空，一条点至少要有一个字段）".into()));
    }

    let mut line = escape_measurement(point.measurement.trim());
    for (k, v) in &point.tags {
        if k.trim().is_empty() {
            continue;
        }
        line.push(',');
        line.push_str(&escape_tag(k.trim()));
        line.push('=');
        line.push_str(&escape_tag(v));
    }
    line.push(' ');

    let mut first = true;
    for (k, v) in &point.fields {
        if k.trim().is_empty() {
            continue;
        }
        if !first {
            line.push(',');
        }
        first = false;
        line.push_str(&escape_field_key(k.trim()));
        line.push('=');
        line.push_str(&v.render()?);
    }
    if first {
        return Err(DbError::Config("时序写入的字段键全为空".into()));
    }

    if let Some(ts) = point.timestamp {
        line.push(' ');
        line.push_str(&precision.from_millis(ts).to_string());
    }
    Ok(line)
}

/// 整批渲染成行协议正文（`\n` 分隔，末尾带换行）。
pub fn render_line_protocol(
    points: &[LinePoint],
    precision: Precision,
) -> Result<String, DbError> {
    let mut body = String::new();
    for p in points {
        body.push_str(&render_line(p, precision)?);
        body.push('\n');
    }
    Ok(body)
}

// ---------------------------------------------------------------- 写出结果

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TsWriteOutcome {
    pub engine: String,
    pub points: usize,
    pub bytes: usize,
    /// line 协议走 HTTP 无表名；SQL 通路回填目标表。
    pub table: String,
}

// ---------------------------------------------------------------- HTTP 写出

fn client(timeout: Duration) -> Result<reqwest::Client, DbError> {
    reqwest::Client::builder()
        .timeout(timeout)
        .build()
        .map_err(|e| DbError::Internal(format!("HTTP 客户端创建失败: {e}")))
}

fn with_auth(
    req: reqwest::RequestBuilder,
    cfg: &DatabaseConnectionConfig,
) -> reqwest::RequestBuilder {
    // InfluxDB 2.x 用 token 头，1.x 用 basic；两者都给的时候优先 token。
    let token = cfg.option_or("token", "");
    if !token.trim().is_empty() {
        return req.bearer_auth(token.trim());
    }
    if cfg.username.is_empty() {
        req
    } else {
        req.basic_auth(&cfg.username, Some(&cfg.password))
    }
}

async fn post_body(
    req: reqwest::RequestBuilder,
    body: &str,
    what: &str,
) -> Result<(), DbError> {
    let resp = req
        .body(body.to_string())
        .send()
        .await
        .map_err(|e| DbError::Connect(format!("{what} 请求失败: {e}")))?;
    if resp.status().is_success() {
        return Ok(());
    }
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    let brief: String = text.trim().chars().take(300).collect();
    let detail = if brief.is_empty() {
        String::new()
    } else {
        format!(" - {brief}")
    };
    if status.is_server_error() {
        Err(DbError::Connect(format!("{what} HTTP {}{detail}", status.as_u16())))
    } else {
        Err(DbError::Query(format!("{what} HTTP {}{detail}", status.as_u16())))
    }
}

async fn write_influx(
    cfg: &DatabaseConnectionConfig,
    body: &str,
    precision: Precision,
    timeout: Duration,
) -> Result<(), DbError> {
    let db = cfg.database_or("default");
    let url = format!(
        "http://{}:{}/write?db={}&precision={}",
        cfg.host,
        cfg.port,
        urlencoding::encode(&db),
        precision.as_str()
    );
    let req = client(timeout)?
        .post(url)
        .header("Content-Type", "text/plain; charset=utf-8");
    post_body(with_auth(req, cfg), body, "InfluxDB 写入").await
}

async fn write_greptime(
    cfg: &DatabaseConnectionConfig,
    body: &str,
    precision: Precision,
    timeout: Duration,
) -> Result<(), DbError> {
    let db = cfg.database_or("public");
    let url = format!(
        "http://{}:{}/v1/influxdb/write?db={}&precision={}",
        cfg.host,
        cfg.port,
        urlencoding::encode(&db),
        precision.as_str()
    );
    let req = client(timeout)?
        .post(url)
        .header("Content-Type", "text/plain; charset=utf-8");
    post_body(with_auth(req, cfg), body, "GreptimeDB 写入").await
}

/// ClickHouse 的 SQL 型写入：把点摊平成列，一次 INSERT 多行。
///
/// 列顺序固定为 `tag... , field... , ts`；tag 当低基数字符串列，field 按值类型渲染字面量。
fn render_clickhouse_insert(
    table: &str,
    points: &[LinePoint],
    precision: Precision,
) -> Result<String, DbError> {
    if table.trim().is_empty() {
        return Err(DbError::Config("ClickHouse 写入缺少目标表".into()));
    }
    let mut tag_keys: Vec<String> = Vec::new();
    for p in points {
        for (k, _) in &p.tags {
            if !tag_keys.iter().any(|x| x == k) {
                tag_keys.push(k.clone());
            }
        }
    }
    let mut field_keys: Vec<String> = Vec::new();
    for p in points {
        for (k, _) in &p.fields {
            if !field_keys.iter().any(|x| x == k) {
                field_keys.push(k.clone());
            }
        }
    }
    if field_keys.is_empty() {
        return Err(DbError::Config("ClickHouse 写入的字段键全为空".into()));
    }

    let mut cols: Vec<String> = tag_keys.clone();
    cols.extend(field_keys.clone());
    cols.push("ts".to_string());

    let mut rows: Vec<String> = Vec::new();
    for p in points {
        let mut cells: Vec<String> = Vec::new();
        for k in &tag_keys {
            let v = p
                .tags
                .iter()
                .find(|(tk, _)| tk == k)
                .map(|(_, tv)| tv.clone())
                .unwrap_or_default();
            cells.push(format!("'{}'", v.replace('\\', "\\\\").replace('\'', "\\'")));
        }
        for k in &field_keys {
            let cell = match p.fields.iter().find(|(fk, _)| fk == k) {
                Some((_, FieldValue::Float(v))) => {
                    if !v.is_finite() {
                        return Err(DbError::Query(format!("浮点字段不接受 NaN/Inf: {v}")));
                    }
                    format!("{v}")
                }
                Some((_, FieldValue::Int(v))) => format!("{v}"),
                Some((_, FieldValue::UInt(v))) => format!("{v}"),
                Some((_, FieldValue::Bool(v))) => if *v { "1".to_string() } else { "0".to_string() },
                Some((_, FieldValue::Str(v))) => {
                    format!("'{}'", v.replace('\\', "\\\\").replace('\'', "\\'"))
                }
                // 该行没有这个字段：用默认空值占位，保持列对齐（ClickHouse 不接受缺列）。
                None => "NULL".to_string(),
            };
            cells.push(cell);
        }
        let ts = p
            .timestamp
            .map(|ms| precision.from_millis(ms).to_string())
            .unwrap_or_else(|| "0".to_string());
        cells.push(ts);
        rows.push(format!("({})", cells.join(",")));
    }

    Ok(format!(
        "INSERT INTO {} ({}) VALUES {}",
        table.trim(),
        cols.join(","),
        rows.join(",")
    ))
}

/// 统一入口：按库型选协议写出。`table` 只对 SQL 型通路有意义，
/// 行协议型通路忽略它（InfluxDB/GreptimeDB 的表名就是 measurement 本身）。
pub async fn write_points(
    cfg: &DatabaseConnectionConfig,
    points: &[LinePoint],
    precision: Precision,
    table: &str,
    timeout: Option<Duration>,
) -> Result<TsWriteOutcome, DbError> {
    if points.is_empty() {
        return Err(DbError::Config("时序写入没有可写的点".into()));
    }
    let timeout = timeout.unwrap_or(DEFAULT_TIMEOUT);

    match cfg.db_type {
        DatabaseType::InfluxDB => {
            let body = render_line_protocol(points, precision)?;
            let bytes = body.len();
            write_influx(cfg, &body, precision, timeout).await?;
            Ok(TsWriteOutcome {
                engine: "influxdb".into(),
                points: points.len(),
                bytes,
                table: String::new(),
            })
        }
        DatabaseType::GreptimeDB => {
            let body = render_line_protocol(points, precision)?;
            let bytes = body.len();
            write_greptime(cfg, &body, precision, timeout).await?;
            Ok(TsWriteOutcome {
                engine: "greptimedb".into(),
                points: points.len(),
                bytes,
                table: String::new(),
            })
        }
        DatabaseType::ClickHouse => {
            let sql = render_clickhouse_insert(table, points, precision)?;
            let bytes = sql.len();
            tokio::time::timeout(timeout, crate::http_sql::execute_clickhouse(cfg, &sql))
                .await
                .map_err(|_| DbError::Timeout(timeout.as_millis() as u64))??;
            Ok(TsWriteOutcome {
                engine: "clickhouse".into(),
                points: points.len(),
                bytes,
                table: table.trim().to_string(),
            })
        }
        other => Err(DbError::Unsupported(format!(
            "{} 不是时序库：时序写入支持 InfluxDB / GreptimeDB / ClickHouse",
            other.as_str()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_tags_fields_and_timestamp() {
        let p = LinePoint::new("meter")
            .tag("dev", "D1")
            .field("temp", FieldValue::Float(23.5))
            .field("humi", FieldValue::Int(60))
            .at(1_700_000_000_000);
        let line = render_line(&p, Precision::Ms).unwrap();
        assert_eq!(line, "meter,dev=D1 temp=23.5,humi=60i 1700000000000");
    }

    #[test]
    fn precision_converts_from_millis() {
        assert_eq!(Precision::Ns.from_millis(1_700_000_000_123), 1_700_000_000_123_000_000);
        assert_eq!(Precision::Us.from_millis(1_700_000_000_123), 1_700_000_000_123_000);
        assert_eq!(Precision::Ms.from_millis(1_700_000_000_123), 1_700_000_000_123);
        assert_eq!(Precision::S.from_millis(1_700_000_000_123), 1_700_000_000);
        assert_eq!(Precision::from_lossy("US"), Precision::Us);
        assert_eq!(Precision::from_lossy(""), Precision::Ms);
    }

    #[test]
    fn escapes_reserved_chars() {
        let p = LinePoint::new("meter room")
            .tag("dev name", "D=1")
            .field("te mp", FieldValue::Str("a\"b\\c".to_string()));
        let line = render_line(&p, Precision::Ms).unwrap();
        assert_eq!(line, "meter\\ room,dev\\ name=D\\=1 te\\ mp=\"a\\\"b\\\\c\"");
    }

    #[test]
    fn bool_and_uint_suffixes() {
        assert_eq!(FieldValue::Bool(true).render().unwrap(), "true");
        assert_eq!(FieldValue::UInt(7).render().unwrap(), "7u");
        assert!(FieldValue::Float(f64::NAN).render().is_err());
    }

    #[test]
    fn rejects_empty_measurement_and_fields() {
        assert!(render_line(&LinePoint::new(""), Precision::Ms).is_err());
        assert!(render_line(&LinePoint::new("m"), Precision::Ms).is_err());
    }

    #[test]
    fn batch_joins_with_newline() {
        let a = LinePoint::new("m").field("v", FieldValue::Int(1));
        let b = LinePoint::new("m").field("v", FieldValue::Int(2));
        let body = render_line_protocol(&[a, b], Precision::Ms).unwrap();
        assert_eq!(body, "m v=1i\nm v=2i\n");
    }

    #[test]
    fn clickhouse_insert_aligns_columns_across_rows() {
        let a = LinePoint::new("t")
            .tag("dev", "D1")
            .field("temp", FieldValue::Float(1.5))
            .at(1_700_000_000_000);
        let b = LinePoint::new("t")
            .tag("dev", "D2")
            .field("humi", FieldValue::Int(60))
            .at(1_700_000_001_000);
        let sql = render_clickhouse_insert("meter", &[a, b], Precision::Ms).unwrap();
        assert_eq!(
            sql,
            "INSERT INTO meter (dev,temp,humi,ts) VALUES ('D1',1.5,NULL,1700000000000),('D2',NULL,60,1700000001000)"
        );
    }

    #[test]
    fn non_tsdb_type_is_unsupported() {
        let cfg = DatabaseConnectionConfig {
            db_type: DatabaseType::Mysql,
            ..Default::default()
        };
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let err = rt
            .block_on(write_points(&cfg, &[LinePoint::new("m").field("v", FieldValue::Int(1))], Precision::Ms, "", None))
            .unwrap_err();
        assert!(matches!(err, DbError::Unsupported(_)));
    }
}