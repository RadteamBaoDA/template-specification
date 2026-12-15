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
