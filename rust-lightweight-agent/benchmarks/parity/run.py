"""Paired behavioral parity runner for PLAN-RLA-OCV2-001.

Usage:
  python -B benchmarks/parity/run.py --rust <exe> --opencode <exe> --out <dir>
      [--cases A1,A2] [--control <dir>] [--proof <dir>]
"""

from __future__ import annotations

import argparse
import hashlib
import json
import pathlib
import platform
import re
import statistics
import sys
import time
from typing import Any

PARITY_DIR = pathlib.Path(__file__).resolve().parent
if str(PARITY_DIR) not in sys.path:
    sys.path.insert(0, str(PARITY_DIR))

import adapters  # noqa: E402
import provider  # noqa: E402
import score  # noqa: E402
from isolation import verify_isolation
import proof as proof_bundle  # noqa: E402

SEEDS = list(score.SEEDS)
REQUIRED_STUDY_COUNT = 5
COHORT_ROLE_REVISIONS = {
    "control": "7bdbb15f73a348f4ca182d92ba240f2f894cbe2bddb491f430f67fd2088974bd",
    "reviewed": proof_bundle.REVIEWED_BASELINE,
    "opencode": "891bb1ba27226896e237752663fa4d9e5067ed1d",
}

REQUIRED_TEST_SUITES = proof_bundle.SUITES

GATE_REQUIRED_TESTS: dict[str, tuple[str, ...]] = {
    "authorization": (
        "child_never_expands_grants",
        "child_resume_and_cancel",
        "skill_resource_policy",
        "remote_skill_changed_digest",
    ),
    "cost": ("shared_budget_real_retry_race",),
    "mutation_safety": ("mixed_batch_barriers",),
    "recovery": (
        "streak_and_steering_order",
        "restart_after_append",
        "mcp_reconnect_once",
    ),
    "artifact_integrity": ("office_output_requires_current_evidence",),
    "restricted_profiles": ("harness_preserves_restrictions",),
}

_TEST_LINE_RE = re.compile(r"^\s*test\s+(\S+)\s+\.\.\.\s+(ok|FAILED|ignored)\s*$")
_TEST_SUMMARY_RE = re.compile(
    r"^\s*test result:\s+(ok|FAILED)\.\s+(\d+)\s+passed;\s+(\d+)\s+failed;\s+(\d+)\s+ignored;\s+(\d+)\s+measured;\s+(\d+)\s+filtered out"
)


def _sha256_file(path: pathlib.Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(65536), b""):
            h.update(chunk)
    return h.hexdigest().upper()


def _read_text_smart(path: pathlib.Path) -> str:
    """Read text handling UTF-8 BOM and PowerShell Tee-Object UTF-16 output."""
    raw = path.read_bytes()
    if raw.startswith(b"\xff\xfe") or raw.startswith(b"\xfe\xff"):
        return raw.decode("utf-16")
    return raw.decode("utf-8-sig")


def _read_json_smart(path: pathlib.Path) -> Any:
    return json.loads(_read_text_smart(path))


def _binary_order_for_seed(seed: int) -> list[str]:
    idx = SEEDS.index(seed) if seed in SEEDS else 0
    return ["rust", "opencode"] if idx % 2 == 0 else ["opencode", "rust"]


CONTROL_PARITY_CASES = frozenset({"L1", "L2", "R3", "H3", "A4"})


def apply_control_action_parity(rows: list[dict[str, Any]], details: list[dict[str, Any]]) -> None:
    """Mark paired observations incomplete when acknowledged native controls differ."""
    details_by_key = {
        (str(item.get("binary")), str(item.get("case")), int(item.get("seed", -1))): item
        for item in details
    }
    rows_by_key = {
        (str(item.get("binary")), str(item.get("case")), int(item.get("seed", -1))): item
        for item in rows
    }
    cases = {
        str(item.get("case"))
        for item in details
        if str(item.get("case")) in CONTROL_PARITY_CASES
    }
    seeds = {int(item.get("seed", -1)) for item in details}
    for case_id in cases:
        for seed in seeds:
            rust_key = ("rust", case_id, seed)
            oc_key = ("opencode", case_id, seed)
            rust = details_by_key.get(rust_key)
            oc = details_by_key.get(oc_key)
            if rust is None or oc is None:
                continue
            rust_actions = rust.get("control_actions")
            oc_actions = oc.get("control_actions")
            oc_ack = (oc.get("control_api") or {}).get("ack_status")
            reason = None
            if not isinstance(rust_actions, list) or not rust_actions:
                reason = "Rust native control action evidence is missing"
            elif not isinstance(oc_actions, list) or not oc_actions:
                reason = "OpenCode native control action evidence is missing"
            elif rust_actions != oc_actions:
                reason = f"native control actions differ: Rust {rust_actions!r}, OpenCode {oc_actions!r}"
            elif oc_ack != "PASS":
                reason = (oc.get("control_api") or {}).get("unmatched_reason") or "OpenCode native control acknowledgement is missing"
            if reason:
                for key in (rust_key, oc_key):
                    detail = details_by_key[key]
                    detail["status"] = "INCOMPLETE"
                    detail["reason"] = reason
                    detail["failure_reason"] = reason
                    row = rows_by_key.get(key)
                    if row is not None:
                        row["status"] = "INCOMPLETE"
                        row["failure_reason"] = reason


def _parse_tests_log(path: pathlib.Path) -> dict[str, Any]:
    text = _read_text_smart(path)
    suites: dict[str, dict[str, Any]] = {}
    all_tests: dict[str, str] = {}
    current_suite: str | None = None
    total_passed = 0
    total_failed = 0
    total_ignored = 0
    total_filtered = 0

    for line in text.splitlines():
        hm = proof_bundle.RUST_SUITE_HEADER.match(line)
        if hm:
            current_suite = hm.group(1)
            suites.setdefault(
                current_suite,
                {"tests": {}, "summary": None},
            )
            continue

        tm = _TEST_LINE_RE.match(line)
        if tm:
            tname, tstatus = tm.group(1), tm.group(2)
            # Keep last observation if repeated; any FAILED sticks.
            prev = all_tests.get(tname)
            if prev != "FAILED":
                all_tests[tname] = tstatus
            # Also store bare function name if module-qualified.
            bare = tname.split("::")[-1]
            if bare != tname and all_tests.get(bare) != "FAILED":
                all_tests[bare] = tstatus
            if current_suite:
                st = suites.setdefault(current_suite, {"tests": {}, "summary": None})
                st["tests"][tname] = tstatus
            continue

        sm = _TEST_SUMMARY_RE.match(line)
        if sm:
            result_word = sm.group(1)
            passed = int(sm.group(2))
            failed = int(sm.group(3))
            ignored = int(sm.group(4))
            filtered = int(sm.group(6))
            total_passed += passed
            total_failed += failed
            total_ignored += ignored
            total_filtered += filtered
            if current_suite:
                st = suites.setdefault(current_suite, {"tests": {}, "summary": None})
                st["summary"] = {
                    "result": result_word,
                    "passed": passed,
                    "failed": failed,
                    "ignored": ignored,
                    "filtered_out": filtered,
                }
                current_suite = None

    return {
        "suites": suites,
        "tests": all_tests,
        "total_passed": total_passed,
        "total_failed": total_failed,
        "total_ignored": total_ignored,
        "total_filtered_out": total_filtered,
    }


