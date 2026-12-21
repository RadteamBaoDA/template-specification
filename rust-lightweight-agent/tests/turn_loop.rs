mod support;
use support::Fixture;
#[tokio::test]
async fn text() {
    support::assert_trace("text").await;
}
#[tokio::test]
async fn resume() {
    support::assert_trace("resume").await;
}
#[tokio::test]
async fn transform() {
    support::assert_trace("transform").await;
}
#[tokio::test]
async fn aborted() {
    support::assert_trace("aborted").await;
}
#[tokio::test]
async fn error() {
    support::assert_trace("error").await;
}
#[tokio::test]
async fn finish_end() {
    support::assert_trace("finish-end").await;
}
#[tokio::test]
async fn single_continuation() {
    support::assert_trace("single-continuation").await;
}
#[tokio::test]
async fn refuse_invalid_continuation() {
    use rust_lightweight_agent::agent::{turn::run_agent_loop_continue, types::*};
    let mut host = Fixture::default();
    for messages in [
        vec![],
        vec![Message::Assistant {
            stop_reason: StopReason::Stop,
            content: vec![],
            metadata: Fields::new(),
        }],
    ] {
        assert!(
            run_agent_loop_continue(&mut host, AgentContext { messages })
                .await
                .is_err()
        );
    }
    assert!(host.events.is_empty());
}
#[tokio::test]
async fn stream_states() {
    use rust_lightweight_agent::agent::{turn::run_agent_loop, types::*};
    use serde_json::json;
    for reason in ["pending", "deferred"] {
        let partial = json!({"role":"assistant","content":[],"stopReason":"pending"});
        let mut host = Fixture::with_input(
            json!({"responses":[{"events":[{"type":"start","partial":partial},
            {"type":"text_delta","partial":partial,"delta":"a"},{"type":"done","message":{"role":"assistant","content":[],"stopReason":reason}}]}]}),
        );
        let result = run_agent_loop(&mut host, AgentContext::default(), vec![]).await;
        assert_eq!(result.is_ok(), reason == "deferred");
    }
}

#[tokio::test]
async fn system_deltas() {
    use rust_lightweight_agent::agent::{turn::run_agent_loop, types::*};
    use serde_json::{from_value, json};
    let mut host = Fixture::with_input(
        json!({"responses":[{"events":[{"type":"done","message":{"role":"assistant","content":[],"stopReason":"stop"}}]}]}),
    );
    let system =
        json!({"role":"system","content":"x","toolsAdded":[],"toolsRemoved":[],"timestamp":0});
    let result = run_agent_loop(
        &mut host,
        AgentContext::default(),
        vec![from_value(system.clone()).unwrap()],
    )
    .await
    .unwrap();
    assert_eq!(json!(result[0]), system);
}
#[tokio::test]
async fn queued_prepare() {
    support::assert_trace("queued-prepare").await;
}

