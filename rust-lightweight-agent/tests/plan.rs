use rust_lightweight_agent::plan::{Item, Plan, State, validate};
use rust_lightweight_agent::wire::Fault;

fn item(id: &str, deps: &[&str], state: State, result: Option<&str>) -> Item {
    Item {
        id: id.into(),
        title: format!("Inspect {id}"),
        dependencies: deps.iter().map(|dep| (*dep).into()).collect(),
        state,
        result_id: result.map(str::to_owned),
    }
}

fn chain(len: usize) -> Vec<Item> {
    (0..len)
        .map(|i| {
            let dependencies = i.checked_sub(1).map(|prior| prior.to_string());
            let mut entry = item(&i.to_string(), &[], State::Pending, None);
            entry.dependencies.extend(dependencies);
            entry
        })
        .collect()
}

fn cycle() -> Vec<Item> {
    vec![
        item("a", &["b"], State::Pending, None),
        item("b", &["a"], State::Pending, None),
    ]
}

#[test]
fn plan_boundaries() {
    assert!(validate(&chain(20)).is_ok());
    assert!(validate(&chain(21)).is_err());
    assert!(validate(&cycle()).is_err());
}

#[test]
fn dependencies_must_be_distinct_and_known() {
    let a = item("a", &[], State::Pending, None);
    assert!(validate(&[a.clone(), a.clone()]).is_err());
    for deps in [&["b"][..], &["a"], &["b", "b"]] {
        let b = item("b", &[], State::Pending, None);
        let nodes = if deps == ["b"] {
            vec![item("a", deps, State::Pending, None)]
        } else {
            vec![item("a", deps, State::Pending, None), b]
        };
        assert!(validate(&nodes).is_err(), "{deps:?}");
    }
}

#[test]
fn activation_and_completion_require_done_dependencies() {
    for state in [State::Active, State::Done] {
        let result = (state == State::Done).then_some("checked-b");
        assert!(
            validate(&[
                item("b", &["a"], state, result),
                item("a", &[], State::Pending, None),
            ])
            .is_err()
        );
        assert!(
            validate(&[
                item("b", &["a"], state, result),
                item("a", &[], State::Done, Some("checked-a")),
            ])
            .is_ok()
        );
    }
    assert!(
        validate(&[
            item("a", &[], State::Active, None),
            item("b", &[], State::Active, None),
        ])
        .is_err()
    );
    assert!(validate(&[item("a", &[], State::Done, None)]).is_err());
    assert!(validate(&[item("a", &[], State::Done, Some(" "))]).is_err());
}

#[test]
fn accepted_revision_checks_unit_receipt_and_preserves_completed_items() {
    let mut plan = Plan::new("wiki/orders".into()).unwrap();
    let checked_a = vec!["checked-a".to_owned()];
    let done_a = item("a", &[], State::Done, Some("checked-a"));
    let active_b = item("b", &["a"], State::Active, None);
    let entries = [done_a.clone(), active_b.clone()];
    assert_eq!(
        plan.accept("wiki/other", 0, 1, entries.to_vec(), &checked_a),
        Err(Fault::Stale)
    );
    assert_eq!(
        plan.accept("wiki/orders", 0, 1, entries.to_vec(), &[]),
        Err(Fault::Denied)
    );
    assert_eq!(plan.revision(), 0);
    assert!(plan.items().is_empty());

    plan.accept("wiki/orders", 0, 1, entries.to_vec(), &checked_a)
        .unwrap();
    assert_eq!(plan.items(), &entries);
    assert_eq!(
        plan.accept("wiki/orders", 0, 2, entries.to_vec(), &checked_a),
        Err(Fault::Stale)
    );
    assert_eq!(
        plan.accept("wiki/orders", 1, 1, entries.to_vec(), &checked_a),
        Err(Fault::Stale)
    );
    let replacement = item("a", &[], State::Done, Some("other-result"));
    let both = vec!["checked-a".to_owned(), "other-result".to_owned()];
    assert_eq!(
        plan.accept("wiki/orders", 1, 2, vec![replacement], &both),
        Err(Fault::Denied)
    );
    assert_eq!(
        plan.accept("wiki/orders", 1, 2, vec![], &both),
        Err(Fault::Denied)
    );
    assert_eq!(plan.revision(), 1);
    assert_eq!(plan.items(), &entries);

    let pending_b = item("b", &["a"], State::Pending, None);
    plan.accept("wiki/orders", 1, 2, vec![done_a, pending_b], &[])
        .unwrap();
    assert_eq!(plan.revision(), 2);
}

