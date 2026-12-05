use std::io::{Cursor, Read, Write};

use roxmltree::{Document, ParsingOptions};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipArchive, ZipWriter};

use crate::inspection::{text, ContentKind};
use crate::modules::Converter;
use crate::{CancellationToken, EngineError, ErrorCode};

const XML_LIMIT: u64 = 8 * 1024 * 1024;
const PACKAGE_LIMIT: u64 = 64 * 1024 * 1024;
const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const OFFICE: &str = "urn:oasis:names:tc:opendocument:xmlns:office:1.0";
const TEXT: &str = "urn:oasis:names:tc:opendocument:xmlns:text:1.0";
const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

pub(super) fn converters() -> Vec<Converter> {
    vec![
        Converter {
            id: "docx.text",
            input_mime: DOCX,
            output_mime: "text/plain",
            accepts: |kind| kind == ContentKind::Zip,
            run: docx_text,
        },
        Converter {
            id: "odt.text",
            input_mime: "application/vnd.oasis.opendocument.text",
            output_mime: "text/plain",
            accepts: |kind| kind == ContentKind::Zip,
            run: odt_text,
        },
        Converter {
            id: "text.docx",
            input_mime: "text/plain",
            output_mime: DOCX,
            accepts: |kind| matches!(kind, ContentKind::Text | ContentKind::Json),
            run: text_docx,
        },
    ]
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new(ErrorCode::InvalidInput, message)
}

fn limit(message: &str) -> EngineError {
    EngineError::new(ErrorCode::InputLimit, message)
}

fn part(
    input: &[u8],
    name: &str,
    cancel: &CancellationToken,
) -> Result<Vec<u8>, EngineError> {
    let mut archive = ZipArchive::new(Cursor::new(input))
        .map_err(|error| invalid(format!("Invalid ZIP package: {error}")))?;
    if archive.len() > 1024 {
        return Err(limit("Document package exceeds 1024 entries"));
    }
    let mut total = 0u64;
    let mut found = None;
    let mut names = std::collections::HashSet::new();
    for index in 0..archive.len() {
        cancel.check()?;
        let entry = archive.by_index_raw(index).map_err(|error| invalid(error.to_string()))?;
        if entry.encrypted() {
            return Err(EngineError::new(
                ErrorCode::UnsupportedContent,
                "Password-protected document packages are unsupported",
            ));
        }
        if !names.insert(entry.name().to_owned()) {
            return Err(invalid("Duplicate ZIP entry name"));
        }
        total = total.checked_add(entry.size()).ok_or_else(|| limit("Package size overflow"))?;
        if total > PACKAGE_LIMIT {
            return Err(limit("Declared document expansion exceeds 64 MiB"));
        }
        if entry.name() == name {
            if entry.size() > XML_LIMIT {
                return Err(limit("Document XML exceeds 8 MiB"));
            }
            found = Some(index);
        }
    }
    let index = found.ok_or_else(|| invalid(format!("Missing document part: {name}")))?;
    let mut entry = archive.by_index(index).map_err(|error| invalid(error.to_string()))?;
    let declared = entry.size();
    let mut bytes = Vec::new();
    let mut chunk = [0; 8192];
    loop {
        cancel.check()?;
        let count = entry.read(&mut chunk).map_err(|error| invalid(format!("Corrupt document part: {error}")))?;
        if count == 0 {
            break;
        }
        if bytes.len() as u64 + count as u64 > XML_LIMIT {
            return Err(limit("Actual document XML expansion exceeds 8 MiB"));
        }
        bytes.extend_from_slice(&chunk[..count]);
    }
    if bytes.len() as u64 != declared {
        return Err(invalid("Document part size mismatch"));
    }
    Ok(bytes)
}

