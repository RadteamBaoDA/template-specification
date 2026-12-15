//! Port of Pi packages/coding-agent/src/core/tools/read.ts (MIT, see third_party/pi/LICENSE).

use std::fs;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::pi::text::{
    DEFAULT_MAX_BYTES, DEFAULT_MAX_LINES, TruncationLimit, TruncationOptions, truncate_head,
};
use crate::pi::types::{AgentToolResult, Block, Fields};
use crate::tools::path::WorkspaceRoot;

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
            "path": { "type": "string", "description": "Path to the file to read (relative or absolute)" },
            "offset": { "type": "integer", "minimum": 1, "description": "Line number to start reading from (1-indexed)" },
            "limit": { "type": "integer", "minimum": 1, "description": "Maximum number of lines to read" }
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
        "Read the contents of a file. Supports text files and images (jpg, png, gif, webp, bmp). Text output is truncated to {DEFAULT_MAX_LINES} lines or {}KB (whichever is hit first). Use offset and limit for large files.",
        DEFAULT_MAX_BYTES / 1024
    )
}

const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;
const PNG_SIGNATURE: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];

/// Sniff supported image MIME types matching Pi packages/coding-agent/src/utils/mime.ts.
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
    if bytes.starts_with(b"BM") && is_valid_bmp(bytes) {
        return Some("image/bmp");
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

fn is_valid_bmp(bytes: &[u8]) -> bool {
    if bytes.len() < 26 {
        return false;
    }
    let declared_size = u32::from_le_bytes([bytes[2], bytes[3], bytes[4], bytes[5]]);
    let pixel_offset = u32::from_le_bytes([bytes[10], bytes[11], bytes[12], bytes[13]]);
    let dib_size = u32::from_le_bytes([bytes[14], bytes[15], bytes[16], bytes[17]]);
    if declared_size != 0 && declared_size < 26 {
        return false;
    }
    if pixel_offset < 14 + dib_size {
        return false;
    }
    if declared_size != 0 && pixel_offset >= declared_size {
        return false;
    }
    let (planes, bpp) = if dib_size == 12 {
        (
            u16::from_le_bytes([bytes[22], bytes[23]]),
            u16::from_le_bytes([bytes[24], bytes[25]]),
        )
    } else if (40..=124).contains(&dib_size) {
        if bytes.len() < 30 {
            return false;
        }
        (
            u16::from_le_bytes([bytes[26], bytes[27]]),
            u16::from_le_bytes([bytes[28], bytes[29]]),
        )
    } else {
        return false;
    };
    planes == 1 && matches!(bpp, 1 | 4 | 8 | 16 | 24 | 32)
}

pub fn execute(workspace: &WorkspaceRoot, args: &Fields) -> Result<AgentToolResult, String> {
    let input: ReadInput = serde_json::from_value(Value::Object(args.clone()))
        .map_err(|err| format!("Invalid read arguments: {err}"))?;
    let abs = workspace.resolve_existing(&input.path)?;
    let bytes = fs::read(&abs).map_err(|err| format!("Failed to read {}: {err}", input.path))?;
    if let Some(mime_type) = detect_supported_image_mime_type(&bytes) {
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err(format!(
                "Image file {} is {} bytes, exceeds {}MB limit",
                input.path,
                bytes.len(),
                MAX_IMAGE_BYTES / (1024 * 1024)
            ));
        }
        let encoded = BASE64_STANDARD.encode(&bytes);
        return Ok(AgentToolResult {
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
        });
    }
    if bytes.contains(&0) {
        return Err(format!("Cannot read binary file: {}", input.path));
    }
    let text =
        String::from_utf8(bytes).map_err(|_| format!("File is not valid UTF-8: {}", input.path))?;

    let all_lines: Vec<&str> = text.split('\n').collect();
    let total_lines = all_lines.len();
    let start_line = input.offset.unwrap_or(1).saturating_sub(1);
    if start_line >= total_lines {
        return Err(format!(
            "Offset {} is beyond end of file ({total_lines} lines total)",
            input.offset.unwrap_or(1)
        ));
    }
    let end_line = match input.limit {
        Some(limit) => start_line.saturating_add(limit).min(total_lines),
        None => total_lines,
    };
    let selected = all_lines[start_line..end_line].join("\n");
    let truncation = truncate_head(
        &selected,
        TruncationOptions {
            max_lines: DEFAULT_MAX_LINES,
            max_bytes: DEFAULT_MAX_BYTES,
        },
    );

    let output_text = if truncation.first_line_exceeds_limit {
        let first_bytes = all_lines[start_line].len();
        format!(
            "[Line {} is {} bytes, exceeds {} bytes limit. Read cannot display this line.]",
            start_line + 1,
            first_bytes,
            DEFAULT_MAX_BYTES
        )
    } else if truncation.truncated {
        let shown_start = start_line + 1;
        let shown_end = start_line + truncation.output_lines;
        let next_offset = shown_end + 1;
        let reason = match truncation.truncated_by {
            Some(TruncationLimit::Lines) => format!("{DEFAULT_MAX_LINES} lines"),
            _ => format!("{}KB", DEFAULT_MAX_BYTES / 1024),
        };
        format!(
            "{}\n\n[Showing lines {shown_start}-{shown_end} of {total_lines} ({reason} limit). Use offset={next_offset} to continue.]",
            truncation.content
        )
    } else if end_line < total_lines {
        let remaining = total_lines - end_line;
        format!(
            "{}\n\n[{remaining} more lines in file. Use offset={} to continue.]",
            truncation.content,
            end_line + 1
        )
    } else {
        truncation.content
    };

    Ok(AgentToolResult {
        content: vec![Block::Text {
            text: output_text,
            metadata: Fields::new(),
        }],
        details: json!({
            "totalLines": total_lines,
            "startLine": start_line + 1,
            "truncated": truncation.truncated,
        }),
        terminate: None,
        metadata: Fields::new(),
    })
}
