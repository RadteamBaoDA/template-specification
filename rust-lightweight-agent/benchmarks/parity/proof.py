"""Hash-bound release evidence bundle validation and capture helpers.

The bundle detects accidental artifact mixing. It is not a signature and does
not authenticate an untrusted producer.
"""
from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import json
import os
import pathlib
import platform
import re
import subprocess
import sys
from typing import Any


def _sha(path: pathlib.Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(block)
    return h.hexdigest()


def _canonical_digest(value: dict[str, Any]) -> str:
    body = {k: v for k, v in value.items() if k != "bundle_sha256"}
    return hashlib.sha256(json.dumps(body, sort_keys=True, separators=(",", ":")).encode()).hexdigest()


def seal_bundle(root: pathlib.Path, manifest: dict[str, Any]) -> pathlib.Path:
    manifest["bundle_sha256"] = _canonical_digest(manifest)
    target = root / "proof.json"
    target.write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    return target


def verify_bundle(root: pathlib.Path, expected: dict) -> dict:
    """Verify one internally consistent evidence bundle against release inputs."""
    errors: list[str] = []
    try:
        manifest = json.loads((root / "proof.json").read_text(encoding="utf-8-sig"))
    except (OSError, UnicodeError, json.JSONDecodeError) as exc:
        return {"status": "INCOMPLETE", "reasons": [f"unreadable proof.json: {exc}"]}
    if not isinstance(manifest, dict) or manifest.get("schema_version") != 1:
        return {"status": "INCOMPLETE", "reasons": ["unsupported proof manifest"]}
    if manifest.get("bundle_sha256") != _canonical_digest(manifest):
        errors.append("proof manifest seal mismatch")
    for key in ("run_id", "candidate_sha256", "source_revision"):
        if expected.get(key) is not None:
            actual = manifest.get(key)
            wanted = expected[key]
            if key == "candidate_sha256" and isinstance(actual, str) and isinstance(wanted, str):
                matches = actual.lower() == wanted.lower()
            else:
                matches = actual == wanted
            if not matches:
                errors.append(f"{key} mismatch")
    files = manifest.get("files")
    if not isinstance(files, dict) or not files:
        errors.append("proof file hash inventory missing")
        files = {}
    for rel, digest in files.items():
        path = (root / rel).resolve()
        try:
            path.relative_to(root.resolve())
        except ValueError:
            errors.append(f"artifact path escapes proof root: {rel}")
            continue
        if not path.is_file():
            errors.append(f"missing artifact: {rel}")
        elif not isinstance(digest, str) or _sha(path) != digest:
            errors.append(f"artifact hash mismatch: {rel}")
    executables = manifest.get("test_executables")
    if not isinstance(executables, dict) or not executables:
        errors.append("test executable hash inventory missing")
    else:
        for suite, record in executables.items():
            if not isinstance(record, dict) or not isinstance(record.get("path"), str):
                errors.append(f"invalid test executable record: {suite}")
                continue
            path = (root / record["path"]).resolve()
            try:
                path.relative_to(root.resolve())
            except ValueError:
                errors.append(f"test executable escapes proof root: {suite}")
                continue
            if not path.is_file() or _sha(path) != record.get("sha256"):
                errors.append(f"test executable hash mismatch: {suite}")
    if expected.get("require_role_manifest"):
        try:
            role = json.loads((root / "candidate.json").read_text(encoding="utf-8-sig"))
            required = {"role", "revision", "tree", "clean", "build_command", "platform", "executable", "version", "sha256"}
            if not required.issubset(role) or role.get("role") != "candidate" or role.get("clean") is not True:
                errors.append("candidate role manifest incomplete")
            elif str(role.get("sha256", "")).lower() != str(manifest.get("candidate_sha256", "")).lower():
                errors.append("candidate role manifest binary hash mismatch")
            elif role.get("revision") != manifest.get("source_revision") or role.get("tree") != manifest.get("tree"):
                errors.append("candidate role manifest provenance mismatch")
        except (OSError, UnicodeError, json.JSONDecodeError):
            errors.append("candidate role manifest missing or unreadable")
    suites = manifest.get("suites")
    if not isinstance(suites, dict):
        errors.append("suite identity inventory missing")
        suites = {}
    for suite in expected.get("required_suites", []):
        records = suites.get(suite)
        if not isinstance(records, dict) or not records:
            errors.append(f"required suite identity missing: {suite}")
        elif any(status not in {"ok", "FAILED", "ignored"} for status in records.values()):
            errors.append(f"invalid test status in suite: {suite}")
    observed = {name: status for records in suites.values() if isinstance(records, dict) for name, status in records.items()}
    for name in expected.get("required_test_names", []):
        status = observed.get(name)
        if status is None:
            status = next((value for actual, value in observed.items() if actual.rsplit("::", 1)[-1] == name), None)
        if status is None:
            errors.append(f"required test identity missing: {name}")
        elif status != "ok":
            errors.append(f"required test failed or skipped: {name} ({status})")
    if expected.get("require_worker_receipt"):
        receipts = manifest.get("worker_receipts")
        if not isinstance(receipts, list) or not receipts or any(x not in files for x in receipts):
            errors.append("worker receipt missing or not hash-bound")
    inventory = manifest.get("test_inventory")
    if not isinstance(inventory, dict) or not isinstance(inventory.get("rust"), dict) or not isinstance(inventory.get("python"), list):
        errors.append("reviewed test identity inventory missing")
    else:
        for suite, names in inventory["rust"].items():
            current = suites.get(suite)
            if not isinstance(names, list) or not isinstance(current, dict) or not set(names).issubset(current):
                errors.append(f"candidate omitted reviewed Rust identities: {suite}")
        python_tests = manifest.get("python_tests")
        if not isinstance(python_tests, dict):
            errors.append("Python test identity results missing")
        elif not set(inventory["python"]).issubset(python_tests):
            # Accept stable method suffixes for unittest's shorter verbose format.
            suffixes = {str(name).rsplit(".", 1)[-1] for name in python_tests}
            if any(str(name).rsplit(".", 1)[-1] not in suffixes for name in inventory["python"]):
                errors.append("candidate omitted reviewed Python identities")
        if not any(str(name).rsplit(".", 1)[-1] == "test_reject_mixed_proof" and status == "ok" for name, status in python_tests.items()):
            errors.append("required Python proof regression test missing or failed")
    studies = manifest.get("studies")
    if not isinstance(studies, dict) or set(studies) != {"parallel", "sequential"}:
        errors.append("both study modes are required")
    else:
        for mode, rel in studies.items():
            try:
                if rel not in files:
                    errors.append(f"study is not hash-bound: {mode}")
                    continue
                data = json.loads((root / rel).read_text(encoding="utf-8-sig"))
                rows = data.get("study")
                if not isinstance(rows, list) or any(row.get("mode") != mode or row.get("k") != 2 for row in rows if isinstance(row, dict)):
                    errors.append(f"study mode or k mismatch: {mode}")
                if data.get("seed") != 713:
                    errors.append(f"study seed mismatch: {mode}")
                if expected.get("candidate_sha256") and str(data.get("binary_sha256", "")).lower() != str(expected["candidate_sha256"]).lower():
                    errors.append(f"study binary mismatch: {mode}")
                tasks = [row.get("family") for row in rows if isinstance(row, dict)] if isinstance(rows, list) else []
                if len(tasks) != 5 or len(set(map(str, tasks))) != 5:
                    errors.append(f"study task set incomplete: {mode}")
                summary = data.get("summary")
                if not isinstance(summary, dict):
                    errors.append(f"study summary missing: {mode}")
                else:
                    for arm in ("baseline", "adaptive"):
                        result = summary.get(arm)
                        if not isinstance(result, dict) or result.get("count") != 5:
                            errors.append(f"study arm incomplete: {mode}/{arm}")
                        elif result.get("passed") != 5:
                            errors.append(f"study arm failed: {mode}/{arm}")
            except (OSError, UnicodeError, json.JSONDecodeError, AttributeError):
                errors.append(f"invalid study artifact: {mode}")
    try:
        isolation = json.loads((root / "isolation.json").read_text(encoding="utf-8-sig"))
        if isolation.get("run_id") != manifest.get("run_id"):
            errors.append("isolation receipt run_id mismatch")
        if isolation.get("external_interfaces") != [] or isolation.get("loopback_fixture_only") is not True:
            errors.append("isolation receipt does not bind loopback-only execution")
    except (OSError, UnicodeError, json.JSONDecodeError, AttributeError):
        errors.append("isolation receipt missing or unreadable")
    if errors:
        return {"status": "INCOMPLETE", "reasons": errors, "run_id": manifest.get("run_id")}
    failed = [f"{suite}::{name}" for suite, tests in suites.items() for name, status in tests.items() if status == "FAILED"]
    return {"status": "FAIL" if failed else "PASS", "reasons": [f"failed test: {name}" for name in failed], "run_id": manifest.get("run_id"), "candidate_sha256": manifest.get("candidate_sha256"), "bundle_sha256": manifest["bundle_sha256"]}


SUITES = ("turn_loop", "tool_execution", "tool_loop_unit", "tool_parity", "code_tools", "harness_e2e", "mcp_parity", "skill_runtime", "skills_instructions", "business", "session_store", "provider_resilience", "achl_lifecycle")
REVIEWED_BASELINE = "a10f2bd90fb3abfb27376c999f3fcea4249e9ce6cb61f24fa9bf0b2b5d234d1b"
REQUIRED_NEW_TESTS = (
    "kill_after_result_before_ack",
    "child_scope_after_resume",
    "parent_child_mutation_and_cancel",
    "shared_budget_real_retry_race",
    "provider_settles_successful_retry_usage",
    "adaptive_auxiliary_settles_shared_attempt_cost",
    "verified_winner_and_restricted_roles",
)


def _run(command: list[str], cwd: pathlib.Path, env: dict[str, str], log: pathlib.Path) -> dict:
    started = dt.datetime.now(dt.timezone.utc).isoformat()
    proc = subprocess.run(command, cwd=cwd, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    log.write_text(proc.stdout, encoding="utf-8")
    return {"command": command, "started_utc": started, "ended_utc": dt.datetime.now(dt.timezone.utc).isoformat(), "exit_code": proc.returncode, "log": log.name, "log_sha256": _sha(log)}


def freeze_reviewed_inventory(repo: pathlib.Path, out: pathlib.Path, env: dict[str, str]) -> dict:
    import io
    import tarfile
    archive = subprocess.run(["git", "archive", "--format=tar", REVIEWED_BASELINE, "rust-lightweight-agent"], cwd=repo, capture_output=True, check=True).stdout
    baseline = out / "reviewed-source"
    baseline.mkdir()
    with tarfile.open(fileobj=io.BytesIO(archive), mode="r:") as tar:
        tar.extractall(baseline, filter="data")
    checkout = baseline / "rust-lightweight-agent"
    target = out / "reviewed-target"
    review_env = dict(env, CARGO_TARGET_DIR=str(target))
    rust: dict[str, list[str]] = {}
    for suite in SUITES:
        result = subprocess.run(["cargo", "test", "--manifest-path", str(checkout / "Cargo.toml"), "--locked", "--all-features", "--target-dir", str(target), "--test", suite, "--", "--list"], cwd=checkout, env=review_env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        if result.returncode:
            raise RuntimeError(f"reviewed identity listing failed for {suite}: {result.stdout[-2000:]}")
        names = sorted(line.split(": test", 1)[0].strip() for line in result.stdout.splitlines() if line.strip().endswith(": test"))
        if not names or len(names) != len(set(names)):
            raise RuntimeError(f"reviewed identity inventory missing/duplicate for {suite}")
        rust[suite] = names
    # Import and discover the reviewed Python tests without executing them.
    old_path = list(sys.path)
    try:
        sys.path.insert(0, str(checkout / "benchmarks" / "parity"))
        import importlib.util
        import unittest
        python_ids: list[str] = []
        for path in sorted((checkout / "benchmarks" / "parity").glob("test*.py")):
            spec = importlib.util.spec_from_file_location(path.stem, path)
            if spec is None or spec.loader is None:
                raise RuntimeError(f"cannot load reviewed Python test module {path.name}")
            module = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(module)
            suite = unittest.defaultTestLoader.loadTestsFromModule(module)
            def collect(node: unittest.TestSuite | unittest.TestCase) -> None:
                if isinstance(node, unittest.TestSuite):
                    for item in node:
                        collect(item)
                else:
                    python_ids.append(node.id())
            collect(suite)
    finally:
        sys.path[:] = old_path
    if not python_ids or len(python_ids) != len(set(python_ids)):
        raise RuntimeError("reviewed Python identity inventory missing/duplicate")
    return {"revision": REVIEWED_BASELINE, "rust": rust, "python": sorted(python_ids)}


def _parse_rust_test_log(path: pathlib.Path) -> dict[str, dict[str, str]]:
    suites: dict[str, dict[str, str]] = {}
    current = None
    for line in path.read_text(encoding="utf-8-sig").splitlines():
        header = re.search(r"Running .*?(?:deps[/\\]|tests[/\\])([A-Za-z0-9_]+)(?:-[0-9a-f]+(?:\.exe)?|\.rs)?\)?$", line)
        if header:
            current = header.group(1)
            suites.setdefault(current, {})
            continue
        test = re.match(r"\s*test\s+(\S+)\s+\.\.\.\s+(ok|FAILED|ignored)\s*$", line)
        if current and test:
            name, status = test.groups()
            if name in suites[current]:
                raise RuntimeError(f"duplicate test identity in output: {current}::{name}")
            suites[current][name] = status
    return suites


def _parse_python_test_log(path: pathlib.Path) -> dict[str, str]:
    tests: dict[str, str] = {}
    pattern = re.compile(r"^\s*\S+(?:\s+\(([^)]+)\))?\s+\.\.\.\s+(ok|FAIL|skipped)(?:\s+.*)?$")
    for line in path.read_text(encoding="utf-8-sig").splitlines():
        match = pattern.match(line)
        if match:
            identity = match.group(1) or line.split()[0]
            if identity in tests:
                raise RuntimeError(f"duplicate Python test identity: {identity}")
            tests[identity] = "FAILED" if match.group(2) == "FAIL" else ("ignored" if match.group(2) == "skipped" else "ok")
    return tests


def capture(out: pathlib.Path, reviewed_manifest: pathlib.Path, isolation_path: pathlib.Path) -> dict:
    """Run build, regression suites and adaptive studies in one evidence session."""
    repo = pathlib.Path(__file__).resolve().parents[2]
    out = out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    reviewed = json.loads(reviewed_manifest.read_text(encoding="utf-8-sig"))
    isolation = json.loads(isolation_path.read_text(encoding="utf-8-sig"))
    required_manifest_fields = {"role", "revision", "tree", "clean", "build_command", "platform", "executable", "version", "sha256"}
    if not isinstance(reviewed, dict) or not required_manifest_fields.issubset(reviewed):
        raise RuntimeError("reviewed role manifest is missing required provenance fields")
    if not isinstance(reviewed.get("role"), str) or reviewed.get("clean") is not True:
        raise RuntimeError("reviewed manifest must identify a clean Rust role")
    if str(reviewed.get("revision", "")).lower() != REVIEWED_BASELINE:
        raise RuntimeError("reviewed manifest revision does not match the frozen baseline")
    reviewed_binary = pathlib.Path(str(reviewed["executable"]))
    if not reviewed_binary.is_file() or _sha(reviewed_binary).lower() != str(reviewed["sha256"]).lower():
        raise RuntimeError("reviewed executable is missing or differs from its manifest SHA-256")
    run_id = isolation.get("run_id")
    if not isinstance(run_id, str) or not run_id.strip():
        raise RuntimeError("isolation receipt must provide the run_id before capture")
    probe = isolation.get("route_probe")
    if (
        isolation.get("schema_version") != 1
        or isolation.get("mechanism") not in {"isolated-vm", "network-disabled-container"}
        or isolation.get("external_interfaces") != []
        or isolation.get("loopback_fixture_only") is not True
        or not isinstance(probe, dict)
        or probe.get("context") != "evaluated_process"
        or probe.get("outcome") not in {"blocked", "refused"}
        or isolation.get("request_limit") != 12
        or isolation.get("tool_call_limit") != 24
        or isolation.get("dispatched_after_limit") is not False
        or isolation.get("successful_nonloopback_connections") != 0
        or isolation.get("descendants_stopped_on_timeout") is not True
    ):
        raise RuntimeError("isolation receipt does not satisfy the release isolation contract")
    dirty = subprocess.run(["git", "status", "--porcelain"], cwd=repo, text=True, capture_output=True, check=True).stdout
    if dirty.strip():
        raise RuntimeError("candidate source tree is not clean")
    env = dict(os.environ)
    target = out / "cargo-target"
    env["CARGO_TARGET_DIR"] = str(target)
    build_cmd = ["cargo", "build", "--locked", "--all-features", "--config", "profile.dev.package.rust-lightweight-agent.debug=1"]
    build = _run(build_cmd, repo, env, out / "build.log")
    binary = target / "debug" / ("rust-lightweight-agent.exe" if os.name == "nt" else "rust-lightweight-agent")
    if build["exit_code"] or not binary.is_file():
        raise RuntimeError("candidate build failed or executable missing")
    binary_hash = _sha(binary)
    tests_cmd = ["cargo", "test", "--config", "profile.test.package.rust-lightweight-agent.debug=1", "--locked", "--all-features", *sum((["--test", suite] for suite in SUITES), []), "--no-fail-fast", "--", "--test-threads=4"]
    tests = _run(tests_cmd, repo, env, out / "tests.log")
    pytests = _run([sys.executable, "-B", "-m", "unittest", "discover", "-s", "benchmarks/parity", "-v"], repo, env, out / "python-tests.log")
    if tests["exit_code"] or pytests["exit_code"]:
        raise RuntimeError("regression suite failed")
    studies = {}
    study_runs = {}
    for mode in ("parallel", "sequential"):
        study_path = out / f"{mode}.json"
        run = _run([sys.executable, "-B", "benchmarks/adaptive/run.py", "--business", "--study", "--k", "2", "--mode", mode, "--seed", "713", "--output", str(study_path), "--binary", str(binary)], repo, env, out / f"{mode}.log")
        if run["exit_code"] or not study_path.is_file():
            raise RuntimeError(f"{mode} study failed")
        studies[mode] = study_path.name
        study_runs[mode] = run
    if _sha(binary) != binary_hash:
        raise RuntimeError("candidate executable changed during proof capture")
    inventory = freeze_reviewed_inventory(repo, out, env)
    actual_suites = _parse_rust_test_log(out / "tests.log")
    for suite, expected_names in inventory["rust"].items():
        actual_names = actual_suites.get(suite, {})
        missing = set(expected_names) - set(actual_names)
        if missing:
            raise RuntimeError(f"candidate omitted reviewed identities in {suite}: {sorted(missing)}")
    inventory["candidate_rust"] = actual_suites
    actual_python = _parse_python_test_log(out / "python-tests.log")
    # unittest output sometimes omits module-qualified IDs. In that format the
    # method name still supplies a stable suffix for matching the frozen IDs.
    python_names = set(actual_python)
    missing_python = [name for name in inventory["python"] if name not in python_names and name.rsplit(".", 1)[-1] not in {n.rsplit(".", 1)[-1] for n in python_names}]
    if missing_python:
        raise RuntimeError(f"candidate omitted reviewed Python identities: {missing_python}")
    inventory["candidate_python"] = actual_python
    (out / "inventory.json").write_text(json.dumps(inventory, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    # Keep the original review manifest and exact command evidence with the bundle.
    (out / "reviewed.json").write_text(json.dumps(reviewed, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    (out / "isolation.json").write_text(json.dumps(isolation, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    worker_receipts = []
    worker_source = os.environ.get("RLA_WORKER_RECEIPT")
    if worker_source:
        source = pathlib.Path(worker_source).resolve()
        if not source.is_file():
            raise RuntimeError("RLA_WORKER_RECEIPT does not point to a file")
        destination = out / "worker-receipt.json"
        destination.write_bytes(source.read_bytes())
        worker_receipts.append(destination.name)
    revision = subprocess.run(["git", "rev-parse", "HEAD"], cwd=repo, text=True, capture_output=True, check=True).stdout.strip()
    tree = subprocess.run(["git", "rev-parse", "HEAD^{tree}"], cwd=repo, text=True, capture_output=True, check=True).stdout.strip()
    version = subprocess.run([str(binary), "--version"], cwd=repo, env=env, text=True, capture_output=True)
    if version.returncode:
        raise RuntimeError("candidate executable version command failed")
    (out / "build.json").write_text(json.dumps({"Hash": binary_hash.upper(), "Path": str(binary)}, indent=2) + "\n", encoding="utf-8")
    candidate_manifest = {"role": "candidate", "revision": revision, "tree": tree, "clean": True, "build_command": build_cmd, "platform": platform.platform(), "executable": str(binary), "version": version.stdout.strip(), "sha256": binary_hash}
    (out / "candidate.json").write_text(json.dumps(candidate_manifest, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    excluded = {"cargo-target", "reviewed-target", "reviewed-source"}
    files = {p.relative_to(out).as_posix(): _sha(p) for p in out.rglob("*") if p.is_file() and p.name != "proof.json" and p.relative_to(out).parts[0] not in excluded}
    inputs = ("Cargo.lock", "benchmarks/parity/cases.json", "benchmarks/parity/proof.py", "benchmarks/parity/run.py", "benchmarks/parity/score.py", "benchmarks/adaptive/run.py", *(f"tests/{suite}.rs" for suite in SUITES))
    input_hashes = {rel: _sha(repo / rel) for rel in inputs if (repo / rel).is_file()}
    test_executables = {}
    for suite in SUITES:
        candidates = sorted((target / "debug" / "deps").glob(f"{suite}-*"))
        candidates = [p for p in candidates if p.is_file() and (p.suffix.lower() == ".exe" or os.access(p, os.X_OK))]
        if len(candidates) != 1:
            raise RuntimeError(f"expected one test executable for {suite}, found {len(candidates)}")
        test_executables[suite] = {"path": candidates[0].relative_to(out).as_posix(), "sha256": _sha(candidates[0])}
    manifest = {"schema_version": 1, "run_id": run_id, "candidate_sha256": binary_hash, "source_revision": revision, "tree": tree, "clean": True, "build_command": build_cmd, "compiler": {"rustc": subprocess.run(["rustc", "--version"], cwd=repo, text=True, capture_output=True, check=True).stdout.strip(), "cargo": subprocess.run(["cargo", "--version"], cwd=repo, text=True, capture_output=True, check=True).stdout.strip()}, "platform": platform.platform(), "executable": str(binary), "version": version.stdout.strip(), "input_hashes": input_hashes, "test_executables": test_executables, "files": files, "suites": actual_suites, "python_tests": actual_python, "test_inventory": inventory, "worker_receipts": worker_receipts, "studies": studies, "study_runs": study_runs, "reviewed": reviewed, "stages": {"build": build, "tests": tests, "python": pytests}}
    seal_bundle(out, manifest)
    return verify_bundle(out, {"run_id": run_id, "candidate_sha256": binary_hash, "required_suites": list(SUITES), "required_test_names": list(REQUIRED_NEW_TESTS), "require_worker_receipt": True, "require_role_manifest": True})


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="command", required=True)
    verify = sub.add_parser("verify")
    verify.add_argument("--proof", required=True)
    cap = sub.add_parser("capture")
    cap.add_argument("--out", required=True)
    cap.add_argument("--reviewed", required=True)
    cap.add_argument("--isolation", required=True)
    args = parser.parse_args(argv)
    if args.command == "verify":
        result = verify_bundle(
            pathlib.Path(args.proof),
            {"required_suites": list(SUITES), "required_test_names": list(REQUIRED_NEW_TESTS), "require_worker_receipt": True, "require_role_manifest": True},
        )
        print(json.dumps(result, indent=2))
        return {"PASS": 0, "FAIL": 1, "INCOMPLETE": 2}[result["status"]]
    if args.command == "capture":
        try:
            result = capture(pathlib.Path(args.out), pathlib.Path(args.reviewed), pathlib.Path(args.isolation))
        except (OSError, RuntimeError, subprocess.CalledProcessError, json.JSONDecodeError) as exc:
            print(json.dumps({"status": "INCOMPLETE", "reason": str(exc)}, indent=2), file=sys.stderr)
            return 2
        print(json.dumps(result, indent=2))
        return {"PASS": 0, "FAIL": 1, "INCOMPLETE": 2}[result["status"]]
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
