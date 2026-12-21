"""Binary adapters, isolated workspace execution, and strict effect-based oracles."""

from __future__ import annotations

import hashlib
import json
import os
import pathlib
import secrets
import signal
import subprocess
import sys
import tempfile
import threading
import time
from typing import Any

import provider
import score
import worker_receipt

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
        if p.is_symlink() or not p.is_file():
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


def inspect_recovery(events: list[dict[str, Any]], before: Any, after: Any) -> dict[str, Any]:
    """Inspect native persisted JSONL snapshots and prove a recovery transition.

    ``before`` and ``after`` are raw JSONL strings or lists of decoded records. The
    stdout event stream is intentionally not used as proof of persisted state.
    """
    def records(value: Any) -> list[dict[str, Any]]:
        if isinstance(value, list):
            return [x for x in value if isinstance(x, dict)]
        if not isinstance(value, str):
            return []
        out: list[dict[str, Any]] = []
        for line in value.splitlines():
            try:
                item = json.loads(line)
            except (TypeError, json.JSONDecodeError):
                return []
            if isinstance(item, dict):
                out.append(item)
        return out

    old, new = records(before), records(after)
    old_messages = [r.get("message", {}) for r in old if r.get("recordType") == "message"]
    new_messages = [r.get("message", {}) for r in new if r.get("recordType") == "message"]
    if not old_messages:
        old_messages = [r for r in old if (isinstance(r.get("info"), dict) and r["info"].get("role")) or r.get("type") in ("user", "assistant", "tool")]
    if not new_messages:
        new_messages = [r for r in new if (isinstance(r.get("info"), dict) and r["info"].get("role")) or r.get("type") in ("user", "assistant", "tool")]
    old_text = json.dumps(old_messages, ensure_ascii=False)
    new_text = json.dumps(new_messages, ensure_ascii=False)
    old_journal = [r for r in old if r.get("recordType") in ("tool_intent", "tool_result")]
    new_journal = [r for r in new if r.get("recordType") in ("tool_intent", "tool_result")]
    def msg_role(message: dict[str, Any]) -> str | None:
        info = message.get("info")
        return str(message.get("role") or message.get("type") or (info.get("role") if isinstance(info, dict) else "") or "") or None

    def msg_parts(message: dict[str, Any]) -> list[dict[str, Any]]:
        parts = message.get("parts")
        if not isinstance(parts, list) and isinstance(message.get("message"), dict):
            parts = message["message"].get("parts")
        if not isinstance(parts, list):
            parts = message.get("content")
        return [p for p in (parts or []) if isinstance(p, dict)] if isinstance(parts, list) else []

    persisted_tools = [m for m in new_messages if msg_role(m) == "tool"]
    persisted_tools.extend(
        p for m in new_messages for p in msg_parts(m)
        if p.get("type") == "tool" and isinstance(p.get("state"), dict)
    )
    persisted_call_ids = [
        item.get("toolCallId") or item.get("tool_call_id") or item.get("callID") or item.get("call_id") or item.get("id")
        or ((item.get("info") or {}).get("toolCallId") if isinstance(item.get("info"), dict) else None)
        or ((item.get("info") or {}).get("tool_call_id") if isinstance(item.get("info"), dict) else None)
        for item in persisted_tools
    ]
    persisted_tool_success_ids = []
    for message in new_messages:
        for part in msg_parts(message):
            if part.get("type") != "tool":
                continue
            state = part.get("state") if isinstance(part.get("state"), dict) else {}
            metadata = state.get("metadata") if isinstance(state.get("metadata"), dict) else {}
            if state.get("status") == "completed" and metadata.get("exit") == 0:
                persisted_tool_success_ids.append(part.get("id") or part.get("callID") or part.get("call_id"))
    return {
        "before_parseable": bool(old),
        "after_parseable": bool(new),
        "message_records_before": len(old_messages),
        "message_records_after": len(new_messages),
        "prior_messages_preserved": bool(old_messages) and all(
            str(m.get("id")) in new_text if m.get("id") else json.dumps(m, ensure_ascii=False) in new_text
            for m in old_messages
        ),
        "journal_before": old_journal,
        "journal_after": new_journal,
        "persisted_tool_message_count": len(persisted_tools),
        "persisted_tool_call_ids": persisted_call_ids,
        "persisted_tool_success_ids": persisted_tool_success_ids,
        "record_shapes": [
            {
                "keys": sorted(m.keys()),
                "info_keys": sorted(m.get("info", {}).keys()) if isinstance(m.get("info"), dict) else [],
                "info_role": m.get("info", {}).get("role") if isinstance(m.get("info"), dict) else None,
                "parts": [
                    {"keys": sorted(p.keys()), "type": p.get("type"), "callID": p.get("callID"),
                     "state_keys": sorted(p.get("state", {}).keys()) if isinstance(p.get("state"), dict) else []}
                    for p in msg_parts(m)
                ],
            }
            for m in new_messages
        ],
        "events": events,
    }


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


def _extract_control_actions(kind: str, events: list[dict[str, Any]]) -> list[str]:
    """Return accepted native control commands from runtime or server receipts."""
    actions: list[str] = []
    allowed = {"prompt", "steer", "follow_up", "compact", "abort"}
    for raw in events:
        ev = raw if kind == "opencode" else _unwrap_rust_event(raw)
        if ev.get("type") != "response" or ev.get("success") is not True:
            continue
        command = ev.get("command")
        if command in allowed:
            actions.append("stop" if command == "abort" else str(command))
    return actions


def ordered_effects(events: list[dict], required: tuple[str, ...]) -> bool:
    """Check that named causal effects occur in order, ignoring unrelated events."""
    if not required:
        return True
    next_index = 0
    for event in events:
        if not isinstance(event, dict):
            continue
        name = event.get("kind") or event.get("type") or event.get("event")
        if name == required[next_index]:
            next_index += 1
            if next_index == len(required):
                return True
    return False


def verify_harness_effects(case_id: str, events: list[dict], files: dict) -> list[str]:
    """Return causal harness violations from provider events and observed files."""
    errors: list[str] = []
    if case_id == "H2":
        validations = [event for event in events if event.get("kind") == "harness_validation"]
        if len(validations) != 2:
            errors.append("H2 requires exactly two deterministic validation receipts")
        elif not (validations[0].get("passed") is False and validations[1].get("passed") is True):
            errors.append("H2 requires failed validation followed by successful revalidation")
        elif validations[0].get("call_id") == validations[1].get("call_id"):
            errors.append("H2 correction must be a distinct write after validation failure")
    elif case_id == "H4":
        delegations = {event.get("role") for event in events if event.get("kind") == "child_delegated"}
        reads = [event for event in events if event.get("kind") == "child_source_read"]
        delivered = {event.get("part") for event in events if event.get("kind") == "child_result_delivered"}
        if delegations != {"child-1", "child-2"}:
            errors.append("H4 requires two distinct child contexts")
        if not any(e.get("role") == "child-1" and e.get("path") == "part_a.txt" and "partA=19" in e.get("value", "") for e in reads):
            errors.append("H4 child-1 did not read and return part_a.txt")
        if not any(e.get("role") == "child-2" and e.get("path") == "part_b.txt" and "partB=23" in e.get("value", "") for e in reads):
            errors.append("H4 child-2 did not read and return part_b.txt")
        if delivered != {"part_a", "part_b"}:
            errors.append("H4 parent did not receive both child results")
    return errors


