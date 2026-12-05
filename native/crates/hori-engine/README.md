# Hori engine

Android-independent synchronous conversion API. `engine_info()` retains protocolVersion,
engineVersion and capabilities. IDs: `text.html`, `json.pretty`, `json.minify`.
Images, audio, video and archives intentionally register no conversions.
Signature recognition does not imply conversion support.

`ConversionEngine::convert` accepts a serde `ConversionRequest` (converterId, input,
output, optional limits), a clonable `CancellationToken`, and a synchronous progress
callback. Results and structured errors are serde values; callers choose the wire
envelope. Input/output are filesystem paths; the caller owns access authorization.
Limits default to 64 MiB each and may only be reduced. Zero limits are valid.

Text is UTF-8 with an optional initial BOM, excludes binary control characters, and
is escaped into a complete HTML document. JSON parses with serde_json before output;
pretty/minify preserve exact scalar tokens (including arbitrary-precision number
spelling) and object insertion order. Duplicate decoded keys, including escaped-key
collisions and nested duplicates, are rejected. Object key escape spelling may be
normalized, without changing key values or ordering. Nesting is capped at 128.
Malformed JSON fails without publication.

Input reads and output writes enforce byte limits. JSON allocates a value tree,
so byte limits are not a strict total heap limit. Cancellation is cooperative at read,
conversion and publication checkpoints and every output write; parsing itself is not
interruptible within individual serde parsing calls. Recursive parsing checks cancellation
between values. Progress includes a Validating stage before publication.
Callbacks run on the calling thread and should not panic or block. Complete runs
after publication; cancellation then does not roll back the output.

Output validation reads the temporary file in bounded, cancellable chunks and compares
every byte with the converter serialization through a common comparison writer.
Validation re-parses JSON and checks cancellation on comparison writes; it does not
allocate another serialized output. Any mismatch fails with InvalidOutput and cleanup.

Output parents must exist. A same-directory tempfile is synced then published with
persist_noclobber; existing paths (including symlinks) are never overwritten,
including creation races. Errors drop temporary files. Atomic publication assumes a
filesystem supporting tempfile's no-clobber operation. This is not a crash-durable
transaction: the parent directory is not fsynced, and process termination or filesystem
cleanup failure can leave a temporary file. Hostile concurrent input path replacement
is outside the API's filesystem trust model. No JNI changes are included.

Integration: regenerate workspace Cargo.lock for tempfile, then run Rust 1.95
cargo fmt --all -- --check and cargo test -p hori-engine in parent CI.
