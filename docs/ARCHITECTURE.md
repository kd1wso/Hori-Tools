# Architecture and build contract

Hori Tools is an offline Android application. Minimum Android API is 26; compile and target API are 36. ARM64 is the primary ABI. The foundation uses JDK 21 with JVM bytecode target 17, Gradle 8.13, AGP 8.10.1, Kotlin 2.1.21, Rust 1.95.0 and NDK 28.2.13676358.

## Module responsibilities

- `app`: Android entry point and Compose presentation. Native calls run on the IO dispatcher.
- `core:model`: shared Kotlin models and centralized error categories.
- `core:nativebridge`: library loading and the JNI boundary. Consumer keep rules preserve native symbol names.
- `native/crates/hori-engine`: platform-independent format capabilities and processing logic.
- `native/crates/hori-jni`: JNI adapter. Panics are caught before returning through JNI; local Java references are scoped to the call.

The initial metadata call owns no persistent native handles and retains no Android component references. Future conversion calls must use explicit per-job lifetimes, cancellation and bounded IO. Content URIs must be handled through Android SAF; never treat them as filesystem paths.

## Build and verification

GitHub Actions installs the specified SDK/NDK, checks Rust formatting, runs Clippy and Rust tests, cross-compiles ARM64, places the library in the bridge module's `jniLibs`, then builds and lints the debug application. The APK is inspected for the actual native library before upload. Debug requires no signing secrets. Release signing and release workflows are still pending.

Production code uses `com.horitools` packages, explicit module dependencies, Kotlin official formatting and rustfmt. Do not register a capability until real conversion and output-validation tests exist. The initial empty capability list is intentional.

## Current limitations

This is an incomplete foundation, not a released converter. Domain/data modules, Room, SAF workflow, complete dependency injection, typed JNI error responses, conversion execution, tests on Android devices, Gradle wrapper and release automation remain to be implemented. Successful compilation alone is not evidence of device compatibility.