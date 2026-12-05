# Shared Android media backend (Stages 6-7, partial)

`MediaBackend` in `core/nativebridge` calls a separate `libhori_media.so` through JNI. It links FFmpeg's **shared** libraries; it does not run an Android executable, shell, or subprocess. Rust's deterministic byte-oriented conversion registry remains separate. Calling the Rust registry does not automatically invoke this backend. This is a usable programmatic Android API, not yet a media settings screen or persisted batch queue.

## Supported operations

* Decode FFmpeg-supported local MP3/WAV/FLAC/AAC/M4A/Ogg/Opus/WMA/AIFF/ALAC audio, including an explicitly selected audio stream extracted from a video.
* Encode WAV (PCM16 LE), AIFF (PCM16 BE), FLAC, AAC/ADTS, AAC/M4A, ALAC/M4A. Resample to 8/16/22.05/32/44.1/48/96 kHz; mono/stereo downmix; AAC bitrate 32-320 kbps. Individual codec/rate limitations fail explicitly. MP3, Vorbis, Opus, WMA encoding are not offered.
* Remux all audio/video streams to MP4/MKV/MOV/AVI/WebM/TS without re-encoding. Target must support **every** codec; subtitle/data/attachment streams cause rejection instead of silent loss. This does not turn arbitrary video codecs into H.264 or VP9. Timestamps are rescaled, preserving relative A/V timing.
* Re-encode one video stream to MP4 with software MPEG-4 Part 2 (not H.264), YUV420P, explicit even width 2–1920 / height 2–1080, target bitrate 64,000–20,000,000 bit/s and integer constant frame rate 1–60. Frames are scaled to the requested dimensions; callers must choose dimensions matching the intended aspect ratio. Frame duplication/drop follows source timestamps. All AAC audio streams are copied with their timestamps; unsupported audio, multiple video streams, subtitles/data/attachments, rotation, interlacing, HDR and non-square pixels are rejected rather than silently discarded or misrepresented. No audio transcoding is performed by this operation. This initial encoder accepts decoded limited-range 8-bit YUV420P only, requires known video start/duration and a nonnegative start, rejects chapters/program maps and parameter changes, and rejects timestamp gaps or final frame holds longer than ten seconds. Container/decoder combinations that do not supply this timing fail explicitly; the listed remux containers are not a promise that all are accepted for re-encoding.
* Decode the first available video frame to an aspect-preserving JPEG thumbnail, at most 1280 pixels wide. Rotation metadata is not applied.
* Inspect container, duration, stream codecs, dimensions, video frame-rate numerator/denominator, stream bitrate, audio sample rates/channels and container tags. Unknown duration is -1. Metadata copying is best effort and container-dependent; this is not a full ID3 editor.

Lossy AAC/M4A requires explicit `acceptLossy=true` in typed settings. The caller must show the selected format, bitrate, sample rate and channel settings before obtaining that consent. Quality presets select bitrate; estimated output size is approximate, and lossless compressed size is deliberately unknown. PCM output is 16-bit: conversion from higher precision is not bit-exact.

## Usage

```kotlin
withContext(Dispatchers.IO) {
    MediaBackend.newJob().use { job ->
        val info = job.inspect(privateInputFile)
        job.convertAudio(privateInputFile, newPrivateOutputFile,
            MediaBackend.AudioSettings(MediaBackend.AudioFormat.FLAC,
                sampleRate = 48000, channels = 2))
    }
}
```

For video encoding use `job.transcodeVideo(input, output, MediaBackend.VideoSettings(width = 1280, height = 720, bitrate = 2_000_000, fps = 30, acceptLossy = true))`. The caller must display MP4/MPEG-4, dimensions, target bitrate and FPS before accepting lossy output. Bitrate is an encoder target, not a guarantee of file size or measured average bitrate, especially for short/simple clips. The software encoder has no hardware acceleration. CFR conversion quantizes video timing to the output frame grid while retaining the audio timeline; this is not a guarantee of sample-exact synchronization for every source.

