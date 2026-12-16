//! File, directory & image read tool (MIT, see third_party/earendil/LICENSE).

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Cursor, Read};
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::agent::text::DEFAULT_MAX_BYTES;
use crate::agent::types::{AgentToolResult, Block, Fields};
use crate::tools::path::WorkspaceRoot;

const DEFAULT_LINE_LIMIT: usize = 2_000;
const MAX_LINE_CHARS: usize = 2_000;
const LINE_BYTE_CAP: u64 = 4 * MAX_LINE_CHARS as u64 + 4;
const MAX_OUTPUT_BYTES: usize = DEFAULT_MAX_BYTES;
const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;
const SNIFF_BYTES: u64 = 4_096;
const BINARY_EXTENSIONS: &[&str] = &[
    "zip", "gz", "tgz", "bz2", "xz", "7z", "rar", "tar", "exe", "dll", "so", "dylib", "bin", "o",
    "a", "lib", "class", "jar", "war", "pyc", "wasm", "pdf", "sqlite", "db", "ttf", "otf", "woff",
    "woff2", "eot", "mp3", "mp4", "mov", "avi", "mkv", "wav", "flac", "ogg", "iso", "dmg", "msi",
];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadInput {
    pub path: String,
    pub offset: Option<usize>,
    pub limit: Option<usize>,
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": { "type": "string", "description": "Path to the file or directory to read (relative to the workspace, or absolute)" },
            "offset": { "type": "integer", "minimum": 1, "description": "Line number to start reading from (1-indexed); for directories, the entry number" },
            "limit": { "type": "integer", "minimum": 1, "description": "Maximum number of lines (or directory entries) to return. Default 2000" }
        },
        "required": ["path"],
        "additionalProperties": false
    })
}

pub fn snippet() -> &'static str {
    "Read file contents"
}

pub fn guidelines() -> Vec<String> {
    vec!["Use read to examine files instead of cat or sed.".into()]
}

pub fn description() -> String {
    format!(
        "Read a file or list a directory. Text output is numbered `N: line` (1-indexed), up to {DEFAULT_LINE_LIMIT} lines by default and capped at {}KB; use offset (first line) and limit to page through large files. Images (png, jpeg, gif, webp, max 5 MiB) are returned as image content. Binary files are rejected. Directories list their entries, with subdirectories ending in /.",
        DEFAULT_MAX_BYTES / 1024
    )
}

const PNG_SIGNATURE: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];

/// Sniff supported image MIME types from magic header bytes (png, jpeg, gif, webp).
pub fn detect_supported_image_mime_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) && bytes.len() >= 4 {
        return if bytes[3] == 0xF7 {
            None
        } else {
            Some("image/jpeg")
        };
    }
    if bytes.starts_with(&PNG_SIGNATURE) {
        return if is_valid_png(bytes) && !is_animated_png(bytes) {
            Some("image/png")
        } else {
            None
        };
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    None
}

fn is_valid_png(bytes: &[u8]) -> bool {
    bytes.len() >= 16
        && u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) == 13
        && &bytes[12..16] == b"IHDR"
}

fn is_animated_png(bytes: &[u8]) -> bool {
    let mut offset = PNG_SIGNATURE.len();
    while offset + 8 <= bytes.len() {
        let chunk_len = u32::from_be_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ]) as usize;
        let chunk_type = &bytes[offset + 4..offset + 8];
        if chunk_type == b"acTL" {
            return true;
        }
        if chunk_type == b"IDAT" {
            return false;
        }
        let Some(next) = offset
            .checked_add(8)
            .and_then(|v| v.checked_add(chunk_len))
            .and_then(|v| v.checked_add(4))
        else {
            return false;
        };
        if next <= offset || next > bytes.len() {
            return false;
        }
        offset = next;
    }
    false
}

pub fn execute(workspace: &WorkspaceRoot, args: &Fields) -> Result<AgentToolResult, String> {
    let input: ReadInput = serde_json::from_value(Value::Object(args.clone()))
        .map_err(|err| format!("Invalid read arguments: {err}"))?;
    let offset = input.offset.unwrap_or(1).max(1);
    let limit = input.limit.unwrap_or(DEFAULT_LINE_LIMIT).max(1);
    let abs = match workspace.resolve_existing(&input.path) {
        Ok(abs) => abs,
        Err(err) => {
            let candidate = workspace.candidate_path(&input.path)?;
            if candidate.exists() {
                return Err(err);
            }
            return Err(not_found_message(workspace, &candidate));
        }
    };
    let rel = workspace.rel_posix(&abs);
    if abs.is_dir() {
        return list_directory(&abs, &rel, offset, limit);
    }
    read_file(&abs, &rel, offset, limit)
}

