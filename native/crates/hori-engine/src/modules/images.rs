//! Portable image operations. Engine routing is separate from this public API.
use super::Converter;
use crate::Capability;
use image::{AnimationDecoder, DynamicImage, GenericImageView, ImageDecoder, ImageEncoder};
use serde::{Deserialize, Serialize};
use std::io::{Cursor, Read, Seek, SeekFrom, Write};

pub fn capabilities() -> Vec<Capability> {
    converters().iter().map(Converter::capability).collect()
}
pub(crate) fn converters() -> Vec<Converter> {
    super::image_routing::converters()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFormat {
    Png,
    Jpeg,
    Webp,
    Bmp,
    Gif,
    Tiff,
    Ico,
    Avif,
    Heif,
    Svg,
}
impl ImageFormat {
    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
            Self::Bmp => "image/bmp",
            Self::Gif => "image/gif",
            Self::Tiff => "image/tiff",
            Self::Ico => "image/vnd.microsoft.icon",
            Self::Avif => "image/avif",
            Self::Heif => "image/heif",
            Self::Svg => "image/svg+xml",
        }
    }
    fn codec(self) -> Result<image::ImageFormat, ImageError> {
        Ok(match self {
            Self::Png => image::ImageFormat::Png,
            Self::Jpeg => image::ImageFormat::Jpeg,
            Self::Webp => image::ImageFormat::WebP,
            Self::Bmp => image::ImageFormat::Bmp,
            Self::Gif => image::ImageFormat::Gif,
            Self::Tiff => image::ImageFormat::Tiff,
            Self::Ico => image::ImageFormat::Ico,
            Self::Avif => image::ImageFormat::Avif,
            _ => return Err(ImageError::UnsupportedCodec(self)),
        })
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct FormatCapability {
    pub format: ImageFormat,
    pub decode: bool,
    pub encode: bool,
    pub transparency: bool,
    pub quality_control: bool,
    pub limitation: &'static str,
}
pub fn format_capabilities() -> Vec<FormatCapability> {
    use ImageFormat::*;
    [
        (Png, true, true, true, false, "Lossless; metadata stripped"),
        (
            Jpeg,
            true,
            true,
            false,
            true,
            "Lossy; alpha flattened onto selected background",
        ),
        (
            Webp,
            true,
            true,
            true,
            false,
            "Lossless output only; first animation frame",
        ),
        (Bmp, true, true, true, false, "Uncompressed output"),
        (
            Gif,
            true,
            true,
            true,
            false,
            "Palette quantization; binary alpha; still output or explicit frame extraction",
        ),
        (
            Tiff,
            true,
            true,
            true,
            false,
            "First page only; 8-bit RGBA output",
        ),
        (
            Ico,
            true,
            true,
            true,
            false,
            "First selected icon; output dimensions at most 256",
        ),
        (
            Avif,
            false,
            true,
            true,
            true,
            "Pure Rust encoder; decoder unavailable in portable build",
        ),
        (
            Heif,
            false,
            false,
            false,
            false,
            "HEIC/HEIF codec unavailable in portable build",
        ),
        (
            Svg,
            true,
            false,
            true,
            false,
            "Paths and shapes only; text, external and embedded resources unsupported",
        ),
    ]
    .into_iter()
    .map(
        |(format, decode, encode, transparency, quality_control, limitation)| FormatCapability {
            format,
            decode,
            encode,
            transparency,
            quality_control,
            limitation,
        },
    )
    .collect()
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "code", content = "detail", rename_all = "snake_case")]
pub enum ImageError {
    InvalidInput(String),
    InvalidOptions(String),
    ResourceLimit(String),
    OutputLimit(String),
    UnsupportedCodec(ImageFormat),
    Codec(String),
    Cancelled,
}
impl std::fmt::Display for ImageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for ImageError {}
impl From<image::ImageError> for ImageError {
    fn from(e: image::ImageError) -> Self {
        Self::Codec(e.to_string())
    }
}
impl From<std::io::Error> for ImageError {
    fn from(e: std::io::Error) -> Self {
        Self::Codec(e.to_string())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct ImageLimits {
    pub max_input_bytes: u64,
    pub max_output_bytes: u64,
    pub max_pixels: u64,
    pub max_dimension: u32,
    pub max_decode_bytes: u64,
    pub max_frames: usize,
    pub max_batch_items: usize,
}
impl Default for ImageLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: 32 * 1024 * 1024,
            max_output_bytes: 64 * 1024 * 1024,
            max_pixels: 16_000_000,
            max_dimension: 16384,
            max_decode_bytes: 128 * 1024 * 1024,
            max_frames: 128,
            max_batch_items: 100,
        }
    }
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QualityPreset {
    Small,
    Balanced,
    Best,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct ImageOptions {
    pub quality: u8,
    pub preset: Option<QualityPreset>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub preserve_aspect_ratio: bool,
    pub rotation: u16,
    pub correct_orientation: bool,
    pub background: [u8; 3],
    pub limits: ImageLimits,
}
impl Default for ImageOptions {
    fn default() -> Self {
        Self {
            quality: 85,
            preset: None,
            width: None,
            height: None,
            preserve_aspect_ratio: true,
            rotation: 0,
            correct_orientation: true,
            background: [255; 3],
            limits: ImageLimits::default(),
        }
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct ImageMetadata {
    pub format: ImageFormat,
    pub width: u32,
    pub height: u32,
    pub has_alpha: bool,
    pub orientation: Option<u32>,
    pub exif: Vec<(String, String)>,
    pub input_bytes: u64,
}
#[derive(Debug, Clone)]
pub struct ImageOutput {
    pub bytes: Vec<u8>,
    pub metadata: ImageMetadata,
    pub warnings: Vec<String>,
}
#[derive(Debug, Clone)]
pub struct ImageFrame {
    pub index: usize,
    pub delay_numerator_ms: u32,
    pub delay_denominator: u32,
    pub output: ImageOutput,
}
fn limit(message: &str) -> ImageError {
    ImageError::ResourceLimit(message.into())
}
fn dimensions(w: u32, h: u32, l: &ImageLimits) -> Result<(), ImageError> {
    if w == 0
        || h == 0
        || w > l.max_dimension
        || h > l.max_dimension
        || u64::from(w) * u64::from(h) > l.max_pixels
        || u64::from(w) * u64::from(h) * 8 > l.max_decode_bytes
    {
        return Err(limit(
            "Image dimensions exceed pixel or working-buffer budget",
        ));
    }
    Ok(())
}
fn input_format(input: &[u8], l: &ImageLimits) -> Result<ImageFormat, ImageError> {
    validate_limits(l)?;
    if input.is_empty() {
        return Err(ImageError::InvalidInput("Empty image".into()));
    }
    if input.len() as u64 > l.max_input_bytes {
        return Err(limit("Input byte limit"));
    }
    if input.len() >= 12 && &input[4..8] == b"ftyp" {
        let brand = &input[8..12];
        if brand == b"avif" || brand == b"avis" {
            return Ok(ImageFormat::Avif);
        }
        return Ok(ImageFormat::Heif);
    }
    if let Ok(text) = std::str::from_utf8(input) {
        if text
            .trim_start_matches('\u{feff}')
            .trim_start()
            .starts_with('<')
            && text.contains("<svg")
        {
            return Ok(ImageFormat::Svg);
        }
    }
    Ok(match image::guess_format(input)? {
        image::ImageFormat::Png => ImageFormat::Png,
        image::ImageFormat::Jpeg => ImageFormat::Jpeg,
        image::ImageFormat::WebP => ImageFormat::Webp,
        image::ImageFormat::Bmp => ImageFormat::Bmp,
        image::ImageFormat::Gif => ImageFormat::Gif,
        image::ImageFormat::Tiff => ImageFormat::Tiff,
        image::ImageFormat::Ico => ImageFormat::Ico,
        image::ImageFormat::Avif => ImageFormat::Avif,
        _ => return Err(ImageError::InvalidInput("Unrecognized image codec".into())),
    })
}
fn svg_tree(input: &[u8]) -> Result<resvg::usvg::Tree, ImageError> {
    let text = std::str::from_utf8(input).map_err(|e| ImageError::InvalidInput(e.to_string()))?;
    // Deliberately reject resource-bearing SVG before parsing. No filesystem/network resolution.
    if [
        "href",
        "<text",
        "<image",
        "<!ENTITY",
        "<!DOCTYPE",
        "<filter",
        ":filter",
        ":image",
        ":text",
        "<style",
        ":style",
        "url(",
    ]
    .iter()
    .any(|s| text.contains(s))
    {
        return Err(ImageError::InvalidInput(
            "SVG text, image resources, DTD, stylesheets, URL references and filters are unsupported".into(),
        ));
    }
    resvg::usvg::Tree::from_data(input, &resvg::usvg::Options::default())
        .map_err(|e| ImageError::InvalidInput(e.to_string()))
}
fn reader<'a>(
    input: &'a [u8],
    f: ImageFormat,
    l: &ImageLimits,
) -> Result<image::ImageReader<Cursor<&'a [u8]>>, ImageError> {
    let mut r = image::ImageReader::with_format(Cursor::new(input), f.codec()?);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(l.max_dimension);
    limits.max_image_height = Some(l.max_dimension);
    limits.max_alloc = Some(l.max_decode_bytes);
    r.limits(limits);
    Ok(r)
}
pub fn inspect(input: &[u8], limits: &ImageLimits) -> Result<ImageMetadata, ImageError> {
    let format = input_format(input, limits)?;
    if matches!(format, ImageFormat::Avif | ImageFormat::Heif) {
        return Err(ImageError::UnsupportedCodec(format));
    }
    let (width, height, has_alpha) = if format == ImageFormat::Svg {
        let tree = svg_tree(input)?;
        let s = tree.size().to_int_size();
        (s.width(), s.height(), true)
    } else {
        let d = reader(input, format, limits)?.into_decoder()?;
        let (w, h) = d.dimensions();
        (w, h, d.color_type().has_alpha())
    };
    dimensions(width, height, limits)?;
    let mut orientation = None;
    let mut exif = Vec::new();
    if let Ok(data) = exif::Reader::new().read_from_container(&mut Cursor::new(input)) {
        orientation = data
            .get_field(exif::Tag::Orientation, exif::In::PRIMARY)
            .and_then(|f| f.value.get_uint(0));
        for f in data.fields().take(64) {
            exif.push((
                f.tag.to_string(),
                f.display_value()
                    .with_unit(&data)
                    .to_string()
                    .chars()
                    .take(1024)
                    .collect(),
            ));
        }
    }
    Ok(ImageMetadata {
        format,
        width,
        height,
        has_alpha,
        orientation,
        exif,
        input_bytes: input.len() as u64,
    })
}
fn decode(
    input: &[u8],
    metadata: &ImageMetadata,
    o: &ImageOptions,
) -> Result<DynamicImage, ImageError> {
    if metadata.format == ImageFormat::Svg {
        let tree = svg_tree(input)?;
        let mut pixmap = resvg::tiny_skia::Pixmap::new(metadata.width, metadata.height)
            .ok_or_else(|| limit("SVG allocation"))?;
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::identity(),
            &mut pixmap.as_mut(),
        );
        let mut bytes = pixmap.take();
        // tiny-skia uses premultiplied alpha; raster encoders require straight alpha.
        for p in bytes.chunks_exact_mut(4) {
            if p[3] > 0 {
                for c in 0..3 {
                    p[c] = ((u32::from(p[c]) * 255 + u32::from(p[3]) / 2) / u32::from(p[3]))
                        .min(255) as u8;
                }
            }
        }
        return Ok(DynamicImage::ImageRgba8(
            image::RgbaImage::from_raw(metadata.width, metadata.height, bytes)
                .ok_or_else(|| limit("SVG buffer"))?,
        ));
    }
    let mut decoder = reader(input, metadata.format, &o.limits)?.into_decoder()?;
    let orientation = if o.correct_orientation {
        Some(decoder.orientation()?)
    } else {
        None
    };
    let mut img = DynamicImage::from_decoder(decoder)?;
    if let Some(orientation) = orientation {
        img.apply_orientation(orientation);
    }
    Ok(img)
}
fn validate_options(o: &ImageOptions) -> Result<(), ImageError> {
    validate_limits(&o.limits)?;
    if !(1..=100).contains(&o.quality)
        || ![0, 90, 180, 270].contains(&o.rotation)
        || o.width == Some(0)
        || o.height == Some(0)
    {
        return Err(ImageError::InvalidOptions(
            "Quality must be 1..100, dimensions positive, rotation 0/90/180/270".into(),
        ));
    }
    Ok(())
}
fn transform(mut img: DynamicImage, o: &ImageOptions) -> Result<DynamicImage, ImageError> {
    let (w, h) = img.dimensions();
    if o.width.is_some() || o.height.is_some() {
        let tw = o.width.unwrap_or_else(|| {
            ((u64::from(w) * u64::from(o.height.unwrap()) / u64::from(h))
                .max(1)
                .min(u64::from(u32::MAX))) as u32
        });
        let th = o.height.unwrap_or_else(|| {
            ((u64::from(h) * u64::from(o.width.unwrap()) / u64::from(w))
                .max(1)
                .min(u64::from(u32::MAX))) as u32
        });
        dimensions(tw, th, &o.limits)?;
        img = if o.preserve_aspect_ratio {
            img.resize(tw, th, image::imageops::FilterType::Lanczos3)
        } else {
            img.resize_exact(tw, th, image::imageops::FilterType::Lanczos3)
        };
    }
    img = match o.rotation {
        90 => img.rotate90(),
        180 => img.rotate180(),
        270 => img.rotate270(),
        _ => img,
    };
    dimensions(img.width(), img.height(), &o.limits)?;
    Ok(img)
}
struct BoundedOutput {
    inner: Cursor<Vec<u8>>,
    max: u64,
    exceeded: bool,
}
impl Write for BoundedOutput {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        if self.inner.position().saturating_add(b.len() as u64) > self.max {
            self.exceeded = true;
            return Err(std::io::Error::other("Output byte limit"));
        }
        self.inner.write(b)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl Seek for BoundedOutput {
    fn seek(&mut self, p: SeekFrom) -> std::io::Result<u64> {
        let n = self.inner.seek(p)?;
        if n > self.max {
            self.exceeded = true;
            return Err(std::io::Error::other("Output seek limit"));
        }
        Ok(n)
    }
}
fn encode(img: DynamicImage, f: ImageFormat, o: &ImageOptions) -> Result<ImageOutput, ImageError> {
    if matches!(f, ImageFormat::Heif | ImageFormat::Svg) {
        return Err(ImageError::UnsupportedCodec(f));
    }
    if f == ImageFormat::Ico && (img.width() > 256 || img.height() > 256) {
        return Err(ImageError::InvalidOptions(
            "ICO dimensions must not exceed 256".into(),
        ));
    }
    let quality = match o.preset {
        Some(QualityPreset::Small) => 50,
        Some(QualityPreset::Balanced) => 80,
        Some(QualityPreset::Best) => 95,
        None => o.quality,
    };
    let mut warnings=vec!["EXIF, ICC, XMP and other source metadata are stripped; output is 8-bit without color-profile conversion".into()];
    let (width, height) = img.dimensions();
    let has_alpha = f != ImageFormat::Jpeg && img.color().has_alpha();
    let mut out = BoundedOutput {
        inner: Cursor::new(Vec::new()),
        max: o.limits.max_output_bytes,
        exceeded: false,
    };
    let encoded = (|| -> Result<(), ImageError> {
        if f == ImageFormat::Jpeg {
            let mut rgb = image::RgbImage::new(width, height);
            for (x, y, p) in img.to_rgba8().enumerate_pixels() {
                let a = u32::from(p[3]);
                let mut c = [0; 3];
                for k in 0..3 {
                    c[k] = ((u32::from(p[k]) * a + u32::from(o.background[k]) * (255 - a) + 127)
                        / 255) as u8;
                }
                rgb.put_pixel(x, y, image::Rgb(c));
            }
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode(
                rgb.as_raw(),
                width,
                height,
                image::ExtendedColorType::Rgb8,
            )?;
            warnings.push(
                "JPEG is lossy; transparency is composited onto the configured background".into(),
            );
        } else if f == ImageFormat::Avif {
            image::codecs::avif::AvifEncoder::new_with_speed_quality(&mut out, 8, quality)
                .write_image(
                    img.to_rgba8().as_raw(),
                    width,
                    height,
                    image::ExtendedColorType::Rgba8,
                )?;
            warnings.push("AVIF is lossy; this build cannot decode AVIF".into());
        } else {
            if f == ImageFormat::Gif {
                warnings.push("GIF quantizes colors and alpha; output contains one frame".into());
            }
            if f == ImageFormat::Webp {
                warnings.push("WebP output is lossless; quality setting does not apply".into());
            }
            DynamicImage::ImageRgba8(img.to_rgba8()).write_to(&mut out, f.codec()?)?;
        }
        Ok(())
    })();
    if out.exceeded {
        return Err(ImageError::OutputLimit(
            "Encoded image exceeds output byte limit".into(),
        ));
    }
    encoded?;
    let bytes = out.inner.into_inner();
    Ok(ImageOutput {
        metadata: ImageMetadata {
            format: f,
            width,
            height,
            has_alpha,
            orientation: None,
            exif: Vec::new(),
            input_bytes: bytes.len() as u64,
        },
        bytes,
        warnings,
    })
}
pub fn convert(
    input: &[u8],
    format: ImageFormat,
    options: &ImageOptions,
) -> Result<ImageOutput, ImageError> {
    validate_options(options)?;
    let metadata = inspect(input, &options.limits)?;
    let img = transform(decode(input, &metadata, options)?, options)?;
    let mut out = encode(img, format, options)?;
    if matches!(
        metadata.format,
        ImageFormat::Gif | ImageFormat::Webp | ImageFormat::Tiff | ImageFormat::Ico
    ) {
        out.warnings.push(
            "Only the first image is converted; use GIF frame extraction for animation".into(),
        );
    }
    Ok(out)
}
/// Sequential batch execution with per-item failures and cancellation between items.
/// Outputs are delivered immediately to avoid retaining the entire batch in memory.
pub fn convert_batch<F, C>(
    inputs: &[&[u8]],
    format: ImageFormat,
    options: &ImageOptions,
    mut cancelled: C,
    mut on_result: F,
) -> Result<(), ImageError>
where
    F: FnMut(usize, Result<ImageOutput, ImageError>),
    C: FnMut() -> bool,
{
    validate_options(options)?;
    if inputs.len() > options.limits.max_batch_items {
        return Err(limit("Batch item limit"));
    }
    for (index, input) in inputs.iter().enumerate() {
        if cancelled() {
            return Err(ImageError::Cancelled);
        }
        on_result(index, convert(input, format, options));
    }
    Ok(())
}
/// Stream composited GIF frames, including disposal and timing. Aggregate encoded bytes are bounded.
pub fn extract_gif_frames<F, C>(
    input: &[u8],
    options: &ImageOptions,
    mut cancelled: C,
    mut on_frame: F,
) -> Result<usize, ImageError>
where
    F: FnMut(ImageFrame),
    C: FnMut() -> bool,
{
    validate_options(options)?;
    let metadata = inspect(input, &options.limits)?;
    if metadata.format != ImageFormat::Gif {
        return Err(ImageError::InvalidInput("GIF input required".into()));
    }
    let mut decoder = image::codecs::gif::GifDecoder::new(Cursor::new(input))?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(options.limits.max_decode_bytes);
    limits.max_image_width = Some(options.limits.max_dimension);
    limits.max_image_height = Some(options.limits.max_dimension);
    decoder.set_limits(limits)?;
    let mut count = 0;
    let mut total = 0u64;
    for frame in decoder.into_frames() {
        if cancelled() {
            return Err(ImageError::Cancelled);
        }
        if count >= options.limits.max_frames {
            return Err(limit("Frame count limit"));
        }
        let frame = frame?;
        let (delay_numerator_ms, delay_denominator) = frame.delay().numer_denom_ms();
        let img = transform(DynamicImage::ImageRgba8(frame.into_buffer()), options)?;
        let output = encode(img, ImageFormat::Png, options)?;
        total = total.saturating_add(output.bytes.len() as u64);
        if total > options.limits.max_output_bytes {
            return Err(ImageError::OutputLimit(
                "Aggregate frame output limit".into(),
            ));
        }
        on_frame(ImageFrame {
            index: count,
            delay_numerator_ms,
            delay_denominator,
            output,
        });
        count += 1;
    }
    Ok(count)
}
/// Bounded reader convenience for file/SAF adapters. Does not assume a filename extension.
pub fn read_bounded<R: Read>(reader: R, limits: &ImageLimits) -> Result<Vec<u8>, ImageError> {
    validate_limits(limits)?;
    let mut bytes = Vec::new();
    reader
        .take(limits.max_input_bytes.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limits.max_input_bytes {
        return Err(limit("Input byte limit"));
    }
    Ok(bytes)
}

fn validate_limits(l: &ImageLimits) -> Result<(), ImageError> {
    let max = ImageLimits::default();
    if l.max_input_bytes == 0
        || l.max_input_bytes > max.max_input_bytes
        || l.max_output_bytes == 0
        || l.max_output_bytes > max.max_output_bytes
        || l.max_pixels == 0
        || l.max_pixels > max.max_pixels
        || l.max_dimension == 0
        || l.max_dimension > max.max_dimension
        || l.max_decode_bytes == 0
        || l.max_decode_bytes > max.max_decode_bytes
        || l.max_frames == 0
        || l.max_frames > max.max_frames
        || l.max_batch_items == 0
        || l.max_batch_items > max.max_batch_items
    {
        return Err(ImageError::InvalidOptions(
            "Resource limits must be positive and cannot exceed engine defaults".into(),
        ));
    }
    Ok(())
}
