use super::*;
pub(super) fn read(
    input: &[u8],
    kind: &str,
    warnings: &mut Vec<String>,
) -> Result<Vec<Block>, EngineError> {
    let name = if kind == "docx" {
        "word/document.xml"
    } else {
        "content.xml"
    };
    if kind == "odt" {
        if package_file(input, "mimetype")?.trim() != "application/vnd.oasis.opendocument.text" {
            return Err(invalid("Not an ODT package"));
        }
        if package_file(input, "META-INF/manifest.xml")?.contains("encryption-data") {
            return Err(unsupported(
                "Password-protected OpenDocument is not supported",
            ));
        }
    }
    let source = package_file(input, name)?;
    let doc = roxmltree::Document::parse(&source).map_err(parse_error)?;
    let mut blocks = Vec::new();
    let body = doc
        .descendants()
        .find(|n| {
            n.is_element()
                && if kind == "docx" {
                    n.tag_name().name() == "body"
                } else {
                    n.tag_name().name() == "text"
                }
        })
        .ok_or_else(|| invalid("Missing document body"))?;
    for n in body.children().filter(|n| n.is_element()) {
        block(n, kind, &mut blocks)?;
    }
    warnings.push("Office export preserves paragraph, heading, flat list and table text. Images, drawings, formulas, comments, tracked changes, styles, merged cells, embedded objects and original pagination are not preserved.".into());
    Ok(blocks)
}
fn text(node: roxmltree::Node<'_, '_>, kind: &str) -> String {
    let mut s = String::new();
    for n in node.descendants() {
        if n.is_text() && (kind == "odt" || n.parent().is_some_and(|p| p.tag_name().name() == "t"))
        {
            s.push_str(n.text().unwrap_or(""));
        } else if n.is_element() {
            match n.tag_name().name() {
                "tab" => s.push('\t'),
                "br" | "line-break" => s.push('\n'),
                "s" if kind == "odt" => {
                    let count = n
                        .attributes()
                        .find(|a| a.name() == "c")
                        .and_then(|a| a.value().parse::<usize>().ok())
                        .unwrap_or(1)
                        .min(10000);
                    s.extend(std::iter::repeat_n(' ', count));
                }
                _ => {}
            }
        }
    }
    s
}
fn block(
    n: roxmltree::Node<'_, '_>,
    kind: &str,
    blocks: &mut Vec<Block>,
) -> Result<(), EngineError> {
    match n.tag_name().name() {
        "p" | "h" => {
            let heading = if n.tag_name().name() == "h" {
                Some(
                    n.attributes()
                        .find(|a| a.name() == "outline-level")
                        .and_then(|a| a.value().parse::<u8>().ok())
                        .unwrap_or(1)
                        .clamp(1, 6),
                )
            } else {
                n.descendants()
                    .find(|x| x.tag_name().name() == "pStyle")
                    .and_then(|x| x.attributes().find(|a| a.name() == "val"))
                    .and_then(|a| a.value().strip_prefix("Heading"))
                    .and_then(|v| v.parse::<u8>().ok())
                    .map(|v| v.clamp(1, 6))
            };
            let t = text(n, kind);
            if let Some(level) = heading {
                blocks.push(Block::Heading(level, t));
            } else if n.descendants().any(|x| x.tag_name().name() == "numPr") {
                blocks.push(Block::List(vec![t]));
            } else {
                blocks.push(Block::Paragraph(t));
            }
        }
        "tbl" | "table" => {
            let mut rows = Vec::new();
            for row in n
                .children()
                .filter(|x| matches!(x.tag_name().name(), "tr" | "table-row"))
            {
                rows.push(
                    row.children()
                        .filter(|x| matches!(x.tag_name().name(), "tc" | "table-cell"))
                        .map(|c| text(c, kind))
                        .collect(),
                );
            }
            blocks.push(Block::Table(rows));
        }
        "list" => blocks.push(Block::List(
            n.children()
                .filter(|x| x.tag_name().name() == "list-item")
                .map(|x| text(x, kind))
                .collect(),
        )),
        "section" | "sdt" | "sdtContent" => {
            for child in n.children().filter(|x| x.is_element()) {
                block(child, kind, blocks)?;
            }
        }
        _ => {}
    }
    Ok(())
}
pub(super) fn write(blocks: &[Block], kind: &str) -> Result<Vec<u8>, EngineError> {
    if kind == "docx" {
        let paragraph = |s: &str, level: Option<u8>| {
            format!(
                "<w:p>{}<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                level
                    .map(|n| format!("<w:pPr><w:pStyle w:val=\"Heading{n}\"/></w:pPr>"))
                    .unwrap_or_default(),
                escape(s)
            )
        };
        let mut body = String::new();
        for b in blocks {
            match b {
                Block::Paragraph(s) => body.push_str(&paragraph(s, None)),
                Block::Heading(n, s) => body.push_str(&paragraph(s, Some(*n))),
                Block::List(items) => {
                    for s in items {
                        body.push_str(&paragraph(&format!(". {s}"), None));
                    }
                }
                Block::Table(rows) => {
                    body.push_str("<w:tbl>");
                    for row in rows {
                        body.push_str("<w:tr>");
                        for s in row {
                            body.push_str("<w:tc>");
                            body.push_str(&paragraph(s, None));
                            body.push_str("</w:tc>");
                        }
                        body.push_str("</w:tr>");
                    }
                    body.push_str("</w:tbl>");
                }
            }
        }
        let xml=format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{body}<w:sectPr/></w:body></w:document>");
        let mut styles = String::from(
            "<w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">",
        );
        for n in 1..=6 {
            styles.push_str(&format!("<w:style w:type=\"paragraph\" w:styleId=\"Heading{n}\"><w:name w:val=\"heading {n}\"/><w:pPr><w:outlineLvl w:val=\"{}\"/></w:pPr><w:rPr><w:b/></w:rPr></w:style>",n-1));
        }
        styles.push_str("</w:styles>");
        zip_package(vec![
 ("[Content_Types].xml","<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/><Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/></Types>".into()),
 ("_rels/.rels","<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>".into()),
 ("word/_rels/document.xml.rels","<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>".into()),("word/document.xml",xml),("word/styles.xml",styles)])
    } else {
        let mut body = String::new();
        for b in blocks {
            match b {
                Block::Paragraph(s) => body.push_str(&format!("<text:p>{}</text:p>", escape(s))),
                Block::Heading(n, s) => body.push_str(&format!(
                    "<text:h text:outline-level=\"{n}\">{}</text:h>",
                    escape(s)
                )),
                Block::List(items) => {
                    body.push_str("<text:list>");
                    for s in items {
                        body.push_str(&format!(
                            "<text:list-item><text:p>{}</text:p></text:list-item>",
                            escape(s)
                        ));
                    }
                    body.push_str("</text:list>");
                }
                Block::Table(rows) => {
                    body.push_str("<table:table>");
                    for row in rows {
                        body.push_str("<table:table-row>");
                        for s in row {
                            body.push_str(&format!("<table:table-cell office:value-type=\"string\"><text:p>{}</text:p></table:table-cell>",escape(s)));
                        }
                        body.push_str("</table:table-row>");
                    }
                    body.push_str("</table:table>");
                }
            }
        }
        zip_package(vec![("mimetype","application/vnd.oasis.opendocument.text".into()),("content.xml",format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" office:version=\"1.2\"><office:body><office:text>{body}</office:text></office:body></office:document-content>")),("META-INF/manifest.xml","<manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.2\"><manifest:file-entry manifest:full-path=\"/\" manifest:media-type=\"application/vnd.oasis.opendocument.text\"/><manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\"/></manifest:manifest>".into())])
    }
}
