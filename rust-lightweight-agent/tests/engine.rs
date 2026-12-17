use rust_lightweight_agent::{engine::*, policy::Grant, wire::*};
use time::{Duration, OffsetDateTime};
fn wiki_engine() -> Engine {
    Engine::new(
        Grant::new(
            Binding {
                run_id: "r".into(),
                allocation_id: "a".into(),
                generation: 1,
                job_id: "j".into(),
                epoch: 1,
            },
            Task::Wiki,
            OffsetDateTime::now_utc() + Duration::minutes(1),
            [ActionKind::SearchCode, ActionKind::Submit],
        )
        .unwrap(),
    )
    .unwrap()
}
fn search(term: &str) -> Input {
    Input::Action(Action::SearchCode(term.into()))
}
fn unchanged_evidence() -> Input {
    Input::Result(vec![])
}
#[test]
fn stop_repetition() {
    let mut e = wiki_engine();
    e.step(Input::Explore).unwrap();
    assert!(e.step(search("orders")).is_ok());
    assert!(e.step(search("second")).is_err());
    e.step(unchanged_evidence()).unwrap();
    e.step(Input::Explore).unwrap();
    assert_eq!(e.step(search(" orders ")), Err(Fault::Repeated));
}
#[test]
fn exhausted_or_uncertain_never_reissues() {
    let mut e = wiki_engine();
    for i in 0..12 {
        e.step(Input::Explore).unwrap();
        e.step(search(&i.to_string())).unwrap();
        e.step(unchanged_evidence()).unwrap();
    }
    assert_eq!(e.step(Input::Explore), Err(Fault::Limit));
    let mut e = wiki_engine();
    e.step(Input::Explore).unwrap();
    assert!(e.step(Input::Uncertain).is_err());
    assert!(e.step(Input::Explore).is_err());
}
#[test]
fn cancel_every_stage() {
    for count in 0..6 {
        let mut e = wiki_engine();
        for action in [
            Input::Explore,
            Input::Action(Action::Submit),
            Input::Context,
            Input::Generated,
            Input::Receipt,
        ]
        .into_iter()
        .take(count)
        {
            e.step(action).unwrap();
        }
        e.step(Input::Cancel).unwrap();
        assert_eq!(e.step(Input::Explore), Err(Fault::Cancelled));
    }
    let mut e = wiki_engine();
    e.step(Input::Explore).unwrap();
    e.step(search("test")).unwrap();
    e.step(Input::Cancel).unwrap();
    assert!(e.step(unchanged_evidence()).is_err());
}
#[test]
fn tool_limit_counts_errors() {
    let mut e = wiki_engine();
    for _ in 0..24 {
        e.charge_tool().unwrap();
    }
    assert_eq!(e.charge_tool(), Err(Fault::Limit));
}

mod runtime_tests {
    use std::collections::BTreeSet;
    use std::num::NonZeroUsize;

    use rust_lightweight_agent::{
        agent::{
            events::{EventStream, event_stream},
            types::{AgentContext, AgentEvent, Block, Message, StopReason},
        },
        context::{FrozenRole, PackedContext, RoleKind},
        engine::{Engine, State},
        policy::Grant,
        runtime::{CheckedActionResult, ModelRequest, ProductHost, run_unit},
        wire::{Action, ActionKind, Binding, Fault, Task},
    };
    use serde_json::{Value, from_value, json};
    use time::{Duration, OffsetDateTime};
    use tokio_util::sync::CancellationToken;

    struct FakeHost {
        responses: Vec<Result<Vec<Value>, Fault>>,
        requests: Vec<ModelRequest>,
        executed: Vec<Action>,
        submitted: Vec<Vec<u8>>,
        cancel_after_request: bool,
        cancel: CancellationToken,
    }

    impl FakeHost {
        fn new(responses: Vec<Result<Vec<Value>, Fault>>, cancel: CancellationToken) -> Self {
            Self {
                responses,
                requests: Vec::new(),
                executed: Vec::new(),
                submitted: Vec::new(),
                cancel_after_request: false,
                cancel,
            }
        }
    }

    fn terminal(event: &Value) -> Option<Message> {
        match event["type"].as_str()? {
            "done" => Some(from_value(event["message"].clone()).unwrap()),
            "error" => Some(from_value(event["error"].clone()).unwrap()),
            _ => None,
        }
    }

