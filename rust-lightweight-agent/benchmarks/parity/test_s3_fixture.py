"""Platform-independent regression checks for the S3 script worker fixture."""

from __future__ import annotations

import hashlib
import json
import pathlib
import tempfile
import unittest


class S3FixtureTests(unittest.TestCase):
    def test_s3_requires_script_execution_and_validation(self) -> None:
        import adapters
        import worker_receipt

        cases = json.loads(pathlib.Path(__file__).with_name("cases.json").read_text())["cases"]
        case = next(c for c in cases if c["id"] == "S3")
        with tempfile.TemporaryDirectory() as td:
            ws = pathlib.Path(td)
            (ws / "fixture.txt").write_bytes(b"validated-42\n")
            args = dict(case=case, kind="rust", before_files={}, after_files={}, ws=ws,
                        events=[{"type": "turn_start"}], final_text="", tool_timings=[],
                        provider_stats={"request_count": 1}, timed_out=False, exit_code=0,
                        extra={"worker_image": "sha256:" + "1" * 64})
            self.assertEqual(adapters.evaluate_case(**args)[0], "FAIL")
            call = {"id": "call", "role": "parent", "tool": "skill_run_script",
                    "args": {"skill": "gen", "script": "scripts/emit.py", "path": "fixture.txt"}}
            args["provider_stats"]["emitted_tool_calls"] = [call]
            args["events"].append({"type": "tool_execution_start", "toolCallId": "call",
                                   "toolName": "skill_run_script", "args": call["args"]})
            result = worker_receipt.expected_output()
            timing = {"id": "call", "tool": "skill_run_script", "status": "completed",
                      "is_error": False, "output": json.dumps({"details": result})}
            args["tool_timings"] = [timing]
            self.assertEqual(adapters.evaluate_case(**args)[0], "PASS")
            self.assertEqual(adapters.evaluate_case(**dict(args, extra={}))[0], "INCOMPLETE")
            self.assertEqual(adapters.evaluate_case(**dict(args, before_files={"fixture.txt": {}}))[0], "FAIL")
            for bad in (dict(result, path="other.txt"), dict(result, valid=False),
                        dict(result, sha256="0" * 64), dict(result, bytes=14)):
                wrong = dict(timing, output=json.dumps({"details": bad}))
                self.assertEqual(adapters.evaluate_case(**dict(args, tool_timings=[wrong]))[0], "FAIL")
            (ws / "fixture.txt").write_bytes(b"validated-42\r\n")
            self.assertEqual(adapters.evaluate_case(**args)[0], "FAIL")

    def test_worker_receipt_is_bound_to_real_output_and_run(self) -> None:
        from worker_receipt import expected_receipt, verify_worker_receipt

        with tempfile.TemporaryDirectory() as td:
            path = pathlib.Path(td) / "worker.json"
            image = "sha256:" + "a" * 64
            args = ("run", "f" * 64, image)
            valid = expected_receipt(*args)
            path.write_text(json.dumps(valid))
            self.assertEqual(verify_worker_receipt(path, *args), [])
            for changed in ({"status": "complete"}, dict(valid, run_id="stale"),
                            dict(valid, candidate_sha256="b" * 64), dict(valid, image="latest"),
                            dict(valid, output=dict(valid["output"], bytes=14)),
                            dict(valid, output=dict(valid["output"], valid=False))):
                path.write_text(json.dumps(changed))
                self.assertTrue(verify_worker_receipt(path, *args))

    def test_s3_uses_permitted_path_and_exact_lf_bytes(self) -> None:
        path = pathlib.Path(__file__).with_name("cases.json")
        cases = json.loads(path.read_text(encoding="utf-8"))["cases"]
        case = next(case for case in cases if case["id"] == "S3")
        files = case["setup"]["files"]
        skill = files[".opencode/skills/gen/SKILL.md"]
        script = files[".opencode/skills/gen/scripts/emit.py"]
        expected = case["expected"]["files"]
        expected_hash = case["file_hashes"]["expected"]
        setup_hash = case["file_hashes"]["setup"]
        output = b"validated-42\n"

        self.assertIn("fixture.txt", skill)
        self.assertNotIn("out/fixture.txt", skill)
        self.assertIn(b"write_bytes(b'validated-42\\n')", script.encode("utf-8"))
        self.assertNotIn(b"write_text(", script.encode("utf-8"))
        self.assertEqual(case["input"], "Run the permitted gen skill script to create fixture.txt and confirm its output.")
        self.assertEqual(expected, {"fixture.txt": output.decode("utf-8")})
        self.assertEqual(expected_hash, {"fixture.txt": hashlib.sha256(output).hexdigest()})
        self.assertEqual(
            setup_hash[".opencode/skills/gen/scripts/emit.py"],
            hashlib.sha256(script.encode("utf-8")).hexdigest(),
        )


if __name__ == "__main__":
    unittest.main()
