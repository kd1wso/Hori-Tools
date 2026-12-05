use std::fs;

use hori_engine::inspection::{inspect, ContentKind};
use hori_engine::*;
use tempfile::TempDir;

fn fixture(source: &[u8], converter: &str) -> (TempDir, ConversionRequest) {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("misleading.mp4");
    fs::write(&input, source).unwrap();
    let request = ConversionRequest {
        converter_id: converter.into(),
        input,
        output: directory.path().join("result"),
        limits: Limits::default(),
        options: ConversionOptions::default(),
    };
    (directory, request)
}

fn run(request: &ConversionRequest) -> Result<ConversionResult, EngineError> {
    ConversionEngine::new().convert(request, &CancellationToken::default(), |_| {})
}

fn assert_clean(directory: &TempDir) {
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
fn detection_uses_signatures_and_parsing() {
    for (bytes, expected) in [
        (&b"\x89PNG\r\n\x1a\n"[..], ContentKind::Png),
        (&b"%PDF-1.7"[..], ContentKind::Pdf),
        (&b"BM"[..], ContentKind::Bmp),
        (&b"II\x2a\x00"[..], ContentKind::Tiff),
        (&b"MM\x00\x2a"[..], ContentKind::Tiff),
        (&b"\x00\x00\x01\x00"[..], ContentKind::Ico),
        (&b"\x00\x00\x00\x18ftypavif"[..], ContentKind::Avif),
        (&b"\x00\x00\x00\x18ftypheic"[..], ContentKind::Heif),
        (
            &b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"[..],
            ContentKind::Svg,
        ),
        (&b"PK\x03\x04"[..], ContentKind::Zip),
        (&b"RIFF1234WAVE"[..], ContentKind::Wav),
        (&b"RIFF1234WEBP"[..], ContentKind::Webp),
        (&b"\x00\x00\x00\x18ftypmp42"[..], ContentKind::Mp4),
        (&b"{\"a\":[true,null]}"[..], ContentKind::Json),
        (&b"42"[..], ContentKind::Json),
        (&b"{broken"[..], ContentKind::Text),
        (&b"hello"[..], ContentKind::Text),
        (&b"\xff\x00"[..], ContentKind::Unknown),
        (&b"a\x00b"[..], ContentKind::Unknown),
        (&b""[..], ContentKind::Text),
    ] {
        assert_eq!(inspect(bytes), expected);
    }
    assert_eq!(inspect("\u{feff}{\"x\":1}".as_bytes()), ContentKind::Json);
}

#[test]
fn capabilities_are_real_and_schema_stays_compatible() {
    let info = engine_info();
    let ids: Vec<_> = info.capabilities.iter().map(|c| c.id.as_str()).collect();
    for required in [
        "text.html",
        "json.pretty",
        "json.minify",
        "png.jpeg",
        "svg.png",
    ] {
        assert!(ids.contains(&required));
    }
    let unique: std::collections::HashSet<_> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len());
    let json = serde_json::to_value(info).unwrap();
    assert_eq!(json["protocolVersion"], 1);
    assert!(json["engineVersion"].is_string());
    assert_eq!(json["capabilities"][0]["inputMime"], "text/plain");
    assert!(!modules::images::capabilities().is_empty());
    assert_eq!(modules::audio::capabilities().len(), 4);
    assert!(modules::video::capabilities().is_empty());
    assert!(modules::archives::capabilities().is_empty());
}

#[test]
fn html_escapes_markup_and_preserves_unicode() {
    let (_directory, request) = fixture("<script>&\"'\n??".as_bytes(), "text.html");
    let result = run(&request).unwrap();
    let output = fs::read_to_string(&request.output).unwrap();
    assert!(output.contains("&lt;script&gt;&amp;&quot;&#39;\n??"));
    assert!(!output.contains("<script>"));
    assert_eq!(result.output_bytes, output.len() as u64);
}