fn extract(
    input: &[u8],
    output: &mut dyn Write,
    cancel: &CancellationToken,
    odt: bool,
) -> Result<(), EngineError> {
    let bytes = part(input, if odt { "content.xml" } else { "word/document.xml" }, cancel)?;
    let xml = std::str::from_utf8(&bytes).map_err(|_| invalid("Document XML must be UTF-8"))?;
    // The parser allows an empty DTD with allow_dtd=false. Reject that too.
    if xml.contains("<!DOCTYPE") {
        return Err(invalid("DTD declarations are forbidden"));
    }
    let document = Document::parse_with_options(xml, ParsingOptions {
        allow_dtd: false,
        nodes_limit: 200_000,
    }).map_err(|error| invalid(format!("Invalid document XML: {error}")))?;
    cancel.check()?;
    let root = document.root_element();
    let body = if odt {
        if !root.has_tag_name((OFFICE, "document-content")) {
            return Err(invalid("Expected OpenDocument content root"));
        }
        root.children().find(|node| node.has_tag_name((OFFICE, "body")))
            .and_then(|node| node.children().find(|node| node.has_tag_name((OFFICE, "text"))))
    } else {
        if !root.has_tag_name((W, "document")) {
            return Err(invalid("Expected WordprocessingML document root"));
        }
        root.children().find(|node| node.has_tag_name((W, "body")))
    }.ok_or_else(|| invalid("Missing document text body"))?;
    let mut stack = vec![(body, false, 1usize)];
    while let Some((node, closing, depth)) = stack.pop() {
        cancel.check()?;
        match closing {
            false => {
                if depth > 128 {
                    return Err(limit("Document XML nesting exceeds 128"));
                }
                stack.push((node, true, depth));
                for child in node.children().rev() {
                    stack.push((child, false, depth + 1));
                }
                if node.is_text() {
                    let keep = if odt {
                        node.ancestors().any(|n| n.has_tag_name((TEXT, "p")) || n.has_tag_name((TEXT, "h")))
                    } else {
                        node.parent().is_some_and(|n| n.has_tag_name((W, "t")))
                    };
                    if keep {
                        output.write_all(node.text().unwrap_or_default().as_bytes())?;
                    }
                } else if node.has_tag_name((W, "tab")) || node.has_tag_name((TEXT, "tab")) {
                    output.write_all(b"\t")?;
                } else if node.has_tag_name((W, "br")) || node.has_tag_name((W, "cr")) || node.has_tag_name((TEXT, "line-break")) {
                    output.write_all(b"\n")?;
                } else if odt && node.has_tag_name((TEXT, "s")) {
                    let count = node.attribute((TEXT, "c")).unwrap_or("1").parse::<usize>()
                        .map_err(|_| invalid("Invalid ODT space count"))?;
                    if count == 0 || count > 4096 {
                        return Err(limit("ODT space count must be 1..4096"));
                    }
                    output.write_all(&vec![b' '; count])?;
                }
            }
            true => {
                if node.has_tag_name((W, "p")) || node.has_tag_name((TEXT, "p")) || node.has_tag_name((TEXT, "h")) {
                    output.write_all(b"\n")?;
                }
            }
        }
    }
    Ok(())
}

fn docx_text(input: &[u8], output: &mut dyn Write, cancel: &CancellationToken) -> Result<(), EngineError> {
    extract(input, output, cancel, false)
}

fn odt_text(input: &[u8], output: &mut dyn Write, cancel: &CancellationToken) -> Result<(), EngineError> {
    extract(input, output, cancel, true)
}

fn text_docx(input: &[u8], output: &mut dyn Write, cancel: &CancellationToken) -> Result<(), EngineError> {
    if input.len() > 1024 * 1024 {
        return Err(limit("TXT to DOCX source exceeds 1 MiB"));
    }
    let source = text(input).ok_or_else(|| invalid("Expected UTF-8 text"))?;
    if source.chars().any(|c| matches!(c, '\u{fffe}' | '\u{ffff}')) {
        return Err(invalid("Text contains a character forbidden by XML 1.0"));
    }
    let mut xml = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><w:document xmlns:w=\"{W}\"><w:body>");
    let normalized = source.replace("\r\n", "\n").replace('\r', "\n");
    for line in normalized.split('\n') {
        cancel.check()?;
        xml.push_str("<w:p><w:r><w:t xml:space=\"preserve\">");
        for character in line.chars() {
            match character {
                '&' => xml.push_str("&amp;"),
                '<' => xml.push_str("&lt;"),
                '>' => xml.push_str("&gt;"),
                '\t' => xml.push_str("</w:t><w:tab/><w:t xml:space=\"preserve\">"),
                other => xml.push(other),
            }
        }
        xml.push_str("</w:t></w:r></w:p>");
    }
    xml.push_str("<w:sectPr/></w:body></w:document>");
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .last_modified_time(DateTime::default());
    for (name, contents) in [
        ("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#),
        ("_rels/.rels", r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#),
        ("word/document.xml", xml.as_str()),
    ] {
        cancel.check()?;
        archive.start_file(name, options).map_err(|error| invalid(error.to_string()))?;
        archive.write_all(contents.as_bytes())?;
    }
    let bytes = archive.finish().map_err(|error| invalid(error.to_string()))?.into_inner();
    cancel.check()?;
    output.write_all(&bytes)?;
    Ok(())
}
