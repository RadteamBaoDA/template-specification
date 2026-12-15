#[path = "support/pilot.rs"]
mod pilot;

use pilot::pilot;
use rust_lightweight_agent::wire::Fault;

#[test]
fn pilot_fails_closed_without_staging_credentials() {
    assert_eq!(pilot("two_hosts_three_pages"), Err(Fault::Denied));
}

#[test]
#[ignore = "requires approved staging BE, a deployed image, and actual job, usage and host reports"]
fn isolated_pilot() {
    let report = pilot("two_hosts_three_pages").unwrap();
    assert_eq!(report.pages_accepted, 3);
    assert_eq!(report.stale_writes, 0);
    assert_eq!(report.orphans_after_reconciliation, 0);
}
