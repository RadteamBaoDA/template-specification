//! File write tool (MIT, see third_party/earendil/LICENSE).

use std::fs;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::agent::types::{AgentToolResult, Block, Fields};
use crate::tools::path::WorkspaceRoot;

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
    fs::write(&target, input.content.as_bytes())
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
