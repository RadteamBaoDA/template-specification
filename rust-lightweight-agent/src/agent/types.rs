//! Core domain message, content block, tool call, and event types (MIT, see third_party/earendil/LICENSE).
//! Domain messages only. The authenticated bridge has a separate, stricter schema.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
pub type Fields = Map<String, Value>;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum StopReason {
    Pending,
    Deferred,
    Stop,
    Length,
    ToolUse,
    Error,
    Aborted,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Fields,
    #[serde(flatten)]
    pub metadata: Fields,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Block {
    Text {
        text: String,
        #[serde(flatten)]
        metadata: Fields,
    },
    ToolCall(ToolCall),
    Thinking {
        thinking: String,
        #[serde(flatten)]
        metadata: Fields,
    },
    Image {
        data: String,
        #[serde(rename = "mimeType")]
        mime_type: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "role",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Message {
    User {
        content: UserContent,
        #[serde(flatten)]
        metadata: Fields,
    },
    System {
        content: UserContent,
        #[serde(flatten)]
        metadata: Fields,
    },
    Assistant {
        content: Vec<Block>,
        stop_reason: StopReason,
        #[serde(flatten)]
        metadata: Fields,
    },
    ToolResult {
        tool_call_id: String,
        tool_name: String,
        content: Vec<Block>,
        is_error: bool,
        #[serde(flatten)]
        metadata: Fields,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum UserContent {
    Text(String),
    Blocks(Vec<Block>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentToolResult {
    pub content: Vec<Block>,
    pub details: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminate: Option<bool>,
    #[serde(flatten)]
    pub metadata: Fields,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum AgentEvent {
    AdaptiveSelection {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        task_spec: Option<crate::adaptive::semantic::TaskSpec>,
        analysis: crate::adaptive::Analysis,
        revision: String,
        active: usize,
        deferred: usize,
        steps: Vec<String>,
    },
    AdaptiveMetrics {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        semantic: Option<crate::adaptive::semantic::Metrics>,
        outcome: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        format_passed: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        evidence_verified: Option<bool>,
        #[serde(default)]
        milestones_completed: usize,
        requests: usize,
        tool_calls: usize,
        tool_errors: usize,
        retries: usize,
        repairs: usize,
        checks: usize,
        compressed_observations: usize,
        elapsed_ms: u64,
    },
    AdaptiveProgress {
        family: String,
        stage: String,
        compact: bool,
        lesson: bool,
    },
    AgentStart,
    AgentEnd {
        messages: Vec<Message>,
    },
    TurnStart,
    TurnEnd {
        message: Message,
        tool_results: Vec<Message>,
    },
    MessageStart {
        message: Message,
    },
    MessageUpdate {
        message: Message,
        assistant_message_event: Value,
    },
    MessageEnd {
        message: Message,
    },
    ToolExecutionStart {
        tool_call_id: String,
        tool_name: String,
        args: Fields,
    },
    ToolExecutionUpdate {
        tool_call_id: String,
        tool_name: String,
        args: Fields,
        partial_result: Value,
    },
    ToolExecutionEnd {
        tool_call_id: String,
        tool_name: String,
        result: AgentToolResult,
        is_error: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u64>,
    },
}
#[derive(Clone, Debug, Default)]
pub struct AgentContext {
    pub messages: Vec<Message>,
}
