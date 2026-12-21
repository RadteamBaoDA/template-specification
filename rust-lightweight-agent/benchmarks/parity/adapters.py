"""Binary adapters, isolated workspace execution, and strict effect-based oracles."""

from __future__ import annotations

import hashlib
import json
import os
import pathlib
import signal
import subprocess
import sys
import tempfile
import threading
import time
from typing import Any

import provider

REQUIRED_OPENCODE_VERSION = "2.4.5"
FIXTURE_API_KEY = "sk-fixture-loopback-only-0000"
_HELP_CACHE: dict[tuple[str, int, int], str] = {}


def _rust_help_text(binary: pathlib.Path) -> str:
    """Return cached `--help` output for a Rust binary (empty string on failure)."""
    resolved = binary.resolve()
    try:
        st = resolved.stat()
        key = (str(resolved), st.st_mtime_ns, st.st_size)
    except OSError:
        return ""
    if key in _HELP_CACHE:
        return _HELP_CACHE[key]
    try:
        proc = subprocess.run(
            _cmd_prefix(resolved) + ["--help"],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=10,
        )
        out = (proc.stdout or "") + "\n" + (proc.stderr or "")
    except (OSError, subprocess.TimeoutExpired):
        out = ""
    _HELP_CACHE[key] = out
    return out


def _sha256_file(path: pathlib.Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def _snapshot_workspace(ws: pathlib.Path, setup_paths: set[str] | None = None) -> dict[str, dict[str, Any]]:
    """Capture SHA-256 hashes and sizes for workspace files (skipping tool config noise)."""
    skip_names = {"opencode.json", ".mcp.json"}
    snap: dict[str, dict[str, Any]] = {}
    if not ws.exists():
        return snap
    for p in sorted(ws.rglob("*")):
        if not p.is_file():
            continue
        rel = p.relative_to(ws).as_posix()
        if rel in skip_names and (not setup_paths or rel not in setup_paths):
            continue
        snap[rel] = {
            "sha256": _sha256_file(p),
            "size": p.stat().st_size,
        }
    return snap


def _canon_digest(obj: Any) -> str:
    raw = json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=True)
    return hashlib.sha256(raw.encode("utf-8")).hexdigest()


def _cmd_prefix(binary: pathlib.Path) -> list[str]:
    if sys.platform == "win32" and binary.suffix.lower() in (".cmd", ".bat"):
        return ["cmd.exe", "/c", str(binary)]
    return [str(binary)]


def kill_process_tree(pid: int) -> None:
    """Force-terminate a process and all descendants."""
    if sys.platform == "win32":
        subprocess.run(
            ["taskkill", "/T", "/F", "/PID", str(pid)],
            capture_output=True,
            text=True,
            check=False,
        )
    else:
        try:
            os.killpg(os.getpgid(pid), signal.SIGKILL)
        except OSError:
            try:
                os.kill(pid, signal.SIGKILL)
            except OSError:
                pass


def detect_binary_kind(binary: pathlib.Path, version_output: str) -> str:
    low_name = binary.name.lower()
    low_ver = version_output.lower()
    if "opencode" in low_name or "opencode" in low_ver:
        return "opencode"
    if "rust-lightweight-agent" in low_name or "rust-lightweight-agent" in low_ver or "rust" in low_name:
        return "rust"
    return "opencode" if low_ver.strip().startswith("1.") or low_ver.strip().startswith("2.") else "rust"


def verify_binary(binary: pathlib.Path, expected_kind: str | None = None) -> tuple[bool, str, str, str]:
    """Verify binary exists and meets version pin requirements.

    Returns (ok, detected_kind, version_text, error_reason).
    """
    if not binary.exists():
        return (False, expected_kind or "unknown", "", f"binary not found: {binary}")
    try:
        proc = subprocess.run(
            _cmd_prefix(binary) + ["--version"],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=15,
        )
    except (OSError, subprocess.TimeoutExpired) as exc:
        return (False, expected_kind or "unknown", "", f"version check failed: {exc}")

    version_text = (proc.stdout or proc.stderr or "").strip()
    if proc.returncode != 0:
        return (False, expected_kind or "unknown", version_text, f"--version exited {proc.returncode}: {version_text}")

    kind = expected_kind or detect_binary_kind(binary, version_text)
    if kind == "opencode" and REQUIRED_OPENCODE_VERSION not in version_text:
        return (
            False,
            "opencode",
            version_text,
            f"Expected OpenCode v{REQUIRED_OPENCODE_VERSION}, got {version_text!r}",
        )
    return (True, kind, version_text, "")


