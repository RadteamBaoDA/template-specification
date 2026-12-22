"""Unit tests for benchmarks/parity/provider.py, adapters.py, and run.py."""

from __future__ import annotations

import json
import pathlib
import subprocess
import sys
import tempfile
import textwrap
import unittest
from unittest import mock
import urllib.error
import urllib.request

PARITY_DIR = pathlib.Path(__file__).resolve().parent
if str(PARITY_DIR) not in sys.path:
    sys.path.insert(0, str(PARITY_DIR))

CASES_PATH = PARITY_DIR / "cases.json"


def _load_cases() -> list[dict]:
    data = json.loads(CASES_PATH.read_text(encoding="utf-8"))
    return data["cases"] if isinstance(data, dict) else data


def _case_by_id(case_id: str) -> dict:
    for case in _load_cases():
        if case["id"] == case_id:
            return case
    raise KeyError(case_id)


def _write_python_shim(directory: pathlib.Path, name: str, script: str) -> pathlib.Path:
    """Create a tiny cross-platform executable wrapper (.cmd on Windows, sh on POSIX)."""
    py_path = directory / f"{name}.py"
    py_path.write_text(textwrap.dedent(script), encoding="utf-8")
    if sys.platform == "win32":
        wrapper = directory / f"{name}.cmd"
        wrapper.write_text(f'@echo off\r\n"{sys.executable}" -B "{py_path}" %*\r\n', encoding="utf-8")
    else:
        wrapper = directory / name
        wrapper.write_text(f'#!/bin/sh\nexec "{sys.executable}" -B "{py_path}" "$@"\n', encoding="utf-8")
        wrapper.chmod(0o755)
    return wrapper


