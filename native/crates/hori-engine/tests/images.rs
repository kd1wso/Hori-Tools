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
