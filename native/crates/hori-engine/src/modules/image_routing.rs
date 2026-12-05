//! File-engine adapters for portable image operations.
use std::io::Write;

use super::images::{self, ImageError, ImageFormat, ImageOptions};
use super::Converter;
use crate::inspection::ContentKind;
use crate::{CancellationToken, EngineError, ErrorCode};

fn map_error(error: ImageError) -> EngineError {
    let code = match &error {
        ImageError::InvalidOptions(_) => ErrorCode::InvalidRequest,
        ImageError::ResourceLimit(_) => ErrorCode::InputLimit,
        ImageError::OutputLimit(_) => ErrorCode::OutputLimit,
        ImageError::UnsupportedCodec(_) => ErrorCode::UnsupportedConversion,
        ImageError::Cancelled => ErrorCode::Cancelled,
        _ => ErrorCode::InvalidInput,
    };
    EngineError::new(code, error.to_string())
}

pub(crate) fn run(
    id: &str,
    input: &[u8],
    output: &mut dyn Write,
    cancel: &CancellationToken,
    options: &ImageOptions,
) -> Result<Vec<String>, EngineError> {
    cancel.check()?;
    let format = match id.rsplit('.').next() {
        Some("png") => ImageFormat::Png,
        Some("jpeg") => ImageFormat::Jpeg,
        Some("webp") => ImageFormat::Webp,
        Some("bmp") => ImageFormat::Bmp,
        Some("gif") => ImageFormat::Gif,
        Some("tiff") => ImageFormat::Tiff,
        Some("ico") => ImageFormat::Ico,
        Some("avif") => ImageFormat::Avif,
        _ => {
            return Err(EngineError::new(
                ErrorCode::UnsupportedConversion,
                "Unknown image route",
            ))
        }
    };
    let result = images::convert(input, format, options).map_err(map_error)?;
    cancel.check()?;
    output.write_all(&result.bytes)?;
    Ok(result.warnings)
}

macro_rules! route {
    ($id:literal, $kind:ident, $mime:literal, $target:ident) => {
        Converter {
            id: $id,
            input_mime: $mime,
            output_mime: ImageFormat::$target.mime(),
            accepts: |kind| kind == ContentKind::$kind,
            run: |input, output, cancel| {
                run($id, input, output, cancel, &ImageOptions::default()).map(|_| ())
            },
        }
    };
}

pub(crate) fn converters() -> Vec<Converter> {
    vec![
        route!("png.jpeg", Png, "image/png", Jpeg),
        route!("png.webp", Png, "image/png", Webp),
        route!("png.avif", Png, "image/png", Avif),
        route!("png.bmp", Png, "image/png", Bmp),
        route!("jpeg.png", Jpeg, "image/jpeg", Png),
        route!("jpeg.webp", Jpeg, "image/jpeg", Webp),
        route!("jpeg.avif", Jpeg, "image/jpeg", Avif),
        route!("jpeg.bmp", Jpeg, "image/jpeg", Bmp),
        route!("webp.png", Webp, "image/webp", Png),
        route!("webp.jpeg", Webp, "image/webp", Jpeg),
        route!("webp.avif", Webp, "image/webp", Avif),
        route!("bmp.png", Bmp, "image/bmp", Png),
        route!("bmp.jpeg", Bmp, "image/bmp", Jpeg),
        route!("gif.png", Gif, "image/gif", Png),
        route!("tiff.png", Tiff, "image/tiff", Png),
        route!("tiff.jpeg", Tiff, "image/tiff", Jpeg),
        route!("ico.png", Ico, "image/vnd.microsoft.icon", Png),
        route!("svg.png", Svg, "image/svg+xml", Png),
        route!("svg.jpeg", Svg, "image/svg+xml", Jpeg),
        route!("svg.webp", Svg, "image/svg+xml", Webp),
        route!("svg.bmp", Svg, "image/svg+xml", Bmp),
        route!("svg.avif", Svg, "image/svg+xml", Avif),
        route!("png.gif", Png, "image/png", Gif),
        route!("png.tiff", Png, "image/png", Tiff),
        route!("png.ico", Png, "image/png", Ico),
    ]
}
