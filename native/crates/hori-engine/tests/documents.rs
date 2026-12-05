use std::fs;
use std::io::{Cursor, Read, Write};

use hori_engine::{CancellationToken, ConversionEngine, ConversionRequest, EngineError, ErrorCode, Limits};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

fn convert(bytes: &[u8], id: &str) -> Result<Vec<u8>, EngineError> {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("input.bin");
    let output = directory.path().join("output.bin");
    fs::write(&input, bytes).unwrap();
    let request = ConversionRequest { converter_id: id.into(), input, output: output.clone(), limits: Limits::default() };
    let result = ConversionEngine::new().convert(&request, &CancellationToken::default(), |_| {});
    if result.is_err() {
        assert!(!output.exists());
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    }
    result.map(|_| fs::read(output).unwrap())
}

fn package(parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in parts {
        zip.start_file(*name, SimpleFileOptions::default().compression_method(CompressionMethod::Deflated)).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn word(body: &str) -> Vec<u8> {
    let xml = format!(r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}</w:body></w:document>"#);
    package(&[("word/document.xml", xml.as_bytes())])
}

#[test]
fn markdown_and_html_preserve_unicode_and_structure() {
    let html = convert("# Привет 世界\n\n**bold** & café\n\n<script>alert(1)</script>".as_bytes(), "markdown.html").unwrap();
    let html = String::from_utf8(html).unwrap();
    assert!(html.contains("<h1>Привет 世界</h1>"));
    assert!(html.contains("<strong>bold</strong>"));
    assert!(html.contains("&lt;script&gt;"));
    assert!(!html.contains("<script>"));
    let plain = convert("<h1>Привет 世界</h1><p>A &amp; B<br>café</p>".as_bytes(), "html.text").unwrap();
    let plain = String::from_utf8(plain).unwrap();
    assert!(plain.contains("Привет 世界"));
    assert!(plain.contains("A & B"));
    assert!(plain.contains("café"));
}

#[test]
fn generated_docx_is_deterministic_and_has_valid_package_parts() {
    let source = "Привет 世界 & < >\t café\r\nSecond";
    let first = convert(source.as_bytes(), "text.docx").unwrap();
    assert_eq!(first, convert(source.as_bytes(), "text.docx").unwrap());
    let mut zip = ZipArchive::new(Cursor::new(&first)).unwrap();
    assert_eq!(zip.len(), 3);
    for name in ["[Content_Types].xml", "_rels/.rels", "word/document.xml"] {
        let mut xml = String::new();
        zip.by_name(name).unwrap().read_to_string(&mut xml).unwrap();
        roxmltree::Document::parse(&xml).unwrap();
    }
    assert_eq!(String::from_utf8(convert(&first, "docx.text").unwrap()).unwrap(), "Привет 世界 & < >\t café\nSecond\n");
}

#[test]
fn docx_extracts_runs_breaks_and_table_paragraphs() {
    let input = word("<w:p><w:r><w:t>A &amp; B</w:t><w:tab/><w:t>世界</w:t><w:br/><w:t>C</w:t></w:r></w:p><w:tbl><w:tr><w:tc><w:p><w:r><w:t>cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>");
    assert_eq!(convert(&input, "docx.text").unwrap(), "A & B\t世界\nC\ncell\n".as_bytes());
}

#[test]
fn odt_extracts_spans_explicit_spaces_and_unicode() {
    let xml = r#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"><office:body><office:text><text:h>Title</text:h><text:p>é<text:s text:c="3"/><text:span>世界</text:span><text:tab/>x<text:line-break/>y</text:p></office:text></office:body></office:document-content>"#;
    let input = package(&[("mimetype", b"application/vnd.oasis.opendocument.text"), ("content.xml", xml.as_bytes())]);
    assert_eq!(convert(&input, "odt.text").unwrap(), "Title\né   世界\tx\ny\n".as_bytes());
}

#[test]
fn invalid_xml_dtd_wrong_namespaces_and_corruption_are_rejected() {
    for xml in [
        "<!DOCTYPE document [<!ENTITY x SYSTEM 'file:///secret'>]><document>&x;</document>",
        "<!DOCTYPE document><document/>",
        "<document><broken></document>",
        "<document><body><p>wrong namespace</p></body></document>",
    ] {
        assert_eq!(convert(&package(&[("word/document.xml", xml.as_bytes())]), "docx.text").unwrap_err().code, ErrorCode::InvalidInput);
    }
    assert_eq!(convert(b"PK\x03\x04broken", "docx.text").unwrap_err().code, ErrorCode::InvalidInput);
    assert_eq!(convert(&package(&[("other.xml", b"<x/>")]), "docx.text").unwrap_err().code, ErrorCode::InvalidInput);
}

#[test]
fn compressed_bombs_entry_counts_and_xml_depth_are_bounded() {
    let bomb = package(&[("word/document.xml", &vec![b' '; 8 * 1024 * 1024 + 1])]);
    assert!(bomb.len() < 64 * 1024);
    assert_eq!(convert(&bomb, "docx.text").unwrap_err().code, ErrorCode::InputLimit);
    let names: Vec<_> = (0..1025).map(|n| format!("part{n}")).collect();
    let parts: Vec<_> = names.iter().map(|name| (name.as_str(), &b""[..])).collect();
    assert_eq!(convert(&package(&parts), "docx.text").unwrap_err().code, ErrorCode::InputLimit);
    let nested = format!("{}<w:p/>{}", "<w:r>".repeat(130), "</w:r>".repeat(130));
    assert_eq!(convert(&word(&nested), "docx.text").unwrap_err().code, ErrorCode::InputLimit);
}

#[test]
fn encrypted_zip_is_explicitly_unsupported() {
    let mut bytes = word("<w:p/>");
    for index in 0..bytes.len() - 10 {
        let offset = if bytes[index..].starts_with(b"PK\x03\x04") { Some(6) }
            else if bytes[index..].starts_with(b"PK\x01\x02") { Some(8) } else { None };
        if let Some(offset) = offset {
            bytes[index + offset] |= 1;
        }
    }
    assert_eq!(convert(&bytes, "docx.text").unwrap_err().code, ErrorCode::UnsupportedContent);
}
