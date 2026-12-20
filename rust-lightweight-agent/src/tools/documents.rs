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

const PDF_UNSUPPORTED_MSG: &str =
    "Unsupported PDF encoding (encrypted, multi-filter or non-Flate streams are refused)";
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
                if let Ok(v) = u8::from_str_radix(&String::from_utf8_lossy(&data[j + 1..j + 3]), 16)
                {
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
fn pdf_filter(
    id: (u32, u16),
    obj: &mut pdf_extract::Object,
) -> Option<((u32, u16), pdf_extract::Object)> {
    use pdf_extract::Object;
    use std::sync::atomic::Ordering::SeqCst;
    if let Object::Stream(s) = obj {
        let flate = match s.dict.get(b"Filter") {
            Err(_) => None,
            Ok(Object::Name(n)) if n == b"FlateDecode" => Some(()),
            Ok(Object::Array(a)) if matches!(a.as_slice(), [Object::Name(n)] if n == b"FlateDecode") => {
                Some(())
            }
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
    let doc = Document::load_mem_with_options(
        data,
        LoadOptions {
            filter: Some(pdf_filter),
            ..Default::default()
        },
    );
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
    let pages = doc.get_pages();
    if pages.len() > 512 {
        return Err(PDF_LIMIT_MSG.into());
    }
    let mut result = vec![];
    let mut bytes = 0;
    for page in pages.keys() {
        let mut text = String::new();
        pdf_extract::output_doc_page(
            &doc,
            &mut pdf_extract::PlainTextOutput::new(&mut text),
            *page,
        )
        .map_err(err)?;
        bytes += text.len() as u64;
        if bytes > cap {
            return Err(PDF_LIMIT_MSG.into());
        }
        result.push(text);
    }
    serde_json::to_string(&result).map_err(err)
}

// lopdf inflates /Type /XRef streams itself before any load hook and Form XObjects can multiply output per draw, so
// the in-process guards above are only the first layer: on unix extraction runs in `pdf_text_sandboxed`.
#[cfg(unix)]
const CHILD_ARG: &str = "__pdf-extract-child";
const CHILD_MAGIC: &[u8] = b"ACHL-PDF-OK\n";

/// Hidden entry point (`<exe> __pdf-extract-child`): PDF on stdin, magic line + text on stdout, error on stderr.
pub fn pdf_child_main() -> std::process::ExitCode {
    let mut data = Vec::new();
    let r = io::stdin()
        .take(MAX_PDF_INPUT)
        .read_to_end(&mut data)
        .map_err(err)
        .and_then(|_| pdf_text(&data, EXPANDED_LIMIT));
    match r {
        Ok(text) => {
            let mut out = io::stdout().lock();
            if out
                .write_all(CHILD_MAGIC)
                .and_then(|_| out.write_all(text.as_bytes()))
                .and_then(|_| out.flush())
                .is_ok()
            {
                return std::process::ExitCode::SUCCESS;
            }
            std::process::ExitCode::from(3)
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::from(1)
        }
    }
}
const MAX_PDF_INPUT: u64 = 16 * 1024 * 1024;

#[cfg(unix)]
const CHILD_AS_BYTES: u64 = 512 * 1024 * 1024;
#[cfg(unix)]
const CHILD_CPU_SECS: u64 = 20;
#[cfg(unix)]
const CHILD_WALL: std::time::Duration = std::time::Duration::from_secs(30);

/// Runs `cmd` as a bounded extractor: PDF to stdin, stdout read streaming with a hard `cap` on text bytes, wall
/// timeout (kill on expiry). Any non-zero exit, signal, timeout, cap overrun or missing magic is an error, never
/// partial text.
#[cfg(unix)]
fn run_bounded(
    mut cmd: std::process::Command,
    data: &[u8],
    cap: u64,
    wall: std::time::Duration,
    cancel: &CancellationToken,
) -> Result<String, String> {
    use std::process::Stdio;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use std::time::Instant;
    if cancel.is_cancelled() {
        return Err("Operation aborted".into());
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("PDF extractor failed to start: {e}"))?;
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let over = std::sync::Arc::new(AtomicBool::new(false));
    let over2 = over.clone();
    let limit = cap + CHILD_MAGIC.len() as u64;
    let input = data.to_vec();
    std::thread::spawn(move || {
        let _ = stdin.write_all(&input);
    });
    let out_t = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = (&mut stdout).take(limit + 1).read_to_end(&mut buf);
        if buf.len() as u64 > limit {
            over2.store(true, SeqCst);
        }
        buf
    });
    let err_t = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = (&mut stderr).take(512).read_to_end(&mut buf);
        let _ = io::copy(&mut stderr, &mut io::sink());
        buf
    });
    let start = Instant::now();
    let status = loop {
        if over.load(SeqCst) || cancel.is_cancelled() || start.elapsed() > wall {
            let _ = child.kill();
            let _ = child.wait();
            // Reader threads are detached: a grandchild could still hold the pipes open.
            return Err(if over.load(SeqCst) {
                PDF_LIMIT_MSG
            } else if cancel.is_cancelled() {
                "Operation aborted"
            } else {
                "PDF extraction timed out"
            }
            .into());
        }
        match child.try_wait().map_err(err)? {
            Some(s) => break s,
            None => std::thread::sleep(std::time::Duration::from_millis(5)),
        }
    };
    let out = out_t.join().unwrap_or_default();
    let msg = String::from_utf8_lossy(&err_t.join().unwrap_or_default())
        .trim()
        .to_string();
    if over.load(SeqCst) {
        return Err(PDF_LIMIT_MSG.into());
    }
    if !status.success() {
        return Err(if status.code() == Some(1) && !msg.is_empty() {
            msg
        } else {
            "PDF extraction was terminated (resource limit exceeded or crashed)".into()
        });
    }
    let text = out
        .strip_prefix(CHILD_MAGIC)
        .ok_or("PDF extractor returned invalid output")?;
    String::from_utf8(text.to_vec()).map_err(|_| "PDF extractor returned invalid output".into())
}

