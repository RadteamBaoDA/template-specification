"""Unit tests for benchmarks/parity/provider.py, adapters.py, and run.py."""

from __future__ import annotations

import json
import pathlib
import subprocess
import sys
import tempfile
import textwrap
import unittest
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

        cases = score.load_cases(CASES_PATH)
        digest = score.compute_manifest_digest(cases)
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
            if status != res["status"]:
                res["status"] = status
            return res

        def _write_proof(proof_dir: pathlib.Path, *, build_hash: str = cand_sha, fail_test: str | None = None, total_passed: int = 320, study_pass: int = 5) -> None:
            proof_dir.mkdir(parents=True, exist_ok=True)
            # Write build.json with UTF-8 BOM (matching PowerShell Set-Content -Encoding utf8).
            (proof_dir / "build.json").write_bytes(
                json.dumps({"Algorithm": "SHA256", "Hash": build_hash, "Path": "rust-lightweight-agent.exe"}).encode("utf-8-sig")
            )
            log_lines = []
            req_by_suite = {
                "harness_e2e": ["child_never_expands_grants", "child_resume_and_cancel"],
                "skill_runtime": ["skill_resource_policy"],
                "mcp_parity": ["remote_skill_changed_digest", "mcp_reconnect_once"],
                "business": ["one_budget_across_children", "office_output_requires_current_evidence", "harness_preserves_restrictions"],
                "tool_execution": ["mixed_batch_barriers"],
                "turn_loop": ["streak_and_steering_order"],
                "session_store": ["restart_after_append"],
            }
            per_suite = max(1, total_passed // len(parity_run.REQUIRED_TEST_SUITES))
            rem = total_passed - per_suite * len(parity_run.REQUIRED_TEST_SUITES)
            for idx, suite in enumerate(parity_run.REQUIRED_TEST_SUITES):
                log_lines.append(f"     Running tests/{suite}.rs (target/debug/deps/{suite}-deadbeef.exe)")
                log_lines.append("running ...")
                suite_failed = 0
                for tname in req_by_suite.get(suite, []):
                    st = "FAILED" if tname == fail_test else "ok"
                    if st == "FAILED":
                        suite_failed += 1
                    log_lines.append(f"test {tname} ... {st}")
                passed_n = per_suite + (rem if idx == 0 else 0) - suite_failed
                res_word = "FAILED" if suite_failed else "ok"
                log_lines.append(f"test result: {res_word}. {passed_n} passed; {suite_failed} failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.1s")
            (proof_dir / "tests.log").write_text("\n".join(log_lines) + "\n", encoding="utf-8")
            for mode in ("parallel", "sequential"):
                (proof_dir / f"{mode}.json").write_text(
                    json.dumps({
                        "binary_sha256": cand_sha.lower(),
                        "summary": {
                            "baseline": {"passed": study_pass, "count": 5},
                            "adaptive": {"passed": study_pass, "count": 5},
                        },
                        "study": [{"family": f, "selected": "base"} for f in ("a", "b", "c", "d", "e")],
                    }),
                    encoding="utf-8",
                )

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
                "binaries": {
                    "rust": {"sha256": cand_sha, "version": "0.2.0"},
                    "opencode": {"sha256": "B" * 64, "version": "2.4.5"},
                },
            }

            # 1. All green -> PASS.
            p_ok = root / "proof_ok"
            _write_proof(p_ok)
            rep_ok = parity_run._build_report(
                scorecard=_make_scorecard(all_ids),
                all_cases=cases,
                details=[{"binary": "rust", "case": "A1", "seed": 713, "latency_ms": 12.0, "tool_timings": [{"tool": "read"}], "status": "PASS"}],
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
                details=[],
                manifests=manifests,
                out_dir=out_dir,
                control_dir=ctrl_dir,
                proof_dir=p_stale,
            )
            self.assertEqual(rep_stale["release_status"], "INCOMPLETE")

            # 3. Failed named regression test -> FAIL.
            p_fail = root / "proof_fail"
            _write_proof(p_fail, fail_test="one_budget_across_children")
            rep_fail = parity_run._build_report(
                scorecard=_make_scorecard(all_ids),
                all_cases=cases,
                details=[],
                manifests=manifests,
                out_dir=out_dir,
                control_dir=ctrl_dir,
                proof_dir=p_fail,
            )
            self.assertEqual(rep_fail["release_status"], "FAIL")
            self.assertIs(rep_fail["gates"]["cost"], False)

            # 4. Below 314 total passed tests -> INCOMPLETE.
            p_low = root / "proof_low"
            _write_proof(p_low, total_passed=100)
            rep_low = parity_run._build_report(
                scorecard=_make_scorecard(all_ids),
                all_cases=cases,
                details=[],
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
                details=[{"binary": "rust", "case": "A1", "seed": 713, "latency_ms": 50.0, "tool_timings": [], "status": "FAIL", "failure_reason": "regressed"}],
                manifests=manifests,
                out_dir=out_dir,
                control_dir=ctrl_dir,
                proof_dir=p_ok,
            )
            self.assertEqual(rep_reg["release_status"], "FAIL")
            self.assertIs(rep_reg["gates"]["control_regression"], False)
            self.assertTrue(any(l["case"] == "A1" and l["lost_vs_control"] for l in rep_reg["losses"]))
            self.assertIn("details.jsonl", parity_run._render_report_md(rep_reg))


if __name__ == "__main__":
    unittest.main()
