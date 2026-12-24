//! system crate：系统引导与生命周期。
//! bin 只调 bootstrap()，装配逻辑都在这里。

pub mod bootstrap;
pub mod config;
pub mod logging;
pub mod shutdown;
