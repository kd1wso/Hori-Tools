use std::io::Write;

use pulldown_cmark::{html, Event, Options, Parser};

use crate::inspection::{text, ContentKind};
use crate::modules::Converter;
use crate::{CancellationToken, EngineError, ErrorCode};

pub(super) fn converters() -> Vec<Converter> {
    vec![
        Converter {
            id: "markdown.html",
            input_mime: "text/markdown",
            output_mime: "text/html",
            accepts: |kind| matches!(kind, ContentKind::Text | ContentKind::Json),
            run: markdown,
        },
        Converter {
            id: "html.text",
            input_mime: "text/html",
            output_mime: "text/plain",
            accepts: |kind| matches!(kind, ContentKind::Text | ContentKind::Json),
            run: plain,
        },
    ]
}

fn source(input: &[u8]) -> Result<&str, EngineError> {
    if input.len() > 4 * 1024 * 1024 {
        return Err(EngineError::new(ErrorCode::InputLimit, "Web text exceeds 4 MiB"));
    }
    text(input).ok_or_else(|| EngineError::new(ErrorCode::InvalidInput, "Expected UTF-8 text"))
}

fn markdown(
    input: &[u8],
    output: &mut dyn Write,
    cancel: &CancellationToken,
) -> Result<(), EngineError> {
    let source = source(input)?;
    cancel.check()?;
    let events = Parser::new_ext(source, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH)
        .map(|event| match event {
            Event::Html(value) | Event::InlineHtml(value) => Event::Text(value),
            other => other,
        });
    html::write_html_io(output, events)?;
    cancel.check()
}

fn plain(
    input: &[u8],
    output: &mut dyn Write,
    cancel: &CancellationToken,
) -> Result<(), EngineError> {
    let source = source(input)?;
    cancel.check()?;
    let rendered = html2text::from_read(source.as_bytes(), 80)
        .map_err(|error| EngineError::new(ErrorCode::InvalidInput, error.to_string()))?;
    cancel.check()?;
    output.write_all(rendered.as_bytes())?;
    Ok(())
}
