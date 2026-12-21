//! Sequential and parallel tool batch execution helpers (MIT, see third_party/earendil/LICENSE).

use super::types::{AgentContext, AgentEvent, AgentToolResult, Block, Fields, Message, ToolCall};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ToolExecutionMode {
    #[default]
    Sequential,
    Parallel,
}

#[derive(Clone, Debug)]
pub struct ToolBlock {
    pub reason: Option<String>,
    pub terminate: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ToolResultPatch {
    pub content: Option<Vec<Block>>,
    pub details: Option<Value>,
    pub usage: Option<Value>,
    pub structured_content: Option<Value>,
    pub terminate: Option<bool>,
    pub is_error: Option<bool>,
}

#[allow(async_fn_in_trait)]
pub trait Tools: Sized {
    fn emit(&mut self, event: AgentEvent) -> Result<(), String>;
    fn has_tool(&self, name: &str) -> bool;
    fn monotonic_ms(&mut self) -> f64;
    fn timestamp_ms(&mut self) -> u64;

    fn is_aborted(&self) -> bool {
        false
    }

    fn tool_execution_mode(&self) -> ToolExecutionMode {
        ToolExecutionMode::Sequential
    }

    fn is_tool_sequential(&self, _name: &str) -> bool {
        false
    }

    fn is_tool_parallel_safe(&self, name: &str) -> bool {
        !self.is_tool_sequential(name)
    }

    fn max_parallel_tools(&self) -> usize {
        4
    }

    /// Canonical tool name for a case-variant call name, if any.
    fn canonical_tool_name(&self, _name: &str) -> Option<String> {
        None
    }

    async fn execute_batch_parallel(
        &mut self,
        prepared: Vec<(ToolCall, Fields)>,
    ) -> Result<Vec<(ToolCall, Fields, Result<AgentToolResult, String>, u64)>, String> {
        let mut results = Vec::with_capacity(prepared.len());
        for (call, args) in prepared {
            let started_at = self.monotonic_ms();
            let mut progress_error = None;
            let res = self
                .execute(&call, &args, &mut |host, partial_result| {
                    if progress_error.is_none() {
                        progress_error = host
                            .emit(AgentEvent::ToolExecutionUpdate {
                                tool_call_id: call.id.clone(),
                                tool_name: call.name.clone(),
                                args: call.arguments.clone(),
                                partial_result,
                            })
                            .err();
                    }
                })
                .await;
            let duration_ms = (self.monotonic_ms() - started_at).round() as u64;
            if let Some(err) = progress_error {
                return Err(err);
            }
            results.push((call, args, res, duration_ms));
        }
        Ok(results)
    }

    fn prepare_arguments(&mut self, tool_call: &ToolCall) -> Result<Fields, String> {
        Ok(tool_call.arguments.clone())
    }

    /// Validate the prepared call against its declaration and return the validated arguments.
    fn validate_arguments(&mut self, prepared: &ToolCall) -> Result<Fields, String>;

    async fn before_tool_call(
        &mut self,
        _assistant: &Message,
        _context: &AgentContext,
        _tool_call: &ToolCall,
        _args: &Fields,
    ) -> Result<Option<ToolBlock>, String> {
        Ok(None)
    }

    /// Call `on_progress(self, partial_result)` to emit an update during execution.
    async fn execute(
        &mut self,
        tool_call: &ToolCall,
        args: &Fields,
        on_progress: &mut dyn FnMut(&mut Self, Value),
    ) -> Result<AgentToolResult, String>;

    async fn after_tool_call(
        &mut self,
        _assistant: &Message,
        _context: &AgentContext,
        _tool_call: &ToolCall,
        _args: &Fields,
        _result: &AgentToolResult,
        _is_error: bool,
    ) -> Result<Option<ToolResultPatch>, String> {
        Ok(None)
    }
}

/// Partition a slice of parallel-safety flags into contiguous parallel runs of
/// `true` and singleton `i..i+1` barriers for each `false`.
pub fn batch_ranges(parallel_safe: &[bool]) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let mut i = 0;
    while i < parallel_safe.len() {
        if parallel_safe[i] {
            let start = i;
            while i < parallel_safe.len() && parallel_safe[i] {
                i += 1;
            }
            ranges.push(start..i);
        } else {
            ranges.push(i..i + 1);
            i += 1;
        }
    }
    ranges
}

pub async fn execute_sequential<T: Tools>(
    host: &mut T,
    assistant: &Message,
    context: &AgentContext,
    truncated: bool,
) -> Result<(Vec<Message>, bool), String> {
    let Message::Assistant { content, .. } = assistant else {
        return Err("expected an assistant message for tool execution".into());
    };

    let mut messages = Vec::new();
    let mut all_terminate = true;
    for tool_call in content.iter().filter_map(|block| match block {
        Block::ToolCall(call) => Some(call),
        _ => None,
    }) {
        let outcome =
            execute_single_tool_call(host, assistant, context, tool_call, truncated).await?;
        emit_tool_result_message(host, tool_call, outcome, &mut all_terminate, &mut messages)?;
    }

    let terminate = !messages.is_empty() && all_terminate;
    Ok((messages, terminate))
}

