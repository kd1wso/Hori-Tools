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
pretty/minify preserve values, not lexical representation, object order, duplicate
keys or arbitrary precision number spelling. Malformed JSON fails without publication.
The parser's default recursion limit remains enabled.

Input reads and output writes enforce byte limits. JSON allocates a value tree,
so byte limits are not a strict total heap limit. Cancellation is cooperative at read,
conversion and publication checkpoints and every output write; parsing itself is not
interruptible. Progress reports reading bytes and conversion/commit/completion stages.
Callbacks run on the calling thread and should not panic or block. Complete runs
after publication; cancellation then does not roll back the output.

Output parents must exist. A same-directory tempfile is synced then published with
persist_noclobber; existing paths (including symlinks) are never overwritten,
including creation races. Errors drop temporary files. Atomic publication assumes a
filesystem supporting tempfile's no-clobber operation. This is not a crash-durable
transaction: the parent directory is not fsynced, and process termination or filesystem
cleanup failure can leave a temporary file. Hostile concurrent input path replacement
is outside the API's filesystem trust model. No JNI changes are included.

Integration: regenerate workspace Cargo.lock for tempfile, then run Rust 1.95
cargo fmt --all -- --check and cargo test -p hori-engine in parent CI.
