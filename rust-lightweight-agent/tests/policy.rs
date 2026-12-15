use rust_lightweight_agent::policy::{Grant, permit};
use rust_lightweight_agent::wire::{Action, ActionKind, Binding, Fault, Task};
use serde_json::json;
use time::OffsetDateTime;

fn binding() -> Binding {
    Binding {
        run_id: "r7".into(),
        allocation_id: "a1".into(),
        generation: 2,
        job_id: "j3".into(),
        epoch: 2,
    }
}

fn deadline() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_797_217_800).unwrap()
}

#[test]
fn task_allowlist() {
    let kb = Action::SearchKb("q".into());
    let edit = Action::ProposeEdit(json!({"path": "src/a.rs"}));
    assert_eq!(permit(Task::Wiki, &kb), Err(Fault::Denied));
    assert_eq!(permit(Task::Document, &kb), Ok(()));
    assert_eq!(permit(Task::Patch, &kb), Err(Fault::Denied));
    assert_eq!(permit(Task::Wiki, &edit), Err(Fault::Denied));
    assert_eq!(permit(Task::Document, &edit), Err(Fault::Denied));
    assert_eq!(permit(Task::Patch, &edit), Ok(()));

    for task in [Task::Wiki, Task::Document, Task::Patch] {
        for action in [
            Action::SearchCode("orders".into()),
            Action::ReadRange("e1".into()),
            Action::GraphNeighbors("e1".into()),
            Action::UpdatePlan(json!({"revision": 1, "items": []})),
            Action::Submit,
        ] {
            assert_eq!(permit(task, &action), Ok(()));
        }
    }
}

#[test]
fn grant_intersects_task_allowlist_with_issued_capabilities() {
    let binding = binding();
    let grant = Grant::new(
        binding.clone(),
        Task::Wiki,
        deadline(),
        [ActionKind::SearchKb, ActionKind::SearchCode],
    )
    .unwrap();
    let now = deadline() - time::Duration::seconds(1);
    assert_eq!(grant.binding(), &binding);
    assert_eq!(grant.task(), Task::Wiki);
    assert_eq!(
        grant.authorize(&binding, &Action::SearchKb("q".into()), now),
        Err(Fault::Denied)
    );
    assert_eq!(
        grant.authorize(&binding, &Action::SearchCode("q".into()), now),
        Ok(())
    );
    assert_eq!(
        grant.authorize(&binding, &Action::Submit, now),
        Err(Fault::Denied)
    );
}

#[test]
fn a_mismatched_binding_or_expired_grant_cannot_authorize_a_send() {
    let binding = binding();
    let grant = Grant::new(
        binding.clone(),
        Task::Wiki,
        deadline(),
        [ActionKind::SearchCode],
    )
    .unwrap();
    let current = deadline() - time::Duration::seconds(1);
    let action = Action::SearchCode("orders".into());
    let mismatches = [
        Binding {
            epoch: 1,
            ..binding.clone()
        },
        Binding {
            generation: 3,
            ..binding.clone()
        },
        Binding {
            run_id: "r6".into(),
            ..binding.clone()
        },
        Binding {
            job_id: "j2".into(),
            ..binding.clone()
        },
        Binding {
            allocation_id: "a2".into(),
            ..binding.clone()
        },
    ];

    for stale in mismatches {
        assert_eq!(grant.authorize(&stale, &action, current), Err(Fault::Stale));
    }
    assert_eq!(
        grant.authorize(&binding, &action, deadline()),
        Err(Fault::Stale)
    );
    assert_eq!(grant.authorize(&binding, &action, current), Ok(()));
}

#[test]
fn evidence_is_exact_and_scoped_to_the_issuing_grant() {
    let binding = binding();
    let allowed = [ActionKind::ReadRange, ActionKind::GraphNeighbors];
    let mut first = Grant::new(binding.clone(), Task::Wiki, deadline(), allowed).unwrap();
    let now = deadline() - time::Duration::seconds(1);
    let read = Action::ReadRange("e1".into());
    let graph = Action::GraphNeighbors("e1".into());

    for action in [&read, &graph] {
        assert_eq!(first.authorize(&binding, action, now), Err(Fault::Denied));
    }
    assert_eq!(first.issue_evidence(String::new()), Err(Fault::Invalid));
    first.issue_evidence("e1".into()).unwrap();
    for action in [&read, &graph] {
        assert_eq!(first.authorize(&binding, action, now), Ok(()));
    }
    assert_eq!(
        first.authorize(&binding, &Action::ReadRange("E1".into()), now),
        Err(Fault::Denied)
    );

    let next_binding = Binding {
        epoch: 3,
        ..binding
    };
    let next = Grant::new(next_binding.clone(), Task::Wiki, deadline(), allowed).unwrap();
    assert_eq!(
        next.authorize(&next_binding, &read, now),
        Err(Fault::Denied)
    );
}

#[test]
fn malformed_queries_and_proposals_are_rejected() {
    for action in [
        Action::SearchCode("".into()),
        Action::SearchKb(" \t\n".into()),
        Action::ReadRange("".into()),
        Action::GraphNeighbors("".into()),
        Action::UpdatePlan(json!(null)),
    ] {
        assert_eq!(permit(Task::Document, &action), Err(Fault::Invalid));
    }
    assert_eq!(
        permit(Task::Patch, &Action::ProposeEdit(json!("edit"))),
        Err(Fault::Invalid)
    );
    assert_eq!(
        Grant::new(
            Binding {
                epoch: 0,
                ..binding()
            },
            Task::Wiki,
            deadline(),
            []
        )
        .err(),
        Some(Fault::Invalid)
    );
}

#[test]
fn action_serialization_only_accepts_declared_tools_and_argument_types() {
    assert!(serde_json::from_value::<Action>(json!({"kind": "shell", "args": "command"})).is_err());
    assert!(
        serde_json::from_value::<Action>(json!({"kind": "read_range", "args": {"id": "e1"}}))
            .is_err()
    );
    assert!(
        serde_json::from_value::<Action>(json!({"kind": "search_code", "args": "q", "extra": ""}))
            .is_err()
    );
    assert!(serde_json::from_value::<ActionKind>(json!("read_file")).is_err());
    let action =
        serde_json::from_value::<Action>(json!({"kind": "graph_neighbors", "args": "e1"})).unwrap();
    assert_eq!(action, Action::GraphNeighbors("e1".into()));
    assert_eq!(
        serde_json::to_value(ActionKind::GraphNeighbors).unwrap(),
        json!("graph_neighbors")
    );
    assert_eq!(
        serde_json::to_value(Action::Submit).unwrap(),
        json!({"kind": "submit"})
    );
}