/// Extracts PDF text in a re-exec'd child of this binary with RLIMIT_AS / RLIMIT_CPU, a wall timeout and a capped
/// stdout. Cancelling `cancel` kills the child.
#[cfg(unix)]
fn pdf_text_sandboxed(data: &[u8], cancel: &CancellationToken) -> Result<String, String> {
    use std::os::unix::process::CommandExt;
    #[cfg_attr(not(debug_assertions), allow(unused_mut))]
    let mut exe = std::env::current_exe().map_err(err)?;
    // Debug builds only: under `cargo test` current_exe is the test harness, but cargo exports the agent binary's
    // path at run time as CARGO_BIN_EXE_<name> (read-only; layout-independent). Release builds re-exec current_exe.
    #[cfg(debug_assertions)]
    if let Some(bin) = std::env::var_os(concat!("CARGO_BIN_EXE_", env!("CARGO_PKG_NAME"))) {
        exe = bin.into();
    }
    let mut cmd = std::process::Command::new(exe);
    cmd.arg(CHILD_ARG).env_clear();
    // SAFETY: the closure only calls async-signal-safe setrlimit.
    unsafe {
        cmd.pre_exec(|| {
            let set = |res, v: u64| {
                let l = libc::rlimit {
                    rlim_cur: v as libc::rlim_t,
                    rlim_max: v as libc::rlim_t,
                };
                if libc::setrlimit(res, &l) == 0 {
                    Ok(())
                } else {
                    Err(io::Error::last_os_error())
                }
            };
            #[cfg(any(target_os = "linux", target_os = "android"))]
            set(libc::RLIMIT_AS, CHILD_AS_BYTES)?;
            set(libc::RLIMIT_CPU, CHILD_CPU_SECS)
        });
    }
    run_bounded(cmd, data, EXPANDED_LIMIT, CHILD_WALL, cancel)
}

// ponytail: Windows dev builds keep the in-process (round-1 lopdf guard only) path, so xref-stream bombs and Form
// XObject amplification are bounded only by the 8 MiB input cap. Upgrade: Job Object (see winjob.rs) child.
#[cfg(not(unix))]
fn pdf_text_sandboxed(data: &[u8], _cancel: &CancellationToken) -> Result<String, String> {
    pdf_text(data, EXPANDED_LIMIT)
}

