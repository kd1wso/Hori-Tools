//! Portable document conversions; see docs/STAGE4_DOCUMENTS.md for fidelity limits.
use super::Converter;
use crate::inspection::{text, ContentKind};
use crate::{
    CancellationToken, Capability, EngineError, ErrorCode, MAX_INPUT_BYTES, MAX_OUTPUT_BYTES,
};
use serde::{Deserialize, Serialize};
use std::io::{Cursor, Read, Write};
#[path = "document/office.rs"]
mod office;
#[path = "document/pdf.rs"]
mod pdf;
#[path = "document/rtf.rs"]
mod rtf;
#[path = "document/spreadsheet.rs"]
mod spreadsheet;
pub use pdf::{inspect_pdf, PdfMetadata};
const XML_LIMIT: u64 = 16 * 1024 * 1024;
fn invalid(s: impl Into<String>) -> EngineError {
    EngineError::new(ErrorCode::InvalidInput, s)
}
fn unsupported(s: impl Into<String>) -> EngineError {
    EngineError::new(ErrorCode::UnsupportedConversion, s)
}
fn parse_error(e: impl std::fmt::Display) -> EngineError {
    invalid(format!("Malformed or unsupported document: {e}"))
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentOptions {
    /// One-based PDF pages, ascending and unique. Empty means all pages.
    pub pages: Vec<u32>,
    pub page_width_pt: f32,
    pub page_height_pt: f32,
    pub margin_pt: f32,
    pub sheet_index: usize,
}
impl Default for DocumentOptions {
    fn default() -> Self {
        Self {
            pages: vec![],
            page_width_pt: 595.0,
            page_height_pt: 842.0,
            margin_pt: 48.0,
            sheet_index: 0,
        }
    }
}
#[derive(Debug, Clone)]
pub struct DocumentOutput {
    pub bytes: Vec<u8>,
    pub warnings: Vec<String>,
}
macro_rules! routes {
 ($(($function:ident,$id:literal,$input:literal,$output:literal)),* $(,)?)=>{
 pub(crate) fn converters()->Vec<Converter>{
 let mut result=vec![Converter{id:"text.html",input_mime:"text/plain",output_mime:"text/html",accepts:|k|matches!(k,ContentKind::Text|ContentKind::Json),run:to_html}];
 $(result.push(Converter{id:$id,input_mime:$input,output_mime:$output,accepts:|_|true,run:$function});)* result }
 $(fn $function(input:&[u8],output:&mut dyn Write,cancel:&CancellationToken)->Result<(),EngineError>{run_route($id,input,output,cancel,&DocumentOptions::default())})*
 }
}
routes! {
(txt_pdf,"text.pdf","text/plain","application/pdf"),
(txt_docx,"text.docx","text/plain","application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
(md_html,"markdown.html","text/markdown","text/html"),
(md_pdf,"markdown.pdf","text/markdown","application/pdf"),
(md_docx,"markdown.docx","text/markdown","application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
(html_txt,"html.text","text/html","text/plain"),
(html_pdf,"html.pdf","text/html","application/pdf"),
(rtf_txt,"rtf.text","application/rtf","text/plain"),
(docx_txt,"docx.text","application/vnd.openxmlformats-officedocument.wordprocessingml.document","text/plain"),
(docx_html,"docx.html","application/vnd.openxmlformats-officedocument.wordprocessingml.document","text/html"),
(docx_pdf,"docx.pdf","application/vnd.openxmlformats-officedocument.wordprocessingml.document","application/pdf"),
(docx_odt,"docx.odt","application/vnd.openxmlformats-officedocument.wordprocessingml.document","application/vnd.oasis.opendocument.text"),
(docx_rtf,"docx.rtf","application/vnd.openxmlformats-officedocument.wordprocessingml.document","application/rtf"),
(odt_txt,"odt.text","application/vnd.oasis.opendocument.text","text/plain"),
(odt_html,"odt.html","application/vnd.oasis.opendocument.text","text/html"),
(odt_pdf,"odt.pdf","application/vnd.oasis.opendocument.text","application/pdf"),
(odt_docx,"odt.docx","application/vnd.oasis.opendocument.text","application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
(pdf_txt,"pdf.text","application/pdf","text/plain"),
(pdf_html,"pdf.html","application/pdf","text/html"),
(pdf_extract,"pdf.pages","application/pdf","application/pdf"),
(pdf_metadata,"pdf.metadata","application/pdf","application/json"),
(xlsx_csv,"xlsx.csv","application/vnd.openxmlformats-officedocument.spreadsheetml.sheet","text/csv"),
(xlsx_html,"xlsx.html","application/vnd.openxmlformats-officedocument.spreadsheetml.sheet","text/html"),
(xlsx_pdf,"xlsx.pdf","application/vnd.openxmlformats-officedocument.spreadsheetml.sheet","application/pdf"),
(ods_csv,"ods.csv","application/vnd.oasis.opendocument.spreadsheet","text/csv"),
(ods_xlsx,"ods.xlsx","application/vnd.oasis.opendocument.spreadsheet","application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
}
pub fn capabilities() -> Vec<Capability> {
    converters().iter().map(Converter::capability).collect()
}
pub fn run_route(
    id: &str,
    input: &[u8],
    output: &mut dyn Write,
    cancel: &CancellationToken,
    options: &DocumentOptions,
) -> Result<(), EngineError> {
    let result = convert_document(id, input, options, cancel)?;
    cancel.check()?;
    output.write_all(&result.bytes)?;
    Ok(())
}
pub fn convert_document(
    id: &str,
    input: &[u8],
    options: &DocumentOptions,
    cancel: &CancellationToken,
) -> Result<DocumentOutput, EngineError> {
    cancel.check()?;
    if input.len() as u64 > MAX_INPUT_BYTES {
        return Err(EngineError::new(
            ErrorCode::InputLimit,
            "Document input limit exceeded",
        ));
    }
    if !options.page_width_pt.is_finite()
        || !options.page_height_pt.is_finite()
        || !options.margin_pt.is_finite()
        || !(72.0..=14400.0).contains(&options.page_width_pt)
        || !(72.0..=14400.0).contains(&options.page_height_pt)
        || options.margin_pt < 0.0
        || options.margin_pt * 2.0 + 24.0 > options.page_width_pt
        || options.margin_pt * 2.0 + 24.0 > options.page_height_pt
    {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            "Invalid PDF page size or margins",
        ));
    }
    if !capabilities().iter().any(|c| c.id == id) {
        return Err(unsupported("No portable engine for this route; DOC migration, presentations and PDF rasterization require an additional engine"));
    }
    let (from, to) = id
        .split_once('.')
        .ok_or_else(|| unsupported("Unknown document route"))?;
    if from != "pdf" && !options.pages.is_empty() {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            "Page selection requires PDF input",
        ));
    }
    let mut warnings = Vec::new();
    let bytes = if id == "text.html" {
        let mut bytes = Vec::new();
        to_html(input, &mut bytes, cancel)?;
        bytes
    } else if from == "pdf" {
        pdf::convert(input, to, options, cancel, &mut warnings)?
    } else if from == "xlsx" || from == "ods" {
        spreadsheet::convert(input, from, to, options, cancel, &mut warnings)?
    } else {
        let blocks = match from {
            "text" => decode_text(input)?
                .lines()
                .map(|s| Block::Paragraph(s.to_string()))
                .collect(),
            "markdown" => {
                let source = decode_text(input)?;
                let mut html = String::new();
                pulldown_cmark::html::push_html(
                    &mut html,
                    pulldown_cmark::Parser::new_ext(
                        &source,
                        pulldown_cmark::Options::ENABLE_TABLES
                            | pulldown_cmark::Options::ENABLE_STRIKETHROUGH,
                    ),
                );
                html_blocks(&html, &mut warnings)?
            }
            "html" => html_blocks(&decode_text(input)?, &mut warnings)?,
            "rtf" => {
                warnings.push("RTF reader preserves text only; font tables, pictures and formatting are discarded.".into());
                vec![Block::Paragraph(rtf::read(input)?)]
            }
            "docx" | "odt" => office::read(input, from, &mut warnings)?,
            _ => return Err(unsupported("Unknown document input")),
        };
        cancel.check()?;
        match to {
            "text" => blocks_text(&blocks).into_bytes(),
            "html" => blocks_html(&blocks).into_bytes(),
            "pdf" => {
                warnings.push("PDF is text reflow using built-in Courier: images, styling, layout and original pagination are not preserved; unsupported characters are rejected.".into());
                pdf::write(&blocks_text(&blocks), options, cancel)?
            }
            "docx" | "odt" => office::write(&blocks, to)?,
            "rtf" => {
                warnings.push("RTF export preserves text only.".into());
                rtf::write(&blocks_text(&blocks)).into_bytes()
            }
            _ => return Err(unsupported("Unknown document output")),
        }
    };
    cancel.check()?;
    if bytes.len() as u64 > MAX_OUTPUT_BYTES {
        return Err(EngineError::new(
            ErrorCode::OutputLimit,
            "Document output limit exceeded",
        ));
    }
    Ok(DocumentOutput { bytes, warnings })
}
fn decode_text(input: &[u8]) -> Result<String, EngineError> {
    let decoded = if input.starts_with(&[0xff, 0xfe]) || input.starts_with(&[0xfe, 0xff]) {
        let encoding = if input[0] == 0xff {
            encoding_rs::UTF_16LE
        } else {
            encoding_rs::UTF_16BE
        };
        let (value, _, errors) = encoding.decode(&input[2..]);
        if errors {
            return Err(invalid("Invalid UTF-16"));
        }
        value.into_owned()
    } else {
        std::str::from_utf8(input.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(input))
            .map_err(|_| invalid("Expected UTF-8 or BOM-marked UTF-16"))?
            .to_string()
    };
    if decoded
        .chars()
        .any(|c| c == '\0' || (c.is_control() && !matches!(c, '\t' | '\r' | '\n' | '\u{c}')))
    {
        return Err(invalid("Binary controls in text"));
    }
    Ok(decoded)
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn to_html(
    input: &[u8],
    output: &mut dyn Write,
    cancel: &CancellationToken,
) -> Result<(), EngineError> {
    let source = text(input).ok_or_else(|| invalid("Expected UTF-8 text"))?;
    cancel.check()?;
    output.write_all(b"<!doctype html>\n<html><head><meta charset=\"utf-8\"></head><body><pre>")?;
    output.write_all(escape(source).as_bytes())?;
    output.write_all(b"</pre></body></html>\n")?;
    Ok(())
}
#[derive(Debug, Clone)]
enum Block {
    Paragraph(String),
    Heading(u8, String),
    List(Vec<String>),
    Table(Vec<Vec<String>>),
}
fn blocks_text(blocks: &[Block]) -> String {
    let mut s = String::new();
    for b in blocks {
        match b {
            Block::Paragraph(t) | Block::Heading(_, t) => {
                s.push_str(t);
                s.push('\n');
            }
            Block::List(items) => {
                for t in items {
                    s.push_str("- ");
                    s.push_str(t);
                    s.push('\n');
                }
            }
            Block::Table(rows) => {
                for row in rows {
                    s.push_str(&row.join("\t"));
                    s.push('\n');
                }
            }
        }
    }
    s
}
fn blocks_html(blocks: &[Block]) -> String {
    let mut s = String::from("<!doctype html><html><head><meta charset=\"utf-8\"></head><body>");
    for b in blocks {
        match b {
            Block::Paragraph(t) => {
                s.push_str(&format!("<p>{}</p>\n", escape(t).replace('\n', "<br>")))
            }
            Block::Heading(n, t) => s.push_str(&format!("<h{n}>{}</h{n}>\n", escape(t))),
            Block::List(items) => {
                s.push_str("<ul>");
                for t in items {
                    s.push_str(&format!("<li>{}</li>", escape(t)));
                }
                s.push_str("</ul>\n");
            }
            Block::Table(rows) => {
                s.push_str("<table>");
                for row in rows {
                    s.push_str("<tr>");
                    for t in row {
                        s.push_str(&format!("<td>{}</td>", escape(t)));
                    }
                    s.push_str("</tr>");
                }
                s.push_str("</table>\n");
            }
        }
    }
    s.push_str("</body></html>\n");
    s
}
fn html_blocks(source: &str, warnings: &mut Vec<String>) -> Result<Vec<Block>, EngineError> {
    use scraper::{ElementRef, Html, Selector};
    fn inert_text(element: ElementRef<'_>) -> String {
        let mut value = String::new();
        for node in element.descendants() {
            if node.ancestors().filter_map(ElementRef::wrap).any(|p| {
                matches!(
                    p.value().name(),
                    "script" | "style" | "noscript" | "template"
                )
            }) {
                continue;
            }
            if let Some(text) = node.value().as_text() {
                value.push_str(text);
            }
            if ElementRef::wrap(node).is_some_and(|e| e.value().name() == "br") {
                value.push('\n');
            }
        }
        value
    }
    fn flush(blocks: &mut Vec<Block>, pending: &mut String) {
        if pending.chars().any(|c| !c.is_whitespace()) {
            blocks.push(Block::Paragraph(std::mem::take(pending)));
        } else {
            pending.clear();
        }
    }
    fn visit(
        element: ElementRef<'_>,
        blocks: &mut Vec<Block>,
        pending: &mut String,
        depth: usize,
    ) -> Result<(), EngineError> {
        if depth > 256 {
            return Err(invalid("HTML nesting limit exceeded"));
        }
        for node in element.children() {
            if let Some(text) = node.value().as_text() {
                pending.push_str(text);
                continue;
            }
            let Some(child) = ElementRef::wrap(node) else {
                continue;
            };
            let name = child.value().name();
            match name {
                "script" | "style" | "noscript" | "template" | "head" => {}
                "br" => pending.push('\n'),
                "p" | "pre" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    flush(blocks, pending);
                    let text = inert_text(child);
                    if name.starts_with('h') {
                        blocks.push(Block::Heading(name.as_bytes()[1] - b'0', text));
                    } else {
                        blocks.push(Block::Paragraph(text));
                    }
                }
                "ul" | "ol" => {
                    flush(blocks, pending);
                    let selector = Selector::parse("li").map_err(parse_error)?;
                    // Each top-level item's text includes its nested list once.
                    let items = child
                        .select(&selector)
                        .filter(|item| {
                            !item
                                .ancestors()
                                .filter_map(ElementRef::wrap)
                                .take_while(|p| p.id() != child.id())
                                .any(|p| p.value().name() == "li")
                        })
                        .map(inert_text)
                        .collect();
                    blocks.push(Block::List(items));
                }
                "table" => {
                    flush(blocks, pending);
                    let rows = Selector::parse("tr").map_err(parse_error)?;
                    let cells = Selector::parse("th,td").map_err(parse_error)?;
                    blocks.push(Block::Table(
                        child
                            .select(&rows)
                            .map(|row| row.select(&cells).map(inert_text).collect())
                            .collect(),
                    ));
                }
                "div" | "section" | "article" | "header" | "footer" | "main" | "aside"
                | "blockquote" | "address" | "nav" | "dl" | "dt" | "dd" => {
                    flush(blocks, pending);
                    visit(child, blocks, pending, depth + 1)?;
                    flush(blocks, pending);
                }
                _ => visit(child, blocks, pending, depth + 1)?,
            }
        }
        Ok(())
    }
    let document = Html::parse_document(source);
    let body = Selector::parse("body").map_err(parse_error)?;
    let mut blocks = Vec::new();
    let mut pending = String::new();
    if let Some(element) = document.select(&body).next() {
        visit(element, &mut blocks, &mut pending, 0)?;
        flush(&mut blocks, &mut pending);
    }
    warnings.push("HTML/Markdown is simplified to headings, paragraphs, flat lists and tables; inline styles, links, images, CSS, scripts and nested numbering are not preserved. External resources are never fetched.".into());
    Ok(blocks)
}
fn package_file(input: &[u8], name: &str) -> Result<String, EngineError> {
    if input.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
        return Err(unsupported(
            "Legacy or encrypted Office container requires an unavailable engine/password",
        ));
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(input)).map_err(parse_error)?;
    if zip.len() > 10000 {
        return Err(invalid("Too many package entries"));
    }
    let mut f = zip.by_name(name).map_err(|e| {
        invalid(format!(
            "Missing, encrypted or damaged package member {name}: {e}"
        ))
    })?;
    if f.size() > XML_LIMIT {
        return Err(invalid("Package XML expansion limit exceeded"));
    }
    let mut bytes = Vec::new();
    (&mut f)
        .take(XML_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(parse_error)?;
    if bytes.len() as u64 > XML_LIMIT {
        return Err(invalid("Package XML expansion limit exceeded"));
    }
    String::from_utf8(bytes).map_err(parse_error)
}
fn zip_package(files: Vec<(&str, String)>) -> Result<Vec<u8>, EngineError> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in files {
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .last_modified_time(zip::DateTime::default());
        zip.start_file(name, options).map_err(parse_error)?;
        zip.write_all(content.as_bytes())?;
    }
    Ok(zip.finish().map_err(parse_error)?.into_inner())
}
