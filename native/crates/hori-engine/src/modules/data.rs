use std::collections::HashSet;
use std::io::Write;

use serde::de::{MapAccess, Visitor};
use serde::ser::{SerializeMap, SerializeSeq};
use serde::{Deserializer, Serialize, Serializer};
use serde_json::value::RawValue;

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
    let value = parse(source, cancel, 0)?;
    cancel.check()?;
    let result = if pretty {
        serde_json::to_writer_pretty(output, &value)
    } else {
        serde_json::to_writer(output, &value)
    };
    result.map_err(|error| EngineError::new(ErrorCode::Io, error.to_string()))
}

// Raw scalar tokens retain exact number spelling and precision. Vec-backed
// objects retain insertion order; decoded duplicate keys are rejected.
enum Json {
    Scalar(Box<RawValue>),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Serialize for Json {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Scalar(raw) => raw.serialize(serializer),
            Self::Array(values) => {
                let mut sequence = serializer.serialize_seq(Some(values.len()))?;
                for value in values {
                    sequence.serialize_element(value)?;
                }
                sequence.end()
            }
            Self::Object(values) => {
                let mut map = serializer.serialize_map(Some(values.len()))?;
                for (key, value) in values {
                    map.serialize_entry(key, value)?;
                }
                map.end()
            }
        }
    }
}

struct ObjectVisitor;

impl<'de> Visitor<'de> for ObjectVisitor {
    type Value = Vec<(String, Box<RawValue>)>;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a JSON object with unique keys")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut keys = HashSet::new();
        let mut entries = Vec::new();
        while let Some(key) = map.next_key::<String>()? {
            if !keys.insert(key.clone()) {
                return Err(serde::de::Error::custom("Duplicate JSON object key"));
            }
            entries.push((key, map.next_value()?));
        }
        Ok(entries)
    }
}

fn parse(source: &str, cancel: &CancellationToken, depth: usize) -> Result<Json, EngineError> {
    cancel.check()?;
    if depth > 128 {
        return Err(EngineError::new(
            ErrorCode::InvalidInput,
            "JSON nesting limit exceeded",
        ));
    }
    let source = source.trim_matches([' ', '\t', '\r', '\n']);
    let invalid =
        |error: serde_json::Error| EngineError::new(ErrorCode::InvalidInput, error.to_string());
    let value = match source.as_bytes().first() {
        Some(b'{') => {
            let mut deserializer = serde_json::Deserializer::from_str(source);
            let entries = deserializer
                .deserialize_map(ObjectVisitor)
                .map_err(invalid)?;
            deserializer.end().map_err(invalid)?;
            let mut values = Vec::new();
            for (key, raw) in entries {
                values.push((key, parse(raw.get(), cancel, depth + 1)?));
            }
            Json::Object(values)
        }
        Some(b'[') => {
            let entries: Vec<Box<RawValue>> = serde_json::from_str(source).map_err(invalid)?;
            let mut values = Vec::new();
            for raw in entries {
                values.push(parse(raw.get(), cancel, depth + 1)?);
            }
            Json::Array(values)
        }
        _ => Json::Scalar(serde_json::from_str(source).map_err(invalid)?),
    };
    cancel.check()?;
    Ok(value)
}