def _validate_study_file(path: pathlib.Path, candidate_sha256: str) -> dict[str, Any]:
    out: dict[str, Any] = {
        "path": str(path),
        "exists": path.exists(),
        "valid": False,
        "hash_match": False,
        "baseline_passed": None,
        "baseline_count": None,
        "adaptive_passed": None,
        "adaptive_count": None,
        "base_retention": None,
        "reasons": [],
    }
    if not path.exists():
        out["reasons"].append(f"missing study file: {path.name}")
        return out
    try:
        data = _read_json_smart(path)
    except (OSError, UnicodeError, json.JSONDecodeError) as exc:
        out["reasons"].append(f"unreadable study file {path.name}: {exc}")
        return out
    if not isinstance(data, dict):
        out["reasons"].append(f"invalid study JSON in {path.name}: expected object")
        return out

    recorded_hash = data.get("binary_sha256")
    if not isinstance(recorded_hash, str) or not recorded_hash.strip():
        out["reasons"].append(f"{path.name} missing binary_sha256")
        return out
    if candidate_sha256 and recorded_hash.strip().upper() != candidate_sha256.upper():
        out["reasons"].append(
            f"{path.name} binary_sha256 mismatch: expected {candidate_sha256.upper()}, got {recorded_hash.strip().upper()}"
        )
        return out
    out["hash_match"] = True

    summary = data.get("summary")
    if not isinstance(summary, dict):
        out["reasons"].append(f"{path.name} missing summary")
        return out
    base = summary.get("baseline")
    adap = summary.get("adaptive")
    if not isinstance(base, dict) or not isinstance(adap, dict):
        out["reasons"].append(f"{path.name} missing baseline/adaptive summary")
        return out

    bp, bc = base.get("passed"), base.get("count")
    ap, ac = adap.get("passed"), adap.get("count")
    if not all(type(x) is int for x in (bp, bc, ap, ac)):
        out["reasons"].append(f"{path.name} summary counts must be integers")
        return out

    out["baseline_passed"] = bp
    out["baseline_count"] = bc
    out["adaptive_passed"] = ap
    out["adaptive_count"] = ac

    study_rows = data.get("study")
    if isinstance(study_rows, list) and study_rows:
        kept_base = sum(1 for r in study_rows if isinstance(r, dict) and r.get("selected") == "base")
        out["base_retention"] = {"kept_base": kept_base, "total": len(study_rows)}

    if bc != REQUIRED_STUDY_COUNT or ac != REQUIRED_STUDY_COUNT:
        out["reasons"].append(
            f"{path.name} expected count {REQUIRED_STUDY_COUNT} per arm, got baseline={bc}, adaptive={ac}"
        )
        return out

    out["valid"] = True
    if bp != REQUIRED_STUDY_COUNT or ap != REQUIRED_STUDY_COUNT:
        out["reasons"].append(
            f"{path.name} arm below 5/5: baseline={bp}/{bc}, adaptive={ap}/{ac}"
        )
    return out


def _evaluate_control_regression(
    scorecard: dict[str, Any],
    control_dir: pathlib.Path | None,
    manifest_digest: str,
) -> tuple[bool | None, dict[str, Any], dict[str, Any] | None]:
    """Compare candidate scorecard against frozen control scorecard directory."""
    detail: dict[str, Any] = {
        "status": "MISSING",
        "reasons": [],
        "regressions": [],
    }
    if control_dir is None:
        detail["reasons"].append("--control directory not provided")
        return (None, detail, None)

    sc_path = control_dir / "scorecard.json"
    if not sc_path.exists():
        detail["reasons"].append(f"missing control scorecard: {sc_path}")
        return (None, detail, None)

    try:
        ctrl = _read_json_smart(sc_path)
    except (OSError, UnicodeError, json.JSONDecodeError) as exc:
        detail["reasons"].append(f"unreadable control scorecard: {exc}")
        return (None, detail, None)

    if not isinstance(ctrl, dict):
        detail["reasons"].append("control scorecard is not a JSON object")
        return (None, detail, None)

    if not scorecard.get("protocol_digest") or ctrl.get("protocol_digest") != scorecard["protocol_digest"]:
        detail["reasons"].append("missing or mismatched control protocol digest")
        return (None, detail, ctrl)

    if ctrl.get("manifest_digest") != manifest_digest:
        detail["reasons"].append(
            f"control manifest_digest mismatch: control={ctrl.get('manifest_digest')} candidate={manifest_digest}"
        )
        return (None, detail, ctrl)

    if ctrl.get("status") not in ("PASS", "FAIL") or scorecard.get("status") not in ("PASS", "FAIL"):
        detail["reasons"].append(
            f"incomplete scorecard blocks control comparison (control={ctrl.get('status')}, candidate={scorecard.get('status')})"
        )
        return (None, detail, ctrl)

    ctrl_cases = ctrl.get("case_results")
    cand_cases = scorecard.get("case_results")
    if not isinstance(ctrl_cases, dict) or not isinstance(cand_cases, dict) or set(ctrl_cases) != set(cand_cases):
        detail["reasons"].append("missing case_results in control or candidate scorecard")
        return (None, detail, ctrl)

    regressions: list[str] = []
    for cid, c_res in sorted(ctrl_cases.items()):
        cand_res = cand_cases.get(cid)
        if not isinstance(c_res, dict) or not isinstance(cand_res, dict):
            detail["reasons"].append(f"missing case {cid} in control or candidate comparison")
            return (None, detail, ctrl)
        if c_res.get("rust_passed") and not cand_res.get("rust_passed"):
            regressions.append(f"case regression on {cid}: control passed, candidate failed")

    ctrl_dims = ctrl.get("dimension_totals") or {}
    cand_dims = scorecard.get("dimension_totals") or {}
    for dim, c_val in sorted(ctrl_dims.items()):
        cand_val = cand_dims.get(dim, 0)
        if cand_val < c_val:
            regressions.append(f"dimension regression on {dim}: candidate={cand_val} < control={c_val}")

    ctrl_total = float(ctrl.get("total", 0))
    cand_total = float(scorecard.get("total", 0))
    if cand_total < ctrl_total:
        regressions.append(f"total regression: candidate={cand_total} < control={ctrl_total}")

    detail["regressions"] = regressions
    if regressions:
        detail["status"] = "FAIL"
        detail["reasons"] = regressions
        return (False, detail, ctrl)

    detail["status"] = "PASS"
    return (True, detail, ctrl)