    impl ProductHost for FakeHost {
        async fn stream_model(
            &mut self,
            request: ModelRequest,
            _cancel: CancellationToken,
        ) -> Result<EventStream<Value, Message>, Fault> {
            let index = self.requests.len();
            self.requests.push(request);
            if self.cancel_after_request {
                self.cancel.cancel();
            }
            let response = self
                .responses
                .get(index)
                .cloned()
                .unwrap_or(Err(Fault::Protocol))?;
            let (mut tx, rx) =
                event_stream(NonZeroUsize::new(response.len().max(1)).unwrap(), terminal);
            for event in response {
                assert!(tx.push(event).await);
            }
            Ok(rx)
        }

        async fn execute_action(
            &mut self,
            _call_id: &str,
            action: &Action,
            _cancel: CancellationToken,
        ) -> Result<CheckedActionResult, Fault> {
            self.executed.push(action.clone());
            Ok(CheckedActionResult {
                content: vec![Block::Text {
                    text: "checked-range".into(),
                    metadata: Default::default(),
                }],
                evidence_ids: vec!["ev-1".into()],
                details: json!({"evidenceIds": ["ev-1"]}),
            })
        }

        async fn request_worker_context(
            &mut self,
            evidence: &BTreeSet<String>,
            _cancel: CancellationToken,
        ) -> Result<PackedContext, Fault> {
            assert!(evidence.contains("ev-1"));
            Ok(PackedContext {
                role: FrozenRole {
                    kind: RoleKind::Writer,
                    model_id: "writer-1".into(),
                    revision: Some("rev-1".into()),
                    tokenizer: "tiktoken".into(),
                    locality: "local".into(),
                    window: 16_384,
                    price_version: "p1".into(),
                },
                tokens: 512,
            })
        }

        async fn generate_candidate(
            &mut self,
            _context: &PackedContext,
            _cancel: CancellationToken,
        ) -> Result<Vec<u8>, Fault> {
            Ok(
                br#"{"sections":[{"ordinal":1,"body":"grounded","evidence_handles":["ev-1"]}]}"#
                    .to_vec(),
            )
        }

        async fn submit_candidate(
            &mut self,
            candidate: Vec<u8>,
            _cancel: CancellationToken,
        ) -> Result<(), Fault> {
            self.submitted.push(candidate);
            Ok(())
        }
    }

    fn runtime_engine() -> Engine {
        Engine::new(
            Grant::new(
                Binding {
                    run_id: "r".into(),
                    allocation_id: "a".into(),
                    generation: 1,
                    job_id: "j".into(),
                    epoch: 1,
                },
                Task::Wiki,
                OffsetDateTime::now_utc() + Duration::minutes(5),
                [ActionKind::SearchCode, ActionKind::Submit],
            )
            .unwrap(),
        )
        .unwrap()
    }

    fn tool_call_events(id: &str, name: &str, args: Value, stop: &str) -> Vec<Value> {
        let msg = json!({
            "role": "assistant",
            "content": [{"type": "toolCall", "id": id, "name": name, "arguments": args}],
            "stopReason": stop,
            "timestamp": 0
        });
        vec![json!({"type": "done", "reason": stop, "message": msg})]
    }

    #[tokio::test]
    async fn runtime_drives_wiki_explore_and_submit() {
        let cancel = CancellationToken::new();
        let mut engine = runtime_engine();
        let mut host = FakeHost::new(
            vec![
                Ok(tool_call_events(
                    "c1",
                    "search_code",
                    json!({"query": "orders"}),
                    "toolUse",
                )),
                Ok(tool_call_events("c2", "submit", json!({}), "toolUse")),
            ],
            cancel.clone(),
        );
        let prompt =
            from_value::<Message>(json!({"role":"user","content":"write wiki","timestamp":0}))
                .unwrap();
        let outcome = run_unit(
            &mut engine,
            &mut host,
            AgentContext::default(),
            vec![prompt],
            None,
            None,
            cancel,
        )
        .await
        .unwrap();

        assert_eq!(outcome.state, State::Settled);
        assert_eq!(outcome.explore_calls, 2);
        assert_eq!(outcome.tool_calls, 1);
        assert_eq!(host.executed, vec![Action::SearchCode("orders".into())]);
        assert_eq!(host.submitted.len(), 1);
        assert!(engine.evidence().contains("ev-1"));
        assert!(matches!(
            outcome.events.first(),
            Some(AgentEvent::AgentStart)
        ));
        assert!(matches!(
            outcome.events.last(),
            Some(AgentEvent::AgentEnd { .. })
        ));
    }

