mod support;

#[tokio::test]
async fn tool_success() {
    support::assert_trace("tool-success").await;
}
#[tokio::test]
async fn malformed() {
    support::assert_trace("malformed").await;
}
#[tokio::test]
async fn truncated() {
    support::assert_trace("truncated").await;
}
#[tokio::test]
async fn sequential_abort() {
    support::assert_trace("sequential-abort").await;
}
#[tokio::test]
async fn hook_denial() {
    support::assert_trace("hook-denial").await;
}
#[tokio::test]
async fn termination() {
    support::assert_trace("termination").await;
}

#[tokio::test]
async fn achl_budget_stop() {
    use rust_lightweight_agent::harness::{AchlRunBudget, try_reserve_credit};
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    // Atomic single-credit reservation under concurrent racing callers.
    let budget = AchlRunBudget::new(3, Some(1), None);
    let credits = budget.remaining_tool_calls.clone();
    let (a, b) = tokio::join!(async { try_reserve_credit(&credits) }, async {
        try_reserve_credit(&credits)
    },);
    let winners = usize::from(a) + usize::from(b);
    assert_eq!(
        winners, 1,
        "exactly one caller may reserve the last tool credit"
    );
    assert_eq!(credits.load(Ordering::SeqCst), 0);
    assert!(!try_reserve_credit(&credits));

    // Repeated identical failed action circuit breaker triggers on the 2nd identical failure,
    // while changed inputs stay allowed under remaining budget.
    let mut breaker = AchlRunBudget::new(5, Some(5), None);
    assert!(!breaker.record_failure("read", r#"{"path":"missing.txt"}"#));
    assert!(breaker.record_failure("read", r#"{"path":"missing.txt"}"#));
    assert!(!breaker.record_failure("read", r#"{"path":"other.txt"}"#));
    let _ = Arc::strong_count(&budget.remaining_tool_calls);
}

#[tokio::test]
async fn mixed_batch_barriers() {
    use futures_util::future::join_all;
    use rust_lightweight_agent::agent::tools::{ToolExecutionMode, Tools, execute_parallel};
    use rust_lightweight_agent::agent::types::{
        AgentContext, AgentEvent, AgentToolResult, Block, Fields, Message, StopReason, ToolCall,
    };
    use serde_json::{Value, json};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use tokio::sync::Barrier;

    struct BarrierHost {
        state: Arc<Mutex<String>>,
        in_flight: Arc<AtomicUsize>,
        peak_reads: Arc<AtomicUsize>,
        read_barrier: Arc<Barrier>,
        writes_executed: Arc<AtomicUsize>,
        events: Vec<AgentEvent>,
        aborted: bool,
        abort_after_id: Option<&'static str>,
        hooks_called: usize,
        max_parallel: usize,
        parallel_batch_sizes: Vec<usize>,
    }

    impl BarrierHost {
        fn new() -> Self {
            Self {
                state: Arc::new(Mutex::new("old".to_owned())),
                in_flight: Arc::new(AtomicUsize::new(0)),
                peak_reads: Arc::new(AtomicUsize::new(0)),
                read_barrier: Arc::new(Barrier::new(2)),
                writes_executed: Arc::new(AtomicUsize::new(0)),
                events: Vec::new(),
                aborted: false,
                abort_after_id: None,
                hooks_called: 0,
                max_parallel: 4,
                parallel_batch_sizes: Vec::new(),
            }
        }
    }

    impl Tools for BarrierHost {
        fn emit(&mut self, event: AgentEvent) -> Result<(), String> {
            self.events.push(event);
            Ok(())
        }

        fn has_tool(&self, name: &str) -> bool {
            matches!(name, "read" | "write")
        }

        fn monotonic_ms(&mut self) -> f64 {
            0.0
        }

        fn timestamp_ms(&mut self) -> u64 {
            0
        }

        fn is_aborted(&self) -> bool {
            self.aborted
        }

        fn tool_execution_mode(&self) -> ToolExecutionMode {
            ToolExecutionMode::Parallel
        }

        fn is_tool_sequential(&self, name: &str) -> bool {
            name == "write"
        }

        fn validate_arguments(&mut self, prepared: &ToolCall) -> Result<Fields, String> {
            Ok(prepared.arguments.clone())
        }

        async fn before_tool_call(
            &mut self,
            _assistant: &Message,
            _context: &AgentContext,
            _tool_call: &ToolCall,
            _args: &Fields,
        ) -> Result<Option<rust_lightweight_agent::agent::tools::ToolBlock>, String> {
            self.hooks_called += 1;
            Ok(None)
        }

        async fn execute(
            &mut self,
            tool_call: &ToolCall,
            _args: &Fields,
            _on_progress: &mut dyn FnMut(&mut Self, Value),
        ) -> Result<AgentToolResult, String> {
            if tool_call.name == "write" {
                assert_eq!(
                    self.in_flight.load(Ordering::SeqCst),
                    0,
                    "write barrier must not overlap with in-flight reads"
                );
                self.writes_executed.fetch_add(1, Ordering::SeqCst);
                *self.state.lock().unwrap() = "new".to_owned();
                return Ok(AgentToolResult {
                    content: vec![Block::Text {
                        text: "written".to_owned(),
                        metadata: Fields::new(),
                    }],
                    details: Value::Object(Fields::new()),
                    terminate: None,
                    metadata: Fields::new(),
                });
            }
            let cur = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak_reads.fetch_max(cur, Ordering::SeqCst);
            let value = self.state.lock().unwrap().clone();
            self.in_flight.fetch_sub(1, Ordering::SeqCst);
            Ok(AgentToolResult {
                content: vec![Block::Text {
                    text: value,
                    metadata: Fields::new(),
                }],
                details: Value::Object(Fields::new()),
                terminate: None,
                metadata: Fields::new(),
            })
        }

        async fn execute_batch_parallel(
            &mut self,
            prepared: Vec<(ToolCall, Fields)>,
        ) -> Result<Vec<(ToolCall, Fields, Result<AgentToolResult, String>, u64)>, String> {
            self.parallel_batch_sizes.push(prepared.len());
            assert!(
                prepared.len() <= self.max_parallel,
                "parallel chunk exceeded max_parallel"
            );
            let futs = prepared.into_iter().map(|(call, args)| {
                let state = self.state.clone();
                let in_flight = self.in_flight.clone();
                let peak_reads = self.peak_reads.clone();
                let read_barrier = self.read_barrier.clone();
                let writes_executed = self.writes_executed.clone();
                async move {
                    let res = if call.name == "write" {
                        assert_eq!(in_flight.load(Ordering::SeqCst), 0);
                        writes_executed.fetch_add(1, Ordering::SeqCst);
                        *state.lock().unwrap() = "new".to_owned();
                        Ok(AgentToolResult {
                            content: vec![Block::Text {
                                text: "written".to_owned(),
                                metadata: Fields::new(),
                            }],
                            details: Value::Object(Fields::new()),
                            terminate: None,
                            metadata: Fields::new(),
                        })
                    } else {
                        let cur = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                        peak_reads.fetch_max(cur, Ordering::SeqCst);
                        let _ =
                            tokio::time::timeout(Duration::from_millis(250), read_barrier.wait())
                                .await;
                        let value = state.lock().unwrap().clone();
                        in_flight.fetch_sub(1, Ordering::SeqCst);
                        Ok(AgentToolResult {
                            content: vec![Block::Text {
                                text: value,
                                metadata: Fields::new(),
                            }],
                            details: Value::Object(Fields::new()),
                            terminate: None,
                            metadata: Fields::new(),
                        })
                    };
                    (call, args, res, 0)
                }
            });
            Ok(join_all(futs).await)
        }

        async fn after_tool_call(
            &mut self,
            _assistant: &Message,
            _context: &AgentContext,
            tool_call: &ToolCall,
            _args: &Fields,
            _result: &AgentToolResult,
            _is_error: bool,
        ) -> Result<Option<rust_lightweight_agent::agent::tools::ToolResultPatch>, String> {
            self.hooks_called += 1;
            if self.abort_after_id == Some(tool_call.id.as_str()) {
                self.aborted = true;
            }
            Ok(None)
        }
    }

    fn make_assistant(calls: &[(&str, &str)]) -> Message {
        Message::Assistant {
            content: calls
                .iter()
                .map(|(id, name)| {
                    Block::ToolCall(ToolCall {
                        id: (*id).to_owned(),
                        name: (*name).to_owned(),
                        arguments: json!({}).as_object().unwrap().clone(),
                        metadata: Fields::new(),
                    })
                })
                .collect(),
            stop_reason: StopReason::ToolUse,
            metadata: Fields::new(),
        }
    }

    // 1. Mixed [read, read, write, read] batch: first two reads overlap, write is a barrier,
    //    trailing read sees "new".
    let mut host = BarrierHost::new();
    let assistant = make_assistant(&[
        ("r1", "read"),
        ("r2", "read"),
        ("w1", "write"),
        ("r3", "read"),
    ]);
    let (messages, terminate) = execute_parallel(&mut host, &assistant, &AgentContext::default(), false)
        .await
        .unwrap();
    assert!(!terminate);
    let peak_reads = host.peak_reads.load(Ordering::SeqCst);
    let observed: Vec<String> = messages
        .iter()
        .filter_map(|m| match m {
            Message::ToolResult {
                tool_name, content, ..
            } if tool_name == "read" => match &content[..] {
                [Block::Text { text, .. }] => Some(text.clone()),
                _ => panic!("expected one text block"),
            },
            _ => None,
        })
        .collect();

    // Verify balanced single ToolExecutionStart/End per call and barrier event ordering.
    for id in ["r1", "r2", "w1", "r3"] {
        let starts = host
            .events
            .iter()
            .filter(|e| matches!(e, AgentEvent::ToolExecutionStart { tool_call_id, .. } if tool_call_id == id))
            .count();
        let ends = host
            .events
            .iter()
            .filter(|e| matches!(e, AgentEvent::ToolExecutionEnd { tool_call_id, .. } if tool_call_id == id))
            .count();
        assert_eq!(starts, 1, "start count for {id}");
        assert_eq!(ends, 1, "end count for {id}");
    }
    let pos_end = |id: &str| {
        host.events
            .iter()
            .position(|e| matches!(e, AgentEvent::ToolExecutionEnd { tool_call_id, .. } if tool_call_id == id))
            .unwrap()
    };
    let pos_start = |id: &str| {
        host.events
            .iter()
            .position(|e| matches!(e, AgentEvent::ToolExecutionStart { tool_call_id, .. } if tool_call_id == id))
            .unwrap()
    };
    assert!(pos_end("r1") < pos_start("w1"));
    assert!(pos_end("r2") < pos_start("w1"));
    assert!(pos_end("w1") < pos_start("r3"));
    let msg_order: Vec<String> = host
        .events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::MessageStart {
                message: Message::ToolResult { tool_call_id, .. },
            } => Some(tool_call_id.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(msg_order, ["r1", "r2", "w1", "r3"]);

    // 2. Truncated stream: never call hooks or execute any tool call (especially writes).
    let mut trunc_host = BarrierHost::new();
    let trunc_assistant = make_assistant(&[("r1", "read"), ("w1", "write")]);
    let (trunc_msgs, _) =
        execute_parallel(&mut trunc_host, &trunc_assistant, &AgentContext::default(), true)
            .await
            .unwrap();
    let truncated_writes = trunc_host.writes_executed.load(Ordering::SeqCst);
    assert_eq!(trunc_host.hooks_called, 0);
    assert_eq!(trunc_msgs.len(), 2);

    // 3. Cancellation across mutation barrier: abort in first read group prevents write and trailing read.
    let mut cancel_host = BarrierHost::new();
    cancel_host.abort_after_id = Some("r1");
    let cancel_assistant = make_assistant(&[
        ("r1", "read"),
        ("r2", "read"),
        ("w1", "write"),
        ("r3", "read"),
    ]);
    let (cancel_msgs, _) =
        execute_parallel(&mut cancel_host, &cancel_assistant, &AgentContext::default(), false)
            .await
            .unwrap();
    let cancelled_writes = cancel_host.writes_executed.load(Ordering::SeqCst);
    assert_eq!(cancel_msgs.len(), 4);
    for (msg, id) in cancel_msgs[2..].iter().zip(["w1", "r3"]) {
        match msg {
            Message::ToolResult {
                tool_call_id,
                is_error,
                content,
                ..
            } => {
                assert_eq!(tool_call_id, id);
                assert!(*is_error);
                assert!(matches!(&content[..], [Block::Text { text, .. }] if text == "Operation aborted"));
            }
            _ => panic!("expected tool result"),
        }
    }

    assert_eq!(peak_reads, 2);
    assert_eq!(observed, ["old", "old", "new"]);
    assert_eq!(truncated_writes + cancelled_writes, 0);
}

#[test]
fn batch_ranges_edge_cases() {
    use rust_lightweight_agent::agent::tools::batch_ranges;

    assert_eq!(batch_ranges(&[]), Vec::<std::ops::Range<usize>>::new());
    assert_eq!(batch_ranges(&[true]), vec![0..1]);
    assert_eq!(batch_ranges(&[false]), vec![0..1]);
    assert_eq!(batch_ranges(&[true, true, true]), vec![0..3]);
    assert_eq!(batch_ranges(&[false, false, false]), vec![0..1, 1..2, 2..3]);
    assert_eq!(
        batch_ranges(&[true, true, false, true]),
        vec![0..2, 2..3, 3..4]
    );
    assert_eq!(
        batch_ranges(&[true, true, false, true, true, false]),
        vec![0..2, 2..3, 3..5, 5..6]
    );
    assert_eq!(batch_ranges(&[false, true, true]), vec![0..1, 1..3]);
}

#[tokio::test]
async fn parallel_chunks_respect_max_parallel_tools() {
    use rust_lightweight_agent::agent::tools::{ToolExecutionMode, Tools, execute_parallel};
    use rust_lightweight_agent::agent::types::{
        AgentContext, AgentEvent, AgentToolResult, Block, Fields, Message, StopReason, ToolCall,
    };
    use serde_json::{Value, json};

    struct ChunkHost {
        batch_sizes: Vec<usize>,
        single_calls: Vec<String>,
        events: Vec<AgentEvent>,
    }

    impl Tools for ChunkHost {
        fn emit(&mut self, event: AgentEvent) -> Result<(), String> {
            self.events.push(event);
            Ok(())
        }
        fn has_tool(&self, name: &str) -> bool {
            name == "read"
        }
        fn monotonic_ms(&mut self) -> f64 {
            0.0
        }
        fn timestamp_ms(&mut self) -> u64 {
            0
        }
        fn tool_execution_mode(&self) -> ToolExecutionMode {
            ToolExecutionMode::Parallel
        }
        fn max_parallel_tools(&self) -> usize {
            2
        }
        fn validate_arguments(&mut self, prepared: &ToolCall) -> Result<Fields, String> {
            Ok(prepared.arguments.clone())
        }
        async fn execute(
            &mut self,
            tool_call: &ToolCall,
            _args: &Fields,
            _on_progress: &mut dyn FnMut(&mut Self, Value),
        ) -> Result<AgentToolResult, String> {
            self.single_calls.push(tool_call.id.clone());
            Ok(AgentToolResult {
                content: vec![Block::Text {
                    text: tool_call.id.clone(),
                    metadata: Fields::new(),
                }],
                details: Value::Object(Fields::new()),
                terminate: None,
                metadata: Fields::new(),
            })
        }
        async fn execute_batch_parallel(
            &mut self,
            prepared: Vec<(ToolCall, Fields)>,
        ) -> Result<Vec<(ToolCall, Fields, Result<AgentToolResult, String>, u64)>, String> {
            self.batch_sizes.push(prepared.len());
            Ok(prepared
                .into_iter()
                .map(|(call, args)| {
                    let res = Ok(AgentToolResult {
                        content: vec![Block::Text {
                            text: call.id.clone(),
                            metadata: Fields::new(),
                        }],
                        details: Value::Object(Fields::new()),
                        terminate: None,
                        metadata: Fields::new(),
                    });
                    (call, args, res, 0)
                })
                .collect())
        }
    }

    let assistant = Message::Assistant {
        content: ["r1", "r2", "r3", "r4", "r5"]
            .into_iter()
            .map(|id| {
                Block::ToolCall(ToolCall {
                    id: id.to_owned(),
                    name: "read".to_owned(),
                    arguments: json!({}).as_object().unwrap().clone(),
                    metadata: Fields::new(),
                })
            })
            .collect(),
        stop_reason: StopReason::ToolUse,
        metadata: Fields::new(),
    };

    let mut host = ChunkHost {
        batch_sizes: Vec::new(),
        single_calls: Vec::new(),
        events: Vec::new(),
    };
    let (messages, terminate) =
        execute_parallel(&mut host, &assistant, &AgentContext::default(), false)
            .await
            .unwrap();
    assert!(!terminate);
    assert_eq!(messages.len(), 5);
    assert_eq!(host.batch_sizes, vec![2, 2]);
    assert_eq!(host.single_calls, vec!["r5"]);
}
