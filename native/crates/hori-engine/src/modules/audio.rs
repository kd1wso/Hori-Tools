//! Portable Stage 6 foundation: strict 16-bit integer PCM WAV and classic AIFF.
use std::io::Write;

use super::Converter;
use crate::inspection::ContentKind;
use crate::{CancellationToken, Capability, EngineError, ErrorCode};

const MAX_CHUNKS: usize = 4096;
const MAX_FRAMES: u32 = 16_000_000;

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioInfo {
    pub container: &'static str,
    pub codec: &'static str,
    pub sample_rate: u32,
    pub channels: u16,
    pub bits_per_sample: u16,
    pub frames: u32,
    pub duration_seconds: f64,
    pub pcm_bitrate: u32,
    pub wav_output_bytes: u64,
    pub aiff_output_bytes: u64,
    pub metadata_preserved: bool,
}

struct Stream<'a> {
    info: AudioInfo,
    samples: &'a [u8],
}

fn invalid(message: &str) -> EngineError {
    EngineError::new(ErrorCode::InvalidInput, message)
}

fn u16_at(bytes: &[u8], offset: usize, be: bool) -> u16 {
    let pair = [bytes[offset], bytes[offset + 1]];
    if be {
        u16::from_be_bytes(pair)
    } else {
        u16::from_le_bytes(pair)
    }
}

fn u32_at(bytes: &[u8], offset: usize, be: bool) -> u32 {
    let word = [
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ];
    if be {
        u32::from_be_bytes(word)
    } else {
        u32::from_le_bytes(word)
    }
}

fn rate80(rate: u32) -> [u8; 10] {
    let exponent = 31 - rate.leading_zeros();
    let mut result = [0; 10];
    result[..2].copy_from_slice(&(16383 + exponent as u16).to_be_bytes());
    result[2..].copy_from_slice(&((rate as u64) << (63 - exponent)).to_be_bytes());
    result
}

fn parse_rate(bytes: &[u8]) -> Result<u32, EngineError> {
    let exponent = u16_at(bytes, 0, true);
    if !(16383..=16400).contains(&exponent) {
        return Err(invalid(
            "AIFF sample rate must be an integer between 1 and 192000 Hz",
        ));
    }
    let mantissa = u64::from_be_bytes(bytes[2..10].try_into().unwrap());
    let rate = (mantissa >> (63 - (exponent - 16383))) as u32;
    if rate == 0 || rate > 192000 || rate80(rate) != bytes {
        return Err(invalid(
            "Unsupported fractional or noncanonical AIFF sample rate",
        ));
    }
    Ok(rate)
}