pub async fn execute_parallel<T: Tools>(
    host: &mut T,
    assistant: &Message,
    context: &AgentContext,
    truncated: bool,
) -> Result<(Vec<Message>, bool), String> {
    if truncated || host.tool_execution_mode() == ToolExecutionMode::Sequential {
        return execute_sequential(host, assistant, context, truncated).await;
    }
    let Message::Assistant { content, .. } = assistant else {
        return Err("expected an assistant message for tool execution".into());
    };
    let tool_calls: Vec<&ToolCall> = content
        .iter()
        .filter_map(|block| match block {
            Block::ToolCall(call) => Some(call),
            _ => None,
        })
        .collect();
    if tool_calls.len() <= 1 {
        return execute_sequential(host, assistant, context, false).await;
    }

    let parallel_safe: Vec<bool> = tool_calls
        .iter()
        .map(|tc| host.is_tool_parallel_safe(&tc.name))
        .collect();
    let ranges = batch_ranges(&parallel_safe);
    let max_parallel = host.max_parallel_tools().max(1);

    let mut messages = Vec::with_capacity(tool_calls.len());
    let mut all_terminate = true;

    for range in ranges {
        if host.is_aborted() {
            abort_remaining(
                host,
                &tool_calls[range.start..],
                &mut all_terminate,
                &mut messages,
            )?;
            break;
        }
        if range.len() == 1 {
            let tool_call = tool_calls[range.start];
            let outcome =
                execute_single_tool_call(host, assistant, context, tool_call, false).await?;
            emit_tool_result_message(host, tool_call, outcome, &mut all_terminate, &mut messages)?;
            continue;
        }

        let mut chunk_start = range.start;
        let mut aborted = false;
        while chunk_start < range.end {
            if host.is_aborted() {
                abort_remaining(
                    host,
                    &tool_calls[chunk_start..],
                    &mut all_terminate,
                    &mut messages,
                )?;
                aborted = true;
                break;
            }
            let chunk_end = (chunk_start + max_parallel).min(range.end);
            let chunk = &tool_calls[chunk_start..chunk_end];
            if chunk.len() == 1 {
                let tool_call = chunk[0];
                let outcome =
                    execute_single_tool_call(host, assistant, context, tool_call, false).await?;
                emit_tool_result_message(
                    host,
                    tool_call,
                    outcome,
                    &mut all_terminate,
                    &mut messages,
                )?;
                chunk_start = chunk_end;
                continue;
            }

            let mut slots: Vec<Option<(ToolCall, ToolOutcome)>> =
                (0..chunk.len()).map(|_| None).collect();
            let mut runnable: Vec<(usize, ToolCall, Fields)> = Vec::new();

            for (slot, tool_call) in chunk.iter().enumerate() {
                host.emit(AgentEvent::ToolExecutionStart {
                    tool_call_id: tool_call.id.clone(),
                    tool_name: tool_call.name.clone(),
                    args: tool_call.arguments.clone(),
                })?;
                match prepare_tool_call(host, assistant, context, tool_call).await {
                    Err(immediate) => {
                        host.emit(AgentEvent::ToolExecutionEnd {
                            tool_call_id: tool_call.id.clone(),
                            tool_name: tool_call.name.clone(),
                            result: immediate.result.clone(),
                            is_error: immediate.is_error,
                            duration_ms: immediate.duration_ms,
                        })?;
                        slots[slot] = Some(((*tool_call).clone(), immediate));
                    }
                    Ok(args) => runnable.push((slot, (*tool_call).clone(), args)),
                }
            }

            if !runnable.is_empty() {
                if host.is_aborted() {
                    for (slot, call, _) in runnable {
                        let outcome = ToolOutcome::error("Operation aborted");
                        host.emit(AgentEvent::ToolExecutionEnd {
                            tool_call_id: call.id.clone(),
                            tool_name: call.name.clone(),
                            result: outcome.result.clone(),
                            is_error: outcome.is_error,
                            duration_ms: outcome.duration_ms,
                        })?;
                        slots[slot] = Some((call, outcome));
                    }
                } else {
                    let slot_indices: Vec<usize> =
                        runnable.iter().map(|(slot, _, _)| *slot).collect();
                    let batch_input: Vec<(ToolCall, Fields)> = runnable
                        .into_iter()
                        .map(|(_, call, args)| (call, args))
                        .collect();
                    let batch_out = host.execute_batch_parallel(batch_input).await?;
                    if batch_out.len() != slot_indices.len() {
                        return Err(format!(
                            "execute_batch_parallel returned {} results for {} calls",
                            batch_out.len(),
                            slot_indices.len()
                        ));
                    }
                    for (slot, (call, args, executed, duration_ms)) in
                        slot_indices.into_iter().zip(batch_out)
                    {
                        let initial = outcome_from_execution(executed, duration_ms);
                        let finalized = finalize_executed_tool_call(
                            host, assistant, context, &call, &args, initial,
                        )
                        .await;
                        host.emit(AgentEvent::ToolExecutionEnd {
                            tool_call_id: call.id.clone(),
                            tool_name: call.name.clone(),
                            result: finalized.result.clone(),
                            is_error: finalized.is_error,
                            duration_ms: finalized.duration_ms,
                        })?;
                        slots[slot] = Some((call, finalized));
                    }
                }
            }

            for (tool_call, outcome) in slots.into_iter().flatten() {
                emit_tool_result_message(
                    host,
                    &tool_call,
                    outcome,
                    &mut all_terminate,
                    &mut messages,
                )?;
            }

            chunk_start = chunk_end;
        }
        if aborted {
            break;
        }
    }

    let terminate = !messages.is_empty() && all_terminate;
    Ok((messages, terminate))
}

