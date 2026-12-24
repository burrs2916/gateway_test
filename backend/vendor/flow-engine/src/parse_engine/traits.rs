//! 数据解析器统一契约（E3.1c 从 edge-conductor domain/src/parser/traits.rs 平移）。
//!
//! 原 trait 位于业务 crate 的 domain 层；基座化后由 flow-engine 自持，
//! SchemaParser / 各帧解析器实现同一契约，上层调度只依赖此抽象。

use super::schema_types::{DataSchema, ParseResult};

pub trait DataParser: Send + Sync {
    fn parse(&self, data: &[u8], schema: &DataSchema) -> ParseResult;
    fn name(&self) -> &str;
}
