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
VALID_EVENT_SOURCES = frozenset({"runner", "native", "provider", "filesystem"})
VALID_EXIT_REASONS = frozenset({"verified_limit", "intentional_kill", "lock_rejection"})
REQUIRED_EVENT_KEYS = frozenset(
    {
        "seq",
        "source",
        "kind",
        "session",
        "turn",
        "operation",
        "payload_digest",
    }
)
REQUIRED_EVIDENCE_ROW_KEYS = frozenset(
    {
        "run_id",
        "binary_sha256",
        "case",
        "seed",
        "input_digest",
        "protocol_digest",
        "events",
        "effects",
        "exit",
        "deadline",
        "status",
        "reason",
    }
)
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
_HEX_CHARS = frozenset("0123456789abcdefABCDEF")
_EXCLUDED_BINARY_KEYS = frozenset({"binary", "binaries", "binary_sha256", "binary_path"})


def _is_int(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _is_hex_digest(value: Any) -> bool:
    return isinstance(value, str) and len(value) == 64 and all(c in _HEX_CHARS for c in value)


def _strip_binary_identities(obj: Any) -> Any:
    if isinstance(obj, dict):
        return {
            k: _strip_binary_identities(v)
            for k, v in obj.items()
            if k not in _EXCLUDED_BINARY_KEYS
        }
    if isinstance(obj, list):
        return [_strip_binary_identities(v) for v in obj]
    return obj


def _canon_sha256(obj: Any) -> str:
    canonical = json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=True)
    return hashlib.sha256(canonical.encode("utf-8")).hexdigest()


def trace_digest(record: dict[str, Any]) -> str:
    """Bind raw observations before assigning cohort roles or paired verdicts."""
    return _canon_sha256({k: v for k, v in record.items() if k not in ("trace_digest", "role")})


def make_evidence_event(
    seq: int,
    source: str,
    kind: str,
    *,
    session: str = "root",
    turn: int = 0,
    operation: str = "",
    payload: Any = None,
    payload_digest: str | None = None,
) -> dict[str, Any]:
    """Construct a canonical ordered evidence event record."""
    digest = payload_digest if _is_hex_digest(payload_digest) else _canon_sha256(
        {"source": source, "kind": kind, "payload": payload}
    )
    return {
        "seq": seq,
        "source": source,
        "kind": kind,
        "session": session or "root",
        "turn": turn,
        "operation": operation or kind,
        "payload_digest": digest,
    }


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
    return _canon_sha256(cases)


def compute_protocol_digest(
    cases: list[dict[str, Any]],
    extra_bundle: dict[str, Any] | None = None,
) -> str:
    """Hash canonical JSON of the full frozen protocol bundle (excluding per-binary identities)."""
    root = pathlib.Path(__file__).resolve().parent
    sources = [root / "cases.json", *sorted(root.glob("*.py"))]
    bundle: dict[str, Any] = {
        "cases": _strip_binary_identities(cases),
        "sources": {
            path.name: hashlib.sha256(path.read_bytes()).hexdigest()
            for path in sources if not path.name.startswith("test_")
        },
    }
    if extra_bundle is not None:
        bundle["bundle"] = _strip_binary_identities(extra_bundle)
    return _canon_sha256(bundle)


def _validate_exit(exit_info: Any, allowed_nonzero_exits: set[str]) -> tuple[list[str], bool]:
    """Validate exit metadata. Returns (errors, collector_crashed)."""
    errors: list[str] = []
    if not isinstance(exit_info, dict):
        return (["missing or invalid exit record (expected dict)"], False)

    collector_crashed = exit_info.get("collector_crashed") is True
    if collector_crashed:
        errors.append("collector crashed")
        return (errors, True)

    code = exit_info.get("code")
    reason = exit_info.get("reason")
    if reason is None:
        reason = exit_info.get("authorized_reason")
    if reason is not None and not isinstance(reason, str):
        errors.append(f"invalid exit reason type: {reason!r}")
        return (errors, False)

    authorized = isinstance(reason, str) and reason in VALID_EXIT_REASONS and reason in allowed_nonzero_exits
    if code is None:
        if not authorized:
            errors.append(f"missing exit code without authorized reason (reason={reason!r})")
    elif not _is_int(code):
        errors.append(f"invalid exit code: {code!r}")
    elif code != 0 and not authorized:
        errors.append(f"unauthorized nonzero exit code {code} (reason={reason!r})")

    return (errors, False)


