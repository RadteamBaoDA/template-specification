//! Glob file search tool (MIT, see third_party/earendil/LICENSE).

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::agent::text::{DEFAULT_MAX_BYTES, TruncationOptions, truncate_head};
use crate::agent::types::{AgentToolResult, Block, Fields};
use crate::tools::path::{GitIgnore, WorkspaceRoot, glob_matches};

const DEFAULT_LIMIT: usize = 1000;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FindInput {
    pub pattern: String,
    pub path: Option<String>,
    pub limit: Option<usize>,
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "pattern": { "type": "string", "description": "Glob pattern relative to the search directory" },
            "path": { "type": "string", "description": "Directory to search in (default: current directory)" },
            "limit": { "type": "integer", "minimum": 1, "description": "Maximum number of results (default: 1000)" }
        },
        "required": ["pattern"],
        "additionalProperties": false
    })
}

pub fn snippet() -> &'static str {
    "Find files by glob pattern (respects .gitignore)"
}

pub fn description() -> String {
    format!(
        "Search for files by glob pattern. Returns matching file paths relative to the search directory. Respects .gitignore. Output is truncated to {DEFAULT_LIMIT} results or {}KB.",
        DEFAULT_MAX_BYTES / 1024
    )
}

pub fn execute(
    workspace: &WorkspaceRoot,
    args: &Fields,
    cancel: &CancellationToken,
) -> Result<AgentToolResult, String> {
    let input: FindInput = serde_json::from_value(Value::Object(args.clone()))
        .map_err(|err| format!("Invalid find arguments: {err}"))?;
    if input.pattern.trim().is_empty() {
        return Err("Find pattern must not be empty".into());
    }
    let search_root = workspace.resolve_existing(input.path.as_deref().unwrap_or("."))?;
    if !search_root.is_dir() {
        return Err(format!("Not a directory: {}", search_root.display()));
    }
    let effective_limit = input.limit.unwrap_or(DEFAULT_LIMIT).max(1);

    let mut matches = Vec::new();
    let mut ig = GitIgnore::default();
    let mut limit_reached = false;
    walk_find(
        &search_root,
        &search_root,
        &input.pattern,
        &mut ig,
        effective_limit,
        &mut matches,
        &mut limit_reached,
        cancel,
    );
    if cancel.is_cancelled() {
        return Err("Operation aborted".into());
    }

    if matches.is_empty() {
        return Ok(AgentToolResult {
            content: vec![Block::Text {
                text: "No files found matching pattern".into(),
                metadata: Fields::new(),
            }],
            details: Value::Object(Fields::new()),
            terminate: None,
            metadata: Fields::new(),
        });
    }

    matches.sort();
    let joined = matches.join("\n");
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
        notices.push(format!("{effective_limit} results limit reached"));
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
            "resultLimitReached": limit_reached.then_some(effective_limit),
            "truncated": truncation.truncated,
        }),
        terminate: None,
        metadata: Fields::new(),
    })
}

fn walk_find(
    dir: &Path,
    root: &Path,
    pattern: &str,
    ig: &mut GitIgnore,
    limit: usize,
    out: &mut Vec<String>,
    limit_reached: &mut bool,
    cancel: &CancellationToken,
) {
    if *limit_reached || cancel.is_cancelled() {
        return;
    }
    ig.load_dir(dir, root);
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    paths.sort();

    for path in paths {
        if *limit_reached || cancel.is_cancelled() {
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
            if glob_matches(pattern, &rel) {
                if out.len() >= limit {
                    *limit_reached = true;
                    return;
                }
                out.push(format!("{rel}/"));
            }
            walk_find(&path, root, pattern, ig, limit, out, limit_reached, cancel);
        } else if meta.is_file() && glob_matches(pattern, &rel) {
            if out.len() >= limit {
                *limit_reached = true;
                return;
            }
            out.push(rel);
        }
    }
}
