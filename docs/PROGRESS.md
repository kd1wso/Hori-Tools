# Implementation progress

The 15-stage specification is the acceptance target, not a list of completed features. All builds and tests run on GitHub Actions.

## Verified foundation milestone

Commit acf87c19b4f541d282c42016fa205ab9be8dc319 passed [hosted run 47546778277](https://github.com/kd1wso/Hori-Tools/actions/runs/47546778277): Rust format/Clippy/tests, ARM64 JNI compilation, Android debug build/unit-test tasks/lint, native-library APK inspection and APK artifact upload. Unit-test tasks alone do not imply Android runtime tests exist or passed. No emulator/device execution has been verified.

The foundation includes Compose entry, model/domain/data/nativebridge modules, Room history storage, SAF metadata reading, application dependency container, architecture documentation and checksum-verified official Gradle wrapper. Typed native conversion handling and user-facing file workflow remain pending. Generated Room schema and Cargo lockfile still need to be committed from hosted artifacts.

## Stage status

1. Foundation: initial build milestone verified; runtime and remaining boundary checks pending.
2. Conversion engine: initial implementation integrated in 05604e4; hosted validation pending. Three actual routes: text.html, json.pretty, json.minify. Includes byte limits, cancellation, safe temporary output, no-overwrite publication and readback validation. Fourteen regression tests are authored but not yet verified. JSON retains numeric tokens and object ordering and rejects duplicate keys. Full-buffer processing is bounded to 64 MiB; this is not a total heap cap or general streaming engine.
3. Full JNI bridge: in progress separately; integrated app still has metadata bridge only.
4-10. Broad document/image/audio/video/archive/data/specialized coverage: pending. The three initial engine routes do not satisfy those stages.
11-13. Full file workflow, queue/history UI and design system: pending; history storage and metadata infrastructure exist.
14. Comprehensive security/performance/device QA: pending.
15. Release infrastructure: pending; debug CI exists with pinned Actions and artifact validation. No signed release or release workflow yet.

A successful foundation APK is not a completed converter application. Only report a conversion pair as tested after its hosted checks pass. Every newly integrated change requires fresh validation.