#[test]
fn skipped_dependency_is_satisfied() {
    assert!(
        validate(&[
            item("b", &["a"], State::Active, None),
            item("a", &[], State::Skipped, None),
        ])
        .is_ok()
    );
    assert!(
        validate(&[
            item("b", &["a"], State::Done, Some("checked-b")),
            item("a", &[], State::Skipped, None),
        ])
        .is_ok()
    );
    assert!(
        validate(&[
            item("b", &["a"], State::Active, None),
            item("a", &[], State::Blocked, None),
        ])
        .is_err()
    );
}

#[test]
fn validate_named_names_the_item() {
    use rust_lightweight_agent::plan::validate_named;

    let cases: Vec<(Vec<Item>, Fault, &str)> = vec![
        (chain(21), Fault::Limit, "more than 20 items (21)"),
        (
            vec![item(" ", &[], State::Pending, None)],
            Fault::Invalid,
            "item #1: id must not be blank",
        ),
        (
            vec![Item {
                title: " ".into(),
                ..item("a", &[], State::Pending, None)
            }],
            Fault::Invalid,
            "item \"a\": title must not be blank",
        ),
        (
            vec![
                item("a", &[], State::Pending, None),
                item("a", &[], State::Pending, None),
            ],
            Fault::Invalid,
            "item \"a\": duplicate id",
        ),
        (
            vec![item("a", &[], State::Done, None)],
            Fault::Invalid,
            "item \"a\": done item has no checked result id",
        ),
        (
            vec![
                item("a", &[], State::Active, None),
                item("b", &[], State::Pending, None),
                item("c", &[], State::Active, None),
            ],
            Fault::Invalid,
            "more than one active item: \"a\", \"c\"",
        ),
        (
            vec![item("b", &["x"], State::Pending, None)],
            Fault::Invalid,
            "item \"b\": depends on unknown id \"x\"",
        ),
        (
            vec![item("a", &["a"], State::Pending, None)],
            Fault::Invalid,
            "item \"a\": depends on itself",
        ),
        (
            vec![
                item("a", &[], State::Pending, None),
                item("b", &["a", "a"], State::Pending, None),
            ],
            Fault::Invalid,
            "item \"b\": lists dependency \"a\" more than once",
        ),
        (
            vec![
                item("a", &[], State::Pending, None),
                item("c", &["a"], State::Active, None),
            ],
            Fault::Invalid,
            "item \"c\": active but dependency \"a\" is not done",
        ),
        (
            vec![
                item("a", &[], State::Pending, None),
                item("b", &["a"], State::Done, Some("checked-b")),
            ],
            Fault::Invalid,
            "item \"b\": done but dependency \"a\" is not done",
        ),
        (
            cycle(),
            Fault::Invalid,
            "dependency cycle among: \"a\", \"b\"",
        ),
        (
            // "c" and "d" only wait on the cycle; they are not part of it.
            vec![
                item("a", &["b"], State::Pending, None),
                item("b", &["a"], State::Pending, None),
                item("c", &["a"], State::Pending, None),
                item("d", &["c"], State::Pending, None),
            ],
            Fault::Invalid,
            "dependency cycle among: \"a\", \"b\"",
        ),
    ];
    for (items, fault, message) in cases {
        assert_eq!(
            validate_named(&items),
            Err((fault.clone(), message.to_owned()))
        );
        assert_eq!(validate(&items), Err(fault), "{message}");
    }
    assert_eq!(validate_named(&chain(20)), Ok(()));
}