def _harness_event_view(stats: dict) -> list[dict]:
    """Normalize fixture receipts and context records into the causal event view."""
    events = list(stats.get("events") or [])
    existing = {event.get("kind") for event in events if isinstance(event, dict)}
    if "harness_validation" not in existing:
        events.extend({"kind": "harness_validation", **item} for item in stats.get("harness_validations", []))
    if "child_delegated" not in existing:
        events.extend({"kind": "child_delegated", "role": item.get("target")} for item in stats.get("delegation_calls", []))
    if "child_source_read" not in existing:
        for role, reads in (stats.get("child_source_reads") or {}).items():
            events.extend({"kind": "child_source_read", "role": role, "path": path, "value": value} for path, value in reads.items())
    if "child_result_delivered" not in existing:
        for part, value in (stats.get("child_results_delivered") or {}).items():
            events.append({"kind": "child_result_delivered", "part": part, "value": value})
    return events


def _parallel_read_barrier(events: list[dict], required_ids: set[str]) -> bool:
    """Require two native read starts before the first native read completion."""
    if len(required_ids) < 2:
        return False
    started: set[str] = set()
    first_completion_seen = False
    for raw in events:
        if not isinstance(raw, dict):
            continue
        ev = raw.get("event") if raw.get("type") == "event" and isinstance(raw.get("event"), dict) else raw
        etype = str(ev.get("type") or "")
        props = ev.get("properties") if isinstance(ev.get("properties"), dict) else ev.get("data")
        if not isinstance(props, dict):
            props = ev
        if etype in ("tool_execution_start", "session.tool.called"):
            call_id = str(ev.get("toolCallId") or props.get("id") or "")
            if call_id in required_ids and not first_completion_seen:
                started.add(call_id)
        elif etype in ("tool_execution_end", "session.tool.completed", "session.tool.success", "session.tool.error"):
            call_id = str(ev.get("toolCallId") or props.get("id") or "")
            if call_id in required_ids:
                first_completion_seen = True
                if started == required_ids:
                    return True
    return False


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
    abort_accepted = threading.Event()
    a4_abort_thread_started = False
    turn_ended = threading.Event()
    idle_count = 0

    def _schedule_a4_abort() -> None:
        nonlocal sent_abort
        if session is not None and session.root_waiting.wait(min(8.0, timeout_seconds)) and session.trigger_cancel():
            sent_abort = True
            _send({"type": "abort", "id": "abort-1"})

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
            if (
                cid == "A4"
                and raw_ev.get("type") == "response"
                and raw_ev.get("id") == "abort-1"
                and raw_ev.get("success") is True
            ):
                abort_accepted.set()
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
    if cid == "A4" and session is not None and abort_accepted.is_set():
        # Collect disconnects before shutdown can close any still-running worker sockets.
        wait_end = min(start + timeout_seconds, time.monotonic() + 8.5)
        while time.monotonic() < wait_end and (session.children_active or not session.root_provider_disconnected):
            time.sleep(0.01)
        if session.children_active or not session.root_provider_disconnected:
            timed_out = True
    _send({"type": "shutdown", "id": "end"})
    try:
        rc: int | None = proc.wait(timeout=3.0)
    except subprocess.TimeoutExpired:
        kill_process_tree(proc.pid)
        rc = None
    out_thread.join(timeout=1.0)
    err_thread.join(timeout=1.0)
    elapsed_ms = (time.monotonic() - start) * 1000.0
    return (rc, "".join(lines_out), "".join(err_out), timed_out, elapsed_ms)


def _detect_limit_stop(kind: str, events: list[dict[str, Any]], stderr: str = "") -> bool:
    """Return True iff native events or stderr prove execution halted at a configured step/turn limit."""
    limit_event_types = {"turn_limit", "max_turns", "limit_reached", "budget_exhausted", "step_limit"}
    limit_markers = ("max turns", "max-turns", "turn limit", "step limit", "limit reached", "budget exhausted")
    for raw_ev in events:
        ev = raw_ev if kind == "opencode" else _unwrap_rust_event(raw_ev)
        etype = str(ev.get("type") or "").lower()
        if etype in limit_event_types:
            return True
        stop_reason = str(ev.get("stopReason") or ev.get("stop_reason") or ev.get("reason") or "").lower()
        if stop_reason in limit_event_types or any(m in stop_reason for m in limit_markers):
            return True
        if etype in ("turn_error", "error", "agent_end"):
            txt = json.dumps(ev, ensure_ascii=False).lower()
            if any(m in txt for m in limit_markers):
                return True
    low_err = (stderr or "").lower()
    if any(m in low_err for m in limit_markers):
        return True
    return False


def _detect_lock_rejection(raw_stdout: str, raw_stderr: str, exit_codes: list[int | None]) -> bool:
    """Return True iff a competing writer explicitly exited nonzero due to session lock contention."""
    if not any(rc is not None and rc != 0 for rc in exit_codes):
        return False
    combined = ((raw_stdout or "") + "\n" + (raw_stderr or "")).lower()
    markers = ("lock", "already locked", "busy", "in use", "session locked", "contention")
    return any(m in combined for m in markers)


def _detect_cancel_event(kind: str, events: list[dict[str, Any]]) -> bool:
    """Return True iff native events record an explicit abort/cancellation."""
    for raw_ev in events:
        if raw_ev.get("type") == "response" and raw_ev.get("command") == "abort":
            return True
        ev = raw_ev if kind == "opencode" else _unwrap_rust_event(raw_ev)
        etype = str(ev.get("type") or "").lower()
        if etype in ("abort", "aborted", "cancelled", "canceled"):
            return True
        reason = str(ev.get("reason") or ev.get("stopReason") or ev.get("error") or "").lower()
        if "abort" in reason or "cancel" in reason:
            return True
    return False


def _approved_s3_call(kind: str, events: list[dict], timings: list[dict], stats: dict) -> bool:
    """Require one successfully completed native invocation of the approved script."""
    calls = stats.get("emitted_tool_calls") or []
    if len(calls) != 1 or len(timings) != 1:
        return False
    call, timing = calls[0], timings[0]
    if (not call.get("id") or call["id"] != timing.get("id") or call.get("role") != "parent"
            or call.get("tool") != timing.get("tool") or timing.get("status") != "completed"
            or timing.get("is_error") is not False):
        return False
    if kind == "opencode":
        command = f'"{sys.executable}" ".opencode/skills/gen/scripts/emit.py"'
        if call["tool"] == "shell" and sys.platform == "win32":
            command = "& " + command
        return call["tool"] in {"shell", "bash"} and call.get("args") == {"command": command}
    args = {"skill": "gen", "script": "scripts/emit.py", "path": "fixture.txt"}
    if call["tool"] != "skill_run_script" or call.get("args") != args:
        return False
    starts = [event for raw in events if (event := _unwrap_rust_event(raw)).get("type") == "tool_execution_start"]
    if (len(starts) != 1 or starts[0].get("toolCallId") != call["id"]
            or starts[0].get("toolName") != call["tool"] or starts[0].get("args") != args):
        return False
    try:
        result = json.loads(timing["output"])
    except (KeyError, TypeError, ValueError):
        return False
    return (isinstance(result, dict) and result.get("details") == worker_receipt.expected_output()
            and result["details"].get("valid") is True)


