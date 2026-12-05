use super::*;
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, Stream};
const MAX_PAGES: usize = 2000;
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfMetadata {
    pub pages: usize,
    pub version: String,
    pub entries: std::collections::BTreeMap<String, String>,
}
fn load(input: &[u8]) -> Result<Document, EngineError> {
    if !input.starts_with(b"%PDF-") {
        return Err(invalid("Missing PDF signature"));
    }
    let doc = Document::load_mem(input).map_err(parse_error)?;
    if doc.is_encrypted() {
        return Err(unsupported("Password-protected PDFs are not supported"));
    }
    if doc.get_pages().len() > MAX_PAGES {
        return Err(invalid("PDF page limit exceeded"));
    }
    Ok(doc)
}
fn selected(doc: &Document, options: &DocumentOptions) -> Result<Vec<u32>, EngineError> {
    let pages = doc.get_pages();
    if pages.is_empty() {
        return Err(invalid("PDF has no pages"));
    }
    if options.pages.is_empty() {
        return Ok(pages.keys().copied().collect());
    }
    if options.pages.windows(2).any(|p| p[0] >= p[1])
        || options.pages.iter().any(|p| !pages.contains_key(p))
    {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            "PDF pages must be existing, unique, ascending one-based numbers",
        ));
    }
    Ok(options.pages.clone())
}
pub fn inspect_pdf(input: &[u8]) -> Result<PdfMetadata, EngineError> {
    if input.len() as u64 > MAX_INPUT_BYTES {
        return Err(EngineError::new(
            ErrorCode::InputLimit,
            "PDF input limit exceeded",
        ));
    }
    let doc = load(input)?;
    let mut entries = std::collections::BTreeMap::new();
    if let Ok(id) = doc.trailer.get(b"Info").and_then(Object::as_reference) {
        if let Ok(info) = doc.get_dictionary(id) {
            for (key, value) in info.iter() {
                if let Ok(bytes) = value.as_str() {
                    let text = if bytes.starts_with(&[0xfe, 0xff]) {
                        encoding_rs::UTF_16BE.decode(&bytes[2..]).0.into_owned()
                    } else {
                        encoding_rs::WINDOWS_1252.decode(bytes).0.into_owned()
                    };
                    entries.insert(String::from_utf8_lossy(key).into_owned(), text);
                }
            }
        }
    }
    Ok(PdfMetadata {
        pages: doc.get_pages().len(),
        version: doc.version,
        entries,
    })
}
pub(super) fn convert(
    input: &[u8],
    to: &str,
    options: &DocumentOptions,
    cancel: &CancellationToken,
    warnings: &mut Vec<String>,
) -> Result<Vec<u8>, EngineError> {
    let mut doc = load(input)?;
    let pages = selected(&doc, options)?;
    if to == "metadata" {
        return serde_json::to_vec_pretty(&inspect_pdf(input)?).map_err(parse_error);
    }
    if to == "pages" {
        let removed: Vec<u32> = doc
            .get_pages()
            .keys()
            .filter(|p| !pages.contains(p))
            .copied()
            .collect();
        doc.delete_pages(&removed);
        doc.prune_objects();
        let mut out = Vec::new();
        doc.save_to(&mut out).map_err(parse_error)?;
        warnings.push("PDF page content is retained; document-level outlines, forms, links and signatures may no longer be valid. This is not redaction.".into());
        return Ok(out);
    }
    let mut blocks = Vec::new();
    for p in pages {
        cancel.check()?;
        let s = doc.extract_text(&[p]).map_err(parse_error)?;
        blocks.push(Block::Paragraph(s));
    }
    warnings.push("PDF extraction depends on embedded text/font mappings; scanned pages need OCR. Reading order and layout are not preserved.".into());
    Ok(if to == "html" {
        blocks_html(&blocks).into_bytes()
    } else {
        blocks_text(&blocks).into_bytes()
    })
}
pub(super) fn write(
    text: &str,
    options: &DocumentOptions,
    cancel: &CancellationToken,
) -> Result<Vec<u8>, EngineError> {
    let width = ((options.page_width_pt - options.margin_pt * 2.0) / 7.2).floor() as usize;
    let height = ((options.page_height_pt - options.margin_pt * 2.0) / 15.0).floor() as usize;
    let mut lines = Vec::new();
    for line in text.lines() {
        let expanded = line.replace('\t', "    ");
        let (encoded, _, errors) = encoding_rs::WINDOWS_1252.encode(&expanded);
        if errors {
            return Err(unsupported("PDF Courier cannot represent this text; choose DOCX/HTML or install a future Unicode font engine"));
        }
        if encoded.is_empty() {
            lines.push(Vec::new());
        } else {
            for chunk in encoded.chunks(width.max(1)) {
                lines.push(chunk.to_vec());
            }
        }
    }
    if lines.is_empty() {
        lines.push(Vec::new());
    }
    if lines.len().div_ceil(height.max(1)) > MAX_PAGES {
        return Err(invalid("Generated PDF exceeds page limit"));
    }
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font_id=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Courier","Encoding"=>"WinAnsiEncoding"});
    let resources_id = doc.add_object(dictionary! {"Font"=>dictionary!{"F1"=>font_id}});
    let mut kids = Vec::new();
    for page in lines.chunks(height.max(1)) {
        cancel.check()?;
        let mut ops = vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), 12.into()]),
            Operation::new("TL", vec![15.into()]),
            Operation::new(
                "Td",
                vec![
                    options.margin_pt.into(),
                    (options.page_height_pt - options.margin_pt - 12.0).into(),
                ],
            ),
        ];
        for (index, line) in page.iter().enumerate() {
            if index > 0 {
                ops.push(Operation::new("T*", vec![]));
            }
            ops.push(Operation::new(
                "Tj",
                vec![Object::string_literal(line.clone())],
            ));
        }
        ops.push(Operation::new("ET", vec![]));
        let content_id = doc.add_object(Stream::new(
            dictionary! {},
            Content { operations: ops }.encode().map_err(parse_error)?,
        ));
        let page_id=doc.add_object(dictionary!{"Type"=>"Page","Parent"=>pages_id,"Contents"=>content_id,"Resources"=>resources_id,"MediaBox"=>vec![0.into(),0.into(),options.page_width_pt.into(),options.page_height_pt.into()]});
        kids.push(page_id.into());
    }
    let count = kids.len() as i64;
    doc.objects.insert(
        pages_id,
        dictionary! {"Type"=>"Pages","Kids"=>kids,"Count"=>count}.into(),
    );
    let catalog_id = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>pages_id});
    doc.trailer.set("Root", catalog_id);
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(parse_error)?;
    Ok(out)
}