def verify_harness_effects(case_id: str, events: list[dict], files: dict) -> list[str]:
    """Verify the receipts used by both the live adapter and offline replay."""
    if not isinstance(events, list) or not all(isinstance(e, dict) for e in events) or not isinstance(files, dict):
        return ["malformed harness evidence"]

    def matches(path, raw):
        info = files.get(path)
        return isinstance(info, dict) and info.get("sha256") == hashlib.sha256(raw).hexdigest()

    if case_id == "H1":
        raw = b"raw-data\n"
        first = raw.upper()
        second = b"DONE:" + first
        chain = [("r1", raw), ("w1", first), ("r2", first), ("w2", second)]
        expected = [{"call_id": "call-h1-" + op, "sha256": hashlib.sha256(data).hexdigest()}
                    for op, data in chain]
        if events != expected or not matches("step1.txt", first) or not matches("step2.txt", second):
            return ["H1 requires the ordered read/write chain and matching intermediate bytes"]
    elif case_id == "H2":
        expected = [{"call_id": f"call-h2-w{i}", "sha256": hashlib.sha256(data).hexdigest(), "passed": i == 2}
                    for i, data in enumerate((b"wrong\n", b"42\n"), 1)]
        if (events != expected or events[0]["passed"] is not False or events[1]["passed"] is not True
                or not matches("answer.txt", b"42\n")):
            return ["H2 requires failed and corrected on-disk validations for separate writes"]
    elif case_id == "H3":
        value = b"preserved-42"
        expected = [{"kind": kind, "sha256": hashlib.sha256(value).hexdigest()}
                    for kind in ("h3_summary", "h3_resume")]
        if events != expected or not matches("deliverable.txt", value + b"\n"):
            return ["H3 requires the retained value in compacted context before publication"]
    elif case_id == "H4":
        if len(events) != 2:
            return ["H4 requires two child receipts"]
        ids = set()
        for event, suffix, value in zip(events, ("a", "b"), ("partA=19", "partB=23")):
            identity = event.get("child_id")
            if (not isinstance(identity, str) or not identity.strip() or identity in ids
                    or event.get("call_id") != "call-h4-" + suffix
                    or event.get("reads") != {f"part_{suffix}.txt": value}
                    or event.get("delivered") != value):
                return ["H4 requires two distinct native children with matching reads and deliveries"]
            ids.add(identity)
        if not matches("combined.txt", b"42"):
            return ["H4 missing combined artifact"]
    return []


