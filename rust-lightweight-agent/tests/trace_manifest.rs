mod support;

use std::collections::BTreeMap;

#[tokio::test]
async fn all_pinned_traces() {
    let root = std::path::Path::new("tests/fixtures/loop_traces");
    let hashes = std::fs::read_to_string(root.join("SHA256SUMS")).unwrap();
    let entries: BTreeMap<_, _> = hashes
        .lines()
        .map(|l| {
            let (digest, path) = l.split_once("  ").unwrap();
            (path, digest)
        })
        .collect();
    assert_eq!(entries.len(), 14);
    assert_eq!(hashes.lines().count(), 14);
    for name in [
        "text",
        "resume",
        "transform",
        "finish-end",
        "aborted",
        "error",
        "single-continuation",
        "queued-prepare",
        "tool-success",
        "malformed",
        "truncated",
        "sequential-abort",
        "hook-denial",
        "termination",
    ] {
        let file = format!("{name}.jsonl");
        let bytes = std::fs::read(root.join(&file)).unwrap();
        assert_eq!(support::digest(&bytes), entries[file.as_str()], "{file}");
        let (expected_hash, actual_hash) = support::assert_trace(name).await;
        println!("PAIR {name} {expected_hash} {actual_hash}");
        assert_eq!(expected_hash, actual_hash);
    }
}
