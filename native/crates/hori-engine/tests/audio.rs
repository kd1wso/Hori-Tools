use hori_engine::modules::audio::{capabilities, inspect_audio};
use hori_engine::{CancellationToken, ConversionEngine, ConversionRequest, ErrorCode};

fn wav(channels: u16, rate: u32, samples: &[i16]) -> Vec<u8> {
    let len = samples.len() as u32 * 2;
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((len + 36).to_le_bytes());
    bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0");
    bytes.extend(channels.to_le_bytes());
    bytes.extend(rate.to_le_bytes());
    bytes.extend((rate * channels as u32 * 2).to_le_bytes());
    bytes.extend((channels * 2).to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(len.to_le_bytes());
    for sample in samples {
        bytes.extend(sample.to_le_bytes());
    }
    bytes
}

fn request(id: &str, input: &std::path::Path, output: &std::path::Path) -> ConversionRequest {
    serde_json::from_value(serde_json::json!({"converterId": id, "input": input, "output": output}))
        .unwrap()
}

#[test]
fn both_containers_preserve_samples_and_inspect_duration() {
    for channels in [1, 2] {
        for rate in [1, 8000, 44100, 48000, 192000] {
            let dir = tempfile::tempdir().unwrap();
            let source = dir.path().join("misleading.mp3");
            let aiff = dir.path().join("output.aiff");
            let restored = dir.path().join("restored.wav");
            let report = dir.path().join("info.json");
            let original = wav(channels, rate, &[i16::MIN, -1, 0, 1, 12345, i16::MAX]);
            std::fs::write(&source, &original).unwrap();
            let engine = ConversionEngine::new();
            let token = CancellationToken::default();
            let result = engine
                .convert(&request("wav-to-aiff", &source, &aiff), &token, |_| {})
                .unwrap();
            assert!(result.warnings[0].contains("discarded"));
            let encoded = std::fs::read(&aiff).unwrap();
            assert_eq!(&encoded[..4], b"FORM");
            assert_eq!(&encoded[54..58], &[0x80, 0, 0xff, 0xff]);
            let info = inspect_audio(&encoded, &token).unwrap();
            assert_eq!(info.channels, channels);
            assert_eq!(info.sample_rate, rate);
            assert_eq!(info.frames, 6 / channels as u32);
            assert_eq!(info.duration_seconds, info.frames as f64 / rate as f64);
            assert_eq!(info.aiff_output_bytes, encoded.len() as u64);
            assert_eq!(info.wav_output_bytes, original.len() as u64);
            for (id, input) in [("wav-inspect", &source), ("aiff-inspect", &aiff)] {
                engine
                    .convert(&request(id, input, &report), &token, |_| {})
                    .unwrap();
                let json: serde_json::Value =
                    serde_json::from_slice(&std::fs::read(&report).unwrap()).unwrap();
                assert_eq!(json["bitsPerSample"], 16);
                assert_eq!(json["metadataPreserved"], false);
                std::fs::remove_file(&report).unwrap();
            }
            engine
                .convert(&request("aiff-to-wav", &aiff, &restored), &token, |_| {})
                .unwrap();
            assert_eq!(std::fs::read(restored).unwrap(), original);
            let mut bad_frames = encoded.clone();
            bad_frames[25] ^= 1;
            assert!(inspect_audio(&bad_frames, &token).is_err());
            let mut fractional = encoded.clone();
            fractional[37] = 1;
            assert!(inspect_audio(&fractional, &token).is_err());
        }
    }
    assert_eq!(capabilities().len(), 4);
    assert!(capabilities().iter().all(|route| !route.id.contains("mp3")));
}

#[test]
fn rejects_malformed_headers_and_unsupported_codecs_without_panics() {
    let token = CancellationToken::default();
    let valid = wav(1, 44100, &[0, 1]);
    for end in 0..valid.len() {
        assert!(inspect_audio(&valid[..end], &token).is_err());
    }
    for (offset, value) in [
        (4, 0xff),
        (16, 0xff),
        (20, 3),
        (22, 3),
        (28, 0),
        (32, 1),
        (34, 24),
        (40, 3),
    ] {
        let mut bad = valid.clone();
        bad[offset] = value;
        assert!(inspect_audio(&bad, &token).is_err(), "offset {offset}");
    }
    for rate in [0, 192001] {
        assert!(inspect_audio(&wav(1, rate, &[]), &token).is_err());
    }
    assert!(inspect_audio(&wav(2, 44100, &[1]), &token).is_err());
    assert_eq!(
        inspect_audio(&wav(1, 44100, &[]), &token).unwrap().frames,
        0
    );
    // Every single-byte mutation is safe to inspect, even if a valid different stream.
    for pos in 0..valid.len() {
        let mut mutated = valid.clone();
        mutated[pos] ^= 0xff;
        let _ = inspect_audio(&mutated, &token);
    }
}

#[test]
fn chunk_limits_padding_duplicates_and_metadata() {
    let token = CancellationToken::default();
    let mut valid = wav(1, 8000, &[42]);
    valid.extend(b"ID3 \x03\0\0\0abc\0");
    let size = valid.len() as u32 - 8;
    valid[4..8].copy_from_slice(&size.to_le_bytes());
    assert_eq!(inspect_audio(&valid, &token).unwrap().frames, 1);
    let mut duplicate = valid.clone();
    duplicate.extend(b"data\0\0\0\0");
    let size = duplicate.len() as u32 - 8;
    duplicate[4..8].copy_from_slice(&size.to_le_bytes());
    assert!(inspect_audio(&duplicate, &token).is_err());
    valid.pop();
    let size = valid.len() as u32 - 8;
    valid[4..8].copy_from_slice(&size.to_le_bytes());
    assert!(inspect_audio(&valid, &token).is_err());
    let mut many = wav(1, 8000, &[]);
    for _ in 0..4096 {
        many.extend(b"JUNK\0\0\0\0");
    }
    let size = many.len() as u32 - 8;
    many[4..8].copy_from_slice(&size.to_le_bytes());
    assert_eq!(
        inspect_audio(&many, &token).unwrap_err().code,
        ErrorCode::InputLimit
    );
}

#[test]
fn limits_cancellation_and_publication_safety() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input");
    let output = dir.path().join("output");
    std::fs::write(&input, wav(1, 8000, &[0; 8192])).unwrap();
    let engine = ConversionEngine::new();
    let mut req = request("wav-to-aiff", &input, &output);
    req.limits.output_bytes = 55;
    assert_eq!(
        engine
            .convert(&req, &CancellationToken::default(), |_| {})
            .unwrap_err()
            .code,
        ErrorCode::OutputLimit
    );
    assert!(!output.exists());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    req.limits.input_bytes = 10;
    assert_eq!(
        engine
            .convert(&req, &CancellationToken::default(), |_| {})
            .unwrap_err()
            .code,
        ErrorCode::InputLimit
    );
    req.limits = Default::default();
    let during = CancellationToken::default();
    let cancelled = engine
        .convert(&req, &during, |progress| {
            if progress.stage == hori_engine::ProgressStage::Converting {
                during.cancel();
            }
        })
        .unwrap_err();
    assert_eq!(cancelled.code, ErrorCode::Cancelled);
    assert!(!output.exists());
    let token = CancellationToken::default();
    token.cancel();
    assert_eq!(
        engine.convert(&req, &token, |_| {}).unwrap_err().code,
        ErrorCode::Cancelled
    );
    assert_eq!(
        inspect_audio(&[], &token).unwrap_err().code,
        ErrorCode::Cancelled
    );
    std::fs::write(&output, b"keep").unwrap();
    assert_eq!(
        engine
            .convert(&req, &CancellationToken::default(), |_| {})
            .unwrap_err()
            .code,
        ErrorCode::OutputExists
    );
    assert_eq!(std::fs::read(&output).unwrap(), b"keep");
}

