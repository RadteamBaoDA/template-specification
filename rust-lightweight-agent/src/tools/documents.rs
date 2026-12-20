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

/// Shared cap on decompressed bytes (xlsx archive entries, pdf streams) and on extracted pdf text.
const EXPANDED_LIMIT: u64 = 32 * 1024 * 1024;
const PDF_LIMIT_MSG: &str = "PDF exceeds expanded size limit";

/// Inflates every zlib stream found in the raw PDF (bounded, nothing is kept) before the PDF parser sees it, so a
/// decompression bomb is refused instead of exhausted into memory. Only the summed output counts against `cap`.
// ponytail: raw scan sees streams that start with a zlib header (the Flate case); a Flate stream hidden behind
// ASCII85/LZW is not pre-inflated. Text output is capped separately. Upgrade: walk lopdf streams with a bounded decoder.
fn pdf_check_expanded(data: &[u8], cap: u64) -> Result<(), String> {
    let mut remaining = cap;
    let mut pos = 0;
    while let Some(i) = data[pos..].windows(6).position(|w| w == b"stream") {
        let at = pos + i;
        pos = at + 6;
        if data[..at].ends_with(b"end") {
            continue;
        }
        let mut start = pos;
        if data.get(start) == Some(&b'\r') {
            start += 1;
        }
        if data.get(start) == Some(&b'\n') {
            start += 1;
        }
        let end = data[start..]
            .windows(9)
            .position(|w| w == b"endstream")
            .map_or(data.len(), |e| start + e);
        pos = end;
        let seg = &data[start..end];
        if seg.len() < 2 || seg[0] & 0x0f != 8 || (u16::from(seg[0]) << 8 | u16::from(seg[1])) % 31 != 0 {
            continue;
        }
        let mut decoder = flate2::read::ZlibDecoder::new(seg);
        let mut buf = [0u8; 64 * 1024];
        // A corrupt stream just ends the loop; the parser deals with it.
        while let Ok(n) = decoder.read(&mut buf) {
            if n == 0 {
                break;
            }
            remaining = remaining.checked_sub(n as u64).ok_or(PDF_LIMIT_MSG)?;
        }
    }
    Ok(())
}

fn pdf_text(data: &[u8], cap: u64) -> Result<String, String> {
    pdf_check_expanded(data, cap)?;
    let text = pdf_extract::extract_text_from_mem(data).map_err(err)?;
    if text.len() as u64 > cap {
        return Err(PDF_LIMIT_MSG.into());
    }
    Ok(text)
}

fn xlsx_read(
    data: &[u8],
    sheet: Option<&str>,
    cancel: &CancellationToken,
) -> Result<Value, String> {
    // Check actual decompressed bytes before feeding the archive to calamine.
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).map_err(err)?;
    let mut remaining = EXPANDED_LIMIT;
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
    Ok(json!({"sheet":name,"cells":cells}))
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
            let text = pdf_text(&load(ws, path)?, EXPANDED_LIMIT)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn pdf_with_stream(payload: &[u8]) -> Vec<u8> {
        let mut pdf = b"%PDF-1.4\n1 0 obj\n<< /Filter /FlateDecode >>\nstream\n".to_vec();
        pdf.extend_from_slice(payload);
        pdf.extend_from_slice(b"\nendstream\nendobj\n");
        pdf
    }

    fn deflate(raw: &[u8]) -> Vec<u8> {
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        enc.write_all(raw).unwrap();
        enc.finish().unwrap()
    }

    #[test]
    fn pdf_stream_inflating_past_cap_is_refused_before_parsing() {
        // 1 MiB of zeros compresses to ~1 KiB; the (lowered) cap is 64 KiB.
        let bomb = pdf_with_stream(&deflate(&vec![0u8; 1 << 20]));
        assert!(bomb.len() < 4096);
        assert_eq!(pdf_text(&bomb, 64 * 1024).unwrap_err(), PDF_LIMIT_MSG);
    }

    #[test]
    fn pdf_cap_sums_streams_and_allows_small_ones() {
        let one = deflate(&vec![b'a'; 40 * 1024]);
        let mut pdf = pdf_with_stream(&one);
        pdf.extend_from_slice(&pdf_with_stream(&one));
        assert!(pdf_check_expanded(&pdf, 100 * 1024).is_ok());
        assert_eq!(pdf_check_expanded(&pdf, 70 * 1024).unwrap_err(), PDF_LIMIT_MSG);
        assert!(pdf_check_expanded(&pdf_with_stream(&one), 70 * 1024).is_ok());
    }
}
