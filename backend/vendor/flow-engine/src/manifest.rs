//! 能力映射清单（`gateway/capability-manifest.json`）的运行时投影。
//!
//! 这份文件由编辑器 `capabilityCatalog.ts` 在发布时生成、随工程走；后端启动时读它，
//! 把「画布上出现的 type 是否属于本工程声明的能力」变成可校验数据，而不再只在
//! 两端各写一份字符串常量。执行器实现仍在 registry（行为），清单管**类型存在性与 schema**。

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilityManifestEntry {
    #[serde(rename = "type")]
    pub ty: String,
    pub type_no: Option<u64>,
    pub name: String,
    pub en_name: String,
    pub family: String,
    /// 画布按钮声明（inject/debug 有；其余节点缺省 null）。后端只透传，不做 UI 决策。
    #[serde(default)]
    pub button: Option<Value>,
    pub config_schema: Vec<Value>,
    pub default_config: Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilityManifest {
    pub schema_version: u32,
    pub generated_by: String,
    pub capability_count: usize,
    pub capabilities: Vec<CapabilityManifestEntry>,
}

impl CapabilityManifest {
    pub fn from_str(raw: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(raw)
    }

    pub fn from_path(path: impl AsRef<std::path::Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("读取能力清单 {} 失败：{e}", path.display()))?;
        Self::from_str(&raw).map_err(|e| format!("能力清单 {} 解析失败：{e}", path.display()))
    }

    pub fn contains_type(&self, ty: &str) -> bool {
        self.capabilities.iter().any(|c| c.ty == ty)
    }

    pub fn schema_of(&self, ty: &str) -> Option<&[Value]> {
        self.capabilities
            .iter()
            .find(|c| c.ty == ty)
            .map(|c| c.config_schema.as_slice())
    }

    pub fn known_types(&self) -> HashSet<&str> {
        self.capabilities.iter().map(|c| c.ty.as_str()).collect()
    }

    /// 校验流程定义里的类型：清单外的类型逐条报出，不静默放行。
    pub fn undeclared_types<'a>(
        &self,
        defs: impl IntoIterator<Item = &'a Map<String, Value>>,
    ) -> Vec<String> {
        let known = self.known_types();
        let mut unknown = Vec::new();
        for def in defs {
            if let Some(ty) = def.get("type").and_then(Value::as_str) {
                if !known.contains(ty) && !unknown.contains(&ty.to_string()) {
                    unknown.push(ty.to_string());
                }
            }
        }
        unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest() -> CapabilityManifest {
        CapabilityManifest::from_str(
            r#"{
              "schemaVersion": 1,
              "generatedBy": "idaq-craft/capabilityCatalog",
              "capabilityCount": 1,
              "capabilities": [{
                "type": "idaq-inject", "typeNo": 1, "name": "定时触发",
                "enName": "inject", "family": "source",
                "configSchema": [{"key":"props","type":"list-editor"}],
                "defaultConfig": {"props": []}
              }]
            }"#,
        )
        .unwrap()
    }

    #[test]
    fn parses_camel_case_projection() {
        let m = manifest();
        assert_eq!(m.schema_version, 1);
        assert!(m.contains_type("idaq-inject"));
        assert!(!m.contains_type("idaq-nope"));
        assert_eq!(m.schema_of("idaq-inject").unwrap().len(), 1);
        assert_eq!(m.capabilities[0].type_no, Some(1));
        // 回写仍是 camelCase（给 HTTP /manifest 直接用）
        let round = serde_json::to_value(&m).unwrap();
        assert_eq!(round["capabilities"][0]["typeNo"], json!(1));
    }

    #[test]
    fn undeclared_types_are_reported_not_swallowed() {
        let m = manifest();
        let defs = [json!({"type": "idaq-inject"}), json!({"type": "idaq-nope"}), json!({"type": "idaq-nope"})]
            .into_iter()
            .map(|v| v.as_object().unwrap().clone())
            .collect::<Vec<_>>();
        assert_eq!(m.undeclared_types(&defs), vec!["idaq-nope".to_string()]);
    }
}
