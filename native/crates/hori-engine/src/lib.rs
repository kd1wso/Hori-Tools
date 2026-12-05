//! Android-independent engine. Only executable conversions are advertised.
mod engine;
pub mod inspection;
pub mod modules;
mod protocol;

pub use engine::{CancellationToken, ConversionEngine};
pub use protocol::*;

pub fn engine_info() -> EngineInfo {
    ConversionEngine::new().info()
}
