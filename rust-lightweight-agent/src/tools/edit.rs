//! Exact/fuzzy file edit tool (MIT, see third_party/earendil/LICENSE).

use std::fs;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::agent::diff::{EditOp, apply_edits_to_original_content};
use crate::agent::types::{AgentToolResult, Block, Fields};
use crate::tools::path::WorkspaceRoot;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SingleEditInput {
    #[serde(rename = "oldText")]
    pub old_text: String,
    #[serde(rename = "newText")]
    pub new_text: String,
    #[serde(rename = "replaceAll", default)]
    pub replace_all: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditInput {
    pub path: String,
    pub edits: Vec<SingleEditInput>,
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": { "type": "string", "description": "Path to the file to edit (relative or absolute)" },
            "edits": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "oldText": { "type": "string", "description": "Exact text for one targeted replacement. Must be unique in the original file." },
                        "newText": { "type": "string", "description": "Replacement text for this targeted edit." },
                        "replaceAll": { "type": "boolean", "description": "Replace every occurrence of oldText (default false)" }
                    },
                    "required": ["oldText", "newText"],
                    "additionalProperties": false
                },
                "minItems": 1
            }
        },
        "required": ["path", "edits"],
        "additionalProperties": false
    })
}

pub fn snippet() -> &'static str {
    "Make precise file edits with exact text replacement, including multiple disjoint edits in one call"
}

pub fn guidelines() -> Vec<String> {
    vec![
        "Use edit for targeted changes. Batch changes to one file in a single call.".into(),
        "Each edits[].oldText must exactly and uniquely match the original file. Keep matches short and non-overlapping; merge nearby changes without including large unchanged regions.".into(),
    ]
}

pub fn description() -> &'static str {
    "Edit a single file using exact text replacement. The file must be read first with the read tool, and must not have changed since. Every edits[].oldText must match a unique, non-overlapping region of the original file."
}

pub fn prepare_arguments(raw: &Fields) -> Fields {
    let mut args = raw.clone();
    if let Some(Value::String(encoded)) = args.get("edits").cloned()
        && let Ok(parsed) = serde_json::from_str::<Value>(&encoded)
    {
        match parsed {
            Value::Array(_) => {
                args.insert("edits".into(), parsed);
            }
            Value::Object(_) if is_single_edit(&parsed) => {
                args.insert("edits".into(), Value::Array(vec![parsed]));
            }
            _ => {}
        }
    } else if let Some(val) = args.get("edits").cloned()
        && val.is_object()
        && is_single_edit(&val)
    {
        args.insert("edits".into(), Value::Array(vec![val]));
    }

    if let (Some(Value::String(old_text)), Some(Value::String(new_text))) =
        (args.get("oldText").cloned(), args.get("newText").cloned())
    {
        let mut edits = match args.get("edits") {
            Some(Value::Array(arr)) => arr.clone(),
            _ => Vec::new(),
        };
        let mut obj = Map::new();
        obj.insert("oldText".into(), Value::String(old_text));
        obj.insert("newText".into(), Value::String(new_text));
        // A top-level `replaceAll` belongs to the top-level pair it came with.
        if let Some(all) = args.remove("replaceAll") {
            obj.insert("replaceAll".into(), all);
        }
        edits.push(Value::Object(obj));
        args.remove("oldText");
        args.remove("newText");
        args.insert("edits".into(), Value::Array(edits));
    }

    args
}

fn is_single_edit(value: &Value) -> bool {
    value.as_object().is_some_and(|m| {
        m.get("oldText").is_some_and(Value::is_string)
            && m.get("newText").is_some_and(Value::is_string)
    })
}

pub fn execute(workspace: &WorkspaceRoot, args: &Fields) -> Result<AgentToolResult, String> {
    let input: EditInput = serde_json::from_value(Value::Object(args.clone()))
        .map_err(|err| format!("Invalid edit arguments: {err}"))?;
    if input.edits.is_empty() {
        return Err(
            "Edit tool input is invalid. edits must contain at least one replacement.".into(),
        );
    }
    let abs = workspace.resolve_existing_for_write(&input.path)?;
    let raw_bytes =
        fs::read(&abs).map_err(|err| format!("Failed to read {}: {err}", input.path))?;
    if raw_bytes.contains(&0) {
        return Err(format!("Cannot edit binary file: {}", input.path));
    }
    let raw = String::from_utf8(raw_bytes)
        .map_err(|_| format!("File is not valid UTF-8: {}", input.path))?;

    let ops: Vec<EditOp> = input
        .edits
        .into_iter()
        .map(|e| EditOp {
            old_text: e.old_text,
            new_text: e.new_text,
            replace_all: e.replace_all,
        })
        .collect();
    let applied = apply_edits_to_original_content(&raw, &ops)?;
    crate::tools::write::write_preserving(&abs, applied.updated.as_bytes())
        .map_err(|err| format!("Failed to write {}: {err}", input.path))?;

    let rel = workspace.rel_posix(&abs);
    let diff_lines: Vec<&str> = applied.unified_diff.lines().collect();
    let shown = if diff_lines.len() > 60 {
        format!(
            "{}\n... ({} more diff lines)",
            diff_lines[..60].join("\n"),
            diff_lines.len() - 60
        )
    } else {
        diff_lines.join("\n")
    };
    let patch = format!("--- a/{rel}\n+++ b/{rel}\n{}", applied.unified_diff);
    Ok(AgentToolResult {
        content: vec![Block::Text {
            text: format!("Edit applied successfully.\n\n{shown}"),
            metadata: Fields::new(),
        }],
        details: json!({
            "diff": applied.unified_diff,
            "patch": patch,
            "firstChangedLine": applied.first_changed_line,
        }),
        terminate: None,
        metadata: Fields::new(),
    })
}
