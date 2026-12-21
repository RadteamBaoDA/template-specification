"""Paired behavioral parity scorer for PLAN-RLA-OCV2-001.

Uses Python standard library only.
"""

from __future__ import annotations

import hashlib
import json
import pathlib
from typing import Any

BINARIES = ("rust", "opencode")
SEEDS = (713, 714, 715)
REQUIRED_RELEASE_GATES = (
    "authorization",
    "cost",
    "mutation_safety",
    "recovery",
    "artifact_integrity",
    "restricted_profiles",
    "control_regression",
    "suite_completion",
)
VALID_STATUSES = frozenset({"PASS", "FAIL", "INCOMPLETE"})
REQUIRED_ROW_KEYS = frozenset(
    {
        "binary",
        "case",
        "seed",
        "status",
        "input_digest",
        "trace_digest",
        "failure_reason",
    }
)


def load_cases(path: str | pathlib.Path) -> list[dict[str, Any]]:
    """Load the frozen case list from cases.json (manifest dict or raw list)."""
    data = json.loads(pathlib.Path(path).read_text(encoding="utf-8"))
    if isinstance(data, list):
        return data
    if isinstance(data, dict) and isinstance(data.get("cases"), list):
        return data["cases"]
    raise ValueError(f"Invalid cases manifest in {path}: expected list or dict with 'cases'")


def compute_manifest_digest(cases: list[dict[str, Any]]) -> str:
    """Return canonical SHA-256 hex digest of the case list."""
    canonical = json.dumps(cases, sort_keys=True, separators=(",", ":"), ensure_ascii=True)
    return hashlib.sha256(canonical.encode("utf-8")).hexdigest()


def _format_number(value: float) -> int | float:
    if isinstance(value, float) and value.is_integer():
        return int(value)
    return value


def _empty_result(
    status: str,
    reasons: list[str],
    digest: str,
    counts: dict[str, int] | None = None,
    dim_names: list[str] | None = None,
) -> dict[str, Any]:
    dims = dim_names or []
    return {
        "status": status,
        "total": 0,
        "opencode_total": 0,
        "dimension_totals": {d: 0 for d in dims},
        "opencode_dimension_totals": {d: 0 for d in dims},
        "per_case_losses": [],
        "case_results": {},
        "reasons": reasons,
        "counts": counts if counts is not None else {b: 0 for b in BINARIES},
        "manifest_digest": digest,
    }


def _validate_cases(cases: list[dict[str, Any]]) -> tuple[dict[str, dict[str, Any]], dict[str, list[dict[str, Any]]], dict[str, float], list[str]]:
    reasons: list[str] = []
    case_map: dict[str, dict[str, Any]] = {}
    dim_cases: dict[str, list[dict[str, Any]]] = {}
    dim_weights: dict[str, float] = {}

    if not isinstance(cases, list) or not cases:
        return case_map, dim_cases, dim_weights, ["cases must be a non-empty list"]

    for idx, case in enumerate(cases):
        if not isinstance(case, dict):
            reasons.append(f"case at index {idx} is not a dict")
            continue
        cid = case.get("id")
        dim = case.get("dimension")
        weight = case.get("weight")
        if not isinstance(cid, str) or not cid:
            reasons.append(f"case at index {idx} missing valid string id")
            continue
        if cid in case_map:
            reasons.append(f"duplicate case id: {cid}")
            continue
        if not isinstance(dim, str) or not dim:
            reasons.append(f"case {cid} missing valid string dimension")
            continue
        if isinstance(weight, bool) or not isinstance(weight, (int, float)) or weight <= 0:
            reasons.append(f"case {cid} has invalid weight: {weight!r}")
            continue
        if dim in dim_weights and dim_weights[dim] != float(weight):
            reasons.append(
                f"inconsistent weight for dimension {dim}: {dim_weights[dim]} vs {weight}"
            )
            continue
        case_map[cid] = case
        dim_cases.setdefault(dim, []).append(case)
        dim_weights[dim] = float(weight)

    if not reasons:
        total_weight = sum(dim_weights.values())
        if abs(total_weight - 100.0) > 1e-9:
            reasons.append(f"dimension weights sum to {total_weight}, expected 100")

    return case_map, dim_cases, dim_weights, reasons


