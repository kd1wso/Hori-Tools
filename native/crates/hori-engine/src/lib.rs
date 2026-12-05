//! Android-independent conversion registry. Only implemented converters may be registered.
use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capability {
    pub id: String,
    pub input_mime: String,
    pub output_mime: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineInfo {
    pub protocol_version: u32,
    pub engine_version: &'static str,
    pub capabilities: Vec<Capability>,
}

pub fn engine_info() -> EngineInfo {
    EngineInfo {
        protocol_version: 1,
        engine_version: env!("CARGO_PKG_VERSION"),
        capabilities: vec![],
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn foundation_does_not_advertise_fake_conversions() {
        let info = super::engine_info();
        assert!(info.capabilities.is_empty());
        let json = serde_json::to_value(info).unwrap();
        assert_eq!(json["protocolVersion"], 1);
    }
}