    #[tokio::test]
    async fn runtime_skips_truncated_tool_call_and_denies_undeclared_tool() {
        let cancel = CancellationToken::new();
        let mut engine = runtime_engine();
        let mut host = FakeHost::new(
            vec![Ok(tool_call_events(
                "c1",
                "search_code",
                json!({"query": "orders"}),
                "length",
            ))],
            cancel.clone(),
        );
        let prompt =
            from_value::<Message>(json!({"role":"user","content":"write wiki","timestamp":0}))
                .unwrap();
        let outcome = run_unit(
            &mut engine,
            &mut host,
            AgentContext::default(),
            vec![prompt.clone()],
            None,
            None,
            cancel.clone(),
        )
        .await
        .unwrap();
        assert!(host.executed.is_empty());
        assert_eq!(host.requests.len(), 1);
        assert!(
            outcome
                .events
                .iter()
                .any(|e| matches!(e, AgentEvent::ToolExecutionEnd { is_error: true, .. }))
        );
        assert!(outcome.messages.iter().any(|m| matches!(
            m,
            Message::Assistant {
                stop_reason: StopReason::Length,
                ..
            }
        )));

        let mut engine2 = runtime_engine();
        let mut host2 = FakeHost::new(
            vec![Ok(tool_call_events(
                "c2",
                "search_kb",
                json!({"query": "secret"}),
                "toolUse",
            ))],
            cancel.clone(),
        );
        let outcome2 = run_unit(
            &mut engine2,
            &mut host2,
            AgentContext::default(),
            vec![prompt],
            None,
            None,
            cancel,
        )
        .await
        .unwrap();
        assert!(host2.executed.is_empty());
        assert!(
            outcome2
                .events
                .iter()
                .any(|e| matches!(e, AgentEvent::ToolExecutionEnd { is_error: true, .. }))
        );
    }

    #[tokio::test]
    async fn runtime_canonicalises_tool_call_case() {
        let cancel = CancellationToken::new();
        let mut engine = runtime_engine();
        let mut host = FakeHost::new(
            vec![
                Ok(tool_call_events(
                    "c1",
                    "Search_Code",
                    json!({"query": "orders"}),
                    "toolUse",
                )),
                Ok(tool_call_events("c2", "submit", json!({}), "toolUse")),
            ],
            cancel.clone(),
        );
        let prompt =
            from_value::<Message>(json!({"role":"user","content":"write wiki","timestamp":0}))
                .unwrap();
        let outcome = run_unit(
            &mut engine,
            &mut host,
            AgentContext::default(),
            vec![prompt],
            None,
            None,
            cancel,
        )
        .await
        .unwrap();

        assert_eq!(host.executed, vec![Action::SearchCode("orders".into())]);
        assert!(
            !outcome
                .events
                .iter()
                .any(|e| matches!(e, AgentEvent::ToolExecutionEnd { is_error: true, .. }))
        );
        assert!(outcome.messages.iter().any(|m| matches!(
            m,
            Message::Assistant { content, .. }
                if content.iter().any(|b| matches!(
                    b,
                    Block::ToolCall(call) if call.name == "search_code"
                ))
        )));
    }

    #[tokio::test]
    async fn runtime_cancels_and_never_reissues_uncertain_call() {
        let cancel = CancellationToken::new();
        let mut engine = runtime_engine();
        let mut host = FakeHost::new(vec![Err(Fault::Transport)], cancel.clone());
        let prompt =
            from_value::<Message>(json!({"role":"user","content":"write wiki","timestamp":0}))
                .unwrap();
        let err = run_unit(
            &mut engine,
            &mut host,
            AgentContext::default(),
            vec![prompt.clone()],
            None,
            None,
            cancel,
        )
        .await
        .unwrap_err();
        assert_eq!(err, Fault::Transport);
        assert_eq!(engine.state(), State::Uncertain);
        assert_eq!(host.requests.len(), 1);
        assert_eq!(
            engine.step(rust_lightweight_agent::engine::Input::Explore),
            Err(Fault::Stale)
        );

        let cancel2 = CancellationToken::new();
        let mut engine2 = runtime_engine();
        let mut host2 = FakeHost::new(
            vec![Ok(tool_call_events(
                "c1",
                "search_code",
                json!({"query": "orders"}),
                "toolUse",
            ))],
            cancel2.clone(),
        );
        host2.cancel_after_request = true;
        let err2 = run_unit(
            &mut engine2,
            &mut host2,
            AgentContext::default(),
            vec![prompt],
            None,
            None,
            cancel2,
        )
        .await
        .unwrap_err();
        assert_eq!(err2, Fault::Cancelled);
        assert!(host2.executed.is_empty());
    }
}
