# Implementation progress

The 15-stage specification is the acceptance target, not a list of completed features. All repository changes use GitHub and all builds/tests run on GitHub Actions.

## Verified foundation milestone

Commit 70d7b96a1acba995165273c9b3a88004b4290e8b passed [hosted run 47548177486](https://github.com/kd1wso/Hori-Tools/actions/runs/47548177486): Rust format/Clippy/tests, ARM64 and x86_64 JNI compilation, Android API 35 emulator JNI tests, Android debug build/unit-test tasks/lint, native-library APK inspection and APK artifact upload. Emulator success does not establish compatibility with every physical device.

The foundation includes Compose entry, model/domain/data/nativebridge modules, Room history storage and committed schema, SAF metadata reading, application dependency container, official Gradle wrapper and committed Cargo lockfile. Typed conversion requests/results/errors, per-job native ownership, cancellation and progress are integrated. Android instrumentation tests exercise concurrent jobs, stale handles, callback failure, cancellation and lifecycle recovery.

## Stage status

1. Foundation: hosted build milestone verified; full application workflow remains pending.
2. Conversion engine: initial implementation verified in the milestone above. Three routes: text.html, json.pretty, json.minify. Includes byte limits, cancellation, safe temporary output, no-overwrite publication and readback validation. JSON retains numeric tokens/object ordering and rejects duplicate keys. Full-buffer processing is bounded to 64 MiB; this is not a total heap cap or general streaming engine.
3. JNI bridge: integrated and emulator-tested in the milestone above; user-facing conversion workflow pending.
4. Document subsystem: implementation in progress on development/stage4-documents; integration and hosted verification pending.
5. Image subsystem: implementation in progress on development/stage5-images; integration and hosted verification pending.
6-10. Audio/video/archive/structured data/specialized coverage: pending. The initial JSON routes do not satisfy Stage 9.
11-13. Full file workflow, queue/history UI and design system: pending; history storage and metadata infrastructure exist.
14. Comprehensive security/performance/device QA: pending.
15. Release infrastructure: pending; debug CI exists with pinned Actions and artifact validation. No signed release or release workflow yet.

A successful foundation APK is not a completed converter application. Only report a conversion pair as tested after its hosted checks pass. Every newly integrated change requires fresh validation. Conversion capability documentation must distinguish implemented operations, fidelity limits and unavailable engines/codecs.