//! Port of Pi packages/coding-agent/src/core/tools/ls.ts (MIT, see third_party/pi/LICENSE).

use std::fs;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::pi::text::{DEFAULT_MAX_BYTES, TruncationOptions, truncate_head};
use crate::pi::types::{AgentToolResult, Block, Fields};
use crate::tools::path::WorkspaceRoot;

const DEFAULT_LIMIT: usize = 500;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LsInput {
    pub path: Option<String>,
    pub limit: Option<usize>,
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": { "type": "string", "description": "Directory to list (default: current directory)" },
            "limit": { "type": "integer", "minimum": 1, "description": "Maximum number of entries to return (default: 500)" }
        },
        "additionalProperties": false
    })
}

pub fn snippet() -> &'static str {
    "List directory contents"
}

pub fn description() -> String {
    format!(
        "List directory contents. Returns entries sorted alphabetically, with '/' suffix for directories. Includes dotfiles. Output is truncated to {DEFAULT_LIMIT} entries or {}KB.",
        DEFAULT_MAX_BYTES / 1024
    )
}

pub fn execute(workspace: &WorkspaceRoot, args: &Fields) -> Result<AgentToolResult, String> {
    let input: LsInput = serde_json::from_value(Value::Object(args.clone()))
        .map_err(|err| format!("Invalid ls arguments: {err}"))?;
    let dir = workspace.resolve_existing(input.path.as_deref().unwrap_or("."))?;
    if !dir.is_dir() {
        return Err(format!("Not a directory: {}", dir.display()));
    }
    let effective_limit = input.limit.unwrap_or(DEFAULT_LIMIT).max(1);

    let entries = fs::read_dir(&dir)
        .map_err(|err| format!("Cannot read directory {}: {err}", dir.display()))?;
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort_by_key(|a| a.to_lowercase());

    let mut results = Vec::new();
    let mut limit_reached = false;
    for name in names {
        if results.len() >= effective_limit {
            limit_reached = true;
            break;
        }
        let full = dir.join(&name);
        let Ok(meta) = fs::metadata(&full) else {
            continue;
        };
        if meta.is_dir() {
            results.push(format!("{name}/"));
        } else {
            results.push(name);
        }
    }

    if results.is_empty() {
        return Ok(AgentToolResult {
            content: vec![Block::Text {
                text: "(empty directory)".into(),
                metadata: Fields::new(),
            }],
            details: Value::Object(Fields::new()),
            terminate: None,
            metadata: Fields::new(),
        });
    }

    let joined = results.join("\n");
    let truncation = truncate_head(
        &joined,
        TruncationOptions {
            max_lines: usize::MAX,
            max_bytes: DEFAULT_MAX_BYTES,
        },
    );

    let mut text = truncation.content.clone();
    let mut notices = Vec::new();
    if limit_reached {
        notices.push(format!("{effective_limit} entries limit reached"));
    }
    if truncation.truncated {
        notices.push(format!("{}KB limit reached", DEFAULT_MAX_BYTES / 1024));
    }
    if !notices.is_empty() {
        text.push_str(&format!("\n\n[{}]", notices.join(". ")));
    }

    Ok(AgentToolResult {
        content: vec![Block::Text {
            text,
            metadata: Fields::new(),
        }],
        details: json!({
            "entryLimitReached": limit_reached.then_some(effective_limit),
            "truncated": truncation.truncated,
        }),
        terminate: None,
        metadata: Fields::new(),
    })
}