fn text_result(text: String, details: Value) -> AgentToolResult {
    AgentToolResult {
        content: vec![Block::Text {
            text,
            metadata: Fields::new(),
        }],
        details,
        terminate: None,
        metadata: Fields::new(),
    }
}

fn not_found_message(workspace: &WorkspaceRoot, candidate: &Path) -> String {
    let mut message = format!("File not found: {}", workspace.rel_posix(candidate));
    let (Some(parent), Some(name)) = (candidate.parent(), candidate.file_name()) else {
        return message;
    };
    // The candidate is unjailed. List siblings only if its parent passes the same check as a read.
    let Ok(parent_abs) = workspace.resolve_existing(&parent.to_string_lossy()) else {
        return message;
    };
    let needle = name.to_string_lossy().to_lowercase();
    if let Ok(entries) = fs::read_dir(&parent_abs) {
        let mut hits: Vec<String> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|entry| entry.to_lowercase().contains(&needle))
            .collect();
        hits.sort();
        hits.truncate(3);
        if !hits.is_empty() {
            let shown: Vec<String> = hits
                .iter()
                .map(|hit| workspace.rel_posix(&parent_abs.join(hit)))
                .collect();
            message.push_str("\n\nDid you mean one of these?\n");
            message.push_str(&shown.join("\n"));
        }
    }
    message
}

fn list_directory(
    abs: &Path,
    rel: &str,
    offset: usize,
    limit: usize,
) -> Result<AgentToolResult, String> {
    let read_err = |err: io::Error| format!("Failed to read {rel}: {err}");
    let mut names: Vec<String> = fs::read_dir(abs)
        .map_err(read_err)?
        .filter_map(Result::ok)
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.path().is_dir() {
                format!("{name}/")
            } else {
                name
            }
        })
        .collect();
    names.sort();
    let total = names.len();
    if offset > total.max(1) {
        return Err(format!(
            "Offset {offset} is out of range for this directory ({total} entries)"
        ));
    }
    let mut end = offset.saturating_sub(1).saturating_add(limit).min(total);
    // Same byte cap as every other tool: stop adding entries once it would be exceeded.
    let mut bytes = 0usize;
    for (i, name) in names[offset - 1..end].iter().enumerate() {
        bytes += name.len() + 1;
        if bytes > MAX_OUTPUT_BYTES {
            end = offset - 1 + i;
            break;
        }
    }
    let mut lines: Vec<String> = names[offset - 1..end].to_vec();
    let truncated = end < total;
    if truncated {
        lines.push(format!(
            "(Showing {end} of {total} entries. Use 'offset' parameter to read beyond entry {end})"
        ));
    } else {
        lines.push(format!("({total} entries)"));
    }
    let text = format!(
        "<path>{rel}</path>\n<type>directory</type>\n<entries>\n{}\n</entries>",
        lines.join("\n")
    );
    Ok(text_result(
        text,
        json!({ "isDirectory": true, "totalEntries": total, "truncated": truncated }),
    ))
}

fn read_file(
    abs: &Path,
    rel: &str,
    offset: usize,
    limit: usize,
) -> Result<AgentToolResult, String> {
    let read_err = |err: io::Error| format!("Failed to read {rel}: {err}");
    let meta_len = fs::metadata(abs).map_err(read_err)?.len();
    let mut file = File::open(abs).map_err(read_err)?;
    let mut head = Vec::new();
    file.by_ref()
        .take(SNIFF_BYTES)
        .read_to_end(&mut head)
        .map_err(read_err)?;
    if detect_supported_image_mime_type(&head).is_some() {
        return read_image(abs, rel, meta_len);
    }
    if has_binary_extension(abs) || looks_binary(&head) {
        return Err(format!("Cannot read binary file: {rel}"));
    }
    let reader = BufReader::new(Cursor::new(head).chain(file));
    stream_lines(reader, rel, offset, limit)
}

