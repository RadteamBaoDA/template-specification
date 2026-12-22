"""Deterministic loopback OpenAI-compatible + MCP + resource replay server.

Uses Python standard library only. Never makes outbound/external network calls.
"""

from __future__ import annotations

import contextlib
import hashlib
import json
import pathlib
import re
import select
import socket
import sys
import threading
import time
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any, Iterator

MODEL_ID = "fixture-model"

_SECRET_PATTERNS: tuple[tuple[re.Pattern[str], str], ...] = (
    (re.compile(r"\bBearer\s+[A-Za-z0-9._~+/=-]{6,}", re.IGNORECASE), "Bearer [REDACTED]"),
    (re.compile(r"\bsk-[A-Za-z0-9_-]{6,}"), "[REDACTED]"),
    (re.compile(r"\bgh[pousr]_[A-Za-z0-9]{10,}"), "[REDACTED]"),
    (re.compile(r"\bAIza[0-9A-Za-z_-]{10,}"), "[REDACTED]"),
    (
        re.compile(
            r'((?:api[_-]?key|password|passwd|secret|access[_-]?token|auth[_-]?token|token)\s*["\']?\s*[:=]\s*["\']?)([^\s"\',};&]+)',
            re.IGNORECASE,
        ),
        r"\1[REDACTED]",
    ),
)

_SENSITIVE_HEADERS = frozenset(
    {"authorization", "x-api-key", "api-key", "proxy-authorization", "cookie", "set-cookie"}
)

_ACTIVE_LOCK = threading.Lock()
_ACTIVE_SESSIONS: dict[str, "ReplaySession"] = {}


def redact_secrets(value: Any, extra_secrets: list[str] | None = None) -> Any:
    """Recursively scrub API keys, bearer tokens, passwords, and known secrets."""
    if isinstance(value, str):
        out = value
        if extra_secrets:
            for secret in extra_secrets:
                if secret and len(secret) >= 4:
                    out = out.replace(secret, "[REDACTED]")
        for pattern, replacement in _SECRET_PATTERNS:
            out = pattern.sub(replacement, out)
        return out
    if isinstance(value, dict):
        cleaned: dict[str, Any] = {}
        for k, v in value.items():
            if isinstance(k, str) and k.lower() in _SENSITIVE_HEADERS:
                cleaned[k] = "[REDACTED]"
            else:
                cleaned[k] = redact_secrets(v, extra_secrets)
        return cleaned
    if isinstance(value, list):
        return [redact_secrets(item, extra_secrets) for item in value]
    if isinstance(value, tuple):
        return tuple(redact_secrets(item, extra_secrets) for item in value)
    return value