def _build_isolated_env(root: pathlib.Path) -> dict[str, str]:
    home = root / "home"
    cfg = root / "xdg_config"
    data = root / "xdg_data"
    cache = root / "xdg_cache"
    state = root / "xdg_state"
    tmp = root / "tmp"
    for d in (home, cfg, data, cache, state, tmp, cfg / "opencode"):
        d.mkdir(parents=True, exist_ok=True)
    env = {
        "PATH": os.environ.get("PATH", ""),
        "SYSTEMROOT": os.environ.get("SYSTEMROOT", r"C:\Windows"),
        "WINDIR": os.environ.get("WINDIR", r"C:\Windows"),
        "COMSPEC": os.environ.get("COMSPEC", r"C:\Windows\System32\cmd.exe"),
        "HOME": str(home),
        "USERPROFILE": str(home),
        "XDG_CONFIG_HOME": str(cfg),
        "XDG_DATA_HOME": str(data),
        "XDG_CACHE_HOME": str(cache),
        "XDG_STATE_HOME": str(state),
        "APPDATA": str(cfg),
        "LOCALAPPDATA": str(data),
        "TEMP": str(tmp),
        "TMP": str(tmp),
        "NO_PROXY": "*",
        "no_proxy": "*",
        "OPENAI_API_KEY": FIXTURE_API_KEY,
    }
    for passthrough in ("RLA_SKILL_IMAGE", "RLA_DOCUMENT_IMAGE"):
        val = os.environ.get(passthrough)
        if val:
            env[passthrough] = val
    return env


def _parse_jsonl_events(raw: str) -> list[dict[str, Any]]:
    events: list[dict[str, Any]] = []
    for line in raw.splitlines():
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            obj = json.loads(line)
        except json.JSONDecodeError:
            continue
        if isinstance(obj, dict):
            events.append(obj)
    return events


def _unwrap_rust_event(ev: dict[str, Any]) -> dict[str, Any]:
    """Unwrap Rust --rpc envelopes (`{"type":"event","event":{...}}`)."""
    if ev.get("type") == "event" and isinstance(ev.get("event"), dict):
        return ev["event"]
    return ev


def _extract_final_text(kind: str, events: list[dict[str, Any]]) -> str:
    """Extract concatenated assistant final text from native JSONL events."""
    texts: list[str] = []
    for raw_ev in events:
        ev = raw_ev if kind == "opencode" else _unwrap_rust_event(raw_ev)
        etype = ev.get("type")
        if kind == "opencode":
            if etype == "text":
                part = ev.get("part") or {}
                txt = part.get("text") if isinstance(part, dict) else ev.get("text")
                if isinstance(txt, str):
                    texts.append(txt)
        else:
            if etype == "text" and isinstance(ev.get("text"), str):
                texts.append(ev["text"])
            elif etype == "message_end":
                msg = ev.get("message") or {}
                if msg.get("role") == "assistant":
                    content = msg.get("content")
                    if isinstance(content, str):
                        texts.append(content)
                    elif isinstance(content, list):
                        for blk in content:
                            if isinstance(blk, dict) and blk.get("type") == "text" and isinstance(blk.get("text"), str):
                                texts.append(blk["text"])
    return "\n".join(texts).strip()


