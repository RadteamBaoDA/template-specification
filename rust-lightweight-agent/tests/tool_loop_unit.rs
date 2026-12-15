use rust_lightweight_agent::agent::tools::{ToolBlock, ToolResultPatch, Tools, execute_sequential};
use rust_lightweight_agent::agent::types::{
    AgentContext, AgentEvent, AgentToolResult, Block, Fields, Message, StopReason, ToolCall,
};
use serde_json::{Value, json};

#[derive(Default)]
struct Host {
    events: Vec<AgentEvent>,
    executions: Vec<String>,
    aborted: bool,
    abort_in_before: bool,
    abort_in_execute: bool,
    clock: f64,
    block: Option<ToolBlock>,
    patch: Option<ToolResultPatch>,
    after_error: bool,
    fail_progress: bool,
}

impl Tools for Host {
    fn emit(&mut self, event: AgentEvent) -> Result<(), String> {
        if self.fail_progress && matches!(event, AgentEvent::ToolExecutionUpdate { .. }) {
            return Err("sink closed".into());
        }
        self.events.push(event);
        Ok(())
    }

    fn has_tool(&self, name: &str) -> bool {
        name == "echo"
    }

    fn is_aborted(&self) -> bool {
        self.aborted
    }

    fn prepare_arguments(&mut self, tool_call: &ToolCall) -> Result<Fields, String> {
        let mut args = tool_call.arguments.clone();
        if let Some(value) = args.remove("oldValue") {
            args.insert("value".into(), value);
        }
        Ok(args)
    }

    fn validate_arguments(&mut self, prepared: &ToolCall) -> Result<Fields, String> {
        let args = &prepared.arguments;
        if args.get("value").and_then(Value::as_str).is_none() {
            return Err("value must be a string".into());
        }
        Ok(args.clone())
    }

    async fn before_tool_call(
        &mut self,
        _assistant: &Message,
        _context: &AgentContext,
        call: &ToolCall,
        args: &Fields,
    ) -> Result<Option<ToolBlock>, String> {
        if call.arguments.contains_key("oldValue") {
            assert!(!args.contains_key("oldValue"));
            assert_eq!(args["value"], call.arguments["oldValue"]);
        }
        if self.abort_in_before {
            self.aborted = true;
        }
        Ok(self.block.clone())
    }

    fn monotonic_ms(&mut self) -> f64 {
        self.clock
    }

    fn timestamp_ms(&mut self) -> u64 {
        42
    }

    async fn execute(
        &mut self,
        tool_call: &ToolCall,
        args: &Fields,
        on_progress: &mut dyn FnMut(&mut Self, Value),
    ) -> Result<AgentToolResult, String> {
        self.executions.push(tool_call.id.clone());
        on_progress(
            self,
            json!({"content": [], "details": {"phase": "running"}}),
        );
        assert!(
            self.fail_progress
                || matches!(
                    self.events.last(),
                    Some(AgentEvent::ToolExecutionUpdate { .. })
                ),
            "progress must reach the sink during execution"
        );
        self.clock += 2.7;
        if self.abort_in_execute {
            self.aborted = true;
            return Err("interrupted".into());
        }
        let value = args["value"].as_str().unwrap();
        Ok(AgentToolResult {
            content: vec![text(value)],
            details: json!({"value":value}),
            terminate: (value == "stop").then_some(true),
            metadata: object(
                json!({"usage":{"input":1},"structuredContent":{"value":value},"isError":value == "failure"}),
            ),
        })
    }

    async fn after_tool_call(
        &mut self,
        _assistant: &Message,
        _context: &AgentContext,
        _tool_call: &ToolCall,
        _args: &Fields,
        _result: &AgentToolResult,
        _is_error: bool,
    ) -> Result<Option<ToolResultPatch>, String> {
        self.clock += 20.0;
        if self.after_error {
            return Err("after hook failed".into());
        }
        Ok(self.patch.clone())
    }
}

fn object(value: Value) -> Fields {
    value.as_object().unwrap().clone()
}

fn text(value: &str) -> Block {
    Block::Text {
        text: value.into(),
        metadata: Fields::new(),
    }
}

fn assistant(calls: &[(&str, &str, Value)]) -> Message {
    Message::Assistant {
        content: calls
            .iter()
            .map(|(id, name, arguments)| {
                Block::ToolCall(ToolCall {
                    id: (*id).into(),
                    name: (*name).into(),
                    arguments: object(arguments.clone()),
                    metadata: Fields::new(),
                })
            })
            .collect(),
        stop_reason: StopReason::ToolUse,
        metadata: Fields::new(),
    }
}

async fn run(
    host: &mut Host,
    calls: &[(&str, &str, Value)],
    truncated: bool,
) -> (Vec<Message>, bool) {
    execute_sequential(host, &assistant(calls), &AgentContext::default(), truncated)
        .await
        .unwrap()
}

