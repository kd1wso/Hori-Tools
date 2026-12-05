# Stage 6 audio foundation (partial)

The portable Rust engine exposes four executable routes: `wav-to-aiff`, `aiff-to-wav`, `wav-inspect`, and `aiff-inspect`. The existing Kotlin/JNI capabilities and conversion API discover and execute these routes without additional native dependencies. Inspection produces JSON, not an audio file. This is an initial subset, not complete Stage 6.

## Supported streams and fidelity

Only signed 16-bit integer PCM, one or two interleaved channels, and integer sample rates from 1 to 192000 Hz are supported. WAV must use RIFF/WAVE and basic format code 1 (16-byte fmt, or 18-byte fmt with zero extension size). AIFF must be classic FORM/AIFF with an 18-byte COMM and SSND with zero offset/block size. AIFF-C, RF64, RIFX, WAV extensible, float, other bit depths, compressed streams and multichannel audio are rejected. File extensions are never trusted.

Conversion changes the container and sample byte order while preserving every sample bit, sample rate, frame count and channel layout. It does not resample, remix, normalize or encode lossy audio. The conversion result always warns that tags (including ID3), artwork, cues and every ancillary chunk are discarded. Callers must display result warnings. Inspection reports validated container/codec, sample rate, channels, depth, frames, duration (frames/rate), PCM bitrate and exact canonical WAV/AIFF output sizes. `metadataPreserved: false` describes conversion fidelity; inspection does not extract tags.

## Resource and validation contract

Input and output default to the engine's 64 MiB hard caps; callers may lower request IO limits. Audio parsing additionally caps chunk count at 4096 and frames at 16000000. Container/chunk lengths, padding, duplicate critical chunks, frame alignment, WAV byte rate/block alignment and AIFF declared frame counts are checked before conversion. PCM is borrowed from the bounded input buffer; conversion uses an 8 KiB endian-swap buffer and allocates no decoded sample array. Inspection shares the same strict parser and hard input cap. Unknown chunks are skipped, not recursively parsed or allocated. Empty streams are valid if their required chunks are present.

Cancellation is checked at each chunk and each output buffer; existing engine reading/validation/publication checks remain active. Progress uses the existing stage-level API; sample/time progress is not implemented. Output is written through the bounded writer, read back and deterministically validated, then atomically published without overwriting. Validation repeats conversion and temporarily holds both input and output; limits are not a process RSS ceiling.

## Deferred Stage 6 features

MP3, FLAC, AAC, M4A, OGG, Opus, WMA and ALAC conversion is unavailable in this backend. There is no bitrate selection, sample-rate conversion, mono/stereo remixing, quality preset, normalization, tag preservation or batch scheduler. No audio configuration screen is provided yet. No FFmpeg binaries or codec licensing claims are introduced by this slice. A shared Android audio/video backend requires separately validated codec packaging, licensing, cancellation, allocation limits and stream integrity checks.

Tests generate real binary PCM WAV fixtures with signed extrema and stereo samples, exercise both conversion directions and inspection through the engine, and cover malformed chunks, length/rate/frame mismatch, unsupported encodings, caps, cancellation, metadata warnings, output limits and destination safety. Builds/tests run only in GitHub Actions.