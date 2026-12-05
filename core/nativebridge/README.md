# Native bridge (protocol 1)

Call `val bridge = NativeBridge()` then `bridge.initialize()` from a coroutine.
Initialization returns typed capabilities; select a converter by its advertised ID.
`bridge.convert(ConversionRequest(id, inputPath, outputPath)) { progress -> ... }`
returns `ConversionOutcome.Success` or `ConversionOutcome.Failure`. Paths refer to
app-accessible regular files; copy SAF content into app storage before calling.
The output parent must exist and the destination must not exist.

Conversion and initialization execute on `Dispatchers.IO`. Progress is synchronous
on the conversion worker; dispatch UI updates to Main, keep callbacks short, and
do not synchronously wait for shutdown from a callback. A listener exception stops
conversion and becomes `CALLBACK_FAILED`. Callbacks at COMPLETE run after publication;
a failure or cancellation at that point can leave a successfully published output.
Cancellation of the calling coroutine signals the native token while JNI is still
running. The coroutine finishes only after JNI returns and its finally releases
ownership. Cancellation remains cooperative during bounded engine parsing.

`shutdown()` closes admission, cancels this instance's active requests, and waits
for all native handles to be released in a non-cancellable IO context. Other bridge
instances are unaffected. Initialization is idempotent while open; after shutdown,
reinitialize only once draining completes. Admission races are serialized: an
already admitted request is cancelled, and a later request is rejected. Native
library loading is process-wide and deliberately never unloaded. The synchronous
`engineInfo(): String` remains compatible with the current MainActivity.

JNI job handles are positive, opaque, monotonically allocated and single-use for
convert. Create owns a registry entry, convert borrows a shared owner, cancel signals
its token, release cancels and removes registry ownership. Cancel/release of stale
handles are no-ops; stale convert and repeated convert return typed failures. Kotlin
always releases in finally. No JNI global references, Android contexts, or Java VM
attachments are retained. Each callback uses a bounded JNI local frame. Every native
entry contains Rust unwinding; native conversion panic returns an internal error,
and allocation/entry failures throw IllegalStateException. VM abort and allocation
abort are not recoverable by catch_unwind.

Validation pending GitHub Actions: `cargo fmt --all --check`, workspace clippy and
tests, Android assembly/lint, and `:core:nativebridge:connectedDebugAndroidTest`.
Instrumentation needs libhori_jni.so packaged in this module's jniLibs for the device
ABI (existing pipeline only builds arm64-v8a). Tests exercise conversion, concurrency,
cancellation while JNI is blocked, malformed/stale handles, errors and listener
exceptions. The parent integration owns CI wiring. No local builds were run.