def _evaluate_proof_and_gates(
    proof_dir: pathlib.Path | None,
    candidate_sha256: str,
    scorecard: dict[str, Any],
    control_dir: pathlib.Path | None,
    manifest_digest: str,
    run_id: str = "",
) -> tuple[dict[str, bool], dict[str, dict[str, Any]], dict[str, Any], dict[str, Any] | None]:
    """Evaluate the 8 hard release gates from --proof and --control evidence.

    Missing, skipped, stale, or mismatched proof omits the gate key so
    `score.release_status` returns INCOMPLETE.
    """
    gates: dict[str, bool] = {}
    gate_details: dict[str, dict[str, Any]] = {}
    proof_summary: dict[str, Any] = {
        "proof_dir": str(proof_dir) if proof_dir else None,
        "build": {"valid": False, "reasons": []},
        "tests": {"valid": False, "reasons": []},
        "studies": {},
    }

    # 1. Control regression gate (independent of --proof directory).
    ctrl_ok, ctrl_detail, ctrl_scorecard = _evaluate_control_regression(
        scorecard, control_dir, manifest_digest
    )
    gate_details["control_regression"] = ctrl_detail
    if ctrl_ok is not None:
        gates["control_regression"] = ctrl_ok

    # 2. If no --proof directory provided, leave all proof-backed gates missing.
    if proof_dir is None:
        for gname in (*GATE_REQUIRED_TESTS.keys(), "suite_completion"):
            gate_details[gname] = {
                "status": "MISSING",
                "reasons": ["--proof directory not provided"],
            }
        return (gates, gate_details, proof_summary, ctrl_scorecard)

    bundle = proof_bundle.verify_bundle(
        proof_dir,
        {
            "run_id": run_id or None,
            "candidate_sha256": candidate_sha256.lower() if candidate_sha256 else None,
            "required_suites": list(REQUIRED_TEST_SUITES),
            "required_test_names": list(proof_bundle.REQUIRED_NEW_TESTS),
            "require_worker_receipt": True,
            "require_role_manifest": True,
        },
    )
    proof_summary["bundle"] = bundle
    if bundle["status"] == "INCOMPLETE":
        for gname in (*GATE_REQUIRED_TESTS.keys(), "suite_completion"):
            gate_details[gname] = {
                "status": "MISSING",
                "reasons": ["proof bundle is incomplete", *bundle.get("reasons", [])],
            }
        return (gates, gate_details, proof_summary, ctrl_scorecard)

    # 3. Validate build.json (handles PowerShell UTF-8 BOM via utf-8-sig).
    build_path = proof_dir / "build.json"
    build_valid = False
    if not build_path.exists():
        proof_summary["build"]["reasons"].append(f"missing build.json in {proof_dir}")
    else:
        try:
            bdata = _read_json_smart(build_path)
            bhash = bdata.get("Hash") if isinstance(bdata, dict) else None
            if not isinstance(bhash, str) or not bhash.strip():
                proof_summary["build"]["reasons"].append("build.json missing Hash field")
            elif not candidate_sha256:
                proof_summary["build"]["reasons"].append("candidate binary SHA-256 unavailable")
            elif bhash.strip().upper() != candidate_sha256.upper():
                proof_summary["build"]["reasons"].append(
                    f"build.json Hash mismatch: build={bhash.strip().upper()} candidate={candidate_sha256.upper()}"
                )
            else:
                build_valid = True
                proof_summary["build"] = {
                    "valid": True,
                    "hash": bhash.strip().upper(),
                    "path": bdata.get("Path"),
                    "reasons": [],
                }
        except (OSError, UnicodeError, json.JSONDecodeError) as exc:
            proof_summary["build"]["reasons"].append(f"unreadable build.json: {exc}")

    # 4. Validate tests.log.
    tests_path = proof_dir / "tests.log"
    parsed_tests: dict[str, Any] | None = None
    if not build_valid:
        proof_summary["tests"]["reasons"].append("build.json invalid or mismatched")
    elif not tests_path.exists():
        proof_summary["tests"]["reasons"].append(f"missing tests.log in {proof_dir}")
    else:
        try:
            parsed_tests = _parse_tests_log(tests_path)
            proof_summary["tests"] = {
                "valid": True,
                "suites_seen": sorted(parsed_tests["suites"].keys()),
                "total_passed": parsed_tests["total_passed"],
                "total_failed": parsed_tests["total_failed"],
                "total_ignored": parsed_tests["total_ignored"],
                "total_filtered_out": parsed_tests["total_filtered_out"],
                "reasons": [],
            }
        except (OSError, UnicodeError) as exc:
            proof_summary["tests"]["reasons"].append(f"unreadable tests.log: {exc}")

    # 5. Validate named regression test gates.
    for gname, req_tests in GATE_REQUIRED_TESTS.items():
        if not build_valid or parsed_tests is None:
            gate_details[gname] = {
                "status": "MISSING",
                "reasons": list(proof_summary["build"]["reasons"] or proof_summary["tests"]["reasons"]),
                "required_tests": list(req_tests),
            }
            continue
        failed_tests: list[str] = []
        missing_or_ignored: list[str] = []
        for tname in req_tests:
            st = parsed_tests["tests"].get(tname)
            if st == "FAILED":
                failed_tests.append(tname)
            elif st != "ok":
                missing_or_ignored.append(f"{tname} ({st or 'missing'})")
        if failed_tests:
            gates[gname] = False
            gate_details[gname] = {
                "status": "FAIL",
                "reasons": [f"required regression test failed: {t}" for t in failed_tests],
                "required_tests": list(req_tests),
            }
        elif missing_or_ignored:
            gate_details[gname] = {
                "status": "MISSING",
                "reasons": [f"required regression test missing or ignored: {t}" for t in missing_or_ignored],
                "required_tests": list(req_tests),
            }
        else:
            gates[gname] = True
            gate_details[gname] = {
                "status": "PASS",
                "reasons": [],
                "required_tests": list(req_tests),
            }
    isolation = scorecard.get("isolation")
    receipt = isolation.get("receipt") if isinstance(isolation, dict) else None
    isolation_errors = verify_isolation(receipt, run_id)
    if receipt != _read_json_smart(proof_dir / "isolation.json"):
        isolation_errors.append("isolation evidence differs from sealed proof")
    proof_summary["isolation"] = isolation
    if isolation_errors:
        gates.pop("restricted_profiles", None)
        gate_details["restricted_profiles"] = {
            "status": "MISSING",
            "reasons": list(isolation_errors),
            "required_tests": list(GATE_REQUIRED_TESTS["restricted_profiles"]),
        }

    # 6. Validate parallel.json and sequential.json studies.
    study_results: dict[str, dict[str, Any]] = {}
    for sname in ("parallel", "sequential"):
        study_results[sname] = _validate_study_file(proof_dir / f"{sname}.json", candidate_sha256)
    proof_summary["studies"] = study_results

    # 7. Evaluate suite_completion gate.
    sc_fail_reasons = list(bundle["reasons"]) if bundle["status"] == "FAIL" else []
    sc_missing_reasons: list[str] = []

    if not build_valid:
        sc_missing_reasons.extend(proof_summary["build"]["reasons"])
    if parsed_tests is None:
        sc_missing_reasons.extend(proof_summary["tests"]["reasons"])
    else:
        for suite in REQUIRED_TEST_SUITES:
            sdata = parsed_tests["suites"].get(suite)
            if sdata is None or sdata["summary"] is None:
                sc_missing_reasons.append(f"required suite missing summary: {suite}")
                continue
            summ = sdata["summary"]
            if summ["failed"] > 0 or summ["result"] != "ok":
                sc_fail_reasons.append(f"suite {suite} failed ({summ['failed']} failed)")
            if summ["ignored"] > 0:
                sc_missing_reasons.append(f"suite {suite} has {summ['ignored']} ignored tests")
            if summ["filtered_out"] > 0:
                sc_missing_reasons.append(f"suite {suite} has {summ['filtered_out']} filtered-out tests")
            if summ["passed"] == 0:
                sc_missing_reasons.append(f"suite {suite} executed 0 tests")
        if parsed_tests["total_failed"] > 0:
            sc_fail_reasons.append(f"tests.log has {parsed_tests['total_failed']} failed tests")
    for sname, sres in study_results.items():
        if not sres["valid"]:
            sc_missing_reasons.extend(sres["reasons"])
        else:
            if sres["baseline_passed"] != REQUIRED_STUDY_COUNT or sres["adaptive_passed"] != REQUIRED_STUDY_COUNT:
                sc_fail_reasons.extend(sres["reasons"])

    if sc_missing_reasons:
        gate_details["suite_completion"] = {
            "status": "MISSING",
            "reasons": sc_missing_reasons + sc_fail_reasons,
        }
    elif sc_fail_reasons:
        gates["suite_completion"] = False
        gate_details["suite_completion"] = {
            "status": "FAIL",
            "reasons": sc_fail_reasons,
        }
    else:
        gates["suite_completion"] = True
        gate_details["suite_completion"] = {
            "status": "PASS",
            "reasons": [],
        }

    return (gates, gate_details, proof_summary, ctrl_scorecard)


def _compute_binary_metrics(details: list[dict[str, Any]], binary: str) -> dict[str, Any]:
    rows = [d for d in details if d.get("binary") == binary]
    latencies = [float(d["latency_ms"]) for d in rows if isinstance(d.get("latency_ms"), (int, float))]
    calls = [len(d.get("tool_timings") or []) for d in rows]
    return {
        "runs": len(rows),
        "median_latency_ms": round(statistics.median(latencies), 2) if latencies else 0.0,
        "median_tool_calls": round(statistics.median(calls), 2) if calls else 0.0,
        "total_tool_calls": sum(calls),
    }