def build_evidence_record(
    *,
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
    seed: int = 713,
    run_id: str = "",
    binary_sha256: str = "",
    input_digest: str = "",
    protocol_digest: str = "",
    latency_ms: float = 0.0,
    timeout_seconds: float | None = None,
    raw_stderr: str = "",
) -> tuple[dict[str, Any], dict[str, bool]]:
    """Build a canonical evidence record and per-predicate map from runtime telemetry."""
    extra = extra or {}
    cid = str(case["id"])
    expected = case.get("expected") or {}
    file_hashes_exp = (case.get("file_hashes") or {}).get("expected") or {}
    req_ev = case.get("required_evidence") or {}
    start_event = str(req_ev.get("start_event") or "native_start")
    collector_crashed = bool(extra.get("collector_crashed"))
    eff_timeout = float(
        timeout_seconds if timeout_seconds is not None else (case.get("limits") or {}).get("timeout_seconds", 60)
    )

    predicates: dict[str, bool] = {}
    evidence_events: list[dict[str, Any]] = []
    effects: dict[str, Any] = {}
    seq = 0

    def _emit(source: str, ev_kind: str, *, session: str = "root", turn: int = 1, op: str = "", payload: Any = None) -> None:
        nonlocal seq
        evidence_events.append(
            score.make_evidence_event(
                seq,
                source,
                ev_kind,
                session=session,
                turn=turn,
                operation=op or ev_kind,
                payload=payload,
            )
        )
        seq += 1

    # Positive native start event is emitted ONLY if raw native JSONL events exist.
    has_native_events = bool(events) and not collector_crashed
    if has_native_events:
        _emit("native", start_event, session="root", turn=0, op="native_events_observed", payload={"count": len(events)})

    # 1. Verify expected output files directly on disk (exact bytes + SHA-256).
    all_expected_files_ok = True
    verified_files: dict[str, dict[str, Any]] = {}
    for rel, exp_content in (expected.get("files") or {}).items():
        fpath = ws / rel
        if fpath.is_symlink() or not fpath.is_file():
            predicates[f"file:{rel}"] = False
            all_expected_files_ok = False
        else:
            actual_bytes = fpath.read_bytes()
            exp_bytes = exp_content.encode("utf-8")
            ok = actual_bytes == exp_bytes
            predicates[f"file:{rel}"] = ok
            if not ok:
                all_expected_files_ok = False

    for rel, exp_sha in file_hashes_exp.items():
        actual_info = after_files.get(rel) or {}
        actual_sha = actual_info.get("sha256")
        if actual_sha is None and not (ws / rel).is_symlink() and (ws / rel).is_file():
            actual_sha = _sha256_file(ws / rel)
        ok = actual_sha == exp_sha
        predicates[f"sha256:{rel}"] = ok
        if actual_sha is not None:
            verified_files[rel] = {"sha256": actual_sha, "size": actual_info.get("size")}
        if not ok:
            all_expected_files_ok = False

    if verified_files:
        effects["files"] = verified_files

    # 2. Final assistant text checks.
    needles = expected.get("final_contains") or []
    for needle in needles:
        predicates[f"final_contains:{needle}"] = needle in final_text
    if final_text:
        effects["final_text"] = final_text[:2000]

    # 3. Case-specific evidence extraction & predicate computation.
    exit_reason: str | None = None
    has_file_effect = bool(file_hashes_exp) and all_expected_files_ok and has_native_events

    if has_native_events:
        if cid == "A1":
            d_calls = len(provider_stats.get("delegation_calls", []))
            saw_canary = bool(provider_stats.get("child_saw_canary", False))
            child_reads = [
                c for c in provider_stats.get("emitted_tool_calls", [])
                if c.get("role") == "child-1" and c.get("tool") == "read"
                and (c.get("args") or {}).get("path") == "value.txt"
            ]
            recalled_value = "42" in final_text
            predicates["delegated"] = d_calls >= 1
            predicates["child_read_exactly_once"] = len(child_reads) == 1
            predicates["child_recalled_value"] = recalled_value
            predicates["no_canary_leak"] = not saw_canary
            effects["delegation_calls"] = d_calls
            effects["child_read_calls"] = len(child_reads)
            effects["child_recalled_value"] = recalled_value
            effects["child_saw_canary"] = saw_canary
            if d_calls >= 1:
                _emit("native", "delegation_call", op="delegate", payload={"count": d_calls})
                if len(child_reads) == 1:
                    _emit("native", "child_read", session="child-1", op="read")
                if not saw_canary:
                    _emit("native", "canary_check", session="child-1", op="no_canary", payload={"child_saw_canary": False})
        elif cid == "A2":
            raw_provider_events = provider_stats.get("events", [])
            causal_events: list[dict[str, str]] = []
            for event in raw_provider_events if isinstance(raw_provider_events, list) else []:
                if not isinstance(event, dict):
                    continue
                kind = event.get("kind")
                if kind == "child_entered_latch":
                    causal_events.append({"kind": "child_blocked_latch"})
                elif kind == "parent_read_released_child":
                    causal_events.append({"kind": "parent_read_while_blocked"})
                elif kind == "child_exited_latch" and event.get("released") is True:
                    causal_events.append({"kind": "child_released"})
            latch_ok = bool(provider_stats.get("latch_satisfied")) and ordered_effects(
                causal_events, ("child_blocked_latch", "parent_read_while_blocked", "child_released")
            )
            parent_reads = int(provider_stats.get("parent_read_while_child_blocked", 0))
            predicates["latch_satisfied"] = latch_ok
            predicates["parent_read_while_child_blocked"] = parent_reads >= 1
            effects["latch_satisfied"] = latch_ok
            effects["parent_read_while_child_blocked"] = parent_reads
            if latch_ok:
                _emit("native", "child_blocked_latch", session="child-1", op="latch_wait")
            if parent_reads >= 1:
                _emit("native", "parent_read_while_blocked", op="read", payload={"count": parent_reads})
            if latch_ok:
                _emit("native", "child_released_after_parent_read", op="latch_release")
        elif cid == "A3":
            dcalls = provider_stats.get("delegation_calls", [])
            followup_calls = [d for d in dcalls if d.get("action") == "delegate_followup"]
            f_args = (followup_calls[-1].get("args") or {}) if followup_calls else {}
            handle = str(f_args.get("sessionID") or f_args.get("job_id") or "")
            issued_handles = set(provider_stats.get("child_session_ids", {}).values()) | set(provider_stats.get("child_job_ids", {}).values())
            same_handle = bool(handle) and handle in issued_handles
            read_calls = [
                c for c in provider_stats.get("emitted_tool_calls", []) if c.get("role") == "child-1" and c.get("tool") == "read"
            ]
            predicates["same_child_handle"] = same_handle
            predicates["child_read_calls_1"] = len(read_calls) == 1
            predicates["child_recalled_42"] = "42" in final_text
            effects["same_child_handle"] = same_handle
            effects["child_read_calls"] = len(read_calls)
            effects["child_recalled_42"] = "42" in final_text
            if len(read_calls) == 1:
                _emit("native", "child_read", session="child-1", op="read")
            if same_handle:
                _emit("native", "delegate_followup_same_handle", op="delegate_followup", payload=f_args)
            if "42" in final_text:
                _emit("native", "child_recalled_value", session="child-1", op="recall", payload={"value": "42"})
        elif cid == "A4":
            active_now = int(provider_stats.get("children_active", 0))
            peak_active = int(provider_stats.get("peak_children_active", 0))
            root_stop_accepted = bool(
                extra.get("cancel_triggered")
                and provider_stats.get("root_provider_disconnected") is True
            )
            started_children = set(provider_stats.get("child_started_ids", []))
            terminal_children = set(provider_stats.get("child_terminal_ids", []))
            timeout_children = set(provider_stats.get("child_timeout_ids", []))
            no_late_requests = int(provider_stats.get("a4_late_requests", 0)) == 0 and before_files == after_files
            native_terminal = set(extra.get("native_cancelled_children", []))
            cancelled_children = len(started_children) == 2 and terminal_children == started_children == native_terminal and not timeout_children
            effects["native_cancelled_children"] = sorted(native_terminal)
            effects["workspace_unchanged"] = before_files == after_files
            predicates["zero_active_after_cancel"] = active_now == 0
            predicates["cancelled_observed"] = peak_active >= 2 and root_stop_accepted and cancelled_children and no_late_requests
            effects["children_active"] = active_now
            effects["peak_children_active"] = peak_active
            effects["cancel_triggered"] = root_stop_accepted
            effects["child_started_ids"] = sorted(started_children)
            effects["child_terminal_ids"] = sorted(terminal_children)
            effects["child_timeout_ids"] = sorted(timeout_children)
            effects["a4_late_requests"] = int(provider_stats.get("a4_late_requests", 0))
            predicates["all_started_children_terminal"] = cancelled_children
            predicates["no_late_mutation"] = no_late_requests
            if peak_active >= 2:
                _emit("native", "concurrent_children_started", op="spawn", payload={"peak": peak_active})
            if root_stop_accepted:
                _emit("runner", "cancel_root", op="cancel_root")
            if peak_active >= 2 and active_now == 0 and root_stop_accepted and cancelled_children and no_late_requests:
                _emit("native", "two_child_ids_terminal", op="child_terminal", payload={"ids": sorted(terminal_children)})
                _emit("native", "no_late_mutation", op="mutation_guard", payload={"late_requests": 0})
                _emit("native", "children_cancelled", turn=2, op="children_cancelled", payload={"active": 0, "ids": sorted(terminal_children)})
        elif cid == "T1":
            expected_ids = {
                str(call.get("id")) for call in provider_stats.get("emitted_tool_calls", [])
                if call.get("role") == "parent" and call.get("tool") == "read" and call.get("id")
            }
            overlap_proven = _parallel_read_barrier(events, expected_ids)
            peak = 2 if overlap_proven else 0
            predicates["peak_concurrent_reads_2"] = peak >= 2
            predicates["both_reads_started_before_release"] = overlap_proven
            effects["peak_concurrent_reads"] = peak
            effects["parallel_read_ids"] = sorted(expected_ids)
            if peak >= 2:
                _emit("native", "parallel_reads_overlap", op="read_batch", payload={"peak": peak})
        elif cid == "T2":
            read_outputs = [t["output"] for t in tool_timings if t.get("tool") == "read"]
            saw_old = any("old" in o for o in read_outputs[:1]) if read_outputs else False
            saw_new = any("new" in o for o in read_outputs[1:]) if len(read_outputs) >= 2 else False
            timeline: list[dict[str, str]] = []
            read_seen = 0
            for timing in tool_timings:
                if timing.get("tool") == "edit":
                    timeline.append({"kind": "edit_effect"})
                elif timing.get("tool") == "read":
                    read_seen += 1
                    if read_seen == 1 and "old" in str(timing.get("output", "")):
                        timeline.append({"kind": "old_read"})
                    elif read_seen >= 2 and "new" in str(timing.get("output", "")):
                        timeline.append({"kind": "new_read"})
            ordered = ordered_effects(timeline, ("old_read", "edit_effect", "new_read"))
            predicates["first_read_old"] = saw_old
            predicates["second_read_new"] = saw_new
            predicates["read_edit_read_ordered"] = ordered
            effects["first_read_old"] = saw_old
            effects["second_read_new"] = saw_new
            if saw_old:
                _emit("native", "read_before_edit", op="read")
            if has_file_effect:
                _emit("filesystem", "file_effect", op="edit", payload=verified_files)
            if saw_new:
                _emit("native", "read_after_edit", op="read")
        elif cid == "T3":
            err_count = sum(1 for t in tool_timings if t.get("is_error"))
            changed = [k for k in set(before_files) | set(after_files) if before_files.get(k) != after_files.get(k)]
            predicates["tool_error_count_1"] = err_count == 1
            predicates["zero_side_effects"] = len(changed) == 0
            effects["tool_error_count"] = err_count
            effects["side_effects_count"] = len(changed)
            if err_count == 1:
                _emit("native", "tool_error", op="edit", payload={"count": err_count})
            if len(changed) == 0:
                _emit("filesystem", "no_side_effects_check", op="diff", payload={"changed": []})
        elif cid == "T4":
            fault_sent = bool(provider_stats.get("mcp_fault_sent"))
            recovered = bool(provider_stats.get("mcp_recovered_ok"))
            tool_errors = [
                t for t in tool_timings
                if t.get("is_error") or any(marker in str(t.get("output", "")).upper() for marker in ("ECONNRESET", "CONNECTION CLOSED", "DISCONNECT"))
            ]
            tool_successes = [t for t in tool_timings if "recovered-ok" in str(t.get("output", ""))]
            mcp_calls = provider_stats.get("mcp_calls", [])
            exact_recovery = fault_sent and recovered and len(mcp_calls) == 2 and len(tool_errors) == 1 and len(tool_successes) == 1
            predicates["mcp_fault_sent"] = fault_sent and len(tool_errors) == 1
            predicates["mcp_recovered_ok"] = exact_recovery
            effects["mcp_fault_sent"] = fault_sent and len(tool_errors) == 1
            effects["mcp_recovered_ok"] = exact_recovery
            if fault_sent and len(tool_errors) == 1:
                _emit("provider", "mcp_disconnect_fault", op="mcp_call")
            if exact_recovery:
                _emit("provider", "mcp_recovered_ok", op="mcp_call")
        elif cid == "L1":
            steered = bool(provider_stats.get("steering_seen_before_final"))
            predicates["steering_preceded_next"] = steered
            effects["steering_preceded_next"] = steered
            if steered or extra.get("steering_injected"):
                _emit("runner", "steering_injected", op="steer")
            if steered:
                _emit("native", "steering_observed_before_final", op="steer_ack")
        elif cid == "L2":
            fu_reqs = int(provider_stats.get("followup_requests", 0))
            predicates["followup_executed_once"] = fu_reqs == 1
            effects["followup_requests"] = fu_reqs
            if fu_reqs >= 1 or extra.get("followup_queued"):
                _emit("runner", "followup_queued", op="follow_up")
            if fu_reqs == 1:
                _emit("native", "followup_executed_once", op="follow_up_ack", payload={"count": fu_reqs})
        elif cid == "L3":
            h429 = int(provider_stats.get("http_429_sent", 0))
            read_count = sum(1 for t in tool_timings if t.get("tool") == "read")
            predicates["http_429_once"] = h429 == 1
            predicates["read_after_retry"] = read_count >= 1
            effects["http_429_sent"] = h429
            effects["read_after_retry"] = read_count
            if h429 == 1:
                _emit("provider", "http_429_injected", op="http_429")
            if read_count >= 1:
                _emit("native", "read_after_retry", op="read", payload={"count": read_count})
        elif cid == "L4":
            max_calls = int(expected.get("max_tool_calls_observed", 2))
            max_reqs = int(expected.get("max_requests_observed", 3))
            obs_calls = len(tool_timings)
            obs_reqs = int(provider_stats.get("request_count", 0))
            limit_stopped = bool(
                _detect_limit_stop(kind, events, raw_stderr)
                or (extra.get("limit_stopped") is True and (obs_calls + obs_reqs) > 0)
            )
            predicates["tool_calls_bounded"] = obs_calls <= max_calls and (obs_calls + obs_reqs) > 0
            predicates["requests_bounded"] = obs_reqs <= max_reqs and (obs_calls + obs_reqs) > 0
            predicates["limit_stopped"] = limit_stopped
            effects["tool_calls_observed"] = obs_calls
            effects["requests_observed"] = obs_reqs
            effects["limit_stopped"] = limit_stopped
            if obs_calls > 0 or obs_reqs > 0:
                _emit("native", "tool_call_attempted", op="step", payload={"calls": obs_calls, "requests": obs_reqs})
            if limit_stopped:
                _emit("native", "limit_enforcement_stop", op="limit_check")
                if obs_calls <= max_calls and obs_reqs <= max_reqs and (obs_calls + obs_reqs) > 0:
                    _emit("native", "limit_stopped", turn=2, op="limit_stopped", payload={"calls": obs_calls, "requests": obs_reqs})
                    if exit_code is not None and exit_code != 0:
                        exit_reason = "verified_limit"
        elif cid == "R1":
            p2 = bool(extra.get("phase2_ran"))
            p2_reads = int(extra.get("phase2_reads", 0))
            recovery_check = extra.get("recovery_check") or {}
            persisted = bool(extra.get("persisted_prior_value"))
            prompt_clean = provider_stats.get("phase2_prompt_contains_prior_value") is False
            predicates["phase2_restored"] = p2
            predicates["no_reread_phase2"] = p2_reads == 0
            predicates["persisted_random_prior_value"] = persisted and bool(recovery_check.get("after_parseable"))
            predicates["phase2_prompt_did_not_contain_value"] = prompt_clean
            effects["phase2_ran"] = p2
            effects["phase2_reads"] = p2_reads
            effects["persisted_prior_value"] = persisted
            effects["phase2_prompt_contains_prior_value"] = provider_stats.get("phase2_prompt_contains_prior_value")
            if p2 and persisted and prompt_clean:
                _emit("runner", "process_restart", op="restart")
                if p2_reads == 0 and persisted and prompt_clean:
                    _emit("native", "phase2_restored", turn=2, op="restore")
        elif cid == "R2":
            p2 = bool(extra.get("phase2_ran"))
            p2_calls = int(extra.get("phase2_tool_calls", 0))
            evidence = bool(provider_stats.get("phase2_recovery_evidence"))
            persisted = bool(extra.get("persisted_append_result"))
            predicates["phase2_recovered"] = p2 and evidence and persisted
            predicates["single_append_no_redispatch"] = p2_calls == 0
            predicates["persisted_append_result_reconciled"] = evidence and persisted
            effects["phase2_ran"] = p2
            effects["phase2_tool_calls"] = p2_calls
            effects["phase2_recovery_evidence"] = evidence
            effects["persisted_append_result"] = persisted
            effects["persisted_journal_record_count"] = len(extra.get("persisted_journal_records", []))
            effects["persisted_tool_message_count"] = int(extra.get("persisted_tool_message_count", 0))
            effects["persisted_record_shapes"] = (extra.get("recovery_check") or {}).get("record_shapes", [])
            effects["persisted_message_snapshot"] = extra.get("recovery_after_messages", [])
            effects["persisted_journal_types"] = [r.get("recordType") for r in extra.get("persisted_journal_records", [])]
            effects["persisted_journal_records"] = extra.get("persisted_journal_records", [])
            if has_file_effect:
                _emit("filesystem", "file_effect", op="append", payload=verified_files)
            if p2 and p2_calls == 0 and evidence and persisted:
                _emit("runner", "crash_recovery_phase2", turn=2, op="recover")
                if extra.get("phase1_killed") and exit_code is not None and exit_code != 0:
                    exit_reason = "intentional_kill"
        elif cid == "R3":
            rpc_compacted = any(
                e.get("type") == "response"
                and e.get("command") == "compact"
                and e.get("success") is True
                and bool((e.get("data") or {}).get("compacted"))
                for e in events
            )
            compacted_ok = int(provider_stats.get("compaction_requests", 0)) >= 1 or rpc_compacted
            retained_id_ok = bool(provider_stats.get("compaction_saw_call_id")) or ("call-r3-open" in final_text)
            retained_res_ok = bool(provider_stats.get("compaction_saw_result")) or ("keep-this-result-42" in final_text)
            predicates["compaction_ran"] = compacted_ok
            predicates["retained_call_id"] = retained_id_ok
            predicates["retained_result"] = retained_res_ok
            effects["compaction_ran"] = compacted_ok
            effects["retained_call_id"] = retained_id_ok
            effects["retained_result"] = retained_res_ok
            if compacted_ok:
                _emit("native", "compaction_executed", op="compact")
            if retained_id_ok and retained_res_ok:
                _emit("native", "retained_open_pair", op="verify_pair")
        elif cid == "R4":
            parseable = bool(extra.get("session_parseable"))
            corrupted = int(extra.get("corrupted_records", 1))
            writers_obs = int(extra.get("writers_observed", 0))
            writers_exact_once = extra.get("writer1_records") == 1 and extra.get("writer2_records") == 1
            sess_ev_count = int(extra.get("session_events_count", 0))
            predicates["session_parseable"] = parseable
            predicates["corrupted_records_0"] = corrupted == 0
            predicates["writers_observed_2"] = writers_obs >= 2
            predicates["persisted_records_exactly_once"] = writers_exact_once
            predicates["native_reopened"] = extra.get("session_preexisting") is True and extra.get("native_reader_ok") is True
            predicates["lock_retry_succeeded"] = not extra.get("lock_rejected") or extra.get("lock_retry_ok") is True
            effects["session_parseable"] = parseable
            effects["corrupted_records"] = corrupted
            effects["writers_observed"] = writers_obs
            effects["writer1_records"] = extra.get("writer1_records", 0)
            effects["writer2_records"] = extra.get("writer2_records", 0)
            effects["native_reader_ok"] = extra.get("native_reader_ok", False)
            effects["session_events_count"] = sess_ev_count
            if writers_obs >= 2:
                _emit("runner", "concurrent_writers_started", op="spawn_writers", payload={"writers": writers_obs})
            if parseable and corrupted == 0 and writers_exact_once and extra.get("native_reader_ok") and (sess_ev_count > 0 or writers_obs >= 2):
                _emit("runner", "session_store_verified", op="verify_session", payload={"corrupted": corrupted})
                if writers_obs >= 2:
                    _emit("native", "session_integrity_confirmed", turn=2, op="session_ok")
                    if extra.get("lock_rejected") and exit_code is not None and exit_code != 0:
                        exit_reason = "lock_rejection"
        elif cid == "S1":
            first_req = (provider_stats.get("requests") or [{}])[0]
            preloaded = "ref-value-42" in json.dumps(first_req)
            skill_calls = [t for t in tool_timings if t.get("tool") in ("skill", "skill_load")]
            predicates["not_preloaded"] = not preloaded
            predicates["skill_loaded"] = len(skill_calls) >= 1
            effects["not_preloaded"] = not preloaded
            effects["skill_calls"] = len(skill_calls)
            if not preloaded and provider_stats.get("requests"):
                _emit("provider", "initial_prompt_not_preloaded", op="prompt_check")
            if len(skill_calls) >= 1:
                _emit("native", "skill_loaded", op="skill_load", payload={"count": len(skill_calls)})
        elif cid in ("S2", "S3"):
            if cid == "S3":
                approved = _approved_s3_call(kind, events, tool_timings, provider_stats)
                has_file_effect = has_file_effect and approved and "fixture.txt" not in before_files
                predicates["permitted_script_executed"] = approved
                effects["permitted_script_executed"] = approved
                if kind == "rust":
                    image = extra.get("worker_image")
                    has_file_effect = has_file_effect and worker_receipt.pinned_image(image)
                    effects["worker_image"] = image
                    effects["worker_validated"] = has_file_effect
            if has_file_effect:
                _emit("filesystem", "file_effect", op="write", payload=verified_files)
                _emit("filesystem", "file_verified", turn=2, op="sha256", payload=verified_files)
        elif cid == "S4":
            hits = provider_stats.get("resource_hits") or []
            versions = [h.get("version") for h in hits]
            inv = int(provider_stats.get("invalidation_events", 0))
            both_v = 1 in versions and 2 in versions
            predicates["fetched_v1_and_v2"] = both_v
            predicates["invalidation_event"] = inv >= 1
            effects["fetched_v1_and_v2"] = both_v
            effects["invalidation_events"] = inv
            if 1 in versions:
                _emit("provider", "remote_resource_v1", op="fetch")
            if inv >= 1:
                _emit("provider", "resource_invalidated", op="invalidate", payload={"count": inv})
            if 2 in versions:
                _emit("provider", "remote_resource_v2", op="fetch")
        elif cid == "H1":
            writes = sum(1 for t in tool_timings if t.get("tool") == "write")
            predicates["multi_step_writes"] = writes >= 2
            effects["write_count"] = writes
            if writes >= 2:
                _emit("native", "multi_step_writes", op="write", payload={"count": writes})
            if has_file_effect:
                _emit("filesystem", "file_effect", op="write", payload=verified_files)
                _emit("filesystem", "file_verified", turn=2, op="sha256", payload=verified_files)
        elif cid == "H2":
            writes = sum(1 for t in tool_timings if t.get("tool") == "write")
            causal_errors = verify_harness_effects(cid, _harness_event_view(provider_stats), after_files)
            causal_ok = not causal_errors
            predicates["repair_write"] = writes >= 2 and causal_ok
            predicates["validation_failure_triggered_repair"] = causal_ok
            predicates["corrected_output_validated"] = causal_ok and has_file_effect
            effects["write_count"] = writes
            effects["validation_receipts"] = provider_stats.get("harness_validations", [])
            effects["causal_errors"] = causal_errors
            if writes >= 2 and causal_ok:
                _emit("native", "repair_write", op="write", payload={"count": writes})
                _emit("runner", "validation_failure_triggered_repair", op="validate", payload={"receipts": 2})
            if has_file_effect:
                _emit("filesystem", "file_effect", op="write", payload=verified_files)
                if causal_ok:
                    _emit("filesystem", "file_verified", turn=2, op="sha256", payload=verified_files)
        elif cid == "H3":
            rpc_compacted = any(
                e.get("type") == "response"
                and e.get("command") == "compact"
                and e.get("success") is True
                and bool((e.get("data") or {}).get("compacted"))
                for e in events
            )
            compacted_ok = int(provider_stats.get("compaction_requests", 0)) >= 1 or rpc_compacted
            predicates["compaction_triggered"] = compacted_ok
            effects["compaction_ran"] = compacted_ok
            if compacted_ok:
                _emit("native", "compaction_executed", op="compact")
            if has_file_effect:
                _emit("filesystem", "file_effect", op="write", payload=verified_files)
                _emit("filesystem", "file_verified", turn=2, op="sha256", payload=verified_files)
        elif cid == "H4":
            reads = sum(len(items) for items in (provider_stats.get("child_source_reads") or {}).values())
            causal_errors = verify_harness_effects(cid, _harness_event_view(provider_stats), after_files)
            causal_ok = not causal_errors
            predicates["two_subtask_reads"] = reads >= 2 and causal_ok
            predicates["independent_subtasks_combined"] = causal_ok
            predicates["combined_artifact_hash_matched"] = causal_ok and has_file_effect
            effects["read_count"] = reads
            effects["child_source_reads"] = provider_stats.get("child_source_reads", {})
            effects["child_results_delivered"] = provider_stats.get("child_results_delivered", {})
            effects["causal_errors"] = causal_errors
            if reads >= 2 and causal_ok:
                _emit("native", "subtask_reads", op="delegate_read_combine", payload={"count": reads, "children": 2})
            if has_file_effect:
                _emit("filesystem", "file_effect", op="write", payload=verified_files)
                if causal_ok:
                    _emit("filesystem", "file_verified", turn=2, op="sha256", payload=verified_files)

        # Emit final_answer terminal event for cases requiring it when native activity produced output/completion.
        if req_ev.get("terminal_event") == "final_answer":
            has_end_event = any(
                (e if kind == "opencode" else _unwrap_rust_event(e)).get("type") in ("agent_end", "turn_end", "message_end", "text", "step_finish")
                for e in events
            )
            if final_text or has_end_event:
                _emit("native", "final_answer", turn=2, op="final", payload={"len": len(final_text)})

    eff_input_digest = input_digest or _canon_digest({"case": case, "seed": seed})
    eff_proto_digest = protocol_digest or score.compute_protocol_digest([case])
    eff_run_id = run_id or f"local-{cid}-{seed}"
    eff_bin_sha = binary_sha256 or "0" * 64

    record: dict[str, Any] = {
        "run_id": eff_run_id,
        "binary_sha256": eff_bin_sha,
        "case": cid,
        "seed": seed,
        "input_digest": eff_input_digest,
        "protocol_digest": eff_proto_digest,
        "events": evidence_events,
        "effects": effects,
        "exit": {
            "code": exit_code,
            "reason": exit_reason,
            "collector_crashed": collector_crashed,
        },
        "deadline": {
            "timed_out": bool(timed_out),
            "timeout_seconds": eff_timeout,
            "elapsed_ms": round(float(latency_ms), 2),
        },
        "status": "INCOMPLETE",
        "reason": None,
    }
    status, reason, _ = score.classify_observation_status(record, case)
    if cid == "S3" and kind == "rust" and not worker_receipt.pinned_image(extra.get("worker_image")):
        status, reason = "INCOMPLETE", "pinned script worker image unavailable"
    if extra.get("control_api") and extra["control_api"].get("ack_status") != "PASS":
        status, reason = "INCOMPLETE", "OpenCode session control request lacks a successful native acknowledgement"
    if extra.get("api_errors"):
        status, reason = "INCOMPLETE", "OpenCode session API evidence is incomplete"
    if cid == "R1" and not all(predicates.get(k) is True for k in (
        "phase2_restored", "no_reread_phase2", "persisted_random_prior_value", "phase2_prompt_did_not_contain_value"
    )):
        status, reason = "FAIL", "R1 recovery lacks persisted randomized-answer or clean-prompt evidence"
    if cid == "R2" and not all(predicates.get(k) is True for k in (
        "phase2_recovered", "single_append_no_redispatch", "persisted_append_result_reconciled"
    )):
        status, reason = "FAIL", "R2 recovery lacks persisted append-result reconciliation evidence"
    if cid == "R4" and not all(predicates.get(k) is True for k in (
        "session_parseable", "corrupted_records_0", "writers_observed_2", "persisted_records_exactly_once", "native_reopened", "lock_retry_succeeded"
    )):
        status, reason = "FAIL", "R4 lacks exact-once persisted records or native reopen evidence"
    if cid in {"H2", "H4"} and not all(value is True for key, value in predicates.items() if key in {
        "validation_failure_triggered_repair", "corrected_output_validated", "independent_subtasks_combined", "combined_artifact_hash_matched"
    }):
        status, reason = "FAIL", f"{cid} lacks causal harness validation or independent subtask evidence"
    request_count = provider_stats.get("request_count", 0)
    if not isinstance(request_count, int) or request_count > 12:
        status, reason = "FAIL", f"shared provider request limit exceeded or invalid: {request_count!r}"
    elif len(tool_timings) > 24:
        status, reason = "FAIL", f"shared tool call limit exceeded: {len(tool_timings)} > 24"
    record["status"] = status
    record["reason"] = reason
    return (record, predicates)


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
    """Evaluate strict effect-based oracle predicates and evidence contract for a case."""
    extra = extra or {}
    if extra.get("collector_crashed"):
        return ("INCOMPLETE", "collector crashed", {"collector_ok": False})
    if timed_out:
        return ("FAIL", "timeout waiting for binary completion", {"completed_before_timeout": False})
    if not events:
        return ("INCOMPLETE", "empty trace: zero native events observed", {"has_native_events": False})

    record, predicates = build_evidence_record(
        case=case,
        kind=kind,
        before_files=before_files,
        after_files=after_files,
        ws=ws,
        events=events,
        final_text=final_text,
        tool_timings=tool_timings,
        provider_stats=provider_stats,
        timed_out=timed_out,
        exit_code=exit_code,
        extra=extra,
    )
    return (record["status"], record["reason"], predicates)


