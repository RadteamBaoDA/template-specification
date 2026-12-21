from __future__ import annotations

import pathlib
import tempfile
import unittest

import run
import score


class CohortTests(unittest.TestCase):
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

        with tempfile.TemporaryDirectory() as td:
            # Focused or missing-proof cohort invocations are diagnostic only.
            self.assertEqual(run.main(["--cohort", "--out", str(pathlib.Path(td) / "missing-proof")]), 2)
            self.assertEqual(run.main(["--cohort", "--cases", "A1", "--proof", td, "--out", str(pathlib.Path(td) / "focused")]), 2)


if __name__ == "__main__":
    unittest.main()
