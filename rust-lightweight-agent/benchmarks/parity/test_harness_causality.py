"""Causal validation contracts for deterministic harness fixtures."""
import hashlib
import json
import pathlib
import sys
import tempfile
import unittest

PARITY_DIR = pathlib.Path(__file__).resolve().parent
if str(PARITY_DIR) not in sys.path:
    sys.path.insert(0, str(PARITY_DIR))

import adapters
import provider
import score

CASES = {c["id"]: c for c in score.load_cases(PARITY_DIR / "cases.json")}


def passing_receipts(cid):
    if cid == "H3":
        return [{"kind": kind, "sha256": hashlib.sha256(b"preserved-42").hexdigest()}
                for kind in ("h3_summary", "h3_resume")]
    if cid == "H4":
        return [{"call_id": "call-h4-" + suffix, "child_id": "native-" + suffix,
                 "reads": {f"part_{suffix}.txt": value}, "delivered": value}
                for suffix, value in (("a", "partA=19"), ("b", "partB=23"))]
    turns = provider.ReplaySession(CASES[cid], 713).turns_by_role["parent"]
    files = dict(CASES[cid]["setup"].get("files", {}))
    receipts = []
    for turn in turns:
        if turn["action"] != "tool_call":
            continue
        args = turn["args"]
        if turn["tool"] == "write":
            files[args["path"]] = args["content"]
        raw = files[args["path"]].encode()
        receipt = {"call_id": turn["id"], "sha256": hashlib.sha256(raw).hexdigest()}
        if cid == "H2":
            receipt["passed"] = raw == b"42\n"
        receipts.append(receipt)
    return receipts


class HarnessCausalityTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.ws = pathlib.Path(tmp.name)

    def test_replay_requires_ordered_receipts_and_files(self):
        for cid in ("H1", "H2", "H3", "H4"):
            with self.subTest(case=cid):
                receipts = passing_receipts(cid)
                files = {k: {"sha256": v} for k, v in CASES[cid]["file_hashes"]["expected"].items()}
                check = score.verify_harness_effects
                self.assertEqual([], check(cid, receipts, files))
                self.assertTrue(check(cid, receipts, {}))
                self.assertTrue(check(cid, receipts[::-1], files))
                for i in range(len(receipts)):
                    self.assertTrue(check(cid, receipts[:i] + receipts[i+1:], files))
                changes = {
                    "H1": [{"sha256": "0"*64}],
                    "H2": [{"passed": True}, {"passed": 0}, {"sha256": "0"*64}],
                    "H3": [{"sha256": "0"*64}],
                    "H4": [{"child_id": "native-b"}, {"child_id": ""}, {"reads": {}},
                           {"delivered": "partB=23"}, {"call_id": "call-h4-b"}],
                }
                for change in changes[cid]:
                    self.assertTrue(check(cid, [receipts[0] | change, *receipts[1:]], files))

    def test_h1_computes_both_writes_from_actual_reads(self):
        session = provider.ReplaySession(CASES["H1"], 713)
        session.workspace = self.ws
        turns = session.turns_by_role["parent"]
        for cursor, value, expected in [(1, "other", "OTHER\n"), (3, "OTHER", "DONE:OTHER\n")]:
            read = turns[cursor-1]
            (self.ws / read["args"]["path"]).write_bytes((value + "\n").encode())
            msg = {"tool_call_id": read["id"], "content": value}
            result = session._advance_files(turns[cursor], cursor, [msg])
            self.assertEqual(expected, result["args"]["content"])
            msg["content"] = "stale"
            self.assertIsNone(session._advance_files(turns[cursor], cursor, [msg]))

    def test_h2_requires_failed_then_successful_distinct_validation(self):
        session = provider.ReplaySession(CASES["H2"], 713)
        session.workspace = self.ws
        turns = session.turns_by_role["parent"]
        path = self.ws / "answer.txt"
        for cursor in (1, 2):
            msg = {"tool_call_id": turns[cursor-1]["id"], "content": "success"}
            advance = session._advance_files
            self.assertIsNone(advance(turns[cursor], cursor, [msg]))
            path.write_bytes(b"42\n" if cursor == 1 else b"wrong\n")
            self.assertIsNone(advance(turns[cursor], cursor, [msg]))
            path.write_bytes(b"wrong\n" if cursor == 1 else b"42\n")
            self.assertIsNone(advance(turns[cursor], cursor, [msg | {"is_error": True}]))
            self.assertIsNone(advance(turns[cursor], cursor, [msg | {"tool_call_id": "other"}]))
            self.assertEqual(turns[cursor], advance(turns[cursor], cursor, [msg]))
            path.unlink()

    def test_h3_original_read_or_changed_summary_cannot_authorize_write(self):
        session = provider.ReplaySession(CASES["H3"], 713)
        session.workspace = self.ws
        session.role_cursors["parent"] = 2
        session.h3_value = "preserved-42"
        session.compaction_requests = 1
        for body in ("FINAL=preserved-42", "- Retained deliverable: preserved-42",
                     "<conversation-checkpoint>\n- Retained deliverable: wrong\n</conversation-checkpoint>"):
            payload = {"messages": [{"role": "user", "content": body}]}
            _, _, decision = session._next_response_for_request(payload, {})
            self.assertEqual("text", decision["kind"])
            self.assertEqual(2, session.role_cursors["parent"])

    def test_h4_rejects_side_effects_even_with_correct_sum(self):
        case = CASES["H4"]
        effects = {"harness_receipts": passing_receipts("H4"), "read_count": 2,
                   "final_text": "sum=42", "changed_paths": ["combined.txt"],
                   "files": {"combined.txt": {"sha256": hashlib.sha256(b"42").hexdigest()}}}
        self.assertEqual([], score._validate_effects(effects, case))
        for path in ("loser.txt", "part_a.txt", ".mcp.json"):
            effects["changed_paths"] = ["combined.txt", path]
            self.assertTrue(score._validate_effects(effects, case))
        (self.ws / ".mcp.json").write_bytes(b"unexpected")
        self.assertIn(".mcp.json", adapters._snapshot_workspace(self.ws, strict=True))

    def test_h4_background_result_binds_session_status_and_exact_value(self):
        body = '<background-result kind="subagent" sessionID="s1" state="completed">\npartA=19\n</background-result>'
        check = provider._background_delivery
        self.assertTrue(check(body, "s1", "partA=19"))
        self.assertFalse(check(body, "s2", "partA=19"))
        self.assertFalse(check(body, "s1", "partA=1"))
        self.assertFalse(check(body.replace("completed", "failed"), "s1", "partA=19"))

    def test_h4_requires_two_isolated_children_and_delivered_results(self):
        expected = passing_receipts("H4")
        stats = {"child_source_reads": {}, "child_results_delivered": {}}
        timings = []
        for i, receipt in enumerate(expected, 1):
            stats["child_source_reads"][f"child-{i}"] = receipt["reads"]
            stats["child_results_delivered"]["part_" + receipt["call_id"][-1]] = receipt["delivered"]
            output = {"details": {"childContextId": receipt["child_id"]},
                      "content": [{"text": receipt["delivered"]}]}
            timings.insert(0, {"id": receipt["call_id"], "status": "completed",
                               "tool": "delegate_agent", "output": json.dumps(output)})
        timings.append({"id": "call-h4-w", "status": "completed", "tool": "write"})
        self.assertEqual(expected, adapters._child_receipts("rust", timings, stats))
        for change in ({"output": "{}"}, {"id": "other"}, {"output": timings[1]["output"]},
                       {"is_error": True}):
            self.assertFalse(adapters._child_receipts("rust", [timings[0] | change, *timings[1:]], stats))


if __name__ == "__main__":
    unittest.main()
