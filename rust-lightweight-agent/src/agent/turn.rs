//! Agent turn loop (`run_agent_loop`, `run_agent_loop_continue`, `run_loop`), MIT see third_party/earendil/LICENSE.
//! Product adapters must disable steering and freeze the model per job.
use super::{
    events::EventStream,
    stream::stream_assistant_response,
    tools::{Tools, execute_parallel},
    types::*,
};
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Default,
    End,
    Continue,
}

/// Compute the consecutive identical failure streak for a canonical failure signature
/// (`canonical_tool + normalized_args + error_class`).
/// - `current == None` (success) resets the streak to `0`.
/// - `Some(sig)` matching `previous == Some((prev, count))` increments to `count + 1`.
/// - Otherwise returns `1`.
pub fn failure_streak(previous: Option<(&str, usize)>, current: Option<&str>) -> usize {
    let Some(sig) = current else {
        return 0;
    };
    match previous {
        Some((prev, count)) if prev == sig => count.saturating_add(1),
        _ => 1,
    }
}

/// Policy and transport stay with the host. No provider credentials in the core.
#[allow(async_fn_in_trait)]
pub trait Agent: Tools {
    fn thinking_level(&self) -> &str {
        "off"
    }
    fn declarations(&self) -> &[Value] {
        &[]
    }
    async fn steering(&mut self) -> Result<Vec<Message>, String> {
        Ok(vec![])
    }
    async fn follow_up(&mut self) -> Result<Vec<Message>, String> {
        Ok(vec![])
    }
    async fn prepare_next_turn(
        &mut self,
        _context: &mut AgentContext,
    ) -> Result<Vec<Message>, String> {
        Ok(vec![])
    }
    async fn prepare_request(&mut self, _context: &mut AgentContext) -> Result<(), String> {
        Ok(())
    }
    async fn transform_context(&mut self, messages: &[Message]) -> Result<Vec<Message>, String> {
        Ok(messages.to_vec())
    }
    async fn convert_to_llm(&mut self, messages: Vec<Message>) -> Result<Vec<Message>, String> {
        Ok(messages)
    }
    async fn stream(
        &mut self,
        messages: Vec<Message>,
    ) -> Result<EventStream<Value, Message>, String>;
    async fn finish_turn(
        &mut self,
        _context: &AgentContext,
        _assistant: &Message,
        _tools: &[Message],
    ) -> Result<Decision, String> {
        Ok(Decision::Default)
    }
}

pub async fn run_agent_loop(
    host: &mut impl Agent,
    mut context: AgentContext,
    prompts: Vec<Message>,
) -> Result<Vec<Message>, String> {
    let initial = declare_tool_changes(host, &context, prompts);
    context.messages.extend_from_slice(&initial);
    host.emit(AgentEvent::AgentStart)?;
    host.emit(AgentEvent::TurnStart)?;
    for m in &initial {
        emit_message(host, m)?;
    }
    run_loop(host, context, initial).await
}

pub async fn run_agent_loop_continue(
    host: &mut impl Agent,
    context: AgentContext,
) -> Result<Vec<Message>, String> {
    match context.messages.last() {
        None => return Err("Cannot continue: no messages in context".into()),
        Some(Message::Assistant { .. }) => {
            return Err("Cannot continue from message role: assistant".into());
        }
        _ => (),
    }
    host.emit(AgentEvent::AgentStart)?;
    host.emit(AgentEvent::TurnStart)?;
    run_loop(host, context, vec![]).await
}

fn emit_message(host: &mut impl Agent, m: &Message) -> Result<(), String> {
    host.emit(AgentEvent::MessageStart { message: m.clone() })?;
    host.emit(AgentEvent::MessageEnd { message: m.clone() })
}