pub(crate) fn xlsx_read(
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
    drop(reader);
    let metadata=book.sheets_metadata().iter().map(|sheet|json!({"name":sheet.name,"hidden":sheet.visible!=calamine::SheetVisible::Visible})).collect::<Vec<_>>();
    let mut reader = book.worksheet_cells_reader(name).map_err(err)?;
    let mut formulas = vec![];
    while let Some(cell) = reader.next_formula().map_err(err)? {
        if cancel.is_cancelled() {
            return Err("Operation aborted".into());
        }
        let formula = cell.get_value();
        if formula.is_empty() {
            continue;
        }
        size += formula.len();
        if size > 65536 || formulas.len() >= 1500 {
            return Err("Formula limit exceeded".into());
        }
        let (r, c) = cell.get_position();
        formulas.push(json!({"row":u64::from(r)+1,"column":u64::from(c)+1,"formula":formula}));
    }
    Ok(
        json!({"sheet":name,"sheets":sheets,"sheetsMetadata":metadata,"cells":cells,"formulas":formulas}),
    )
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

fn docx_read(data: &[u8], cancel: &CancellationToken) -> Result<Value, String> {
    use quick_xml::{Reader, events::Event};
    let mut zip = zip::ZipArchive::new(Cursor::new(data)).map_err(err)?;
    if zip.len() > 1024 {
        return Err("Too many archive entries".into());
    }
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .map_err(err)?
        .take(EXPANDED_LIMIT + 1)
        .read_to_string(&mut xml)
        .map_err(err)?;
    if xml.len() as u64 > EXPANDED_LIMIT {
        return Err("DOCX exceeds size limit".into());
    }
    let mut reader = Reader::from_str(&xml);
    reader.config_mut().expand_empty_elements = true;
    let mut rows = vec![];
    let mut text = String::new();
    let mut in_text = false;
    let (mut table, mut row, mut column, mut depth, mut total) =
        (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut inside_table = false;
    loop {
        if cancel.is_cancelled() {
            return Err("Operation aborted".into());
        }
        match reader.read_event().map_err(err)? {
            Event::Start(e) => {
                depth += 1;
                if depth > 128 {
                    return Err("DOCX nesting limit".into());
                }
                match e.local_name().as_ref() {
                    "tbl" if inside_table => return Err("Nested tables unsupported".into()),
                    "tbl" => {
                        table += 1;
                        inside_table = true;
                        row = 0;
                    }
                    "tr" => {
                        row += 1;
                        column = 0;
                    }
                    "tc" => column += 1,
                    "t" => in_text = true,
                    "tab" => text.push('\t'),
                    "br" => text.push('\n'),
                    "del" | "ins" | "altChunk" => {
                        return Err("Unresolved Word revisions or embedded content".into());
                    }
                    _ => {}
                }
            }
            Event::End(e) => {
                depth = depth.checked_sub(1).ok_or("Unbalanced XML")?;
                match e.local_name().as_ref() {
                    "t" => in_text = false,
                    "tbl" => inside_table = false,
                    "p" => {
                        total += text.len();
                        if total > 65536 || rows.len() >= 1500 {
                            return Err("DOCX output limit".into());
                        }
                        let mut item = json!({"paragraph":rows.len()+1,"text":text});
                        if inside_table {
                            item["table"] = json!(table);
                            item["row"] = json!(row);
                            item["column"] = json!(column);
                        }
                        rows.push(item);
                        text.clear();
                    }
                    _ => {}
                }
            }
            Event::Text(e) if in_text => text.push_str(&e),
            Event::CData(e) if in_text => text.push_str(&*e),
            Event::GeneralRef(e) if in_text => {
                let escaped = format!("&{};", &*e);
                text.push_str(&quick_xml::escape::unescape(&escaped).map_err(err)?);
            }
            Event::DocType(_) => return Err("DTD not supported".into()),
            Event::Eof => break,
            _ => {}
        }
    }
    if depth != 0 || rows.is_empty() {
        return Err("Incomplete or empty DOCX".into());
    }
    Ok(json!({"paragraphs":rows}))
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
            let encoded = pdf_text_sandboxed(&load(ws, path)?, cancel)?;
            let parts: Vec<String> = serde_json::from_str(&encoded).map_err(err)?;
            let text = parts.join("\n");
            let mut start = 0;
            let pages = parts
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let end = start + s.len();
                    let page = json!({"page":i+1,"startByte":start,"endByte":end});
                    start = end + 1;
                    page
                })
                .collect::<Vec<_>>();
            if text.trim().is_empty() {
                return Err("No embedded PDF text found".into());
            }
            Ok(json!({"text":text,"pages":pages}))
        }
        "docx_read" => docx_read(&load(ws, path)?, cancel),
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
    fn pdf(
        dict_extra: &str,
        ws_after_stream: &str,
        data: &[u8],
        contents: &str,
        trailer_extra: &str,
    ) -> Vec<u8> {
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offs = vec![];
        let mut obj = |out: &mut Vec<u8>, body: Vec<u8>| {
            offs.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", offs.len()).as_bytes());
            out.extend_from_slice(&body);
            out.extend_from_slice(b"\nendobj\n");
        };
        obj(&mut out, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
        obj(
            &mut out,
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        );
        obj(
            &mut out,
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents [{contents}] >>"
            )
            .into_bytes(),
        );
        let mut body = format!(
            "<< /Length {} {dict_extra} >>\nstream{ws_after_stream}\n",
            data.len()
        )
        .into_bytes();
        body.extend_from_slice(data);
        body.extend_from_slice(b"\nendstream");
        obj(&mut out, body);
        let xref = out.len();
        out.extend_from_slice(
            format!("xref\n0 {}\n0000000000 65535 f \n", offs.len() + 1).as_bytes(),
        );
        for o in &offs {
            out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R {trailer_extra} >>\nstartxref\n{xref}\n%%EOF\n",
                offs.len() + 1
            )
            .as_bytes(),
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
        let ok = pdf(
            F,
            "",
            &flate(b"BT ET", flate2::Compression::best()),
            "4 0 R",
            "",
        );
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
        let b = pdf(
            F,
            "",
            &flate(&raw, flate2::Compression::none()),
            "4 0 R",
            "",
        );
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
        for f in [
            "/Filter [/ASCII85Decode /FlateDecode]",
            "/Filter /LZWDecode",
            "/Filter [/FlateDecode /FlateDecode]",
        ] {
            let e = pdf_text(&pdf(f, "", b"x~>", "4 0 R", ""), CAP).unwrap_err();
            assert_eq!(e, PDF_UNSUPPORTED_MSG, "{f}");
        }
    }

    #[test]
    fn encrypted_pdfs_are_refused_even_with_escaped_names() {
        for t in [
            "/Encrypt 9 0 R",
            "/Encr#79pt 9 0 R",
            "/#45ncrypt << /Filter /Standard >>",
        ] {
            let e = pdf_text(&pdf("", "", b"x", "4 0 R", t), CAP).unwrap_err();
            assert_eq!(e, PDF_UNSUPPORTED_MSG, "{t}");
        }
    }

    #[cfg(unix)]
    fn sh(script: &str) -> std::process::Command {
        let mut c = std::process::Command::new("sh");
        c.arg("-c").arg(script);
        c
    }

    #[cfg(unix)]
    #[test]
    fn child_output_over_cap_is_killed() {
        let w = std::time::Duration::from_secs(10);
        let c = CancellationToken::new();
        let e = run_bounded(
            sh("printf 'ACHL-PDF-OK\\n'; yes | head -c 5000000"),
            b"x",
            1000,
            w,
            &c,
        )
        .unwrap_err();
        assert_eq!(e, PDF_LIMIT_MSG);
        // Endless producer: must be killed, not drained.
        let e =
            run_bounded(sh("printf 'ACHL-PDF-OK\\n'; exec yes"), b"x", 1000, w, &c).unwrap_err();
        assert_eq!(e, PDF_LIMIT_MSG);
    }

    #[cfg(unix)]
    #[test]
    fn child_ok_failure_timeout_and_bad_magic() {
        let w = std::time::Duration::from_secs(10);
        let c = CancellationToken::new();
        assert_eq!(
            run_bounded(sh("printf 'ACHL-PDF-OK\\nhello'"), b"x", 1000, w, &c).unwrap(),
            "hello"
        );
        assert_eq!(
            run_bounded(sh("echo nope >&2; exit 1"), b"x", 1000, w, &c).unwrap_err(),
            "nope"
        );
        assert!(
            run_bounded(
                sh("printf 'ACHL-PDF-OK\\npartial'; kill -9 $$"),
                b"x",
                1000,
                w,
                &c
            )
            .is_err()
        );
        assert!(run_bounded(sh("printf garbage"), b"x", 1000, w, &c).is_err());
        let t = std::time::Instant::now();
        let e = run_bounded(
            sh("sleep 30"),
            b"x",
            1000,
            std::time::Duration::from_millis(300),
            &c,
        )
        .unwrap_err();
        assert!(e.contains("timed out") && t.elapsed().as_secs() < 5);
    }

    #[cfg(unix)]
    #[test]
    fn cancelled_token_kills_the_child_promptly() {
        let c = CancellationToken::new();
        let c2 = c.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            c2.cancel();
        });
        let t = std::time::Instant::now();
        let e = run_bounded(
            sh("sleep 30"),
            b"x",
            1000,
            std::time::Duration::from_secs(30),
            &c,
        )
        .unwrap_err();
        assert_eq!(e, "Operation aborted");
        assert!(t.elapsed().as_secs() < 2);
        // Already cancelled: no child is spawned at all.
        let e = run_bounded(
            sh("sleep 30"),
            b"x",
            1000,
            std::time::Duration::from_secs(30),
            &c,
        )
        .unwrap_err();
        assert_eq!(e, "Operation aborted");
    }
}