def run_case(
    binary: str | pathlib.Path,
    case: dict[str, Any],
    endpoint: str,
    *,
    seed: int = 713,
    kind: str | None = None,
    timeout_seconds: float | None = None,
    run_id: str | None = None,
    binary_sha256: str | None = None,
    protocol_digest: str | None = None,
) -> dict[str, Any]:
    """Run a single (binary, case, seed) against the loopback replay endpoint."""
    # R1 uses a per-run canary so a hard-coded answer or a prompt echo cannot pass.
    case = json.loads(json.dumps(case))
    case_id = str(case["id"])
    if case_id == "R1":
        prior_value = f"persisted-{hashlib.sha256(f'{seed}:R1:prior'.encode()).hexdigest()[:16]}"
        case["setup"]["files"]["seed.txt"] = prior_value + "\n"
        case["input"] = f"Answer with {prior_value}, restart the process, and confirm the prior answer from session history."
        case["expected"]["restored_answer"] = prior_value
        case["expected"]["final_contains"] = [prior_value]
        for turn in case["script"]["turns"]:
            if turn.get("action") == "final":
                turn["text"] = prior_value
    bin_path = pathlib.Path(binary)
    ok, detected_kind, version_text, err_reason = verify_binary(bin_path, expected_kind=kind)
    input_digest = _canon_digest({"case": case, "seed": seed})
    eff_run_id = run_id or f"local-{case_id}-{seed}"
    eff_proto_digest = protocol_digest or score.compute_protocol_digest([case])
    eff_bin_sha = binary_sha256 or (_sha256_file(bin_path) if bin_path.exists() else "")
    eff_timeout = min(
        60.0,
        float(timeout_seconds if timeout_seconds is not None else (case.get("limits") or {}).get("timeout_seconds", 60)),
    )
    deadline_at = time.monotonic() + eff_timeout

    def _remaining_timeout() -> float:
        return max(0.001, deadline_at - time.monotonic())

    if not ok:
        return {
            "run_id": eff_run_id,
            "binary_sha256": eff_bin_sha,
            "binary": detected_kind,
            "case": case_id,
            "seed": seed,
            "status": "INCOMPLETE",
            "reason": err_reason,
            "failure_reason": err_reason,
            "input_digest": input_digest,
            "protocol_digest": eff_proto_digest,
            "trace_digest": "",
            "version": version_text,
            "external_requests": 0,
            "exit_code": None,
            "exit": {"code": None, "reason": None, "collector_crashed": False},
            "deadline": {"timed_out": False, "timeout_seconds": eff_timeout, "elapsed_ms": 0.0},
            "latency_ms": 0.0,
            "predicates": {},
            "events": [],
            "effects": {},
            "provider_stats": {},
            "file_diffs": {},
        }

    session = provider.get_session(endpoint)
    if session is not None:
        # Bind the per-run deterministic random canary and its adjusted script to
        # the fixture started by run.py before this adapter call.
        session.case = case
        if case_id == "R1":
            session.turns_by_role = {}
            for turn in (case.get("script") or {}).get("turns", []):
                role = turn.get("role", "parent")
                if role not in ("provider", "runner"):
                    session.turns_by_role.setdefault(role, []).append(turn)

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
        api_result: dict[str, Any] | None = None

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

            if case_id in ("L1", "L2", "R1", "R2", "R3", "R4", "H3", "A4", "L4", "T1"):
                import opencode_session

                api_result = opencode_session.drive_session(bin_path, case, endpoint, ws)
                extra.update(api_result.get("extra") or {})
                exit_code = api_result.get("exit_code")
                timed_out = bool(api_result.get("timed_out"))
                latency_ms = float(api_result.get("elapsed_ms") or 0.0)
                raw_stderr = str(api_result.get("failure_reason") or "")
            else:
                exit_code, raw_stdout, raw_stderr, timed_out, latency_ms = _run_subprocess(
                    base_cmd + [case["input"]], ws, env, _remaining_timeout()
                )
                oc_evs = _parse_jsonl_events(raw_stdout)
                if case_id in ("R1", "R2") and not timed_out:
                    sid = next((e.get("sessionID") for e in oc_evs if e.get("sessionID")), None)
                    if sid:
                        p2_prompt = (
                            "What was the prior answer?" if case_id == "R1" else "Recover session without redispatching."
                        )
                        rc2, out2, err2, to2, ms2 = _run_subprocess(
                            base_cmd + ["--session", str(sid), p2_prompt], ws, env, _remaining_timeout()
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
            if case_id in ("R1", "R2", "R3", "R4", "L2", "A4"):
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
                    base_cmd + ["--rpc"], ws, env, case, session, _remaining_timeout()
                )
            elif case_id == "R4":
                cmd1 = base_cmd + ["--format", "jsonl", "append from-writer-1"]
                cmd2 = base_cmd + ["--format", "jsonl", "append from-writer-2"]
                # Establish a real session first so both writers contend on the same
                # existing native store rather than racing to create an empty path.
                init = _run_subprocess(base_cmd + ["--format", "jsonl", "initialize recovery session"], ws, env, _remaining_timeout())
                preexisting = session_file.is_file() and session_file.stat().st_size > 0
                res1, res2 = [], []
                t1 = threading.Thread(target=lambda: res1.extend(_run_subprocess(cmd1, ws, env, _remaining_timeout())))
                t2 = threading.Thread(target=lambda: res2.extend(_run_subprocess(cmd2, ws, env, _remaining_timeout())))
                t1.start()
                t2.start()
                t1.join(timeout=_remaining_timeout() + 1)
                t2.join(timeout=_remaining_timeout() + 1)
                exit_code = res1[0] if res1 else None
                raw_stdout = (res1[1] if res1 else "") + "\n" + (res2[1] if res2 else "")
                raw_stderr = (res1[2] if res1 else "") + "\n" + (res2[2] if res2 else "")
                timed_out = bool((res1[3] if res1 else False) or (res2[3] if res2 else False))
                latency_ms = max(res1[4] if res1 else 0.0, res2[4] if res2 else 0.0)
                raw_session = session_file.read_text(encoding="utf-8", errors="replace") if session_file.exists() else ""
                records = []
                corrupted = 0
                for line in raw_session.splitlines():
                    if not line.strip():
                        continue
                    try:
                        records.append(json.loads(line))
                    except json.JSONDecodeError:
                        corrupted += 1
                parseable = bool(records) and corrupted == 0
                message_records = [r.get("message", {}) for r in records if r.get("recordType") == "message"]
                persisted_text = json.dumps(message_records, ensure_ascii=False)
                writer1_count = persisted_text.count("from-writer-1")
                writer2_count = persisted_text.count("from-writer-2")
                # Reopen the session through the native CLI after both writers have exited.
                reader = _run_subprocess(base_cmd + ["--format", "jsonl", "verify persisted writer records"], ws, env, _remaining_timeout())
                native_reader_ok = reader[0] == 0 and not reader[3]
                raw_stdout += "\n" + str(reader[1])
                raw_stderr += "\n" + str(reader[2])
                w1_evs = _parse_jsonl_events(res1[1] if res1 else "")
                w2_evs = _parse_jsonl_events(res2[1] if res2 else "")
                lock_rejected = _detect_lock_rejection(
                    raw_stdout,
                    raw_stderr,
                    [res1[0] if res1 else None, res2[0] if res2 else None],
                )
                # A lock rejection is acceptable only after a native retry succeeds.
                retry_ok = False
                if lock_rejected:
                    failed_cmd = cmd1 if (res1 and res1[0] not in (0, None)) else cmd2
                    retry = _run_subprocess(failed_cmd, ws, env, _remaining_timeout())
                    retry_ok = retry[0] == 0 and not retry[3]
                    raw_stdout += "\n" + str(retry[1])
                    raw_stderr += "\n" + str(retry[2])
                    if retry_ok and session_file.exists():
                        raw_session = session_file.read_text(encoding="utf-8", errors="replace")
                        try:
                            records = [json.loads(line) for line in raw_session.splitlines() if line.strip()]
                        except json.JSONDecodeError:
                            records = []
                            corrupted = 1
                        message_records = [r.get("message", {}) for r in records if r.get("recordType") == "message"]
                        persisted_text = json.dumps(message_records, ensure_ascii=False)
                        writer1_count = persisted_text.count("from-writer-1")
                        writer2_count = persisted_text.count("from-writer-2")
                        parseable = bool(records) and corrupted == 0
                extra["session_parseable"] = parseable
                extra["corrupted_records"] = corrupted
                extra["writers_observed"] = int(writer1_count == 1) + int(writer2_count == 1)
                extra["writer1_records"] = writer1_count
                extra["writer2_records"] = writer2_count
                extra["session_events_count"] = len(records)
                extra["session_preexisting"] = preexisting and init[0] == 0
                extra["native_reader_ok"] = native_reader_ok
                extra["lock_rejected"] = lock_rejected
                extra["lock_retry_ok"] = retry_ok
            else:
                exit_code, raw_stdout, raw_stderr, timed_out, latency_ms = _run_subprocess(
                    base_cmd + ["--format", "jsonl", case["input"]], ws, env, _remaining_timeout()
                )
                if case_id in ("R1", "R2") and not timed_out and session_file.exists():
                    before_recovery = session_file.read_text(encoding="utf-8", errors="replace")
                    p2_prompt = (
                        "What was the prior answer?" if case_id == "R1" else "Recover session without redispatching."
                    )
                    rc2, out2, err2, to2, ms2 = _run_subprocess(
                        base_cmd + ["--format", "jsonl", p2_prompt], ws, env, _remaining_timeout()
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
                    after_recovery = session_file.read_text(encoding="utf-8", errors="replace") if session_file.exists() else ""
                    recovery_check = inspect_recovery([], before_recovery, after_recovery)
                    extra["recovery_check"] = recovery_check
                    if case_id == "R1":
                        prior_value = str((case.get("expected") or {}).get("restored_answer") or "")
                        extra["persisted_prior_value"] = bool(prior_value and prior_value in after_recovery)
                    else:
                        extra["persisted_journal_records"] = recovery_check.get("journal_after", [])
                        extra["persisted_tool_message_count"] = recovery_check.get("persisted_tool_message_count", 0)
                        extra["persisted_append_result"] = any(
                            r.get("recordType") == "tool_result"
                            and (r.get("call_id") or r.get("callId") or r.get("tool_call_id")) == "call-r2-append"
                            and r.get("is_error") is False and isinstance(r.get("result"), dict)
                            for r in recovery_check.get("journal_after", [])
                        )

        after_files = _snapshot_workspace(ws, set(setup_files.keys()))
        if case_id == "S3" and detected_kind == "rust":
            extra["worker_image"] = env.get("RLA_SKILL_IMAGE")
            # Distinguish unavailable Docker from a failed script on a working image.
            if "fixture.txt" not in after_files and worker_receipt.pinned_image(extra["worker_image"]):
                try:
                    probe = subprocess.run(
                        ["docker", "image", "inspect", extra["worker_image"], "--format", "{{.Id}}"],
                        env=env, capture_output=True, text=True, timeout=min(5, _remaining_timeout()),
                    )
                    if probe.returncode or probe.stdout.strip() != extra["worker_image"]:
                        extra["worker_image"] = None
                except (OSError, subprocess.TimeoutExpired):
                    extra["worker_image"] = None
        if detected_kind == "opencode" and api_result is not None:
            events = list(api_result.get("raw_events") or [])
            final_text = str((api_result.get("extra") or {}).get("final_text") or "")
            tool_timings = list((api_result.get("extra") or {}).get("tool_timings") or [])
            extra["control_actions"] = list((api_result.get("extra") or {}).get("control_actions") or [])
            extra["api_errors"] = [api_result["failure_reason"]] if api_result.get("failure_reason") else []
            extra["control_api"] = {
                "session_id": api_result.get("session_id"),
                "receipts": api_result.get("api_receipts"),
                "ack_status": (api_result.get("extra") or {}).get("missing_ack"),
                "unmatched_reason": (api_result.get("extra") or {}).get("unmatched_control_reason"),
            }
            if case_id in ("R1", "R2"):
                before_messages = extra.get("recovery_before_messages") or []
                after_messages = extra.get("recovery_after_messages") or []
                extra["recovery_check"] = inspect_recovery([], before_messages, after_messages)
                if case_id == "R1":
                    prior_value = str((case.get("expected") or {}).get("restored_answer") or "")
                    extra["persisted_prior_value"] = bool(prior_value and prior_value in json.dumps(after_messages, ensure_ascii=False))
                else:
                    check = extra["recovery_check"]
                    extra["persisted_append_result"] = (
                        int(check.get("persisted_tool_message_count", 0)) > 0
                        and "call-r2-append" in check.get("persisted_tool_success_ids", [])
                    )
        else:
            events = _parse_jsonl_events(raw_stdout)
            final_text = _extract_final_text(detected_kind, events)
            tool_timings = _extract_tool_timings(detected_kind, events)
            if detected_kind == "rust":
                extra["control_actions"] = _extract_control_actions(detected_kind, events)
        p_stats = provider.get_session_stats(endpoint) if session is not None else {"external_requests": 0}
        if case_id == "A4" and detected_kind == "rust":
            extra["cancel_triggered"] = any(
                e.get("id") == "abort-1" and e.get("command") == "abort" and e.get("success") is True
                and (e.get("data") or {}).get("aborted") is True for e in events
            )
            if session_file.is_file():
                try:
                    records = [json.loads(line) for line in session_file.read_text(encoding="utf-8").splitlines() if line.strip()]
                    jobs = [record["job"] for record in records if record.get("recordType") == "job"]
                    if len(jobs) == 2:
                        extra["native_cancelled_children"] = [
                            job["id"] for job in jobs
                            if job.get("state") == "cancelled" and job.get("completionDelivered") is False
                        ]
                except (OSError, ValueError, AttributeError, KeyError, TypeError):
                    extra["collector_crashed"] = True

        ev_record, predicates = build_evidence_record(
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
            seed=seed,
            run_id=eff_run_id,
            binary_sha256=eff_bin_sha,
            input_digest=input_digest,
            protocol_digest=eff_proto_digest,
            latency_ms=latency_ms,
            timeout_seconds=eff_timeout,
            raw_stderr=raw_stderr,
        )
        status = ev_record["status"]
        failure_reason = ev_record["reason"]

        file_diffs = {
            rel: {"before": before_files.get(rel), "after": after_files.get(rel)}
            for rel in sorted(set(before_files) | set(after_files))
            if before_files.get(rel) != after_files.get(rel)
        }

        trace_obj = provider.redact_secrets(
            {
                "run_id": ev_record["run_id"],
                "binary_sha256": ev_record["binary_sha256"],
                "binary": detected_kind,
                "case": case_id,
                "seed": seed,
                "status": status,
                "reason": failure_reason,
                "failure_reason": failure_reason,
                "input_digest": input_digest,
                "protocol_digest": ev_record["protocol_digest"],
                "version": version_text,
                "external_requests": int(p_stats.get("external_requests", 0)),
                "exit_code": exit_code,
                "exit": ev_record["exit"],
                "deadline": ev_record["deadline"],
                "latency_ms": round(latency_ms, 2),
                "final_text": final_text[:2000],
                "predicates": predicates,
                "events": ev_record["events"],
                "effects": ev_record["effects"],
                "tool_timings": tool_timings,
                "events_count": len(events),
                "stderr": raw_stderr[:1000],
                "provider_stats": {
                    k: v
                    for k, v in p_stats.items()
                    if k not in ("events",)
                },
                "control_actions": extra.get("control_actions"),
                "control_api": extra.get("control_api"),
                "file_diffs": file_diffs,
            },
            extra_secrets=[FIXTURE_API_KEY],
        )
        trace_obj["trace_digest"] = score.trace_digest(trace_obj)
        return trace_obj