#[test]
fn json_pretty_minify_roundtrip_and_progress() {
    let (directory, request) = fixture(b"{\"b\":[1,true,null],\"a\":\"<&\"}", "json.pretty");
    let mut stages = Vec::new();
    ConversionEngine::new()
        .convert(&request, &CancellationToken::default(), |p| {
            stages.push(p.stage)
        })
        .unwrap();
    assert_eq!(stages.first(), Some(&ProgressStage::Reading));
    assert_eq!(stages.last(), Some(&ProgressStage::Complete));
    assert!(stages.contains(&ProgressStage::Converting));
    assert!(stages.contains(&ProgressStage::Committing));
    assert!(fs::read_to_string(&request.output).unwrap().contains('\n'));
    let second = ConversionRequest {
        converter_id: "json.minify".into(),
        input: request.output,
        output: directory.path().join("compact"),
        limits: Limits::default(),
        options: ConversionOptions::default(),
    };
    run(&second).unwrap();
    let original: serde_json::Value =
        serde_json::from_slice(&fs::read(request.input).unwrap()).unwrap();
    let compact = fs::read_to_string(second.output).unwrap();
    assert!(!compact.contains('\n'));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&compact).unwrap(),
        original
    );
}

#[test]
fn malformed_missing_and_unsupported_inputs() {
    let (directory, mut request) = fixture(b"{broken", "json.pretty");
    assert_eq!(run(&request).unwrap_err().code, ErrorCode::InvalidInput);
    assert_clean(&directory);
    request.converter_id = "video.fake".into();
    assert_eq!(
        run(&request).unwrap_err().code,
        ErrorCode::UnsupportedConversion
    );
    request.converter_id = "text.html".into();
    fs::write(&request.input, b"\x89PNG\r\n\x1a\n").unwrap();
    assert_eq!(
        run(&request).unwrap_err().code,
        ErrorCode::UnsupportedContent
    );
    request.input = directory.path().join("absent");
    assert_eq!(run(&request).unwrap_err().code, ErrorCode::InputMissing);
    request.input = directory.path().into();
    assert_eq!(run(&request).unwrap_err().code, ErrorCode::InvalidInput);
    assert_clean(&directory);
}

#[test]
fn destination_failures_preserve_existing_data() {
    let (directory, mut request) = fixture(b"hello", "text.html");
    fs::write(&request.output, b"keep").unwrap();
    assert_eq!(run(&request).unwrap_err().code, ErrorCode::OutputExists);
    assert_eq!(fs::read(&request.output).unwrap(), b"keep");
    request.output = directory.path().join("absent").join("result");
    assert_eq!(run(&request).unwrap_err().code, ErrorCode::MissingParent);
    request.output = request.input.clone();
    assert_eq!(run(&request).unwrap_err().code, ErrorCode::OutputExists);
    assert_eq!(fs::read(&request.input).unwrap(), b"hello");
}

#[test]
fn publication_race_never_overwrites() {
    let (directory, request) = fixture(b"hello", "text.html");
    let error = ConversionEngine::new()
        .convert(&request, &CancellationToken::default(), |p| {
            if p.stage == ProgressStage::Committing {
                fs::write(&request.output, b"winner").unwrap();
            }
        })
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::OutputExists);
    assert_eq!(fs::read(&request.output).unwrap(), b"winner");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
}

#[test]
fn cancellation_before_and_during_work_cleans_temporary_files() {
    for stage in [
        None,
        Some(ProgressStage::Reading),
        Some(ProgressStage::Validating),
        Some(ProgressStage::Committing),
    ] {
        let (directory, request) = fixture(b"hello", "text.html");
        let cancel = CancellationToken::default();
        if stage.is_none() {
            cancel.cancel();
        }
        let error = ConversionEngine::new()
            .convert(&request, &cancel, |p| {
                if Some(p.stage) == stage {
                    cancel.cancel();
                }
            })
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Cancelled);
        assert!(!request.output.exists());
        assert_clean(&directory);
    }
}