For remux use `job.remux(input, output, MediaBackend.Container.MKV)`; for thumbnail use `job.thumbnail(input, output)`. Poll `progressPercent` from another thread; `cancel()` is thread-safe and cooperatively interrupts packet processing and FFmpeg I/O. Progress is timestamp-based and approximate; unknown duration stays zero until completion. Jobs are single-use for conversion and must be closed. Coroutine cancellation should call `job.cancel()`; blocking JNI does not itself observe coroutine state. A caller may sequence jobs for batch work but there is no shared batch API yet.

SAF callers must first copy content URIs into app-private files, and export only completed results. Input is limited to regular files <=512 MiB, <=32 streams, known duration <=6 hours, <=8192 dimensions / 32 megapixels and <=192 kHz / 8 channels. Custom AVIO bounds input reads to the initially opened regular file size and output writes to 1 GiB, including trailer writes. The initial input descriptor is retained; final-component symlinks and nonregular inputs are rejected. These are resource bounds, not a security sandbox; decoder CPU cost varies, unknown durations cannot be prevalidated, and callers should cancel long jobs. Network protocols are compiled out; the demuxer whitelist excludes playlists/concatenation. Input and temporary output directories must be trusted app-private storage.

Output is written to a unique sibling temporary file. Completion uses atomic `renameat2(RENAME_NOREPLACE)` to publish without replacing an existing path. Existing outputs are preserved. Failures and cancellation remove temporaries. Kernels/filesystems without this operation fail safely (hence private staging before SAF export). Remux preserves A/V timing; audio extraction intentionally creates a standalone timeline starting at zero.

## Build and licensing

Actions builds FFmpeg n7.1.3 from immutable source commit `f46e514491172d15bd74b4abb1814cd2f05a763e` using Android NDK 28.2.13676358 for Android API26 arm64-v8a and x86_64. `native/media/build-android.sh` is the reproducible configure recipe. No precompiled third-party FFmpeg package is trusted. GPL, nonfree, external auto-detected libraries, network, command-line programs, filters/devices are disabled. The build uses LGPL shared FFmpeg libraries and 16 KiB linker page alignment. FFmpeg license texts, source reference and notices are included as APK assets in `licenses/ffmpeg/`. Actions publishes exact source, build configuration and JNI source/recipe as `FFmpeg-source-and-relink-*`; retain and distribute that artifact alongside APK releases so recipients can rebuild/replace LGPL components. Release distributors must preserve applicable LGPL notices and replacement/relink rights, including when signing or distributing modified APKs. No claim is made that a patent license is supplied.

Android emulator tests are configured to exercise actual JNI library loading (passing status must be checked in Actions), generated PCM -> every advertised audio encoder -> PCM, sample rates, channel counts, duration, nonempty decoded signal, no-overwrite, cancellation before conversion, malformed input, lossy opt-in, two-stream video remux, audio extraction, and JPEG thumbnail magic. Video fixtures are generated on Actions using host FFmpeg only; Android conversion never launches host tools. CI verifies both ABIs' native libraries in the APK. Video transcoding regressions additionally decode video/audio tracks through Android MediaCodec to EOS, check dimensions, frame cadence/count/duration at 6/12/17/24 FPS, compare copied AAC packet bytes/timestamps, exercise B-frame input with delayed audio and video-only input, and verify invalid settings, pre-cancellation, existing-output preservation and temporary cleanup. CI uploads Android test result reports on success and failure. These tests do not establish perceptual fidelity or every input codec/container combination. Nonzero video start (as distinct from delayed audio), rejection of every unsupported stream combination, cancellation during active encoding, pixel-content scaling fidelity and physical ARM64 device playback remain unverified; pre-cancellation and emulator decoding are narrower checks.

## Not yet implemented

H.264/H.265/VP9/AV1 encoders, general video transcoding with audio re-encoding, animated GIF, arbitrary frame export/timestamps, trim/merge, subtitle conversion, normalization, robust ID3 editing/artwork, media UI/history/batch orchestration, arbitrary codecs, device hardware acceleration, and mid-decode cancellation latency guarantees remain unavailable. Stages 6 and 7 must not be marked complete based on this backend.
