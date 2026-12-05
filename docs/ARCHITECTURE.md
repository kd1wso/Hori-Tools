# Architecture and build contract

Hori Tools is an offline Android application. Minimum Android API is 26; compile and target API are 36. ARM64 is the primary ABI. The build uses JDK 21 with JVM bytecode target 17, Gradle 8.13, AGP 8.10.1, Kotlin 2.1.21, Rust 1.95.0 and NDK 28.2.13676358.

## Module responsibilities

- `app`: Compose entry and application dependency container.
- `core:model` and `core:domain`: shared models and repository interfaces.
- `core:data`: Room history persistence and Android SAF metadata access.
- `core:nativebridge`: typed Kotlin protocol, off-main-thread conversion execution, native loading, progress and lifecycle ownership. Consumer rules preserve JNI names.
- `native/crates/hori-engine`: format inspection, executable capability registry, document/image/data modules and safe file conversion pipeline.
- `native/crates/hori-jni`: JSON/JNI adapter, per-job handles, cancellation, scoped callback references and panic containment.

## Conversion contract

Content is inspected from bytes, never filename extensions. Only implemented routes are advertised. The Kotlin/Rust request contains converter ID, app-accessible input/output paths, bounded IO limits and optional document or image settings. Old requests without options use defaults. Result warnings describe fidelity losses; callers must display them. SAF content URIs require copying/streaming through Android adapters and must not be passed as filesystem paths.

Conversion writes to a same-directory temporary file, reads it back and validates it, then publishes without replacing an existing destination. Validation currently repeats deterministic conversion with the same options and compares the complete output. This detects corruption but doubles conversion work, especially for AVIF. Cancellation is cooperative at IO and stage boundaries; an individual synchronous codec call cannot be preempted.

The general input/output limits are 64 MiB each. Image decoding adds fixed pixel, dimension, frame and allocation limits that callers may lower. These controls are not a hard process RSS ceiling: parsers/codecs may allocate additional working buffers. Document packages, page counts and spreadsheet expansion have separate limits. See stage documents for exact supported formats and remaining limitations.

## Build and verification

All repository edits use GitHub APIs, and all dependency generation, formatting, builds and tests execute on GitHub Actions. CI runs Rust formatting, strict Clippy and workspace tests, cross-compiles ARM64 and x86_64 JNI libraries, tests the Kotlin/Rust boundary on an API 35 emulator, then builds and lints the debug app. APK inspection checks ARM64 native packaging before artifact upload. Debug needs no signing secrets.

The foundation milestone is documented with its exact successful run in `PROGRESS.md`. New subsystem work needs fresh integrated CI evidence. A hosted native test success alone does not establish Android compatibility or a complete application workflow.

## Remaining product work

Document and image subsystems expose engine APIs and typed JNI settings. The full picker/configuration/results UI, conversion queue, background execution, broader device QA, audio/video/archive/specialized engines and signed release infrastructure remain separate stages. Unsupported codecs and document rendering features must remain explicit in capability/fidelity documentation. Never infer a complete universal converter from a successful APK build.