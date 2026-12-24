//! 连接配置模型：字段与命名沿用前端 `DatabaseConnectionConfig`（camelCase），
//! 从空间大屏设计器的数据源命令实现抽取，主应用与流程引擎共用同一份定义。

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// 数据库类型。序列化名与前端 `DatabaseType` 联合类型保持一致（全小写）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DatabaseType {
    GreptimeDB,
    Mysql,
    Postgresql,
    Mongodb,
    Redis,
    InfluxDB,
    ClickHouse,
    /// 本地文件库。前端数据源面板不列出，供流程节点配置与离线集成验证使用。
    Sqlite,
    /// S3 兼容对象存储（MinIO / 阿里云 OSS / 腾讯云 COS 同一族）。
    /// 前端数据源面板不列出，只给对象存储写入节点（idaq-s3-put）用。
    S3,
}

impl Default for DatabaseType {
    fn default() -> Self {
        Self::Mysql
    }
}

impl DatabaseType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::GreptimeDB => "greptimedb",
            Self::Mysql => "mysql",
            Self::Postgresql => "postgresql",
            Self::Mongodb => "mongodb",
            Self::Redis => "redis",
            Self::InfluxDB => "influxdb",
            Self::ClickHouse => "clickhouse",
            Self::Sqlite => "sqlite",
            Self::S3 => "s3",
        }
    }

    /// 缺省端口，与前端 `DATABASE_DEFAULTS` 一致。
    pub fn default_port(self) -> u32 {
        match self {
            Self::GreptimeDB => 4003,
            Self::Mysql => 3306,
            Self::Postgresql => 5432,
            Self::Mongodb => 27017,
            Self::Redis => 6379,
            Self::InfluxDB => 8086,
            Self::ClickHouse => 8123,
            Self::Sqlite => 0,
            // MinIO / OSS / COS 的缺省 HTTP 端口同一口径。
            Self::S3 => 9000,
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "greptimedb" => Self::GreptimeDB,
            "postgresql" | "postgres" | "pg" => Self::Postgresql,
            "mongodb" | "mongo" => Self::Mongodb,
            "redis" => Self::Redis,
            "influxdb" | "influx" => Self::InfluxDB,
            "clickhouse" => Self::ClickHouse,
            "sqlite" | "sqlite3" => Self::Sqlite,
            "s3" | "minio" | "oss" | "cos" => Self::S3,
            _ => Self::Mysql,
        }
    }
}

/// GreptimeDB 四种接入模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GreptimeDBConnectionMode {
    Postgresql,
    Mysql,
    #[serde(rename = "http-sql")]
    HttpSql,
    #[serde(rename = "http-promql")]
    HttpPromql,
}

