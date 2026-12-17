//! Glob file search tool on the `ignore` walker (MIT, see third_party/earendil/LICENSE).

use ignore::WalkBuilder;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::agent::types::{AgentToolResult, Block, Fields};
use crate::tools::path::{WorkspaceRoot, glob_filter};
use crate::tools::truncate::{Keep, truncate_output};

const DEFAULT_LIMIT: usize = 100;
const MAX_LIMIT: usize = 1000;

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
            "limit": { "type": "integer", "minimum": 1, "description": "Maximum number of results (default: 100)" }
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
        "Search for files by glob pattern. Returns workspace-relative file paths, sorted by name. Respects .gitignore and .git/info/exclude, skips hidden files and directories unless the pattern names a dot segment (e.g. `.github/**`), always skips .git. Returns at most {DEFAULT_LIMIT} results by default (max {MAX_LIMIT})."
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

/// `.git` is never walked. Other dot entries are walked only when the pattern names a dot segment.
/// The search root (depth 0) is always kept.
fn keep_entry(depth: usize, name: &str, wants_dot: bool) -> bool {
    if depth == 0 {
        return true;
    }
    if name == ".git" {
        return false;
    }
    !name.starts_with('.') || wants_dot
}

/// True when some `/`-separated segment of the pattern is a dot name such as `.github` or `.env*`.
fn pattern_names_dot_segment(pattern: &str) -> bool {
    pattern
        .split('/')
        .any(|s| s.starts_with('.') && s != "." && s != "..")
}

pub fn execute(
    workspace: &WorkspaceRoot,
    args: &Fields,
    spill_dir: &std::path::Path,
    cancel: &CancellationToken,
) -> Result<AgentToolResult, String> {
    let input: FindInput = serde_json::from_value(Value::Object(args.clone()))
        .map_err(|err| format!("Invalid find arguments: {err}"))?;
    if input.pattern.trim().is_empty() {
        return Err("Find pattern must not be empty".into());
    }
    let root = workspace.resolve_existing(input.path.as_deref().unwrap_or("."))?;
    if !root.is_dir() {
        return Err(format!("Not a directory: {}", root.display()));
    }
    let limit = input.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);

    let glob = glob_filter(&root, &input.pattern)?;
    let wants_dot = pattern_names_dot_segment(&input.pattern);

    let walker = WalkBuilder::new(&root)
        // hidden skipped via filter_entry, not `.hidden(true)`, so it also holds for whitelisted names
        .hidden(false)
        .git_ignore(true)
        .git_exclude(true)
        .parents(true)
        .require_git(false)
        .follow_links(false)
        .sort_by_file_name(Ord::cmp)
        .filter_entry(move |e| keep_entry(e.depth(), &e.file_name().to_string_lossy(), wants_dot))
        .build();

    let mut found: Vec<String> = Vec::new();
    let mut more = false;
    for entry in walker {
        if cancel.is_cancelled() {
            return Err("Operation aborted".into());
        }
        let Ok(entry) = entry else { continue };
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        if !glob.matched(entry.path(), false).is_ignore() {
            continue;
        }
        if found.len() >= limit {
            more = true;
            break;
        }
        found.push(workspace.rel_posix(entry.path()));
    }

    if found.is_empty() {
        return Ok(text_result("No files found".into(), json!({})));
    }
    let mut text = found.join("\n");
    if more {
        text.push_str(&format!(
            "\n(Results are truncated: showing first {limit} results. Consider using a more specific path or pattern.)"
        ));
    }
    let capped = truncate_output(&text, Keep::Head, spill_dir);
    Ok(text_result(
        capped.text,
        json!({ "truncated": more || capped.truncated }),
    ))
}
