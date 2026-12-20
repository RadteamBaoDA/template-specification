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

const PDF_UNSUPPORTED_MSG: &str = "Unsupported PDF encoding (encrypted, multi-filter or non-Flate streams are refused)";
const PDF_DECODE_MSG: &str = "PDF could not be parsed";

// The lopdf load filter is a plain fn pointer, so the per-load budget lives in statics. `PDF_LOAD` serialises loads
// so concurrent calls never share a budget.
static PDF_LOAD: std::sync::Mutex<()> = std::sync::Mutex::new(());
static PDF_BUDGET: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
// 0 = ok, 1 = size cap exceeded, 2 = unsupported or undecodable stream.
static PDF_REJECT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// True if any name token in the raw bytes decodes (with `#xx` escapes) to `Encrypt`. Refuses encrypted PDFs before
/// lopdf can decrypt and inflate their object streams unbounded.
fn pdf_has_encrypt_name(data: &[u8]) -> bool {
    let mut i = 0;
    while let Some(p) = data[i..].iter().position(|&b| b == b'/') {
        let mut j = i + p + 1;
        let mut name = Vec::new();
        while j < data.len() && !b" \t\r\n\0\x0c()<>[]{}/%".contains(&data[j]) && name.len() < 16 {
            if data[j] == b'#' && j + 2 < data.len() {
                if let Ok(v) = u8::from_str_radix(&String::from_utf8_lossy(&data[j + 1..j + 3]), 16) {
                    name.push(v);
                    j += 3;
                    continue;
                }
            }
            name.push(data[j]);
            j += 1;
        }
        if name == b"Encrypt" {
            return true;
        }
        i = j.max(i + p + 1);
    }
    false
}

/// lopdf load filter: every stream is decoded here through a bounded decoder (before lopdf's own unbounded one
/// runs, including for object streams) and rewritten without `/Filter`. Anything unexpected sets PDF_REJECT.
fn pdf_filter(id: (u32, u16), obj: &mut pdf_extract::Object) -> Option<((u32, u16), pdf_extract::Object)> {
    use pdf_extract::Object;
    use std::sync::atomic::Ordering::SeqCst;
    if let Object::Stream(s) = obj {
        let flate = match s.dict.get(b"Filter") {
            Err(_) => None,
            Ok(Object::Name(n)) if n == b"FlateDecode" => Some(()),
            Ok(Object::Array(a)) if matches!(a.as_slice(), [Object::Name(n)] if n == b"FlateDecode") => Some(()),
            Ok(_) => {
                PDF_REJECT.store(2, SeqCst);
                return None;
            }
        };
        if s.dict.get(b"DecodeParms").is_ok() || s.dict.get(b"DP").is_ok() {
            PDF_REJECT.store(2, SeqCst);
            return None;
        }
        let budget = PDF_BUDGET.load(SeqCst);
        let out = match flate {
            None => {
                if s.content.len() as u64 > budget {
                    PDF_REJECT.store(1, SeqCst);
                    return None;
                }
                None
            }
            Some(()) => {
                let mut out = Vec::new();
                let ok = flate2::read::ZlibDecoder::new(s.content.as_slice())
                    .take(budget + 1)
                    .read_to_end(&mut out)
                    .is_ok();
                if !ok || out.len() as u64 > budget {
                    PDF_REJECT.store(if ok { 1 } else { 2 }, SeqCst);
                    return None;
                }
                Some(out)
            }
        };
        let used = out.as_ref().map_or(s.content.len(), Vec::len) as u64;
        PDF_BUDGET.store(budget - used, SeqCst);
        if let Some(out) = out {
            s.dict.remove(b"Filter");
            s.set_content(out);
        }
    }
    // lopdf keeps the mutated `obj` and only checks that we returned Some.
    Some((id, pdf_extract::Object::Null))
}

/// Loads the PDF with every stream bounded-decoded (summed `cap`), then re-checks the decoded size of each page's
/// /Contents with repeated references counted every time (lopdf concatenates them per page).
fn pdf_load_bounded(data: &[u8], cap: u64) -> Result<pdf_extract::Document, String> {
    use pdf_extract::{Document, LoadOptions, Object};
    use std::sync::atomic::Ordering::SeqCst;
    if pdf_has_encrypt_name(data) {
        return Err(PDF_UNSUPPORTED_MSG.into());
    }
    let _guard = PDF_LOAD.lock().unwrap_or_else(|e| e.into_inner());
    PDF_BUDGET.store(cap, SeqCst);
    PDF_REJECT.store(0, SeqCst);
    let doc = Document::load_mem_with_options(data, LoadOptions { filter: Some(pdf_filter), ..Default::default() });
    match PDF_REJECT.load(SeqCst) {
        0 => {}
        1 => return Err(PDF_LIMIT_MSG.into()),
        _ => return Err(PDF_UNSUPPORTED_MSG.into()),
    }
    let doc = doc.map_err(|_| PDF_DECODE_MSG.to_string())?;
    if doc.is_encrypted() || doc.encryption_state.is_some() {
        return Err(PDF_UNSUPPORTED_MSG.into());
    }
    let mut total = 0u64;
    for page in doc.page_iter() {
        for id in doc.get_page_contents(page) {
            if let Ok(Object::Stream(s)) = doc.get_object(id) {
                total += s.content.len() as u64;
                if total > cap {
                    return Err(PDF_LIMIT_MSG.into());
                }
            }
        }
    }
    Ok(doc)
}

