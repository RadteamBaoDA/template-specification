use rust_lightweight_agent::context::{Budget, FrozenRole, PackedContext, RoleKind, input_cap};
use rust_lightweight_agent::pi::usage::{
    Usage, UsageCost, add_usage_to_totals, combine_usage, create_usage_totals,
};
use rust_lightweight_agent::wire::Fault;

fn frozen_role() -> FrozenRole {
    FrozenRole {
        kind: RoleKind::Planner,
        model_id: "pilot-model".into(),
        revision: None,
        tokenizer: "pilot-tokenizer".into(),
        locality: "private".into(),
        window: 16_384,
        price_version: "price-1".into(),
    }
}

#[test]
fn context_cap() {
    assert_eq!(input_cap(16_384, 20_000, 4_096).unwrap(), 10_649);
    assert!(input_cap(16_383, 20_000, 4_096).is_err());
    assert_eq!(input_cap(16_384, 8_000, 4_096).unwrap(), 8_000);
    assert_eq!(input_cap(16_384, 20_000, 3_096).unwrap(), 11_649);
    assert_eq!(
        input_cap(u32::MAX, u32::MAX, u32::MAX).unwrap(),
        2_791_728_742
    );
}

#[test]
fn packed_tokens_must_fit_without_truncation() {
    let role = frozen_role();
    let budget = Budget {
        role: role.clone(),
        role_in: 20_000,
        role_out: 4_096,
    };
    let mut packed = PackedContext {
        role,
        tokens: 10_649,
    };
    assert!(budget.validate(&packed).is_ok());
    packed.tokens += 1;
    assert_eq!(budget.validate(&packed), Err(Fault::Overflow));
    packed.tokens = u64::MAX;
    assert_eq!(budget.validate(&packed), Err(Fault::Overflow));
}

#[test]
fn packed_context_requires_the_frozen_model_role_and_price() {
    let role = frozen_role();
    let mut budget = Budget {
        role: role.clone(),
        role_in: 20_000,
        role_out: 4_096,
    };
    let mut packed = PackedContext { role, tokens: 10 };
    packed.role.locality = "external".into();
    assert_eq!(budget.validate(&packed), Err(Fault::Stale));
    packed.role = budget.role.clone();
    packed.role.kind = RoleKind::Writer;
    assert_eq!(budget.validate(&packed), Err(Fault::Stale));
    packed.role = budget.role.clone();
    budget.role.price_version.clear();
    packed.role.price_version.clear();
    assert_eq!(budget.validate(&packed), Err(Fault::Invalid));
}

fn usage(total: f64, total_from_provider: Option<bool>) -> Usage {
    Usage {
        input: 1,
        output: 1,
        cache_read: 0,
        cache_write: 0,
        total_tokens: 2,
        cost: UsageCost {
            total,
            total_from_provider,
            ..UsageCost::default()
        },
        ..Usage::default()
    }
}

#[test]
fn usage_cost_is_provider_reported_only_when_both_parts_are() {
    // Pi packages/coding-agent/test/usage-totals.test.ts.
    for (left, right, expected) in [
        (Some(true), Some(true), true),
        (Some(true), None, false),
        (None, Some(true), false),
        (None, None, false),
        (Some(true), Some(false), false),
    ] {
        let combined = combine_usage(&usage(1.0, left), &usage(2.0, right)).unwrap();
        assert_eq!(combined.cost.total, 3.0);
        assert_eq!(combined.cost.total_from_provider, Some(expected));
    }
}

#[test]
fn optional_usage_splits_preserve_missing_versus_explicit_zero() {
    // Pi packages/coding-agent/test/usage-totals.test.ts checks image output.
    let unreported = usage(1.0, None);
    let mut first = Usage {
        image_output: Some(3),
        reasoning: Some(0),
        ..unreported.clone()
    };
    let second = Usage {
        image_output: Some(4),
        cache_write_1h: Some(0),
        ..unreported.clone()
    };
    assert_eq!(
        combine_usage(&first, &unreported).unwrap().image_output,
        Some(3)
    );
    let combined = combine_usage(&first, &second).unwrap();
    assert_eq!(combined.image_output, Some(7));
    assert_eq!(combined.reasoning, Some(0));
    assert_eq!(combined.cache_write_1h, Some(0));
    assert_eq!(combined.total_tokens, 4);
    first.image_output = Some(0);
    assert_eq!(
        combine_usage(&unreported, &first).unwrap().image_output,
        Some(0)
    );
    let combined = combine_usage(&unreported, &unreported).unwrap();
    assert_eq!(combined.image_output, None);
    assert_eq!(combined.reasoning, None);
    assert_eq!(combined.cache_write_1h, None);
    let serialized = serde_json::to_value(combined).unwrap();
    assert!(!serialized.as_object().unwrap().contains_key("imageOutput"));
}

#[test]
fn totals_add_primary_counters_and_cost_with_atomic_overflow_check() {
    let mut totals = create_usage_totals();
    let reporting = Usage {
        input: 3,
        output: 5,
        cache_read: 7,
        cache_write: 11,
        reasoning: Some(3),
        cache_write_1h: Some(7),
        image_output: Some(2),
        total_tokens: 26,
        ..usage(2.5, None)
    };
    add_usage_to_totals(&mut totals, &reporting).unwrap();
    add_usage_to_totals(&mut totals, &reporting).unwrap();
    assert_eq!(
        (
            totals.input,
            totals.output,
            totals.cache_read,
            totals.cache_write,
            totals.cost
        ),
        (6, 10, 14, 22, 5.0)
    );
    let before = totals.clone();
    let exceeds = Usage {
        output: u64::MAX,
        ..reporting
    };
    assert_eq!(
        add_usage_to_totals(&mut totals, &exceeds),
        Err(Fault::Overflow)
    );
    assert_eq!(totals, before);
    assert_eq!(
        combine_usage(&exceeds, &usage(0.0, None)),
        Err(Fault::Overflow)
    );
}