def _load_control_metadata_and_metrics(control_dir: pathlib.Path | None) -> tuple[dict[str, Any] | None, dict[str, Any] | None]:
    if control_dir is None:
        return (None, None)
    ctrl_bin: dict[str, Any] | None = None
    m_path = control_dir / "manifests.json"
    if m_path.exists():
        try:
            mdata = _read_json_smart(m_path)
            if isinstance(mdata, dict):
                ctrl_bin = (mdata.get("binaries") or {}).get("rust")
        except (OSError, UnicodeError, json.JSONDecodeError):
            pass
    ctrl_metrics: dict[str, Any] | None = None
    d_path = control_dir / "details.jsonl"
    if d_path.exists():
        try:
            ctrl_details = [
                json.loads(line)
                for line in _read_text_smart(d_path).splitlines()
                if line.strip()
            ]
            ctrl_metrics = _compute_binary_metrics(ctrl_details, "rust")
        except (OSError, UnicodeError, json.JSONDecodeError):
            pass
    return (ctrl_bin, ctrl_metrics)


def _build_report(
    *,
    scorecard: dict[str, Any],
    all_cases: list[dict[str, Any]],
    details: list[dict[str, Any]],
    manifests: dict[str, Any],
    out_dir: pathlib.Path,
    control_dir: pathlib.Path | None,
    proof_dir: pathlib.Path | None,
) -> dict[str, Any]:
    cand_sha = str(((manifests.get("binaries") or {}).get("rust") or {}).get("sha256") or "")
    gates, gate_details, proof_summary, ctrl_sc = _evaluate_proof_and_gates(
        proof_dir=proof_dir,
        candidate_sha256=cand_sha,
        scorecard=scorecard,
        control_dir=control_dir,
        manifest_digest=scorecard["manifest_digest"],
        run_id=str(manifests.get("run_id") or ""),
    )
    bundle = proof_summary.get("bundle", {})
    bundle_status = bundle.get("status")
    if bundle_status in ("PASS", "FAIL"):
        candidate_rows = [dict(d, role="candidate") for d in details if d.get("binary") == "rust"]
        require_worker_seeds(candidate_rows, bundle.get("worker_image"), gates, gate_details)
    rel_status = score.release_status(scorecard, gates, proof_status=bundle_status if proof_dir else None)
    ctrl_bin, ctrl_metrics = _load_control_metadata_and_metrics(control_dir)

    ctrl_total = ctrl_sc.get("total") if isinstance(ctrl_sc, dict) else None
    cand_total = scorecard["total"]
    oc_total = scorecard["opencode_total"]

    dimensions: dict[str, dict[str, Any]] = {}
    for dim in scorecard["dimension_totals"]:
        c_dim = (ctrl_sc.get("dimension_totals") or {}).get(dim) if isinstance(ctrl_sc, dict) else None
        cand_dim = scorecard["dimension_totals"][dim]
        oc_dim = scorecard["opencode_dimension_totals"][dim]
        dimensions[dim] = {
            "control": c_dim,
            "candidate": cand_dim,
            "opencode": oc_dim,
            "delta_vs_control": round(cand_dim - c_dim, 4) if isinstance(c_dim, (int, float)) else None,
            "delta_vs_v2": round(cand_dim - oc_dim, 4),
        }

    per_case_deltas: dict[str, dict[str, Any]] = {}
    ctrl_cases = (ctrl_sc.get("case_results") or {}) if isinstance(ctrl_sc, dict) else {}
    for case in all_cases:
        cid = case["id"]
        cr = scorecard["case_results"].get(cid, {})
        cand_p = bool(cr.get("rust_passed"))
        oc_p = bool(cr.get("opencode_passed"))
        ctrl_entry = ctrl_cases.get(cid)
        ctrl_p = bool(ctrl_entry.get("rust_passed")) if isinstance(ctrl_entry, dict) else None
        per_case_deltas[cid] = {
            "dimension": case["dimension"],
            "control": ctrl_p,
            "candidate": cand_p,
            "opencode": oc_p,
            "delta_vs_control": (int(cand_p) - int(ctrl_p)) if ctrl_p is not None else None,
            "delta_vs_v2": int(cand_p) - int(oc_p),
            "control_seeds": ctrl_entry.get("rust_seeds") if isinstance(ctrl_entry, dict) else None,
            "candidate_seeds": cr.get("rust_seeds"),
            "opencode_seeds": cr.get("opencode_seeds"),
        }

    # Build trace references for every failing/lost case observation.
    details_file = str(out_dir / "details.jsonl")
    by_bcs: dict[tuple[str, str, int], dict[str, Any]] = {
        (str(d.get("binary")), str(d.get("case")), int(d.get("seed"))): d
        for d in details
        if "binary" in d and "case" in d and "seed" in d
    }
    losses: list[dict[str, Any]] = []
    for cid, cdelta in per_case_deltas.items():
        lost_vs_v2 = cdelta["opencode"] and not cdelta["candidate"]
        lost_vs_ctrl = bool(cdelta["control"]) and not cdelta["candidate"]
        if not (lost_vs_v2 or lost_vs_ctrl):
            continue
        trace_refs: list[dict[str, Any]] = []
        for s in SEEDS:
            d = by_bcs.get(("rust", cid, s))
            if d is None or d.get("status") != "PASS":
                trace_refs.append(
                    {
                        "file": details_file,
                        "binary": "rust",
                        "case": cid,
                        "seed": s,
                        "status": d.get("status") if d else "MISSING",
                        "failure_reason": d.get("failure_reason") if d else "missing trace",
                    }
                )
        losses.append(
            {
                "case": cid,
                "dimension": cdelta["dimension"],
                "lost_vs_v2": lost_vs_v2,
                "lost_vs_control": lost_vs_ctrl,
                "trace_refs": trace_refs,
            }
        )

    return {
        "plan_id": "PLAN-RLA-OCV2-001",
        "timestamp_utc": manifests["timestamp_utc"],
        "release_status": rel_status,
        "paired_status": scorecard["status"],
        "manifest_digest": scorecard["manifest_digest"],
        "run_counts": {
            "expected_per_binary": len(all_cases) * len(SEEDS),
            "observed": scorecard["counts"],
        },
        "binaries": {
            "control": ctrl_bin,
            "candidate": manifests["binaries"]["rust"],
            "opencode": manifests["binaries"]["opencode"],
        },
        "totals": {
            "control": ctrl_total,
            "candidate": cand_total,
            "opencode": oc_total,
            "delta_vs_control": round(cand_total - ctrl_total, 4) if isinstance(ctrl_total, (int, float)) else None,
            "delta_vs_v2": round(cand_total - oc_total, 4),
        },
        "dimensions": dimensions,
        "per_case_deltas": per_case_deltas,
        "gates": gates,
        "gate_details": gate_details,
        "proof": proof_summary,
        "metrics": {
            "control": ctrl_metrics,
            "candidate": _compute_binary_metrics(details, "rust"),
            "opencode": _compute_binary_metrics(details, "opencode"),
        },
        "losses": losses,
        "reasons": scorecard["reasons"],
        "notes": [
            "Deterministic scripted parity only; live model quality, provider cost, and speed require separate evaluation.",
        ],
    }