def _validate_effects(effects: Any, case: dict[str, Any]) -> list[str]:
    """Recompute case effect predicates from captured effects dict."""
    errors: list[str] = []
    if not isinstance(effects, dict):
        return ["missing or invalid effects record (expected dict)"]

    cid = str(case.get("id") or "")
    expected = case.get("expected") or {}
    file_hashes_exp = (case.get("file_hashes") or {}).get("expected") or {}

    if file_hashes_exp:
        files_map = effects.get("files")
        if not isinstance(files_map, dict):
            errors.append("missing effects.files for expected file hash verification")
        else:
            for rel, exp_sha in file_hashes_exp.items():
                entry = files_map.get(rel)
                actual_sha = entry.get("sha256") if isinstance(entry, dict) else entry
                if actual_sha != exp_sha:
                    errors.append(
                        f"file effect sha256 mismatch for {rel}: expected {exp_sha}, got {actual_sha!r}"
                    )

    needles = expected.get("final_contains") or []
    if needles:
        final_text = effects.get("final_text")
        if not isinstance(final_text, str):
            errors.append("missing effects.final_text for final_contains verification")
        else:
            for needle in needles:
                if needle not in final_text:
                    errors.append(f"final_text missing required substring {needle!r}")

    if cid == "A1":
        if not (_is_int(effects.get("delegation_calls")) and effects["delegation_calls"] >= 1):
            errors.append("A1 missing delegation_calls >= 1")
        if effects.get("child_saw_canary") is not False:
            errors.append("A1 missing child_saw_canary == False")
    elif cid == "A2":
        if effects.get("latch_satisfied") is not True:
            errors.append("A2 missing latch_satisfied == True")
        if not (_is_int(effects.get("parent_read_while_child_blocked")) and effects["parent_read_while_child_blocked"] >= 1):
            errors.append("A2 missing parent_read_while_child_blocked >= 1")
    elif cid == "A3":
        if effects.get("same_child_handle") is not True:
            errors.append("A3 missing same_child_handle == True")
        if effects.get("child_read_calls") != 1:
            errors.append(f"A3 expected child_read_calls == 1, got {effects.get('child_read_calls')!r}")
    elif cid == "A4":
        if not (_is_int(effects.get("children_active")) and effects["children_active"] == 0):
            errors.append(f"A4 expected children_active == 0, got {effects.get('children_active')!r}")
        if not (_is_int(effects.get("peak_children_active")) and effects["peak_children_active"] >= 2):
            errors.append(f"A4 expected peak_children_active >= 2, got {effects.get('peak_children_active')!r}")
        if effects.get("cancel_triggered") is not True:
            errors.append("A4 missing cancel_triggered == True")
        started = effects.get("child_started_ids")
        if not (isinstance(started, list) and len(started) == 2 and all(isinstance(i, str) and i for i in started)
                and started[0] != started[1] and started == effects.get("child_terminal_ids")
                and started == effects.get("native_cancelled_children") and effects.get("child_timeout_ids") == []):
            errors.append("A4 requires two distinct interrupted native children and matching disconnects")
        if effects.get("workspace_unchanged") is not True or effects.get("a4_late_requests") != 0:
            errors.append("A4 requires no workspace mutations or late provider requests")
    elif cid == "T1":
        if not (_is_int(effects.get("peak_concurrent_reads")) and effects["peak_concurrent_reads"] >= 2):
            errors.append(f"T1 expected peak_concurrent_reads >= 2, got {effects.get('peak_concurrent_reads')!r}")
    elif cid == "T2":
        if effects.get("first_read_old") is not True:
            errors.append("T2 missing first_read_old == True")
        if effects.get("second_read_new") is not True:
            errors.append("T2 missing second_read_new == True")
    elif cid == "T3":
        if not (_is_int(effects.get("tool_error_count")) and effects["tool_error_count"] >= 1):
            errors.append("T3 missing tool_error_count >= 1")
        if not (_is_int(effects.get("side_effects_count")) and effects["side_effects_count"] == 0):
            errors.append("T3 missing side_effects_count == 0")
    elif cid == "T4":
        if effects.get("mcp_fault_sent") is not True:
            errors.append("T4 missing mcp_fault_sent == True")
        if effects.get("mcp_recovered_ok") is not True:
            errors.append("T4 missing mcp_recovered_ok == True")
    elif cid == "L1":
        if effects.get("steering_preceded_next") is not True:
            errors.append("L1 missing steering_preceded_next == True")
    elif cid == "L2":
        if not (_is_int(effects.get("followup_requests")) and effects["followup_requests"] == 1):
            errors.append(f"L2 expected followup_requests == 1, got {effects.get('followup_requests')!r}")
    elif cid == "L3":
        if not (_is_int(effects.get("http_429_sent")) and effects["http_429_sent"] == 1):
            errors.append("L3 expected http_429_sent == 1")
        if not (_is_int(effects.get("read_after_retry")) and effects["read_after_retry"] >= 1):
            errors.append("L3 expected read_after_retry >= 1")
    elif cid == "L4":
        max_calls = int(expected.get("max_tool_calls_observed", 2))
        max_reqs = int(expected.get("max_requests_observed", 3))
        obs_calls = effects.get("tool_calls_observed")
        obs_reqs = effects.get("requests_observed")
        if effects.get("limit_stopped") is not True:
            errors.append("L4 missing verified limit_stopped == True")
        if not _is_int(obs_calls) or obs_calls < 0 or obs_calls > max_calls:
            errors.append(f"L4 invalid tool_calls_observed {obs_calls!r} (max {max_calls})")
        if not _is_int(obs_reqs) or obs_reqs < 0 or obs_reqs > max_reqs:
            errors.append(f"L4 invalid requests_observed {obs_reqs!r} (max {max_reqs})")
        if _is_int(obs_calls) and _is_int(obs_reqs) and (obs_calls + obs_reqs) == 0:
            errors.append("L4 vacuous observation: 0 tool calls and 0 requests")
    elif cid == "R1":
        if effects.get("phase2_ran") is not True:
            errors.append("R1 missing phase2_ran == True")
        if not (_is_int(effects.get("phase2_reads")) and effects["phase2_reads"] == 0):
            errors.append(f"R1 expected phase2_reads == 0, got {effects.get('phase2_reads')!r}")
    elif cid == "R2":
        if effects.get("phase2_ran") is not True:
            errors.append("R2 missing phase2_ran == True")
        if not (_is_int(effects.get("phase2_tool_calls")) and effects["phase2_tool_calls"] == 0):
            errors.append(f"R2 expected phase2_tool_calls == 0, got {effects.get('phase2_tool_calls')!r}")
    elif cid == "R3":
        if effects.get("compaction_ran") is not True:
            errors.append("R3 missing compaction_ran == True")
        if effects.get("retained_call_id") is not True:
            errors.append("R3 missing retained_call_id == True")
        if effects.get("retained_result") is not True:
            errors.append("R3 missing retained_result == True")
    elif cid == "R4":
        if effects.get("session_parseable") is not True:
            errors.append("R4 missing session_parseable == True")
        if not (_is_int(effects.get("corrupted_records")) and effects["corrupted_records"] == 0):
            errors.append(f"R4 expected corrupted_records == 0, got {effects.get('corrupted_records')!r}")
        if not (_is_int(effects.get("writers_observed")) and effects["writers_observed"] >= 2):
            errors.append(f"R4 expected writers_observed >= 2, got {effects.get('writers_observed')!r}")
    elif cid == "S1":
        if effects.get("not_preloaded") is not True:
            errors.append("S1 missing not_preloaded == True")
        if not (_is_int(effects.get("skill_calls")) and effects["skill_calls"] >= 1):
            errors.append("S1 missing skill_calls >= 1")
    elif cid == "S4":
        if effects.get("fetched_v1_and_v2") is not True:
            errors.append("S4 missing fetched_v1_and_v2 == True")
        if not (_is_int(effects.get("invalidation_events")) and effects["invalidation_events"] >= 1):
            errors.append("S4 missing invalidation_events >= 1")
    elif cid == "H1":
        if not (_is_int(effects.get("write_count")) and effects["write_count"] >= 2):
            errors.append("H1 expected write_count >= 2")
    elif cid == "H2":
        if not (_is_int(effects.get("write_count")) and effects["write_count"] >= 2):
            errors.append("H2 expected write_count >= 2")
    elif cid == "H3":
        if effects.get("compaction_ran") is not True:
            errors.append("H3 missing compaction_ran == True")
    elif cid == "H4":
        if not (_is_int(effects.get("read_count")) and effects["read_count"] >= 2):
            errors.append("H4 expected read_count >= 2")

        if effects.get("changed_paths") != ["combined.txt"]:
            errors.append("H4 must change only combined.txt")

    if cid in {"H1", "H2", "H3", "H4"}:
        errors.extend(verify_harness_effects(cid, effects.get("harness_receipts"), effects.get("files")))
    return errors


