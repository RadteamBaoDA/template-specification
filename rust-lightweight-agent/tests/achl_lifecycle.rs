use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const FIXTURE_PATH: &str = "tests/fixtures/achl/lifecycle.json";
const DRIVER_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_STDOUT_BYTES: usize = 4 * 1024 * 1024;
const MAX_STDERR_BYTES: usize = 8 * 1024;

fn resolve_expected_revision(fallback: &str) -> Result<String, String> {
    let from_env = std::env::var("ACHL_EXPECTED_DRIVER_REVISION")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let require_real = std::env::var("ACHL_REQUIRE_REAL_DRIVER").ok().as_deref() == Some("1");
    if require_real {
        let rev = from_env
            .ok_or("ACHL_EXPECTED_DRIVER_REVISION must be set when ACHL_REQUIRE_REAL_DRIVER=1")?;
        if rev.to_ascii_lowercase().starts_with("mock-") {
            return Err(format!(
                "mock driver revision {rev} is forbidden when ACHL_REQUIRE_REAL_DRIVER=1"
            ));
        }
        return Ok(rev);
    }
    let rev = from_env.unwrap_or_else(|| fallback.trim().to_owned());
    if rev.is_empty() {
        return Err("expectedDriverRevision must be non-empty".into());
    }
    Ok(rev)
}

fn read_bounded(mut reader: impl Read, max_bytes: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("read error: {e}"))?;
        if n == 0 {
            break;
        }
        if out.len().saturating_add(n) > max_bytes {
            return Err(format!("output exceeded {max_bytes} bytes"));
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(out)
}

fn run_driver(driver_path: &Path, requests: &[Value]) -> Result<String, String> {
    if !driver_path.is_absolute() || !driver_path.is_file() {
        return Err(format!(
            "ACHL_CONTRACT_DRIVER must be an existing absolute path, got {driver_path:?}"
        ));
    }
    let is_js = driver_path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("mjs")
                || ext.eq_ignore_ascii_case("js")
                || ext.eq_ignore_ascii_case("cjs")
        });
    let mut cmd = if is_js {
        let mut c = Command::new("node");
        c.arg(driver_path);
        c
    } else {
        Command::new(driver_path)
    };
    cmd.env_clear();
    for key in [
        "PATH",
        "Path",
        "SYSTEMROOT",
        "SystemRoot",
        "TEMP",
        "TMP",
        "HOME",
    ] {
        if let Ok(val) = std::env::var(key) {
            cmd.env(key, val);
        }
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("spawn driver failed: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("missing driver stdin")?;
    let stdout = child.stdout.take().ok_or("missing driver stdout")?;
    let stderr = child.stderr.take().ok_or("missing driver stderr")?;

    let deadline = Instant::now() + DRIVER_TIMEOUT;

    let payload: Vec<u8> = requests
        .iter()
        .map(|r| {
            serde_json::to_string(r)
                .map(|s| format!("{s}\n"))
                .map_err(|e| e.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?
        .concat()
        .into_bytes();

    // Write stdin on a dedicated thread so a non-reading child cannot block the deadline.
    let writer_thread = std::thread::spawn(move || {
        let _ = stdin.write_all(&payload);
        let _ = stdin.flush();
    });

    let (out_tx, out_rx) = mpsc::channel();
    let out_thread = std::thread::spawn(move || {
        let res = read_bounded(stdout, MAX_STDOUT_BYTES);
        let _ = out_tx.send(res);
    });
    let err_thread = std::thread::spawn(move || {
        let mut r = stderr;
        let mut buf = Vec::new();
        let mut chunk = [0u8; 2048];
        loop {
            match r.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) if buf.len() < MAX_STDERR_BYTES => {
                    let take = n.min(MAX_STDERR_BYTES - buf.len());
                    buf.extend_from_slice(&chunk[..take]);
                }
                Ok(_) => {
                    // Drain and discard excess stderr so the child cannot block on a full pipe.
                }
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let raw_bytes = loop {
        match out_rx.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(data)) => break data,
            Ok(Err(e)) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("driver stdout rejected: {e}"));
            }
            Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < deadline => continue,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("driver timed out or closed: {e}"));
            }
        }
    };
    let status = child
        .wait()
        .map_err(|e| format!("wait driver failed: {e}"))?;
    let _ = writer_thread.join();
    let _ = out_thread.join();
    let err_tail = err_thread.join().unwrap_or_default();
    if !status.success() {
        return Err(format!("driver exited with {status}: {err_tail}"));
    }
    String::from_utf8(raw_bytes).map_err(|e| format!("invalid UTF-8 stdout: {e}"))
}

