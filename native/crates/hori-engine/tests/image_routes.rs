use std::fs;
use std::io::Cursor;

use hori_engine::modules::images::{self, ImageFormat, ImageOptions};
use hori_engine::*;

fn png() -> Vec<u8> {
    let pixels = image::RgbaImage::from_fn(12, 8, |x, y| {
        image::Rgba([(x * 20) as u8, (y * 30) as u8, 64, 128])
    });
    let mut bytes = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(pixels)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

#[test]
fn every_advertised_image_route_runs_through_safe_file_engine() {
    let source = png();
    for route in engine_info()
        .capabilities
        .into_iter()
        .filter(|c| c.input_mime.starts_with("image/"))
    {
        let bytes = match route.input_mime.as_str() {
            "image/png" => source.clone(),
            "image/jpeg" => images::convert(&source, ImageFormat::Jpeg, &ImageOptions::default()).unwrap().bytes,
            "image/webp" => images::convert(&source, ImageFormat::Webp, &ImageOptions::default()).unwrap().bytes,
            "image/bmp" => images::convert(&source, ImageFormat::Bmp, &ImageOptions::default()).unwrap().bytes,
            "image/gif" => images::convert(&source, ImageFormat::Gif, &ImageOptions::default()).unwrap().bytes,
            "image/tiff" => images::convert(&source, ImageFormat::Tiff, &ImageOptions::default()).unwrap().bytes,
            "image/vnd.microsoft.icon" => images::convert(&source, ImageFormat::Ico, &ImageOptions::default()).unwrap().bytes,
            "image/svg+xml" => br##"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="8"><rect width="12" height="8" fill="#ff0000"/></svg>"##.to_vec(),
            other => panic!("No actual fixture for {other}"),
        };
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("misleading.txt");
        let output = dir.path().join("result");
        fs::write(&input, bytes).unwrap();
        let request = ConversionRequest {
            converter_id: route.id.clone(),
            input,
            output: output.clone(),
            limits: Limits::default(),
            options: ConversionOptions::default(),
        };
        let result = ConversionEngine::new()
            .convert(&request, &CancellationToken::default(), |_| {})
            .unwrap_or_else(|error| panic!("{}: {error}", route.id));
        assert!(!result.warnings.is_empty());
        let actual = fs::read(&output).unwrap();
        if route.output_mime == "image/avif" {
            assert_eq!(&actual[4..8], b"ftyp");
        } else {
            let metadata = images::inspect(&actual, &Default::default()).unwrap();
            assert_eq!((metadata.width, metadata.height), (12, 8));
        }
        let second = ConversionEngine::new()
            .convert(&request, &CancellationToken::default(), |_| {})
            .unwrap_err();
        assert_eq!(second.code, ErrorCode::OutputExists);
        assert_eq!(fs::read(output).unwrap(), actual);
    }
}

#[test]
fn configured_output_is_validated_and_invalid_settings_publish_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input");
    fs::write(&input, png()).unwrap();
    let mut request = ConversionRequest {
        converter_id: "png.jpeg".into(),
        input,
        output: dir.path().join("result"),
        limits: Limits::default(),
        options: ConversionOptions {
            image: Some(ImageOptions {
                width: Some(6),
                rotation: 90,
                ..Default::default()
            }),
            document: None,
        },
    };
    let result = ConversionEngine::new()
        .convert(&request, &CancellationToken::default(), |_| {})
        .unwrap();
    assert!(!result.warnings.is_empty());
    let metadata =
        images::inspect(&fs::read(&request.output).unwrap(), &Default::default()).unwrap();
    assert_eq!((metadata.width, metadata.height), (4, 6));
    request.output = dir.path().join("invalid");
    request.options.image.as_mut().unwrap().quality = 0;
    let error = ConversionEngine::new()
        .convert(&request, &CancellationToken::default(), |_| {})
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidRequest);
    assert!(!request.output.exists());
}

#[test]
fn output_budget_and_wrong_family_options_leave_no_files() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input");
    fs::write(&input, png()).unwrap();
    let mut request = ConversionRequest {
        converter_id: "png.jpeg".into(),
        input,
        output: dir.path().join("result"),
        limits: Limits {
            output_bytes: 8,
            ..Default::default()
        },
        options: ConversionOptions::default(),
    };
    let error = ConversionEngine::new()
        .convert(&request, &CancellationToken::default(), |_| {})
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::OutputLimit);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    request.limits = Limits::default();
    request.options.document = Some(Default::default());
    let error = ConversionEngine::new()
        .convert(&request, &CancellationToken::default(), |_| {})
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidRequest);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}
