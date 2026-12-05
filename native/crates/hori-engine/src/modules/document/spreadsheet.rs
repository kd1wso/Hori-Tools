use super::*;
use calamine::{open_workbook_auto_from_rs, Reader};
const MAX_CELLS: usize = 250_000;
fn repeat(n: roxmltree::Node<'_, '_>, name: &str) -> Result<usize, EngineError> {
    let value = n
        .attributes()
        .find(|a| a.name() == name)
        .map(|a| a.value().parse::<usize>())
        .transpose()
        .map_err(parse_error)?
        .unwrap_or(1);
    if value == 0 || value > MAX_CELLS {
        return Err(invalid("Spreadsheet repetition limit exceeded"));
    }
    Ok(value)
}
fn cell_position(reference: &str) -> Result<(usize, usize), EngineError> {
    let mut col = 0usize;
    let mut row = 0usize;
    let mut digits = false;
    for b in reference.bytes() {
        if b.is_ascii_uppercase() && !digits {
            col = col
                .saturating_mul(26)
                .saturating_add((b - b'A' + 1) as usize);
        } else if b.is_ascii_digit() {
            digits = true;
            row = row.saturating_mul(10).saturating_add((b - b'0') as usize);
        } else {
            return Err(invalid("Invalid spreadsheet cell reference"));
        }
    }
    if row == 0 || col == 0 || row > MAX_CELLS || col > 16384 {
        return Err(invalid("Spreadsheet dimensions exceed limits"));
    }
    Ok((row, col))
}
fn check(input: &[u8], kind: &str) -> Result<(), EngineError> {
    let mut zip = zip::ZipArchive::new(Cursor::new(input)).map_err(parse_error)?;
    if zip.len() > 10000 {
        return Err(invalid("Too many spreadsheet entries"));
    }
    let mut total = 0u64;
    let mut worksheets = Vec::new();
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(parse_error)?;
        total = total.saturating_add(f.size());
        if total > MAX_INPUT_BYTES {
            return Err(invalid("Spreadsheet expansion limit exceeded"));
        }
        if f.name().starts_with("xl/worksheets/") && f.name().ends_with(".xml") {
            worksheets.push(f.name().to_owned());
        }
    }
    if kind == "xlsx" {
        let xml = package_file(input, "xl/workbook.xml")?;
        roxmltree::Document::parse(&xml).map_err(parse_error)?;
        for name in worksheets {
            let xml = package_file(input, &name)?;
            let doc = roxmltree::Document::parse(&xml).map_err(parse_error)?;
            let (mut max_row, mut max_col) = (0usize, 0usize);
            for n in doc.descendants().filter(|n| n.is_element()) {
                if n.tag_name().name() == "c" {
                    if let Some(r) = n.attribute("r") {
                        let (row, col) = cell_position(r)?;
                        max_row = max_row.max(row);
                        max_col = max_col.max(col);
                    } else {
                        return Err(invalid(
                            "Spreadsheet cells require explicit bounded references",
                        ));
                    }
                }
                if n.tag_name().name() == "dimension" {
                    if let Some(r) = n.attribute("ref") {
                        for reference in r.split(':') {
                            let (row, col) = cell_position(reference)?;
                            max_row = max_row.max(row);
                            max_col = max_col.max(col);
                        }
                    }
                }
                if max_row.saturating_mul(max_col) > MAX_CELLS {
                    return Err(invalid("Spreadsheet cell allocation limit exceeded"));
                }
            }
        }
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
        for table in doc.descendants().filter(|n| n.tag_name().name() == "table") {
            let (mut rows, mut max_cols) = (0usize, 0usize);
            for row in table
                .descendants()
                .filter(|n| n.tag_name().name() == "table-row")
            {
                rows = rows.saturating_add(repeat(row, "number-rows-repeated")?);
                let mut cols = 0usize;
                for cell in row
                    .children()
                    .filter(|n| matches!(n.tag_name().name(), "table-cell" | "covered-table-cell"))
                {
                    cols = cols.saturating_add(repeat(cell, "number-columns-repeated")?);
                }
                max_cols = max_cols.max(cols);
                if rows.saturating_mul(max_cols) > MAX_CELLS {
                    return Err(invalid(
                        "Spreadsheet repeated cell allocation limit exceeded",
                    ));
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
        let created = rust_xlsxwriter::ExcelDateTime::from_ymd(2000, 1, 1).map_err(parse_error)?;
        output
            .set_properties(&rust_xlsxwriter::DocProperties::new().set_creation_datetime(&created));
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
