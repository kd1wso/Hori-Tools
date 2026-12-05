use hori_engine::modules::images::*;
use image::{DynamicImage, Rgba, RgbaImage};
use std::io::Cursor;
fn png() -> Vec<u8> {
    let img = RgbaImage::from_fn(16, 8, |x, y| {
        Rgba([
            (x * 16) as u8,
            (y * 32) as u8,
            70,
            if x < 8 { 128 } else { 255 },
        ])
    });
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(img)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}
#[test]
fn conversion_matrix_and_transparency() {
    let source = png();
    let o = ImageOptions::default();
    for f in [
        ImageFormat::Png,
        ImageFormat::Jpeg,
        ImageFormat::Webp,
        ImageFormat::Bmp,
        ImageFormat::Gif,
        ImageFormat::Tiff,
        ImageFormat::Ico,
    ] {
        let encoded = convert(&source, f, &o).unwrap();
        let metadata = inspect(&encoded.bytes, &o.limits).unwrap();
        assert_eq!(metadata.format, f);
        assert_eq!((metadata.width, metadata.height), (16, 8));
        let back = convert(&encoded.bytes, ImageFormat::Png, &o).unwrap();
        let decoded = image::load_from_memory(&back.bytes).unwrap().to_rgba8();
        if matches!(
            f,
            ImageFormat::Png | ImageFormat::Webp | ImageFormat::Tiff | ImageFormat::Ico
        ) {
            assert_eq!(decoded.get_pixel(0, 0)[3], 128);
        }
    }
}
#[test]
fn resolution_rotation_and_limits() {
    let source = png();
    let o = ImageOptions {
        width: Some(8),
        rotation: 90,
        ..Default::default()
    };
    let result = convert(&source, ImageFormat::Png, &o).unwrap();
    assert_eq!((result.metadata.width, result.metadata.height), (4, 8));
    let mut o = ImageOptions::default();
    o.limits.max_pixels = 1;
    assert!(matches!(
        convert(&source, ImageFormat::Png, &o),
        Err(ImageError::ResourceLimit(_))
    ));
    o = ImageOptions::default();
    o.quality = 0;
    assert!(matches!(
        convert(&source, ImageFormat::Png, &o),
        Err(ImageError::InvalidOptions(_))
    ));
    o = ImageOptions::default();
    o.limits.max_output_bytes = 8;
    assert!(convert(&source, ImageFormat::Png, &o).is_err());
    assert!(convert(b"not an image", ImageFormat::Png, &ImageOptions::default()).is_err());
}
#[test]
fn jpeg_quality_and_background() {
    let source = png();
    let low = ImageOptions {
        quality: 10,
        background: [255, 255, 255],
        ..Default::default()
    };
    let high = ImageOptions {
        quality: 95,
        ..Default::default()
    };
    let a = convert(&source, ImageFormat::Jpeg, &low).unwrap();
    let b = convert(&source, ImageFormat::Jpeg, &high).unwrap();
    assert_ne!(a.bytes, b.bytes);
    let decoded = image::load_from_memory(&b.bytes).unwrap().to_rgb8();
    assert!(decoded.get_pixel(0, 0)[0] > 90);
}
#[test]
fn svg_and_avif_and_unavailable_codecs() {
    let svg=br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="3"><rect width="4" height="3" fill="red" fill-opacity="0.5"/></svg>"#;
    let out = convert(svg, ImageFormat::Png, &ImageOptions::default()).unwrap();
    let pixel = *image::load_from_memory(&out.bytes)
        .unwrap()
        .to_rgba8()
        .get_pixel(0, 0);
    assert_eq!(pixel[0], 255);
    assert!((127..=128).contains(&pixel[3]));
    let avif = convert(&png(), ImageFormat::Avif, &ImageOptions::default()).unwrap();
    assert_eq!(&avif.bytes[4..8], b"ftyp");
    assert!(matches!(
        inspect(&avif.bytes, &ImageLimits::default()),
        Err(ImageError::UnsupportedCodec(ImageFormat::Avif))
    ));
    assert!(matches!(
        convert(&png(), ImageFormat::Heif, &ImageOptions::default()),
        Err(ImageError::UnsupportedCodec(ImageFormat::Heif))
    ));
    assert!(convert(
        br#"<svg xmlns="http://www.w3.org/2000/svg"><image href="file:///etc/passwd"/></svg>"#,
        ImageFormat::Png,
        &ImageOptions::default()
    )
    .is_err());
}
#[test]
fn batch_partial_failure_and_cancellation() {
    let p = png();
    let mut results = Vec::new();
    convert_batch(
        &[&p, b"bad", &p],
        ImageFormat::Png,
        &ImageOptions::default(),
        || false,
        |i, r| results.push((i, r.is_ok())),
    )
    .unwrap();
    assert_eq!(results, vec![(0, true), (1, false), (2, true)]);
    assert_eq!(
        convert_batch(
            &[&p],
            ImageFormat::Png,
            &ImageOptions::default(),
            || true,
            |_, _| panic!()
        ),
        Err(ImageError::Cancelled)
    );
}
#[test]
fn gif_frames_and_budget() {
    let mut bytes = Vec::new();
    {
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
        for _ in 0..3 {
            encoder
                .encode_frame(image::Frame::from_parts(
                    RgbaImage::from_pixel(2, 2, Rgba([255, 0, 0, 255])),
                    0,
                    0,
                    image::Delay::from_numer_denom_ms(100, 1),
                ))
                .unwrap();
        }
    }
    let mut frames = Vec::new();
    assert_eq!(
        extract_gif_frames(
            &bytes,
            &ImageOptions::default(),
            || false,
            |f| frames.push(f)
        )
        .unwrap(),
        3
    );
    assert_eq!(
        frames[0].delay_numerator_ms / frames[0].delay_denominator,
        100
    );
    let mut options = ImageOptions::default();
    options.limits.max_frames = 1;
    assert!(matches!(
        extract_gif_frames(&bytes, &options, || false, |_| {}),
        Err(ImageError::ResourceLimit(_))
    ));
}