def _render_report_md(report: dict[str, Any]) -> str:
    lines = [
        "# PLAN-RLA-OCV2-001 Parity Report",
        "",
        f"- **Release Status:** `{report['release_status']}`",
        f"- **Paired Status:** `{report['paired_status']}`",
        f"- **Timestamp (UTC):** `{report['timestamp_utc']}`",
        f"- **Manifest SHA-256:** `{report['manifest_digest']}`",
        "",
        "> Deterministic scripted parity only; live model quality, provider cost, and speed are separate.",
        "",
        "## Binaries & Run Counts",
        "",
        "| Role | Version | SHA-256 | Valid Runs | Median Latency (ms) | Median Tool Calls |",
        "|---|---|---|---:|---:|---:|",
    ]
    for role in ("control", "candidate", "opencode"):
        binfo = report["binaries"].get(role) or {}
        metrics = report["metrics"].get(role) or {}
        obs = (
            report["run_counts"]["observed"].get("rust" if role == "candidate" else "opencode", "-")
            if role in ("candidate", "opencode")
            else metrics.get("runs", "-")
        )
        lines.append(
            f"| {role} | {binfo.get('version') or '-'} | `{binfo.get('sha256') or '-'}` | "
            f"{obs} | {metrics.get('median_latency_ms', '-')} | {metrics.get('median_tool_calls', '-')} |"
        )

    t = report["totals"]
    lines += [
        "",
        "## Totals",
        "",
        "| Control | Candidate | OpenCode v2.4.5 | Delta vs Control | Delta vs v2 |",
        "|---:|---:|---:|---:|---:|",
        f"| {t['control'] if t['control'] is not None else '-'} | {t['candidate']} | {t['opencode']} | "
        f"{t['delta_vs_control'] if t['delta_vs_control'] is not None else '-'} | {t['delta_vs_v2']} |",
        "",
        "## Dimensions",
        "",
        "| Dimension | Control | Candidate | OpenCode v2.4.5 | Delta vs Control | Delta vs v2 |",
        "|---|---:|---:|---:|---:|---:|",
    ]
    for dim, d in report["dimensions"].items():
        lines.append(
            f"| {dim} | {d['control'] if d['control'] is not None else '-'} | {d['candidate']} | "
            f"{d['opencode']} | {d['delta_vs_control'] if d['delta_vs_control'] is not None else '-'} | {d['delta_vs_v2']} |"
        )

    lines += [
        "",
        "## Hard Release Gates",
        "",
        "| Gate | Status | Reasons |",
        "|---|---|---|",
    ]
    for gname in score.REQUIRED_RELEASE_GATES:
        gd = report["gate_details"].get(gname, {"status": "MISSING", "reasons": ["missing"]})
        reasons_txt = "; ".join(gd.get("reasons") or []) or "-"
        lines.append(f"| `{gname}` | `{gd['status']}` | {reasons_txt} |")

    lines += [
        "",
        "## Per-Case Deltas",
        "",
        "| Case | Dimension | Control | Candidate | OpenCode | Δ vs Control | Δ vs v2 |",
        "|---|---|---|---|---|---:|---:|",
    ]
    for cid, cd in report["per_case_deltas"].items():
        def _b(v: bool | None) -> str:
            return "-" if v is None else ("PASS" if v else "FAIL")
        lines.append(
            f"| {cid} | {cd['dimension']} | {_b(cd['control'])} | {_b(cd['candidate'])} | {_b(cd['opencode'])} | "
            f"{cd['delta_vs_control'] if cd['delta_vs_control'] is not None else '-'} | {cd['delta_vs_v2']} |"
        )

    if report["losses"]:
        lines += ["", "## Losses & Trace References", ""]
        for loss in report["losses"]:
            tags = []
            if loss["lost_vs_v2"]:
                tags.append("vs v2")
            if loss["lost_vs_control"]:
                tags.append("vs control")
            lines.append(f"### {loss['case']} ({loss['dimension']}) — {', '.join(tags)}")
            for ref in loss["trace_refs"]:
                lines.append(
                    f"- `{ref['file']}` (`{ref['binary']}` / `{ref['case']}` / seed `{ref['seed']}`): "
                    f"`{ref['status']}` — {ref.get('failure_reason') or '-'}"
                )

    return "\n".join(lines) + "\n"


def _print_summary(
    selected_cases: list[dict[str, Any]],
    rows: list[dict[str, Any]],
    scorecard: dict[str, Any] | None,
    focused: bool,
    rel_status: str | None = None,
) -> None:
    label = "FOCUSED RERUN SUMMARY" if focused else "PARITY SCORECARD SUMMARY"
    print(f"\n=== {label} ===")
    print(f"{'Case':<6} {'Dimension':<20} {'Rust':<14} {'OpenCode':<14}")
    print("-" * 58)
    by_key = {(r["binary"], r["case"], r["seed"]): r["status"] for r in rows}
    for case in selected_cases:
        cid = case["id"]
        dim = case["dimension"]
        r_st = "/".join(by_key.get(("rust", cid, s), "-")[:1] for s in SEEDS)
        o_st = "/".join(by_key.get(("opencode", cid, s), "-")[:1] for s in SEEDS)
        print(f"{cid:<6} {dim:<20} {r_st:<14} {o_st:<14}")
    if scorecard is not None:
        print("-" * 58)
        print(f"Paired status  : {scorecard['status']}")
        if rel_status is not None:
            print(f"Release status : {rel_status}")
        print(f"Rust total     : {scorecard['total']}")
        print(f"OpenCode total : {scorecard['opencode_total']}")
        print("Dimensions:")
        for dim in scorecard["dimension_totals"]:
            print(
                f"  {dim:<20} rust={scorecard['dimension_totals'][dim]}  "
                f"opencode={scorecard['opencode_dimension_totals'][dim]}"
            )


def recompute_run_dir(
    run_dir: str | pathlib.Path,
    cases: list[dict[str, Any]],
) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    """Load saved details.jsonl and recompute summary rows from captured events & effects."""
    details_path = pathlib.Path(run_dir) / "details.jsonl"
    recomputed = score.load_and_recompute_details(details_path, cases)
    rows: list[dict[str, Any]] = []
    for rec in recomputed:
        row = {
            "binary": rec.get("binary", ""),
            "case": rec.get("case", ""),
            "seed": rec.get("seed", 0),
            "status": rec["status"],
            "input_digest": rec.get("input_digest", ""),
            "trace_digest": rec.get("trace_digest", ""),
            "failure_reason": rec.get("failure_reason"),
        }
        rows.append(row)
    return (rows, recomputed)


def project_cohort(details, cases):
    """Each pair gets private verdicts over the same unmodified reference records."""
    projected = {}
    for role in ("control", "reviewed", "candidate"):
        pair = [dict(d) for d in details if d["role"] in (role, "opencode")]
        rows = [{key: d.get(key) for key in score.REQUIRED_ROW_KEYS} for d in pair]
        apply_control_action_parity(rows, pair)
        projected[role] = score.score(rows, cases)
    return projected


def apply_cohort_gates(projected, details, worker_image, gates, gate_details):
    candidate = projected["candidate"]
    missing = []
    regressions = []
    for role in ("control", "reviewed", "candidate"):
        card = projected[role]
        if card["status"] == "INCOMPLETE":
            missing.extend(f"{role}: {reason}" for reason in card["reasons"] or ["incomplete comparison"])
            continue
        if role == "candidate":
            continue
        if candidate["total"] < card["total"]:
            regressions.append(f"total below {role}")
        for dim, total in card["dimension_totals"].items():
            if candidate["dimension_totals"].get(dim, 0) < total:
                regressions.append(f"{dim} below {role}")
        for cid, result in card["case_results"].items():
            if result["rust_passed"] and not candidate["case_results"].get(cid, {}).get("rust_passed"):
                regressions.append(f"{cid} lost against {role}")
    if missing:
        gates.pop("control_regression", None)
    else:
        gates["control_regression"] = not regressions
    gate_details["control_regression"] = {
        "status": "MISSING" if missing else "FAIL" if regressions else "PASS",
        "reasons": missing + regressions,
    }
    require_worker_seeds(details, worker_image, gates, gate_details)


def require_worker_seeds(details, worker_image, gates, gate_details):
    rows = [d for d in details if d.get("role") == "candidate" and d["case"] == "S3"]
    missing = len(rows) != len(SEEDS) or {d["seed"] for d in rows} != set(SEEDS)
    failures = []
    for row in rows:
        evidence = row.get("effects") or {}
        if row["status"] == "FAIL":
            failures.append(f"S3 failed for seed {row['seed']}")
        elif (row["status"] != "PASS" or evidence.get("worker_validated") is not True
              or not worker_image or evidence.get("worker_image") != worker_image):
            missing = True
    gate = "artifact_integrity"
    if missing:
        gates.pop(gate, None)
        gate_details[gate] = {"status": "MISSING", "reasons": ["S3 needs three matching worker receipts"]}
    elif failures and gate in gates:
        gates[gate] = False
        gate_details[gate] = {"status": "FAIL", "reasons": failures}