fn parse<'a>(bytes: &'a [u8], cancel: &CancellationToken) -> Result<Stream<'a>, EngineError> {
    cancel.check()?;
    if bytes.len() as u64 > crate::MAX_INPUT_BYTES {
        return Err(EngineError::new(
            ErrorCode::InputLimit,
            "Audio input exceeds 64 MiB",
        ));
    }
    if bytes.len() < 12 {
        return Err(invalid("Truncated audio header"));
    }
    let be = match (&bytes[..4], &bytes[8..12]) {
        (b"RIFF", b"WAVE") => false,
        (b"FORM", b"AIFF") => true,
        _ => {
            return Err(EngineError::new(
                ErrorCode::UnsupportedContent,
                "Only PCM WAV and classic AIFF are supported",
            ))
        }
    };
    if u32_at(bytes, 4, be) as u64 + 8 != bytes.len() as u64 {
        return Err(invalid("Container length mismatch"));
    }
    let mut format = None;
    let mut samples = None;
    let mut declared_frames = None;
    let mut pos = 12usize;
    let mut count = 0;
    while pos < bytes.len() {
        cancel.check()?;
        count += 1;
        if count > MAX_CHUNKS {
            return Err(EngineError::new(
                ErrorCode::InputLimit,
                "Too many audio chunks (maximum 4096)",
            ));
        }
        if bytes.len() - pos < 8 {
            return Err(invalid("Truncated chunk header"));
        }
        let id = &bytes[pos..pos + 4];
        let size = u32_at(bytes, pos + 4, be) as usize;
        pos += 8;
        let end = pos
            .checked_add(size)
            .ok_or_else(|| invalid("Chunk length overflow"))?;
        let data = bytes
            .get(pos..end)
            .ok_or_else(|| invalid("Truncated chunk payload"))?;
        if (!be && id == b"fmt ") || (be && id == b"COMM") {
            if format.is_some() {
                return Err(invalid("Duplicate format chunk"));
            }
            let (channels, rate, bits) = if be {
                if size != 18 {
                    return Err(invalid("AIFF COMM must have 18 bytes"));
                }
                declared_frames = Some(u32_at(data, 2, true));
                (
                    u16_at(data, 0, true),
                    parse_rate(&data[8..18])?,
                    u16_at(data, 6, true),
                )
            } else {
                if size != 16 && !(size == 18 && data[16..18] == [0, 0]) {
                    return Err(invalid("Only basic PCM WAV fmt chunks are supported"));
                }
                if u16_at(data, 0, false) != 1 {
                    return Err(invalid("Only integer PCM WAV is supported (no float, compressed or extensible WAV)"));
                }
                let channels = u16_at(data, 2, false);
                let rate = u32_at(data, 4, false);
                if u16_at(data, 12, false) as u64 != channels as u64 * 2
                    || u32_at(data, 8, false) as u64 != rate as u64 * channels as u64 * 2
                {
                    return Err(invalid("Inconsistent WAV block alignment or byte rate"));
                }
                (channels, rate, u16_at(data, 14, false))
            };
            if !(1..=2).contains(&channels) || bits != 16 || !(1..=192000).contains(&rate) {
                return Err(invalid(
                    "Supported audio: mono/stereo PCM16, integer sample rate 1..192000 Hz",
                ));
            }
            format = Some((channels, rate));
        } else if (!be && id == b"data") || (be && id == b"SSND") {
            if samples.is_some() {
                return Err(invalid("Duplicate sample chunk"));
            }
            samples = Some(if be {
                if size < 8 || u32_at(data, 0, true) != 0 || u32_at(data, 4, true) != 0 {
                    return Err(invalid("AIFF SSND requires zero offset and block size"));
                }
                &data[8..]
            } else {
                data
            });
        }
        pos = end
            .checked_add(size & 1)
            .ok_or_else(|| invalid("Chunk padding overflow"))?;
        if pos > bytes.len() {
            return Err(invalid("Missing odd chunk padding"));
        }
    }
    let (channels, rate) = format.ok_or_else(|| invalid("Missing format chunk"))?;
    let samples = samples.ok_or_else(|| invalid("Missing sample chunk"))?;
    if samples.len() % (channels as usize * 2) != 0 {
        return Err(invalid("Incomplete PCM frame"));
    }
    let frames = (samples.len() / (channels as usize * 2)) as u32;
    if frames > MAX_FRAMES {
        return Err(EngineError::new(
            ErrorCode::InputLimit,
            "Audio exceeds 16000000 frames",
        ));
    }
    if declared_frames.is_some_and(|declared| declared != frames) {
        return Err(invalid("AIFF frame count does not match sample payload"));
    }
    Ok(Stream {
        info: AudioInfo {
            container: if be { "aiff" } else { "wav" },
            codec: "pcm_s16",
            sample_rate: rate,
            channels,
            bits_per_sample: 16,
            frames,
            duration_seconds: frames as f64 / rate as f64,
            pcm_bitrate: rate * channels as u32 * 16,
            wav_output_bytes: samples.len() as u64 + 44,
            aiff_output_bytes: samples.len() as u64 + 54,
            metadata_preserved: false,
        },
        samples,
    })
}

