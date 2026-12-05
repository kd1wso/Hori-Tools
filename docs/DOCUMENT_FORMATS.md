# Offline document conversions (Stage 4 subset)

Only executable routes are advertised. All run on bytes using pure Rust without subprocesses, network access or filesystem archive extraction.

| ID | Input MIME | Output MIME | Behavior |
| --- | --- | --- | --- |
| `text.html` | `text/plain` | `text/html` | Existing escaped UTF-8 preformatted HTML document |
| `markdown.html` | `text/markdown` | `text/html` | CommonMark HTML fragment, tables and strikethrough; raw HTML escaped |
| `html.text` | `text/html` | `text/plain` | HTML5 parsing, readable text wrapped to 80 columns |
| `docx.text` | `application/vnd.openxmlformats-officedocument.wordprocessingml.document` | `text/plain` | Transitional WordprocessingML main body runs, paragraphs, tabs and breaks |
| `odt.text` | `application/vnd.oasis.opendocument.text` | `text/plain` | Main office:text paragraphs, headings, spans, explicit spaces/tabs/breaks |
| `text.docx` | `text/plain` | `application/vnd.openxmlformats-officedocument.wordprocessingml.document` | Minimal OOXML package, preserved spaces/tabs, one paragraph per line |

Extraction is lossy. Paragraphs terminate with LF; table cells follow document order as paragraphs. Headers, footers, images, tracked-change semantics, embedded objects, footnotes, styling and page layout are not reconstructed. ODT annotations nested in paragraphs can appear inline. DOCX strict namespaces are unsupported. ZIP routes require the selected part and correct root/body namespaces, not full OPC/ODF conformance. Unused parts are not decompressed or CRC-validated. Extensions never authorize conversion.

Markdown output is not a general HTML sanitizer: raw markup is escaped, but link/image URLs remain. Rendering applications must enforce their own URL policy and network restrictions. Conversion does not fetch resources. HTML-to-text uses html2text's readable link/list/table conventions, not browser layout.

## Bounds and errors

- Engine hard caps remain 64 MiB. Markdown/HTML source is additionally capped at 4 MiB; TXT-to-DOCX source at 1 MiB.
- ZIP permits at most 1024 entries and 64 MiB total declared expansion. Duplicate names are rejected. Selected XML has an 8 MiB declared and actual read cap; cancellation is checked every 8 KiB. No entry paths reach the filesystem.
- XML must be UTF-8. All DTDs, including empty ones, are rejected; external entities are never resolved. Parsing allows at most 200,000 nodes; extraction allows at most 128 nested nodes. Explicit ODT spaces are limited to 1–4096 per element. Cancellation cannot interrupt a parser call.
- Encrypted ZIP entries return `UnsupportedContent`. Corrupt ZIP/XML, selected-part CRC errors, missing parts, wrong namespaces and invalid UTF-8 return `InvalidInput`. Expansion/count/depth limits return `InputLimit`. Engine output limits and cleanup apply.
- OLE-based encrypted Office files fail the engine content gate with `UnsupportedContent`.

TXT-to-DOCX uses fixed-order stored entries and ZIP epoch timestamps (1980-01-01), no random IDs or clock metadata. This supports exact replay validation. CRLF/CR normalize to LF; extraction adds paragraph-ending LF, including a trailing empty paragraph.

Dependencies: pulldown-cmark 0.13 (HTML only), html2text 0.14, roxmltree 0.20, zip 2.4 (default features disabled; deflate only). Parent CI must validate Rust 1.95 formatting, tests and Android compilation. No local builds were performed.

Tests generate real deflated archives, inspect generated DOCX XML, check deterministic Unicode round trips, and exercise DTDs, malformed XML, namespaces, corrupt ZIP signatures, encryption flags, compressed bombs, entry counts and depth. Parent must update the engine's existing exact capability-list test with the five new IDs immediately after `text.html`.

Remaining Stage 4 coverage: PDF text/rendering/creation, legacy DOC, RTF, spreadsheets, presentations, ebooks, complete OOXML/ODF relationship validation and layout-preserving export. These are not advertised.