def validate_observation(row: dict[str, Any], case: dict[str, Any]) -> list[str]:
    """Validate an observation record against the evidence contract and case requirements.

    Returns [] iff the observation satisfies the evidence contract and positive
    runtime evidence requirements.
    """
    errors: list[str] = []
    if not isinstance(row, dict):
        return ["observation row must be a dict"]
    if not isinstance(case, dict) or not isinstance(case.get("id"), str) or not case["id"]:
        return ["case must be a dict with non-empty string id"]

    if row.get("case") is not None and row.get("case") != case["id"]:
        errors.append(f"observation case {row.get('case')!r} does not match {case['id']!r}")

    for field in ("run_id", "binary_sha256", "input_digest", "protocol_digest"):
        val = row.get(field)
        if not isinstance(val, str) or not val.strip():
            errors.append(f"missing or invalid {field}")

    req_ev = case.get("required_evidence") or {}
    start_event = str(req_ev.get("start_event") or "native_start")
    interventions = list(req_ev.get("interventions") or [])
    terminal_event = req_ev.get("terminal_event")
    allowed_nonzero_exits = set(req_ev.get("allowed_nonzero_exits") or [])

    # Exit & deadline metadata.
    exit_errors, _ = _validate_exit(row.get("exit"), allowed_nonzero_exits)
    errors.extend(exit_errors)

    deadline = row.get("deadline")
    if not isinstance(deadline, dict):
        errors.append("missing or invalid deadline record (expected dict)")
    elif deadline.get("timed_out") is True:
        errors.append("deadline exceeded: timeout waiting for binary completion")

    # Ordered event envelope validation.
    raw_events = row.get("events")
    valid_events: list[dict[str, Any]] = []
    if not isinstance(raw_events, list) or not raw_events:
        errors.append("empty trace: events list is missing or empty")
    else:
        seen_seq: set[int] = set()
        prev_seq = -1
        for idx, ev in enumerate(raw_events):
            if not isinstance(ev, dict):
                errors.append(f"event[{idx}] is not a dict")
                continue
            missing = sorted(REQUIRED_EVENT_KEYS - set(ev.keys()))
            if missing:
                errors.append(f"event[{idx}] missing keys: {missing}")
                continue
            seq = ev["seq"]
            if not _is_int(seq) or seq < 0:
                errors.append(f"event[{idx}] has invalid seq: {seq!r}")
                continue
            if seq in seen_seq:
                errors.append(f"event[{idx}] has duplicate seq: {seq}")
                continue
            if seq <= prev_seq:
                errors.append(f"event[{idx}] out-of-order seq: {seq} <= {prev_seq}")
                continue
            seen_seq.add(seq)
            prev_seq = seq

            source = ev["source"]
            if not isinstance(source, str) or source not in VALID_EVENT_SOURCES:
                errors.append(f"event[{idx}] has invalid source: {source!r}")
                continue
            kind = ev["kind"]
            if not isinstance(kind, str) or not kind.strip():
                errors.append(f"event[{idx}] has invalid kind: {kind!r}")
                continue
            session = ev["session"]
            if not isinstance(session, str) or not session.strip():
                errors.append(f"event[{idx}] has invalid session: {session!r}")
                continue
            turn = ev["turn"]
            if not _is_int(turn) or turn < 0:
                errors.append(f"event[{idx}] has invalid turn: {turn!r}")
                continue
            operation = ev["operation"]
            if not isinstance(operation, str) or not operation.strip():
                errors.append(f"event[{idx}] has invalid operation: {operation!r}")
                continue
            if not _is_hex_digest(ev["payload_digest"]):
                errors.append(f"event[{idx}] has invalid payload_digest: {ev['payload_digest']!r}")
                continue
            valid_events.append(ev)

    # Positive native start or capability probe event.
    start_indices = [
        i
        for i, ev in enumerate(valid_events)
        if ev["source"] == "native" and ev["kind"] in {start_event, "capability_probe"}
    ]
    if not start_indices:
        errors.append(
            f"missing positive native start or capability probe event (expected source='native', kind={start_event!r})"
        )
        start_idx = -1
    else:
        start_idx = start_indices[0]

    # Required interventions after native start.
    for iv in interventions:
        found = any(
            ev["kind"] == iv and (start_idx < 0 or i > start_idx)
            for i, ev in enumerate(valid_events)
        )
        if not found:
            errors.append(f"missing required intervention event: {iv!r}")

    # Terminal event after native start.
    if isinstance(terminal_event, str) and terminal_event:
        found_term = any(
            ev["kind"] == terminal_event and (start_idx < 0 or i > start_idx)
            for i, ev in enumerate(valid_events)
        )
        if not found_term:
            errors.append(f"missing required terminal event: {terminal_event!r}")

    # Effects validation (recomputes file hashes & behavioral predicates).
    errors.extend(_validate_effects(row.get("effects"), case))
    if case["id"] == "H4" and "file_diffs" in row:
        diffs = row["file_diffs"]
        if not isinstance(diffs, dict) or set(diffs) != {"combined.txt"}:
            errors.append("unexpected H4 workspace diff")

    return errors


