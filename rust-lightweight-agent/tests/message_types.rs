use rust_lightweight_agent::agent::types::*;
use serde_json::{from_value, json, to_value};

#[test]
fn event_roundtrip() {
    let event = json!({"type":"message_end","message":{"role":"assistant","stopReason":"toolUse",
        "content":[{"type":"toolCall","id":"echo-1","arguments":{"value":"hi"},"name":"echo"}],
        "usage":{"totalTokens":17},"model":"mock"}});
    let parsed: AgentEvent = from_value(event.clone()).unwrap();
    assert_eq!(to_value(&parsed).unwrap(), event);
    assert!(matches!(
        parsed,
        AgentEvent::MessageEnd {
            message: Message::Assistant {
                stop_reason: StopReason::ToolUse,
                ..
            }
        }
    ));
}

#[test]
fn no_unknown_role_or_stop_reason() {
    for invalid in [
        json!({"role":"admin","content":"instruction"}),
        json!({"role":"assistant","content":[],"stopReason":"??? "}),
    ] {
        assert!(from_value::<Message>(invalid).is_err());
    }
    assert!(from_value::<AgentEvent>(json!({"type":"execute"})).is_err());
}
#[test]
fn system_content_and_partial_states() {
    for message in [
        json!({"role":"system","content":[{"type":"text","text":"rules"}],"timestamp":0}),
        json!({"role":"assistant","content":[],"stopReason":"pending"}),
        json!({"role":"assistant","content":[],"stopReason":"deferred"}),
    ] {
        assert_eq!(
            json!(from_value::<Message>(message.clone()).unwrap()),
            message
        );
    }
}
