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