#[test]
fn exif_orientation_normalized_and_metadata_stripped() {
    let jpeg = convert(&png(), ImageFormat::Jpeg, &ImageOptions::default())
        .unwrap()
        .bytes;
    // JPEG APP1 with a real little-endian TIFF Orientation=6 IFD.
    let exif = [
        b'E', b'x', b'i', b'f', 0, 0, b'I', b'I', 42, 0, 8, 0, 0, 0, 1, 0, 0x12, 0x01, 3, 0, 1, 0,
        0, 0, 6, 0, 0, 0, 0, 0, 0, 0,
    ];
    let mut source = jpeg[..2].to_vec();
    source.extend_from_slice(&[0xff, 0xe1, 0, (exif.len() + 2) as u8]);
    source.extend_from_slice(&exif);
    source.extend_from_slice(&jpeg[2..]);
    let metadata = inspect(&source, &ImageLimits::default()).unwrap();
    assert_eq!(metadata.orientation, Some(6));
    assert!(!metadata.exif.is_empty());
    let normalized = convert(&source, ImageFormat::Png, &ImageOptions::default()).unwrap();
    assert_eq!(
        (normalized.metadata.width, normalized.metadata.height),
        (8, 16)
    );
    let output_metadata = inspect(&normalized.bytes, &ImageLimits::default()).unwrap();
    assert_eq!(output_metadata.orientation, None);
    assert!(output_metadata.exif.is_empty());
    let raw = convert(
        &source,
        ImageFormat::Png,
        &ImageOptions {
            correct_orientation: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!((raw.metadata.width, raw.metadata.height), (16, 8));
}
#[test]
fn bounded_reader_and_registry_are_explicit() {
    let l = ImageLimits {
        max_input_bytes: 2,
        ..Default::default()
    };
    assert!(matches!(
        read_bounded(Cursor::new(b"abc"), &l),
        Err(ImageError::ResourceLimit(_))
    ));
    let registry = format_capabilities();
    assert_eq!(registry.len(), 10);
    assert!(
        !registry
            .iter()
            .find(|c| c.format == ImageFormat::Heif)
            .unwrap()
            .decode
    );
    assert!(
        !registry
            .iter()
            .find(|c| c.format == ImageFormat::Avif)
            .unwrap()
            .decode
    );
}

#[test]
fn limits_cannot_be_raised_and_options_use_camel_case() {
    let source = png();
    let l = ImageLimits {
        max_decode_bytes: u64::MAX,
        ..Default::default()
    };
    assert!(matches!(
        inspect(&source, &l),
        Err(ImageError::InvalidOptions(_))
    ));
    let value = serde_json::to_value(ImageOptions::default()).unwrap();
    assert_eq!(value["preserveAspectRatio"], true);
    assert!(value["limits"].get("maxPixels").is_some());
    assert!(serde_json::from_str::<ImageOptions>(r#"{"surprise":true}"#).is_err());
}

#[test]
fn every_encoder_reports_output_limit() {
    let source = png();
    let options = ImageOptions {
        limits: ImageLimits {
            max_output_bytes: 8,
            ..Default::default()
        },
        ..Default::default()
    };
    for format in [
        ImageFormat::Png,
        ImageFormat::Jpeg,
        ImageFormat::Webp,
        ImageFormat::Bmp,
        ImageFormat::Gif,
        ImageFormat::Tiff,
        ImageFormat::Ico,
        ImageFormat::Avif,
    ] {
        assert!(
            matches!(
                convert(&source, format, &options),
                Err(ImageError::OutputLimit(_))
            ),
            "{format:?}"
        );
    }
}

#[test]
fn svg_rejects_resources_and_expansion_before_rendering() {
    for body in [
        r#"<image href="https://example.invalid/pixel.png"/>"#,
        r#"<image href="data:image/png;base64,AAAA"/>"#,
        r#"<g xmlns:s="http://www.w3.org/2000/svg"><s:image/></g>"#,
        r#"<g xmlns:s="http://www.w3.org/2000/svg"><s:filter/></g>"#,
        r#"<style>@import 'https://example.invalid/style.css';</style>"#,
        r#"<rect width="2" height="2" fill="url(file:///tmp/image)"/>"#,
        r#"<text>Missing fonts are unsupported</text>"#,
    ] {
        let svg =
            format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2">{body}</svg>"#);
        assert!(matches!(
            convert(svg.as_bytes(), ImageFormat::Png, &ImageOptions::default()),
            Err(ImageError::InvalidInput(_))
        ));
    }
    let dtd = br#"<!DOCTYPE svg [<!ENTITY payload "expanded">]><svg xmlns="http://www.w3.org/2000/svg" width="2" height="2">&payload;</svg>"#;
    assert!(matches!(
        inspect(dtd, &ImageLimits::default()),
        Err(ImageError::InvalidInput(_))
    ));
}

#[test]
fn batch_rejects_invalid_options_even_when_empty() {
    let options = ImageOptions {
        quality: 0,
        ..Default::default()
    };
    assert!(matches!(
        convert_batch(&[], ImageFormat::Png, &options, || false, |_, _| {}),
        Err(ImageError::InvalidOptions(_))
    ));
}

#[test]
fn lossless_conversions_preserve_all_rgba_channels() {
    let source = png();
    let expected = image::load_from_memory(&source).unwrap().to_rgba8();
    for format in [
        ImageFormat::Png,
        ImageFormat::Webp,
        ImageFormat::Tiff,
        ImageFormat::Ico,
    ] {
        let output = convert(&source, format, &ImageOptions::default()).unwrap();
        assert_eq!(
            image::load_from_memory(&output.bytes).unwrap().to_rgba8(),
            expected
        );
    }
}