async fn run_loop(
    host: &mut impl Agent,
    mut context: AgentContext,
    mut new: Vec<Message>,
) -> Result<Vec<Message>, String> {
    let mut pending = host.steering().await?;
    let mut completed = false;
    loop {
        let mut prepared = Vec::new();
        if completed {
            prepared = host.prepare_next_turn(&mut context).await?;
            if pending.is_empty() {
                pending = host.steering().await?;
            }
            host.emit(AgentEvent::TurnStart)?;
        }
        prepared.append(&mut pending);
        for m in declare_tool_changes(host, &context, prepared) {
            emit_message(host, &m)?;
            context.messages.push(m.clone());
            new.push(m);
        }
        host.prepare_request(&mut context).await?;
        let message = stream_assistant_response(host, &mut context).await?;
        new.push(message.clone());
        let Message::Assistant {
            content,
            stop_reason,
            ..
        } = &message
        else {
            return Err("expected assistant response".into());
        };
        let stopped = matches!(stop_reason, StopReason::Error | StopReason::Aborted);
        let (results, terminated) = if !stopped
            && content.iter().any(|b| matches!(b, Block::ToolCall(_)))
        {
            execute_parallel(host, &message, &context, *stop_reason == StopReason::Length).await?
        } else {
            (vec![], false)
        };
        let has_more = !results.is_empty() && !terminated;
        context.messages.extend_from_slice(&results);
        new.extend_from_slice(&results);
        let decision = host.finish_turn(&context, &message, &results).await?;
        host.emit(AgentEvent::TurnEnd {
            message,
            tool_results: results,
        })?;
        if stopped || decision == Decision::End {
            break;
        }
        completed = true;
        pending = host.steering().await?;
        if has_more || !pending.is_empty() {
            continue;
        }
        pending = host.follow_up().await?;
        if pending.is_empty() && decision != Decision::Continue {
            break;
        }
    }
    host.emit(AgentEvent::AgentEnd {
        messages: new.clone(),
    })?;
    Ok(new)
}

// Declare only changed tools delta on the final pending system message.
// Replay prior declarations in insertion order, as in ai/src/utils/transcript.ts.
fn declare_tool_changes(
    host: &mut impl Agent,
    context: &AgentContext,
    mut pending: Vec<Message>,
) -> Vec<Message> {
    let index = pending
        .iter()
        .rposition(|m| matches!(m, Message::System { .. }));
    let mut empty_fields = Fields::new();
    if let Some(Message::System { metadata, .. }) = index.map(|i| &mut pending[i]) {
        for key in ["toolsAdded", "toolsRemoved"] {
            if let Some(v) = metadata.remove(key) {
                empty_fields.insert(key.into(), v);
            }
        }
    }
    let mut previous: Vec<&Value> = vec![];
    for msg in context.messages.iter().chain(&pending) {
        if let Message::System { metadata, .. } = msg {
            for tool in metadata
                .get("toolsRemoved")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                previous.retain(|item| item["name"] != tool["name"]);
            }
            for tool in metadata
                .get("toolsAdded")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(item) = previous.iter_mut().find(|v| v["name"] == tool["name"]) {
                    *item = tool;
                } else {
                    previous.push(tool);
                }
            }
        }
    }
    let project = |tool: &Value| {
        Value::Object(
            ["name", "description", "parameters", "constrainedSampling"]
                .into_iter()
                .filter_map(|key| tool.get(key).map(|v| (key.to_string(), v.clone())))
                .collect(),
        )
    };
    let previous: Vec<Value> = previous.into_iter().map(project).collect();
    let current: Vec<Value> = host.declarations().iter().map(project).collect();
    let added: Vec<Value> = current
        .iter()
        .filter(|t| !previous.contains(t))
        .cloned()
        .collect();
    let removed: Vec<Value> = previous
        .into_iter()
        .filter(|t| !current.contains(t))
        .map(|t| json!({"name":t["name"]}))
        .collect();
    if added.is_empty() && removed.is_empty() {
        if empty_fields
            .values()
            .all(|v| v.as_array().is_some_and(Vec::is_empty))
            && let Some(Message::System { metadata, .. }) = index.map(|i| &mut pending[i])
        {
            metadata.extend(empty_fields);
        }
        return pending;
    }
    let i = index.unwrap_or_else(|| {
        pending.insert(
            0,
            Message::System {
                content: UserContent::Text(String::new()),
                metadata: Fields::from_iter([("timestamp".into(), host.timestamp_ms().into())]),
            },
        );
        0
    });
    if let Message::System { metadata, .. } = &mut pending[i] {
        if !added.is_empty() {
            metadata.insert("toolsAdded".into(), Value::Array(added));
        }
        if !removed.is_empty() {
            metadata.insert("toolsRemoved".into(), Value::Array(removed));
        }
    }
    pending
}