/// Inspect validated stream properties without decoding or copying PCM samples.
pub fn inspect_audio(bytes: &[u8], cancel: &CancellationToken) -> Result<AudioInfo, EngineError> {
    Ok(parse(bytes, cancel)?.info)
}

pub(crate) fn run(
    id: &str,
    bytes: &[u8],
    output: &mut dyn Write,
    cancel: &CancellationToken,
) -> Result<Vec<String>, EngineError> {
    let stream = parse(bytes, cancel)?;
    if id.ends_with("-inspect") {
        let json =
            serde_json::to_vec_pretty(&stream.info).map_err(|error| invalid(&error.to_string()))?;
        output.write_all(&json)?;
        return Ok(Vec::new());
    }
    let aiff = id == "wav-to-aiff";
    let len = stream.samples.len() as u32;
    let channels = stream.info.channels;
    let rate = stream.info.sample_rate;
    if aiff {
        output.write_all(b"FORM")?;
        output.write_all(&(len + 46).to_be_bytes())?;
        output.write_all(b"AIFFCOMM\0\0\0\x12")?;
        output.write_all(&channels.to_be_bytes())?;
        output.write_all(&stream.info.frames.to_be_bytes())?;
        output.write_all(&16u16.to_be_bytes())?;
        output.write_all(&rate80(rate))?;
        output.write_all(b"SSND")?;
        output.write_all(&(len + 8).to_be_bytes())?;
        output.write_all(&[0; 8])?;
    } else {
        output.write_all(b"RIFF")?;
        output.write_all(&(len + 36).to_le_bytes())?;
        output.write_all(b"WAVEfmt \x10\0\0\0\x01\0")?;
        output.write_all(&channels.to_le_bytes())?;
        output.write_all(&rate.to_le_bytes())?;
        output.write_all(&(rate * channels as u32 * 2).to_le_bytes())?;
        output.write_all(&(channels * 2).to_le_bytes())?;
        output.write_all(&16u16.to_le_bytes())?;
        output.write_all(b"data")?;
        output.write_all(&len.to_le_bytes())?;
    }
    let mut buffer = [0; 8192];
    for chunk in stream.samples.chunks(buffer.len()) {
        cancel.check()?;
        for (input, out) in chunk.chunks_exact(2).zip(buffer.chunks_exact_mut(2)) {
            out[0] = input[1];
            out[1] = input[0];
        }
        output.write_all(&buffer[..chunk.len()])?;
    }
    Ok(vec!["Only PCM samples, sample rate and channel count are preserved; tags, artwork, cues and all ancillary chunks are discarded. No resampling, normalization or lossy compression is applied.".into()])
}

fn unused(_: &[u8], _: &mut dyn Write, _: &CancellationToken) -> Result<(), EngineError> {
    Err(EngineError::new(
        ErrorCode::InvalidRequest,
        "Use audio route dispatch",
    ))
}

pub(crate) fn converters() -> Vec<Converter> {
    vec![
        Converter {
            id: "wav-to-aiff",
            input_mime: "audio/wav",
            output_mime: "audio/aiff",
            accepts: |kind| kind == ContentKind::Wav,
            run: unused,
        },
        Converter {
            id: "aiff-to-wav",
            input_mime: "audio/aiff",
            output_mime: "audio/wav",
            accepts: |kind| kind == ContentKind::Aiff,
            run: unused,
        },
        Converter {
            id: "wav-inspect",
            input_mime: "audio/wav",
            output_mime: "application/json",
            accepts: |kind| kind == ContentKind::Wav,
            run: unused,
        },
        Converter {
            id: "aiff-inspect",
            input_mime: "audio/aiff",
            output_mime: "application/json",
            accepts: |kind| kind == ContentKind::Aiff,
            run: unused,
        },
    ]
}

pub fn capabilities() -> Vec<Capability> {
    converters().iter().map(Converter::capability).collect()
}
