use hori_engine::modules::documents::{convert_document, inspect_pdf, DocumentOptions};
use hori_engine::{CancellationToken, ErrorCode};
use std::io::{Cursor, Write};
fn convert(id: &str, input: &[u8]) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("misleading.bin");
    let output = dir.path().join("result");
    std::fs::write(&source, input).unwrap();
    let request = hori_engine::ConversionRequest {
        converter_id: id.into(),
        input: source,
        output: output.clone(),
        limits: Default::default(),
        options: Default::default(),
    };
    hori_engine::ConversionEngine::new()
        .convert(&request, &CancellationToken::default(), |_| {})
        .unwrap_or_else(|error| panic!("{id}: {error}"));
    std::fs::read(output).unwrap()
}
fn package(files: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}
fn ods() -> Vec<u8> {
    package(&[
        ("mimetype", "application/vnd.oasis.opendocument.spreadsheet"),
        ("META-INF/manifest.xml", "<manifest/>"),
        (
            "content.xml",
            r#"<?xml version="1.0"?><office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" office:version="1.2"><office:body><office:spreadsheet><table:table table:name="Sales"><table:table-row><table:table-cell office:value-type="string"><text:p>Name</text:p></table:table-cell><table:table-cell office:value-type="string"><text:p>Value</text:p></table:table-cell></table:table-row><table:table-row><table:table-cell office:value-type="string"><text:p>A, B</text:p></table:table-cell><table:table-cell office:value-type="float" office:value="12.5"><text:p>12.5</text:p></table:table-cell></table:table-row></table:table></office:spreadsheet></office:body></office:document-content>"#,
        ),
    ])
}
#[test]
fn text_html_escapes_markup() {
    let out = String::from_utf8(convert("text.html", b"<script>&\"'")).unwrap();
    assert!(out.contains("&lt;script&gt;&amp;&quot;&#39;"));
}
#[test]
fn markdown_structure_and_office_roundtrips() {
    let source =
        b"# Heading\n\nParagraph\n\n- First\n- Second\n\n| A | B |\n|---|---|\n| 1 | 2 |\n";
    let html = String::from_utf8(convert("markdown.html", source)).unwrap();
    assert!(html.contains("<h1>Heading</h1>"));
    assert!(html.contains("<table>"));
    assert!(html.contains("<ul>"));
    let docx = convert("markdown.docx", source);
    let odt = convert("docx.odt", &docx);
    let back = convert("odt.docx", &odt);
    for (id, input) in [
        ("docx.text", &docx),
        ("odt.text", &odt),
        ("docx.text", &back),
    ] {
        let text = String::from_utf8(convert(id, input)).unwrap();
        assert!(text.contains("Heading"));
        assert!(text.contains("First"));
        assert!(text.contains('2'));
    }
    assert!(String::from_utf8(convert("docx.html", &docx))
        .unwrap()
        .contains("<h1>"));
    assert!(String::from_utf8(convert("odt.html", &odt))
        .unwrap()
        .contains("<table>"));
}
#[test]
fn unicode_and_bom_survive_docx() {
    let source = "\u{41f}\u{440}\u{438}\u{432}\u{435}\u{442} \u{4e16}\u{754c} \u{1f600}";
    let docx = convert("text.docx", source.as_bytes());
    assert!(String::from_utf8(convert("docx.text", &docx))
        .unwrap()
        .contains(source));
    let rtf = convert("docx.rtf", &docx);
    assert!(String::from_utf8(convert("rtf.text", &rtf))
        .unwrap()
        .contains(source));
    let mut utf16 = vec![0xff, 0xfe];
    for unit in source.encode_utf16() {
        utf16.extend(unit.to_le_bytes());
    }
    assert_eq!(docx, convert("text.docx", &utf16));
}
#[test]
fn pdf_pagination_selection_and_metadata() {
    let source = (0..150).map(|i| format!("Line {i}\n")).collect::<String>();
    let bytes = convert("text.pdf", source.as_bytes());
    assert_eq!(bytes, convert("text.pdf", source.as_bytes()));
    assert!(inspect_pdf(&bytes).unwrap().pages >= 3);
    let options = DocumentOptions {
        pages: vec![2],
        ..Default::default()
    };
    let output =
        convert_document("pdf.pages", &bytes, &options, &CancellationToken::default()).unwrap();
    assert_eq!(inspect_pdf(&output.bytes).unwrap().pages, 1);
    let text = String::from_utf8(convert("pdf.text", &bytes)).unwrap();
    assert!(text.contains("Line 0"));
    assert!(text.contains("Line 149"));
    assert!(String::from_utf8(convert("pdf.html", &bytes))
        .unwrap()
        .contains("Line 0"));
    let metadata: serde_json::Value =
        serde_json::from_slice(&convert("pdf.metadata", &bytes)).unwrap();
    assert!(metadata["pages"].as_u64().unwrap() >= 3);
    for pages in [vec![0], vec![999], vec![2, 1], vec![1, 1]] {
        let options = DocumentOptions {
            pages,
            ..Default::default()
        };
        assert_eq!(
            convert_document("pdf.pages", &bytes, &options, &CancellationToken::default())
                .unwrap_err()
                .code,
            ErrorCode::InvalidRequest
        );
    }
}
#[test]
fn all_textual_pdf_routes_create_real_pdf() {
    let docx = convert("text.docx", b"Hello world");
    let odt = convert("docx.odt", &docx);
    for (id, source) in [
        ("docx.pdf", docx.as_slice()),
        ("odt.pdf", odt.as_slice()),
        ("html.pdf", b"<h1>Hello</h1>"),
        ("markdown.pdf", b"# Hello"),
    ] {
        let output = convert(id, source);
        assert_eq!(inspect_pdf(&output).unwrap().pages, 1);
        assert!(String::from_utf8(convert("pdf.text", &output))
            .unwrap()
            .contains("Hello"));
    }
}
#[test]
fn unsupported_fonts_and_renderers_are_explicit() {
    let error = convert_document(
        "text.pdf",
        "\u{4e16}\u{754c}".as_bytes(),
        &DocumentOptions::default(),
        &CancellationToken::default(),
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::UnsupportedConversion);
    for id in ["pdf.png", "pptx.pdf", "pptx.png", "odp.pdf", "doc.docx"] {
        assert_eq!(
            convert_document(
                id,
                b"test",
                &DocumentOptions::default(),
                &CancellationToken::default()
            )
            .unwrap_err()
            .code,
            ErrorCode::UnsupportedConversion
        );
    }
}
#[test]
fn spreadsheets_preserve_values_and_quote_csv() {
    let ods = ods();
    let csv = String::from_utf8(convert("ods.csv", &ods)).unwrap();
    assert!(csv.contains("\"A, B\",12.5"));
    let xlsx = convert("ods.xlsx", &ods);
    assert_eq!(xlsx, convert("ods.xlsx", &ods));
    assert_eq!(convert("xlsx.csv", &xlsx), csv.as_bytes());
    assert!(String::from_utf8(convert("xlsx.html", &xlsx))
        .unwrap()
        .contains("<table>"));
    assert_eq!(inspect_pdf(&convert("xlsx.pdf", &xlsx)).unwrap().pages, 1);
    let options = DocumentOptions {
        sheet_index: 99,
        ..Default::default()
    };
    assert_eq!(
        convert_document("xlsx.csv", &xlsx, &options, &CancellationToken::default())
            .unwrap_err()
            .code,
        ErrorCode::InvalidRequest
    );
}
#[test]
fn corrupted_and_password_marked_documents_fail() {
    for (id, input) in [
        ("pdf.text", b"%PDF-broken".as_slice()),
        ("docx.text", b"PK broken"),
        ("odt.text", b"wrong"),
        ("rtf.text", b"{\\rtf1 unclosed"),
        ("text.docx", b"\xff\x00"),
        ("rtf.text", b"{\\rtf1\\bin4 abcd}"),
    ] {
        assert!(
            convert_document(
                id,
                input,
                &DocumentOptions::default(),
                &CancellationToken::default()
            )
            .is_err(),
            "{id}"
        );
    }
    let encrypted = package(&[
        ("mimetype", "application/vnd.oasis.opendocument.text"),
        (
            "META-INF/manifest.xml",
            "<manifest><encryption-data/></manifest>",
        ),
        ("content.xml", "<office/>"),
    ]);
    assert_eq!(
        convert_document(
            "odt.text",
            &encrypted,
            &DocumentOptions::default(),
            &CancellationToken::default()
        )
        .unwrap_err()
        .code,
        ErrorCode::UnsupportedConversion
    );
}
#[test]
fn html_is_inert_and_text_is_unescaped() {
    let html = b"<h1>A &amp; B</h1><p>Body</p><script>alert(1)</script>";
    let text = String::from_utf8(convert("html.text", html)).unwrap();
    assert!(text.contains("A & B"));
    assert!(!text.contains("alert"));
}
#[test]
fn page_options_and_cancellation_are_checked() {
    let options = DocumentOptions {
        page_width_pt: f32::NAN,
        ..Default::default()
    };
    assert_eq!(
        convert_document("text.pdf", b"text", &options, &CancellationToken::default())
            .unwrap_err()
            .code,
        ErrorCode::InvalidRequest
    );
    let token = CancellationToken::default();
    token.cancel();
    assert_eq!(
        convert_document("text.docx", b"text", &DocumentOptions::default(), &token)
            .unwrap_err()
            .code,
        ErrorCode::Cancelled
    );
    let options = DocumentOptions {
        page_width_pt: 300.0,
        page_height_pt: 400.0,
        margin_pt: 30.0,
        ..Default::default()
    };
    let output = convert_document(
        "text.pdf",
        b"Hello",
        &options,
        &CancellationToken::default(),
    )
    .unwrap();
    let pdf = lopdf::Document::load_mem(&output.bytes).unwrap();
    let page = *pdf.get_pages().values().next().unwrap();
    let media = pdf
        .get_dictionary(page)
        .unwrap()
        .get(b"MediaBox")
        .unwrap()
        .as_array()
        .unwrap();
    assert_eq!(media[2].as_float().unwrap(), 300.0);
}
#[test]
fn generated_office_xml_is_well_formed() {
    let bytes = convert("text.docx", b"< & > \" '");
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("word/document.xml").unwrap(), &mut xml)
        .unwrap();
    roxmltree::Document::parse(&xml).unwrap();
}
#[test]
fn html_line_breaks_and_nested_scripts_are_inert() {
    let text = String::from_utf8(convert(
        "html.text",
        b"<p>One<br>Two<script>bad()</script></p>",
    ))
    .unwrap();
    assert!(text.contains("One\nTwo"));
    assert!(!text.contains("bad"));
}
#[test]
fn spreadsheet_sparse_allocation_is_rejected() {
    let mut workbook = rust_xlsxwriter::Workbook::new();
    workbook
        .add_worksheet()
        .write_string(999_999, 10, "boom")
        .unwrap();
    let input = workbook.save_to_buffer().unwrap();
    assert_eq!(
        convert_document(
            "xlsx.csv",
            &input,
            &DocumentOptions::default(),
            &CancellationToken::default()
        )
        .unwrap_err()
        .code,
        ErrorCode::InvalidInput
    );
}
#[test]
fn html_mixed_direct_and_block_text_keeps_order() {
    let input = b"Before <em>inline</em><p>Paragraph <span>text</span><script>badScript</script><style>badStyle</style></p>Between<div>Wrapper <b>bold</b><h2>Heading</h2>Tail</div>After<br>End";
    let text = String::from_utf8(convert("html.text", input)).unwrap();
    assert_eq!(
        text,
        "Before inline\nParagraph text\nBetween\nWrapper bold\nHeading\nTail\nAfter\nEnd\n"
    );
    let pdf = convert("html.pdf", input);
    let extracted = String::from_utf8(convert("pdf.text", &pdf)).unwrap();
    for expected in [
        "Before",
        "Paragraph",
        "Between",
        "Wrapper",
        "Heading",
        "Tail",
        "After",
        "End",
    ] {
        assert!(extracted.contains(expected), "Missing {expected}");
    }
    assert!(!extracted.contains("badScript"));
    assert!(!extracted.contains("badStyle"));
}
#[test]
fn markdown_raw_html_keeps_mixed_text_and_inert_content() {
    let input = b"# Title\n\n<div>Before <em>inline</em><p>Block<script>badScript</script><style>badStyle</style></p>After</div>\n";
    let html = String::from_utf8(convert("markdown.html", input)).unwrap();
    assert!(html.contains("<h1>Title</h1>"));
    assert!(html.contains("<p>Before inline</p>"));
    assert!(html.contains("<p>Block</p>"));
    assert!(html.contains("<p>After</p>"));
    assert!(!html.contains("badScript"));
    assert!(!html.contains("badStyle"));
    let docx = convert("markdown.docx", input);
    let text = String::from_utf8(convert("docx.text", &docx)).unwrap();
    for expected in ["Title", "Before inline", "Block", "After"] {
        assert!(text.contains(expected));
    }
}
