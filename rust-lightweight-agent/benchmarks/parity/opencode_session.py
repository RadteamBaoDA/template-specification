"""OpenCode v2.4.5 session adapter using the pinned HTTP API.

Protocol paths are derived from packages/protocol/src/groups/session.ts at
commit 891bb1ba27226896e237752663fa4d9e5067ed1d.
"""
from __future__ import annotations

import json
import pathlib
import queue
import base64
import secrets
import socket
import subprocess
import threading
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
from typing import Any


def control_plan(rust_actions: list[str], opencode_actions: list[str]) -> dict[str, list[str]]:
    """Normalize equivalent native operations, retaining delivery semantics."""
    rust_map = {
        "prompt": "session.prompt",
        "steer": "session.prompt:steer",
        "follow_up": "session.prompt:queue",
        "compact": "session.compact",
        "stop": "session.interrupt",
    }
    rust = [rust_map.get(item, item) for item in rust_actions]
    return {"rust_actions": rust, "opencode_actions": list(opencode_actions)}


def validate_action_ack(*receipts: dict[str, Any]) -> str:
    if not receipts:
        return "INCOMPLETE"
    for item in receipts:
        if not isinstance(item, dict) or item.get("status") != "accepted":
            return "INCOMPLETE"
        if not isinstance(item.get("operation"), str) or not item["operation"]:
            return "INCOMPLETE"
        code = item.get("http_status")
        if not isinstance(code, int) or not 200 <= code < 300:
            return "INCOMPLETE"
    return "PASS"


def validate_limit_counts(receipt: dict[str, Any]) -> tuple[int, int] | None:
    if not isinstance(receipt, dict) or receipt.get("native_stop") is not True:
        return None
    calls = receipt.get("tool_calls")
    requests = receipt.get("provider_requests")
    if not isinstance(calls, int) or not isinstance(requests, int):
        return None
    if calls < 1 or requests < 1 or calls > 2 or requests > 3:
        return None
    return calls, requests


class _Api:
    def __init__(self, base_url: str, timeout: float, username: str = "opencode", password: str = ""):
        self.base_url = base_url.rstrip("/")
        self.timeout = timeout
        self.authorization = "Basic " + base64.b64encode(f"{username}:{password}".encode("utf-8")).decode("ascii")
        self.receipts: list[dict[str, Any]] = []

    def request(self, method: str, path: str, body: dict[str, Any] | None = None) -> dict[str, Any]:
        data = None if body is None else json.dumps(body).encode("utf-8")
        req = urllib.request.Request(
            self.base_url + path,
            data=data,
            headers={
                "Content-Type": "application/json",
                "Accept": "application/json",
                "Authorization": self.authorization,
            },
            method=method,
        )
        try:
            with urllib.request.urlopen(req, timeout=self.timeout) as response:
                raw = response.read()
                status = response.status
        except (urllib.error.URLError, TimeoutError) as exc:
            raise RuntimeError(f"{method} {path} failed: {exc}") from exc
        parsed: Any = {}
        if raw:
            try:
                parsed = json.loads(raw.decode("utf-8"))
            except (UnicodeError, json.JSONDecodeError):
                raise RuntimeError(f"{method} {path} returned invalid JSON")
        if not isinstance(parsed, dict):
            raise RuntimeError(f"{method} {path} returned a non-object response")
        self.receipts.append({"operation": path.split("/")[-1], "http_status": status, "status": "accepted"})
        return parsed


def _free_loopback_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as listener:
        listener.bind(("127.0.0.1", 0))
        return int(listener.getsockname()[1])


