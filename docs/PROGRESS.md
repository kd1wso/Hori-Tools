# Implementation progress

The 15-stage specification is the acceptance target, not a list of completed features. All repository changes use GitHub and all builds/tests run on GitHub Actions.

## Verified foundation milestone

Commit 70d7b96a1acba995165273c9b3a88004b4290e8b passed [hosted run 47548177486](https://github.com/kd1wso/Hori-Tools/actions/runs/47548177486): Rust format/Clippy/tests, ARM64 and x86_64 JNI compilation, Android API 35 emulator JNI tests, Android debug build/unit-test tasks/lint, native-library APK inspection and APK artifact upload. Emulator success does not establish compatibility with every physical device.

The foundation includes Compose entry, model/domain/data/nativebridge modules, Room history storage and committed schema, SAF metadata reading, application dependency container, official Gradle wrapper and committed Cargo lockfile. Typed conversion requests/results/errors, per-job native ownership, cancellation and progress are integrated. Android instrumentation tests exercise concurrent jobs, stale handles, callback failure, cancellation and lifecycle recovery.

## Stage status

1. Foundation: hosted build milestone verified; full application workflow remains pending.
2. Conversion engine: initial implementation verified in the milestone above. Three routes: text.html, json.pretty, json.minify. Includes byte limits, cancellation, safe temporary output, no-overwrite publication and readback validation. JSON retains numeric tokens/object ordering and rejects duplicate keys. Full-buffer processing is bounded to 64 MiB; this is not a total heap cap or general streaming engine.
3. JNI bridge: integrated and emulator-tested in the milestone above; user-facing conversion workflow pending.
4. Document subsystem: 27 implemented routes integrated on development/stages4-5. Text/Markdown/HTML/RTF, DOCX/ODT structural text conversion, PDF text/HTML/pages/metadata and XLSX/ODS exports. Document settings and fidelity warnings pass through Kotlin/JNI. Full stage remains partial: PDF raster/OCR, DOC migration, presentations, image preservation, full layout and Unicode PDF fonts are unavailable. See STAGE4_DOCUMENTS.md.
5. Image subsystem: 25 file-engine routes integrated with Kotlin settings, warnings and codec capability metadata. Rust APIs also expose batch conversion, image inspection and GIF frame extraction. Full stage remains partial: HEIC/HEIF codecs, AVIF decoding, ICC/high-bit-depth preservation and advanced SVG are unavailable. Multi-output/batch Android workflow is pending. See IMAGES.md.
6. Audio: partial implementation in progress. Portable PCM16 WAV/AIFF conversion and inspection are integrated; a separate Android FFmpeg JNI backend adds audio encoding/resampling and inspection. Full Android verification remains pending. See AUDIO.md and MEDIA.md for backend-specific coverage and limitations.
7. Video: partial implementation in progress. The separate FFmpeg backend implements compatible-container remux, audio extraction and first-frame JPEG thumbnails; MP4/MPEG-4 Part 2 re-encoding with explicit resolution, target bitrate and constant FPS is implemented for hosted validation. The complete Stage 7 feature set remains pending. See MEDIA.md. New media code must pass hosted Android checks before being reported as verified.
8-10. Archive/structured data/specialized coverage: pending; outside the current Stage 6-7 development block. The initial JSON routes do not satisfy Stage 9.
11-13. Full file workflow, queue/history UI and design system: pending; history storage and metadata infrastructure exist.
14. Comprehensive security/performance/device QA: pending.
15. Release infrastructure: pending; debug CI exists with pinned Actions and artifact validation. No signed release or release workflow yet.

A successful foundation APK is not a completed converter application. Only report a conversion pair as tested after its hosted checks pass. Every newly integrated change requires fresh validation. Conversion capability documentation must distinguish implemented operations, fidelity limits and unavailable engines/codecs.
## Stage 4-5 integration evidence

[Hosted preparation run 47552039668](https://github.com/kd1wso/Hori-Tools/actions/runs/47552039668) passed formatting, strict workspace/all-targets Clippy and 46 tests: 13 document, 14 engine, 3 image route, 13 image subsystem and 3 JNI handle tests. Document fixtures traverse the file engine including deterministic readback validation; image route tests exercise all 25 advertised routes, including AVIF encode/replay. Fixtures are actual generated format containers, not a third-party conformance corpus. [Final hosted Rust run 47552332133](https://github.com/kd1wso/Hori-Tools/actions/runs/47552332133) also passed strict checks and all 48 tests, including two additional mixed-HTML/Markdown text retention regressions (15 document tests total). Integrated Android verification is tracked in the Actions run on the current branch head; only its successful conclusion establishes the full integrated milestone. Temporary write-enabled dependency/formatting workflows have been removed after generation.

Resource limitations: file-size and image limits are not a hard process memory ceiling. PDF decompression through lopdf is not fully bounded; cancellation cannot interrupt a synchronous parser/codec call. This milestone is not a hostile-document security certification or a completed end-user converter UI.

## Verified integrated Android milestone

Code commit 75f14a0a6486982fe97122af378b03f6f8dbbd6d passed [full GitHub Actions run 47552534125](https://github.com/kd1wso/Hori-Tools/actions/runs/47552534125): Rust formatting, strict Clippy, all 48 Rust tests, ARM64 and x86_64 JNI release builds, API 35 Android JNI instrumentation tests including image settings and PDF page selection, Android debug assembly/unit-test tasks/lint, ARM64 native-library APK inspection and debug APK upload. The run provides the Hori-Tools-debug artifact for this exact code commit. This documentation-only evidence update does not change tested code and skips duplicate CI.

Stages 4-5 now have a verified portable implementation milestone; the explicit format/fidelity gaps listed above remain open acceptance work. No claim of complete Stage 4/5 specification coverage or full device compatibility is made.

## Stage 6-7 development history (superseded by the verified milestone below)

The current work block is Stages 6-7 only. Main was integrated in merge commit 14de425ee0d8a1e3919c4abd12cbc9975119c9ac after direct comparison confirmed that every main Stage 3 change was already present; Stage 4-5 extensions were retained. PR #8 no longer has a merge conflict.

Audio code commit 17c499d5e59d07764f54f7ac5fdef5395396db02 passed Rust formatting, strict Clippy and all 53 Rust tests in [run 47556715850](https://github.com/kd1wso/Hori-Tools/actions/runs/47556715850): 5 audio, 15 document, 14 engine, 3 image-route, 13 image subsystem and 3 JNI handle tests. ARM64 and x86_64 JNI builds also passed. This run was cancelled by the subsequent media commit while the emulator was starting: no completed Android instrumentation result, APK packaging result or full-green milestone is claimed for it.

The initial shared FFmpeg backend was committed as 11434aa0704e2a7c1f581d866d4277c3c92f8ca0. [Combined run 47557387893](https://github.com/kd1wso/Hori-Tools/actions/runs/47557387893) was cancelled; it is not a successful validation milestone. Source review identified additional probe-time resource-limit and output-I/O validation work; this backend remains under development. Successful source review or Rust-only tests do not establish media codec correctness on Android.

Baseline commit 192e43ab4198602b013be5bcad30cdc0662290fc completed [run 47558166423](https://github.com/kd1wso/Hori-Tools/actions/runs/47558166423) with **failure**. FFmpeg/media JNI builds for both ABIs, formatting, strict Clippy, all 53 Rust tests and both Rust JNI builds passed. Android instrumentation failed three MediaBackendTest cases at hard-link output publication (`Cannot publish output without overwriting`); Android assembly/lint/APK publication were skipped. This is not a successful Android milestone.

The follow-up replaces media hard-link publication with atomic `renameat2(RENAME_NOREPLACE)` and adds typed MP4/MPEG-4 video settings, timestamp-driven CFR scaling/encoding, AAC packet copying and instrumentation regressions. New tests decode output tracks through Android MediaCodec to EOS and check dimensions, frame cadence/count, duration, A/V offsets, copied AAC bytes/timestamps, cancellation, malformed input and no-overwrite behavior. First follow-up commit 8e68fa3ddd5b0205cf4ce3a1de4693c592d7df37 passed native compilation and Rust checks in [run 47559926975](https://github.com/kd1wso/Hori-Tools/actions/runs/47559926975), but Android instrumentation finished with 13/15 passing: thumbnail creation returned `Invalid argument`, and the delayed-audio/B-frame test failed while decoding the original fixture using Android MediaCodec (before testing transcoding). The main resolution/FPS transcoding regression, video-only output, all audio encoder roundtrips, lossless FLAC, settings validation and no-overwrite/cancellation tests passed. Corrections require another full hosted run; no full-green milestone is claimed yet. Video acceptance is intentionally constrained (see MEDIA.md); stages 6–7 remain partial and stages 8+ are untouched.

## Verified Stage 6-7 media UI and batch milestone

Code commit `517fc85d87aaf39ffc094a482ebc50dcd195ed8b` passed [full hosted run 47639643417](https://github.com/kd1wso/Hori-Tools/actions/runs/47639643417) on 2026-12-06. Rust formatting, strict Clippy and all 53 Rust tests passed. Android API 35 x86_64 emulator reports confirm all 22 nativebridge instrumentation tests and all 3 app Compose tests passed, including nonzero-start fractional-rate video timing, batch processing, cancellation, output collision protection and inspection/remux UI access. These are 78 explicitly counted Rust and instrumentation tests; the separately successful Gradle unit-test task is not included in that count.

FFmpeg/media JNI and Rust JNI built for ARM64 and x86_64. Android debug assembly, `testDebugUnitTest` and `lintDebug` passed. APK inspection confirmed `hori_jni`, `hori_media`, `avcodec`, `avformat`, `avutil`, `swresample` and `swscale` for both ABIs and the FFmpeg LGPL license asset. The run published `Hori-Tools-debug-517fc85d87aaf39ffc094a482ebc50dcd195ed8b`, Android test reports and FFmpeg source/relink artifacts.

PR #9 had already merged before these remaining corrections were published in PR #10. The verified code fixes fixture generation (exact 1.001-second start, 2.002-second duration and 60 frames, checked with ffprobe), Compose lazy-list scrolling and SAF cleanup error feedback. This evidence update changes documentation only and skips duplicate CI; the tested code SHA remains the one above.

This is a verified implementation milestone, not completion of the entire Stage 6-7 specification. Format/codec and workflow limitations in AUDIO.md and MEDIA.md remain applicable. Emulator evidence does not establish compatibility with every physical device. Stages 8+ remain outside this work block; no signed release or complete release pipeline is claimed.