fn pdf_text(data: &[u8], cap: u64) -> Result<String, String> {
    let doc = pdf_load_bounded(data, cap)?;
    let mut text = String::new();
    pdf_extract::output_doc(&doc, &mut pdf_extract::PlainTextOutput::new(&mut text)).map_err(err)?;
    if text.len() as u64 > cap {
        return Err(PDF_LIMIT_MSG.into());
    }
    Ok(text)
}
// ponytail: lopdf inflates /Type /XRef streams itself before any load hook, so an xref-stream bomb is not bounded
// here (input is capped at 8 MiB by `load`). Upgrade: fork/patch lopdf or parse the trailer ourselves first.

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

    const CAP: u64 = 64 * 1024;

    /// Hand-assembled PDF (correct xref) so stream layout quirks stay under test control.
    /// `contents` lists the object ids of /Contents (repeats allowed); `stream` is the raw object-4 body.
    fn pdf(dict_extra: &str, ws_after_stream: &str, data: &[u8], contents: &str, trailer_extra: &str) -> Vec<u8> {
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offs = vec![];
        let mut obj = |out: &mut Vec<u8>, body: Vec<u8>| {
            offs.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", offs.len()).as_bytes());
            out.extend_from_slice(&body);
            out.extend_from_slice(b"\nendobj\n");
        };
        obj(&mut out, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
        obj(&mut out, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec());
        obj(&mut out, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents [{contents}] >>").into_bytes());
        let mut body = format!("<< /Length {} {dict_extra} >>\nstream{ws_after_stream}\n", data.len()).into_bytes();
        body.extend_from_slice(data);
        body.extend_from_slice(b"\nendstream");
        obj(&mut out, body);
        let xref = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offs.len() + 1).as_bytes());
        for o in &offs {
            out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!("trailer\n<< /Size {} /Root 1 0 R {trailer_extra} >>\nstartxref\n{xref}\n%%EOF\n", offs.len() + 1).as_bytes(),
        );
        out
    }

    fn flate(raw: &[u8], level: flate2::Compression) -> Vec<u8> {
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), level);
        enc.write_all(raw).unwrap();
        enc.finish().unwrap()
    }

    fn bomb() -> Vec<u8> {
        flate(&vec![0u8; 1 << 20], flate2::Compression::best())
    }

    const F: &str = "/Filter /FlateDecode";

    #[test]
    fn small_flate_pdf_loads() {
        let ok = pdf(F, "", &flate(b"BT ET", flate2::Compression::best()), "4 0 R", "");
        let doc = pdf_load_bounded(&ok, CAP).unwrap();
        // Rewritten: decoded content, no /Filter left for pdf-extract to inflate.
        let s = doc.get_object((4, 0)).unwrap().as_stream().unwrap();
        assert_eq!(s.content, b"BT ET");
        assert!(s.dict.get(b"Filter").is_err());
    }

    #[test]
    fn bomb_is_refused() {
        let b = pdf(F, "", &bomb(), "4 0 R", "");
        assert!(b.len() < 4096);
        assert_eq!(pdf_text(&b, CAP).unwrap_err(), PDF_LIMIT_MSG);
    }

    #[test]
    fn raw_deflate_after_bad_zlib_header_is_refused() {
        let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        enc.write_all(&vec![0u8; 1 << 20]).unwrap();
        let mut data = vec![0u8, 0u8];
        data.extend(enc.finish().unwrap());
        assert!(pdf_text(&pdf(F, "", &data, "4 0 R", ""), CAP).is_err());
    }

    #[test]
    fn space_after_stream_keyword_is_still_bounded() {
        let b = pdf(F, "  ", &bomb(), "4 0 R", "");
        assert_eq!(pdf_text(&b, CAP).unwrap_err(), PDF_LIMIT_MSG);
    }

    #[test]
    fn endstream_bytes_inside_data_do_not_hide_the_bomb() {
        // Stored (level 0) blocks keep the literal text in the data; total decoded size is past the cap.
        let mut raw = b"endstream".to_vec();
        raw.extend(vec![b'a'; 200 * 1024]);
        let b = pdf(F, "", &flate(&raw, flate2::Compression::none()), "4 0 R", "");
        assert_eq!(pdf_text(&b, CAP).unwrap_err(), PDF_LIMIT_MSG);
    }

    #[test]
    fn one_stream_repeated_in_contents_counts_every_time() {
        let data = flate(&vec![b' '; 40 * 1024], flate2::Compression::best());
        assert!(pdf_load_bounded(&pdf(F, "", &data, "4 0 R", ""), CAP).is_ok());
        let b = pdf(F, "", &data, "4 0 R 4 0 R 4 0 R", "");
        assert_eq!(pdf_text(&b, CAP).unwrap_err(), PDF_LIMIT_MSG);
    }

    #[test]
    fn ascii85_lzw_and_filter_chains_are_refused() {
        for f in ["/Filter [/ASCII85Decode /FlateDecode]", "/Filter /LZWDecode", "/Filter [/FlateDecode /FlateDecode]"] {
            let e = pdf_text(&pdf(f, "", b"x~>", "4 0 R", ""), CAP).unwrap_err();
            assert_eq!(e, PDF_UNSUPPORTED_MSG, "{f}");
        }
    }

    #[test]
    fn encrypted_pdfs_are_refused_even_with_escaped_names() {
        for t in ["/Encrypt 9 0 R", "/Encr#79pt 9 0 R", "/#45ncrypt << /Filter /Standard >>"] {
            let e = pdf_text(&pdf("", "", b"x", "4 0 R", t), CAP).unwrap_err();
            assert_eq!(e, PDF_UNSUPPORTED_MSG, "{t}");
        }
    }
}
