//! Content search tool using pure-Rust regex
//! (MIT, see third_party/earendil/LICENSE).

use std::fs;
use std::path::{Path, PathBuf};

use regex::RegexBuilder;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::agent::text::{DEFAULT_MAX_BYTES, TruncationOptions, truncate_head, truncate_line};
use crate::agent::types::{AgentToolResult, Block, Fields};
use crate::tools::path::{GitIgnore, WorkspaceRoot, glob_matches};

const DEFAULT_LIMIT: usize = 100;
const GREP_MAX_LINE_LENGTH: usize = 500;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrepInput {
    pub pattern: String,
    pub path: Option<String>,
    pub glob: Option<String>,
    #[serde(rename = "ignoreCase")]
    pub ignore_case: Option<bool>,
    pub literal: Option<bool>,
    pub context: Option<usize>,
    pub limit: Option<usize>,
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "pattern": { "type": "string", "description": "Search pattern (regex or literal string)" },
            "path": { "type": "string", "description": "Directory or file to search (default: current directory)" },
            "glob": { "type": "string", "description": "Filter files by glob pattern relative to path" },
            "ignoreCase": { "type": "boolean", "description": "Case-insensitive search (default: false)" },
            "literal": { "type": "boolean", "description": "Treat pattern as literal string instead of regex (default: false)" },
            "context": { "type": "integer", "minimum": 0, "description": "Number of lines before and after each match (default: 0)" },
            "limit": { "type": "integer", "minimum": 1, "description": "Maximum number of matches to return (default: 100)" }
        },
        "required": ["pattern"],
        "additionalProperties": false
    })
}

pub fn snippet() -> &'static str {
    "Search file contents for patterns (respects .gitignore)"
}

pub fn description() -> String {
    format!(
        "Search file contents for a pattern. Returns matching lines with file paths and line numbers. Respects .gitignore. Output is truncated to {DEFAULT_LIMIT} matches or {}KB.",
        DEFAULT_MAX_BYTES / 1024
    )
}

pub fn execute(
    workspace: &WorkspaceRoot,
    args: &Fields,
    cancel: &CancellationToken,
) -> Result<AgentToolResult, String> {
    let input: GrepInput = serde_json::from_value(Value::Object(args.clone()))
        .map_err(|err| format!("Invalid grep arguments: {err}"))?;
    if input.pattern.is_empty() {
        return Err("Search pattern must not be empty".into());
    }

    let raw_pattern = if input.literal == Some(true) {
        regex::escape(&input.pattern)
    } else {
        input.pattern.clone()
    };
    let regex = RegexBuilder::new(&raw_pattern)
        .case_insensitive(input.ignore_case == Some(true))
        .build()
        .map_err(|err| format!("Invalid search regex: {err}"))?;

    let target = workspace.resolve_existing(input.path.as_deref().unwrap_or("."))?;
    let effective_limit = input.limit.unwrap_or(DEFAULT_LIMIT).max(1);
    let context_lines = input.context.unwrap_or(0);

    let mut files = Vec::new();
    if target.is_file() {
        files.push(target.clone());
    } else if target.is_dir() {
        let mut ig = GitIgnore::default();
        collect_files(&target, &target, &mut ig, &mut files, cancel);
        if cancel.is_cancelled() {
            return Err("Operation aborted".into());
        }
        files.sort();
    } else {
        return Err(format!(
            "Path is neither a file nor directory: {}",
            target.display()
        ));
    }

    let single_file = target.is_file();
    let mut output_lines = Vec::new();
    let mut match_count = 0usize;
    let mut match_limit_reached = false;
    let mut any_line_truncated = false;

    'outer: for file in files {
        if cancel.is_cancelled() {
            return Err("Operation aborted".into());
        }
        let rel = if single_file {
            workspace.rel_posix(&file)
        } else {
            file.strip_prefix(&target)
                .unwrap_or(&file)
                .to_string_lossy()
                .replace('\\', "/")
        };
        if let Some(ref glob) = input.glob
            && !single_file
            && !glob_matches(glob, &rel)
        {
            continue;
        }
        let Ok(bytes) = fs::read(&file) else {
            continue;
        };
        if bytes.contains(&0) {
            continue;
        }
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        let lines: Vec<&str> = text.split('\n').collect();
        let mut emitted = vec![false; lines.len()];

        for (idx, line) in lines.iter().enumerate() {
            if !regex.is_match(line.trim_end_matches('\r')) {
                continue;
            }
            match_count += 1;
            let start = idx.saturating_sub(context_lines);
            let end = (idx + context_lines + 1).min(lines.len());
            for (line_idx, content) in lines.iter().enumerate().take(end).skip(start) {
                if emitted[line_idx] {
                    continue;
                }
                emitted[line_idx] = true;
                let clean = content.trim_end_matches('\r');
                let (clipped, truncated) = truncate_line(clean, GREP_MAX_LINE_LENGTH);
                if truncated {
                    any_line_truncated = true;
                }
                let sep = if line_idx == idx { ':' } else { '-' };
                output_lines.push(format!("{rel}{sep}{}{sep} {clipped}", line_idx + 1));
            }
            if match_count >= effective_limit {
                match_limit_reached = true;
                break 'outer;
            }
        }
    }

    if output_lines.is_empty() {
        return Ok(AgentToolResult {
            content: vec![Block::Text {
                text: "No matches found".into(),
                metadata: Fields::new(),
            }],
            details: Value::Object(Fields::new()),
            terminate: None,
            metadata: Fields::new(),
        });
    }

    let joined = output_lines.join("\n");
    let truncation = truncate_head(
        &joined,
        TruncationOptions {
            max_lines: usize::MAX,
            max_bytes: DEFAULT_MAX_BYTES,
        },
    );

    let mut text = truncation.content.clone();
    let mut notices = Vec::new();
    if match_limit_reached {
        notices.push(format!("{effective_limit} matches limit reached"));
    }
    if truncation.truncated {
        notices.push(format!("{}KB limit reached", DEFAULT_MAX_BYTES / 1024));
    }
    if any_line_truncated {
        notices.push(format!(
            "Some lines truncated to {GREP_MAX_LINE_LENGTH} chars"
        ));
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
            "matches": match_count,
            "matchLimitReached": match_limit_reached.then_some(effective_limit),
            "linesTruncated": any_line_truncated,
            "truncated": truncation.truncated,
        }),
        terminate: None,
        metadata: Fields::new(),
    })
}

fn collect_files(
    dir: &Path,
    root: &Path,
    ig: &mut GitIgnore,
    out: &mut Vec<PathBuf>,
    cancel: &CancellationToken,
) {
    ig.load_dir(dir, root);
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    paths.sort();

    for path in paths {
        if cancel.is_cancelled() {
            return;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name == ".git" || name == "node_modules" {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let is_dir = meta.is_dir();
        if ig.is_ignored(&rel, is_dir) {
            continue;
        }
        if is_dir {
            collect_files(&path, root, ig, out, cancel);
        } else if meta.is_file() {
            out.push(path);
        }
    }
}