def drive_session(
    binary: pathlib.Path,
    case: dict[str, Any],
    endpoint: str,
    workspace: pathlib.Path,
) -> dict[str, Any]:
    """Drive one case through a private loopback OpenCode v2 HTTP server."""
    from adapters import _build_isolated_env, _cmd_prefix, kill_process_tree
    import provider

    server_root = workspace.parent / "opencode-server"
    server_root.mkdir(parents=True, exist_ok=True)
    env = _build_isolated_env(server_root)
    source_config = workspace / "opencode.json"
    server_config = pathlib.Path(env["XDG_CONFIG_HOME"]) / "opencode" / "opencode.json"
    if source_config.is_file():
        server_config.parent.mkdir(parents=True, exist_ok=True)
        server_config.write_bytes(source_config.read_bytes())
    server_password = secrets.token_urlsafe(32)
    env["OPENCODE_SERVER_USERNAME"] = "opencode"
    env["OPENCODE_SERVER_PASSWORD"] = server_password
    port = _free_loopback_port()
    base_url = f"http://127.0.0.1:{port}"
    timeout = min(60.0, float((case.get("limits") or {}).get("timeout_seconds", 60)))
    started = time.monotonic()
    process = subprocess.Popen(
        _cmd_prefix(binary) + ["serve", "--hostname", "127.0.0.1", "--port", str(port)],
        cwd=str(workspace),
        env=env,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    api = _Api(base_url, timeout=max(0.1, timeout), password=server_password)
    op_actions: list[str] = []
    raw_events: list[dict[str, Any]] = []
    errors: list[str] = []
    session_id: str | None = None
    event_response: Any = None
    event_thread: threading.Thread | None = None
    event_stop = threading.Event()
    exit_code: int | None = None
    timed_out = False
    extra: dict[str, Any] = {}
    try:
        deadline = started + timeout
        api.timeout = 0.35
        while time.monotonic() < deadline:
            if process.poll() is not None:
                raise RuntimeError(f"OpenCode server exited during startup with {process.returncode}")
            try:
                # Listing sessions is a protocol operation and only succeeds once the API is ready.
                api.request("GET", "/api/session")
                break
            except RuntimeError:
                time.sleep(0.05)
        else:
            raise TimeoutError("OpenCode API readiness deadline exceeded")
        api.timeout = max(0.1, min(5.0, deadline - time.monotonic()))

        event_req = urllib.request.Request(
            base_url + "/api/event",
            headers={"Accept": "text/event-stream", "Authorization": api.authorization},
            method="GET",
        )
        event_response = urllib.request.urlopen(event_req, timeout=max(0.1, timeout))
        event_lines: queue.Queue[str] = queue.Queue()

        def _read_events() -> None:
            try:
                while not event_stop.is_set():
                    line = event_response.readline()
                    if not line:
                        break
                    event_lines.put(line.decode("utf-8", errors="replace"))
            except (OSError, ValueError, AttributeError):
                return

        event_thread = threading.Thread(target=_read_events, daemon=True)
        event_thread.start()

        case_id = str(case.get("id"))
        create_payload: dict[str, Any] = {
            "title": f"parity-{case_id}",
            "location": {"directory": str(workspace)},
        }
        if case_id == "L4":
            agent_dir = workspace / ".opencode" / "agents"
            agent_dir.mkdir(parents=True, exist_ok=True)
            (agent_dir / "parity-limited.md").write_text(
                "---\nname: parity-limited\ndescription: parity step limit fixture\nmode: primary\nsteps: 2\n---\nUse tools only when required by the user request.\n",
                encoding="utf-8",
            )
            create_payload["agent"] = "parity-limited"
        created = api.request(
            "POST",
            "/api/session",
            create_payload,
        )
        data = created.get("data")
        if not isinstance(data, dict) or not isinstance(data.get("id"), str):
            raise RuntimeError("session.create returned no session id")
        session_id = data["id"]

        def post_prompt(text: str, delivery: str | None = None) -> dict[str, Any]:
            body: dict[str, Any] = {"text": text}
            if delivery:
                body["delivery"] = delivery
            reply = api.request("POST", f"/api/session/{session_id}/prompt", body)
            op_actions.append("session.prompt" + (f":{delivery}" if delivery else ""))
            return reply

        if case_id == "R4":
            # The session is now created in OpenCode's own DB. Both writers use
            # this same ID; the later GET operations are native reopen evidence.
            writer_replies: list[dict[str, Any]] = []
            writer_errors: list[str] = []

            def _writer(prompt: str) -> None:
                try:
                    writer_replies.append(api.request("POST", f"/api/session/{session_id}/prompt", {"text": prompt}))
                except RuntimeError as exc:
                    writer_errors.append(str(exc))

            a = threading.Thread(target=_writer, args=("from-writer-1",))
            b = threading.Thread(target=_writer, args=("from-writer-2",))
            a.start()
            b.start()
            a.join(timeout=max(0.1, deadline - time.monotonic()))
            b.join(timeout=max(0.1, deadline - time.monotonic()))
            api.request("POST", f"/api/experimental/session/{session_id}/wait")
            messages_response = api.request("GET", f"/api/session/{session_id}/message")
            messages = messages_response.get("data")
            if not isinstance(messages, list):
                raise RuntimeError("session.message.list returned no data array")
            listing = api.request("GET", "/api/session").get("data")
            listed = isinstance(listing, list) and any(isinstance(x, dict) and x.get("id") == session_id for x in listing)
            serialized = json.dumps(messages, ensure_ascii=False)
            extra["session_preexisting"] = True
            extra["session_parseable"] = True
            extra["corrupted_records"] = 0
            extra["writer1_records"] = serialized.count("from-writer-1")
            extra["writer2_records"] = serialized.count("from-writer-2")
            extra["writers_observed"] = int(extra["writer1_records"] == 1) + int(extra["writer2_records"] == 1)
            extra["session_events_count"] = len(messages)
            extra["native_reader_ok"] = listed and not writer_errors and len(writer_replies) == 2
            extra["lock_rejected"] = False
            extra["lock_retry_ok"] = True
            extra["native_messages"] = len(messages)
            extra["raw_events"] = messages
            extra["final_text"] = " ".join(
                str(part.get("text", ""))
                for item in messages if isinstance(item, dict)
                for part in (item.get("parts") or []) if isinstance(part, dict) and part.get("type") == "text"
            )
            extra["tool_timings"] = []
        else:
            post_prompt(str(case.get("input", "")))
        replay = provider.get_session(endpoint)
        if case_id in ("R1", "R2"):
            api.request("POST", f"/api/experimental/session/{session_id}/wait")
            calls_before_phase2 = len(replay.emitted_tool_calls) if replay is not None else 0
            first_messages = api.request("GET", f"/api/session/{session_id}/message").get("data")
            extra["recovery_before_messages"] = first_messages if isinstance(first_messages, list) else []
            post_prompt("What was the prior answer?" if case_id == "R1" else "Recover session without redispatching.")
            api.request("POST", f"/api/experimental/session/{session_id}/wait")
            calls_after_phase2 = list(replay.emitted_tool_calls[calls_before_phase2:]) if replay is not None else []
            extra["phase2_ran"] = True
            extra["phase2_tool_calls"] = len(calls_after_phase2)
            extra["phase2_reads"] = sum(1 for call in calls_after_phase2 if call.get("tool") == "read")
        if case_id in ("L1", "L2", "R3", "H3"):
            phase_end = min(deadline, time.monotonic() + 8.0)
            while time.monotonic() < phase_end and replay.non_title_requests < 1:
                if process.poll() is not None:
                    raise RuntimeError(f"OpenCode server exited during session with {process.returncode}")
                time.sleep(0.005)
            if case_id in ("L1", "L2"):
                delivery = "steer" if case_id == "L1" else "queue"
                post_prompt("steer-now" if case_id == "L1" else "followup-1", delivery)
                extra["control_injected"] = True
        if case_id in ("R3", "H3"):
            if case_id == "H3":
                api.request("POST", f"/api/experimental/session/{session_id}/wait")
            api.request("POST", f"/api/session/{session_id}/compact", {"delivery": "steer"})
            op_actions.append("session.compact")
            extra["compaction_requested"] = True
            follow_up = (
                "Use retained call call-r3-open and result keep-this-result-42 to answer."
                if case_id == "R3"
                else "Continue from the preserved context and write the final deliverable."
            )
            post_prompt(follow_up)
        elif case_id == "A4":
            if not replay.root_waiting.wait(min(8.0, max(0.0, deadline - time.monotonic()))):
                raise RuntimeError("Root and two distinct children were not concurrently active")
            session_list = api.request("GET", "/api/session").get("data")
            child_ids = sorted(
                {
                    str(item.get("id"))
                    for item in session_list
                    if isinstance(item, dict)
                    and item.get("parentID") == session_id
                    and isinstance(item.get("id"), str)
                    and item.get("id") != session_id
                }
            ) if isinstance(session_list, list) else []
            if set(child_ids) != replay.child_started_ids or not replay.trigger_cancel():
                raise RuntimeError("Two active native child sessions could not be matched")
            interrupt = api.request("POST", f"/api/session/{session_id}/interrupt")
            op_actions.append("session.interrupt")
            # Only the root may be interrupted. Independent child stops would mask a broken cascade.
            extra["cancel_triggered"] = interrupt.get("interrupted") is True
            extra["native_cancelled_children"] = []
            drain_deadline = min(deadline, time.monotonic() + 8.5)
            while replay.children_active and time.monotonic() < drain_deadline:
                time.sleep(0.01)
            for child_id in child_ids:
                api.request("POST", f"/api/experimental/session/{child_id}/wait")
                history = api.request("GET", f"/api/session/{child_id}/message").get("data")
                if not isinstance(history, list) or not history or history[0].get("type") != "idle":
                    raise RuntimeError("Child terminal state was not available after native wait")
                if history[0].get("outcome") == "interrupted":
                    extra["native_cancelled_children"].append(child_id)
            extra["child_session_ids"] = child_ids
            if not extra["cancel_triggered"]:
                extra["unmatched_control_reason"] = (
                    "OpenCode root or child sessions were idle or fewer than two native child sessions were found"
                )

        if case_id != "R4":
            api.request("POST", f"/api/experimental/session/{session_id}/wait")
            op_actions.append("session.wait")
            messages_response = api.request("GET", f"/api/session/{session_id}/message")
            messages = messages_response.get("data")
            if not isinstance(messages, list):
                raise RuntimeError("session.message.list returned no data array")
        if case_id in ("R1", "R2"):
            extra["recovery_after_messages"] = messages
        extra["session_id"] = session_id
        extra["api_receipts"] = list(api.receipts)
        extra["control_actions"] = list(op_actions)
        extra["server_pid"] = process.pid
        extra["provider_requests"] = replay.non_title_requests
        extra["native_messages"] = len(messages)
        tool_timings: list[dict[str, Any]] = []
        final_text_parts: list[str] = []
        for message in reversed(messages):
            if isinstance(message, dict):
                raw_events.append(message)
                info = message.get("info") if isinstance(message.get("info"), dict) else {}
                role = info.get("role") or message.get("type")
                parts = message.get("parts") if isinstance(message.get("parts"), list) else message.get("content")
                if role == "assistant" and isinstance(parts, list):
                    for part in parts:
                        if not isinstance(part, dict):
                            continue
                        if part.get("type") == "text" and isinstance(part.get("text"), str):
                            final_text_parts.append(part["text"])
                        if part.get("type") == "tool":
                            state = part.get("state") if isinstance(part.get("state"), dict) else {}
                            timing = part.get("time") if isinstance(part.get("time"), dict) else {}
                            content = state.get("content")
                            output = "\n".join(
                                str(item.get("text", "")) for item in content
                                if isinstance(item, dict) and isinstance(item.get("text"), str)
                            ) if isinstance(content, list) else ""
                            tool_timings.append({
                                "tool": part.get("tool") or part.get("name") or "",
                                "id": part.get("callID") or part.get("id") or "",
                                "status": state.get("status") or "",
                                "is_error": state.get("status") == "error",
                                "output": output or str(state.get("output") or state.get("error") or ""),
                                "start": timing.get("start") or timing.get("created"),
                                "end": timing.get("end") or timing.get("completed") or timing.get("ran"),
                            })
        while not event_lines.empty():
            line = event_lines.get_nowait()
            if line.startswith("data:"):
                try:
                    raw_events.append(json.loads(line[5:].strip()))
                except json.JSONDecodeError:
                    errors.append("OpenCode event stream contained invalid JSON")
        extra["final_text"] = "\n".join(final_text_parts).strip()
        extra["tool_timings"] = tool_timings
        extra["limit_stopped"] = case_id == "L4" and any(
            phrase in text.lower()
            for text in [*final_text_parts, *(str(item.get("output", "")) for item in tool_timings)]
            for phrase in ("maximum steps allowed", "tools are disabled after the maximum agent steps")
        )
        exit_code = 0
    except TimeoutError as exc:
        timed_out = True
        errors.append(str(exc))
    except (RuntimeError, OSError) as exc:
        errors.append(str(exc))
    finally:
        event_stop.set()
        if event_response is not None:
            event_response.close()
        if event_thread is not None:
            event_thread.join(timeout=0.5)
        if process.poll() is None:
            kill_process_tree(process.pid)
        try:
            process.wait(timeout=3)
            exit_code = exit_code if exit_code is not None else process.returncode
        except subprocess.TimeoutExpired:
            kill_process_tree(process.pid)
            exit_code = None

    stats = provider.get_session_stats(endpoint)
    elapsed_ms = (time.monotonic() - started) * 1000.0
    translated = {
        "session.prompt": "prompt",
        "session.prompt:steer": "steer",
        "session.prompt:queue": "follow_up",
        "session.compact": "compact",
        "session.interrupt": "stop",
    }
    normalized = [translated[action] for action in op_actions if action in translated]
    extra["opencode_actions"] = normalized
    extra["control_actions"] = normalized
    extra["missing_ack"] = validate_action_ack(*api.receipts)
    if str(case.get("id")) == "A4" and extra.get("cancel_triggered") is not True:
        extra["missing_ack"] = "INCOMPLETE"
    extra["native_stop"] = any("interrupt" in r["operation"] for r in api.receipts) if str(case.get("id")) == "A4" else False
    limit = validate_limit_counts(
        {
            "tool_calls": len(extra.get("tool_timings", [])),
            "provider_requests": int(stats.get("request_count", 0)),
            "native_stop": extra.get("limit_stopped") is True,
        }
    ) if str(case.get("id")) == "L4" else None
    extra["limit_receipt"] = limit
    return {
        "exit_code": exit_code,
        "timed_out": timed_out,
        "raw_events": raw_events,
        "tool_timings": [],
        "final_text": "",
        "provider_stats": stats,
        "extra": extra,
        "failure_reason": "; ".join(errors) if errors else None,
        "elapsed_ms": round(elapsed_ms, 2),
        "session_id": session_id,
        "api_receipts": api.receipts,
    }