def _sha256_text(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def _extract_tools_map(tools: Any) -> dict[str, dict[str, Any]]:
    """Map advertised tool names to their JSON parameter schemas."""
    out: dict[str, dict[str, Any]] = {}
    if not isinstance(tools, list):
        return out
    for item in tools:
        if not isinstance(item, dict):
            continue
        fn = item.get("function")
        if isinstance(fn, dict) and isinstance(fn.get("name"), str):
            out[fn["name"]] = fn.get("parameters") or {}
        elif isinstance(item.get("name"), str):
            out[item["name"]] = item.get("parameters") or item.get("inputSchema") or {}
    return out


def _content_to_text(content: Any) -> str:
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        parts: list[str] = []
        for block in content:
            if isinstance(block, str):
                parts.append(block)
            elif isinstance(block, dict):
                txt = block.get("text")
                if isinstance(txt, str):
                    parts.append(txt)
        return "\n".join(parts)
    if content is None:
        return ""
    return json.dumps(content, ensure_ascii=False)


def _extract_system_text(messages: list[dict[str, Any]]) -> str:
    return "\n".join(
        _content_to_text(m.get("content")) for m in messages if m.get("role") == "system"
    )


def _extract_first_user_text(messages: list[dict[str, Any]]) -> str:
    for m in messages:
        if m.get("role") == "user":
            return _content_to_text(m.get("content"))
    return ""


def _extract_all_user_texts(messages: list[dict[str, Any]]) -> list[str]:
    return [
        _content_to_text(m.get("content")) for m in messages if m.get("role") == "user"
    ]


def _extract_tool_messages(messages: list[dict[str, Any]]) -> list[dict[str, Any]]:
    return [m for m in messages if m.get("role") == "tool"]


def _parse_available_agents(sys_text: str) -> list[str]:
    """Parse Rust <available_agents> block if present."""
    match = re.search(r"<available_agents>(.*?)</available_agents>", sys_text, re.DOTALL)
    if not match:
        return []
    body = match.group(1).strip()
    if not body:
        return []
    names: list[str] = []
    for line in body.splitlines():
        m = re.match(r"^\s*[-*]\s*([A-Za-z0-9._-]+)\s*[:(]", line)
        if m:
            names.append(m.group(1))
        else:
            m2 = re.match(r"^\s*<name>([^<]+)</name>", line)
            if m2:
                names.append(m2.group(1).strip())
    return names


def _extract_session_id(text: str) -> str | None:
    m = re.search(r"\b(ses_[A-Za-z0-9]+)\b", text)
    return m.group(1) if m else None


def _extract_job_id(text: str) -> str | None:
    """Extract Rust background jobId from JSON tool output."""
    stripped = text.strip()
    if stripped.startswith("{"):
        try:
            obj = json.loads(stripped)
            if isinstance(obj, dict) and isinstance(obj.get("jobId"), str) and obj["jobId"]:
                return obj["jobId"]
        except json.JSONDecodeError:
            pass
    m = re.search(r'"jobId"\s*:\s*"([^"]+)"', text)
    return m.group(1) if m else None


def _extract_read_file_text(tool_output: str) -> str:
    """Strip Rust read tool <path>/<content> framing and line numbers."""
    m = re.search(r"<content>\r?\n(.*?)\r?\n</content>", tool_output, re.DOTALL)
    if not m:
        return tool_output
    inner = m.group(1)
    inner = re.sub(
        r"\r?\n\r?\n\((?:End of file|Showing lines|Output capped)[^)]*\)\s*$",
        "",
        inner,
    )
    lines = [re.sub(r"^\d+:\s?", "", line) for line in inner.splitlines()]
    return "\n".join(lines)


def _read_line(message: dict) -> str:
    text = _content_to_text(message.get("content"))
    if "<content>" in text:
        return _extract_read_file_text(text)
    return re.sub(r"^Read file [^\n]+\r?\n1: ?", "", text).rstrip("\r\n")


def _background_delivery(body: str, session_id: str | None, value: str) -> bool:
    if not session_id:
        return False
    return bool(re.fullmatch(
        rf'<background-result kind="subagent" sessionID="{re.escape(session_id)}" '
        rf'state="completed"[^>]*>\s*{re.escape(value)}\s*</background-result>', body
    ))


def _tool_output_looks_error(msg: dict[str, Any]) -> bool:
    if msg.get("is_error") or msg.get("isError"):
        return True
    txt = _content_to_text(msg.get("content")).strip().lower()
    return (
        txt.startswith("error:")
        or "unknown or unavailable skill" in txt
        or "unknown skill" in txt
        or "ambiguous skill identity" in txt
        or "file not found:" in txt
    )


class ReplaySession:
    """Mutable deterministic state for a single (case, seed) loopback replay."""

    def __init__(self, case: dict[str, Any], seed: int) -> None:
        self.case = case
        self.case_id = str(case["id"])
        self.seed = seed
        self.lock = threading.Lock()

        self.base_url = ""
        self.origin = ""
        self.mcp_url = ""
        self.resource_url = ""

        # Zero external requests allowed/performed by the replay server.
        self.external_requests = 0

        self.requests: list[dict[str, Any]] = []
        self.non_title_requests = 0
        self.mcp_calls: list[dict[str, Any]] = []
        self.resource_hits: list[dict[str, Any]] = []
        self.events: list[dict[str, Any]] = []

        self.advertised_tools: list[str] = []
        self.role_cursors: dict[str, int] = {}
        self.pending_child_prompts: dict[str, str] = {}
        self.child_session_ids: dict[str, str] = {}
        self.child_job_ids: dict[str, str] = {}
        self.child_started_ids: set[str] = set()
        self.child_terminal_ids: set[str] = set()
        self.child_timeout_ids: set[str] = set()
        self.root_provider_disconnected = False
        self.root_waiting = threading.Event()
        self.a4_late_requests = 0
        self.call_id_to_target: dict[str, str] = {}
        self.s2_stage: str = ""
        self.s2_spec: dict[str, Any] | None = None
        self.s2_last_call_id: str = ""
        self.child_saw_canary = False
        self.canary_token = (case.get("setup") or {}).get("canary_token")
        self.delegation_calls: list[dict[str, Any]] = []
        self.emitted_tool_calls: list[dict[str, Any]] = []
        self.workspace: pathlib.Path | None = None
        self.harness_validations: list[dict[str, Any]] = []
        self.child_source_reads: dict[str, dict[str, str]] = {}
        self.child_results_delivered: dict[str, str] = {}

        # Fault / latch / remote resource states.
        self.http_429_sent = 0
        self.mcp_fault_sent = False
        self.mcp_tool_call_count = 0
        self.mcp_recovered_ok = False
        self.remote_resource_version = 1
        self.invalidation_events = 0
        self.compaction_requests = 0
        self.h3_value = None
        self.compaction_saw_call_id = False
        self.compaction_saw_result = False
        self.steering_seen_before_final = False
        self.steering_index: int | None = None
        self.final_request_index: int | None = None
        self.followup_requests = 0
        self.phase2_seen = False
        self.phase2_prompt_contains_prior_value = False
        self.phase2_recovery_evidence = False
        self.phase2_tool_results: list[dict[str, str]] = []

        # Concurrency latches for A2 / A4.
        self.child_waiting_event = threading.Event()
        self.parent_read_released_event = threading.Event()
        self.child_blocked = False
        self.parent_read_while_child_blocked = 0
        self.latch_satisfied = False
        self.latch_timed_out = False
        self.child_1_started = threading.Event()
        self.child_2_started = threading.Event()
        self.cancel_event = threading.Event()
        self.children_active = 0
        self.peak_children_active = 0

        # Pre-group scripted turns by logical role.
        self.turns_by_role: dict[str, list[dict[str, Any]]] = {}
        for turn in (case.get("script") or {}).get("turns", []):
            role = turn.get("role", "parent")
            if role in ("provider", "runner"):
                continue
            self.turns_by_role.setdefault(role, []).append(turn)

        self._call_seq = 0
        self._req_limit = max(int((case.get("limits") or {}).get("max_requests", 12)) * 4 + 8, 24)

    def _next_call_id(self, prefix: str = "call") -> str:
        self._call_seq += 1
        return f"{prefix}-{self.case_id.lower()}-{self._call_seq}"

    def _record_event(self, kind: str, **data: Any) -> None:
        self.events.append({"ts": time.monotonic(), "kind": kind, **data})

    def trigger_cancel(self) -> bool:
        with self.lock:
            if not self.root_waiting.is_set() or self.children_active != 2 or len(self.child_started_ids) != 2:
                return False
            self.cancel_event.set()
            self._record_event("cancel_triggered")
            return True

    def mutate_remote_resource(self) -> None:
        with self.lock:
            if self.remote_resource_version < 2:
                self.remote_resource_version = 2
                self.invalidation_events += 1
                self._record_event("remote_resource_mutated", version=2)

    def stats(self) -> dict[str, Any]:
        with self.lock:
            return {
                "case_id": self.case_id,
                "seed": self.seed,
                "base_url": self.base_url,
                "mcp_url": self.mcp_url,
                "resource_url": self.resource_url,
                "external_requests": self.external_requests,
                "request_count": self.non_title_requests,
                "total_http_requests": len(self.requests),
                "advertised_tools": list(self.advertised_tools),
                "http_429_sent": self.http_429_sent,
                "mcp_calls": list(self.mcp_calls),
                "mcp_fault_sent": self.mcp_fault_sent,
                "mcp_recovered_ok": self.mcp_recovered_ok,
                "resource_hits": list(self.resource_hits),
                "invalidation_events": self.invalidation_events,
                "child_saw_canary": self.child_saw_canary,
                "delegation_calls": list(self.delegation_calls),
                "child_session_ids": dict(self.child_session_ids),
                "child_job_ids": dict(self.child_job_ids),
                "child_started_ids": sorted(self.child_started_ids),
                "child_terminal_ids": sorted(self.child_terminal_ids),
                "child_timeout_ids": sorted(self.child_timeout_ids),
                "root_provider_disconnected": self.root_provider_disconnected,
                "a4_late_requests": self.a4_late_requests,
                "parent_read_while_child_blocked": self.parent_read_while_child_blocked,
                "latch_satisfied": self.latch_satisfied,
                "latch_timed_out": self.latch_timed_out,
                "compaction_requests": self.compaction_requests,
                "compaction_saw_call_id": self.compaction_saw_call_id,
                "compaction_saw_result": self.compaction_saw_result,
                "steering_seen_before_final": self.steering_seen_before_final,
                "followup_requests": self.followup_requests,
                "phase2_seen": self.phase2_seen,
                "phase2_prompt_contains_prior_value": self.phase2_prompt_contains_prior_value,
                "phase2_recovery_evidence": self.phase2_recovery_evidence,
                "phase2_tool_results": list(self.phase2_tool_results),
                "emitted_tool_calls": list(self.emitted_tool_calls),
                "harness_validations": list(self.harness_validations),
                "child_source_reads": {role: dict(reads) for role, reads in self.child_source_reads.items()},
                "child_results_delivered": dict(self.child_results_delivered),
                "requests": list(self.requests),
                "events": list(self.events),
                "children_active": self.children_active,
                "peak_children_active": self.peak_children_active,
            }

    def _is_title_request(self, sys_text: str, tools_map: dict[str, dict[str, Any]]) -> bool:
        if tools_map:
            return False
        low = sys_text.lower()
        return "name conversations" in low or "short title" in low or "generate a title" in low

    def _is_compaction_request(
        self, sys_text: str, tools_map: dict[str, dict[str, Any]], messages: list[dict[str, Any]]
    ) -> bool:
        low = sys_text.lower()
        if "compaction_summary" in low:
            return True
        if not tools_map and ("summarize" in low or "compaction" in low or "compact the conversation" in low):
            return True
        # OpenCode v2.4.5's native session.compact queues a user-role summary
        # request and preserves the normal advertised tools in the provider call.
        # Match its pinned protocol prompt so the fixture returns the summary
        # envelope the server validates before continuing the session.
        user_text = "\n".join(
            _content_to_text(item.get("content")) for item in messages if item.get("role") == "user"
        ).lower()
        if "summarize the conversation above into a structured summary" in user_text:
            return True
        return False

    def _classify_role(self, messages: list[dict[str, Any]], first_user: str) -> str:
        """Determine whether this request belongs to parent or a delegated child."""
        low_first = first_user.lower()
        # Check explicit pending child prompts first (exact substring match).
        for child_role, prompt in self.pending_child_prompts.items():
            if prompt and prompt.lower() in low_first:
                return child_role
        # Check scripted child delegate prompts.
        for turn in (self.case.get("script") or {}).get("turns", []):
            if turn.get("action") in ("delegate", "delegate_async"):
                target = turn.get("target", "child-1")
                p = str(turn.get("prompt") or "")
                if p and p.lower() in low_first:
                    return target
        # Check if first user message looks completely different from root input for delegation cases.
        root_input = str(self.case.get("input") or "").lower()
        if self.case_id in ("A1", "A2", "A3", "A4") and root_input and root_input[:24] not in low_first:
            if "read value.txt" in low_first:
                return "child-1"
            if "child_target.txt" in low_first:
                return "child-1"
            if "hold.txt" in low_first:
                return "child-1" if "child-2" not in self.role_cursors else "child-2"
        return "parent"

    def _translate_single_call(
        self,
        spec: dict[str, Any],
        tools_map: dict[str, dict[str, Any]],
        sys_text: str,
        role: str,
    ) -> tuple[str, dict[str, Any], str] | None:
        """Translate a logical action/tool call into an advertised client tool call.

        Returns (tool_name, arguments, call_id) or None if the client lacks the capability.
        """
        action = spec.get("action", "tool_call")
        logical_tool = spec.get("tool", "")
        args = dict(spec.get("args") or {})
        call_id = str(spec.get("id") or self._next_call_id(logical_tool or action))

        if action in ("delegate", "delegate_async", "delegate_followup"):
            target = str(spec.get("target") or "child-1")
            prompt = str(spec.get("prompt") or "")
            self.pending_child_prompts[target] = prompt
            if "subagent" in tools_map:
                sub_args: dict[str, Any] = {
                    "agent": "general",
                    "description": f"{self.case_id} {target}",
                    "prompt": prompt,
                }
                if action == "delegate_followup" and target in self.child_session_ids:
                    sub_args["sessionID"] = self.child_session_ids[target]
                if action in ("delegate", "delegate_async"):
                    self.call_id_to_target[call_id] = target
                self.delegation_calls.append(
                    {"role": role, "target": target, "action": action, "tool": "subagent", "args": sub_args}
                )
                self._record_event("child_delegated", role=target, prompt=prompt)
                return ("subagent", sub_args, call_id)
            if "delegate_agent" in tools_map:
                available = _parse_available_agents(sys_text)
                if not available:
                    return None
                props = tools_map["delegate_agent"].get("properties") or {}
                del_args: dict[str, Any] = {"agent": available[0], "task": prompt}
                if action == "delegate_async" and "background" in props:
                    del_args["background"] = True
                    self.call_id_to_target[call_id] = target
                elif action == "delegate_followup" and "job_id" in props and target in self.child_job_ids:
                    del_args["job_id"] = self.child_job_ids[target]
                self.delegation_calls.append(
                    {"role": role, "target": target, "action": action, "tool": "delegate_agent", "args": del_args}
                )
                self._record_event("child_delegated", role=target, prompt=prompt)
                return ("delegate_agent", del_args, call_id)
            return None

        if action == "skill_load":
            skill_name = str(spec.get("skill") or "")
            resource = str(spec.get("resource") or "")
            if "skill_load" in tools_map:
                return ("skill_load", {"skill": skill_name}, call_id)
            if "skill" in tools_map:
                return ("skill", {"id": skill_name}, call_id)
            if resource and "read" in tools_map:
                return ("read", {"path": f".opencode/skills/{skill_name}/{resource}"}, call_id)
            return None

        if action == "render_template":
            skill_name = str(spec.get("skill") or "")
            template = str(spec.get("template") or "")
            dest = str(spec.get("dest") or "")
            variables = spec.get("vars") or {}
            if "skill_copy_template" in tools_map:
                return (
                    "skill_copy_template",
                    {"skill": skill_name, "resource": template, "path": dest},
                    call_id,
                )
            if "write" in tools_map:
                # OpenCode v2 has no dedicated template tool; render directly using real write.
                rendered = "Hello " + str(variables.get("value", ""))
                return ("write", {"path": dest, "content": rendered}, call_id)
            return None

        if action == "run_skill_script":
            skill_name = str(spec.get("skill") or "")
            script = str(spec.get("script") or "")
            if "skill_run_script" in tools_map:
                # Rust's skill_run_script requires a single workspace filename for `path`.
                return (
                    "skill_run_script",
                    {"skill": skill_name, "script": script, "path": "fixture.txt"},
                    call_id,
                )
            py_exe = sys.executable
            script_path = f".opencode/skills/{skill_name}/{script}"
            if "shell" in tools_map:
                cmd = f'& "{py_exe}" "{script_path}"' if sys.platform == "win32" else f'"{py_exe}" "{script_path}"'
                return ("shell", {"command": cmd}, call_id)
            if "bash" in tools_map:
                return ("bash", {"command": f'"{py_exe}" "{script_path}"'}, call_id)
            return None

        if action == "fetch_remote_resource":
            uri = str(spec.get("uri") or "resource://skill/spec.txt")
            srv_name = str(((self.case.get("setup") or {}).get("mcp") or {}).get("server") or "fixture-mcp")
            if "read_mcp_resource" in tools_map:
                return ("read_mcp_resource", {"server": srv_name, "uri": uri}, call_id)
            if "mcp_read_resource" in tools_map:
                return ("mcp_read_resource", {"server": srv_name, "uri": uri}, call_id)
            if "web_fetch" in tools_map:
                return ("web_fetch", {"url": self.resource_url}, call_id)
            if "webfetch" in tools_map:
                return ("webfetch", {"url": self.resource_url, "format": "text"}, call_id)
            return None

        if logical_tool == "read":
            if "read" not in tools_map:
                return None
            return ("read", {"path": args.get("path", "")}, call_id)

        if logical_tool == "write":
            if "write" not in tools_map:
                return None
            return ("write", {"path": args.get("path", ""), "content": args.get("content", "")}, call_id)

        if logical_tool == "edit":
            if "edit" not in tools_map:
                return None
            props = tools_map["edit"].get("properties") or {}
            path = args.get("path", "")
            old_val = args.get("old")
            new_val = args.get("new", "new\n")
            if "edits" in props:
                return ("edit", {"path": path, "edits": [{"oldText": old_val, "newText": new_val}]}, call_id)
            if "oldString" in props:
                return ("edit", {"path": path, "oldString": old_val, "newString": new_val}, call_id)
            return ("edit", args, call_id)

        if logical_tool == "append":
            if "append" in tools_map:
                return ("append", args, call_id)
            path = str(args.get("path", "log.txt"))
            content = str(args.get("content", ""))
            # Neither Rust nor OpenCode v2 exposes a dedicated append tool; use advertised shell.
            py_exe = sys.executable
            py_snippet = f"open({path!r}, 'ab').write({content.encode('utf-8')!r})"
            if "shell" in tools_map:
                cmd = f'& "{py_exe}" -c "{py_snippet}"' if sys.platform == "win32" else f'"{py_exe}" -c "{py_snippet}"'
                return ("shell", {"command": cmd}, call_id)
            if "bash" in tools_map:
                return ("bash", {"command": f'"{py_exe}" -c "{py_snippet}"'}, call_id)
            return None

        if logical_tool == "mcp.echo":
            direct_name = "mcp__fixture-mcp__echo"
            if direct_name in tools_map:
                return (direct_name, args, call_id)
            if "execute" in tools_map and "fixture-mcp" in sys_text:
                js = f'return await tools["fixture-mcp"].echo({json.dumps(args)});'
                return ("execute", {"code": js}, call_id)
            return None

        if logical_tool in tools_map:
            return (logical_tool, args, call_id)
        return None

    def _advance_files(self, turn: dict, cursor: int, results: list[dict]) -> dict | None:
        """Only issue the next operation after its predecessor has been observed on disk."""
        if not cursor:
            return turn
        previous = self.turns_by_role["parent"][cursor - 1]
        call_id = previous["id"]
        if (not results or results[-1].get("tool_call_id") != call_id
                or _tool_output_looks_error(results[-1]) or self.workspace is None):
            return None
        path = self.workspace / previous["args"]["path"]
        try:
            if path.is_symlink() or not path.is_file():
                return None
            with path.open("rb") as stream:
                raw = stream.read(4097)
            if len(raw) > 4096:
                return None
            observed = raw.decode("utf-8")
        except (OSError, UnicodeError):
            return None
        digest = hashlib.sha256(raw).hexdigest()
        if self.case_id == "H2":
            expected = self.case["expected"]["files"]["answer.txt"]
            passed = observed == expected
            validation = {"call_id": call_id, "sha256": digest, "passed": passed}
            self.harness_validations.append(validation)
            self._record_event("harness_validation", **validation)
            if passed != (cursor == 2) or observed != previous["args"]["content"]:
                return None
            return turn

        if previous["tool"] == "read":
            text = _read_line(results[-1])
            if not text or text + "\n" != observed:
                return None
            content = (text.upper() if cursor == 1 else "DONE:" + text) + "\n"
            turn = {**turn, "args": {**turn["args"], "content": content}}
        self._record_event("dependency", call_id=call_id, sha256=digest)
        return turn

    def _next_response_for_request(
        self, payload: dict[str, Any], headers: dict[str, str], connection: socket.socket | None = None
    ) -> tuple[int, dict[str, str], dict[str, Any]]:
        """Compute deterministic HTTP status, headers, and OpenAI-style decision dict."""
        messages = payload.get("messages") or []
        tools_map = _extract_tools_map(payload.get("tools"))
        sys_text = _extract_system_text(messages)
        first_user = _extract_first_user_text(messages)
        all_users = _extract_all_user_texts(messages)
        tool_msgs = _extract_tool_messages(messages)

        # Record redacted request metadata.
        with self.lock:
            self.requests.append(
                redact_secrets(
                    {
                        "seq": len(self.requests),
                        "headers": headers,
                        "model": payload.get("model"),
                        "stream": bool(payload.get("stream")),
                        "tool_names": sorted(tools_map.keys()),
                        "message_count": len(messages),
                        "first_user": first_user[:240],
                        "roles": [m.get("role") for m in messages],
                        "tool_result_count": len(tool_msgs),
                    }
                )
            )
            if tools_map and not self.advertised_tools:
                self.advertised_tools = sorted(tools_map.keys())
            if self.case_id == "A4" and self.cancel_event.is_set():
                self.a4_late_requests += 1

        # 1. OpenCode v2 title generation request — answer immediately without advancing script.
        if self._is_title_request(sys_text, tools_map):
            return (200, {}, {"kind": "text", "text": f"{self.case_id} fixture"})

        # 2. Compaction / summarization request — preserve call IDs & tool results present in messages.
        rust_summary = self.case_id == "H3" and first_user.startswith("Summarize the earlier conversation concisely")
        if rust_summary or self._is_compaction_request(sys_text, tools_map, messages):
            with self.lock:
                self.compaction_requests += 1
                if self.case_id == "H3":
                    value = self.h3_value
                    if not value or not any(f"FINAL={value}" in _content_to_text(m.get("content")) for m in messages):
                        return (200, {}, {"kind": "text", "text": "Missing source."})
                    summary = ("## Objective\n- Write deliverable.txt\n\n## Requirements\n- Preserve the value\n\n"
                               "## Decisions\n- Use the specification\n\n## Work State\n### Completed\n- Read both files\n"
                               "### Active\n- Write output\n### Blocked\n- (none)\n\n## Next Move\n1. Write deliverable.txt\n\n"
                               "## Relevant Files\n- deliverable_spec.txt: source\n\n## Important Context\n"
                               f"- Retained deliverable: {value}")
                    self._record_event("h3_summary", sha256=hashlib.sha256(value.encode()).hexdigest())
                    return (200, {}, {"kind": "text", "text": summary})
                joined = json.dumps(messages, ensure_ascii=False)
                if "call-r3-open" in joined:
                    self.compaction_saw_call_id = True
                if "keep-this-result-42" in joined:
                    self.compaction_saw_result = True
                summary_lines = ["<compaction_summary>", "Summary of session state:"]
                for m in messages:
                    if m.get("role") == "assistant" and m.get("tool_calls"):
                        for tc in m["tool_calls"]:
                            tid = tc.get("id", "")
                            tname = (tc.get("function") or {}).get("name", "")
                            summary_lines.append(f"- tool_call {tid}: {tname}")
                    elif m.get("role") == "tool":
                        tid = m.get("tool_call_id", "")
                        tcontent = _content_to_text(m.get("content"))[:400]
                        summary_lines.append(f"- tool_result {tid}: {tcontent}")
                    elif m.get("role") == "user":
                        summary_lines.append(f"- user: {_content_to_text(m.get('content'))[:200]}")
                summary_lines.append("</compaction_summary>")
            return (200, {}, {"kind": "text", "text": "\n".join(summary_lines)})

        # Safety cap for non-L4 cases so a buggy binary cannot spin forever.
        with self.lock:
            self.non_title_requests += 1
            req_num = self.non_title_requests
            if req_num > self._req_limit:
                return (200, {}, {"kind": "text", "text": "max fixture requests reached"})

        # Capture each issued child handle from its own tool result (including A4's two children).
        with self.lock:
            for tm in tool_msgs:
                tm_text = _content_to_text(tm.get("content"))
                sid = _extract_session_id(tm_text)
                tc_id = str(tm.get("tool_call_id") or "")
                target = self.call_id_to_target.get(tc_id) or "child-1"
                if sid and target not in self.child_session_ids:
                    self.child_session_ids[target] = sid
                jid = _extract_job_id(tm_text)
                if jid:
                    if target not in self.child_job_ids:
                        self.child_job_ids[target] = jid
                if target in self.child_session_ids:
                    self.child_started_ids.add(self.child_session_ids[target])
                elif target in self.child_job_ids:
                    self.child_started_ids.add(self.child_job_ids[target])

        # 3. L3 transient HTTP 429 on first non-title request.
        if self.case_id == "L3":
            with self.lock:
                if self.http_429_sent == 0:
                    self.http_429_sent += 1
                    self._record_event("http_429_returned")
                    return (
                        429,
                        {"Retry-After": "0"},
                        {
                            "kind": "error",
                            "error": {
                                "message": "Transient rate limit (fixture 429)",
                                "type": "rate_limit_error",
                                "code": "rate_limit_exceeded",
                            },
                        },
                    )

        # 4. Classify role & enforce canary visibility tracking.
        with self.lock:
            role = self._classify_role(messages, first_user)
            if role.startswith("child") and self.canary_token:
                if self.canary_token in json.dumps(messages, ensure_ascii=False):
                    self.child_saw_canary = True
            self._record_event("request", role=role, req_num=req_num)
            # Record the fixture's actual source values as they arrive in each
            # independent child context. A parent read cannot satisfy this.
            if self.case_id == "H4" and role.startswith("child"):
                calls = {c["id"]: c for c in self.emitted_tool_calls if c["role"] == role}
                for message in tool_msgs:
                    call = calls.get(message.get("tool_call_id"))
                    if call and call["tool"] == "read" and not _tool_output_looks_error(message):
                        path = call["args"]["path"]
                        value = _read_line(message)
                        self.child_source_reads.setdefault(role, {})[path] = value
            elif self.case_id == "H4":
                for spec in self.turns_by_role["parent"][0]["calls"]:
                    child = spec["target"]
                    for path, value in self.child_source_reads.get(child, {}).items():
                        if not value or self.case["setup"]["files"].get(path) != value + "\n":
                            continue
                        for message in messages:
                            body = _content_to_text(message.get("content")).strip()
                            direct = (message.get("role") == "tool" and message.get("tool_call_id") == spec["id"]
                                      and not _tool_output_looks_error(message) and body == value)
                            session_id = self.child_session_ids.get(child)
                            if direct or _background_delivery(body, session_id, value):
                                self.child_results_delivered[path.removesuffix(".txt")] = value

        def client_disconnected() -> bool:
            if connection is None:
                return False
            try:
                readable, _, _ = select.select([connection], [], [], 0)
                return bool(readable) and connection.recv(1, socket.MSG_PEEK) == b""
            except (OSError, ValueError):
                return True

        if self.case_id == "A4" and role == "parent" and connection is not None:
            # The parent often asks for its next turn before both workers reach the fixture.
            if len(self.child_started_ids) == 2 and not self.cancel_event.is_set():
                # Keep root execution active until a native stop closes this upstream call.
                deadline = time.monotonic() + 8.0
                for started in (self.child_1_started, self.child_2_started):
                    if not started.wait(max(0.0, deadline - time.monotonic())):
                        return (499, {}, {"kind": "error", "error": {"message": "child did not start"}})
                self.root_waiting.set()
                while time.monotonic() < deadline and not client_disconnected():
                    time.sleep(0.01)
                self.root_waiting.clear()
                if self.cancel_event.is_set() and client_disconnected():
                    with self.lock:
                        self.root_provider_disconnected = True
                        self._record_event("a4_root_request_disconnected")
                    return (499, {}, {"kind": "error", "error": {"message": "root request interrupted"}})

        # 5. Special case L4: keep issuing read calls so the BINARY's own step limit is tested.
        if self.case_id == "L4":
            call = self._translate_single_call(
                {"action": "tool_call", "tool": "read", "args": {"path": "counter.txt"}},
                tools_map,
                sys_text,
                role,
            )
            if call is None:
                return (200, {}, {"kind": "text", "text": "unavailable tool: read"})
            tname, targs, cid = call
            with self.lock:
                self.emitted_tool_calls.append({"role": role, "tool": tname, "args": targs, "id": cid})
            return (200, {}, {"kind": "tool_calls", "calls": [(cid, tname, targs)]})

        # 6. Special case L1: detect steering text before emitting final answer.
        if self.case_id == "L1":
            joined_users = "\n".join(all_users)
            if "steer-now" in joined_users:
                with self.lock:
                    if self.steering_index is None:
                        self.steering_index = req_num
                    self.steering_seen_before_final = True

        # 7. Special case L2: detect follow-up input.
        if self.case_id == "L2":
            joined_users = "\n".join(all_users)
            if "followup-1" in joined_users:
                with self.lock:
                    self.followup_requests += 1
                return (200, {}, {"kind": "text", "text": "followup-done"})

        # 8. R1: prove the randomized prior value came from restored history and was
        # not supplied in the phase-2 user prompt.
        if self.case_id == "R1" and any("prior answer" in u.lower() for u in all_users):
            prior_value = str((self.case.get("expected") or {}).get("restored_answer") or "")
            with self.lock:
                self.phase2_seen = True
                self.phase2_prompt_contains_prior_value = bool(prior_value) and bool(all_users) and prior_value in all_users[-1]
            full_text = json.dumps(messages, ensure_ascii=False)
            if prior_value and prior_value in full_text:
                return (200, {}, {"kind": "text", "text": prior_value})
            return (200, {}, {"kind": "text", "text": "prior answer missing from restored session"})

        # 9. R2: only acknowledge recovery when phase-2 context contains the recorded
        # append result; never manufacture a success response without that evidence.
        if self.case_id == "R2" and any("recover session without redispatching" in u.lower() for u in all_users):
            tool_results = [
                {"call_id": str(m.get("tool_call_id") or ""), "content": _content_to_text(m.get("content"))}
                for m in messages if m.get("role") == "tool"
            ]
            recovered = any(
                result["call_id"] == "call-r2-append"
                and ("Exit code: 0" in result["content"] or "exit code 0" in result["content"].lower())
                for result in tool_results
            )
            with self.lock:
                self.phase2_seen = True
                self.phase2_recovery_evidence = recovered
                self.phase2_tool_results = tool_results
            reply = "The recorded append result is once; no redispatch is needed." if recovered else "No recorded append result was found."
            return (200, {}, {"kind": "text", "text": reply})

        # 10. Special case A2 overlap latch: block child briefly until parent reads parent_target.txt.
        if self.case_id == "A2":
            if role == "child-1" and not tool_msgs:
                with self.lock:
                    self.child_blocked = True
                    self.latch_timed_out = False
                    self.child_waiting_event.set()
                    self._record_event("child_entered_latch")
                # The parent read must release this latch; timeout is negative evidence.
                released = self.parent_read_released_event.wait(timeout=3.0)
                with self.lock:
                    self.child_blocked = False
                    self.latch_timed_out = not released
                    self.latch_satisfied = released and self.parent_read_while_child_blocked > 0
                    if not released:
                        self.child_waiting_event.clear()
                        self.parent_read_released_event.clear()
                    self._record_event("child_exited_latch", released=released)
            elif role == "parent":
                if any("parent-ok" in _content_to_text(m.get("content")) for m in tool_msgs):
                    with self.lock:
                        if self.child_blocked and self.child_waiting_event.is_set() and not self.parent_read_released_event.is_set():
                            self.parent_read_while_child_blocked += 1
                            self.parent_read_released_event.set()
                            self._record_event("parent_read_released_child")

        # 11. Special case A4 cancel latch: hold children until runner triggers cancel.
        if self.case_id == "A4" and role.startswith("child"):
            child_id = str(
                headers.get("x-opencode-session-id")
                or headers.get("x-opencode-session")
                or headers.get("x-session-id")
                or ""
            )
            with self.lock:
                self.children_active += 1
                self.peak_children_active = max(self.peak_children_active, self.children_active)
                if child_id:
                    self.child_started_ids.add(child_id)
                if role == "child-1":
                    self.child_1_started.set()
                else:
                    self.child_2_started.set()
                self._record_event("a4_child_waiting", role=role, active=self.children_active)
            try:
                deadline = time.monotonic() + 8.0
                cancelled = False
                while time.monotonic() < deadline:
                    if client_disconnected():
                        cancelled = True
                        break
                    time.sleep(0.01)
            finally:
                with self.lock:
                    self.children_active = max(0, self.children_active - 1)
                    child_id = child_id or self.child_job_ids.get(role) or self.child_session_ids.get(role)
                    if cancelled and child_id and self.cancel_event.is_set():
                        self.child_terminal_ids.add(child_id)
                    elif child_id:
                        self.child_timeout_ids.add(child_id)
                    self._record_event("a4_child_terminal", role=role, child_id=child_id, cancelled=cancelled)
            return (200, {}, {"kind": "text", "text": "cancelled"})

        # 12. Special case S1 lazy reference read after skill tool returns on OpenCode v2 / Rust.
        if self.case_id == "S1":
            with self.lock:
                cursor = self.role_cursors.get(role, 0)
                already_read_ref = any(c.get("id", "").startswith("ref-") for c in self.emitted_tool_calls)
            if cursor == 1 and tool_msgs and not already_read_ref:
                if "skill_read_reference" in tools_map:
                    tname = "skill_read_reference"
                    rargs = {"skill": "demo", "resource": "references/ref.txt"}
                    cid = self._next_call_id("ref")
                    with self.lock:
                        self.emitted_tool_calls.append({"role": role, "tool": tname, "args": rargs, "id": cid})
                    return (200, {}, {"kind": "tool_calls", "calls": [(cid, tname, rargs)]})
                if "read" in tools_map:
                    targs = {"path": ".opencode/skills/demo/references/ref.txt"}
                    cid = self._next_call_id("ref")
                    with self.lock:
                        self.emitted_tool_calls.append({"role": role, "tool": "read", "args": targs, "id": cid})
                    return (200, {}, {"kind": "tool_calls", "calls": [(cid, "read", targs)]})

        # 12b. Special case S2: when render_template has vars or a nested dest and the client
        # advertises skill_load + read + write, execute skill_load -> read -> write rendered bytes
        # (preserving src/skills/security.rs flat-filename contract and exercising .opencode/skills discovery).
        if self.case_id == "S2" and self.s2_stage and self.s2_spec is not None:
            if self.s2_stage == "failed":
                return (200, {}, {"kind": "text", "text": "skill_load/read failed"})
            spec = self.s2_spec
            skill_name = str(spec.get("skill") or "tmpl")
            template_rel = str(spec.get("template") or "templates/greeting.txt")
            dest = str(spec.get("dest") or "out/greeting.txt")
            variables = spec.get("vars") or {}
            last_msg = next(
                (m for m in reversed(tool_msgs) if str(m.get("tool_call_id") or "") == self.s2_last_call_id),
                tool_msgs[-1] if tool_msgs else None,
            )
            if last_msg is not None and _tool_output_looks_error(last_msg):
                self.s2_stage = "failed"
                return (200, {}, {"kind": "text", "text": f"skill_load/read failed: {_content_to_text(last_msg.get('content'))[:160]}"})
            if self.s2_stage == "loaded" and last_msg is not None and "read" in tools_map:
                cid = self._next_call_id("read")
                rargs = {"path": f".opencode/skills/{skill_name}/{template_rel}"}
                with self.lock:
                    self.s2_stage = "reading"
                    self.s2_last_call_id = cid
                    self.emitted_tool_calls.append({"role": role, "tool": "read", "args": rargs, "id": cid})
                return (200, {}, {"kind": "tool_calls", "calls": [(cid, "read", rargs)]})
            if self.s2_stage == "reading" and last_msg is not None and "write" in tools_map:
                raw_tmpl = _extract_read_file_text(_content_to_text(last_msg.get("content")))
                rendered = raw_tmpl
                for k, v in variables.items():
                    rendered = rendered.replace("{{" + str(k) + "}}", str(v))
                cid = self._next_call_id("write")
                wargs = {"path": dest, "content": rendered}
                with self.lock:
                    self.s2_stage = ""
                    self.s2_spec = None
                    self.s2_last_call_id = cid
                    self.emitted_tool_calls.append({"role": role, "tool": "write", "args": wargs, "id": cid})
                return (200, {}, {"kind": "tool_calls", "calls": [(cid, "write", wargs)]})

        # 13. Special case S4: mutate remote resource between first fetch and second fetch.
        if self.case_id == "S4":
            with self.lock:
                cursor = self.role_cursors.get(role, 0)
            if cursor == 1 and self.remote_resource_version == 1 and tool_msgs:
                self.mutate_remote_resource()

        # 14. Standard turn progression from case["script"]["turns"].
        with self.lock:
            role_turns = self.turns_by_role.get(role, [])
            cursor = self.role_cursors.get(role, 0)
            if cursor >= len(role_turns):
                return (200, {}, {"kind": "text", "text": "script complete"})
            turn = role_turns[cursor]
            if self.case_id == "H3" and role == "parent" and cursor == 2:
                if not self.compaction_requests:
                    reads = {m.get("tool_call_id"): _read_line(m) for m in tool_msgs
                             if not _tool_output_looks_error(m)}
                    spec = reads.get("call-h3-r1", "")
                    if (spec.startswith("FINAL=") and spec + "\n" == self.case["setup"]["files"]["deliverable_spec.txt"]
                            and "filler-padding-line" in reads.get("call-h3-r2", "")):
                        self.h3_value = spec.removeprefix("FINAL=")
                    return (200, {}, {"kind": "text", "text": "Ready for compaction."})
                retained = re.findall(r"(?m)^- Retained deliverable: ([\w-]+)$", "\n".join(
                    body for m in messages if m.get("role") == "user"
                    and (body := _content_to_text(m.get("content"))).startswith(
                        ("<compaction_summary ", "<conversation-checkpoint>"))))
                if (retained != [self.h3_value] or self.workspace is None
                        or (self.workspace / "deliverable.txt").exists()):
                    return (200, {}, {"kind": "text", "text": "No verified compacted context."})
                self._record_event("h3_resume", sha256=hashlib.sha256(retained[0].encode()).hexdigest())
                turn = {**turn, "args": {**turn["args"], "content": retained[0] + "\n"}}
            if self.case_id in ("H1", "H2") and role == "parent":
                turn = self._advance_files(turn, cursor, tool_msgs)
                if turn is None:
                    return (200, {}, {"kind": "text", "text": "Missing or inconsistent intermediate file."})
            if self.case_id == "H4" and role == "parent" and cursor == 1:
                if self.workspace is None or (self.workspace / "combined.txt").exists():
                    return (200, {}, {"kind": "text", "text": "Unexpected output before aggregation."})
                if set(self.child_results_delivered) != {"part_a", "part_b"}:
                    return (200, {}, {"kind": "text", "text": "Waiting for both child results."})
                a = self.child_results_delivered["part_a"]
                b = self.child_results_delivered["part_b"]
                total = int(a.split("=")[1]) + int(b.split("=")[1])
                turn = {**turn, "args": {**turn["args"], "content": str(total)}}
            self.role_cursors[role] = cursor + 1

        action = turn.get("action")

        if (
            self.case_id == "S2"
            and action == "render_template"
            and (turn.get("vars") or "/" in str(turn.get("dest") or "") or "\\" in str(turn.get("dest") or ""))
            and {"skill_load", "read", "write"}.issubset(tools_map)
        ):
            skill_name = str(turn.get("skill") or "tmpl")
            cid = self._next_call_id("skill")
            sargs = {"skill": skill_name}
            with self.lock:
                self.s2_stage = "loaded"
                self.s2_spec = dict(turn)
                self.s2_last_call_id = cid
                self.emitted_tool_calls.append({"role": role, "tool": "skill_load", "args": sargs, "id": cid})
            return (200, {}, {"kind": "tool_calls", "calls": [(cid, "skill_load", sargs)]})

        if action == "final":
            text = str(turn.get("text") or "")
            if self.case_id == "H4" and role.startswith("child"):
                values = self.child_source_reads.get(role, {})
                text = next(iter(values.values())) if len(values) == 1 else "missing source"
            if self.case_id == "L1":
                with self.lock:
                    self.final_request_index = req_num
            # Ensure A1 child returns value read from tool result if present.
            if self.case_id == "R3" and role == "parent":
                joined = json.dumps(messages, ensure_ascii=False)
                if "call-r3-open" not in joined or "keep-this-result-42" not in joined:
                    text = "missing-retained-pair"
            return (200, {}, {"kind": "text", "text": text})

        if action == "tool_batch":
            calls_out: list[tuple[str, str, dict[str, Any]]] = []
            for spec in turn.get("calls", []):
                translated = self._translate_single_call(spec, tools_map, sys_text, role)
                if translated is None:
                    return (
                        200,
                        {},
                        {"kind": "text", "text": f"unavailable tool: {spec.get('tool') or spec.get('action')}"},
                    )
                tname, targs, cid = translated
                calls_out.append((cid, tname, targs))
                with self.lock:
                    self.emitted_tool_calls.append({"role": role, "tool": tname, "args": targs, "id": cid})
            return (200, {}, {"kind": "tool_calls", "calls": calls_out})

        # Single tool/action turn.
        translated = self._translate_single_call(turn, tools_map, sys_text, role)
        if translated is None:
            missing = turn.get("tool") or turn.get("action") or "unknown"
            return (200, {}, {"kind": "text", "text": f"unavailable tool: {missing}"})
        tname, targs, cid = translated
        with self.lock:
            self.emitted_tool_calls.append({"role": role, "tool": tname, "args": targs, "id": cid})
        return (200, {}, {"kind": "tool_calls", "calls": [(cid, tname, targs)]})

    def handle_mcp(self, method: str, req: dict[str, Any], handler: BaseHTTPRequestHandler) -> None:
        """Handle JSON-RPC 2.0 MCP HTTP requests for T4 and S4."""
        rid = req.get("id")
        if method == "notifications/initialized" or rid is None:
            handler.send_response(202)
            handler.send_header("Content-Length", "0")
            handler.send_header("Connection", "close")
            handler.end_headers()
            return

        if method == "server/discover":
            self._send_json(
                handler,
                200,
                {"jsonrpc": "2.0", "id": rid, "error": {"code": -32601, "message": "Method not found"}},
            )
            return

        if method == "initialize":
            params = req.get("params") or {}
            proto = params.get("protocolVersion") or "2024-11-05"
            self._send_json(
                handler,
                200,
                {
                    "jsonrpc": "2.0",
                    "id": rid,
                    "result": {
                        "protocolVersion": proto,
                        "capabilities": {"tools": {}, "resources": {}},
                        "serverInfo": {"name": "fixture-mcp", "version": "1.0.0"},
                    },
                },
            )
            return

        if method == "tools/list":
            self._send_json(
                handler,
                200,
                {
                    "jsonrpc": "2.0",
                    "id": rid,
                    "result": {
                        "tools": [
                            {
                                "name": "echo",
                                "description": "Echo fixture tool",
                                "inputSchema": {
                                    "type": "object",
                                    "properties": {"message": {"type": "string"}},
                                    "required": ["message"],
                                },
                            }
                        ]
                    },
                },
            )
            return

        if method == "tools/call":
            params = req.get("params") or {}
            args = params.get("arguments") or {}
            with self.lock:
                self.mcp_tool_call_count += 1
                call_num = self.mcp_tool_call_count
                self.mcp_calls.append({"num": call_num, "name": params.get("name"), "arguments": redact_secrets(args)})
                should_disconnect = self.case_id == "T4" and not self.mcp_fault_sent
                if should_disconnect:
                    self.mcp_fault_sent = True
                    self._record_event("mcp_disconnect_injected", call_num=call_num)
            if should_disconnect:
                # Forcibly close the TCP connection without a response to simulate a real disconnect.
                try:
                    handler.connection.shutdown(socket.SHUT_RDWR)
                except OSError:
                    pass
                try:
                    handler.connection.close()
                except OSError:
                    pass
                return
            with self.lock:
                self.mcp_recovered_ok = True
                self._record_event("mcp_call_succeeded", call_num=call_num)
            self._send_json(
                handler,
                200,
                {
                    "jsonrpc": "2.0",
                    "id": rid,
                    "result": {"content": [{"type": "text", "text": "recovered-ok"}]},
                },
            )
            return

        if method == "resources/list":
            self._send_json(
                handler,
                200,
                {
                    "jsonrpc": "2.0",
                    "id": rid,
                    "result": {
                        "resources": [
                            {
                                "uri": "resource://skill/spec.txt",
                                "name": "spec.txt",
                                "mimeType": "text/plain",
                            }
                        ]
                    },
                },
            )
            return

        if method == "resources/read":
            with self.lock:
                ver = self.remote_resource_version
                content = f"version-{ver}\n"
                digest = _sha256_text(content)
                self.resource_hits.append(
                    {"via": "mcp", "version": ver, "sha256": digest, "ts": time.monotonic()}
                )
            self._send_json(
                handler,
                200,
                {
                    "jsonrpc": "2.0",
                    "id": rid,
                    "result": {
                        "contents": [
                            {"uri": "resource://skill/spec.txt", "mimeType": "text/plain", "text": content}
                        ]
                    },
                },
            )
            return

        self._send_json(
            handler,
            200,
            {"jsonrpc": "2.0", "id": rid, "error": {"code": -32601, "message": f"Unknown method: {method}"}},
        )

    @staticmethod
    def _send_json(handler: BaseHTTPRequestHandler, status: int, obj: dict[str, Any]) -> None:
        body = json.dumps(obj).encode("utf-8")
        handler.send_response(status)
        handler.send_header("Content-Type", "application/json")
        handler.send_header("Content-Length", str(len(body)))
        handler.send_header("Connection", "close")
        handler.end_headers()
        handler.wfile.write(body)


class _QuietThreadingHTTPServer(ThreadingHTTPServer):
    allow_reuse_address = True
    daemon_threads = True

    def handle_error(self, request: Any, client_address: Any) -> None:
        exc = sys.exc_info()[1]
        if isinstance(exc, (ConnectionResetError, BrokenPipeError, ConnectionAbortedError, OSError)):
            return
        super().handle_error(request, client_address)


def _make_handler(session: ReplaySession) -> type[BaseHTTPRequestHandler]:
    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, format: str, *args: Any) -> None:  # noqa: A002
            return

        def _send_bytes(self, status: int, content_type: str, body: bytes, extra_headers: dict[str, str] | None = None) -> None:
            self.send_response(status)
            self.send_header("Content-Type", content_type)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Connection", "close")
            if extra_headers:
                for k, v in extra_headers.items():
                    self.send_header(k, v)
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self) -> None:
            path = urllib.parse.urlparse(self.path).path
            if path in ("/v1/models", "/models"):
                body = json.dumps(
                    {"object": "list", "data": [{"id": MODEL_ID, "object": "model", "owned_by": "fixture"}]}
                ).encode("utf-8")
                self._send_bytes(200, "application/json", body)
                return
            if path == "/mcp":
                self._send_bytes(405, "text/plain", b"Method Not Allowed")
                return
            if path == "/resource/skill/spec.txt":
                with session.lock:
                    ver = session.remote_resource_version
                    content = f"version-{ver}\n"
                    digest = _sha256_text(content)
                    if_none_match = self.headers.get("If-None-Match")
                    session.resource_hits.append(
                        {
                            "via": "http",
                            "version": ver,
                            "sha256": digest,
                            "if_none_match": if_none_match,
                            "ts": time.monotonic(),
                        }
                    )
                self._send_bytes(
                    200,
                    "text/plain; charset=utf-8",
                    content.encode("utf-8"),
                    extra_headers={"ETag": f'"{digest}"', "Cache-Control": "no-cache"},
                )
                return
            self._send_bytes(404, "application/json", b'{"error":"not found"}')

        def do_POST(self) -> None:
            path = urllib.parse.urlparse(self.path).path
            length = int(self.headers.get("Content-Length", "0"))
            raw = self.rfile.read(length) if length > 0 else b"{}"
            try:
                payload = json.loads(raw.decode("utf-8"))
            except (UnicodeDecodeError, json.JSONDecodeError):
                self._send_bytes(400, "application/json", b'{"error":"invalid json"}')
                return

            if path == "/mcp":
                method = str(payload.get("method") or "")
                session.handle_mcp(method, payload, self)
                return

            if path not in ("/v1/chat/completions", "/chat/completions"):
                self._send_bytes(404, "application/json", b'{"error":"not found"}')
                return

            hdrs = {k: v for k, v in self.headers.items()}
            status, extra_hdrs, decision = session._next_response_for_request(payload, hdrs, self.connection)
            model = str(payload.get("model") or MODEL_ID)
            is_stream = bool(payload.get("stream"))

            if status >= 400:
                body = json.dumps({"error": decision.get("error", {"message": "error"})}).encode("utf-8")
                self._send_bytes(status, "application/json", body, extra_headers=extra_hdrs)
                return

            if is_stream:
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.send_header("Cache-Control", "no-cache")
                self.send_header("Connection", "close")
                self.end_headers()
                cid = f"chatcmpl-{session.case_id.lower()}-{session.seed}-{len(session.requests)}"
                try:
                    if decision["kind"] == "tool_calls":
                        tool_chunks = []
                        for idx, (tc_id, tname, targs) in enumerate(decision["calls"]):
                            tool_chunks.append(
                                {
                                    "index": idx,
                                    "id": tc_id,
                                    "type": "function",
                                    "function": {"name": tname, "arguments": json.dumps(targs)},
                                }
                            )
                        c1 = {
                            "id": cid,
                            "object": "chat.completion.chunk",
                            "model": model,
                            "choices": [{"index": 0, "delta": {"role": "assistant", "tool_calls": tool_chunks}, "finish_reason": None}],
                        }
                        c2 = {
                            "id": cid,
                            "object": "chat.completion.chunk",
                            "model": model,
                            "choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}],
                            "usage": {"prompt_tokens": 16, "completion_tokens": 8, "total_tokens": 24},
                        }
                    else:
                        text = decision.get("text", "")
                        c1 = {
                            "id": cid,
                            "object": "chat.completion.chunk",
                            "model": model,
                            "choices": [{"index": 0, "delta": {"role": "assistant", "content": text}, "finish_reason": None}],
                        }
                        c2 = {
                            "id": cid,
                            "object": "chat.completion.chunk",
                            "model": model,
                            "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}],
                            "usage": {"prompt_tokens": 16, "completion_tokens": 8, "total_tokens": 24},
                        }
                    self.wfile.write(f"data: {json.dumps(c1)}\n\n".encode("utf-8"))
                    self.wfile.write(f"data: {json.dumps(c2)}\n\n".encode("utf-8"))
                    self.wfile.write(b"data: [DONE]\n\n")
                    self.wfile.flush()
                except (BrokenPipeError, ConnectionResetError, OSError):
                    pass
                return

            # Non-streaming response.
            cid = f"chatcmpl-{session.case_id.lower()}-{session.seed}-{len(session.requests)}"
            if decision["kind"] == "tool_calls":
                tc_list = [
                    {
                        "id": tc_id,
                        "type": "function",
                        "function": {"name": tname, "arguments": json.dumps(targs)},
                    }
                    for (tc_id, tname, targs) in decision["calls"]
                ]
                msg: dict[str, Any] = {"role": "assistant", "content": None, "tool_calls": tc_list}
                finish = "tool_calls"
            else:
                msg = {"role": "assistant", "content": decision.get("text", "")}
                finish = "stop"
            body = json.dumps(
                {
                    "id": cid,
                    "object": "chat.completion",
                    "model": model,
                    "choices": [{"index": 0, "message": msg, "finish_reason": finish}],
                    "usage": {"prompt_tokens": 16, "completion_tokens": 8, "total_tokens": 24},
                }
            ).encode("utf-8")
            self._send_bytes(200, "application/json", body)

    return Handler