fn validate_lifecycle_output(
    raw_stdout: &str,
    fixture: &Value,
    expected_rev: &str,
) -> Result<usize, String> {
    if expected_rev.trim().is_empty() {
        return Err("expectedDriverRevision must be non-empty".into());
    }
    let cases = fixture["cases"]
        .as_array()
        .ok_or("fixture.cases must be array")?;
    let mut expected_map: BTreeMap<&str, &Value> = BTreeMap::new();
    for c in cases {
        let cid = c["caseId"].as_str().ok_or("case missing caseId")?;
        if expected_map.insert(cid, c).is_some() {
            return Err(format!("duplicate caseId in fixture: {cid}"));
        }
    }

    let mut seen: BTreeSet<String> = BTreeSet::new();
    for line in raw_stdout.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let reply: Value =
            serde_json::from_str(line).map_err(|e| format!("malformed JSONL: {e}"))?;
        if reply["schema"] != json!(1) {
            return Err(format!("unexpected schema: {}", reply["schema"]));
        }
        let cid = reply["caseId"]
            .as_str()
            .ok_or("reply missing string caseId")?;
        let Some(case_def) = expected_map.get(cid) else {
            return Err(format!("unknown caseId: {cid}"));
        };
        if !seen.insert(cid.to_owned()) {
            return Err(format!("duplicate caseId: {cid}"));
        }
        if reply["driverRevision"].as_str() != Some(expected_rev) {
            return Err(format!("stale driverRevision on {cid}"));
        }
        let reasons = reply["reasonCodes"]
            .as_array()
            .ok_or_else(|| format!("reasonCodes must be array on {cid}"))?;
        if reasons.is_empty()
            || !reasons
                .iter()
                .all(|r| r.as_str().is_some_and(|s| !s.trim().is_empty()))
        {
            return Err(format!(
                "reasonCodes must contain non-empty strings on {cid}"
            ));
        }

        // Universal lifecycle invariants
        if reply["doubleCount"] != Value::Bool(false) {
            return Err(format!("doubleCount violated on {cid}"));
        }
        if reply["stateArchived"] != Value::Bool(false) {
            return Err(format!("stateArchived must remain false on {cid}"));
        }
        if reply["capacityReservedUntilAbsence"] != Value::Bool(true) {
            return Err(format!(
                "capacityReservedUntilAbsence must be true on {cid}"
            ));
        }
        if reply["userCompletionBlocked"] != Value::Bool(false) {
            return Err(format!("userCompletionBlocked must be false on {cid}"));
        }
        if reply["grantRevoked"] != Value::Bool(true) {
            return Err(format!("grantRevoked must be true on terminal frame {cid}"));
        }
        if reply["deletionReconciled"] != Value::Bool(true) {
            return Err(format!(
                "deletionReconciled must be true when confirmed on {cid}"
            ));
        }
        // Cross-field invariants: receiptAccepted == false => 0, true => 1
        if reply["receiptAccepted"] == Value::Bool(false) && reply["acceptedCount"] != json!(0) {
            return Err(format!(
                "unaccepted receipt must have acceptedCount==0 on {cid}"
            ));
        }
        if reply["receiptAccepted"] == Value::Bool(true) && reply["acceptedCount"] != json!(1) {
            return Err(format!(
                "accepted receipt must have acceptedCount==1 on {cid}"
            ));
        }

        let exp = case_def["expected"]
            .as_object()
            .ok_or("case missing expected object")?;
        for (k, v) in exp {
            if reply.get(k) != Some(v) {
                return Err(format!(
                    "mismatch on {cid}.{k}: got={:?} expected={v}",
                    reply.get(k)
                ));
            }
        }
    }

    for cid in expected_map.keys() {
        if !seen.contains(*cid) {
            return Err(format!("missing case reply: {cid}"));
        }
    }
    Ok(seen.len())
}