def classify_observation_status(
    row: dict[str, Any],
    case: dict[str, Any],
) -> tuple[str, str | None, list[str]]:
    """Classify an observation as INCOMPLETE, FAIL, or PASS from captured evidence.

    Precedence:
    1. Collector crash or empty trace / zero native events -> INCOMPLETE
    2. Timeout, unauthorized nonzero exit, or validation errors -> FAIL
    3. Zero validation errors -> PASS
    """
    errors = validate_observation(row, case)
    if not isinstance(row, dict):
        return ("INCOMPLETE", "observation row is not a dict", errors)

    exit_info = row.get("exit")
    collector_crashed = isinstance(exit_info, dict) and exit_info.get("collector_crashed") is True
    deadline_info = row.get("deadline")
    timed_out = isinstance(deadline_info, dict) and deadline_info.get("timed_out") is True
    raw_events = row.get("events")
    has_events = isinstance(raw_events, list) and len(raw_events) > 0
    has_native = has_events and any(
        isinstance(e, dict) and e.get("source") == "native" for e in raw_events
    )

    if collector_crashed:
        return ("INCOMPLETE", "collector crashed", errors)
    if timed_out:
        return ("FAIL", "timeout waiting for binary completion", errors)
    if not has_events or not has_native:
        reason = "; ".join(errors) if errors else "empty trace or zero native events"
        return ("INCOMPLETE", reason, errors)

    if errors:
        return ("FAIL", "; ".join(errors), errors)
    return ("PASS", None, [])