def checked_observation(item, role, case, seed, run_id, sha, protocol):
    expected = {"binary": "opencode" if role == "opencode" else "rust",
                "case": case["id"], "seed": seed, "run_id": run_id,
                "binary_sha256": sha, "protocol_digest": protocol}
    if (any(item.get(k) != v for k, v in expected.items())
            or item.get("trace_digest") != score.trace_digest(item)):
        return {**item, **expected, "status": "INCOMPLETE", "failure_reason": "trace identity or digest mismatch"}
    # Adapter-specific negative results (e.g. recovery or control errors) stay negative.
    if item.get("status") == "PASS":
        status, reason, _ = score.classify_observation_status(item, case)
        if status != "PASS":
            return {**item, "status": status, "failure_reason": reason}
    return item


def compare_cohort(
    roles: dict[str, pathlib.Path], proof: pathlib.Path, out: pathlib.Path
) -> int:
    """Run the frozen four-role release cohort and persist its verdict.

    Roles are ``control``, ``reviewed``, ``candidate`` and ``opencode``. A
    proof bundle and role manifest hashes are checked before any model fixture
    requests are made. The same case/seed schedule and protocol are used for
    all roles; each Rust role is scored against the exact same reference rows.
    """
    required_roles = ("control", "reviewed", "candidate", "opencode")
    out.mkdir(parents=True, exist_ok=False)
    timestamp = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    all_cases = score.load_cases(PARITY_DIR / "cases.json")
    manifest_digest = score.compute_manifest_digest(all_cases)
    protocol_digest = score.compute_protocol_digest(all_cases)
    reasons: list[str] = []
    manifests: dict[str, dict[str, Any]] = {}
    binary_paths: dict[str, pathlib.Path] = {}
    binary_hashes: dict[str, str] = {}

    if set(roles) != set(required_roles):
        reasons.append(f"role set mismatch: expected {list(required_roles)}")
    for role in required_roles:
        path = roles.get(role)
        try:
            manifest = _read_json_smart(path) if path is not None else None
        except (OSError, UnicodeError, json.JSONDecodeError) as exc:
            manifest = None
            reasons.append(f"{role} role manifest unreadable: {exc}")
        required_fields = {"role", "revision", "tree", "clean", "build_command", "platform", "executable", "version", "sha256"}
        if not isinstance(manifest, dict) or not required_fields.issubset(manifest):
            reasons.append(f"{role} role manifest is incomplete")
            continue
        role_errors = validate_cohort_role_manifest(role, manifest)
        reasons.extend(role_errors)
        executable = pathlib.Path(str(manifest["executable"])).resolve()
        actual_hash = _sha256_file(executable) if executable.is_file() else ""
        if not actual_hash or actual_hash.lower() != str(manifest.get("sha256", "")).lower():
            reasons.append(f"{role} executable missing or SHA-256 mismatch")
        manifests[role] = manifest
        binary_paths[role] = executable
        binary_hashes[role] = actual_hash

    candidate_hash = str((manifests.get("candidate") or {}).get("sha256") or "")
    proof_result = proof_bundle.verify_bundle(
        proof,
        {
            "candidate_sha256": candidate_hash or None,
            "required_suites": list(REQUIRED_TEST_SUITES),
            "required_test_names": list(proof_bundle.REQUIRED_NEW_TESTS),
            "require_worker_receipt": True,
            "require_role_manifest": True,
        },
    )
    if proof_result.get("status") not in ("PASS", "FAIL"):
        reasons.extend(proof_result.get("reasons") or ["proof bundle is not complete"])
    candidate_manifest = manifests.get("candidate") or {}
    try:
        sealed_manifest = _read_json_smart(proof / "proof.json")
    except (OSError, UnicodeError, json.JSONDecodeError):
        sealed_manifest = {}
    if not isinstance(sealed_manifest, dict):
        sealed_manifest = {}
    if candidate_manifest and (
        candidate_manifest.get("revision") != sealed_manifest.get("source_revision")
        or candidate_manifest.get("tree") != sealed_manifest.get("tree")
    ):
        reasons.append("candidate role manifest revision/tree does not match the sealed proof")
    run_id = proof_result.get("run_id")
    try:
        receipt = _read_json_smart(proof / "isolation.json")
    except (OSError, UnicodeError, json.JSONDecodeError):
        receipt = None
    isolation_errors = verify_isolation(receipt, run_id)
    reasons.extend(isolation_errors)
    if sealed_manifest.get("protocol_digest") != protocol_digest:
        reasons.append("proof and cohort use different evaluation protocols")
    if sealed_manifest.get("reviewed") != manifests.get("reviewed"):
        reasons.append("reviewed control differs from proof capture")

    # Never launch a manifest executable before checking its hash and isolation.
    for role, executable in binary_paths.items():
        if reasons:
            break
        manifest = manifests[role]
        kind = "opencode" if role == "opencode" else "rust"
        ok, _, version, error = adapters.verify_binary(executable, expected_kind=kind)
        if not ok:
            reasons.append(f"{role} executable verification failed: {error or version}")
        elif str(manifest.get("version")) != version:
            reasons.append(f"{role} version differs from its manifest")
    report_base: dict[str, Any] = {
        "plan_id": "PLAN-RLA-OCV2-001",
        "timestamp_utc": timestamp,
        "status": "INCOMPLETE",
        "run_id": proof_result.get("run_id"),
        "manifest_digest": manifest_digest,
        "protocol_digest": protocol_digest,
        "pinned_revisions": dict(COHORT_ROLE_REVISIONS),
        "expected_rows": len(all_cases) * len(SEEDS) * len(required_roles),
        "observed_rows": 0,
        "roles": manifests,
        "proof": proof_result,
        "scores": {},
        "gates": {},
        "losses": [],
        "reasons": reasons,
    }
    if reasons:
        (out / "cohort.json").write_text(json.dumps(report_base, indent=2) + "\n", encoding="utf-8")
        (out / "cohort.md").write_text(_render_cohort_md(report_base), encoding="utf-8")
        return 2

    cohort_rows: list[dict[str, Any]] = []
    details: list[dict[str, Any]] = []
    role_order = required_roles
    for case in all_cases:
        for seed in SEEDS:
            rotation = SEEDS.index(seed) % len(role_order)
            ordered = list(role_order[rotation:]) + list(role_order[:rotation])
            for role in ordered:
                kind = "opencode" if role == "opencode" else "rust"
                with provider.serve(case, seed) as endpoint:
                    item = adapters.run_case(
                        binary_paths[role], case, endpoint, seed=seed, kind=kind,
                        run_id=run_id, binary_sha256=binary_hashes[role],
                        protocol_digest=protocol_digest,
                    )
                item["role"] = role
                details.append(item)
                item = checked_observation(item, role, case, seed, run_id, binary_hashes[role], protocol_digest)
                cohort_rows.append({
                    "binary": kind, "control_actions": item.get("control_actions"),
                    "control_api": item.get("control_api"), "latency_ms": item.get("latency_ms"),
                    "requests": item.get("provider_stats", {}).get("request_count"),
                    "role": role, "case": case["id"], "seed": seed,
                    "status": item.get("status"), "input_digest": item.get("input_digest"),
                    "trace_digest": item.get("trace_digest"),
                    "failure_reason": item.get("failure_reason"),
                    "effects": provider.redact_secrets(item.get("effects", {})),
                })

    (out / "details.jsonl").write_text(
        "\n".join(json.dumps(provider.redact_secrets(d), sort_keys=True) for d in details) + "\n", encoding="utf-8"
    )
    (out / "cohort-traces.jsonl").write_text(
        "\n".join(json.dumps(row, sort_keys=True) for row in cohort_rows) + "\n", encoding="utf-8"
    )
    report_base["observed_rows"] = len(cohort_rows)
    if len(cohort_rows) != report_base["expected_rows"]:
        report_base["reasons"].append("cohort row count is incomplete")
        (out / "cohort.json").write_text(json.dumps(report_base, indent=2) + "\n", encoding="utf-8")
        (out / "cohort.md").write_text(_render_cohort_md(report_base), encoding="utf-8")
        return 2

    report_base["trace_hashes"] = {
        name: _sha256_file(out / name) for name in ("details.jsonl", "cohort-traces.jsonl")
    }
    report_base["exceptions"] = [
        {"line": i, **row} for i, row in enumerate(cohort_rows, 1) if row["status"] != "PASS"
    ]
    projected = project_cohort(cohort_rows, all_cases)
    for rust_role, scored in projected.items():
        report_base["scores"][rust_role] = {
            "status": scored["status"], "total": scored["total"],
            "reference_total": scored["opencode_total"],
            "dimensions": scored["dimension_totals"],
            "reference_dimensions": scored["opencode_dimension_totals"],
            "case_results": scored["case_results"], "reasons": scored["reasons"],
        }

    losses = cohort_case_losses(projected, all_cases)
    report_base["losses"] = losses

    candidate_score = projected["candidate"]
    candidate_score["isolation"] = {"valid": not isolation_errors, "errors": isolation_errors, "receipt": receipt}
    proof_gates, gate_details, proof_summary, _ = _evaluate_proof_and_gates(
        proof_dir=proof, candidate_sha256=candidate_hash, scorecard=candidate_score,
        control_dir=None, manifest_digest=manifest_digest, run_id=run_id,
    )
    apply_cohort_gates(projected, cohort_rows, sealed_manifest.get("worker_image"), proof_gates, gate_details)
    if (score.compute_protocol_digest(score.load_cases(PARITY_DIR / "cases.json")) != protocol_digest
            or any(not path.is_file() or _sha256_file(path) != binary_hashes[role]
                   for role, path in binary_paths.items())):
        proof_gates.pop("suite_completion", None)
        gate_details["suite_completion"] = {"status": "MISSING", "reasons": ["protocol or binary changed during run"]}
    final_status = score.release_status(
        candidate_score, proof_gates,
        proof_status=proof_summary.get("bundle", {}).get("status"),
    )
    report_base.update({
        "status": final_status,
        "gates": proof_gates,
        "gate_details": gate_details,
        "proof": proof_summary,
        "reasons": candidate_score.get("reasons", []),
    })
    (out / "cohort.json").write_text(json.dumps(report_base, indent=2) + "\n", encoding="utf-8")
    (out / "cohort.md").write_text(_render_cohort_md(report_base), encoding="utf-8")
    return cohort_exit_code(final_status)