#[test]
fn naive_lifecycle_driver_is_rejected() {
    let fixture = json!({
        "expectedDriverRevision": "mock-driver-v1",
        "cases": [{
            "caseId": "lc-stale",
            "expected": { "disposition": "rejected", "receiptAccepted": false, "acceptedCount": 0, "stateArchived": false }
        }]
    });
    let valid = json!({
        "schema": 1,
        "caseId": "lc-stale",
        "driverRevision": "mock-driver-v1",
        "reasonCodes": ["STALE_GENERATION"],
        "disposition": "rejected",
        "receiptAccepted": false,
        "projectionAccepted": false,
        "acceptedCount": 0,
        "doubleCount": false,
        "stateArchived": false,
        "capacityReservedUntilAbsence": true,
        "userCompletionBlocked": false,
        "grantRevoked": true,
        "deletionReconciled": true
    });
    assert_eq!(
        validate_lifecycle_output(&valid.to_string(), &fixture, "mock-driver-v1").unwrap(),
        1
    );

    let mut stale_acc = valid.clone();
    stale_acc["disposition"] = json!("accepted");
    stale_acc["receiptAccepted"] = json!(true);
    stale_acc["acceptedCount"] = json!(1);
    assert!(validate_lifecycle_output(&stale_acc.to_string(), &fixture, "mock-driver-v1").is_err());

    let mut dbl = valid.clone();
    dbl["doubleCount"] = json!(true);
    assert!(validate_lifecycle_output(&dbl.to_string(), &fixture, "mock-driver-v1").is_err());

    let mut arch = valid.clone();
    arch["stateArchived"] = json!(true);
    assert!(validate_lifecycle_output(&arch.to_string(), &fixture, "mock-driver-v1").is_err());

    let mut bad_receipt = valid.clone();
    bad_receipt["acceptedCount"] = json!(1);
    assert!(
        validate_lifecycle_output(&bad_receipt.to_string(), &fixture, "mock-driver-v1").is_err()
    );

    let dup = format!("{valid}\n{valid}");
    assert!(validate_lifecycle_output(&dup, &fixture, "mock-driver-v1").is_err());
    assert!(validate_lifecycle_output("", &fixture, "mock-driver-v1").is_err());
}

#[test]
fn lifecycle_contract() {
    let driver_env = std::env::var("ACHL_CONTRACT_DRIVER")
        .expect("ACHL_CONTRACT_DRIVER must be set to an existing absolute driver path");
    let raw_fixture = std::fs::read_to_string(FIXTURE_PATH).expect("read lifecycle fixture");
    let fixture: Value = serde_json::from_str(&raw_fixture).expect("parse lifecycle fixture");
    let expected_rev = resolve_expected_revision(
        fixture["expectedDriverRevision"]
            .as_str()
            .unwrap_or_default(),
    )
    .expect("resolve expected driver revision");

    let requests: Vec<Value> = fixture["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            json!({
                "schema": 1,
                "caseId": c["caseId"],
                "operation": "lifecycle_case",
                "input": c["input"]
            })
        })
        .collect();

    let raw_out = run_driver(Path::new(&driver_env), &requests).expect("run lifecycle driver");
    let count = validate_lifecycle_output(&raw_out, &fixture, &expected_rev)
        .expect("validate lifecycle output");
    assert_eq!(count, 16);
}
