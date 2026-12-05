//! Detection uses bytes, never extensions. Recognition does not imply conversion.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ContentKind {
    Text,
    Json,
    Pdf,
    Png,
    Jpeg,
    Gif,
    Webp,
    Bmp,
    Tiff,
    Ico,
    Avif,
    Heif,
    Svg,
    Wav,
    Aiff,
    Flac,
    Mp3,
    Mp4,
    Zip,
    Gzip,
    SevenZip,
    Unknown,
}

pub fn inspect(bytes: &[u8]) -> ContentKind {
    use ContentKind::*;
    for (signature, kind) in [
        (&b"%PDF-"[..], Pdf),
        (&b"\x89PNG\r\n\x1a\n"[..], Png),
        (&b"\xff\xd8\xff"[..], Jpeg),
        (&b"GIF87a"[..], Gif),
        (&b"GIF89a"[..], Gif),
        (&b"BM"[..], Bmp),
        (&b"II\x2a\x00"[..], Tiff),
        (&b"MM\x00\x2a"[..], Tiff),
        (&b"\x00\x00\x01\x00"[..], Ico),
        (&b"fLaC"[..], Flac),
        (&b"ID3"[..], Mp3),
        (&b"PK\x03\x04"[..], Zip),
        (&b"PK\x05\x06"[..], Zip),
        (&b"PK\x07\x08"[..], Zip),
        (&b"\x1f\x8b"[..], Gzip),
        (&b"7z\xbc\xaf\x27\x1c"[..], SevenZip),
    ] {
        if bytes.starts_with(signature) {
            return kind;
        }
    }
    if bytes.starts_with(b"FORM") && bytes.get(8..12) == Some(b"AIFF") {
        return Aiff;
    }
    if bytes.starts_with(b"RIFF") {
        match bytes.get(8..12) {
            Some(b"WEBP") => return Webp,
            Some(b"WAVE") => return Wav,
            _ => {}
        }
    }
    if bytes.get(4..8) == Some(b"ftyp") {
        // Distinguish still-image ISO BMFF brands before generic video.
        match bytes.get(8..12) {
            Some(b"avif" | b"avis") => return Avif,
            Some(b"heic" | b"heix" | b"hevc" | b"hevx" | b"mif1" | b"msf1") => return Heif,
            _ => return Mp4,
        }
    }
    let Some(text) = text(bytes) else {
        return Unknown;
    };
    let trimmed = text.trim_start();
    if trimmed.starts_with("<svg") || (trimmed.starts_with("<?xml") && trimmed.contains("<svg")) {
        return Svg;
    }
    if serde_json::from_str::<serde_json::Value>(text).is_ok() {
        Json
    } else {
        Text
    }
}

pub(crate) fn text(bytes: &[u8]) -> Option<&str> {
    let value = std::str::from_utf8(bytes).ok()?.strip_prefix('\u{feff}');
    let value = value.unwrap_or(std::str::from_utf8(bytes).ok()?);
    if value
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        None
    } else {
        Some(value)
    }
}
