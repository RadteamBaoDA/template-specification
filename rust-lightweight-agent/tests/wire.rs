use rust_lightweight_agent::wire::{Binding, Fault, Task, decode};
use serde_json::json;
use time::OffsetDateTime;

const INIT: &str = include_str!("fixtures/init.json");

#[test]
fn wire_limits() {
    assert!(decode(&vec![b' '; 65537]).is_err());
    assert!(decode(br#"{"v":2,"type":"hello"}"#).is_err());
    let mut largest =
        br#"{"v":1,"type":"hello","allocationId":"a1","generation":1,"payload":{}}"#.to_vec();
    largest.resize(65536, b' ');
    assert!(decode(&largest).is_ok());
    largest.push(b' ');
    assert_eq!(decode(&largest), Err(Fault::Limit));
}

#[test]
fn pilot_init_round_trips_and_requires_a_live_deadline() {
    let frame = decode(INIT.as_bytes()).unwrap();
    assert_eq!(
        frame.binding().unwrap(),
        Binding {
            run_id: "r7".into(),
            allocation_id: "a1".into(),
            generation: 2,
            job_id: "j3".into(),
            epoch: 2,
        }
    );
    let before = OffsetDateTime::from_unix_timestamp(1_797_217_799).unwrap();
    let init = frame.init(before).unwrap();
    assert_eq!(init.task, Task::Wiki);
    assert_eq!(init.manifest_id, "m3");
    assert_eq!(frame.init(init.deadline), Err(Fault::Stale));
    assert_eq!(
        serde_json::to_value(&frame).unwrap(),
        serde_json::from_str::<serde_json::Value>(INIT).unwrap()
    );
    assert_eq!(decode(&serde_json::to_vec(&frame).unwrap()).unwrap(), frame);
}

#[test]
fn ambiguous_or_malformed_json_never_decodes() {
    for raw in [
        r#"{"v":1,"v":1,"type":"hello","allocationId":"a1","generation":1,"payload":{}}"#,
        r#"{"v":1,"type":"action","allocationId":"a1","generation":2,"runId":"r7","jobId":"j3","epoch":2,"seq":1,"requestId":"q1","payload":{"args":[{"id":"e1","id":"e2"}]}}"#,
        r#"{"v":1,"type":"hello","allocationId":"a1","generation":1,"payload":{}"#,
        r#"{"v":1,"type":"hello","allocationId":"a1","generation":1,"payload":{}}{}"#,
    ] {
        assert!(decode(raw.as_bytes()).is_err());
    }
    assert!(decode(&[0xff]).is_err());
}

#[test]
fn control_and_job_fields_are_disjoint() {
    let mut control = json!({
        "v": 1, "type": "heartbeat", "allocationId": "a1", "generation": 1,
        "payload": {}
    });
    assert!(decode(&serde_json::to_vec(&control).unwrap()).is_ok());
    control["jobId"] = json!(null);
    assert!(decode(&serde_json::to_vec(&control).unwrap()).is_err());

    let mut job: serde_json::Value = serde_json::from_str(INIT).unwrap();
    job.as_object_mut().unwrap().remove("jobId");
    assert!(decode(&serde_json::to_vec(&job).unwrap()).is_err());
    job["jobId"] = json!("j3");
    job["extra"] = json!(true);
    assert!(decode(&serde_json::to_vec(&job).unwrap()).is_err());
}

#[test]
fn init_rejects_invalid_identity_or_payload() {
    let base: serde_json::Value = serde_json::from_str(INIT).unwrap();
    for (field, value) in [
        ("v", json!(2)),
        ("type", json!("unknown")),
        ("allocationId", json!("")),
        ("generation", json!(0)),
        ("runId", json!("")),
        ("jobId", json!("")),
        ("epoch", json!(0)),
        ("seq", json!(2)),
        ("requestId", json!("")),
    ] {
        let mut job = base.clone();
        job[field] = value;
        assert!(
            decode(&serde_json::to_vec(&job).unwrap()).is_err(),
            "{field}"
        );
    }
    for (field, value) in [
        ("task", json!("interactive")),
        ("scopeKey", json!("A".repeat(64))),
        ("manifestId", json!("")),
        ("deadline", json!("2026-13-14T03:10:00Z")),
        ("extra", json!(true)),
    ] {
        let mut job = base.clone();
        job["payload"][field] = value;
        assert!(
            decode(&serde_json::to_vec(&job).unwrap()).is_err(),
            "{field}"
        );
    }
}

#[test]
fn reset_ack_echoes_the_completed_binding_in_its_payload() {
    let raw = br#"{"v":1,"type":"reset_done","allocationId":"a1","generation":2,"payload":{"resetId":"z3","jobId":"j3","epoch":2}}"#;
    assert_eq!(decode(raw).unwrap().binding(), Err(Fault::Invalid));
    let mut reset: serde_json::Value = serde_json::from_slice(raw).unwrap();
    reset["payload"]["epoch"] = json!(0);
    assert!(decode(&serde_json::to_vec(&reset).unwrap()).is_err());
}
