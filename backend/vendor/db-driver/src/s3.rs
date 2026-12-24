//! 对象存储写入通路：S3 兼容端点（AWS S3 / MinIO / 阿里 OSS / 腾讯 COS 的 S3 兼容模式）。
//!
//! 只依赖纯 Rust 的 HMAC-SHA256 与 SHA-256，不引原生签名库，也不引 AWS SDK
//! （SDK 体积与原生 TLS 依赖对网关工程不划算；PUT 一条对象只需要一段 SigV4）。
//!
//! 两条分支：
//! - 小对象（≤ 8 MiB）单次 PUT；
//! - 大对象走 5 MiB 分片（CreateMultipartUpload → UploadPart → CompleteMultipartUpload），
//!   分片上传协议里唯一需要解析的就是 `<UploadId>` 与每个分片返回的 `ETag`，用最小的
//!   字符串定位即可，不为了一个字段引入完整 XML 解析器。

use crate::config::DatabaseConnectionConfig;
use crate::error::DbError;
use hmac::{Hmac, Mac};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::time::Duration;

type HmacSha256 = Hmac<Sha256>;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
/// 分片大小：S3 规定除最后一片外不小于 5 MiB。
const PART_SIZE: usize = 5 * 1024 * 1024;
/// 单次 PUT 的上限：超过即转分片，避免网关内存被一条大报文顶爆。
const SINGLE_PUT_LIMIT: usize = 8 * 1024 * 1024;

// ---------------------------------------------------------------- 目标描述

#[derive(Debug, Clone)]
pub struct S3Target {
    pub endpoint: String,
    pub bucket: String,
    pub region: String,
    pub access_key: String,
    pub secret_key: String,
    pub path_style: bool,
}

impl S3Target {
    pub fn from_config(cfg: &DatabaseConnectionConfig, bucket: &str) -> Result<Self, DbError> {
        let bucket = bucket.trim();
        if bucket.is_empty() {
            return Err(DbError::Config("对象存储缺少桶名".into()));
        }
        let access_key = cfg.s3_access_key();
        let secret_key = cfg.s3_secret_key();
        if access_key.trim().is_empty() || secret_key.trim().is_empty() {
            return Err(DbError::Config(
                "对象存储缺少访问凭据（accessKey/secretKey 或连接配置的用户名/口令）".into(),
            ));
        }
        Ok(Self {
            endpoint: cfg.s3_endpoint(),
            bucket: bucket.to_string(),
            region: cfg.s3_region(),
            access_key,
            secret_key,
            path_style: cfg.s3_path_style(),
        })
    }

    /// 对象的完整 URL。`key` 已在调用前做过模板展开，这里只补前导斜杠。
    pub fn object_url(&self, key: &str) -> String {
        let key = key.trim_start_matches('/');
        if self.path_style {
            format!("{}/{}/{}", self.endpoint, self.bucket, key)
        } else {
            // 虚拟主机风格：把桶名塞进 host 的最前面。
            match self.endpoint.split_once("://") {
                Some((scheme, host)) => format!("{scheme}://{}.{}/{}", self.bucket, host, key),
                None => format!("{}/{}/{}", self.endpoint, self.bucket, key),
            }
        }
    }

    fn host(&self) -> String {
        if self.path_style {
            self.endpoint
                .split_once("://")
                .map(|(_, h)| h.to_string())
                .unwrap_or_else(|| self.endpoint.clone())
        } else {
            self.endpoint
                .split_once("://")
                .map(|(_, h)| format!("{}.{}", self.bucket, h))
                .unwrap_or_else(|| format!("{}.{}", self.bucket, self.endpoint))
        }
    }

    /// 签名的规范 URI：path-style 带桶名，虚拟主机风格不带。
    fn canonical_path(&self, key: &str) -> String {
        let key = key.trim_start_matches('/');
        if self.path_style {
            format!("/{}/{}", self.bucket, uri_encode_path(key))
        } else {
            format!("/{}", uri_encode_path(key))
        }
    }
}