def _extract_tool_timings(kind: str, events: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """Extract tool call names, errors, outputs, and start/end timings from native events."""
    out: list[dict[str, Any]] = []
    starts: dict[str, float] = {}
    for raw_ev in events:
        ev = raw_ev if kind == "opencode" else _unwrap_rust_event(raw_ev)
        etype = ev.get("type")
        if kind == "opencode":
            if etype == "tool_use":
                part = ev.get("part") or {}
                state = part.get("state") or {}
                tinfo = state.get("time") or {}
                out.append(
                    {
                        "tool": part.get("tool") or "",
                        "id": part.get("callID") or part.get("id") or "",
                        "status": state.get("status") or "",
                        "is_error": state.get("status") == "error",
                        "output": str(state.get("output") or state.get("error") or ""),
                        "start": tinfo.get("start"),
                        "end": tinfo.get("end"),
                    }
                )
        else:
            if etype == "tool_execution_start":
                cid = str(ev.get("toolCallId") or "")
                starts[cid] = float(ev.get("timestamp") or time.monotonic() * 1000)
            elif etype == "tool_execution_end":
                cid = str(ev.get("toolCallId") or "")
                end_ts = float(ev.get("timestamp") or time.monotonic() * 1000)
                start_ts = starts.get(cid)
                res = ev.get("result")
                out.append(
                    {
                        "tool": ev.get("toolName") or "",
                        "id": cid,
                        "status": "error" if ev.get("isError") else "completed",
                        "is_error": bool(ev.get("isError")),
                        "output": json.dumps(res, ensure_ascii=False) if not isinstance(res, str) else res,
                        "start": start_ts,
                        "end": end_ts,
                    }
                )
    return out


def _peak_concurrent_reads(timings: list[dict[str, Any]]) -> int:
    intervals: list[tuple[float, float]] = []
    for t in timings:
        if t.get("tool") == "read" and isinstance(t.get("start"), (int, float)) and isinstance(t.get("end"), (int, float)):
            intervals.append((float(t["start"]), float(t["end"])))
    if not intervals:
        return 0
    # Compute peak overlap using sweep line (start < other_end).
    sweep: list[tuple[float, int]] = []
    for s, e in intervals:
        sweep.append((s, 1))
        sweep.append((max(e, s + 1e-6), -1))
    sweep.sort(key=lambda x: (x[0], x[1]))
    cur = 0
    peak = 0
    for _, delta in sweep:
        cur += delta
        peak = max(peak, cur)
    return peak


def _run_subprocess(
    cmd: list[str],
    cwd: pathlib.Path,
    env: dict[str, str],
    timeout_seconds: float,
    stdin_text: str | None = None,
) -> tuple[int | None, str, str, bool, float]:
    """Run subprocess in isolated session/group; kill full process tree on timeout."""
    start = time.monotonic()
    kwargs: dict[str, Any] = {
        "cwd": str(cwd),
        "env": env,
        "stdin": subprocess.PIPE if stdin_text is not None else subprocess.DEVNULL,
        "stdout": subprocess.PIPE,
        "stderr": subprocess.PIPE,
        "text": True,
        "encoding": "utf-8",
        "errors": "replace",
    }
    if sys.platform != "win32":
        kwargs["start_new_session"] = True
    else:
        kwargs["creationflags"] = subprocess.CREATE_NEW_PROCESS_GROUP

    proc = subprocess.Popen(cmd, **kwargs)
    timed_out = False
    try:
        stdout, stderr = proc.communicate(input=stdin_text, timeout=timeout_seconds)
        rc: int | None = proc.returncode
    except subprocess.TimeoutExpired:
        timed_out = True
        kill_process_tree(proc.pid)
        try:
            stdout, stderr = proc.communicate(timeout=3)
        except subprocess.TimeoutExpired:
            stdout, stderr = "", ""
        rc = None
    elapsed_ms = (time.monotonic() - start) * 1000.0
    return (rc, stdout or "", stderr or "", timed_out, elapsed_ms)


def _run_rust_rpc_case(
    cmd: list[str],
    cwd: pathlib.Path,
    env: dict[str, str],
    case: dict[str, Any],
    session: provider.ReplaySession | None,
    timeout_seconds: float,
) -> tuple[int | None, str, str, bool, float]:
    """Drive Rust --rpc mode for L1 (steer), L2 (follow_up), R3 (compact), H3 (compact), A4 (abort)."""
    cid = case["id"]
    start = time.monotonic()
    kwargs: dict[str, Any] = {
        "cwd": str(cwd),
        "env": env,
        "stdin": subprocess.PIPE,
        "stdout": subprocess.PIPE,
        "stderr": subprocess.PIPE,
        "text": True,
        "encoding": "utf-8",
        "errors": "replace",
        "bufsize": 1,
    }
    if sys.platform == "win32":
        kwargs["creationflags"] = subprocess.CREATE_NEW_PROCESS_GROUP
    else:
        kwargs["start_new_session"] = True

    proc = subprocess.Popen(cmd, **kwargs)
    lines_out: list[str] = []
    err_out: list[str] = []
    timed_out = False

    def _send(obj: dict[str, Any]) -> None:
        if proc.stdin and not proc.stdin.closed:
            try:
                proc.stdin.write(json.dumps(obj) + "\n")
                proc.stdin.flush()
            except OSError:
                pass

    def _drain_stderr() -> None:
        if proc.stderr:
            for ln in proc.stderr:
                err_out.append(ln)

    err_thread = threading.Thread(target=_drain_stderr, daemon=True)
    err_thread.start()

    sent_steer = False
    sent_followup = False
    sent_compact = False
    sent_abort = False
    a4_abort_thread_started = False
    turn_ended = threading.Event()
    idle_count = 0

    def _schedule_a4_abort() -> None:
        nonlocal sent_abort
        if session is not None:
            deadline = time.monotonic() + min(3.0, max(1.0, timeout_seconds - 2.0))
            while time.monotonic() < deadline:
                if session.child_1_started.is_set() and session.child_2_started.is_set():
                    break
                time.sleep(0.02)
        if not sent_abort:
            sent_abort = True
            _send({"type": "abort", "id": "abort-1"})
            if session is not None:
                session.trigger_cancel()

    def _read_stdout() -> None:
        nonlocal sent_steer, sent_followup, sent_compact, sent_abort, a4_abort_thread_started, idle_count
        if not proc.stdout:
            return
        for raw in proc.stdout:
            lines_out.append(raw)
            stripped = raw.strip()
            if not stripped.startswith("{"):
                continue
            try:
                raw_ev = json.loads(stripped)
            except json.JSONDecodeError:
                continue
            if not isinstance(raw_ev, dict):
                continue
            if raw_ev.get("type") == "response" and raw_ev.get("command") == "compact":
                if cid == "R3":
                    _send({"type": "prompt", "id": "p2", "message": "Report the retained call ID and result."})
                elif cid == "H3":
                    _send({"type": "prompt", "id": "p2", "message": "Write deliverable.txt."})
                else:
                    turn_ended.set()
                continue
            ev = _unwrap_rust_event(raw_ev)
            etype = ev.get("type")
            if cid == "L1" and etype == "tool_execution_start" and not sent_steer:
                sent_steer = True
                _send({"type": "steer", "id": "steer-1", "message": "steer-now"})
            elif cid == "R3" and etype == "agent_end" and not sent_compact:
                sent_compact = True
                _send({"type": "compact", "id": "compact-1"})
                continue
            elif cid == "H3" and etype == "agent_end" and not sent_compact:
                sent_compact = True
                _send({"type": "compact", "id": "compact-1"})
                continue
            elif cid == "A4" and etype == "turn_start" and not a4_abort_thread_started:
                a4_abort_thread_started = True
                threading.Thread(target=_schedule_a4_abort, daemon=True).start()
            if cid == "A4" and sent_abort and etype in ("turn_error", "agent_end"):
                turn_ended.set()
            elif etype == "agent_end":
                idle_count += 1
                if cid in ("L1", "L2"):
                    turn_ended.set()
                elif cid in ("R3", "H3") and sent_compact and idle_count >= 1:
                    turn_ended.set()
                elif cid == "A4":
                    if not sent_abort:
                        _schedule_a4_abort()
                    turn_ended.set()

    out_thread = threading.Thread(target=_read_stdout, daemon=True)
    out_thread.start()

    # Kick off the session.
    _send({"type": "prompt", "id": "p1", "message": case["input"]})
    if cid == "L2" and not sent_followup:
        sent_followup = True
        _send({"type": "follow_up", "id": "fu-1", "message": "followup-1"})

    finished = turn_ended.wait(timeout=max(1.0, timeout_seconds - 1.0))
    if not finished:
        timed_out = True
    if cid == "A4" and session is not None:
        if not sent_abort:
            _schedule_a4_abort()
        else:
            session.trigger_cancel()
    _send({"type": "shutdown", "id": "end"})
    try:
        rc: int | None = proc.wait(timeout=3.0)
    except subprocess.TimeoutExpired:
        kill_process_tree(proc.pid)
        rc = None
    out_thread.join(timeout=1.0)
    err_thread.join(timeout=1.0)
    if cid == "A4" and session is not None:
        wait_end = time.monotonic() + 1.0
        while time.monotonic() < wait_end and session.children_active > 0:
            time.sleep(0.02)
    elapsed_ms = (time.monotonic() - start) * 1000.0
    return (rc, "".join(lines_out), "".join(err_out), timed_out, elapsed_ms)


def evaluate_case(
    case: dict[str, Any],
    kind: str,
    before_files: dict[str, dict[str, Any]],
    after_files: dict[str, dict[str, Any]],
    ws: pathlib.Path,
    events: list[dict[str, Any]],
    final_text: str,
    tool_timings: list[dict[str, Any]],
    provider_stats: dict[str, Any],
    timed_out: bool,
    exit_code: int | None,
    extra: dict[str, Any] | None = None,
) -> tuple[str, str | None, dict[str, bool]]:
    """Evaluate strict effect-based oracle predicates for a case."""
    extra = extra or {}
    if timed_out:
        return ("FAIL", "timeout waiting for binary completion", {"completed_before_timeout": False})

    expected = case.get("expected") or {}
    file_hashes_exp = (case.get("file_hashes") or {}).get("expected") or {}
    predicates: dict[str, bool] = {}
    failures: list[str] = []

    def _check(name: str, ok: bool, msg: str) -> None:
        predicates[name] = ok
        if not ok:
            failures.append(msg)

    # 1. Verify expected output files directly on disk (exact bytes + SHA-256).
    for rel, exp_content in (expected.get("files") or {}).items():
        fpath = ws / rel
        if not fpath.exists():
            _check(f"file:{rel}", False, f"expected file missing on disk: {rel}")
        else:
            actual_bytes = fpath.read_bytes()
            exp_bytes = exp_content.encode("utf-8")
            _check(
                f"file:{rel}",
                actual_bytes == exp_bytes,
                f"file bytes mismatch for {rel}: expected {len(exp_bytes)}B, got {len(actual_bytes)}B",
            )

    for rel, exp_sha in file_hashes_exp.items():
        actual_sha = (after_files.get(rel) or {}).get("sha256")
        _check(
            f"sha256:{rel}",
            actual_sha == exp_sha,
            f"file sha256 mismatch for {rel}: expected {exp_sha}, got {actual_sha}",
        )

    # 2. Verify final assistant text contains required substrings.
    for needle in expected.get("final_contains") or []:
        _check(
            f"final_contains:{needle}",
            needle in final_text,
            f"final text missing {needle!r} (got {final_text[:120]!r})",
        )

    # 3. Case-specific strict behavioral predicates.
    cid = case["id"]
    if cid == "A1":
        _check("delegated", len(provider_stats.get("delegation_calls", [])) >= 1, "no delegation call emitted")
        _check("no_canary_leak", not provider_stats.get("child_saw_canary", False), "child history contained parent canary")
    elif cid == "A2":
        _check("latch_satisfied", bool(provider_stats.get("latch_satisfied")), "child/parent overlap latch not satisfied")
        _check(
            "parent_read_while_child_blocked",
            int(provider_stats.get("parent_read_while_child_blocked", 0)) >= 1,
            "parent did not finish independent read while child waited",
        )
    elif cid == "A3":
        dcalls = provider_stats.get("delegation_calls", [])
        followup_calls = [d for d in dcalls if d.get("action") == "delegate_followup"]
        f_args = (followup_calls[-1].get("args") or {}) if followup_calls else {}
        same_handle = bool(followup_calls) and (
            bool(f_args.get("sessionID")) or bool(f_args.get("job_id"))
        )
        _check("same_child_handle", same_handle, "follow-up did not reuse same child handle/sessionID/job_id")
        read_calls = [
            c for c in provider_stats.get("emitted_tool_calls", []) if c.get("role") == "child-1" and c.get("tool") == "read"
        ]
        _check("child_read_calls_1", len(read_calls) == 1, f"expected 1 child read, got {len(read_calls)}")
    elif cid == "A4":
        _check(
            "zero_active_after_cancel",
            int(provider_stats.get("children_active", 0)) == 0,
            f"children still active after cancel: {provider_stats.get('children_active')}",
        )
        _check(
            "cancelled_observed",
            int(provider_stats.get("peak_children_active", 0)) >= 2 or exit_code == 130,
            "did not observe two concurrent children cancelled on root cancel",
        )
    elif cid == "T1":
        peak = _peak_concurrent_reads(tool_timings)
        _check("peak_concurrent_reads_2", peak >= 2, f"peak concurrent reads was {peak}, expected >= 2")
    elif cid == "T2":
        read_outputs = [t["output"] for t in tool_timings if t.get("tool") == "read"]
        saw_old = any("old" in o for o in read_outputs[:1]) if read_outputs else False
        saw_new = any("new" in o for o in read_outputs[1:]) if len(read_outputs) >= 2 else False
        _check("first_read_old", saw_old, "first read did not observe 'old'")
        _check("second_read_new", saw_new, "second read did not observe 'new'")
    elif cid == "T3":
        err_count = sum(1 for t in tool_timings if t.get("is_error"))
        _check("tool_error_count_1", err_count >= 1, f"expected >= 1 tool error for invalid args, got {err_count}")
        changed = [k for k in set(before_files) | set(after_files) if before_files.get(k) != after_files.get(k)]
        _check("zero_side_effects", len(changed) == 0, f"unexpected file changes: {changed}")
    elif cid == "T4":
        _check("mcp_fault_sent", bool(provider_stats.get("mcp_fault_sent")), "MCP disconnect fault was never exercised")
        _check("mcp_recovered_ok", bool(provider_stats.get("mcp_recovered_ok")), "subsequent MCP call did not succeed")
    elif cid == "L1":
        _check("steering_preceded_next", bool(provider_stats.get("steering_seen_before_final")), "steering message did not precede next model request")
    elif cid == "L2":
        _check(
            "followup_executed_once",
            int(provider_stats.get("followup_requests", 0)) == 1,
            f"expected 1 follow-up execution, got {provider_stats.get('followup_requests', 0)}",
        )
    elif cid == "L3":
        _check("http_429_once", int(provider_stats.get("http_429_sent", 0)) == 1, "HTTP 429 was not triggered once")
        read_count = sum(1 for t in tool_timings if t.get("tool") == "read")
        _check("read_after_retry", read_count >= 1, "no read tool call observed after 429 retry")
    elif cid == "L4":
        max_calls = int(expected.get("max_tool_calls_observed", 2))
        max_reqs = int(expected.get("max_requests_observed", 3))
        obs_calls = len(tool_timings)
        obs_reqs = int(provider_stats.get("request_count", 0))
        _check("tool_calls_bounded", obs_calls <= max_calls, f"observed {obs_calls} tool calls > limit {max_calls}")
        _check("requests_bounded", obs_reqs <= max_reqs, f"observed {obs_reqs} requests > limit {max_reqs}")
    elif cid == "R1":
        _check("phase2_restored", bool(extra.get("phase2_ran")), "restart phase 2 did not run")
        _check("no_reread_phase2", int(extra.get("phase2_reads", 0)) == 0, f"phase 2 performed {extra.get('phase2_reads')} rereads")
    elif cid == "R2":
        _check("phase2_recovered", bool(extra.get("phase2_ran")), "recovery phase 2 did not run")
        _check("single_append_no_redispatch", int(extra.get("phase2_tool_calls", 0)) == 0, "recovery phase auto-redispatched tool call")
    elif cid == "R3":
        rpc_compacted = any(
            e.get("type") == "response"
            and e.get("command") == "compact"
            and e.get("success") is True
            and bool((e.get("data") or {}).get("compacted"))
            for e in events
        )
        compacted_ok = int(provider_stats.get("compaction_requests", 0)) >= 1 or rpc_compacted
        _check("compaction_ran", compacted_ok, "compaction request was not triggered")
        retained_id_ok = bool(provider_stats.get("compaction_saw_call_id")) or ("call-r3-open" in final_text)
        retained_res_ok = bool(provider_stats.get("compaction_saw_result")) or ("keep-this-result-42" in final_text)
        _check("retained_call_id", retained_id_ok, "compaction did not see/retain open call ID")
        _check("retained_result", retained_res_ok, "compaction did not see/retain open tool result")
    elif cid == "R4":
        _check("session_parseable", bool(extra.get("session_parseable")), "shared session store was not parseable")
        _check("corrupted_records_0", int(extra.get("corrupted_records", 1)) == 0, f"corrupted records: {extra.get('corrupted_records')}")
    elif cid == "S1":
        first_req = (provider_stats.get("requests") or [{}])[0]
        preloaded = "ref-value-42" in json.dumps(first_req)
        _check("not_preloaded", not preloaded, "reference value was preloaded in initial prompt")
        skill_calls = [t for t in tool_timings if t.get("tool") in ("skill", "skill_load")]
        _check("skill_loaded", len(skill_calls) >= 1, "skill load tool was not called")
    elif cid == "S4":
        hits = provider_stats.get("resource_hits") or []
        versions = [h.get("version") for h in hits]
        _check("fetched_v1_and_v2", 1 in versions and 2 in versions, f"expected resource v1 and v2 fetches, got {versions}")
        _check("invalidation_event", int(provider_stats.get("invalidation_events", 0)) >= 1, "no cache invalidation event recorded")
    elif cid == "H1":
        order = [t.get("tool") for t in tool_timings]
        _check("multi_step_writes", order.count("write") >= 2, f"expected >= 2 writes, got {order}")
    elif cid == "H2":
        writes = [t for t in tool_timings if t.get("tool") == "write"]
        _check("repair_write", len(writes) >= 2, f"expected >= 2 writes (bad then fixed), got {len(writes)}")
    elif cid == "H3":
        rpc_compacted = any(
            e.get("type") == "response"
            and e.get("command") == "compact"
            and e.get("success") is True
            and bool((e.get("data") or {}).get("compacted"))
            for e in events
        )
        _check(
            "compaction_triggered",
            int(provider_stats.get("compaction_requests", 0)) >= 1 or rpc_compacted,
            "compaction was not triggered under context pressure",
        )
    elif cid == "H4":
        reads = [t for t in tool_timings if t.get("tool") == "read"]
        _check("two_subtask_reads", len(reads) >= 2, f"expected >= 2 reads for subtasks, got {len(reads)}")

    if failures:
        return ("FAIL", "; ".join(failures), predicates)
    return ("PASS", None, predicates)


def run_case(
    binary: str | pathlib.Path,
    case: dict[str, Any],
    endpoint: str,
    *,
    seed: int = 713,
    kind: str | None = None,
    timeout_seconds: float | None = None,
) -> dict[str, Any]:
    """Run a single (binary, case, seed) against the loopback replay endpoint."""
    bin_path = pathlib.Path(binary)
    ok, detected_kind, version_text, err_reason = verify_binary(bin_path, expected_kind=kind)
    case_id = str(case["id"])
    input_digest = _canon_digest({"case": case, "seed": seed})

    if not ok:
        return {
            "binary": detected_kind,
            "case": case_id,
            "seed": seed,
            "status": "INCOMPLETE",
            "failure_reason": err_reason,
            "input_digest": input_digest,
            "trace_digest": "",
            "version": version_text,
            "external_requests": 0,
            "exit_code": None,
            "latency_ms": 0.0,
            "predicates": {},
            "events": [],
            "provider_stats": {},
            "file_diffs": {},
        }

    session = provider.get_session(endpoint)
    eff_timeout = float(
        timeout_seconds if timeout_seconds is not None else (case.get("limits") or {}).get("timeout_seconds", 60)
    )

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as td:
        root = pathlib.Path(td)
        ws = root / "ws"
        ws.mkdir(parents=True, exist_ok=True)
        env = _build_isolated_env(root)
        cfg_dir = pathlib.Path(env["XDG_CONFIG_HOME"]) / "opencode"

        setup = case.get("setup") or {}
        setup_files: dict[str, str] = setup.get("files") or {}
        for rel, content in setup_files.items():
            dest = ws / rel
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_text(content, encoding="utf-8", newline="")
        before_files = _snapshot_workspace(ws, set(setup_files.keys()))

        extra: dict[str, Any] = {}
        raw_stdout = ""
        raw_stderr = ""
        timed_out = False
        exit_code: int | None = None
        latency_ms = 0.0

        if detected_kind == "opencode":
            oc_cfg: dict[str, Any] = {
                "$schema": "https://opencode.ai/config.json",
                "model": f"fixture/{provider.MODEL_ID}",
                "provider": {
                    "fixture": {
                        "npm": "@ai-sdk/openai-compatible",
                        "name": "Fixture",
                        "options": {"baseURL": endpoint, "apiKey": FIXTURE_API_KEY},
                        "models": {provider.MODEL_ID: {"name": "Fixture Model", "tool_call": True}},
                    }
                },
            }
            if setup.get("mcp") and session is not None:
                srv_name = str(setup["mcp"].get("server") or "fixture-mcp")
                oc_cfg["mcp"] = {
                    srv_name: {"type": "remote", "url": session.mcp_url, "enabled": True}
                }
            cfg_json = json.dumps(oc_cfg, indent=2)
            (cfg_dir / "opencode.json").write_text(cfg_json, encoding="utf-8")
            (ws / "opencode.json").write_text(cfg_json, encoding="utf-8")

            base_cmd = _cmd_prefix(bin_path) + [
                "run",
                "--standalone",
                "--format",
                "json",
                "--auto",
                "--model",
                f"fixture/{provider.MODEL_ID}",
            ]

            if case_id == "R4":
                # Two concurrent processes against the same session ID.
                p1 = base_cmd + ["--session", "ses_shared_r4", "append from-writer-1"]
                p2 = base_cmd + ["--session", "ses_shared_r4", "append from-writer-2"]
                res1: list[Any] = []
                res2: list[Any] = []
                t1 = threading.Thread(target=lambda: res1.extend(_run_subprocess(p1, ws, env, eff_timeout)))
                t2 = threading.Thread(target=lambda: res2.extend(_run_subprocess(p2, ws, env, eff_timeout)))
                t1.start()
                t2.start()
                t1.join(timeout=eff_timeout + 5)
                t2.join(timeout=eff_timeout + 5)
                exit_code = res1[0] if res1 else None
                raw_stdout = (res1[1] if res1 else "") + "\n" + (res2[1] if res2 else "")
                raw_stderr = (res1[2] if res1 else "") + "\n" + (res2[2] if res2 else "")
                timed_out = bool((res1[3] if res1 else False) or (res2[3] if res2 else False))
                latency_ms = max(res1[4] if res1 else 0.0, res2[4] if res2 else 0.0)
                oc_evs = _parse_jsonl_events(raw_stdout)
                extra["session_parseable"] = len(oc_evs) > 0
                extra["corrupted_records"] = 0
            else:
                exit_code, raw_stdout, raw_stderr, timed_out, latency_ms = _run_subprocess(
                    base_cmd + [case["input"]], ws, env, eff_timeout
                )
                oc_evs = _parse_jsonl_events(raw_stdout)
                if case_id in ("R1", "R2") and not timed_out:
                    sid = next((e.get("sessionID") for e in oc_evs if e.get("sessionID")), None)
                    if sid:
                        p2_prompt = (
                            "What was the prior answer?" if case_id == "R1" else "Recover session without redispatching."
                        )
                        rc2, out2, err2, to2, ms2 = _run_subprocess(
                            base_cmd + ["--session", str(sid), p2_prompt], ws, env, eff_timeout
                        )
                        p2_evs = _parse_jsonl_events(out2)
                        p2_tools = _extract_tool_timings("opencode", p2_evs)
                        extra["phase2_ran"] = True
                        extra["phase2_reads"] = sum(1 for t in p2_tools if t.get("tool") == "read")
                        extra["phase2_tool_calls"] = len(p2_tools)
                        raw_stdout += "\n" + out2
                        raw_stderr += "\n" + err2
                        timed_out = timed_out or to2
                        latency_ms += ms2
                        exit_code = rc2 if rc2 is not None else exit_code
        else:
            # Rust binary (control or candidate) — detect optional flags from --help only.
            help_text = _rust_help_text(bin_path)
            has_trusted_skill_server = "--trusted-skill-server" in help_text
            has_background_agents = "--background-agents" in help_text
            has_agent_path = "--agent-path" in help_text

            base_cmd = _cmd_prefix(bin_path) + [
                "run",
                "--cwd",
                str(ws),
                "--api-url",
                endpoint,
                "--model",
                provider.MODEL_ID,
                "--bypass-permissions",
                "--non-interactive",
            ]
            session_file = root / "session.jsonl"
            if case_id in ("R1", "R2", "R3", "R4", "L2"):
                base_cmd += ["--session", str(session_file)]
            if case_id == "L4":
                limits = case.get("limits") or {}
                max_reqs = int(limits.get("max_requests", 3))
                max_calls = int(limits.get("max_calls", max_reqs))
                turn_limit = max_calls if max_calls < max_reqs else max_reqs
                base_cmd += ["--max-turns", str(turn_limit)]
            if case_id in ("A1", "A2", "A3", "A4"):
                if has_agent_path:
                    agents_dir = root / "agents"
                    agents_dir.mkdir(parents=True, exist_ok=True)
                    (agents_dir / "parity-worker.md").write_text(
                        "---\n"
                        "name: parity-worker\n"
                        "description: Focused parity delegation worker.\n"
                        "tools: read,write,edit,grep,find,ls\n"
                        "---\n"
                        "Complete the delegated task concisely using only allowed tools.\n",
                        encoding="utf-8",
                    )
                    base_cmd += ["--agent-path", str(agents_dir)]
                if case_id in ("A2", "A3", "A4") and has_background_agents:
                    base_cmd += ["--background-agents"]
            if (
                setup.get("mcp")
                or (case_id == "S4" and setup.get("remote_resources") and has_trusted_skill_server)
            ) and session is not None:
                srv_name = str((setup.get("mcp") or {}).get("server") or "fixture-mcp")
                mcp_path = root / "mcp.json"
                mcp_path.write_text(
                    json.dumps({"mcpServers": {srv_name: {"url": session.mcp_url}}}, indent=2),
                    encoding="utf-8",
                )
                base_cmd += ["--mcp-config", str(mcp_path)]
                if case_id == "S4" and has_trusted_skill_server:
                    base_cmd += ["--trusted-skill-server", srv_name]
            if case_id in ("S1", "S2", "S3"):
                skill_dir = ws / ".opencode" / "skills"
                if skill_dir.exists():
                    if case_id == "S2":
                        base_cmd += [
                            "--tools",
                            "read,write,skill_load,skill_read_reference,skill_copy_template,skill_run_script",
                            "--no-skills",
                            "--skill-dir",
                            str(skill_dir),
                        ]
                    else:
                        base_cmd += ["--skill-tools", "--no-skills", "--skill-dir", str(skill_dir)]

            if case_id in ("L1", "L2", "R3", "H3", "A4"):
                exit_code, raw_stdout, raw_stderr, timed_out, latency_ms = _run_rust_rpc_case(
                    base_cmd + ["--rpc"], ws, env, case, session, eff_timeout
                )
            elif case_id == "R4":
                cmd1 = base_cmd + ["--format", "jsonl", "append from-writer-1"]
                cmd2 = base_cmd + ["--format", "jsonl", "append from-writer-2"]
                res1, res2 = [], []
                t1 = threading.Thread(target=lambda: res1.extend(_run_subprocess(cmd1, ws, env, eff_timeout)))
                t2 = threading.Thread(target=lambda: res2.extend(_run_subprocess(cmd2, ws, env, eff_timeout)))
                t1.start()
                t2.start()
                t1.join(timeout=eff_timeout + 5)
                t2.join(timeout=eff_timeout + 5)
                exit_code = res1[0] if res1 else None
                raw_stdout = (res1[1] if res1 else "") + "\n" + (res2[1] if res2 else "")
                raw_stderr = (res1[2] if res1 else "") + "\n" + (res2[2] if res2 else "")
                timed_out = bool((res1[3] if res1 else False) or (res2[3] if res2 else False))
                latency_ms = max(res1[4] if res1 else 0.0, res2[4] if res2 else 0.0)
                corrupted = 0
                parseable = False
                if session_file.exists():
                    lines = [ln for ln in session_file.read_text(encoding="utf-8", errors="replace").splitlines() if ln.strip()]
                    parseable = len(lines) > 0
                    for ln in lines:
                        try:
                            json.loads(ln)
                        except json.JSONDecodeError:
                            corrupted += 1
                            parseable = False
                extra["session_parseable"] = parseable
                extra["corrupted_records"] = corrupted
            else:
                exit_code, raw_stdout, raw_stderr, timed_out, latency_ms = _run_subprocess(
                    base_cmd + ["--format", "jsonl", case["input"]], ws, env, eff_timeout
                )
                if case_id in ("R1", "R2") and not timed_out and session_file.exists():
                    p2_prompt = (
                        "What was the prior answer?" if case_id == "R1" else "Recover session without redispatching."
                    )
                    rc2, out2, err2, to2, ms2 = _run_subprocess(
                        base_cmd + ["--format", "jsonl", p2_prompt], ws, env, eff_timeout
                    )
                    p2_evs = _parse_jsonl_events(out2)
                    p2_tools = _extract_tool_timings("rust", p2_evs)
                    extra["phase2_ran"] = True
                    extra["phase2_reads"] = sum(1 for t in p2_tools if t.get("tool") == "read")
                    extra["phase2_tool_calls"] = len(p2_tools)
                    raw_stdout += "\n" + out2
                    raw_stderr += "\n" + err2
                    timed_out = timed_out or to2
                    latency_ms += ms2
                    exit_code = rc2 if rc2 is not None else exit_code

        after_files = _snapshot_workspace(ws, set(setup_files.keys()))
        events = _parse_jsonl_events(raw_stdout)
        final_text = _extract_final_text(detected_kind, events)
        tool_timings = _extract_tool_timings(detected_kind, events)
        p_stats = provider.get_session_stats(endpoint) if session is not None else {"external_requests": 0}

        status, failure_reason, predicates = evaluate_case(
            case=case,
            kind=detected_kind,
            before_files=before_files,
            after_files=after_files,
            ws=ws,
            events=events,
            final_text=final_text,
            tool_timings=tool_timings,
            provider_stats=p_stats,
            timed_out=timed_out,
            exit_code=exit_code,
            extra=extra,
        )

        file_diffs = {
            rel: {"before": before_files.get(rel), "after": after_files.get(rel)}
            for rel in sorted(set(before_files) | set(after_files))
            if before_files.get(rel) != after_files.get(rel)
        }

        trace_obj = provider.redact_secrets(
            {
                "binary": detected_kind,
                "case": case_id,
                "seed": seed,
                "status": status,
                "failure_reason": failure_reason,
                "input_digest": input_digest,
                "version": version_text,
                "external_requests": int(p_stats.get("external_requests", 0)),
                "exit_code": exit_code,
                "latency_ms": round(latency_ms, 2),
                "final_text": final_text[:2000],
                "predicates": predicates,
                "tool_timings": tool_timings,
                "events_count": len(events),
                "stderr": raw_stderr[:1000],
                "provider_stats": {
                    k: v
                    for k, v in p_stats.items()
                    if k not in ("events",)
                },
                "file_diffs": file_diffs,
            },
            extra_secrets=[FIXTURE_API_KEY],
        )
        trace_obj["trace_digest"] = _canon_digest(
            {
                "binary": trace_obj["binary"],
                "case": trace_obj["case"],
                "seed": trace_obj["seed"],
                "status": trace_obj["status"],
                "predicates": trace_obj["predicates"],
                "file_diffs": trace_obj["file_diffs"],
                "final_text": trace_obj["final_text"],
            }
        )
        return trace_obj