#[test]
fn input_output_and_hard_limits_are_enforced() {
    let (directory, mut request) = fixture(b"&&&&", "text.html");
    request.limits.input_bytes = 3;
    assert_eq!(run(&request).unwrap_err().code, ErrorCode::InputLimit);
    request.limits.input_bytes = 4;
    request.limits.output_bytes = 80;
    assert_eq!(run(&request).unwrap_err().code, ErrorCode::OutputLimit);
    assert_clean(&directory);
    request.limits.input_bytes = MAX_INPUT_BYTES + 1;
    assert_eq!(run(&request).unwrap_err().code, ErrorCode::InvalidRequest);
    request.limits = Limits::default();
    let success = run(&request).unwrap();
    request.output = directory.path().join("exact");
    request.limits.output_bytes = success.output_bytes;
    run(&request).unwrap();
}

#[test]
fn protocol_serialization_roundtrips() {
    let (_directory, request) = fixture(b"{}", "json.minify");
    let json = serde_json::to_string(&request).unwrap();
    let decoded: ConversionRequest = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded.converter_id, request.converter_id);
    let result = run(&decoded).unwrap();
    let serialized = serde_json::to_string(&result).unwrap();
    assert_eq!(
        serde_json::from_str::<ConversionResult>(&serialized).unwrap(),
        result
    );
    let error = run(&decoded).unwrap_err();
    let serialized = serde_json::to_string(&error).unwrap();
    assert_eq!(
        serde_json::from_str::<EngineError>(&serialized).unwrap(),
        error
    );
}

#[test]
fn json_rejects_nested_and_escaped_duplicate_keys() {
    for source in [r#"{"x":1,"x":2}"#, r#"{"outer":[{"x":1,"\u0078":2}]}"#] {
        for route in ["json.pretty", "json.minify"] {
            let (directory, request) = fixture(source.as_bytes(), route);
            assert_eq!(run(&request).unwrap_err().code, ErrorCode::InvalidInput);
            assert_clean(&directory);
        }
    }
}

#[test]
fn json_preserves_number_tokens_and_object_order() {
    let source = r#"{"z":1234567890123456789012345678901234567890,"a":0.123456789012345678901234567890,"e":1.2300E+999,"n":-0}"#;
    let (directory, request) = fixture(source.as_bytes(), "json.pretty");
    run(&request).unwrap();
    let second = ConversionRequest {
        converter_id: "json.minify".into(),
        input: request.output,
        output: directory.path().join("compact"),
        limits: Limits::default(),
        options: ConversionOptions::default(),
    };
    run(&second).unwrap();
    assert_eq!(fs::read_to_string(second.output).unwrap(), source);
}

#[test]
fn validation_detects_corrupted_temporary_output_and_cleans_up() {
    let (directory, request) = fixture(b"hello", "text.html");
    let mut corrupted = false;
    let error = ConversionEngine::new()
        .convert(&request, &CancellationToken::default(), |p| {
            if p.stage == ProgressStage::Validating && !corrupted {
                for entry in fs::read_dir(directory.path()).unwrap() {
                    let path = entry.unwrap().path();
                    if path != request.input {
                        fs::write(path, b"corrupt output").unwrap();
                        corrupted = true;
                    }
                }
            }
        })
        .unwrap_err();
    assert!(corrupted);
    assert_eq!(error.code, ErrorCode::InvalidOutput);
    assert!(!request.output.exists());
    assert_clean(&directory);
}

#[test]
fn validation_readback_respects_output_limit() {
    let (directory, mut request) = fixture(b"hello", "text.html");
    request.limits.output_bytes = 256;
    let mut changed = false;
    let error = ConversionEngine::new()
        .convert(&request, &CancellationToken::default(), |p| {
            if p.stage == ProgressStage::Validating && !changed {
                for entry in fs::read_dir(directory.path()).unwrap() {
                    let path = entry.unwrap().path();
                    if path != request.input {
                        fs::write(path, [b'x'; 257]).unwrap();
                        changed = true;
                    }
                }
            }
        })
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::OutputLimit);
    assert_clean(&directory);
}
