# Portable image subsystem (Stage 5)

Public API: `hori_engine::modules::images`. `convert`, `inspect`, `convert_batch`,
`extract_gif_frames`, and `read_bounded` operate on validated bytes, not filenames.
The file engine exposes 25 image routes through JNI. Kotlin `ConversionOptions.image`
selects quality, preset, dimensions, aspect ratio, rotation, orientation correction
and background. Results include fidelity warnings. Engine metadata also exposes
all ten format capabilities, including unsupported decode/encode directions.

Routes: PNG to JPEG/WebP/AVIF/BMP/GIF/TIFF/ICO; JPEG to PNG/WebP/AVIF/BMP;
WebP to PNG/JPEG/AVIF; BMP to PNG/JPEG; GIF to its first PNG frame;
TIFF to PNG/JPEG; ICO to PNG; SVG to PNG/JPEG/WebP/BMP/AVIF.
GIF all-frame extraction and batch callbacks are Rust APIs; the unified Android
multi-output workflow remains pending. They must not be confused with the
single-output `gif.png` route.

PNG, JPEG, WebP, BMP, GIF, TIFF and ICO are decoded and encoded with Rust image
codecs. AVIF encoding uses ravif; AVIF decoding and both HEIC/HEIF directions are
explicitly unsupported. SVG paths and shapes rasterize using resvg; SVG output,
text, images, filters and external resources are rejected. No system executable,
network conversion service, C codec dependency or device codec assumption is used.
See `format_capabilities()` for exact per-direction capabilities and limitations.

Options support JPEG/AVIF quality 1-100 and small/balanced/best presets (50/80/95),
resolution bounds or exact stretching, Lanczos3 resizing, clockwise right-angle
rotation, EXIF orientation normalization, and JPEG background compositing.
WebP and PNG output are lossless; the quality option applies only to lossy codecs.
GIF output quantizes the palette and alpha. Still conversion selects the first
image/page/frame. GIF extraction streams composited PNG frames with delay values.
ICO encoding is limited to 256 pixels per dimension.

Pixels are converted to 8-bit RGBA (JPEG RGB). Alpha is preserved in supporting
formats, including straight-alpha conversion after SVG rasterization. ICC color
management, high bit-depth preservation, animation encoding, multipage TIFF,
SVG text/font layout, and AVIF decoding are not implemented. Metadata inspection
returns dimensions, alpha availability, EXIF orientation and up to 64 bounded
EXIF fields. All source metadata is deliberately stripped from converted output;
this includes GPS, XMP and ICC. Warnings make these losses visible to callers.

Input size, dimensions, pixel count, decoder allocations, output bytes, GIF frame
count, aggregate frame bytes and batch count have configurable bounds. Defaults
are mobile-oriented (16 million pixels, 32 MiB input, 64 MiB output). Working
buffers are conservatively checked at eight bytes per pixel, but this is not a
hard process-RSS ceiling: codec/resampling transient allocations may be larger.
Batch and frame callbacks avoid accumulating outputs; partial successes remain
available if a later item fails. Cancellation is checked between items/frames;
individual codec calls are synchronous and not interruptible. Callers should run
conversion on a bounded worker pool and apply their lifecycle cancellation policy.

All builds, lockfile generation, formatting and tests are performed by GitHub
Actions. Tests generate real encoded fixtures and check decode/encode pairs,
transparency, sizing, rotation, JPEG quality, SVG alpha, AVIF signature, unsupported
codecs, batch partial failure, frame timing and resource limits.
Resource limits are hard engine ceilings: callers can only reduce defaults, never raise them. Settings and limit fields serialize in camelCase for the JNI JSON protocol.

Initial standalone image validation: [Actions run 47550957963](https://github.com/kd1wso/Hori-Tools/actions/runs/47550957963) passed formatting, strict Clippy and nine image tests. Subsequent integration adds route-wide file-engine tests, further resource/transparency regressions and Android settings tests; final evidence belongs in PROGRESS.md.
