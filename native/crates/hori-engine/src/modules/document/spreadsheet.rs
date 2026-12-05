use super::*;
use calamine::{open_workbook_auto_from_rs, Reader};
const MAX_CELLS: usize = 250_000;
fn check(input: &[u8], kind: &str) -> Result<(), EngineError> {
    let mut zip = zip::ZipArchive::new(Cursor::new(input)).map_err(parse_error)?;
    if zip.len() > 10000 {
        return Err(invalid("Too many spreadsheet entries"));
    }
    let mut total = 0u64;
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(parse_error)?;
        total = total.saturating_add(f.size());
        if total > MAX_INPUT_BYTES {
            return Err(invalid("Spreadsheet expansion limit exceeded"));
        }
    }
    if kind == "xlsx" {
        let xml = package_file(input, "xl/workbook.xml")?;
        roxmltree::Document::parse(&xml).map_err(parse_error)?;
    } else {
        if package_file(input, "mimetype")?.trim()
            != "application/vnd.oasis.opendocument.spreadsheet"
        {
            return Err(invalid("Not an ODS package"));
        }
        if package_file(input, "META-INF/manifest.xml")?.contains("encryption-data") {
            return Err(unsupported("Encrypted spreadsheets are not supported"));
        }
        let xml = package_file(input, "content.xml")?;
        let doc = roxmltree::Document::parse(&xml).map_err(parse_error)?;
        let mut estimated = 0usize;
        for n in doc.descendants() {
            for a in n.attributes() {
                if matches!(a.name(), "number-rows-repeated" | "number-columns-repeated") {
                    let v = a.value().parse::<usize>().map_err(parse_error)?;
                    estimated = estimated.saturating_add(v);
                    if v > MAX_CELLS || estimated > MAX_CELLS {
                        return Err(invalid("Spreadsheet repetition limit exceeded"));
                    }
                }
            }
        }
    }
    Ok(())
}
pub(super) fn convert(
    input: &[u8],
    from: &str,
    to: &str,
    options: &DocumentOptions,
    cancel: &CancellationToken,
    warnings: &mut Vec<String>,
) -> Result<Vec<u8>, EngineError> {
    check(input, from)?;
    let mut book = open_workbook_auto_from_rs(Cursor::new(input)).map_err(parse_error)?;
    let names = book.sheet_names();
    warnings.push("Spreadsheet exports cached values; formulas are not recalculated. Styles, charts, images and merged cells are not preserved. CSV/HTML/PDF exports the selected sheet only; CSV formulas are not sanitized.".into());
    if to == "xlsx" {
        let mut output = rust_xlsxwriter::Workbook::new();
        for name in names {
            cancel.check()?;
            let range = book.worksheet_range(&name).map_err(parse_error)?;
            if range.get_size().0.saturating_mul(range.get_size().1) > MAX_CELLS {
                return Err(invalid("Spreadsheet cell limit exceeded"));
            }
            let sheet = output.add_worksheet();
            sheet.set_name(&name).map_err(parse_error)?;
            for (r, row) in range.rows().enumerate() {
                for (c, cell) in row.iter().enumerate() {
                    if r > 1_048_575 || c > 16383 {
                        return Err(invalid("XLSX dimensions exceeded"));
                    }
                    match cell {
                        calamine::Data::Int(v) => {
                            sheet
                                .write_number(r as u32, c as u16, *v as f64)
                                .map_err(parse_error)?;
                        }
                        calamine::Data::Float(v) => {
                            sheet
                                .write_number(r as u32, c as u16, *v)
                                .map_err(parse_error)?;
                        }
                        calamine::Data::Bool(v) => {
                            sheet
                                .write_boolean(r as u32, c as u16, *v)
                                .map_err(parse_error)?;
                        }
                        calamine::Data::Empty => {}
                        _ => {
                            sheet
                                .write_string(r as u32, c as u16, cell.to_string())
                                .map_err(parse_error)?;
                        }
                    }
                }
            }
        }
        return output.save_to_buffer().map_err(parse_error);
    }
    let name = names
        .get(options.sheet_index)
        .ok_or_else(|| EngineError::new(ErrorCode::InvalidRequest, "Sheet index does not exist"))?;
    let range = book.worksheet_range(name).map_err(parse_error)?;
    if range.get_size().0.saturating_mul(range.get_size().1) > MAX_CELLS {
        return Err(invalid("Spreadsheet cell limit exceeded"));
    }
    let rows: Vec<Vec<String>> = range
        .rows()
        .map(|row| row.iter().map(ToString::to_string).collect())
        .collect();
    if to == "csv" {
        let mut csv = String::new();
        for row in rows {
            cancel.check()?;
            for (i, s) in row.iter().enumerate() {
                if i > 0 {
                    csv.push(',');
                }
                if s.contains([',', '"', '\r', '\n']) {
                    csv.push('"');
                    csv.push_str(&s.replace('"', "\"\""));
                    csv.push('"');
                } else {
                    csv.push_str(s);
                }
            }
            csv.push_str("\r\n");
        }
        Ok(csv.into_bytes())
    } else if to == "html" {
        Ok(blocks_html(&[Block::Table(rows)]).into_bytes())
    } else {
        warnings.push(
            "Spreadsheet PDF is tab-separated text reflow, not print-layout rendering.".into(),
        );
        pdf::write(&blocks_text(&[Block::Table(rows)]), options, cancel)
    }
}
