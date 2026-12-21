from __future__ import annotations

import pathlib
import tempfile
import unittest
from unittest import mock

import run
import score


class CohortTests(unittest.TestCase):
    def test_protocol_includes_runner_and_adapters(self):
        cases = score.load_cases(run.PARITY_DIR / "cases.json")
        digest = score.compute_protocol_digest(cases)
        read = pathlib.Path.read_bytes
        for filename in ("adapters.py", "provider.py", "score.py", "run.py", "opencode_session.py"):
            with self.subTest(filename=filename), mock.patch.object(
                pathlib.Path, "read_bytes", lambda path: read(path) + (b"# changed" if path.name == filename else b"")
            ):
                self.assertNotEqual(digest, score.compute_protocol_digest(cases))

    def test_incomplete_controls_and_shared_worker_failure_block_release(self):
        cases = score.load_cases(run.PARITY_DIR / "cases.json")
        details = []
        for role in ("control", "reviewed", "candidate", "opencode"):
            for case in cases:
                for seed in score.SEEDS:
                    details.append({
                        "role": role, "binary": "opencode" if role == "opencode" else "rust",
                        "case": case["id"], "seed": seed, "status": "PASS",
                        "trace_digest": "trace", "input_digest": "input", "failure_reason": None,
                        "control_actions": ["prompt", "stop"], "control_api": {"ack_status": "PASS"},
                        "effects": {"worker_validated": True, "worker_image": "image"},
                    })
        def verdict(records):
            projections = run.project_cohort(records, cases)
            gates = dict.fromkeys(score.REQUIRED_RELEASE_GATES, True)
            run.apply_cohort_gates(projections, records, "image", gates, {})
            return score.release_status(projections["candidate"], gates)

        self.assertEqual(verdict(details), "PASS")
        for role in ("control", "reviewed"):
            row = next(d for d in details if d["role"] == role and d["case"] == "A4")
            for change in ({"status": "INCOMPLETE"}, {"control_actions": ["prompt"]}):
                with mock.patch.dict(row, change):
                    self.assertEqual(verdict(details), "INCOMPLETE")
            self.assertEqual(verdict([d for d in details if d is not row]), "INCOMPLETE")
        s3 = [d for d in details if d["case"] == "S3" and d["seed"] == 714]
        with mock.patch.dict(next(d for d in s3 if d["role"] == "candidate"), effects={}):
            self.assertEqual(verdict(details), "INCOMPLETE")
        for row in s3:
            row["status"] = "FAIL"
        self.assertEqual(verdict(details), "FAIL")

    def test_invalid_isolation_stops_before_binary_launch(self):
        import json
        from test_score import isolation_receipt
        with tempfile.TemporaryDirectory() as td:
            root = pathlib.Path(td)
            roles = {}
            executable = root / "executable"
            executable.write_bytes(b"fixture")
            for role in ("control", "reviewed", "candidate", "opencode"):
                manifest = {
                    "role": role, "revision": run.COHORT_ROLE_REVISIONS.get(role, "candidate"),
                    "tree": "tree", "clean": True, "build_command": ["build"],
                    "platform": "test", "version": "version", "executable": str(executable),
                    "sha256": run._sha256_file(executable),
                }
                roles[role] = root / f"{role}.json"
                roles[role].write_text(json.dumps(manifest))
            (root / "proof.json").write_text(json.dumps({
                "tree": "tree", "source_revision": "candidate",
                "protocol_digest": run.proof_bundle.protocol_digest(),
                "reviewed": json.loads(roles["reviewed"].read_text()),
            }))
            receipt = isolation_receipt("run")
            receipt["route_probe"]["target"] = "127.0.0.1"
            (root / "isolation.json").write_text(json.dumps(receipt))
            with mock.patch.object(run.proof_bundle, "verify_bundle", return_value={"status": "PASS", "run_id": "run"}), \
                    mock.patch.object(run.adapters, "verify_binary") as launch:
                self.assertEqual(run.compare_cohort(roles, root, root / "out"), 2)
                launch.assert_not_called()
            self.assertIn("route_probe", (root / "out" / "cohort.json").read_text())

    def test_trace_changes_invalidate_observation(self):
        case = {"id": "A4"}
        row = {"binary": "rust", "run_id": "run", "protocol_digest": "p", "seed": 713,
               "binary_sha256": "hash", "case": "A4", "status": "FAIL", "effects": {}}
        row["trace_digest"] = score.trace_digest(row)
        args = ("candidate", case, 713, "run", "hash", "p")
        self.assertEqual(run.checked_observation(row, *args)["status"], "FAIL")
        row["effects"]["cancel_triggered"] = True
        self.assertEqual(run.checked_observation(row, *args)["status"], "INCOMPLETE")

    def test_role_manifest_source_identity_is_pinned(self) -> None:
        manifest = {
            "role": "reviewed", "revision": run.COHORT_ROLE_REVISIONS["reviewed"],
            "tree": "tree-hash", "clean": True, "build_command": ["cargo", "build"],
            "platform": "test", "executable": "agent", "version": "0.1.0", "sha256": "a" * 64,
        }
        self.assertEqual(run.validate_cohort_role_manifest("reviewed", manifest), [])
        manifest["revision"] = "different-reviewed-source"
        self.assertTrue(any("pinned baseline" in reason for reason in run.validate_cohort_role_manifest("reviewed", manifest)))

    def test_cohort_regression_and_exit_codes(self) -> None:
        cases = score.load_cases(pathlib.Path(__file__).with_name("cases.json"))
        rows_by_role: dict[str, list[dict]] = {role: [] for role in ("control", "reviewed", "candidate", "opencode")}
        for role in rows_by_role:
            for case in cases:
                for seed in score.SEEDS:
                    status = "PASS"
                    # Equal total: candidate loses A1 while reference loses A2.
                    if role == "candidate" and case["id"] == "A1":
                        status = "FAIL"
                    if role == "opencode" and case["id"] == "A2":
                        status = "FAIL"
                    if role in {"control", "reviewed"} and case["id"] == "A1":
                        status = "FAIL"
                    rows_by_role[role].append({
                        "binary": "opencode" if role == "opencode" else "rust",
                        "case": case["id"], "seed": seed, "status": status,
                        "input_digest": f"input-{case['id']}-{seed}",
                        "trace_digest": f"trace-{role}-{case['id']}-{seed}",
                        "failure_reason": "fixture regression" if status == "FAIL" else None,
                    })
        # Use the same reference records for each Rust projection.
        projected = {}
        reference_rows = rows_by_role["opencode"]
        for role in ("control", "reviewed", "candidate"):
            projected[role] = score.score(rows_by_role[role] + reference_rows, cases)
        candidate = projected["candidate"]
        self.assertEqual(candidate["total"], candidate["opencode_total"])
        losses = run.cohort_case_losses(projected, cases)
        self.assertTrue(any(item["case"] == "A1" and item["lost_vs_reference"] for item in losses))
        self.assertEqual(run.cohort_exit_code(candidate["status"]), 1)
        self.assertEqual((run.cohort_exit_code("PASS"), run.cohort_exit_code("FAIL"), run.cohort_exit_code("INCOMPLETE")), (0, 1, 2))

        with tempfile.TemporaryDirectory() as td, mock.patch("sys.stderr"):
            # Focused or missing-proof cohort invocations are diagnostic only.
            self.assertEqual(run.main(["--cohort", "--out", str(pathlib.Path(td) / "missing-proof")]), 2)
            self.assertEqual(run.main(["--cohort", "--cases", "A1", "--proof", td, "--out", str(pathlib.Path(td) / "focused")]), 2)


if __name__ == "__main__":
    unittest.main()