async fn execute_single_tool_call<T: Tools>(
    host: &mut T,
    assistant: &Message,
    context: &AgentContext,
    tool_call: &ToolCall,
    truncated: bool,
) -> Result<ToolOutcome, String> {
    host.emit(AgentEvent::ToolExecutionStart {
        tool_call_id: tool_call.id.clone(),
        tool_name: tool_call.name.clone(),
        args: tool_call.arguments.clone(),
    })?;

    let outcome = if truncated {
        ToolOutcome::error(format!(
            "Tool call \"{}\" was not executed: the response hit the output token limit, so its arguments may be truncated. Re-issue the tool call with complete arguments.",
            tool_call.name,
        ))
    } else {
        match prepare_tool_call(host, assistant, context, tool_call).await {
            Err(immediate) => immediate,
            Ok(args) => {
                let executed = execute_prepared_tool_call(host, tool_call, &args).await?;
                finalize_executed_tool_call(host, assistant, context, tool_call, &args, executed)
                    .await
            }
        }
    };

    host.emit(AgentEvent::ToolExecutionEnd {
        tool_call_id: tool_call.id.clone(),
        tool_name: tool_call.name.clone(),
        result: outcome.result.clone(),
        is_error: outcome.is_error,
        duration_ms: outcome.duration_ms,
    })?;
    Ok(outcome)
}

fn abort_remaining<T: Tools>(
    host: &mut T,
    remaining: &[&ToolCall],
    all_terminate: &mut bool,
    messages: &mut Vec<Message>,
) -> Result<(), String> {
    for tool_call in remaining {
        host.emit(AgentEvent::ToolExecutionStart {
            tool_call_id: tool_call.id.clone(),
            tool_name: tool_call.name.clone(),
            args: tool_call.arguments.clone(),
        })?;
        let outcome = ToolOutcome::error("Operation aborted");
        host.emit(AgentEvent::ToolExecutionEnd {
            tool_call_id: tool_call.id.clone(),
            tool_name: tool_call.name.clone(),
            result: outcome.result.clone(),
            is_error: outcome.is_error,
            duration_ms: outcome.duration_ms,
        })?;
        emit_tool_result_message(host, tool_call, outcome, all_terminate, messages)?;
    }
    Ok(())
}

fn emit_tool_result_message<T: Tools>(
    host: &mut T,
    tool_call: &ToolCall,
    outcome: ToolOutcome,
    all_terminate: &mut bool,
    messages: &mut Vec<Message>,
) -> Result<(), String> {
    *all_terminate &= outcome.result.terminate == Some(true);
    let message = create_tool_result_message(tool_call, outcome, host.timestamp_ms());
    host.emit(AgentEvent::MessageStart {
        message: message.clone(),
    })?;
    host.emit(AgentEvent::MessageEnd {
        message: message.clone(),
    })?;
    messages.push(message);
    Ok(())
}

struct ToolOutcome {
    result: AgentToolResult,
    is_error: bool,
    duration_ms: Option<u64>,
}

impl ToolOutcome {
    fn error(message: impl Into<String>) -> Self {
        Self {
            result: AgentToolResult {
                content: vec![Block::Text {
                    text: message.into(),
                    metadata: Fields::new(),
                }],
                details: Value::Object(Fields::new()),
                terminate: None,
                metadata: Fields::new(),
            },
            is_error: true,
            duration_ms: None,
        }
    }
}