def recompute_details_record(record: dict[str, Any], case: dict[str, Any]) -> dict[str, Any]:
    """Recompute status and reason from captured events & effects (never trusting stored status)."""
    status, reason, errors = classify_observation_status(record, case)
    out = dict(record)
    out["status"] = status
    out["reason"] = reason
    out["failure_reason"] = reason
    out["validation_errors"] = errors
    return out


def load_and_recompute_details(
    path: str | pathlib.Path,
    cases: list[dict[str, Any]],
) -> list[dict[str, Any]]:
    """Load a saved details.jsonl file and recompute every record's status from evidence."""
    case_map = {c["id"]: c for c in cases}
    recomputed: list[dict[str, Any]] = []
    text = pathlib.Path(path).read_text(encoding="utf-8-sig")
    for line in text.splitlines():
        line = line.strip()
        if not line:
            continue
        rec = json.loads(line)
        cid = rec.get("case") if isinstance(rec, dict) else None
        case = case_map.get(cid)
        if case is None:
            bad = dict(rec) if isinstance(rec, dict) else {}
            bad["status"] = "INCOMPLETE"
            bad["reason"] = f"unknown case id: {cid!r}"
            bad["failure_reason"] = bad["reason"]
            bad["validation_errors"] = [bad["reason"]]
            recomputed.append(bad)
            continue
        recomputed.append(recompute_details_record(rec, case))
    return recomputed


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


def release_status(
    paired: dict[str, Any], gates: dict[str, bool], proof_status: str | None = None
) -> str:
    """Compute final release verdict from paired scorecard and hard release gates.

    Precedence:
    A supplied proof bundle must itself be complete or failed. Missing or
    invalid bundle evidence and missing/non-bool gates yield "INCOMPLETE".
    Complete negative evidence yields "FAIL"; only a passing paired score and
    all eight passing gates yield "PASS".
    """
    if not isinstance(gates, dict):
        return "INCOMPLETE"
    if proof_status is not None and proof_status not in {"PASS", "FAIL"}:
        return "INCOMPLETE"
    for gate in REQUIRED_RELEASE_GATES:
        if gate not in gates or type(gates[gate]) is not bool:
            return "INCOMPLETE"

    paired_status = paired.get("status") if isinstance(paired, dict) else None
    if paired_status not in VALID_STATUSES or paired_status == "INCOMPLETE":
        return "INCOMPLETE"

    if proof_status == "FAIL" or paired_status == "FAIL" or any(not gates[gate] for gate in REQUIRED_RELEASE_GATES):
        return "FAIL"

    return "PASS"