/// 路径段编码：保留 `/`，其余按 RFC 3986 未保留字符集以外全部百分号编码。
fn uri_encode_path(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn hex_sha256(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

fn hmac(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC 接受任意长度密钥");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

/// SigV4 的派生签名密钥：`AWS4+secret → date → region → service → aws4_request`。
pub fn signing_key(secret: &str, date: &str, region: &str, service: &str) -> Vec<u8> {
    let k_date = hmac(format!("AWS4{secret}").as_bytes(), date.as_bytes());
    let k_region = hmac(&k_date, region.as_bytes());
    let k_service = hmac(&k_region, service.as_bytes());
    hmac(&k_service, b"aws4_request")
}

/// 计算 `Authorization` 头。`amz_date` 形如 `20261214T120000Z`，
/// 日期取自它的前 8 位——签名与请求头必须同一时刻，所以时间只从这一个入参取。
pub fn authorization(
    target: &S3Target,
    method: &str,
    key: &str,
    query: &str,
    payload_sha256: &str,
    content_type: Option<&str>,
    amz_date: &str,
) -> String {
    let date = &amz_date[..8];
    let region = target.region.as_str();
    let host = target.host();
    let canonical_uri = target.canonical_path(key);

    let mut canonical_headers = format!("host:{host}\n");
    let mut signed_headers = "host".to_string();
    if let Some(ct) = content_type {
        canonical_headers.push_str(&format!("content-type:{ct}\n"));
        signed_headers.push_str(";content-type");
    }
    canonical_headers.push_str(&format!("x-amz-content-sha256:{payload_sha256}\n"));
    canonical_headers.push_str(&format!("x-amz-date:{amz_date}\n"));
    signed_headers.push_str(";x-amz-content-sha256;x-amz-date");

    let canonical_request = format!(
        "{method}\n{canonical_uri}\n{query}\n{canonical_headers}\n{signed_headers}\n{payload_sha256}"
    );
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{date}/{region}/s3/aws4_request\n{}",
        hex_sha256(canonical_request.as_bytes())
    );
    let signing = signing_key(&target.secret_key, date, &target.region, "s3");
    let signature = hex::encode(hmac(&signing, string_to_sign.as_bytes()));

    format!(
        "AWS4-HMAC-SHA256 Credential={}/{}/{region}/s3/aws4_request, SignedHeaders={signed_headers}, Signature={signature}",
        target.access_key, date
    )
}

// ---------------------------------------------------------------- 写出结果

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PutOutcome {
    pub bucket: String,
    pub key: String,
    pub url: String,
    pub etag: String,
    pub bytes: usize,
    /// `single` 或 `multipart`，现场排障时一眼看出走没走分片。
    pub mode: String,
}

// ---------------------------------------------------------------- 请求封装

fn client(timeout: Duration) -> Result<reqwest::Client, DbError> {
    reqwest::Client::builder()
        .timeout(timeout)
        .build()
        .map_err(|e| DbError::Internal(format!("HTTP 客户端创建失败: {e}")))
}

async fn check(resp: reqwest::Response, what: &str) -> Result<reqwest::Response, DbError> {
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }
    let body = resp.text().await.unwrap_or_default();
    let brief: String = body.trim().chars().take(300).collect();
    let detail = if brief.is_empty() {
        String::new()
    } else {
        format!(" - {brief}")
    };
    let err = if status.as_u16() == 403 || status.is_server_error() {
        DbError::Connect(format!("{what} HTTP {}{detail}", status.as_u16()))
    } else {
        DbError::Query(format!("{what} HTTP {}{detail}", status.as_u16()))
    };
    Err(err)
}

fn amz_now() -> String {
    chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string()
}

/// 从 XML 正文里取出第一个 `<Tag>…</Tag>` 的内容。
fn xml_tag(body: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = body.find(&open)? + open.len();
    let rest = &body[start..];
    let end = rest.find(&close)?;
    Some(rest[..end].to_string())
}

fn etag_of(resp: &reqwest::Response) -> String {
    resp.headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim_matches('"')
        .to_string()
}

// ---------------------------------------------------------------- 上传

async fn put_single(
    target: &S3Target,
    key: &str,
    body: Vec<u8>,
    content_type: &str,
    overwrite: bool,
    timeout: Duration,
) -> Result<PutOutcome, DbError> {
    let payload_hash = hex_sha256(&body);
    let amz_date = amz_now();
    let auth = authorization(target, "PUT", key, "", &payload_hash, Some(content_type), &amz_date);
    let url = target.object_url(key);

    let mut req = client(timeout)?
        .put(&url)
        .header("Content-Type", content_type)
        .header("x-amz-date", &amz_date)
        .header("x-amz-content-sha256", &payload_hash)
        .header("Authorization", auth)
        .body(body.clone());
    if !overwrite {
        // S3 与 MinIO 都支持条件写：对象已存在时返回 412，比先 HEAD 再 PUT 少一次往返。
        req = req.header("If-None-Match", "*");
    }
    let resp = req
        .send()
        .await
        .map_err(|e| DbError::Connect(format!("对象上传请求失败: {e}")))?;
    let resp = check(resp, "对象上传").await?;
    let etag = etag_of(&resp);
    Ok(PutOutcome {
        bucket: target.bucket.clone(),
        key: key.to_string(),
        url,
        etag,
        bytes: body.len(),
        mode: "single".into(),
    })
}

async fn put_multipart(
    target: &S3Target,
    key: &str,
    body: Vec<u8>,
    content_type: &str,
    overwrite: bool,
    timeout: Duration,
) -> Result<PutOutcome, DbError> {
    let http = client(timeout)?;
    let url = target.object_url(key);

    // 0) 不允许覆盖时先判存在性：分片上传的 If-None-Match 只在 Complete 生效，
    //    S3 的实现差异过大，先 HEAD 一次语义最稳（小对象走单次 PUT 的条件写，不走这里）。
    if !overwrite {
        let head_hash = hex_sha256(b"");
        let amz_date = amz_now();
        let auth = authorization(target, "HEAD", key, "", &head_hash, None, &amz_date);
        let head = http
            .head(&url)
            .header("x-amz-date", &amz_date)
            .header("x-amz-content-sha256", &head_hash)
            .header("Authorization", auth)
            .send()
            .await
            .map_err(|e| DbError::Connect(format!("对象存在性检查失败: {e}")))?;
        if head.status().is_success() {
            return Err(DbError::Query(format!("对象已存在且未允许覆盖: {key}")));
        }
    }

    // 1) 建分片上传任务。查询串参与签名，所以必须与实际请求逐字节一致（按字典序）。
    let create_query = "uploads=";
    let payload_hash = hex_sha256(b"");
    let amz_date = amz_now();
    let auth = authorization(target, "POST", key, create_query, &payload_hash, Some(content_type), &amz_date);
    let resp = http
        .post(format!("{url}?uploads="))
        .header("Content-Type", content_type)
        .header("x-amz-date", &amz_date)
        .header("x-amz-content-sha256", &payload_hash)
        .header("Authorization", auth)
        .body(Vec::new())
        .send()
        .await
        .map_err(|e| DbError::Connect(format!("创建分片上传失败: {e}")))?;
    let resp = check(resp, "创建分片上传").await?;
    let xml = resp.text().await.unwrap_or_default();
    let upload_id = xml_tag(&xml, "UploadId")
        .ok_or_else(|| DbError::Query("创建分片上传未返回 UploadId".to_string()))?;

    // 2) 逐片上传，收集 ETag。
    let mut parts: Vec<(usize, String)> = Vec::new();
    let mut offset = 0usize;
    let mut index = 1usize;
    while offset < body.len() {
        let end = (offset + PART_SIZE).min(body.len());
        let chunk = body[offset..end].to_vec();
        let chunk_hash = hex_sha256(&chunk);
        let amz_date = amz_now();
        let query = format!("partNumber={index}&uploadId={}", urlencoding::encode(&upload_id));
        let auth = authorization(target, "PUT", key, &query, &chunk_hash, None, &amz_date);
        let resp = http
            .put(format!("{url}?{query}"))
            .header("x-amz-date", &amz_date)
            .header("x-amz-content-sha256", &chunk_hash)
            .header("Authorization", auth)
            .body(chunk)
            .send()
            .await
            .map_err(|e| DbError::Connect(format!("上传第 {index} 片失败: {e}")))?;
        let resp = check(resp, &format!("上传第 {index} 片")).await?;
        parts.push((index, etag_of(&resp)));
        offset = end;
        index += 1;
    }

    // 3) 合并。Complete 的正文本身参与签名。
    let mut xml = String::from("<CompleteMultipartUpload>");
    for (n, etag) in &parts {
        xml.push_str(&format!(
            "<Part><PartNumber>{n}</PartNumber><ETag>\"{etag}\"</ETag></Part>"
        ));
    }
    xml.push_str("</CompleteMultipartUpload>");
    let finish_body = xml.into_bytes();
    let finish_hash = hex_sha256(&finish_body);
    let amz_date = amz_now();
    let query = format!("uploadId={}", urlencoding::encode(&upload_id));
    let auth = authorization(target, "POST", key, &query, &finish_hash, None, &amz_date);
    let resp = http
        .post(format!("{url}?{query}"))
        .header("x-amz-date", &amz_date)
        .header("x-amz-content-sha256", &finish_hash)
        .header("Authorization", auth)
        .body(finish_body)
        .send()
        .await
        .map_err(|e| DbError::Connect(format!("合并分片失败: {e}")))?;
    check(resp, "合并分片").await?;

    Ok(PutOutcome {
        bucket: target.bucket.clone(),
        key: key.to_string(),
        url,
        etag: parts.last().map(|(_, e)| e.clone()).unwrap_or_default(),
        bytes: body.len(),
        mode: "multipart".into(),
    })
}

/// 统一入口：小对象单次 PUT，大对象自动分片。
pub async fn put_object(
    cfg: &DatabaseConnectionConfig,
    bucket: &str,
    key: &str,
    body: Vec<u8>,
    content_type: &str,
    overwrite: bool,
    timeout: Option<Duration>,
) -> Result<PutOutcome, DbError> {
    if key.trim().is_empty() {
        return Err(DbError::Config("对象名为空（对象名模板展开后没有内容）".into()));
    }
    let target = S3Target::from_config(cfg, bucket)?;
    let timeout = timeout.unwrap_or(DEFAULT_TIMEOUT);
    let content_type = if content_type.trim().is_empty() {
        "application/octet-stream"
    } else {
        content_type.trim()
    };
    let key = key.trim_start_matches('/').to_string();
    // 两条分支是两个不同的 async fn future，类型不同不能直接放进 if/else，
    // 统一 Box::pin 一次（每条消息只上传一个对象，这点装箱开销可忽略）。
    let work: std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<PutOutcome, DbError>> + Send>,
    > = if body.len() > SINGLE_PUT_LIMIT {
        Box::pin(put_multipart(&target, &key, body, content_type, overwrite, timeout))
    } else {
        Box::pin(put_single(&target, &key, body, content_type, overwrite, timeout))
    };
    tokio::time::timeout(timeout, work)
        .await
        .map_err(|_| DbError::Timeout(timeout.as_millis() as u64))?
}

/// 连通性检查：对桶根发一次 SigV4 签名的 `HEAD Bucket`。
///
/// 200/204 说明端点可达、桶存在且凭据有权访问；403 直接判凭据问题，
/// 404 说明桶名不对（不是网络问题），两类都给出可操作文案。
pub async fn test(cfg: &DatabaseConnectionConfig) -> Result<serde_json::Value, DbError> {
    let bucket = cfg
        .options
        .get("bucket")
        .cloned()
        .filter(|b| !b.trim().is_empty())
        .unwrap_or_else(|| cfg.database.clone());
    let target = S3Target::from_config(cfg, &bucket)?;
    let timeout = DEFAULT_TIMEOUT;
    let client = client(timeout)?;
    let amz_date = amz_now();
    let empty_hash = hex_sha256(b"");
    let url = format!("{}/{}/", target.endpoint.trim_end_matches('/'), target.bucket);
    let auth = authorization(&target, "HEAD", "", "", &empty_hash, None, &amz_date);

    let resp = client
        .head(&url)
        .header("x-amz-content-sha256", &empty_hash)
        .header("x-amz-date", &amz_date)
        .header("authorization", &auth)
        .send()
        .await
        .map_err(|e| DbError::Connect(format!("对象存储不可达: {e}")))?;

    let status = resp.status();
    if status.as_u16() == 403 {
        return Err(DbError::Config(format!(
            "对象存储凭据无效或无权访问桶 {}（HTTP 403）",
            target.bucket
        )));
    }
    if status.as_u16() == 404 {
        return Err(DbError::Query(format!("对象存储桶 {} 不存在（HTTP 404）", target.bucket)));
    }
    if !status.is_success() && status.as_u16() != 301 {
        return Err(DbError::Query(format!(
            "对象存储检查失败 HTTP {}",
            status.as_u16()
        )));
    }
    Ok(serde_json::json!({
        "engine": "s3",
        "endpoint": target.endpoint,
        "bucket": target.bucket,
        "pathStyle": target.path_style,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DatabaseType;

    fn target() -> S3Target {
        S3Target {
            endpoint: "http://minio.local:9000".into(),
            bucket: "meter".into(),
            region: "us-east-1".into(),
            access_key: "AKIAIOSFODNN7EXAMPLE".into(),
            secret_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".into(),
            path_style: true,
        }
    }

    #[test]
    fn signing_key_matches_aws_reference() {
        // AWS 文档「Deriving the signing key」的权威向量：
        // secret 用 `+` 版本，20150830 / us-east-1 / iam / aws4_request。
        let key = signing_key(
            "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY",
            "20150830",
            "us-east-1",
            "iam",
        );
        assert_eq!(
            hex::encode(key),
            "c4afb1cc5771d871763a393e44b703571b55cc28424d1a5e86da6ed3c154a4b9"
        );
    }

    #[test]
    fn sigv4_matches_spec_assembly() {
        // 规范请求的拼装口径（PUT、虚拟主机风格、只有 host + 两个 x-amz 头）
        // 用一份独立实现的同算法逐字节比对，防止漏掉空行或 SignedHeaders 顺序出错。
        let t = S3Target {
            endpoint: "https://s3.amazonaws.com".into(),
            bucket: "examplebucket".into(),
            region: "us-east-1".into(),
            access_key: "AKIAIOSFODNN7EXAMPLE".into(),
            secret_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".into(),
            path_style: false,
        };
        let empty_hash = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        let auth = authorization(&t, "PUT", "test.txt", "", empty_hash, None, "20130524T000000Z");
        assert!(
            auth.ends_with(
                "Signature=ea04dce2c5225534613582aa88f3fa9164370b73f396ad0e8cfeda0e9ef6669e"
            ),
            "实际签名: {auth}"
        );
        assert!(auth.contains("SignedHeaders=host;x-amz-content-sha256;x-amz-date"));
        assert!(auth.contains("Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request"));
    }

    #[test]
    fn path_style_and_virtual_host_urls() {
        assert_eq!(
            // key 是对象名，不含桶名；桶名由 target.bucket 拼进去。
            target().object_url("/D1/2026.json"),
            "http://minio.local:9000/meter/D1/2026.json"
        );
        let mut t = target();
        t.path_style = false;
        assert_eq!(t.object_url("D1/a.json"), "http://meter.minio.local:9000/D1/a.json");
    }

    #[test]
    fn path_is_encoded_but_keeps_slashes() {
        let t = target();
        assert_eq!(t.canonical_path("a b/c+d.json"), "/meter/a%20b/c%2Bd.json");
    }

    #[test]
    fn xml_tag_extracts_upload_id() {
        let xml = "<InitiateMultipartUploadResult><UploadId>abc123</UploadId></InitiateMultipartUploadResult>";
        assert_eq!(xml_tag(xml, "UploadId").as_deref(), Some("abc123"));
        assert_eq!(xml_tag(xml, "Missing"), None);
    }

    #[test]
    fn missing_bucket_or_credentials_is_config_error() {
        let cfg = DatabaseConnectionConfig {
            db_type: DatabaseType::S3,
            host: "minio".into(),
            port: 9000,
            ..Default::default()
        };
        let err = S3Target::from_config(&cfg, "").unwrap_err();
        assert!(matches!(err, DbError::Config(_)));
        let err = S3Target::from_config(&cfg, "meter").unwrap_err();
        assert!(matches!(err, DbError::Config(_)));
    }

    #[test]
    fn credentials_fall_back_to_options() {
        let mut cfg = DatabaseConnectionConfig {
            db_type: DatabaseType::S3,
            host: "minio".into(),
            port: 9000,
            ..Default::default()
        };
        cfg.options.insert("accessKey".into(), "ak".into());
        cfg.options.insert("secretKey".into(), "sk".into());
        let t = S3Target::from_config(&cfg, "meter").unwrap();
        assert_eq!(t.access_key, "ak");
        assert_eq!(t.secret_key, "sk");
        assert_eq!(t.endpoint, "http://minio:9000");
    }
}