class TestReplayAndRunner(unittest.TestCase):
    def test_recovery_inspection_requires_persisted_jsonl_records(self) -> None:
        import adapters

        before = json.dumps({"recordType": "message", "message": {"role": "assistant", "content": "persisted-random"}})
        after = before + "\n" + json.dumps({"recordType": "tool_result", "callId": "call-r2-append", "toolName": "append", "result": "once", "acked": True})
        inspected = adapters.inspect_recovery([], before, after)
        self.assertTrue(inspected["before_parseable"])
        self.assertTrue(inspected["after_parseable"])
        self.assertTrue(inspected["prior_messages_preserved"])
        self.assertEqual(inspected["journal_after"][0]["callId"], "call-r2-append")
        native = adapters.inspect_recovery([], [], [{
            "type": "assistant",
            "content": [{"type": "tool", "id": "call-r2-append", "state": {"status": "completed", "metadata": {"exit": 0}}}],
        }])
        self.assertEqual(native["persisted_tool_message_count"], 1)
        self.assertIn("call-r2-append", native["persisted_tool_call_ids"])
        self.assertIn("call-r2-append", native["persisted_tool_success_ids"])
        self.assertFalse(adapters.inspect_recovery([], "stdout says persisted-random", "invalid jsonl")["after_parseable"])

    def test_r4_rejects_stdout_only_writer_observations(self) -> None:
        import adapters

        case = _case_by_id("R4")
        status, _, predicates = adapters.evaluate_case(
            case=case,
            kind="rust",
            before_files={},
            after_files={},
            ws=pathlib.Path("."),
            events=[{"type": "turn_start"}, {"type": "text", "text": "from-writer-1 from-writer-2"}],
            final_text="session integrity confirmed",
            tool_timings=[],
            provider_stats={"request_count": 2, "external_requests": 0},
            timed_out=False,
            exit_code=0,
            extra={"session_parseable": True, "corrupted_records": 0, "writers_observed": 2, "session_events_count": 2},
        )
        self.assertEqual(status, "FAIL")
        self.assertIs(predicates["persisted_records_exactly_once"], False)
        self.assertIs(predicates["native_reopened"], False)

    def test_r1_r2_require_persisted_recovery_evidence(self) -> None:
        import adapters

        trace = [{"type": "turn_start"}, {"type": "text", "text": "done"}]
        common = dict(
            kind="rust", before_files={}, after_files={}, ws=pathlib.Path("."), events=trace,
            final_text="done", tool_timings=[], provider_stats={"request_count": 2, "external_requests": 0},
            timed_out=False, exit_code=0,
        )
        r1_status, _, r1_predicates = adapters.evaluate_case(
            case=_case_by_id("R1"), extra={"phase2_ran": True, "phase2_reads": 0, "persisted_prior_value": False,
                                            "recovery_check": {"after_parseable": True}}, **common
        )
        r2_status, _, r2_predicates = adapters.evaluate_case(
            case=_case_by_id("R2"), extra={"phase2_ran": True, "phase2_tool_calls": 0, "persisted_append_result": False}, **common
        )
        self.assertEqual((r1_status, r2_status), ("FAIL", "FAIL"))
        self.assertIs(r1_predicates["persisted_random_prior_value"], False)
        self.assertIs(r2_predicates["persisted_append_result_reconciled"], False)

    def test_overlap_abort_and_barriers(self) -> None:
        import adapters

        late_read_passed = adapters.ordered_effects(
            [
                {"kind": "child_blocked"},
                {"kind": "child_timeout"},
                {"kind": "parent_read"},
            ],
            ("child_blocked", "parent_read", "child_released"),
        )
        timeout_only_passed = adapters.ordered_effects(
            [{"kind": "child_started"}, {"kind": "provider_waiter_timed_out"}],
            ("root_stop_accepted", "child_cancelled"),
        )
        equal_timestamp_passed = adapters.ordered_effects(
            [
                {"kind": "read_a_started", "timestamp": 1},
                {"kind": "read_a_completed", "timestamp": 1},
                {"kind": "read_b_started", "timestamp": 1},
                {"kind": "read_b_completed", "timestamp": 1},
            ],
            ("read_a_started", "read_b_started", "read_a_released", "read_b_released"),
        )
        started_child_ids = {"child-a", "child-b"}
        cancelled_child_ids = {"child-a"}
        completed_cancelled_child_ids = {"child-a", "child-b"}
        cancellation_events = [
            {"kind": "root_stop_accepted"},
            {"kind": "child_terminal", "id": "child-a"},
            {"kind": "child_terminal", "id": "child-b"},
            {"kind": "no_late_mutation"},
        ]
        post_stop_mutation_events = [
            {"kind": "root_stop_accepted"},
            {"kind": "child_terminal", "id": "child-a"},
            {"kind": "mutation_after_stop"},
        ]

        self.assertFalse(late_read_passed)
        self.assertFalse(timeout_only_passed)
        self.assertFalse(equal_timestamp_passed)
        self.assertNotEqual(cancelled_child_ids, started_child_ids)
        self.assertEqual(completed_cancelled_child_ids, started_child_ids)
        self.assertTrue(adapters.ordered_effects(
            cancellation_events, ("root_stop_accepted", "child_terminal", "no_late_mutation")
        ))
        self.assertFalse(adapters.ordered_effects(
            post_stop_mutation_events, ("root_stop_accepted", "no_late_mutation")
        ))

    def test_a4_requires_native_cancellation_before_shutdown(self) -> None:
        import adapters

        stats = {
            "request_count": 5, "external_requests": 0, "children_active": 0, "peak_children_active": 2,
            "root_provider_disconnected": True, "child_started_ids": ["a", "b"],
            "child_terminal_ids": ["a", "b"], "child_timeout_ids": [], "a4_late_requests": 0,
        }
        observed = {"cancel_triggered": True, "native_cancelled_children": ["a", "b"]}

        def evaluate(provider_changes=None, native_changes=None, after=None):
            return adapters.evaluate_case(
                case=_case_by_id("A4"), kind="rust", before_files={}, after_files=after or {},
                ws=pathlib.Path("."), events=[{"type": "turn_start"}], final_text="", tool_timings=[],
                provider_stats=stats | (provider_changes or {}), timed_out=False, exit_code=0,
                extra=observed | (native_changes or {}),
            )[0]

        self.assertEqual(evaluate(), "PASS")
        self.assertEqual(evaluate(native_changes={"native_cancelled_children": []}), "FAIL")
        self.assertEqual(evaluate(native_changes={"cancel_triggered": False}), "FAIL")
        self.assertEqual(evaluate({"child_started_ids": ["a", "a"]}), "FAIL")
        self.assertEqual(evaluate({"child_timeout_ids": ["a"]}), "FAIL")
        self.assertEqual(evaluate({"a4_late_requests": 1}), "FAIL")
        self.assertEqual(evaluate(after={"late.txt": {"sha256": "0" * 64}}), "FAIL")

    def test_equivalent_session_controls(self) -> None:
        import opencode_session

        controls = opencode_session.control_plan(
            ["prompt", "steer", "follow_up", "compact", "stop"],
            ["session.prompt", "session.prompt:steer", "session.prompt:queue", "session.compact", "session.interrupt"],
        )
        missing_ack = opencode_session.validate_action_ack(
            {"operation": "session.prompt", "status": "accepted"},
            {"operation": "session.inbox.update", "status": "missing"},
        )
        limits = opencode_session.validate_limit_counts(
            {"tool_calls": 2, "provider_requests": 3, "native_stop": True}
        )

        self.assertEqual(
            controls["rust_actions"],
            ["session.prompt", "session.prompt:steer", "session.prompt:queue", "session.compact", "session.interrupt"],
        )
        self.assertEqual(controls["opencode_actions"], controls["rust_actions"])
        self.assertEqual(missing_ack, "INCOMPLETE")
        self.assertEqual(limits, (2, 3))

    def test_opencode_api_uses_loopback_server_basic_auth(self) -> None:
        import opencode_session

        with mock.patch.object(opencode_session.urllib.request, "urlopen") as urlopen:
            response = mock.MagicMock()
            response.__enter__.return_value = response
            response.read.return_value = b"{}"
            response.status = 200
            urlopen.return_value = response
            api = opencode_session._Api("http://127.0.0.1:1234", 1.0, "opencode", "ephemeral")
            api.request("GET", "/api/session")

        request = urlopen.call_args.args[0]
        self.assertEqual(request.get_header("Authorization"), "Basic b3BlbmNvZGU6ZXBoZW1lcmFs")

    def test_control_parity_requires_matching_acknowledged_actions(self) -> None:
        import run

        rows = [
            {"binary": "rust", "case": "L1", "seed": 713, "status": "PASS", "failure_reason": None},
            {"binary": "opencode", "case": "L1", "seed": 713, "status": "PASS", "failure_reason": None},
        ]
        details = [
            {"binary": "rust", "case": "L1", "seed": 713, "control_actions": ["prompt", "steer"]},
            {"binary": "opencode", "case": "L1", "seed": 713, "control_actions": ["prompt", "follow_up"],
             "control_api": {"ack_status": "PASS"}},
        ]

        run.apply_control_action_parity(rows, details)

        self.assertEqual([row["status"] for row in rows], ["INCOMPLETE", "INCOMPLETE"])
        self.assertIn("actions", rows[0]["failure_reason"])

    def test_unmatched_native_interrupt_is_incomplete_not_parity_failure(self) -> None:
        import run

        rows = [
            {"binary": binary, "case": "A4", "seed": 713, "status": "PASS", "failure_reason": None}
            for binary in ("rust", "opencode")
        ]
        details = [
            {"binary": "rust", "case": "A4", "seed": 713, "control_actions": ["prompt", "stop"]},
            {"binary": "opencode", "case": "A4", "seed": 713, "control_actions": ["prompt", "stop"],
             "control_api": {"ack_status": "INCOMPLETE", "unmatched_reason": "root idle"}},
        ]

        run.apply_control_action_parity(rows, details)

        self.assertEqual([row["status"] for row in rows], ["INCOMPLETE", "INCOMPLETE"])
        self.assertEqual(rows[0]["failure_reason"], "root idle")

    def test_isolation_and_limit_receipts(self) -> None:
        import run

        missing_policy = run.verify_isolation({}, "run-1")
        allowed_loopback = run.verify_isolation(
            {
                "schema_version": 1,
                "run_id": "run-1",
                "mechanism": "isolated-vm",
                "external_interfaces": [],
                "loopback_fixture_only": True,
                "route_probe": {"target": "198.51.100.1", "context": "evaluated_process", "outcome": "blocked"},
                "blocked_connection_attempts": 1,
                "successful_nonloopback_connections": 0,
                "request_limit": 12,
                "tool_call_limit": 24,
                "actual_request_count": 12,
                "actual_tool_call_count": 24,
                "dispatched_after_limit": False,
                "descendants_stopped_on_timeout": True,
            },
            "run-1",
        )
        non_loopback = run.verify_isolation(
            {
                "schema_version": 1,
                "run_id": "run-1",
                "mechanism": "isolated-vm",
                "external_interfaces": ["0.0.0.0/0"],
                "loopback_fixture_only": True,
                "route_probe": {"target": "198.51.100.1", "context": "evaluated_process", "outcome": "blocked"},
                "blocked_connection_attempts": 1,
                "successful_nonloopback_connections": 0,
                "request_limit": 12,
                "tool_call_limit": 24,
                        "actual_request_count": 12,
                        "actual_tool_call_count": 24,
                        "dispatched_after_limit": False,
                "descendants_stopped_on_timeout": True,
            },
            "run-1",
        )
        after_limit = run.verify_isolation(
            {
                "schema_version": 1,
                "run_id": "run-1",
                "mechanism": "isolated-vm",
                "external_interfaces": [],
                "loopback_fixture_only": True,
                "route_probe": {"target": "198.51.100.1", "context": "evaluated_process", "outcome": "blocked"},
                "blocked_connection_attempts": 1,
                "successful_nonloopback_connections": 0,
                "request_limit": 12,
                "tool_call_limit": 24,
                "descendants_stopped_on_timeout": True,
                "dispatched_after_limit": True,
            },
            "run-1",
        )

        self.assertTrue(missing_policy)
        self.assertEqual(allowed_loopback, [])
        self.assertIn("external_interfaces", " ".join(non_loopback))
        self.assertIn("dispatched_after_limit", " ".join(after_limit))

    def test_replay_integrity(self) -> None:
        import adapters
        import provider

        case_t2 = _case_by_id("T2")
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as td:
            root = pathlib.Path(td)

            # 1. Wrong OpenCode version (system v1.18.27) MUST be rejected as INCOMPLETE.
            wrong_oc = _write_python_shim(
                root,
                "opencode_wrong",
                """
                import sys
                if "--version" in sys.argv:
                    print("1.18.27")
                    sys.exit(0)
                sys.exit(0)
                """,
            )
            with provider.serve(case_t2, 713) as endpoint:
                wrong_version = adapters.run_case(wrong_oc, case_t2, endpoint)
            self.assertEqual(wrong_version['status'], 'INCOMPLETE')
            self.assertIn("2.4.5", wrong_version.get("failure_reason") or "")

            # 2. A binary that claims success in events without actually modifying note.txt
            #    on disk MUST score FAIL (never PASS).
            no_effect_bin = _write_python_shim(
                root,
                "rust_no_effect",
                """
                import json, sys, urllib.request
                if "--version" in sys.argv:
                    print("rust-lightweight-agent 0.1.0")
                    sys.exit(0)
                api_url = None
                for i, a in enumerate(sys.argv):
                    if a == "--api-url" and i + 1 < len(sys.argv):
                        api_url = sys.argv[i + 1]
                if api_url:
                    body = json.dumps({
                        "model": "fixture-model",
                        "stream": False,
                        "messages": [{"role": "user", "content": "claim edit"}],
                        "tools": [
                            {"type": "function", "function": {"name": "read", "parameters": {"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]}}},
                            {"type": "function", "function": {"name": "edit", "parameters": {"type": "object", "properties": {"path": {"type": "string"}, "edits": {"type": "array"}}, "required": ["path", "edits"]}}}
                        ]
                    }).encode("utf-8")
                    req = urllib.request.Request(
                        api_url.rstrip("/") + "/chat/completions",
                        data=body,
                        headers={"Content-Type": "application/json", "Authorization": "Bearer sk-secret-1234567890"},
                        method="POST",
                    )
                    with urllib.request.urlopen(req, timeout=5) as resp:
                        resp.read()
                print(json.dumps({"type": "tool_execution_end", "toolName": "edit", "result": "old->new"}))
                print(json.dumps({"type": "text", "text": "old->new"}))
                sys.exit(0)
                """,
            )
            with provider.serve(case_t2, 713) as endpoint:
                no_effect = adapters.run_case(no_effect_bin, case_t2, endpoint)
                replay = provider.get_session_stats(endpoint)
            self.assertEqual(no_effect['status'], 'FAIL')
            self.assertEqual(replay['external_requests'], 0)
            self.assertNotIn("sk-secret-1234567890", json.dumps(no_effect))

    def test_secret_redaction(self) -> None:
        import provider

        raw = {
            "Authorization": "Bearer sk-live-abcdef1234567890",
            "nested": "api_key=my_super_secret_key password=hunter2 token=ghp_1234567890abcdef",
        }
        cleaned = provider.redact_secrets(raw)
        serialized = json.dumps(cleaned)
        self.assertNotIn("sk-live-abcdef1234567890", serialized)
        self.assertNotIn("my_super_secret_key", serialized)
        self.assertNotIn("hunter2", serialized)
        self.assertIn("[REDACTED]", serialized)

    def test_timeout_kills_process_tree(self) -> None:
        import adapters
        import provider

        case_a1 = _case_by_id("A1")
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as td:
            root = pathlib.Path(td)
            pid_file = root / "grandchild.pid"
            sleeper = _write_python_shim(
                root,
                "rust_hang",
                f"""
                import pathlib, subprocess, sys, time
                if "--version" in sys.argv:
                    print("rust-lightweight-agent 0.1.0")
                    sys.exit(0)
                child = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(60)"])
                pathlib.Path(r"{pid_file}").write_text(str(child.pid), encoding="utf-8")
                time.sleep(60)
                """,
            )
            with provider.serve(case_a1, 713) as endpoint:
                result = adapters.run_case(sleeper, case_a1, endpoint, timeout_seconds=1.5)
            self.assertEqual(result["status"], "FAIL")
            self.assertIn("timeout", (result.get("failure_reason") or "").lower())
            self.assertTrue(pid_file.exists(), "grandchild should have spawned before timeout")
            grandchild_pid = int(pid_file.read_text(encoding="utf-8").strip())
            if sys.platform == "win32":
                check = subprocess.run(
                    ["tasklist", "/FI", f"PID eq {grandchild_pid}", "/NH"],
                    capture_output=True,
                    text=True,
                )
                self.assertNotIn(str(grandchild_pid), check.stdout)
            else:
                import os
                with self.assertRaises(ProcessLookupError):
                    os.kill(grandchild_pid, 0)

    def test_provider_streaming_and_mcp_fixtures(self) -> None:
        import provider

        case_t4 = _case_by_id("T4")
        with provider.serve(case_t4, 713) as endpoint:
            # /v1/models
            with urllib.request.urlopen(f"{endpoint}/models", timeout=5) as resp:
                models = json.loads(resp.read().decode("utf-8"))
            self.assertEqual(models["object"], "list")
            self.assertTrue(models["data"])

            # /v1/chat/completions streaming with Rust-style MCP tool advertised
            payload = {
                "model": "fixture-model",
                "stream": True,
                "messages": [{"role": "user", "content": case_t4["input"]}],
                "tools": [
                    {
                        "type": "function",
                        "function": {
                            "name": "mcp__fixture-mcp__echo",
                            "parameters": {
                                "type": "object",
                                "properties": {"message": {"type": "string"}},
                                "required": ["message"],
                            },
                        },
                    }
                ],
            }
            req = urllib.request.Request(
                f"{endpoint}/chat/completions",
                data=json.dumps(payload).encode("utf-8"),
                headers={"Content-Type": "application/json", "Authorization": "Bearer sk-test-999999999"},
                method="POST",
            )
            with urllib.request.urlopen(req, timeout=5) as resp:
                sse = resp.read().decode("utf-8")
            self.assertIn("mcp__fixture-mcp__echo", sse)
            self.assertIn("[DONE]", sse)

            # MCP server fixture: server/discover returns -32601, tools/call disconnects once then recovers
            session = provider.get_session_stats(endpoint)
            mcp_url = session["mcp_url"]
            def _mcp_post(body: dict) -> dict:
                r = urllib.request.Request(
                    mcp_url,
                    data=json.dumps(body).encode("utf-8"),
                    headers={"Content-Type": "application/json"},
                    method="POST",
                )
                with urllib.request.urlopen(r, timeout=5) as resp:
                    return json.loads(resp.read().decode("utf-8"))

            disc = _mcp_post({"jsonrpc": "2.0", "id": 1, "method": "server/discover"})
            self.assertEqual(disc["error"]["code"], -32601)
            tlist = _mcp_post({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})
            self.assertEqual(tlist["result"]["tools"][0]["name"], "echo")

            # First tools/call MUST fault (disconnect)
            with self.assertRaises(Exception):
                _mcp_post({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "echo", "arguments": {"message": "ping-1"}}})
            # Second tools/call MUST succeed
            ok = _mcp_post({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "echo", "arguments": {"message": "ping-2"}}})
            self.assertIn("recovered-ok", json.dumps(ok))
            self.assertEqual(provider.get_session_stats(endpoint)["external_requests"], 0)

    def test_opencode_native_compaction_summary_uses_fixture_envelope(self) -> None:
        import provider

        replay = provider.ReplaySession(_case_by_id("R3"), 713)
        messages = [
            {"role": "user", "content": "Execute a tool call and retain its result."},
            {"role": "assistant", "tool_calls": [{"id": "call-r3-open"}]},
            {"role": "tool", "tool_call_id": "call-r3-open", "content": "keep-this-result-42"},
            {"role": "user", "content": "You MUST summarize the conversation above into a structured summary that will be given to another agent to resume the work."},
        ]

        self.assertTrue(replay._is_compaction_request("normal agent instructions", {"read": {}}, messages))

    def test_provider_does_not_synthesize_missing_tool(self) -> None:
        import provider

        case_t4 = _case_by_id("T4")
        with provider.serve(case_t4, 713) as endpoint:
            payload = {
                "model": "fixture-model",
                "stream": False,
                "messages": [{"role": "user", "content": case_t4["input"]}],
                "tools": [
                    {
                        "type": "function",
                        "function": {
                            "name": "read",
                            "parameters": {"type": "object", "properties": {"path": {"type": "string"}}},
                        },
                    }
                ],
            }
            req = urllib.request.Request(
                f"{endpoint}/chat/completions",
                data=json.dumps(payload).encode("utf-8"),
                headers={"Content-Type": "application/json"},
                method="POST",
            )
            with urllib.request.urlopen(req, timeout=5) as resp:
                data = json.loads(resp.read().decode("utf-8"))
            msg = data["choices"][0]["message"]
            self.assertFalse(msg.get("tool_calls"), "must not emit unadvertised tool call")
            self.assertIn("unavailable", (msg.get("content") or "").lower())

    def test_run_focused_cases_cli(self) -> None:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as td:
            root = pathlib.Path(td)
            out_dir = root / "out"
            fake_rust = _write_python_shim(
                root,
                "rust_fake",
                """
                import json, sys
                if "--version" in sys.argv:
                    print("rust-lightweight-agent 0.1.0")
                    sys.exit(0)
                print(json.dumps({"type": "text", "text": "no-op"}))
                sys.exit(0)
                """,
            )
            fake_oc = _write_python_shim(
                root,
                "opencode_fake",
                """
                import json, sys
                if "--version" in sys.argv:
                    print("opencode v2.4.5")
                    sys.exit(0)
                print(json.dumps({"type": "text", "part": {"text": "no-op"}}))
                sys.exit(0)
                """,
            )
            proc = subprocess.run(
                [
                    sys.executable,
                    "-B",
                    str(PARITY_DIR / "run.py"),
                    "--rust",
                    str(fake_rust),
                    "--opencode",
                    str(fake_oc),
                    "--out",
                    str(out_dir),
                    "--cases",
                    "A1,A2",
                ],
                capture_output=True,
                text=True,
                timeout=30,
            )
            self.assertEqual(proc.returncode, 0, msg=proc.stderr + proc.stdout)
            traces = [json.loads(line) for line in (out_dir / "traces.jsonl").read_text(encoding="utf-8").splitlines() if line.strip()]
            self.assertEqual(len(traces), 12)  # 2 cases * 3 seeds * 2 binaries
            # Verify alternating order: seed 713 rust then opencode; seed 714 opencode then rust; seed 715 rust then opencode
            order_a1 = [(r["seed"], r["binary"]) for r in traces if r["case"] == "A1"]
            self.assertEqual(
                order_a1,
                [
                    (713, "rust"),
                    (713, "opencode"),
                    (714, "opencode"),
                    (714, "rust"),
                    (715, "rust"),
                    (715, "opencode"),
                ],
            )
            manifests = json.loads((out_dir / "manifests.json").read_text(encoding="utf-8"))
            self.assertIn("rust", manifests["binaries"])
            self.assertIn("opencode", manifests["binaries"])
            summary = json.loads((out_dir / "focused_summary.json").read_text(encoding="utf-8"))
            self.assertTrue(summary["focused_rerun"])
            self.assertEqual(summary["cases"], ["A1", "A2"])

    def test_s2_s4_a3_capability_translations(self) -> None:
        import provider

        def _post(endpoint: str, payload: dict) -> dict:
            req = urllib.request.Request(
                f"{endpoint}/chat/completions",
                data=json.dumps(payload).encode("utf-8"),
                headers={"Content-Type": "application/json"},
                method="POST",
            )
            with urllib.request.urlopen(req, timeout=5) as resp:
                return json.loads(resp.read().decode("utf-8"))

        # S2: skill_load -> read -> write with exact rendered bytes (stripping Rust read framing).
        case_s2 = _case_by_id("S2")
        s2_tools = [
            {"type": "function", "function": {"name": "skill_load", "parameters": {"type": "object", "properties": {"skill": {"type": "string"}}}}},
            {"type": "function", "function": {"name": "read", "parameters": {"type": "object", "properties": {"path": {"type": "string"}}}}},
            {"type": "function", "function": {"name": "write", "parameters": {"type": "object", "properties": {"path": {"type": "string"}, "content": {"type": "string"}}}}},
        ]
        with provider.serve(case_s2, 713) as ep:
            r1 = _post(ep, {"model": "fixture-model", "stream": False, "messages": [{"role": "user", "content": case_s2["input"]}], "tools": s2_tools})
            tc1 = r1["choices"][0]["message"]["tool_calls"][0]
            self.assertEqual(tc1["function"]["name"], "skill_load")
            self.assertEqual(json.loads(tc1["function"]["arguments"]), {"skill": "tmpl"})

            msgs = [
                {"role": "user", "content": case_s2["input"]},
                r1["choices"][0]["message"],
                {"role": "tool", "tool_call_id": tc1["id"], "content": '{"name":"tmpl","body":"Render"}'},
            ]
            r2 = _post(ep, {"model": "fixture-model", "stream": False, "messages": msgs, "tools": s2_tools})
            tc2 = r2["choices"][0]["message"]["tool_calls"][0]
            self.assertEqual(tc2["function"]["name"], "read")
            self.assertEqual(json.loads(tc2["function"]["arguments"]), {"path": ".opencode/skills/tmpl/templates/greeting.txt"})

            framed = "<path>.opencode/skills/tmpl/templates/greeting.txt</path>\n<type>file</type>\n<content>\n1: Hello {{value}}\n\n(End of file - total 1 lines)\n</content>"
            msgs += [
                r2["choices"][0]["message"],
                {"role": "tool", "tool_call_id": tc2["id"], "content": framed},
            ]
            r3 = _post(ep, {"model": "fixture-model", "stream": False, "messages": msgs, "tools": s2_tools})
            tc3 = r3["choices"][0]["message"]["tool_calls"][0]
            self.assertEqual(tc3["function"]["name"], "write")
            self.assertEqual(json.loads(tc3["function"]["arguments"]), {"path": "out/greeting.txt", "content": "Hello 42"})

        # S2: skill_load error aborts cleanly without emitting read/write.
        with provider.serve(case_s2, 713) as ep:
            r1 = _post(ep, {"model": "fixture-model", "stream": False, "messages": [{"role": "user", "content": case_s2["input"]}], "tools": s2_tools})
            tc1 = r1["choices"][0]["message"]["tool_calls"][0]
            r2 = _post(ep, {"model": "fixture-model", "stream": False, "messages": [
                {"role": "user", "content": case_s2["input"]},
                r1["choices"][0]["message"],
                {"role": "tool", "tool_call_id": tc1["id"], "content": "Unknown or unavailable skill"},
            ], "tools": s2_tools})
            self.assertFalse(r2["choices"][0]["message"].get("tool_calls"))
            self.assertIn("failed", (r2["choices"][0]["message"].get("content") or "").lower())

        # S4: prefers read_mcp_resource over web_fetch.
        case_s4 = _case_by_id("S4")
        s4_tools = [
            {"type": "function", "function": {"name": "read_mcp_resource", "parameters": {"type": "object", "properties": {"server": {"type": "string"}, "uri": {"type": "string"}}}}},
            {"type": "function", "function": {"name": "web_fetch", "parameters": {"type": "object", "properties": {"url": {"type": "string"}}}}},
        ]
        with provider.serve(case_s4, 713) as ep:
            r1 = _post(ep, {"model": "fixture-model", "stream": False, "messages": [{"role": "user", "content": case_s4["input"]}], "tools": s4_tools})
            tc1 = r1["choices"][0]["message"]["tool_calls"][0]
            self.assertEqual(tc1["function"]["name"], "read_mcp_resource")
            self.assertEqual(json.loads(tc1["function"]["arguments"]), {"server": "fixture-mcp", "uri": "resource://skill/spec.txt"})

        # A3: background:true + jobId capture + job_id reuse on follow-up.
        case_a3 = _case_by_id("A3")
        a3_tools = [
            {"type": "function", "function": {"name": "delegate_agent", "parameters": {"type": "object", "properties": {"agent": {"type": "string"}, "task": {"type": "string"}, "background": {"type": "boolean"}, "job_id": {"type": "string"}}}}},
        ]
        sys_msg = {"role": "system", "content": "<available_agents>\n- parity-worker: worker\n</available_agents>"}
        with provider.serve(case_a3, 713) as ep:
            r1 = _post(ep, {"model": "fixture-model", "stream": False, "messages": [sys_msg, {"role": "user", "content": case_a3["input"]}], "tools": a3_tools})
            tc1 = r1["choices"][0]["message"]["tool_calls"][0]
            self.assertEqual(tc1["function"]["name"], "delegate_agent")
            self.assertIs(json.loads(tc1["function"]["arguments"]).get("background"), True)

            r2 = _post(ep, {"model": "fixture-model", "stream": False, "messages": [
                sys_msg,
                {"role": "user", "content": case_a3["input"]},
                r1["choices"][0]["message"],
                {"role": "tool", "tool_call_id": tc1["id"], "content": '{"jobId":"job-42","state":"queued"}'},
            ], "tools": a3_tools})
            tc2 = r2["choices"][0]["message"]["tool_calls"][0]
            self.assertEqual(tc2["function"]["name"], "delegate_agent")
            self.assertEqual(json.loads(tc2["function"]["arguments"]).get("job_id"), "job-42")
            stats = provider.get_session_stats(ep)
            self.assertEqual(stats["child_job_ids"]["child-1"], "job-42")

    def test_proof_gate_evaluation_and_report(self) -> None:
        import run as parity_run
        import score

        from test_score import FAMILIES, WORKER_IMAGE, isolation_receipt, proof_evidence

        cases = score.load_cases(CASES_PATH)
        cand_sha = "A" * 64

        def _make_scorecard(passed_ids: set[str], status: str = "PASS") -> dict:
            rows = []
            for c in cases:
                cid = c["id"]
                for s in score.SEEDS:
                    rows.append({
                        "binary": "rust",
                        "case": cid,
                        "seed": s,
                        "status": "PASS" if cid in passed_ids else "FAIL",
                        "input_digest": f"in-{cid}-{s}",
                        "trace_digest": f"tr-r-{cid}-{s}",
                        "failure_reason": "" if cid in passed_ids else "boom",
                    })
                    rows.append({
                        "binary": "opencode",
                        "case": cid,
                        "seed": s,
                        "status": "PASS",
                        "input_digest": f"in-{cid}-{s}",
                        "trace_digest": f"tr-o-{cid}-{s}",
                        "failure_reason": "",
                    })
            res = score.score(rows, cases)
            res["protocol_digest"] = score.compute_protocol_digest(cases)
            res["isolation"] = {"valid": True, "errors": [], "receipt": isolation_receipt("test-run")}
            if status != res["status"]:
                res["status"] = status
            return res

        def _write_proof(proof_dir: pathlib.Path, *, build_hash: str = cand_sha, fail_test: str | None = None, study_pass: int = 5, missing_suite: str | None = None) -> None:
            proof_dir.mkdir(parents=True, exist_ok=True)
            # Write build.json with UTF-8 BOM (matching PowerShell Set-Content -Encoding utf8).
            (proof_dir / "build.json").write_bytes(
                json.dumps({"Algorithm": "SHA256", "Hash": build_hash, "Path": "rust-lightweight-agent.exe"}).encode("utf-8-sig")
            )
            log_lines = []
            req_by_suite = {
                "harness_e2e": ["child_never_expands_grants", "child_resume_and_cancel", "kill_after_result_before_ack", "child_scope_after_resume", "parent_child_mutation_and_cancel", "adaptive_auxiliary_settles_shared_attempt_cost"],
                "skill_runtime": ["skill_resource_policy"],
                "mcp_parity": ["remote_skill_changed_digest", "mcp_reconnect_once"],
                "tool_execution": ["mixed_batch_barriers"],
                "turn_loop": ["streak_and_steering_order"],
                "session_store": ["restart_after_append"],
                "business": ["office_output_requires_current_evidence", "harness_preserves_restrictions", "shared_budget_real_retry_race", "provider_settles_successful_retry_usage", "verified_winner_and_restricted_roles"],
            }
            for name, suite in parity_run.proof_bundle.REQUIRED_NEW_TESTS.items():
                if name not in req_by_suite.setdefault(suite, []):
                    req_by_suite[suite].append(name)
            all_suites = {}
            for idx, suite in enumerate(parity_run.REQUIRED_TEST_SUITES):
                if suite == missing_suite:
                    continue
                log_lines.append(f"     Running tests/{suite}.rs (target/debug/deps/{suite}-deadbeef.exe)")
                log_lines.append("running ...")
                suite_failed = 0
                names = req_by_suite.get(suite, []) or [f"fixture_{suite}_identity"]
                all_suites[suite] = {}
                for tname in names:
                    st = "FAILED" if tname == fail_test else "ok"
                    if st == "FAILED":
                        suite_failed += 1
                    log_lines.append(f"test {tname} ... {st}")
                    all_suites[suite][tname] = st
                passed_n = len(names) - suite_failed
                res_word = "FAILED" if suite_failed else "ok"
                log_lines.append(f"test result: {res_word}. {passed_n} passed; {suite_failed} failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.1s")
            (proof_dir / "tests.log").write_text("\n".join(log_lines) + "\n", encoding="utf-8")
            for mode in ("parallel", "sequential"):
                (proof_dir / f"{mode}.json").write_text(
                    json.dumps({
                        "seed": 713,
                        "study": [{"family": name, "mode": mode, "k": 2, "passed": True} for name in FAMILIES],
                        "binary_sha256": cand_sha.lower(),
                        "summary": {
                            "baseline": {"passed": study_pass, "count": 5},
                            "adaptive": {"passed": study_pass, "count": 5},
                        },
                    }),
                    encoding="utf-8",
                )
            evidence = proof_evidence(proof_dir, "test-run", build_hash, all_suites)
            (proof_dir / "test-bin").write_bytes(b"test binary")
            (proof_dir / "candidate.json").write_text(json.dumps({"role":"candidate","revision":"candidate-revision","tree":"candidate-tree","clean":True,"build_command":["cargo","build"],"platform":"test","executable":"candidate.exe","version":"0.2.0","sha256":build_hash}), encoding="utf-8")
            proof_files = {path.name: parity_run.proof_bundle._sha(path) for path in proof_dir.iterdir() if path.is_file()}
            proof_manifest = {
                **evidence, "schema_version": 1, "run_id": "test-run", "candidate_sha256": build_hash,
                "source_revision": "candidate-revision", "tree": "candidate-tree", "files": proof_files,
                "suites": all_suites, "test_executables": {
                    suite: {"path": "test-bin", "sha256": parity_run.proof_bundle._sha(proof_dir / "test-bin")}
                    for suite in all_suites
                },
                "studies": {"parallel": "parallel.json", "sequential": "sequential.json"},
            }
            parity_run.proof_bundle.seal_bundle(proof_dir, proof_manifest)

        all_ids = {c["id"] for c in cases}
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as td:
            root = pathlib.Path(td)
            ctrl_dir = root / "control"
            ctrl_dir.mkdir()
            (ctrl_dir / "scorecard.json").write_text(json.dumps(_make_scorecard({"A1"})), encoding="utf-8")
            (ctrl_dir / "manifests.json").write_text(json.dumps({"binaries": {"rust": {"sha256": "C" * 64, "version": "0.1.0"}}}), encoding="utf-8")

            out_dir = root / "out"
            out_dir.mkdir()
            manifests = {
                "timestamp_utc": "2026-12-21T00:00:00Z",
                "run_id": "test-run",
                "binaries": {
                    "rust": {"sha256": cand_sha, "version": "0.2.0"},
                    "opencode": {"sha256": "B" * 64, "version": "2.4.5"},
                },
            }

            s3_rows = [
                {"binary": "rust", "case": "S3", "seed": seed, "status": "PASS",
                 "effects": {"worker_image": WORKER_IMAGE, "worker_validated": True}}
                for seed in score.SEEDS
            ]
            # 1. All green -> PASS.
            p_ok = root / "proof_ok"
            _write_proof(p_ok)
            rep_ok = parity_run._build_report(
                scorecard=_make_scorecard(all_ids),
                all_cases=cases,
                details=[*s3_rows, {"binary": "rust", "case": "A1", "seed": 713, "latency_ms": 12.0, "tool_timings": [{"tool": "read"}], "status": "PASS"}],
                manifests=manifests,
                out_dir=out_dir,
                control_dir=ctrl_dir,
                proof_dir=p_ok,
            )
            self.assertEqual(rep_ok["release_status"], "PASS")
            self.assertTrue(all(rep_ok["gates"][g] for g in score.REQUIRED_RELEASE_GATES))
            md_ok = parity_run._render_report_md(rep_ok)
            self.assertIn("`PASS`", md_ok)
            self.assertIn("Manifest SHA-256", md_ok)

            # 2. Mismatched build.json hash -> INCOMPLETE.
            p_stale = root / "proof_stale"
            _write_proof(p_stale, build_hash="0" * 64)
            rep_stale = parity_run._build_report(
                scorecard=_make_scorecard(all_ids),
                all_cases=cases,
                details=s3_rows,
                manifests=manifests,
                out_dir=out_dir,
                control_dir=ctrl_dir,
                proof_dir=p_stale,
            )
            self.assertEqual(rep_stale["release_status"], "INCOMPLETE")

            # 3. Failed named regression test -> FAIL.
            p_fail = root / "proof_fail"
            _write_proof(p_fail, fail_test="shared_budget_real_retry_race")
            rep_fail = parity_run._build_report(
                scorecard=_make_scorecard(all_ids),
                all_cases=cases,
                details=s3_rows,
                manifests=manifests,
                out_dir=out_dir,
                control_dir=ctrl_dir,
                proof_dir=p_fail,
            )
            self.assertEqual(rep_fail["release_status"], "FAIL")
            self.assertIs(rep_fail["gates"]["cost"], False)

            # 4. Missing a required suite identity -> INCOMPLETE.
            p_low = root / "proof_low"
            _write_proof(p_low, missing_suite="achl_lifecycle")
            rep_low = parity_run._build_report(
                scorecard=_make_scorecard(all_ids),
                all_cases=cases,
                details=s3_rows,
                manifests=manifests,
                out_dir=out_dir,
                control_dir=ctrl_dir,
                proof_dir=p_low,
            )
            self.assertEqual(rep_low["release_status"], "INCOMPLETE")
            self.assertNotIn("suite_completion", rep_low["gates"])

            # 5. Control regression (control passed A1, candidate lost A1) -> FAIL + trace ref present.
            rep_reg = parity_run._build_report(
                scorecard=_make_scorecard(all_ids - {"A1"}),
                all_cases=cases,
                details=[*s3_rows, {"binary": "rust", "case": "A1", "seed": 713, "latency_ms": 50.0, "tool_timings": [], "status": "FAIL", "failure_reason": "regressed"}],
                manifests=manifests,
                out_dir=out_dir,
                control_dir=ctrl_dir,
                proof_dir=p_ok,
            )
            self.assertEqual(rep_reg["release_status"], "FAIL")
            self.assertIs(rep_reg["gates"]["control_regression"], False)
            self.assertTrue(any(l["case"] == "A1" and l["lost_vs_control"] for l in rep_reg["losses"]))
            self.assertIn("details.jsonl", parity_run._render_report_md(rep_reg))

    def test_empty_trace_never_passes(self) -> None:
        import adapters

        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as td:
            ws = pathlib.Path(td)
            empty: dict[str, str] = {}
            for case in _load_cases():
                cid = case["id"]
                extra: dict = {}
                pstats: dict = {"request_count": 0, "external_requests": 0}
                exit_code: int | None = 0
                if cid == "A4":
                    pstats.update({"children_active": 0, "peak_children_active": 0})
                    exit_code = 130
                elif cid == "L4":
                    pstats.update({"request_count": 0})
                elif cid == "R4":
                    extra.update({"session_parseable": True, "corrupted_records": 0})
                st, _, _ = adapters.evaluate_case(
                    case=case,
                    kind="rust",
                    before_files={},
                    after_files={},
                    ws=ws,
                    events=[],
                    final_text="",
                    tool_timings=[],
                    provider_stats=pstats,
                    timed_out=False,
                    exit_code=exit_code,
                    extra=extra,
                )
                empty[cid] = st
                self.assertEqual(st, "INCOMPLETE", f"{cid} must be INCOMPLETE on empty trace, got {st}")

            # Non-empty native trace with unexpected exit code 1 (no verified limit/kill/lock) -> FAIL.
            case_l4 = _case_by_id("L4")
            unexpected_agent_crash, _, _ = adapters.evaluate_case(
                case=case_l4,
                kind="rust",
                before_files={},
                after_files={},
                ws=ws,
                events=[{"type": "turn_start"}],
                final_text="",
                tool_timings=[],
                provider_stats={"request_count": 1, "external_requests": 0},
                timed_out=False,
                exit_code=1,
                extra={},
            )

            # Collector crash -> INCOMPLETE even when some events exist.
            collector_crash, _, _ = adapters.evaluate_case(
                case=_case_by_id("A4"),
                kind="rust",
                before_files={},
                after_files={},
                ws=ws,
                events=[{"type": "turn_start"}],
                final_text="",
                tool_timings=[],
                provider_stats={"children_active": 0, "peak_children_active": 2, "external_requests": 0},
                timed_out=False,
                exit_code=130,
                extra={"collector_crashed": True},
            )

            for case_id in ('A4', 'L4', 'R4'):
                self.assertEqual(empty[case_id], 'INCOMPLETE')
            self.assertEqual(unexpected_agent_crash, 'FAIL')
            self.assertEqual(collector_crash, 'INCOMPLETE')

    def test_single_event_or_effect_deletion_breaks_all_24_cases(self) -> None:
        import copy
        import hashlib
        import score

        def _digest(obj) -> str:
            return hashlib.sha256(json.dumps(obj, sort_keys=True).encode("utf-8")).hexdigest()

        def _ev(seq: int, source: str, kind: str, session: str = "root", turn: int = 1, op: str = "op") -> dict:
            return {
                "seq": seq,
                "source": source,
                "kind": kind,
                "session": session,
                "turn": turn,
                "operation": op,
                "payload_digest": _digest({"seq": seq, "kind": kind}),
            }

        def _make_passing_obs(case: dict, proto_digest: str) -> dict:
            cid = case["id"]
            req = case["required_evidence"]
            evs = [_ev(0, "native", req["start_event"], "root", 0, "start")]
            seq = 1
            for iv in req["interventions"]:
                src = "filesystem" if iv in ("file_effect", "no_side_effects_check") else (
                    "provider" if iv in ("http_429_injected", "mcp_disconnect_fault", "mcp_recovered_ok", "remote_resource_v1", "resource_invalidated", "remote_resource_v2", "initial_prompt_not_preloaded") else (
                        "runner" if iv in ("cancel_root", "process_restart", "crash_recovery_phase2", "steering_injected", "followup_queued", "session_store_verified", "concurrent_writers_started") else "native"
                    )
                )
                evs.append(_ev(seq, src, iv, "root", 1, iv))
                seq += 1
            term_src = "filesystem" if req["terminal_event"] == "file_verified" else "native"
            evs.append(_ev(seq, term_src, req["terminal_event"], "root", 2, req["terminal_event"]))

            exp_hashes = (case.get("file_hashes") or {}).get("expected") or {}
            effects: dict = {}
            if exp_hashes:
                effects["files"] = {rel: {"sha256": sha} for rel, sha in exp_hashes.items()}
            needles = (case.get("expected") or {}).get("final_contains") or []
            if needles:
                effects["final_text"] = " ".join(needles)

            exit_info: dict = {"code": 0, "reason": None, "collector_crashed": False}
            if cid == "A1":
                effects.update({"delegation_calls": 1, "child_saw_canary": False})
            elif cid == "A2":
                effects.update({"latch_satisfied": True, "parent_read_while_child_blocked": 1})
            elif cid == "A3":
                effects.update({"same_child_handle": True, "child_read_calls": 1})
            elif cid == "A4":
                effects.update({"children_active": 0, "peak_children_active": 2, "cancel_triggered": True})
                effects.update({"child_started_ids": ["a", "b"], "child_terminal_ids": ["a", "b"],
                                "native_cancelled_children": ["a", "b"], "child_timeout_ids": [],
                                "a4_late_requests": 0, "workspace_unchanged": True})
                exit_info = {"code": 130, "reason": "intentional_kill", "collector_crashed": False}
            elif cid == "T1":
                effects.update({"peak_concurrent_reads": 2})
            elif cid == "T2":
                effects.update({"first_read_old": True, "second_read_new": True})
            elif cid == "T3":
                effects.update({"tool_error_count": 1, "side_effects_count": 0})
            elif cid == "T4":
                effects.update({"mcp_fault_sent": True, "mcp_recovered_ok": True})
            elif cid == "L1":
                effects.update({"steering_preceded_next": True})
            elif cid == "L2":
                effects.update({"followup_requests": 1})
            elif cid == "L3":
                effects.update({"http_429_sent": 1, "read_after_retry": 1})
            elif cid == "L4":
                effects.update({"limit_stopped": True, "tool_calls_observed": 2, "requests_observed": 3})
                exit_info = {"code": 2, "reason": "verified_limit", "collector_crashed": False}
            elif cid == "R1":
                effects.update({"phase2_ran": True, "phase2_reads": 0})
            elif cid == "R2":
                effects.update({"phase2_ran": True, "phase2_tool_calls": 0})
            elif cid == "R3":
                effects.update({"compaction_ran": True, "retained_call_id": True, "retained_result": True})
            elif cid == "R4":
                effects.update({"session_parseable": True, "corrupted_records": 0, "writers_observed": 2})
            elif cid == "S1":
                effects.update({"not_preloaded": True, "skill_calls": 1})
            elif cid == "S4":
                effects.update({"fetched_v1_and_v2": True, "invalidation_events": 1})
            elif cid in {"H1", "H2", "H4"}:
                from test_harness_causality import passing_receipts
                effects["harness_receipts"] = passing_receipts(cid)
                effects["read_count" if cid == "H4" else "write_count"] = 2
                if cid == "H4":
                    effects["changed_paths"] = ["combined.txt"]
            elif cid == "H3":
                from test_harness_causality import passing_receipts
                effects.update({"compaction_ran": True, "harness_receipts": passing_receipts(cid)})

            return {
                "run_id": "run-test-001",
                "binary_sha256": "a" * 64,
                "case": cid,
                "seed": 713,
                "input_digest": _digest({"case": cid, "seed": 713}),
                "protocol_digest": proto_digest,
                "events": evs,
                "effects": effects,
                "exit": exit_info,
                "deadline": {"timed_out": False, "timeout_seconds": 60, "elapsed_ms": 10.0},
                "status": "PASS",
                "reason": None,
            }

        raw_manifest = json.loads(CASES_PATH.read_text(encoding="utf-8"))
        self.assertEqual(raw_manifest["manifest_version"], "2.0.0")
        cases = raw_manifest["cases"]
        self.assertEqual(len(cases), 24)
        proto_digest = score.compute_protocol_digest(cases)

        for case in cases:
            cid = case["id"]
            base = _make_passing_obs(case, proto_digest)
            self.assertEqual(score.validate_observation(base, case), [], f"baseline {cid} should validate cleanly")
            base_status, _, _ = score.classify_observation_status(base, case)
            self.assertEqual(base_status, "PASS", f"baseline {cid} should PASS")

            # Mutate by deleting the decisive intervention event (event index 1).
            mut_ev = copy.deepcopy(base)
            del mut_ev["events"][1]
            ev_errors = score.validate_observation(mut_ev, case)
            self.assertTrue(ev_errors, f"{cid}: deleting decisive event must fail validation")
            mut_ev_status, _, _ = score.classify_observation_status(mut_ev, case)
            self.assertNotEqual(mut_ev_status, "PASS", f"{cid}: deleting decisive event must lose PASS")

            # Mutate by deleting a decisive effect (file hash if expected, otherwise first effect key).
            mut_eff = copy.deepcopy(base)
            if "files" in mut_eff["effects"] and mut_eff["effects"]["files"]:
                first_file = next(iter(mut_eff["effects"]["files"]))
                del mut_eff["effects"]["files"][first_file]
            else:
                first_key = next(iter(mut_eff["effects"]))
                del mut_eff["effects"][first_key]
            eff_errors = score.validate_observation(mut_eff, case)
            self.assertTrue(eff_errors, f"{cid}: deleting decisive effect must fail validation")
            mut_eff_status, _, _ = score.classify_observation_status(mut_eff, case)
            self.assertNotEqual(mut_eff_status, "PASS", f"{cid}: deleting decisive effect must lose PASS")

            # Recomputing a tampered stored PASS must never trust status="PASS".
            tampered = copy.deepcopy(mut_ev)
            tampered["status"] = "PASS"
            recomp = score.recompute_details_record(tampered, case)
            self.assertNotEqual(recomp["status"], "PASS", f"{cid}: recompute must reject tampered PASS")


if __name__ == "__main__":
    unittest.main()
