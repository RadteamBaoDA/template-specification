//! Structured coding-plan / task DAG tool backed by crate::plan::validate.

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::agent::types::{AgentToolResult, Block, Fields};
use crate::plan::{Item as WirePlanItem, State as PlanItemState, validate as validate_plan_items};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CodingPlanItem {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub dependencies: Vec<String>,
    pub state: PlanItemState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CodingPlanState {
    pub revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default)]
    pub items: Vec<CodingPlanItem>,
}

pub type SharedPlan = Arc<Mutex<CodingPlanState>>;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdatePlanInput {
    pub summary: Option<String>,
    pub items: Vec<CodingPlanItem>,
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "summary": { "type": "string", "description": "Short summary of the overall plan" },
            "items": {
                "type": "array",
                "description": "Ordered DAG of tasks (max 20 items, at most 1 active at a time)",
                "items": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string", "description": "Unique task ID (e.g. step-1)" },
                        "title": { "type": "string", "description": "Concise task title" },
                        "dependencies": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "IDs of prerequisite tasks that must be done before this item is active/done"
                        },
                        "state": {
                            "type": "string",
                            "enum": ["pending", "active", "done", "blocked", "skipped"]
                        },
                        "note": { "type": "string", "description": "Optional status or result note" }
                    },
                    "required": ["id", "title", "state"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["items"],
        "additionalProperties": false
    })
}

pub fn snippet() -> &'static str {
    "Create and update the structured task plan DAG (pending, active, done, blocked, skipped)"
}

pub fn guidelines() -> Vec<String> {
    vec![
        "For multi-step tasks, call update_plan to track steps and keep at most one item active at a time."
            .into(),
    ]
}

pub fn description() -> &'static str {
    "Create or update the structured coding task plan (max 20 items, acyclic dependencies, at most 1 active item; active/done items require done dependencies)."
}

pub fn validate_input(args: &Fields) -> Result<UpdatePlanInput, String> {
    let input: UpdatePlanInput = serde_json::from_value(Value::Object(args.clone()))
        .map_err(|err| format!("Invalid update_plan arguments: {err}"))?;
    let wire_items: Vec<WirePlanItem> = input
        .items
        .iter()
        .map(|it| WirePlanItem {
            id: it.id.clone(),
            title: it.title.clone(),
            dependencies: it.dependencies.clone(),
            state: it.state,
            result_id: if it.state == PlanItemState::Done {
                Some(
                    it.note
                        .clone()
                        .filter(|n| !n.trim().is_empty())
                        .unwrap_or_else(|| format!("done:{}", it.id)),
                )
            } else {
                None
            },
        })
        .collect();
    validate_plan_items(&wire_items).map_err(|fault| {
        format!(
            "Invalid plan DAG ({fault:?}): ensure unique non-empty IDs/titles, max 20 items, no dependency cycles, at most 1 active item, and all dependencies of active/done items are done"
        )
    })?;
    Ok(input)
}

pub fn execute(plan: &SharedPlan, args: &Fields) -> Result<AgentToolResult, String> {
    let input = validate_input(args)?;
    let mut guard = plan.lock().unwrap();
    guard.revision += 1;
    guard.summary = input.summary;
    guard.items = input.items;
    let snapshot = guard.clone();
    drop(guard);

    let counts = summarize_counts(&snapshot.items);
    let rendered = render_plan_markdown(&snapshot);
    Ok(AgentToolResult {
        content: vec![Block::Text {
            text: rendered,
            metadata: Fields::new(),
        }],
        details: json!({
            "revision": snapshot.revision,
            "summary": snapshot.summary,
            "items": snapshot.items,
            "counts": counts,
        }),
        terminate: None,
        metadata: Fields::new(),
    })
}

pub fn render_plan_markdown(plan: &CodingPlanState) -> String {
    let mut lines = Vec::new();
    let header = match &plan.summary {
        Some(s) if !s.trim().is_empty() => format!("Plan rev {}: {}", plan.revision, s.trim()),
        _ => format!("Plan rev {} ({} items)", plan.revision, plan.items.len()),
    };
    lines.push(header);
    for item in &plan.items {
        let marker = match item.state {
            PlanItemState::Done => "[x]",
            PlanItemState::Active => "[*]",
            PlanItemState::Pending => "[ ]",
            PlanItemState::Blocked => "[!]",
            PlanItemState::Skipped => "[-]",
        };
        let deps = if item.dependencies.is_empty() {
            String::new()
        } else {
            format!(" (after: {})", item.dependencies.join(", "))
        };
        let note = match &item.note {
            Some(n) if !n.trim().is_empty() => format!(" — {}", n.trim()),
            _ => String::new(),
        };
        lines.push(format!(
            "- {marker} {}: {}{}{}",
            item.id, item.title, deps, note
        ));
    }
    lines.join("\n")
}

fn summarize_counts(items: &[CodingPlanItem]) -> Value {
    let mut done = 0usize;
    let mut active = 0usize;
    let mut pending = 0usize;
    let mut blocked = 0usize;
    let mut skipped = 0usize;
    for item in items {
        match item.state {
            PlanItemState::Done => done += 1,
            PlanItemState::Active => active += 1,
            PlanItemState::Pending => pending += 1,
            PlanItemState::Blocked => blocked += 1,
            PlanItemState::Skipped => skipped += 1,
        }
    }
    json!({
        "total": items.len(),
        "done": done,
        "active": active,
        "pending": pending,
        "blocked": blocked,
        "skipped": skipped,
    })
}