#[tokio::test]
async fn streak_and_steering_order() {
    use rust_lightweight_agent::agent::{
        events::{EventStream, event_stream},
        tools::{ToolResultPatch, Tools},
        turn::{Agent, Decision, failure_streak, run_agent_loop},
        types::*,
    };
    use rust_lightweight_agent::provider::{
        ModelProvider as _, OpenAiCompatibleConfig, OpenAiCompatibleProvider, ProviderRequest,
    };
    use rust_lightweight_agent::session::compact_messages;
    use rust_lightweight_agent::tools::plan::CodingPlanState;
    use serde_json::{Value, from_value, json};
    use std::collections::BTreeSet;
    use std::num::NonZeroUsize;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio_util::sync::CancellationToken;

    // 1. failure_streak across [A, A, success, A, B]
    let seq = [Some("A"), Some("A"), None, Some("A"), Some("B")];
    let mut prev: Option<(&str, usize)> = None;
    let mut streaks = Vec::new();
    for current in seq {
        let count = failure_streak(prev, current);
        streaks.push(count);
        prev = current.map(|sig| (sig, count));
    }
    assert_eq!(streaks, [1, 2, 0, 1, 1]);

    // 2. Steering before finish and follow-up strictly after finish
    struct OrderHost {
        steering_queued: bool,
        followup_queued: bool,
        step: usize,
        inputs: Vec<&'static str>,
        events: Vec<AgentEvent>,
    }

    impl Tools for OrderHost {
        fn emit(&mut self, event: AgentEvent) -> Result<(), String> {
            self.events.push(event);
            Ok(())
        }
        fn has_tool(&self, _name: &str) -> bool {
            false
        }
        fn monotonic_ms(&mut self) -> f64 {
            0.0
        }
        fn timestamp_ms(&mut self) -> u64 {
            0
        }
        fn validate_arguments(&mut self, prepared: &ToolCall) -> Result<Fields, String> {
            Ok(prepared.arguments.clone())
        }
        async fn execute(
            &mut self,
            _call: &ToolCall,
            _args: &Fields,
            _on_progress: &mut dyn FnMut(&mut Self, Value),
        ) -> Result<AgentToolResult, String> {
            Err("unexpected tool call".into())
        }
    }

    impl Agent for OrderHost {
        async fn steering(&mut self) -> Result<Vec<Message>, String> {
            if self.steering_queued {
                self.steering_queued = false;
                self.inputs.push("steer");
                return Ok(vec![
                    from_value(json!({"role":"user","content":"steer-msg","timestamp":0})).unwrap(),
                ]);
            }
            Ok(vec![])
        }
        async fn follow_up(&mut self) -> Result<Vec<Message>, String> {
            if self.followup_queued {
                self.followup_queued = false;
                self.inputs.push("followup");
                return Ok(vec![
                    from_value(json!({"role":"user","content":"followup-msg","timestamp":0}))
                        .unwrap(),
                ]);
            }
            Ok(vec![])
        }
        async fn finish_turn(
            &mut self,
            _context: &AgentContext,
            assistant: &Message,
            _tools: &[Message],
        ) -> Result<Decision, String> {
            if matches!(assistant, Message::Assistant { content, .. } if matches!(content.first(), Some(Block::Text { text, .. }) if text == "final"))
            {
                self.inputs.push("finish");
            }
            Ok(Decision::Default)
        }
        async fn stream(
            &mut self,
            messages: Vec<Message>,
        ) -> Result<EventStream<Value, Message>, String> {
            self.step += 1;
            let text = match self.step {
                1 => {
                    assert!(
                        messages.iter().any(|m| matches!(m, Message::User { content: UserContent::Text(t), .. } if t == "steer-msg")),
                        "steering must be drained before the model request"
                    );
                    "final"
                }
                2 => {
                    assert!(
                        messages.iter().any(|m| matches!(m, Message::User { content: UserContent::Text(t), .. } if t == "followup-msg")),
                        "follow-up must arrive on the turn after finish"
                    );
                    "after-followup"
                }
                n => panic!("unexpected stream call {n}"),
            };
            let msg = json!({
                "role": "assistant",
                "content": [{"type": "text", "text": text}],
                "stopReason": "stop",
                "timestamp": 0
            });
            let (mut tx, rx) = event_stream(NonZeroUsize::new(1).unwrap(), |ev: &Value| {
                (ev["type"] == "done").then(|| from_value(ev["message"].clone()).unwrap())
            });
            assert!(tx.push(json!({"type":"done","message":msg})).await);
            Ok(rx)
        }
    }

    let mut order_host = OrderHost {
        steering_queued: true,
        followup_queued: true,
        step: 0,
        inputs: Vec::new(),
        events: Vec::new(),
    };
    let initial = vec![from_value(json!({"role":"user","content":"go","timestamp":0})).unwrap()];
    run_agent_loop(&mut order_host, AgentContext::default(), initial)
        .await
        .unwrap();
    let inputs = order_host.inputs;
    assert_eq!(inputs, ["steer", "finish", "followup"]);

    // 3. Transient 429 then 200 yields one final answer without replaying completed writes.
    async fn read_req(sock: &mut tokio::net::TcpStream) {
        let mut buf = vec![0u8; 8192];
        let _ = sock.read(&mut buf).await;
    }
    async fn serve_seq(resps: Vec<String>) -> (String, Arc<AtomicUsize>) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let count = Arc::new(AtomicUsize::new(0));
        let counter = count.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = l.accept().await else {
                    return;
                };
                let i = counter.fetch_add(1, Ordering::SeqCst).min(resps.len() - 1);
                read_req(&mut s).await;
                let _ = s.write_all(resps[i].as_bytes()).await;
                let _ = s.shutdown().await;
            }
        });
        (format!("http://{addr}/v1"), count)
    }

    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n";
    let tool_turn = format!(
        "{head}data: {{\"choices\":[{{\"index\":0,\"delta\":{{\"tool_calls\":[{{\"index\":0,\"id\":\"w1\",\"type\":\"function\",\"function\":{{\"name\":\"write\",\"arguments\":\"{{\\\"value\\\":\\\"x\\\"}}\"}}}}]}}}}]}}\n\n\
         data: {{\"choices\":[{{\"index\":0,\"delta\":{{}},\"finish_reason\":\"tool_calls\"}}]}}\n\ndata: [DONE]\n\n"
    );
    let rate_limited = "HTTP/1.1 429 Too Many Requests\r\nretry-after-ms: 10\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned();
    let final_ok = format!(
        "{head}data: {{\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"done\"}}}}]}}\n\n\
         data: {{\"choices\":[{{\"index\":0,\"delta\":{{}},\"finish_reason\":\"stop\"}}]}}\n\ndata: [DONE]\n\n"
    );
    let (retry_base, retry_reqs) = serve_seq(vec![tool_turn, rate_limited, final_ok]).await;

    struct ProviderLoopHost {
        provider: OpenAiCompatibleProvider,
        decls: Vec<Value>,
        writes: Arc<AtomicUsize>,
        events: Vec<AgentEvent>,
    }
    impl Tools for ProviderLoopHost {
        fn emit(&mut self, event: AgentEvent) -> Result<(), String> {
            self.events.push(event);
            Ok(())
        }
        fn has_tool(&self, name: &str) -> bool {
            name == "write"
        }
        fn monotonic_ms(&mut self) -> f64 {
            0.0
        }
        fn timestamp_ms(&mut self) -> u64 {
            0
        }
        fn validate_arguments(&mut self, prepared: &ToolCall) -> Result<Fields, String> {
            Ok(prepared.arguments.clone())
        }
        async fn execute(
            &mut self,
            call: &ToolCall,
            _args: &Fields,
            _on_progress: &mut dyn FnMut(&mut Self, Value),
        ) -> Result<AgentToolResult, String> {
            if call.name == "write" {
                self.writes.fetch_add(1, Ordering::SeqCst);
            }
            Ok(from_value(json!({"content":[{"type":"text","text":"wrote"}],"details":{}})).unwrap())
        }
        async fn after_tool_call(
            &mut self,
            _: &Message,
            _: &AgentContext,
            _: &ToolCall,
            _: &Fields,
            _: &AgentToolResult,
            _: bool,
        ) -> Result<Option<ToolResultPatch>, String> {
            Ok(None)
        }
    }
    impl Agent for ProviderLoopHost {
        fn declarations(&self) -> &[Value] {
            &self.decls
        }
        async fn stream(
            &mut self,
            messages: Vec<Message>,
        ) -> Result<EventStream<Value, Message>, String> {
            self.provider
                .stream(
                    ProviderRequest {
                        model: "m".into(),
                        messages,
                        tools: self.decls.clone(),
                        thinking_level: "off".into(),
                    },
                    CancellationToken::new(),
                )
                .await
        }
    }

    let mut cfg = OpenAiCompatibleConfig::new(retry_base, "m");
    cfg.max_retries = 2;
    let writes = Arc::new(AtomicUsize::new(0));
    let mut prov_host = ProviderLoopHost {
        provider: OpenAiCompatibleProvider::new(cfg),
        decls: vec![json!({"name":"write","description":"write","parameters":{"type":"object"}})],
        writes: writes.clone(),
        events: Vec::new(),
    };
    let out = run_agent_loop(
        &mut prov_host,
        AgentContext::default(),
        vec![from_value(json!({"role":"user","content":"write once","timestamp":0})).unwrap()],
    )
    .await
    .unwrap();
    let writes_after_retry = writes.load(Ordering::SeqCst);
    assert_eq!(writes_after_retry, 1);
    assert_eq!(retry_reqs.load(Ordering::SeqCst), 3);
    let final_answers: Vec<String> = out
        .iter()
        .filter_map(|m| match m {
            Message::Assistant {
                content,
                stop_reason: StopReason::Stop,
                ..
            } => Some(
                content
                    .iter()
                    .filter_map(|b| match b {
                        Block::Text { text, .. } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect::<String>(),
            ),
            _ => None,
        })
        .collect();
    assert_eq!(final_answers, ["done"]);

    // 4. Permanent 400 fails immediately with zero retries.
    let (bad_base, bad_reqs) = serve_seq(vec![
        "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
    ])
    .await;
    let mut bad_cfg = OpenAiCompatibleConfig::new(bad_base, "m");
    bad_cfg.max_retries = 3;
    let mut bad_p = OpenAiCompatibleProvider::new(bad_cfg);
    let bad_err = bad_p
        .stream(
            ProviderRequest {
                model: "m".into(),
                messages: vec![],
                tools: vec![],
                thinking_level: "off".into(),
            },
            CancellationToken::new(),
        )
        .await
        .err()
        .expect("400 must fail");
    assert!(bad_err.contains("Provider HTTP 400"), "{bad_err}");
    assert_eq!(bad_reqs.load(Ordering::SeqCst), 1);

    // 5. Cancellation during retry backoff aborts promptly.
    let (cancel_base, _cancel_reqs) = serve_seq(vec![
        "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 5\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_owned(),
    ])
    .await;
    let mut cancel_cfg = OpenAiCompatibleConfig::new(cancel_base, "m");
    cancel_cfg.max_retries = 3;
    let mut cancel_p = OpenAiCompatibleProvider::new(cancel_cfg);
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(80)).await;
        trigger.cancel();
    });
    let t0 = Instant::now();
    let cancel_err = tokio::time::timeout(
        Duration::from_secs(5),
        cancel_p.stream(
            ProviderRequest {
                model: "m".into(),
                messages: vec![],
                tools: vec![],
                thinking_level: "off".into(),
            },
            cancel,
        ),
    )
    .await
    .expect("must not hang")
    .err()
    .expect("cancellation must error");
    assert_eq!(cancel_err, "Operation aborted");
    assert!(t0.elapsed() < Duration::from_millis(1000));

    // 6. Compaction keeps open tool call + result pairs intact.
    let big = "x".repeat(1200);
    let mut history: Vec<Message> = vec![
        from_value(json!({"role":"system","content":"sys","timestamp":0})).unwrap(),
        from_value(json!({"role":"user","content":big,"timestamp":0})).unwrap(),
        from_value(json!({"role":"assistant","content":[{"type":"text","text":big}],"stopReason":"stop","timestamp":0})).unwrap(),
        from_value(json!({"role":"user","content":"call tool","timestamp":0})).unwrap(),
        from_value(json!({"role":"assistant","content":[{"type":"toolCall","id":"tc-open","name":"read","arguments":{"path":"a.txt"}}],"stopReason":"toolUse","timestamp":0})).unwrap(),
        from_value(json!({"role":"toolResult","toolCallId":"tc-open","toolName":"read","content":[{"type":"text","text":big}],"isError":false,"timestamp":0})).unwrap(),
    ];
    let compacted = compact_messages(&mut history, &CodingPlanState::default(), 200, None);
    assert!(compacted.compacted, "expected compaction to occur");
    let mut open_calls = BTreeSet::new();
    for msg in &history {
        match msg {
            Message::Assistant { content, .. } => {
                for b in content {
                    if let Block::ToolCall(tc) = b {
                        open_calls.insert(tc.id.clone());
                    }
                }
            }
            Message::ToolResult { tool_call_id, .. } => {
                assert!(
                    open_calls.remove(tool_call_id),
                    "orphan tool result {tool_call_id} after compaction"
                );
            }
            _ => {}
        }
    }
    assert!(
        open_calls.is_empty(),
        "unpaired tool calls after compaction: {open_calls:?}"
    );
}
