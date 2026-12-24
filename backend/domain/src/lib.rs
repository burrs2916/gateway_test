//! 纯快照模型：控制面回读用，不碰 IO。

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct FlowSnapshot {
    pub id: String,
    pub name: String,
    pub node_count: usize,
    pub edge_count: usize,
    pub running: bool,
    pub generation: u64,
}
