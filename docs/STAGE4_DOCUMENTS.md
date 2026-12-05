# Stage 4 document subsystem

The portable Rust API is `modules::documents::convert_document(id, input, options, cancel)` and the writer adapter is `run_route(id, input, output, cancel, options)`. `DocumentOutput` contains bytes and fidelity warnings. No shell, network, desktop Office or external font installation is used. Existing registry routes use default options; the integrating parent owns JNI/request option plumbing.

## Implemented routes and fidelity

| Routes | Actual behavior |
| --- | --- |
| text.html | Escaped UTF-8 text in a preformatted HTML document; legacy output retained |
| text.docx | Unicode paragraph text in a real DOCX ZIP package |
| markdown.html / markdown.docx | Heading, paragraph, flat list and table structure; inline styling, links, images and raw HTML attributes discarded |
| html.text | Inert HTML parse to paragraph/heading/list/table text; no CSS layout or resource fetching |
| rtf.text | ANSI CP1252 and Unicode RTF escapes; text only; binary objects rejected |
| docx.text / docx.html / docx.odt / docx.rtf | Text/structural export; headings, paragraphs and tables; lists become flattened bullet text |
| odt.text / odt.html / odt.docx | Text/structural export; headings, paragraphs, flat lists and tables |
| text.pdf / markdown.pdf / html.pdf / docx.pdf / odt.pdf | Paginated text reflow using PDF Courier; not Office/browser rendering |
| pdf.text / pdf.html | Embedded text extraction, optional page selection; no OCR or layout reconstruction |
| pdf.pages | Retains selected page content; does not guarantee valid document-level forms/outlines/signatures; not redaction |
| pdf.metadata | Page count, PDF version and string Info dictionary values; does not extract XMP |
| xlsx.csv / xlsx.html / xlsx.pdf | Selected sheet cached values; PDF is tab-separated text reflow |
| ods.csv / ods.xlsx | Cached values; XLSX writes all sheets, with numeric and boolean cells retained |

All outputs are genuine serialized formats, never extension renames. UTF-8 and BOM-marked UTF-16 are accepted by new text routes. Outputs normalize to UTF-8 or the destination's Unicode encoding; original byte encoding is not retained. Legacy text.html remains UTF-8 only. PDF creation rejects characters outside Windows-1252 rather than replacing them. Missing device fonts therefore do not affect results; embedded Unicode fonts and font substitution are future work. Office XML output does not preserve images, drawings, headers/footers, comments, tracked changes, equations, styles, page breaks or original pagination. Tabs/newlines and repeated whitespace may be simplified by Office consumers. HTML output is reconstructed and cannot execute source scripts or load source resources. Spreadsheet formulas use cached values, are not recalculated, and are not retained in XLSX. CSV values are preserved without spreadsheet-formula sanitization; treat untrusted CSV appropriately when opening in a spreadsheet application.

## Options

`DocumentOptions` is serde camelCase, rejects unknown fields and has defaults: `pages: []`, `pageWidthPt: 595`, `pageHeightPt: 842`, `marginPt: 48`, `sheetIndex: 0`. PDF pages are one-based, existing, unique and ascending; empty selects all. Sheet indices are zero-based. Page dimensions must be finite and within 72-14400 points, with valid margins. Page selection on non-PDF routes is rejected.

## Explicitly unavailable

DOC?DOCX, PPTX?PDF/images, ODP?PDF, and PDF?images need an additional Android-compatible Office/layout or PDF raster engine. They are not advertised as supported and return UnsupportedConversion. Scanned PDFs require OCR. Password-protected PDFs and encrypted Office packages are rejected; no password bypass is attempted. Full-fidelity Office rendering and image preservation are not implemented.

## Limits and tests

Input/output hard caps remain 64 MiB; package XML members are capped at 16 MiB, package entries at 10,000, spreadsheet declared expansion at 64 MiB, cells at 250,000, PDF pages at 2,000 and RTF nesting at 256. ZIP entries are read in memory, never extracted to paths. Parsers are bounded but not streaming or preemptible inside dependency parsing; a future hostile-file sandbox should impose CPU/memory budgets. PDF compressed-stream expansion depends on lopdf and is not fully bounded. Spreadsheet worksheet cell references/dimensions and repeated ODS row/column products are preflighted before parsing; sparse worksheets exceeding the allocation cap are rejected.

The document integration tests generate actual DOCX/ODT/ODS/XLSX/PDF containers and RTF/HTML/Markdown bytes, parse outputs independently, exercise every route, determinism, corruption, encryption markers, Unicode roundtrips, invalid pages, page sizes, unsupported engines and cancellation. These are synthetic real-format fixtures, not a broad third-party Office conformance corpus. Tests/builds run only on GitHub Actions.

Dependencies added in engine Cargo.toml: zip =2.4.2 (deflate only; pinned for calamine compatibility), roxmltree 0.20, pulldown-cmark 0.12, scraper 0.22, lopdf 0.34 (nom_parser), calamine 0.26, rust_xlsxwriter 0.79, encoding_rs 0.8. The generated lockfile must be integrated with concurrent image dependencies. Temporary `document-maintenance.yml` has contents:write only in its branch-guarded preparation job, generates lockfile/rustfmt on hosted runners, then runs unchanged strict Rust checks. Remove this maintenance workflow after integration; CI is not weakened.