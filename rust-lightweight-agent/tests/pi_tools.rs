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