#[test]
fn independent_aiff_fixture_and_sound_chunk_constraints() {
    // Hand-authored classic AIFF: mono, two frames, 44100 Hz, samples -32768/32767.
    // 80-bit rate = 0x400e ac44000000000000, independent of production encoder.
    let fixture = b"FORM\x00\x00\x00\x32AIFFCOMM\x00\x00\x00\x12\x00\x01\x00\x00\x00\x02\x00\x10\x40\x0e\xac\x44\x00\x00\x00\x00\x00\x00SSND\x00\x00\x00\x0c\x00\x00\x00\x00\x00\x00\x00\x00\x80\x00\x7f\xff";
    let token = CancellationToken::default();
    let info = inspect_audio(fixture, &token).unwrap();
    assert_eq!(info.sample_rate, 44100);
    assert_eq!(info.frames, 2);
    assert_eq!(info.channels, 1);
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("independent.aiff");
    let output = dir.path().join("decoded.wav");
    std::fs::write(&input, fixture).unwrap();
    ConversionEngine::new()
        .convert(&request("aiff-to-wav", &input, &output), &token, |_| {})
        .unwrap();
    assert_eq!(
        std::fs::read(output).unwrap(),
        wav(1, 44100, &[i16::MIN, i16::MAX])
    );
    for offset in [49, 53] {
        let mut invalid = fixture.to_vec();
        invalid[offset] = 1;
        assert!(inspect_audio(&invalid, &token).is_err());
    }
}
