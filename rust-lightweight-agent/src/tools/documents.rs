//! Optional Office/PDF support, entirely in process.
use super::{
    WorkspaceRoot,
    business::{err, load},
};
use calamine::{Data, Reader, Xlsx};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Cursor, Read, Write},
};
use tokio_util::sync::CancellationToken;

fn xlsx_read(
    data: &[u8],
    sheet: Option<&str>,
    cancel: &CancellationToken,
) -> Result<Value, String> {
    // Check actual decompressed bytes before feeding the archive to calamine.
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).map_err(err)?;
    let mut remaining = 32 * 1024 * 1024u64;
    if archive.len() > 1024 {
        return Err("Too many archive entries".into());
    }
    for i in 0..archive.len() {
        if cancel.is_cancelled() {
            return Err("Operation aborted".into());
        }
        let file = archive.by_index(i).map_err(err)?;
        if file.size() > remaining {
            return Err("Workbook exceeds expanded size limit".into());
        }
        let n = io::copy(&mut file.take(remaining + 1), &mut io::sink()).map_err(err)?;
        remaining = remaining
            .checked_sub(n)
            .ok_or("Workbook exceeds expanded size limit")?;
    }
    let mut book = Xlsx::new(Cursor::new(data)).map_err(err)?;
    let sheets = book.sheet_names();
    let name = sheet
        .or_else(|| sheets.first().map(String::as_str))
        .ok_or("No worksheet")?;
    let mut reader = book.worksheet_cells_reader(name).map_err(err)?;
    let mut cells = vec![];
    let mut size = 0;
    while let Some(cell) = reader.next_cell().map_err(err)? {
        if cancel.is_cancelled() {
            return Err("Operation aborted".into());
        }
        let (r, c) = cell.get_position();
        let value = Data::from(cell.get_value().clone()).to_string();
        size += value.len();
        if cells.len() >= 1500 || size > 65536 {
            return Err("Worksheet exceeds result limits".into());
        }
        cells.push(json!({"row":u64::from(r)+1,"column":u64::from(c)+1,"value":value}));
    }
    Ok(json!({"sheet":name,"sheets":sheets,"cells":cells}))
}

fn xlsx_write(rows: &[Value]) -> Result<Vec<u8>, String> {
    let mut book = rust_xlsxwriter::Workbook::new();
    let sheet = book.add_worksheet();
    for (r, row) in rows.iter().enumerate() {
        for (c, v) in row.as_array().unwrap().iter().enumerate() {
            let (r, c) = (r as u32, c as u16);
            match v {
                Value::String(s) => sheet.write_string(r, c, s),
                Value::Number(n) => {
                    sheet.write_number(r, c, n.as_f64().ok_or("Invalid numeric cell")?)
                }
                Value::Bool(b) => sheet.write_boolean(r, c, *b),
                Value::Null => continue,
                _ => return Err("Unexpected cell type".into()),
            }
            .map_err(err)?;
        }
    }
    book.save_to_buffer().map_err(err)
}

fn docx_write(paragraphs: &[Value]) -> Result<Vec<u8>, String> {
    // Minimal WordprocessingML package with no embedded resources or external relationships.
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    archive
        .start_file("[Content_Types].xml", options)
        .map_err(err)?;
    archive.write_all(br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#).map_err(err)?;
    archive.start_file("_rels/.rels", options).map_err(err)?;
    archive.write_all(br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#).map_err(err)?;
    archive
        .start_file("word/document.xml", options)
        .map_err(err)?;
    archive.write_all(br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#).map_err(err)?;
    for p in paragraphs {
        let p = p.as_str().unwrap();
        if p.chars().any(|c|!matches!(c,'\t'|'\n'|'\r'|' '..='\u{d7ff}'|'\u{e000}'..='\u{fffd}'|'\u{10000}'..='\u{10ffff}')){return Err("Invalid XML character".into())}
        let text = p
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        write!(
            archive,
            r#"<w:p><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#
        )
        .map_err(err)?;
    }
    archive.write_all(b"</w:body></w:document>").map_err(err)?;
    Ok(archive.finish().map_err(err)?.into_inner())
}

pub(super) fn execute(
    ws: &WorkspaceRoot,
    name: &str,
    path: &str,
    args: &Value,
    cancel: &CancellationToken,
) -> Result<Value, String> {
    let extension = name.split('_').next().unwrap();
    if !path
        .trim()
        .to_ascii_lowercase()
        .ends_with(&format!(".{extension}"))
    {
        return Err(format!("Expected .{extension} file"));
    }
    match name {
        "pdf_extract" => {
            let text = pdf_extract::extract_text_from_mem(&load(ws, path)?).map_err(err)?;
            if text.trim().is_empty() {
                return Err("No embedded PDF text found".into());
            }
            Ok(json!({"text":text}))
        }
        "xlsx_read" => xlsx_read(&load(ws, path)?, args["sheet"].as_str(), cancel),
        "xlsx_write" | "docx_write" => {
            let target = ws.resolve_for_write(path)?;
            let bytes = if name == "xlsx_write" {
                xlsx_write(args["rows"].as_array().unwrap())?
            } else {
                docx_write(args["paragraphs"].as_array().unwrap())?
            };
            if cancel.is_cancelled() {
                return Err("Operation aborted".into());
            }
            let mut file = fs::File::create_new(target).map_err(err)?;
            file.write_all(&bytes).map_err(err)?;
            file.sync_all().map_err(err)?;
            Ok(json!({"path":path.trim(),"bytes":bytes.len()}))
        }
        _ => Err("Unsupported document tool".into()),
    }
}