fn result_texts(messages: &[Message]) -> Vec<(&str, &str, bool)> {
    messages
        .iter()
        .map(|message| match message {
            Message::ToolResult {
                tool_call_id,
                content,
                is_error,
                ..
            } => match &content[..] {
                [Block::Text { text, .. }] => (tool_call_id.as_str(), text.as_str(), *is_error),
                _ => panic!("expected one text block"),
            },
            _ => panic!("expected a tool result"),
        })
        .collect()
}

#[tokio::test]
async fn prepares_before_validation_and_emits_each_call_in_order_with_raw_arguments() {
    let mut host = Host::default();
    let (messages, terminate) = run(
        &mut host,
        &[
            ("one", "echo", json!({"oldValue":"first"})),
            ("two", "echo", json!({"value":"second"})),
        ],
        false,
    )
    .await;
    assert_eq!(
        result_texts(&messages),
        [("one", "first", false), ("two", "second", false)]
    );
    assert!(!terminate);
    for (index, (expected_id, raw_args)) in [
        ("one", json!({"oldValue":"first"})),
        ("two", json!({"value":"second"})),
    ]
    .into_iter()
    .enumerate()
    {
        let batch_start = index * 5;
        let raw_args = object(raw_args);
        assert_eq!(
            host.events[batch_start],
            AgentEvent::ToolExecutionStart {
                tool_call_id: expected_id.into(),
                tool_name: "echo".into(),
                args: raw_args.clone()
            }
        );
        assert_eq!(
            host.events[batch_start + 1],
            AgentEvent::ToolExecutionUpdate {
                tool_call_id: expected_id.into(),
                tool_name: "echo".into(),
                args: raw_args,
                partial_result: json!({"content": [], "details": {"phase": "running"}})
            }
        );
        assert!(
            matches!(&host.events[batch_start+2], AgentEvent::ToolExecutionEnd { tool_call_id, duration_ms:Some(3), .. } if tool_call_id == expected_id)
        );
        assert_eq!(
            host.events[batch_start + 3],
            AgentEvent::MessageStart {
                message: messages[index].clone()
            }
        );
        assert_eq!(
            host.events[batch_start + 4],
            AgentEvent::MessageEnd {
                message: messages[index].clone()
            }
        );
    }
    assert_eq!(host.events.len(), 10);
    assert_eq!(
        serde_json::to_value(&messages[0]).unwrap(),
        json!({"role":"toolResult", "toolCallId":"one", "toolName":"echo", "content":[{"type":"text", "text":"first"}], "details":{"value":"first"}, "usage":{"input":1}, "isError":false, "durationMs":3, "timestamp":42})
    );
}

#[tokio::test]
async fn invalid_and_unknown_calls_produce_correlated_errors_without_execution() {
    let mut host = Host::default();
    let (messages, terminate) = run(
        &mut host,
        &[
            ("bad", "echo", json!({"value":12})),
            ("unknown", "other", json!({})),
        ],
        false,
    )
    .await;
    assert_eq!(
        result_texts(&messages),
        [
            ("bad", "value must be a string", true),
            ("unknown", "Tool other not found", true)
        ]
    );
    assert!(!terminate);
    assert!(host.executions.is_empty());
    assert!(host.events.iter().all(|event| !matches!(
        event,
        AgentEvent::ToolExecutionUpdate { .. }
            | AgentEvent::ToolExecutionEnd {
                duration_ms: Some(_),
                ..
            }
    )));
}

#[tokio::test]
async fn truncated_call_is_answered_without_touching_the_host_tool() {
    let mut host = Host {
        block: Some(ToolBlock {
            reason: Some("would invoke hook".into()),
            terminate: true,
        }),
        ..Host::default()
    };
    let (messages, terminate) =
        run(&mut host, &[("one", "echo", json!({"value":"hel"}))], true).await;
    assert_eq!(
        result_texts(&messages),
        [(
            "one",
            "Tool call \"echo\" was not executed: the response hit the output token limit, so its arguments may be truncated. Re-issue the tool call with complete arguments.",
            true
        )]
    );
    assert!(!terminate);
    assert!(host.executions.is_empty());
    assert!(matches!(
        &host.events[..],
        [
            AgentEvent::ToolExecutionStart { .. },
            AgentEvent::ToolExecutionEnd {
                duration_ms: None,
                ..
            },
            AgentEvent::MessageStart { .. },
            AgentEvent::MessageEnd { .. }
        ]
    ));
}

