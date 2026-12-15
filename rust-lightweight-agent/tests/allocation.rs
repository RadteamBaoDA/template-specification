use rust_lightweight_agent::{allocation::*, wire::*};
use tokio::time::{Duration, advance};
fn binding(job: &str) -> Binding {
    Binding {
        run_id: "r".into(),
        allocation_id: "a".into(),
        generation: 1,
        job_id: job.into(),
        epoch: 1,
    }
}
fn settled_page() -> Allocation {
    let mut a = Allocation::new();
    a.bind(binding("j1"), "scope").unwrap();
    a.settle(&binding("j1")).unwrap();
    a
}
#[test]
fn reject_stale() {
    let mut a = settled_page();
    let old = a.binding().unwrap().clone();
    a.reset(&old).unwrap();
    assert!(a.binding().is_none());
    assert!(a.reset(&old).is_err());
    assert!(a.bind(old.clone(), "scope").is_err());
    assert!(a.bind(binding("j2"), "other").is_err());
    a.bind(binding("j2"), "scope").unwrap();
    assert!(a.settle(&old).is_err());
    assert!(a.reset(&binding("j2")).is_err());
}
#[test]
fn reuse_and_duplicate_reset() {
    let mut a = settled_page();
    a.dispatch_reset("reset1", "j1", 1).unwrap();
    a.bind(binding("j2"), "scope").unwrap();
    a.dispatch_reset("reset1", "j1", 1).unwrap();
    assert_eq!(a.binding(), Some(&binding("j2")));
    assert!(a.dispatch_reset("reset1", "j2", 1).is_err());
    a.settle(&binding("j2")).unwrap();
    a.dispatch_reset("reset2", "j2", 1).unwrap();
    a.bind(binding("j3"), "scope").unwrap();
    assert!(a.dispatch_reset("reset1", "j1", 1).is_err());
}
#[tokio::test(start_paused = true)]
async fn deadlines() {
    let mut a = settled_page();
    advance(Duration::from_secs(5)).await;
    assert!(a.reset(&binding("j1")).is_err());
    let mut b = settled_page();
    b.reset(&binding("j1")).unwrap();
    advance(Duration::from_secs(30)).await;
    assert!(b.bind(binding("j2"), "scope").is_err());
}
