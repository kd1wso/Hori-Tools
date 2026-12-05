mod office;
mod web;

use std::io::Write;

use super::Converter;
use crate::inspection::{text, ContentKind};
use crate::{CancellationToken, Capability, EngineError, ErrorCode};

pub fn capabilities() -> Vec<Capability> {
    converters().iter().map(Converter::capability).collect()
}

pub(crate) fn converters() -> Vec<Converter> {
    let mut routes = vec![Converter {
        id: "text.html",
        input_mime: "text/plain",
        output_mime: "text/html",
        accepts: |kind| matches!(kind, ContentKind::Text | ContentKind::Json),
        run: to_html,
    }];
    routes.extend(web::converters());
    routes.extend(office::converters());
    routes
}

fn to_html(
    input: &[u8],
    output: &mut dyn Write,
    cancel: &CancellationToken,
) -> Result<(), EngineError> {
    let source = text(input)
        .ok_or_else(|| EngineError::new(ErrorCode::InvalidInput, "Expected UTF-8 text"))?;
    cancel.check()?;
    output.write_all(b"<!doctype html>\n<html><head><meta charset=\"utf-8\"></head><body><pre>")?;
    for character in source.chars() {
        match character {
            '&' => output.write_all(b"&amp;")?,
            '<' => output.write_all(b"&lt;")?,
            '>' => output.write_all(b"&gt;")?,
            '"' => output.write_all(b"&quot;")?,
            '\'' => output.write_all(b"&#39;")?,
            _ => {
                let mut buffer = [0; 4];
                output.write_all(character.encode_utf8(&mut buffer).as_bytes())?;
            }
        }
    }
    output.write_all(b"</pre></body></html>\n")?;
    Ok(())
}

