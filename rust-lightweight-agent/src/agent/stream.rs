//! Port of agent-loop.ts:390–485. Provider IO is injected by the host.
use super::{turn::Agent, types::*};
use serde_json::Value;

pub(super) async fn stream_assistant_response(
    host: &mut impl Agent,
    context: &mut AgentContext,
) -> Result<Message, String> {
    let transformed = host.transform_context(&context.messages).await?;
    let converted = host.convert_to_llm(transformed).await?;
    let mut response = host.stream(converted).await?;
    let start = context.messages.len();
    while let Some(event) = response.recv().await {
        let kind = event["type"]
            .as_str()
            .ok_or("missing response event type")?;
        match kind {
            "done" | "error" => break,
            "start" | "text_start" | "text_delta" | "text_end" | "thinking_start"
            | "thinking_delta" | "thinking_end" | "toolcall_start" | "toolcall_delta"
            | "toolcall_end" => {
                if kind != "start" && context.messages.len() == start {
                    continue;
                }
                let partial: Message =
                    serde_json::from_value(event["partial"].clone()).map_err(|e| e.to_string())?;
                if !matches!(partial, Message::Assistant { .. }) {
                    return Err("non-assistant partial".into());
                }
                if kind == "start" {
                    if context.messages.len() != start {
                        return Err("duplicate stream start".into());
                    }
                    context.messages.push(partial.clone());
                    host.emit(AgentEvent::MessageStart { message: partial })?;
                } else {
                    context.messages[start] = partial.clone();
                    host.emit(AgentEvent::MessageUpdate {
                        message: partial,
                        assistant_message_event: event,
                    })?;
                }
            }
            _ => return Err("unknown stream event".into()),
        }
    }
    let mut message = response.result().await.map_err(|e| e.to_string())?.clone();
    let Message::Assistant {
        stop_reason,
        metadata,
        content,
        ..
    } = &mut message
    else {
        return Err("invalid response role".into());
    };
    if *stop_reason == StopReason::Pending {
        return Err("pending is not terminal".into());
    }
    // A stopped response may carry half-streamed tool calls that will never get a result.
    if matches!(*stop_reason, StopReason::Error | StopReason::Aborted) {
        content.retain(|b| !matches!(b, Block::ToolCall(_)));
    }
    for block in content.iter_mut() {
        if let Block::ToolCall(call) = block
            && let Some(name) = host.canonical_tool_name(&call.name)
        {
            call.name = name;
        }
    }
    metadata.insert(
        "thinkingLevel".into(),
        Value::String(host.thinking_level().into()),
    );
    if context.messages.len() > start {
        context.messages[start] = message.clone();
    } else {
        context.messages.push(message.clone());
        host.emit(AgentEvent::MessageStart {
            message: message.clone(),
        })?;
    }
    host.emit(AgentEvent::MessageEnd {
        message: message.clone(),
    })?;
    Ok(message)
}