impl Default for GreptimeDBConnectionMode {
    fn default() -> Self {
        Self::Postgresql
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseConnectionConfig {
    pub db_type: DatabaseType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_mode: Option<GreptimeDBConnectionMode>,
    pub host: String,
    pub port: u32,
    pub username: String,
    pub password: String,
    pub database: String,
    #[serde(default)]
    pub options: HashMap<String, String>,
}

impl Default for DatabaseConnectionConfig {
    fn default() -> Self {
        Self {
            db_type: DatabaseType::Mysql,
            connection_mode: None,
            host: "localhost".to_string(),
            port: 3306,
            username: String::new(),
            password: String::new(),
            database: String::new(),
            options: HashMap::new(),
        }
    }
}

impl DatabaseConnectionConfig {
    /// 数据库名，空值时沿用各库的缺省值（与设计器应用实现一致）。
    pub fn database_or(&self, fallback: &'static str) -> String {
        if self.database.is_empty() {
            fallback.to_string()
        } else {
            self.database.clone()
        }
    }

    pub fn mode(&self) -> GreptimeDBConnectionMode {
        self.connection_mode.unwrap_or_default()
    }

    pub fn option_or<'a>(&'a self, key: &str, fallback: &'a str) -> &'a str {
        self.options.get(key).map(|s| s.as_str()).unwrap_or(fallback)
    }

    pub fn postgres_url(&self) -> String {
        let db = self.database_or("public");
        let ssl = self.option_or("sslmode", "disable");
        let base = if self.username.is_empty() && self.password.is_empty() {
            format!("postgres://{}:{}/{}", self.host, self.port, db)
        } else if self.password.is_empty() {
            format!("postgres://{}@{}:{}/{}", self.username, self.host, self.port, db)
        } else {
            format!(
                "postgres://{}:{}@{}:{}/{}",
                self.username, self.password, self.host, self.port, db
            )
        };
        format!("{}?sslmode={}", base, ssl)
    }

    pub fn mysql_url(&self) -> String {
        let db = self.database_or("public");
        let ssl = self.option_or("ssl-mode", "DISABLED");
        let base = if self.username.is_empty() && self.password.is_empty() {
            format!("mysql://{}:{}/{}", self.host, self.port, db)
        } else if self.password.is_empty() {
            format!("mysql://{}@{}:{}/{}", self.username, self.host, self.port, db)
        } else {
            format!(
                "mysql://{}:{}@{}:{}/{}",
                self.username, self.password, self.host, self.port, db
            )
        };
        format!("{}?ssl-mode={}", base, ssl)
    }

    /// 本地文件库的落点：`database` 即文件路径，`:memory:` 供测试使用。
    pub fn sqlite_path(&self) -> String {
        if self.database.is_empty() {
            ":memory:".to_string()
        } else {
            self.database.clone()
        }
    }

    pub fn greptime_sql_url(&self) -> String {
        format!(
            "http://{}:{}/v1/sql?db={}",
            self.host,
            self.port,
            self.database_or("public")
        )
    }

    pub fn greptime_promql_url(&self) -> String {
        format!(
            "http://{}:{}/v1/promql?db={}",
            self.host,
            self.port,
            self.database_or("public")
        )
    }

    pub fn clickhouse_url(&self) -> String {
        format!("http://{}:{}", self.host, self.port)
    }

    // ------------------------------------------------------------ 对象存储

    /// S3 端点：`options.endpoint` 优先（MinIO 常带自定义域名/路径前缀），否则按 host:port 拼。
    pub fn s3_endpoint(&self) -> String {
        let explicit = self.option_or("endpoint", "");
        if !explicit.trim().is_empty() {
            return explicit.trim_end_matches('/').to_string();
        }
        let scheme = self.option_or("scheme", "http");
        format!("{}://{}:{}", scheme, self.host, self.port)
    }

    /// 签名区域。MinIO 默认 `us-east-1`；OSS/COS 必须填真实区域，否则签名被拒。
    pub fn s3_region(&self) -> String {
        self.option_or("region", "us-east-1").to_string()
    }

    /// 访问密钥：`options.accessKey` 优先，退回连接配置里的账号字段。
    pub fn s3_access_key(&self) -> String {
        let explicit = self.option_or("accessKey", "");
        if explicit.is_empty() {
            self.username.clone()
        } else {
            explicit.to_string()
        }
    }

    /// 密钥：`options.secretKey` 优先，退回连接配置里的口令字段。
    pub fn s3_secret_key(&self) -> String {
        let explicit = self.option_or("secretKey", "");
        if explicit.is_empty() {
            self.password.clone()
        } else {
            explicit.to_string()
        }
    }

    /// 是否用 path-style 寻址（`host/bucket/object`）。MinIO 必须 true；云厂商两种都支持。
    pub fn s3_path_style(&self) -> bool {
        !matches!(self.option_or("pathStyle", "true"), "false" | "0" | "no")
    }

    /// 去掉口令等敏感项后的描述，用于日志与错误信息。
    pub fn describe(&self) -> String {
        match self.db_type {
            DatabaseType::Sqlite => format!("sqlite:{}", self.sqlite_path()),
            DatabaseType::S3 => format!("s3:{}", self.s3_endpoint()),
            other => format!("{}://{}:{}/{}", other.as_str(), self.host, self.port, self.database),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camel_case_roundtrip_matches_frontend() {
        let raw = r#"{
            "dbType": "greptimedb",
            "connectionMode": "http-sql",
            "host": "127.0.0.1",
            "port": 4000,
            "username": "u",
            "password": "p",
            "database": "public",
            "options": {"sslmode": "disable"}
        }"#;
        let cfg: DatabaseConnectionConfig = serde_json::from_str(raw).expect("配置反序列化失败");
        assert_eq!(cfg.db_type, DatabaseType::GreptimeDB);
        assert_eq!(cfg.mode(), GreptimeDBConnectionMode::HttpSql);
        assert_eq!(cfg.port, 4000);
        let back = serde_json::to_value(&cfg).expect("序列化失败");
        assert_eq!(back["dbType"], "greptimedb");
        assert_eq!(back["connectionMode"], "http-sql");
    }

    #[test]
    fn sqlite_path_defaults_to_memory() {
        let cfg = DatabaseConnectionConfig {
            db_type: DatabaseType::Sqlite,
            database: String::new(),
            ..Default::default()
        };
        assert_eq!(cfg.sqlite_path(), ":memory:");
    }

    #[test]
    fn connection_urls_carry_credentials_only_when_present() {
        let cfg = DatabaseConnectionConfig {
            db_type: DatabaseType::Postgresql,
            host: "10.0.0.2".into(),
            port: 5432,
            username: "ops".into(),
            password: String::new(),
            database: "meter".into(),
            ..Default::default()
        };
        assert_eq!(
            cfg.postgres_url(),
            "postgres://ops@10.0.0.2:5432/meter?sslmode=disable"
        );
    }
}