//! Interactive `ask_user` coding tool for dispatching questions/confirmations to a frontend.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::agent::interactions::{
    InteractionKind, InteractionOption, InteractionRequest, InteractionResponse, InteractionRisk,
    now_unix_ms,
};
use crate::agent::types::{AgentToolResult, Block, Fields};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AskUserOptionInput {
    #[serde(default)]
    pub id: Option<String>,
    pub label: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AskUserInput {
    pub question: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub options: Vec<AskUserOptionInput>,
    #[serde(default, alias = "multi_select")]
    pub multi_select: bool,
    #[serde(default, alias = "allow_free_text")]
    pub allow_free_text: Option<bool>,
    #[serde(default, alias = "default_value")]
    pub default_value: Option<String>,
}

pub fn validate_input(args: &Fields) -> Result<AskUserInput, String> {
    let input: AskUserInput = serde_json::from_value(Value::Object(args.clone()))
        .map_err(|e| format!("Invalid ask_user arguments: {e}"))?;
    if input.question.trim().is_empty() {
        return Err("ask_user requires a non-empty question".into());
    }
    if let Some(ref k) = input.kind {
        let lower = k.trim().to_ascii_lowercase();
        if !matches!(lower.as_str(), "question" | "confirm") {
            return Err(format!(
                "Invalid ask_user kind {k:?} (expected 'question' or 'confirm')"
            ));
        }
    }
    for opt in &input.options {
        if opt.label.trim().is_empty() {
            return Err("ask_user option label must not be empty".into());
        }
    }
    Ok(input)
}

pub fn to_interaction_request(tool_call_id: &str, input: &AskUserInput) -> InteractionRequest {
    let kind = match input
        .kind
        .as_deref()
        .map(str::trim)
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("confirm") => InteractionKind::Confirm,
        _ => InteractionKind::Question,
    };

    let mut options: Vec<InteractionOption> = input
        .options
        .iter()
        .enumerate()
        .map(|(idx, opt)| {
            let id = opt
                .id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| sanitize_option_id(&opt.label, idx));
            InteractionOption {
                id,
                label: opt.label.clone(),
                description: opt.description.clone(),
                style: None,
            }
        })
        .collect();

    if kind == InteractionKind::Confirm && options.is_empty() {
        options = vec![
            InteractionOption {
                id: "confirm".into(),
                label: "Confirm".into(),
                description: None,
                style: Some("primary".into()),
            },
            InteractionOption {
                id: "cancel".into(),
                label: "Cancel".into(),
                description: None,
                style: Some("danger".into()),
            },
        ];
    }

    let allow_free_text = input.allow_free_text.unwrap_or(options.is_empty());

    InteractionRequest {
        request_id: String::new(),
        kind,
        tool_call_id: Some(tool_call_id.to_owned()),
        tool_name: Some("ask_user".into()),
        title: input
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(if kind == InteractionKind::Confirm {
                "Confirmation requested"
            } else {
                "Question from agent"
            })
            .to_owned(),
        description: input.question.clone(),
        risk: Some(InteractionRisk::Low),
        payload: json!({
            "question": input.question,
            "defaultValue": input.default_value,
        }),
        options,
        allow_free_text,
        multi_select: input.multi_select,
        default_value: input.default_value.clone(),
        created_at_ms: now_unix_ms(),
    }
}

pub fn format_response(
    input: &AskUserInput,
    resp: &InteractionResponse,
) -> Result<AgentToolResult, String> {
    let decision = resp.decision.trim().to_ascii_lowercase();
    let cancelled = matches!(decision.as_str(), "cancel" | "dismiss" | "deny");
    let mut metadata = Fields::new();
    if cancelled {
        metadata.insert("isError".into(), Value::Bool(true));
        return Ok(AgentToolResult {
            content: vec![Block::Text {
                text: match resp
                    .text
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    Some(reason) => format!("User cancelled the prompt ({reason})."),
                    None => "User cancelled the prompt.".into(),
                },
                metadata: Fields::new(),
            }],
            details: json!({
                "requestId": resp.request_id,
                "answered": false,
                "decision": resp.decision,
                "selected": resp.selected,
                "text": resp.text,
            }),
            terminate: None,
            metadata,
        });
    }

    let mut parts = Vec::new();
    if !resp.selected.is_empty() {
        let labels: Vec<String> = resp
            .selected
            .iter()
            .map(|sel| {
                input
                    .options
                    .iter()
                    .find(|o| o.id.as_deref() == Some(sel.as_str()))
                    .map(|o| format!("{} ({sel})", o.label))
                    .unwrap_or_else(|| sel.clone())
            })
            .collect();
        parts.push(format!("selected=[{}]", labels.join(", ")));
    }
    if let Some(txt) = resp
        .text
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        parts.push(format!("answer={txt:?}"));
    }
    if parts.is_empty() && !decision.is_empty() {
        parts.push(format!("decision={decision}"));
    }
    let summary = if parts.is_empty() {
        "User confirmed.".to_owned()
    } else {
        format!("User response: {}", parts.join("; "))
    };

    Ok(AgentToolResult {
        content: vec![Block::Text {
            text: summary,
            metadata: Fields::new(),
        }],
        details: json!({
            "requestId": resp.request_id,
            "answered": true,
            "decision": resp.decision,
            "selected": resp.selected,
            "text": resp.text,
        }),
        terminate: None,
        metadata: Fields::new(),
    })
}

fn sanitize_option_id(label: &str, idx: usize) -> String {
    let slug: String = label
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect();
    let trimmed = slug.trim_matches('_');
    if trimmed.is_empty() {
        format!("opt_{}", idx + 1)
    } else {
        trimmed.to_owned()
    }
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "question": { "type": "string", "description": "Question or confirmation prompt to display in the user frontend" },
            "title": { "type": "string", "description": "Short dialog/card title" },
            "kind": { "type": "string", "enum": ["question", "confirm"], "description": "Interaction style (default: question)" },
            "options": {
                "type": "array",
                "description": "Optional selectable choices",
                "items": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string" },
                        "label": { "type": "string" },
                        "description": { "type": "string" }
                    },
                    "required": ["label"],
                    "additionalProperties": false
                }
            },
            "multiSelect": { "type": "boolean", "description": "Allow selecting multiple options" },
            "allowFreeText": { "type": "boolean", "description": "Allow custom text reply" },
            "defaultValue": { "type": "string", "description": "Fallback value used in --non-interactive mode" }
        },
        "required": ["question"],
        "additionalProperties": false
    })
}

pub fn description() -> &'static str {
    "Ask the user a question or request confirmation through the connected frontend and wait for their structured answer."
}

pub fn snippet() -> &'static str {
    "Ask the user a clarifying question or confirmation via FE"
}

pub fn guidelines() -> Vec<String> {
    vec![
        "Use ask_user only when a requirement or risky decision genuinely needs human input."
            .into(),
        "Provide concise options when finite choices exist, or allowFreeText for open answers."
            .into(),
    ]
}
