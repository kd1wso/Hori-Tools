use std::io::Write;

use super::Converter;
use crate::inspection::{text, ContentKind};
use crate::{CancellationToken, Capability, EngineError, ErrorCode};

pub fn capabilities() -> Vec<Capability> {
    converters().iter().map(Converter::capability).collect()
}

pub(crate) fn converters() -> Vec<Converter> {
    vec![
        Converter {
            id: "json.pretty",
            input_mime: "application/json",
            output_mime: "application/json",
            accepts: accepts_json,
            run: |input, output, cancel| transform(input, output, cancel, true),
        },
        Converter {
            id: "json.minify",
            input_mime: "application/json",
            output_mime: "application/json",
            accepts: accepts_json,
            run: |input, output, cancel| transform(input, output, cancel, false),
        },
    ]
}

fn accepts_json(kind: ContentKind) -> bool {
    // Let the parser give malformed JSON a structured InvalidInput error.
    matches!(kind, ContentKind::Json | ContentKind::Text)
}

fn transform(
    input: &[u8],
    output: &mut dyn Write,
    cancel: &CancellationToken,
    pretty: bool,
) -> Result<(), EngineError> {
    cancel.check()?;
    let source = text(input)
        .ok_or_else(|| EngineError::new(ErrorCode::InvalidInput, "Expected UTF-8 JSON"))?;
    let value: serde_json::Value = serde_json::from_str(source)
        .map_err(|error| EngineError::new(ErrorCode::InvalidInput, error.to_string()))?;
    cancel.check()?;
    let result = if pretty {
        serde_json::to_writer_pretty(output, &value)
    } else {
        serde_json::to_writer(output, &value)
    };
    result.map_err(|error| EngineError::new(ErrorCode::Io, error.to_string()))
}