fn read_image(abs: &Path, rel: &str, meta_len: u64) -> Result<AgentToolResult, String> {
    if meta_len > MAX_IMAGE_BYTES as u64 {
        return Err(format!(
            "Image too large: {meta_len} bytes (max {MAX_IMAGE_BYTES})"
        ));
    }
    let bytes = fs::read(abs).map_err(|err| format!("Failed to read {rel}: {err}"))?;
    let Some(mime_type) = detect_supported_image_mime_type(&bytes) else {
        return Err(format!("Cannot read binary file: {rel}"));
    };
    let encoded = BASE64_STANDARD.encode(&bytes);
    Ok(AgentToolResult {
        content: vec![
            Block::Text {
                text: format!("Read image file [{mime_type}] ({} bytes)", bytes.len()),
                metadata: Fields::new(),
            },
            Block::Image {
                data: encoded,
                mime_type: mime_type.to_owned(),
            },
        ],
        details: json!({
            "isImage": true,
            "mimeType": mime_type,
            "byteLength": bytes.len(),
        }),
        terminate: None,
        metadata: Fields::new(),
    })
}

fn has_binary_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .is_some_and(|ext| BINARY_EXTENSIONS.contains(&ext.as_str()))
}

/// Binary if the sample holds a NUL, or more than 30% control bytes (other than tab, LF, CR, FF).
fn looks_binary(sample: &[u8]) -> bool {
    if sample.contains(&0) {
        return true;
    }
    let suspicious = sample
        .iter()
        .filter(|&&b| b < 9 || (14..=31).contains(&b))
        .count();
    suspicious * 10 > sample.len() * 3
}

/// Streams lines, keeping only the requested window. Lines past the window are counted, not stored.
fn stream_lines<R: BufRead>(
    mut reader: R,
    rel: &str,
    offset: usize,
    limit: usize,
) -> Result<AgentToolResult, String> {
    let read_err = |err: io::Error| format!("Failed to read {rel}: {err}");
    let mut raw = Vec::new();
    let mut total = 0usize;
    let mut shown: Vec<String> = Vec::new();
    let mut shown_bytes = 0usize;
    let mut byte_capped = false;
    let mut collecting = true;
    loop {
        raw.clear();
        // Bounded per line: a multi-GB single line must not be buffered whole.
        if (&mut reader)
            .take(LINE_BYTE_CAP)
            .read_until(b'\n', &mut raw)
            .map_err(read_err)?
            == 0
        {
            break;
        }
        if raw.len() as u64 == LINE_BYTE_CAP && raw.last() != Some(&b'\n') {
            // Drain the rest of the line without storing it; it counts as one line.
            loop {
                let buf = reader.fill_buf().map_err(read_err)?;
                if buf.is_empty() {
                    break;
                }
                let found = buf.iter().position(|&b| b == b'\n');
                let used = found.map_or(buf.len(), |i| i + 1);
                reader.consume(used);
                if found.is_some() {
                    break;
                }
            }
        }
        total += 1;
        if !collecting || total < offset {
            continue;
        }
        if shown.len() >= limit {
            collecting = false;
            continue;
        }
        let line = format_line(total, &raw);
        if shown_bytes + line.len() + 1 > MAX_OUTPUT_BYTES {
            byte_capped = true;
            collecting = false;
            continue;
        }
        shown_bytes += line.len() + 1;
        shown.push(line);
    }

    if offset > total.max(1) {
        return Err(format!(
            "Offset {offset} is out of range for this file ({total} lines)"
        ));
    }
    let end = offset - 1 + shown.len();
    let footer = if end < total {
        if byte_capped {
            format!(
                "Output capped at {} KB. Showing lines {offset}-{end}. Use offset={} to continue.",
                MAX_OUTPUT_BYTES / 1024,
                end + 1
            )
        } else {
            format!(
                "Showing lines {offset}-{end} of {total}. Use offset={} to continue.",
                end + 1
            )
        }
    } else {
        format!("End of file - total {total} lines")
    };
    let text = format!(
        "<path>{rel}</path>\n<type>file</type>\n<content>\n{}\n\n({footer})\n</content>",
        shown.join("\n")
    );
    Ok(text_result(
        text,
        json!({
            "totalLines": total,
            "startLine": offset,
            "endLine": end,
            "truncated": end < total,
        }),
    ))
}

/// `N: text` with the line terminator removed, lossy UTF-8, and a per-line character cap.
fn format_line(number: usize, raw: &[u8]) -> String {
    let mut end = raw.len();
    if end > 0 && raw[end - 1] == b'\n' {
        end -= 1;
    }
    if end > 0 && raw[end - 1] == b'\r' {
        end -= 1;
    }
    let text = String::from_utf8_lossy(&raw[..end]);
    match text.char_indices().nth(MAX_LINE_CHARS) {
        Some((cut, _)) => format!(
            "{number}: {}... (line truncated to {MAX_LINE_CHARS} chars)",
            &text[..cut]
        ),
        None => format!("{number}: {text}"),
    }
}