def score(rows: list[dict[str, Any]], cases: list[dict[str, Any]]) -> dict[str, Any]:
    """Score paired rust vs opencode observations against the frozen cases.

    Rules:
    - Each row must contain exactly REQUIRED_ROW_KEYS.
    - Reject duplicates, unknown case IDs, invalid binaries/seeds/statuses,
      missing observations, INCOMPLETE row statuses, and unequal input_digest
      across binaries for the same (case, seed).
    - Dimension points = weight * (cases passing all 3 seeds) / len(dim_cases).
    - Compare case sets before totals: PASS requires full valid coverage
      (len(cases) * 3 per binary), every case passed by opencode also passed by
      rust, every dimension rust >= opencode, and rust_total >= opencode_total.
    """
    digest = compute_manifest_digest(cases) if isinstance(cases, list) else ""
    case_map, dim_cases, dim_weights, case_errors = _validate_cases(cases)
    if case_errors:
        return _empty_result("INCOMPLETE", case_errors, digest, dim_names=list(dim_cases))

    if not isinstance(rows, list):
        return _empty_result(
            "INCOMPLETE",
            ["rows must be a list"],
            digest,
            dim_names=list(dim_cases),
        )

    seed_set = set(SEEDS)
    incomplete_reasons: list[str] = []
    indexed: dict[tuple[str, str, int], dict[str, Any]] = {}
    counts: dict[str, int] = {b: 0 for b in BINARIES}

    for idx, row in enumerate(rows):
        if not isinstance(row, dict):
            incomplete_reasons.append(f"row {idx} is not a dict")
            continue

        keys = frozenset(row.keys())
        missing_keys = sorted(REQUIRED_ROW_KEYS - keys)
        extra_keys = sorted(keys - REQUIRED_ROW_KEYS)
        if missing_keys:
            incomplete_reasons.append(f"row {idx} missing required keys: {missing_keys}")
        if extra_keys:
            incomplete_reasons.append(f"row {idx} has unexpected keys: {extra_keys}")
        if missing_keys or extra_keys:
            continue

        binary = row["binary"]
        case_id = row["case"]
        seed = row["seed"]
        row_status = row["status"]
        input_digest = row["input_digest"]
        trace_digest = row["trace_digest"]
        failure_reason = row["failure_reason"]

        if not isinstance(binary, str) or binary not in BINARIES:
            incomplete_reasons.append(f"row {idx} has invalid binary: {binary!r}")
            continue
        if not isinstance(case_id, str) or case_id not in case_map:
            incomplete_reasons.append(f"row {idx} has unknown case id: {case_id!r}")
            continue
        if isinstance(seed, bool) or not isinstance(seed, int) or seed not in seed_set:
            incomplete_reasons.append(f"row {idx} has invalid seed: {seed!r}")
            continue
        if not isinstance(row_status, str) or row_status not in VALID_STATUSES:
            incomplete_reasons.append(f"row {idx} has invalid status: {row_status!r}")
            continue
        if not isinstance(input_digest, str) or not input_digest:
            incomplete_reasons.append(f"row {idx} has missing/invalid input_digest")
            continue
        if not isinstance(trace_digest, str) or (row_status != "INCOMPLETE" and not trace_digest):
            incomplete_reasons.append(f"row {idx} has missing/invalid trace_digest")
            continue
        if failure_reason is not None and not isinstance(failure_reason, str):
            incomplete_reasons.append(f"row {idx} has invalid failure_reason type")
            continue

        key = (binary, case_id, seed)
        if key in indexed:
            incomplete_reasons.append(f"duplicate row for (binary, case, seed) = {key}")
            continue

        indexed[key] = row
        if row_status == "INCOMPLETE":
            reason_detail = f" ({failure_reason})" if failure_reason else ""
            incomplete_reasons.append(f"row {key} reported INCOMPLETE{reason_detail}")
        else:
            counts[binary] += 1

    # Check completeness of all (binary, case, seed) pairs and manifest parity.
    expected_per_binary = len(case_map) * len(SEEDS)
    for case_id in case_map:
        for seed in SEEDS:
            rust_row = indexed.get(("rust", case_id, seed))
            oc_row = indexed.get(("opencode", case_id, seed))
            if rust_row is None:
                incomplete_reasons.append(f"missing observation: ('rust', {case_id!r}, {seed})")
            if oc_row is None:
                incomplete_reasons.append(
                    f"missing observation: ('opencode', {case_id!r}, {seed})"
                )
            if (
                rust_row is not None
                and oc_row is not None
                and rust_row["input_digest"] != oc_row["input_digest"]
            ):
                incomplete_reasons.append(
                    f"unequal input_digest for ({case_id!r}, {seed}): "
                    f"rust={rust_row['input_digest']} opencode={oc_row['input_digest']}"
                )

    for binary in BINARIES:
        if counts[binary] != expected_per_binary:
            incomplete_reasons.append(
                f"binary {binary!r} has {counts[binary]} valid observations, "
                f"expected {expected_per_binary}"
            )

    # Compute per-case and per-dimension results even when incomplete for diagnostics.
    case_results: dict[str, dict[str, Any]] = {}
    dim_passed: dict[str, dict[str, int]] = {
        b: {d: 0 for d in dim_cases} for b in BINARIES
    }

    for case_id, case in case_map.items():
        dim = case["dimension"]
        per_seed: dict[str, dict[str, str]] = {}
        passed: dict[str, bool] = {}
        for binary in BINARIES:
            seed_statuses: dict[str, str] = {}
            all_pass = True
            for seed in SEEDS:
                row = indexed.get((binary, case_id, seed))
                st = row["status"] if row is not None else "MISSING"
                seed_statuses[str(seed)] = st
                if st != "PASS":
                    all_pass = False
            per_seed[binary] = seed_statuses
            passed[binary] = all_pass
            if all_pass:
                dim_passed[binary][dim] += 1

        case_results[case_id] = {
            "dimension": dim,
            "rust_passed": passed["rust"],
            "opencode_passed": passed["opencode"],
            "rust_seeds": per_seed["rust"],
            "opencode_seeds": per_seed["opencode"],
        }

    dimension_totals: dict[str, int | float] = {}
    opencode_dimension_totals: dict[str, int | float] = {}
    for dim, d_cases in dim_cases.items():
        weight = dim_weights[dim]
        denom = len(d_cases)
        dimension_totals[dim] = _format_number(weight * dim_passed["rust"][dim] / denom)
        opencode_dimension_totals[dim] = _format_number(
            weight * dim_passed["opencode"][dim] / denom
        )

    rust_total = _format_number(float(sum(dimension_totals.values())))
    opencode_total = _format_number(float(sum(opencode_dimension_totals.values())))

    # Compare case sets BEFORE totals.
    per_case_losses: list[dict[str, Any]] = []
    fail_reasons: list[str] = []

    for case_id, res in case_results.items():
        if res["opencode_passed"] and not res["rust_passed"]:
            loss = {
                "case": case_id,
                "dimension": res["dimension"],
                "reason": "opencode_passed_rust_failed",
                "rust_seeds": res["rust_seeds"],
                "opencode_seeds": res["opencode_seeds"],
            }
            per_case_losses.append(loss)
            fail_reasons.append(
                f"case dominance loss on {case_id} ({res['dimension']}): "
                "opencode passed all seeds, rust did not"
            )

    for dim in dim_cases:
        if dimension_totals[dim] < opencode_dimension_totals[dim]:
            fail_reasons.append(
                f"dimension deficit on {dim}: "
                f"rust={dimension_totals[dim]} < opencode={opencode_dimension_totals[dim]}"
            )

    if rust_total < opencode_total:
        fail_reasons.append(f"total score deficit: rust={rust_total} < opencode={opencode_total}")

    if incomplete_reasons:
        status = "INCOMPLETE"
        reasons = incomplete_reasons + fail_reasons
    elif fail_reasons:
        status = "FAIL"
        reasons = fail_reasons
    else:
        status = "PASS"
        reasons = []

    return {
        "status": status,
        "total": rust_total,
        "opencode_total": opencode_total,
        "dimension_totals": dimension_totals,
        "opencode_dimension_totals": opencode_dimension_totals,
        "per_case_losses": per_case_losses,
        "case_results": case_results,
        "reasons": reasons,
        "counts": counts,
        "manifest_digest": digest,
    }


def release_status(paired: dict[str, Any], gates: dict[str, bool]) -> str:
    """Compute final release verdict from paired scorecard and hard release gates.

    Precedence:
    1. Missing or non-bool required gate evidence -> "INCOMPLETE"
    2. Paired scorecard status == "INCOMPLETE" (or invalid/missing) -> "INCOMPLETE"
    3. Any required gate False or paired status == "FAIL" -> "FAIL"
    4. Paired status == "PASS" and all 8 required gates True -> "PASS"
    """
    if not isinstance(gates, dict):
        return "INCOMPLETE"
    for gate in REQUIRED_RELEASE_GATES:
        if gate not in gates or type(gates[gate]) is not bool:
            return "INCOMPLETE"

    paired_status = paired.get("status") if isinstance(paired, dict) else None
    if paired_status not in VALID_STATUSES or paired_status == "INCOMPLETE":
        return "INCOMPLETE"

    if paired_status == "FAIL" or any(not gates[gate] for gate in REQUIRED_RELEASE_GATES):
        return "FAIL"

    return "PASS"