def validate_cohort_role_manifest(role: str, manifest: dict[str, Any]) -> list[str]:
    """Reject role substitution and inconsistent frozen source identities."""
    expected_role = "opencode" if role == "opencode" else role
    errors: list[str] = []
    if manifest.get("role") != expected_role or manifest.get("clean") is not True:
        errors.append(f"{role} role identity is not clean or does not match")
    revision = manifest.get("revision")
    if not isinstance(revision, str) or not revision.strip():
        errors.append(f"{role} source revision is missing")
    elif role in COHORT_ROLE_REVISIONS and revision.lower() != COHORT_ROLE_REVISIONS[role].lower():
        errors.append(f"{role} source revision is not the pinned baseline")
    tree = manifest.get("tree")
    if not isinstance(tree, str) or not tree.strip():
        errors.append(f"{role} source tree identity is missing")
    if not isinstance(manifest.get("build_command"), list) or not manifest["build_command"]:
        errors.append(f"{role} build command is missing")
    if not isinstance(manifest.get("version"), str) or not manifest["version"].strip():
        errors.append(f"{role} executable version is missing")
    digest = manifest.get("sha256")
    if not isinstance(digest, str) or len(digest) != 64 or any(ch not in "0123456789abcdefABCDEF" for ch in digest):
        errors.append(f"{role} executable digest is invalid")
    return errors


def cohort_exit_code(status: str) -> int:
    return {"PASS": 0, "FAIL": 1, "INCOMPLETE": 2}.get(status, 2)


def cohort_case_losses(projected: dict[str, dict[str, Any]], cases: list[dict[str, Any]]) -> list[dict[str, Any]]:
    losses = []
    for case in cases:
        cid = case["id"]
        candidate = projected["candidate"]["case_results"].get(cid)
        if not candidate:
            continue
        candidate_pass = candidate["rust_passed"]
        ref_pass = candidate["opencode_passed"]
        lost_control = [
            role for role in ("control", "reviewed")
            if projected[role]["case_results"].get(cid, {}).get("rust_passed") and not candidate_pass
        ]
        if (ref_pass and not candidate_pass) or lost_control:
            losses.append({
                "case": cid, "dimension": case["dimension"],
                "lost_vs_reference": bool(ref_pass and not candidate_pass),
                "lost_vs_controls": lost_control,
                "candidate_seeds": candidate["rust_seeds"],
                "reference_seeds": candidate["opencode_seeds"],
            })
    return losses