#[tokio::test]
async fn abort_during_execution_still_answers_every_remaining_call() {
    let mut host = Host {
        abort_in_execute: true,
        ..Host::default()
    };
    let (messages, terminate) = run(
        &mut host,
        &[
            ("one", "echo", json!({"value":"first"})),
            ("two", "echo", json!({"value":"second"})),
            ("three", "echo", json!({"value":"third"})),
        ],
        false,
    )
    .await;
    assert_eq!(
        result_texts(&messages),
        [
            ("one", "interrupted", true),
            ("two", "Operation aborted", true),
            ("three", "Operation aborted", true)
        ]
    );
    assert_eq!(host.executions, ["one"]);
    let ended: Vec<_> = host
        .events
        .iter()
        .filter_map(|event| match event {
            AgentEvent::ToolExecutionEnd {
                tool_call_id,
                duration_ms,
                ..
            } => Some((tool_call_id.as_str(), *duration_ms)),
            _ => None,
        })
        .collect();
    assert_eq!(ended, [("one", Some(3)), ("two", None), ("three", None)]);
    assert!(!terminate);
}

#[tokio::test]
async fn abort_during_before_hook_takes_precedence_over_a_hook_block() {
    let mut host = Host {
        abort_in_before: true,
        block: Some(ToolBlock {
            reason: None,
            terminate: true,
        }),
        ..Host::default()
    };
    let (messages, terminate) =
        run(&mut host, &[("one", "echo", json!({"value":"ok"}))], false).await;
    assert_eq!(
        result_texts(&messages),
        [("one", "Operation aborted", true)]
    );
    assert!(!terminate);
    assert!(host.executions.is_empty());
}

#[tokio::test]
async fn a_terminating_hook_block_keeps_the_tool_unexecuted() {
    let mut host = Host {
        block: Some(ToolBlock {
            reason: Some("Blocked by policy".into()),
            terminate: true,
        }),
        ..Host::default()
    };
    let (messages, terminate) =
        run(&mut host, &[("one", "echo", json!({"value":"ok"}))], false).await;
    assert_eq!(
        result_texts(&messages),
        [("one", "Blocked by policy", true)]
    );
    assert!(terminate);
    assert!(host.executions.is_empty());
}

#[tokio::test]
async fn termination_requires_every_call_in_a_nonempty_batch_to_request_it() {
    for (args, expected) in [
        (vec![], false),
        (
            vec![
                ("one", "echo", json!({"value":"stop"})),
                ("two", "echo", json!({"value":"ok"})),
            ],
            false,
        ),
        (
            vec![
                ("one", "echo", json!({"value":"stop"})),
                ("two", "echo", json!({"value":"stop"})),
            ],
            true,
        ),
    ] {
        let mut host = Host::default();
        let (messages, terminate) = run(&mut host, &args, false).await;
        assert_eq!(messages.len(), args.len());
        assert_eq!(terminate, expected);
    }
}

#[tokio::test]
async fn after_patch_replaces_requested_fields_and_discards_stale_structured_content() {
    let mut host = Host {
        patch: Some(ToolResultPatch {
            content: Some(vec![text("patched")]),
            usage: Some(json!({"input":5})),
            terminate: Some(true),
            is_error: Some(false),
            ..ToolResultPatch::default()
        }),
        ..Host::default()
    };
    let (messages, terminate) = run(
        &mut host,
        &[("one", "echo", json!({"value":"failure"}))],
        false,
    )
    .await;
    assert_eq!(result_texts(&messages), [("one", "patched", false)]);
    assert!(terminate);
    let AgentEvent::ToolExecutionEnd {
        result,
        is_error,
        duration_ms,
        ..
    } = &host.events[2]
    else {
        panic!("expected execution end")
    };
    assert!(!is_error);
    assert_eq!(result.details, json!({"value":"failure"}));
    assert!(!result.metadata.contains_key("structuredContent"));
    assert_eq!(result.metadata["usage"], json!({"input":5}));
    assert_eq!(*duration_ms, Some(3));
}

#[tokio::test]
async fn an_after_hook_error_replaces_the_result_without_erasing_execution_duration() {
    let mut host = Host {
        after_error: true,
        ..Host::default()
    };
    let (messages, terminate) = run(
        &mut host,
        &[("one", "echo", json!({"value":"stop"}))],
        false,
    )
    .await;
    assert_eq!(
        result_texts(&messages),
        [("one", "after hook failed", true)]
    );
    assert!(!terminate);
    assert!(matches!(
        &host.events[2],
        AgentEvent::ToolExecutionEnd {
            duration_ms: Some(3),
            ..
        }
    ));
}

#[tokio::test]
async fn a_progress_sink_failure_prevents_final_events() {
    let mut host = Host {
        fail_progress: true,
        ..Host::default()
    };
    let result = execute_sequential(
        &mut host,
        &assistant(&[("one", "echo", json!({"value":"ok"}))]),
        &AgentContext::default(),
        false,
    )
    .await;
    assert_eq!(result, Err("sink closed".into()));
    assert!(matches!(
        &host.events[..],
        [AgentEvent::ToolExecutionStart { .. }]
    ));
}