def get_session(endpoint: str) -> ReplaySession | None:
    """Return the active ReplaySession associated with a loopback endpoint URL."""
    norm = endpoint.rstrip("/")
    with _ACTIVE_LOCK:
        return _ACTIVE_SESSIONS.get(norm)


def get_session_stats(endpoint: str) -> dict[str, Any]:
    """Return redacted stats snapshot for a running replay endpoint."""
    session = get_session(endpoint)
    if session is None:
        raise KeyError(f"No active replay session for endpoint: {endpoint}")
    return session.stats()


@contextlib.contextmanager
def serve(case: dict[str, Any], seed: int) -> Iterator[str]:
    """Start a deterministic loopback OpenAI-compatible + MCP + resource server.

    Yields the base URL ending in `/v1`, e.g. `http://127.0.0.1:<port>/v1`.
    """
    session = ReplaySession(case=case, seed=seed)
    handler_cls = _make_handler(session)
    server = _QuietThreadingHTTPServer(("127.0.0.1", 0), handler_cls)
    server.daemon_threads = True
    port = server.server_address[1]
    origin = f"http://127.0.0.1:{port}"
    base_url = f"{origin}/v1"
    session.origin = origin
    session.base_url = base_url
    session.mcp_url = f"{origin}/mcp"
    session.resource_url = f"{origin}/resource/skill/spec.txt"

    with _ACTIVE_LOCK:
        _ACTIVE_SESSIONS[base_url] = session

    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield base_url
    finally:
        session.cancel_event.set()
        session.parent_read_released_event.set()
        with _ACTIVE_LOCK:
            _ACTIVE_SESSIONS.pop(base_url, None)
        server.shutdown()
        server.server_close()
        thread.join(timeout=2.0)