async fn prepare_tool_call<T: Tools>(
    host: &mut T,
    assistant: &Message,
    context: &AgentContext,
    tool_call: &ToolCall,
) -> Result<Fields, ToolOutcome> {
    if host.is_aborted() {
        return Err(ToolOutcome::error("Operation aborted"));
    }
    if !host.has_tool(&tool_call.name) {
        return Err(ToolOutcome::error(format!(
            "Tool {} not found",
            tool_call.name
        )));
    }

    let arguments = host
        .prepare_arguments(tool_call)
        .map_err(ToolOutcome::error)?;
    let prepared = ToolCall {
        arguments,
        ..tool_call.clone()
    };
    let args = host
        .validate_arguments(&prepared)
        .map_err(ToolOutcome::error)?;
    let before = host
        .before_tool_call(assistant, context, tool_call, &args)
        .await
        .map_err(ToolOutcome::error)?;
    if host.is_aborted() {
        return Err(ToolOutcome::error("Operation aborted"));
    }
    if let Some(block) = before {
        let reason = block.reason.filter(|reason| !reason.is_empty());
        let mut outcome =
            ToolOutcome::error(reason.as_deref().unwrap_or("Tool execution was blocked"));
        outcome.result.terminate = block.terminate.then_some(true);
        return Err(outcome);
    }

    Ok(args)
}

async fn execute_prepared_tool_call<T: Tools>(
    host: &mut T,
    tool_call: &ToolCall,
    args: &Fields,
) -> Result<ToolOutcome, String> {
    let mut progress_error = None;
    let started_at = host.monotonic_ms();
    let executed = host
        .execute(tool_call, args, &mut |host, partial_result| {
            if progress_error.is_none() {
                progress_error = host
                    .emit(AgentEvent::ToolExecutionUpdate {
                        tool_call_id: tool_call.id.clone(),
                        tool_name: tool_call.name.clone(),
                        args: tool_call.arguments.clone(),
                        partial_result,
                    })
                    .err();
            }
        })
        .await;
    let duration_ms = (host.monotonic_ms() - started_at).round() as u64;
    if let Some(error) = progress_error {
        return Err(error);
    }

    let outcome = outcome_from_execution(executed, duration_ms);
    Ok(outcome)
}

fn outcome_from_execution(
    executed: Result<AgentToolResult, String>,
    duration_ms: u64,
) -> ToolOutcome {
    match executed {
        Ok(result) => ToolOutcome {
            is_error: result.metadata.get("isError") == Some(&Value::Bool(true)),
            result,
            duration_ms: Some(duration_ms),
        },
        Err(error) => ToolOutcome {
            duration_ms: Some(duration_ms),
            ..ToolOutcome::error(error)
        },
    }
}

async fn finalize_executed_tool_call<T: Tools>(
    host: &mut T,
    assistant: &Message,
    context: &AgentContext,
    tool_call: &ToolCall,
    args: &Fields,
    mut executed: ToolOutcome,
) -> ToolOutcome {
    let after = host
        .after_tool_call(
            assistant,
            context,
            tool_call,
            args,
            &executed.result,
            executed.is_error,
        )
        .await;
    match after {
        Ok(Some(patch)) => {
            apply_result_patch(&mut executed, patch);
            executed
        }
        Ok(None) => executed,
        Err(error) => ToolOutcome {
            duration_ms: executed.duration_ms,
            ..ToolOutcome::error(error)
        },
    }
}

fn apply_result_patch(executed: &mut ToolOutcome, patch: ToolResultPatch) {
    let result = &mut executed.result;
    if let Some(structured_content) = patch.structured_content.filter(|value| !value.is_null()) {
        result
            .metadata
            .insert("structuredContent".into(), structured_content);
    } else if patch.content.is_some() {
        result.metadata.remove("structuredContent");
    }
    if let Some(content) = patch.content {
        result.content = content;
    }
    if let Some(details) = patch.details.filter(|value| !value.is_null()) {
        result.details = details;
    }
    if let Some(usage) = patch.usage.filter(|value| !value.is_null()) {
        result.metadata.insert("usage".into(), usage);
    }
    result.terminate = patch.terminate.or(result.terminate);
    executed.is_error = patch.is_error.unwrap_or(executed.is_error);
}

fn create_tool_result_message(
    tool_call: &ToolCall,
    outcome: ToolOutcome,
    timestamp: u64,
) -> Message {
    let mut result = outcome.result;
    let mut metadata = Fields::new();
    metadata.insert("details".into(), result.details);
    if let Some(usage) = result.metadata.remove("usage") {
        metadata.insert("usage".into(), usage);
    }
    if let Some(duration_ms) = outcome.duration_ms {
        metadata.insert("durationMs".into(), duration_ms.into());
    }
    metadata.insert("timestamp".into(), timestamp.into());

    Message::ToolResult {
        tool_call_id: tool_call.id.clone(),
        tool_name: tool_call.name.clone(),
        content: result.content,
        is_error: outcome.is_error,
        metadata,
    }
}
