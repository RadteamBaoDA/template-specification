use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const FIXTURE_PATH: &str = "tests/fixtures/achl/lifecycle.json";
const DRIVER_TIMEOUT: Duration = Duration::from_secs(15);

fn run_driver(driver_path: &Path, requests: &[Value]) -> Result<String, String> {
    if !driver_path.is_absolute() || !driver_path.is_file() {
        return Err(format!(
            "ACHL_CONTRACT_DRIVER must be an existing absolute path, got {driver_path:?}"
        ));
    }
    let is_js = driver_path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mjs") || ext.eq_ignore_ascii_case("js"));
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

    let (out_tx, out_rx) = mpsc::channel();
    let out_thread = std::thread::spawn(move || {
        let mut buf = String::new();
        for line in BufReader::new(stdout).lines() {
            match line {
                Ok(l) => {
                    buf.push_str(&l);
                    buf.push('\n');
                }
                Err(_) => break,
            }
        }
        let _ = out_tx.send(buf);
    });
    let err_thread = std::thread::spawn(move || {
        let mut buf = String::new();
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if buf.len() < 4096 {
                buf.push_str(&line);
                buf.push('\n');
            }
        }
        buf
    });

    for req in requests {
        let line = serde_json::to_string(req).map_err(|e| e.to_string())?;
        let _ = writeln!(stdin, "{line}");
    }
    let _ = stdin.flush();
    drop(stdin);

    let deadline = Instant::now() + DRIVER_TIMEOUT;
    let raw_out = loop {
        match out_rx.recv_timeout(Duration::from_millis(50)) {
            Ok(data) => break data,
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
    let _ = out_thread.join();
    let err_tail = err_thread.join().unwrap_or_default();
    if !status.success() {
        return Err(format!("driver exited with {status}: {err_tail}"));
    }
    Ok(raw_out)
}

fn validate_lifecycle_output(raw_stdout: &str, fixture: &Value) -> Result<usize, String> {
    let cases = fixture["cases"]
        .as_array()
        .ok_or("fixture.cases must be array")?;
    let expected_rev = fixture["expectedDriverRevision"]
        .as_str()
        .ok_or("missing expectedDriverRevision")?;
    let mut expected_map: BTreeMap<&str, &Value> = BTreeMap::new();
    for c in cases {
        let cid = c["caseId"].as_str().ok_or("case missing caseId")?;
        expected_map.insert(cid, c);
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
        if !reply["reasonCodes"].is_array() {
            return Err(format!("reasonCodes must be array on {cid}"));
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
            "expected": { "disposition": "rejected", "acceptedCount": 0, "stateArchived": false }
        }]
    });
    let valid = json!({
        "schema": 1,
        "caseId": "lc-stale",
        "driverRevision": "mock-driver-v1",
        "reasonCodes": ["STALE_GENERATION"],
        "disposition": "rejected",
        "acceptedCount": 0,
        "doubleCount": false,
        "stateArchived": false,
        "capacityReservedUntilAbsence": true,
        "userCompletionBlocked": false
    });
    assert_eq!(
        validate_lifecycle_output(&valid.to_string(), &fixture).unwrap(),
        1
    );

    // Stale frame accepted -> rejected
    let mut stale_acc = valid.clone();
    stale_acc["disposition"] = json!("accepted");
    stale_acc["acceptedCount"] = json!(1);
    assert!(validate_lifecycle_output(&stale_acc.to_string(), &fixture).is_err());

    // Double count -> rejected
    let mut dbl = valid.clone();
    dbl["doubleCount"] = json!(true);
    assert!(validate_lifecycle_output(&dbl.to_string(), &fixture).is_err());

    // State archive -> rejected
    let mut arch = valid.clone();
    arch["stateArchived"] = json!(true);
    assert!(validate_lifecycle_output(&arch.to_string(), &fixture).is_err());

    // Duplicate & missing -> rejected
    let dup = format!("{valid}\n{valid}");
    assert!(validate_lifecycle_output(&dup, &fixture).is_err());
    assert!(validate_lifecycle_output("", &fixture).is_err());
}

#[test]
fn lifecycle_contract() {
    let driver_env = std::env::var("ACHL_CONTRACT_DRIVER")
        .expect("ACHL_CONTRACT_DRIVER must be set to an existing absolute driver path");
    let raw_fixture = std::fs::read_to_string(FIXTURE_PATH).expect("read lifecycle fixture");
    let fixture: Value = serde_json::from_str(&raw_fixture).expect("parse lifecycle fixture");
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
    let count = validate_lifecycle_output(&raw_out, &fixture).expect("validate lifecycle output");
    assert_eq!(count, 11);
}
