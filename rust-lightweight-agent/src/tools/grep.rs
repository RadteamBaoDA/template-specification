//! Content search tool on the `ignore` walker + `regex`
//! (MIT, see third_party/earendil/LICENSE).

use std::fs;
use std::io::Read;

use ignore::WalkBuilder;
use regex::RegexBuilder;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::agent::types::{AgentToolResult, Block, Fields};
use crate::tools::path::{WorkspaceRoot, glob_filter};
use crate::tools::truncate::{Keep, truncate_output};

const DEFAULT_LIMIT: usize = 100;
const MAX_LIMIT: usize = 1000;
const MAX_CONTEXT: usize = 20;
const MAX_LINE_CHARS: usize = 2000;
// author's call: files above 10 MiB are skipped, never read whole.
const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
const BINARY_SNIFF_BYTES: usize = 8192;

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
            "context": { "type": "integer", "minimum": 0, "description": "Number of lines before and after each match (default: 0, max: 20)" },
            "limit": { "type": "integer", "minimum": 1, "description": "Maximum number of matches to return (default: 100, max: 1000)" }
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
        "Search file contents for a pattern. Returns matching lines grouped by file with line numbers. Respects .gitignore and .git/info/exclude, includes hidden files, skips .git, binary files and files over 10 MiB. Returns at most {DEFAULT_LIMIT} matches by default (max {MAX_LIMIT}); lines are cut at {MAX_LINE_CHARS} chars."
    )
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

/// File contents, or `None` when the file is over the size cap, unreadable, or binary (NUL in first 8 KiB).
fn read_text_bytes(path: &std::path::Path) -> Option<Vec<u8>> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() > MAX_FILE_BYTES {
        return None;
    }
    let mut file = fs::File::open(path).ok()?;
    let mut bytes = vec![0u8; (meta.len() as usize).min(BINARY_SNIFF_BYTES)];
    file.read_exact(&mut bytes).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    file.read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

pub fn execute(
    workspace: &WorkspaceRoot,
    args: &Fields,
    spill_dir: &std::path::Path,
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
    if !target.is_file() && !target.is_dir() {
        return Err(format!(
            "Path is neither a file nor directory: {}",
            target.display()
        ));
    }
    let limit = input.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let ctx = input.context.unwrap_or(0).min(MAX_CONTEXT);

    let mut walker = WalkBuilder::new(&target);
    walker
        .hidden(false)
        .git_ignore(true)
        .git_exclude(true)
        .parents(true)
        .require_git(false)
        .follow_links(false)
        .sort_by_file_name(Ord::cmp)
        .filter_entry(|e| e.file_name() != ".git");
    let glob = match input.glob.as_deref() {
        Some(g) if target.is_dir() => Some(glob_filter(&target, g)?),
        _ => None,
    };

    let mut out = String::new();
    let mut count = 0usize;
    let mut more = false;

    'walk: for entry in walker.build() {
        if cancel.is_cancelled() {
            return Err("Operation aborted".into());
        }
        let Ok(entry) = entry else { continue };
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        if glob
            .as_ref()
            .is_some_and(|g| !g.matched(entry.path(), false).is_ignore())
        {
            continue;
        }
        let Some(bytes) = read_text_bytes(entry.path()) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        let lines: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches('\r')).collect();
        let mut emitted = vec![false; lines.len()];
        let mut section = String::new();

        for (idx, line) in lines.iter().enumerate() {
            if !regex.is_match(line) {
                continue;
            }
            if count >= limit {
                more = true;
                break;
            }
            count += 1;
            let start = idx.saturating_sub(ctx);
            let end = (idx + ctx + 1).min(lines.len());
            for i in start..end {
                if std::mem::replace(&mut emitted[i], true) {
                    continue;
                }
                let sep = if i == idx { ':' } else { '-' };
                section.push_str(&format!("\n  Line {}{sep} {}", i + 1, clip(lines[i])));
            }
        }
        if !section.is_empty() {
            out.push_str(&format!(
                "\n{}:{section}",
                workspace.rel_posix(entry.path())
            ));
        }
        if more {
            break 'walk;
        }
    }

    if count == 0 {
        return Ok(text_result("No files found".into(), json!({})));
    }
    let mut text = format!(
        "Found {count} matches{}{out}",
        if more {
            " (more matches available)"
        } else {
            ""
        }
    );
    if more {
        text.push_str("\n(Results truncated. Consider using a more specific path or pattern.)");
    }
    let capped = truncate_output(&text, Keep::Head, spill_dir);
    Ok(text_result(
        capped.text,
        json!({ "matches": count, "truncated": more || capped.truncated }),
    ))
}

fn clip(line: &str) -> String {
    match line.char_indices().nth(MAX_LINE_CHARS) {
        Some((i, _)) => format!("{}...", &line[..i]),
        None => line.to_owned(),
    }
}
