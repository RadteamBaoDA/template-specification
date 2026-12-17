//! File write tool (MIT, see third_party/earendil/LICENSE).

use std::fs;
use std::path::Path;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::agent::types::{AgentToolResult, Block, Fields};
use crate::session::write_file_atomic;
use crate::tools::path::{WorkspaceRoot, clean_path};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WriteInput {
    pub path: String,
    pub content: String,
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": { "type": "string", "description": "Path to the file to write (relative or absolute)" },
            "content": { "type": "string", "description": "Content to write to the file" }
        },
        "required": ["path", "content"],
        "additionalProperties": false
    })
}

pub fn snippet() -> &'static str {
    "Create or overwrite files"
}

pub fn guidelines() -> Vec<String> {
    vec!["Use write only for new files or complete rewrites.".into()]
}

pub fn description() -> &'static str {
    "Write content to a file. Creates the file if it doesn't exist. Overwriting an existing file requires reading it first with the read tool, and it must not have changed since. Automatically creates parent directories."
}

pub fn execute(workspace: &WorkspaceRoot, args: &Fields) -> Result<AgentToolResult, String> {
    let input: WriteInput = serde_json::from_value(Value::Object(args.clone()))
        .map_err(|err| format!("Invalid write arguments: {err}"))?;
    let target = workspace.resolve_for_write(&input.path)?;
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("Failed to create parent directory: {err}"))?;
    }
    write_preserving(&target, input.content.as_bytes())
        .map_err(|err| format!("Failed to write {}: {err}", input.path))?;
    Ok(AgentToolResult {
        content: vec![Block::Text {
            text: format!("Successfully wrote to {}", input.path),
            metadata: Fields::new(),
        }],
        details: Value::Object(Fields::new()),
        terminate: None,
        metadata: Fields::new(),
    })
}

/// Write `bytes` to `target` atomically (temp + fsync + rename), keeping the existing file's
/// permissions and any symlink at `target` (the link's canonical target is written; callers
/// already jail-checked it: `resolve_for_write` canonicalizes an existing final component and
/// `resolve_existing_for_write` returns the canonical path).
///
/// Fallback rule: the original is only ever replaced by the final rename, so any atomic failure
/// (rename refused, read-only directory, temp write failed) leaves it untouched and we write in
/// place as before; an in-place failure is returned. An existing file that in-place writing
/// could not open for write (read-only bit, no write permission) is refused up front, so the
/// rename can never bypass it.
pub(crate) fn write_preserving(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let real = if fs::symlink_metadata(target).is_ok_and(|m| m.file_type().is_symlink()) {
        clean_path(fs::canonicalize(target)?)
    } else {
        target.to_path_buf()
    };
    // A new file has nothing to corrupt and must get the default mode (the atomic temp is
    // owner-only); a non-regular target (device, FIFO) must be written, not replaced.
    let Some(meta) = fs::metadata(&real).ok().filter(|m| m.is_file()) else {
        return fs::write(&real, bytes);
    };
    // Probe only: no create, no truncate. Fails exactly when `fs::write` would.
    fs::OpenOptions::new().write(true).open(&real)?;
    if write_file_atomic(&real, bytes, Some(meta.permissions())).is_ok() {
        return Ok(());
    }
    fs::write(&real, bytes)
}