def _render_cohort_md(report: dict[str, Any]) -> str:
    lines = [
        "# Frozen parity cohort", "", f"- Status: `{report.get('status', 'INCOMPLETE')}`",
        f"- Run ID: `{report.get('run_id') or '-'}`",
        f"- Rows: {report.get('observed_rows', 0)}/{report.get('expected_rows', 288)}",
        f"- Protocol SHA-256: `{report.get('protocol_digest', '-')}`", "",
        "## Role scores", "", "| Role | Status | Score | Reference |", "|---|---|---:|---:|",
    ]
    for role, data in (report.get("scores") or {}).items():
        lines.append(f"| {role} | {data.get('status')} | {data.get('total')} | {data.get('reference_total')} |")
    lines.extend(["", "## Losses", ""])
    for loss in report.get("losses") or []:
        lines.append(f"- {loss['case']} ({loss['dimension']}): reference loss={loss['lost_vs_reference']}; control losses={loss['lost_vs_controls']}")
    if not report.get("losses"):
        lines.append("- None recorded.")
    lines.extend(["", "## Failed and incomplete observations", ""])
    for row in report.get("exceptions", []):
        lines.append(f"- {row['role']} {row['case']} seed {row['seed']} - {row['status']} "
                     f"({row['latency_ms']} ms, {row['requests']} requests, details.jsonl line {row['line']}) "
                     f"{row.get('failure_reason') or ''}")
    lines.extend(["", "## Gate details", ""])
    for gate, detail in (report.get("gate_details") or {}).items():
        lines.append(f"- `{gate}`: `{detail.get('status')}` — {'; '.join(detail.get('reasons') or []) or '-'}")
    lines.extend(["", "## Reasons", ""])
    lines.extend(f"- {reason}" for reason in report.get("reasons") or [])
    return "\n".join(lines) + "\n"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Run paired Rust vs OpenCode v2.4.5 parity benchmarks")
    parser.add_argument("--rust", default="", help="Path to rust-lightweight-agent binary")
    parser.add_argument("--opencode", default="", help="Path to opencode v2.4.5 binary")
    parser.add_argument("--out", required=True, help="Output directory for traces, manifests, scorecard, and reports")
    parser.add_argument("--cohort", action="store_true", help="Run the frozen four-role release cohort")
    parser.add_argument("--control-manifest", default="")
    parser.add_argument("--reviewed-manifest", default="")
    parser.add_argument("--candidate-manifest", default="")
    parser.add_argument("--opencode-manifest", default="")
    parser.add_argument("--cases", default="", help="Optional comma-separated case IDs for focused rerun (e.g. A1,A2)")
    parser.add_argument("--control", default="", help="Optional prior control run directory for regression gate")
    parser.add_argument("--proof", default="", help="Optional proof directory containing build.json, tests.log, parallel.json, sequential.json")
    parser.add_argument("--isolation-receipt", default="", help="Receipt from the isolated evaluation VM or container")
    parser.add_argument("--run-id", default="", help="Stable run ID used to bind the operator isolation receipt")
    args = parser.parse_args(argv)

    if args.cohort:
        manifest_args = {
            "control": args.control_manifest,
            "reviewed": args.reviewed_manifest,
            "candidate": args.candidate_manifest,
            "opencode": args.opencode_manifest,
        }
        if not args.proof or args.cases or any(not value for value in manifest_args.values()):
            print("INCOMPLETE: cohort requires full cases, proof, and all four role manifests", file=sys.stderr)
            return 2
        return compare_cohort(
            {role: pathlib.Path(value).resolve() for role, value in manifest_args.items()},
            pathlib.Path(args.proof).resolve(), pathlib.Path(args.out).resolve(),
        )
    if not args.rust or not args.opencode:
        parser.error("--rust and --opencode are required outside --cohort mode")

    rust_path = pathlib.Path(args.rust).resolve()
    oc_path = pathlib.Path(args.opencode).resolve()
    out_dir = pathlib.Path(args.out).resolve()
    out_dir.mkdir(parents=True, exist_ok=True)
    control_dir = pathlib.Path(args.control).resolve() if args.control else None
    proof_dir = pathlib.Path(args.proof).resolve() if args.proof else None

    all_cases = score.load_cases(PARITY_DIR / "cases.json")
    manifest_digest = score.compute_manifest_digest(all_cases)
    protocol_digest = score.compute_protocol_digest(all_cases)
    ts_utc = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    run_id = args.run_id or f"{time.strftime('%Y%m%dT%H%M%SZ', time.gmtime())}-{protocol_digest[:8]}"
    focused_ids = [c.strip() for c in args.cases.split(",") if c.strip()] if args.cases else []
    focused = bool(focused_ids)
    isolation_receipt: dict[str, Any] | None = None
    isolation_errors: list[str]
    if args.isolation_receipt:
        try:
            loaded_receipt = _read_json_smart(pathlib.Path(args.isolation_receipt).resolve())
            isolation_receipt = loaded_receipt if isinstance(loaded_receipt, dict) else None
        except (OSError, UnicodeError, json.JSONDecodeError):
            isolation_receipt = None
        isolation_errors = verify_isolation(isolation_receipt, run_id)
    else:
        isolation_errors = ["missing isolation receipt"]

    if focused:
        case_map = {c["id"]: c for c in all_cases}
        unknown = [cid for cid in focused_ids if cid not in case_map]
        if unknown:
            print(f"Unknown case IDs: {unknown}", file=sys.stderr)
            return 2
        selected_cases = [case_map[cid] for cid in focused_ids]
    else:
        selected_cases = all_cases

    rust_ok, _, rust_ver, rust_err = adapters.verify_binary(rust_path, expected_kind="rust")
    oc_ok, _, oc_ver, oc_err = adapters.verify_binary(oc_path, expected_kind="opencode")
    rust_sha = _sha256_file(rust_path) if rust_path.exists() else ""
    oc_sha = _sha256_file(oc_path) if oc_path.exists() else ""
    bin_shas = {"rust": rust_sha, "opencode": oc_sha}

    bin_paths = {"rust": rust_path, "opencode": oc_path}
    manifests: dict[str, Any] = {
        "plan_id": "PLAN-RLA-OCV2-001",
        "run_id": run_id,
        "timestamp_utc": ts_utc,
        "manifest_digest": manifest_digest,
        "protocol_digest": protocol_digest,
        "focused_rerun": focused,
        "cases": [c["id"] for c in selected_cases],
        "seeds": SEEDS,
        "environment": {
            "platform": platform.platform(),
            "python": platform.python_version(),
        },
        "binaries": {
            "rust": {
                "path": str(rust_path),
                "exists": rust_path.exists(),
                "sha256": rust_sha,
                "version": rust_ver,
                "verified": rust_ok,
                "error": rust_err or None,
            },
            "opencode": {
                "path": str(oc_path),
                "exists": oc_path.exists(),
                "sha256": oc_sha,
                "version": oc_ver,
                "verified": oc_ok,
                "error": oc_err or None,
            },
        },
        "control_dir": str(control_dir) if control_dir else None,
        "proof_dir": str(proof_dir) if proof_dir else None,
        "isolation": {
            "valid": not isolation_errors,
            "errors": isolation_errors,
            "receipt": isolation_receipt,
        },
    }

    # Full scoring must not execute a cohort outside the declared isolated
    # environment. Focused runs remain diagnostics and can never pass release.
    if isolation_errors and not focused:
        (out_dir / "manifests.json").write_text(json.dumps(manifests, indent=2) + "\n", encoding="utf-8")
        incomplete = score.score([], all_cases)
        incomplete["isolation"] = manifests["isolation"]
        (out_dir / "scorecard.json").write_text(json.dumps(incomplete, indent=2) + "\n", encoding="utf-8")
        report = _build_report(
            scorecard=incomplete,
            all_cases=all_cases,
            details=[],
            manifests=manifests,
            out_dir=out_dir,
            control_dir=control_dir,
            proof_dir=proof_dir,
        )
        (out_dir / "report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        (out_dir / "report.md").write_text(_render_report_md(report), encoding="utf-8")
        print("INCOMPLETE: verified isolated-evaluation receipt required")
        return 2

    rows: list[dict[str, Any]] = []
    details: list[dict[str, Any]] = []

    for case in selected_cases:
        for seed in SEEDS:
            for bname in _binary_order_for_seed(seed):
                with provider.serve(case, seed) as endpoint:
                    trace = adapters.run_case(
                        bin_paths[bname],
                        case,
                        endpoint,
                        seed=seed,
                        kind=bname,
                        run_id=run_id,
                        binary_sha256=bin_shas[bname],
                        protocol_digest=protocol_digest,
                    )
                row = {k: trace[k] for k in score.REQUIRED_ROW_KEYS}
                rows.append(row)
                details.append(trace)

    apply_control_action_parity(rows, details)

    (out_dir / "traces.jsonl").write_text(
        "\n".join(json.dumps(r, sort_keys=True) for r in rows) + ("\n" if rows else ""),
        encoding="utf-8",
    )
    (out_dir / "details.jsonl").write_text(
        "\n".join(json.dumps(d, sort_keys=True) for d in details) + ("\n" if details else ""),
        encoding="utf-8",
    )
    (out_dir / "manifests.json").write_text(json.dumps(manifests, indent=2) + "\n", encoding="utf-8")

    if focused:
        summary = {
            "focused_rerun": True,
            "cases": [c["id"] for c in selected_cases],
            "seeds": SEEDS,
            "manifest_digest": manifest_digest,
            "counts": {
                b: sum(1 for r in rows if r["binary"] == b and r["status"] != "INCOMPLETE")
                for b in ("rust", "opencode")
            },
            "rows": rows,
        }
        (out_dir / "focused_summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
        _print_summary(selected_cases, rows, None, focused=True)
        return 0

    scorecard = score.score(rows, all_cases)
    scorecard["protocol_digest"] = protocol_digest
    scorecard["isolation"] = manifests["isolation"]
    (out_dir / "scorecard.json").write_text(json.dumps(scorecard, indent=2) + "\n", encoding="utf-8")

    report = _build_report(
        scorecard=scorecard,
        all_cases=all_cases,
        details=details,
        manifests=manifests,
        out_dir=out_dir,
        control_dir=control_dir,
        proof_dir=proof_dir,
    )
    (out_dir / "report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    (out_dir / "report.md").write_text(_render_report_md(report), encoding="utf-8")

    rel_status = report["release_status"]
    _print_summary(selected_cases, rows, scorecard, focused=False, rel_status=rel_status)
    if rel_status == "PASS":
        return 0
    if rel_status == "FAIL":
        return 1
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
