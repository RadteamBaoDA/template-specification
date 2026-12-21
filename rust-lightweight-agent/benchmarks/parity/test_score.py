import hashlib
import json
import pathlib
import tempfile
import unittest

from score import REQUIRED_RELEASE_GATES, SEEDS, load_cases, release_status, score
from proof import seal_bundle, verify_bundle

PARITY_DIR = pathlib.Path(__file__).resolve().parent
CASES_PATH = PARITY_DIR / "cases.json"

EXPECTED_DIMENSIONS = {
    "agentic_execution": ("A", 20),
    "tools_and_mcp": ("T", 20),
    "loop": ("L", 15),
    "recovery": ("R", 15),
    "skills": ("S", 15),
    "task_harness": ("H", 15),
}

EXPECTED_CASE_IDS = [
    f"{prefix}{idx}"
    for prefix in ("A", "T", "L", "R", "S", "H")
    for idx in (1, 2, 3, 4)
]


def _proof_fixture(kind: str) -> pathlib.Path:
    root = pathlib.Path(tempfile.mkdtemp(prefix="parity-proof-"))
    files = {
        "tests.log": "suite=turn_loop\ntest alpha ... ok\n",
        "worker.json": '{"status":"complete"}\n',
        "isolation.json": json.dumps({"schema_version":1,"run_id":"run-1","mechanism":"isolated-vm","external_interfaces":[],"loopback_fixture_only":True,"route_probe":{"context":"evaluated_process","outcome":"blocked"},"request_limit":12,"tool_call_limit":24,"dispatched_after_limit":False,"successful_nonloopback_connections":0,"descendants_stopped_on_timeout":True}) + "\n",
        "test-bin": "test executable bytes",
        "trace.jsonl": '{"seq":1}\n',
        "parallel.json": json.dumps({"seed":713,"binary_sha256":"a"*64,"summary":{"baseline":{"passed":5,"count":5},"adaptive":{"passed":5,"count":5}},"study":[{"family":x,"mode":"parallel","k":2,"passed":True} for x in "abcde"]}) + "\n",
        "sequential.json": json.dumps({"seed":713,"binary_sha256":"a"*64,"summary":{"baseline":{"passed":5,"count":5},"adaptive":{"passed":5,"count":5}},"study":[{"family":x,"mode":"sequential","k":2,"passed":True} for x in "abcde"]}) + "\n",
    }
    if kind == "swapped_mode":
        files["parallel.json"] = json.dumps({"seed":713,"binary_sha256":"a"*64,"summary":{"baseline":{"passed":5,"count":5},"adaptive":{"passed":5,"count":5}},"study":[{"family":x,"mode":"sequential","k":2,"passed":True} for x in "abcde"]}) + "\n"
    if kind == "missing_worker":
        files.pop("worker.json")
    for name, content in files.items():
        (root / name).write_text(content, encoding="utf-8")
    if kind == "stale_log":
        files["tests.log"] = "suite=turn_loop\ntest alpha ... FAILED\n"
        (root / "tests.log").write_text(files["tests.log"], encoding="utf-8")
    suites = {"turn_loop": {"alpha": "FAILED" if kind == "real_regression" else "ok"}}
    if kind == "missing_suite":
        suites = {}
    manifest = {
        "schema_version": 1,
        "run_id": "run-1",
        "candidate_sha256": "a" * 64,
        "source_revision": "good-commit",
        "files": {name: hashlib.sha256((root / name).read_bytes()).hexdigest() for name in files},
        "suites": suites,
        "test_inventory": {"revision": "reviewed", "rust": {"turn_loop": ["alpha"]}, "python": ["test_score.ScoreTests.test_release_gates"]},
        "python_tests": {"test_score.ScoreTests.test_release_gates": "ok", "test_score.ScoreTests.test_reject_mixed_proof": "ok"},
        "worker_receipts": ["worker.json"] if "worker.json" in files else [],
        "test_executables": {"turn_loop": {"path": "test-bin", "sha256": hashlib.sha256((root / "test-bin").read_bytes()).hexdigest()}},
        "studies": {"parallel": "parallel.json", "sequential": "sequential.json"},
        "traces": ["trace.jsonl"],
    }
    if kind == "wrong_commit":
        manifest["source_revision"] = "wrong-commit"
    seal_bundle(root, manifest)
    if kind == "stale_log":
        (root / "tests.log").write_text("unrelated old log\n", encoding="utf-8")
    if kind == "changed_trace":
        (root / "trace.jsonl").write_text('{"seq":2}\n', encoding="utf-8")
    return root


def _make_row(
    binary: str,
    case_id: str,
    seed: int,
    status: str = "PASS",
    input_digest: str | None = None,
    trace_digest: str | None = None,
    failure_reason: str = "",
) -> dict:
    if input_digest is None:
        input_digest = hashlib.sha256(f"in:{case_id}:{seed}".encode()).hexdigest()
    if trace_digest is None:
        trace_digest = hashlib.sha256(
            f"trace:{binary}:{case_id}:{seed}:{status}".encode()
        ).hexdigest()
    return {
        "binary": binary,
        "case": case_id,
        "seed": seed,
        "status": status,
        "input_digest": input_digest,
        "trace_digest": trace_digest,
        "failure_reason": failure_reason,
    }


def _make_full_rows(cases: list[dict]) -> list[dict]:
    rows = []
    for case in cases:
        cid = case["id"]
        for seed in SEEDS:
            in_dig = hashlib.sha256(f"in:{cid}:{seed}".encode()).hexdigest()
            rows.append(_make_row("rust", cid, seed, "PASS", input_digest=in_dig))
            rows.append(_make_row("opencode", cid, seed, "PASS", input_digest=in_dig))
    return rows


def _set_case_status(
    rows: list[dict], binary: str, case_id: str, status: str, seeds=SEEDS
) -> None:
    seed_set = set(seeds)
    for row in rows:
        if row["binary"] == binary and row["case"] == case_id and row["seed"] in seed_set:
            row["status"] = status
            row["failure_reason"] = "" if status == "PASS" else f"{case_id} failed"


class ScoreTests(unittest.TestCase):
    def setUp(self) -> None:
        self.cases = load_cases(CASES_PATH)

    def test_missing_or_swapped(self) -> None:
        perfect_rows = _make_full_rows(self.cases)
        perfect = score(perfect_rows, self.cases)

        missing_rows = list(perfect_rows[:-1])
        missing = score(missing_rows, self.cases)

        swapped_rows = _make_full_rows(self.cases)
        # Equal score swap within dimension A: rust loses A2, opencode loses A1.
        _set_case_status(swapped_rows, "rust", "A2", "FAIL")
        _set_case_status(swapped_rows, "opencode", "A1", "FAIL")
        swapped = score(swapped_rows, self.cases)

        self.assertEqual(missing["status"], "INCOMPLETE")
        self.assertEqual(swapped["status"], "FAIL")
        self.assertEqual(perfect["total"], 100)
        self.assertEqual(perfect["status"], "PASS")
        self.assertEqual(perfect["opencode_total"], 100)
        self.assertEqual(perfect["counts"], {"rust": 72, "opencode": 72})
        self.assertEqual(swapped["total"], swapped["opencode_total"])
        self.assertEqual(len(swapped["per_case_losses"]), 1)
        self.assertEqual(swapped["per_case_losses"][0]["case"], "A2")

    def test_duplicate_row_rejected(self) -> None:
        rows = _make_full_rows(self.cases)
        rows.append(dict(rows[0]))
        result = score(rows, self.cases)
        self.assertEqual(result["status"], "INCOMPLETE")
        self.assertTrue(any("duplicate" in r.lower() for r in result["reasons"]))

    def test_unexpected_key_rejected(self) -> None:
        rows = _make_full_rows(self.cases)
        rows[0]["extra"] = "unexpected"
        result = score(rows, self.cases)
        self.assertEqual(result["status"], "INCOMPLETE")
        self.assertTrue(any("unexpected" in r.lower() for r in result["reasons"]))

    def test_missing_required_key_rejected(self) -> None:
        rows = _make_full_rows(self.cases)
        del rows[0]["trace_digest"]
        result = score(rows, self.cases)
        self.assertEqual(result["status"], "INCOMPLETE")
        self.assertTrue(any("missing" in r.lower() for r in result["reasons"]))

    def test_invalid_status_seed_case_and_binary_rejected(self) -> None:
        bad_status = _make_full_rows(self.cases)
        bad_status[0]["status"] = "PARTIAL"
        self.assertEqual(score(bad_status, self.cases)["status"], "INCOMPLETE")

        bad_seed = _make_full_rows(self.cases)
        bad_seed[0]["seed"] = 999
        self.assertEqual(score(bad_seed, self.cases)["status"], "INCOMPLETE")

        bool_seed = _make_full_rows(self.cases)
        bool_seed[0]["seed"] = True
        self.assertEqual(score(bool_seed, self.cases)["status"], "INCOMPLETE")

        bad_case = _make_full_rows(self.cases)
        bad_case[0]["case"] = "Z9"
        self.assertEqual(score(bad_case, self.cases)["status"], "INCOMPLETE")

        bad_binary = _make_full_rows(self.cases)
        bad_binary[0]["binary"] = "v1"
        self.assertEqual(score(bad_binary, self.cases)["status"], "INCOMPLETE")

    def test_unequal_input_digest_rejected(self) -> None:
        rows = _make_full_rows(self.cases)
        for row in rows:
            if row["binary"] == "opencode" and row["case"] == "T1" and row["seed"] == 713:
                row["input_digest"] = "0" * 64
        result = score(rows, self.cases)
        self.assertEqual(result["status"], "INCOMPLETE")
        self.assertTrue(any("input_digest" in r.lower() for r in result["reasons"]))

    def test_incomplete_row_status_makes_score_incomplete(self) -> None:
        rows = _make_full_rows(self.cases)
        _set_case_status(rows, "rust", "R1", "INCOMPLETE", seeds=(714,))
        result = score(rows, self.cases)
        self.assertEqual(result["status"], "INCOMPLETE")

    def test_dimension_deficit_fails_even_when_total_tied(self) -> None:
        rows = _make_full_rows(self.cases)
        # Rust loses 1 case in A (weight 20 -> 5 pts); OpenCode loses 1 case in L (3.75 pts)
        # To tie totals cleanly: rust loses 3 cases in L (3 * 3.75 = 11.25) ->
        # Wait: A=20 (5/case), T=20 (5/case), L=15 (3.75/case), R=15 (3.75/case).
        # Rust loses A1 (5) and L1 (3.75) = 8.75? Easier:
        # Rust loses A1,A2,A3 (15 pts in A); opencode loses L1,L2,L3,L4 (15 pts in L).
        # Both totals = 85.0, rust_dim[A] = 5 < 20, opencode_dim[L] = 0 < 15.
        for cid in ("A1", "A2", "A3"):
            _set_case_status(rows, "rust", cid, "FAIL")
        for cid in ("L1", "L2", "L3", "L4"):
            _set_case_status(rows, "opencode", cid, "FAIL")
        result = score(rows, self.cases)
        self.assertEqual(result["total"], 85)
        self.assertEqual(result["opencode_total"], 85)
        self.assertEqual(result["status"], "FAIL")
        self.assertLess(
            result["dimension_totals"]["agentic_execution"],
            result["opencode_dimension_totals"]["agentic_execution"],
        )

    def test_single_seed_failure_knocks_out_case(self) -> None:
        rows = _make_full_rows(self.cases)
        _set_case_status(rows, "rust", "S2", "FAIL", seeds=(715,))
        result = score(rows, self.cases)
        self.assertEqual(result["status"], "FAIL")
        self.assertFalse(result["case_results"]["S2"]["rust_passed"])
        self.assertTrue(result["case_results"]["S2"]["opencode_passed"])
        self.assertAlmostEqual(result["dimension_totals"]["skills"], 15 * 3 / 4)
        self.assertAlmostEqual(result["total"], 100 - 15 / 4)

    def test_both_fail_same_case_passes_dominance(self) -> None:
        rows = _make_full_rows(self.cases)
        _set_case_status(rows, "rust", "H3", "FAIL")
        _set_case_status(rows, "opencode", "H3", "FAIL")
        result = score(rows, self.cases)
        self.assertEqual(result["status"], "PASS")
        self.assertAlmostEqual(result["total"], 100 - 15 / 4)
        self.assertEqual(result["total"], result["opencode_total"])
        self.assertEqual(result["per_case_losses"], [])

    def test_cases_json_schema_and_hashes(self) -> None:
        raw = json.loads(CASES_PATH.read_text(encoding="utf-8"))
        self.assertIn("manifest_version", raw)
        self.assertEqual(raw["seeds"], [713, 714, 715])
        self.assertEqual(len(self.cases), 24)
        self.assertEqual([c["id"] for c in self.cases], EXPECTED_CASE_IDS)

        dim_counts: dict[str, int] = {}
        dim_weights: dict[str, int] = {}
        required_case_keys = {
            "id",
            "dimension",
            "weight",
            "description",
            "setup",
            "input",
            "script",
            "expected",
            "file_hashes",
            "limits",
        }
        for case in self.cases:
            self.assertTrue(required_case_keys.issubset(case.keys()), case["id"])
            dim = case["dimension"]
            prefix, expected_weight = EXPECTED_DIMENSIONS[dim]
            self.assertTrue(case["id"].startswith(prefix), case["id"])
            self.assertEqual(case["weight"], expected_weight, case["id"])
            dim_counts[dim] = dim_counts.get(dim, 0) + 1
            dim_weights[dim] = case["weight"]

            limits = case["limits"]
            self.assertLessEqual(limits["max_requests"], 12, case["id"])
            self.assertLessEqual(limits["max_calls"], 24, case["id"])
            self.assertLessEqual(limits["timeout_seconds"], 60, case["id"])
            self.assertGreater(limits["max_requests"], 0, case["id"])
            self.assertGreater(limits["max_calls"], 0, case["id"])
            self.assertGreater(limits["timeout_seconds"], 0, case["id"])

            setup_files = case["setup"]["files"]
            setup_hashes = case["file_hashes"]["setup"]
            self.assertEqual(set(setup_files.keys()), set(setup_hashes.keys()), case["id"])
            for rel_path, content in setup_files.items():
                expected_sha = hashlib.sha256(content.encode("utf-8")).hexdigest()
                self.assertEqual(setup_hashes[rel_path], expected_sha, f"{case['id']}:{rel_path}")

            expected_files = case["expected"].get("files", {})
            expected_hashes = case["file_hashes"]["expected"]
            self.assertEqual(set(expected_files.keys()), set(expected_hashes.keys()), case["id"])
            for rel_path, content in expected_files.items():
                expected_sha = hashlib.sha256(content.encode("utf-8")).hexdigest()
                self.assertEqual(expected_hashes[rel_path], expected_sha, f"{case['id']}:{rel_path}")

        self.assertEqual(len(dim_counts), 6)
        self.assertTrue(all(v == 4 for v in dim_counts.values()))
        self.assertEqual(sum(dim_weights.values()), 100)

    def test_release_gates(self) -> None:
        perfect = score(_make_full_rows(self.cases), self.cases)
        all_green = {
            "authorization": True,
            "cost": True,
            "mutation_safety": True,
            "recovery": True,
            "artifact_integrity": True,
            "restricted_profiles": True,
            "control_regression": True,
            "suite_completion": True,
        }
        self.assertEqual(set(all_green.keys()), set(REQUIRED_RELEASE_GATES))
        self.assertEqual(release_status(perfect, {}), "INCOMPLETE")
        self.assertEqual(release_status(perfect, dict(all_green, cost=False)), "FAIL")
        self.assertEqual(release_status(perfect, all_green), "PASS")
        self.assertEqual(release_status(perfect, all_green, proof_status="INCOMPLETE"), "INCOMPLETE")
        self.assertEqual(release_status(perfect, all_green, proof_status="FAIL"), "FAIL")
        self.assertEqual(release_status(perfect, all_green, proof_status="PASS"), "PASS")

        # Missing each individual gate -> INCOMPLETE.
        for gate in REQUIRED_RELEASE_GATES:
            partial = {k: v for k, v in all_green.items() if k != gate}
            self.assertEqual(release_status(perfect, partial), "INCOMPLETE", gate)

        # Non-bool gate values -> INCOMPLETE.
        self.assertEqual(release_status(perfect, dict(all_green, cost=1)), "INCOMPLETE")
        self.assertEqual(release_status(perfect, dict(all_green, recovery="true")), "INCOMPLETE")
        self.assertEqual(release_status(perfect, dict(all_green, authorization=None)), "INCOMPLETE")

        # Missing gate takes precedence over FAIL / False.
        failed_paired = dict(perfect, status="FAIL")
        incomplete_paired = dict(perfect, status="INCOMPLETE")
        self.assertEqual(release_status(failed_paired, {}), "INCOMPLETE")
        self.assertEqual(release_status(failed_paired, all_green), "FAIL")
        self.assertEqual(release_status(incomplete_paired, all_green), "INCOMPLETE")
        self.assertEqual(release_status(incomplete_paired, dict(all_green, cost=False)), "INCOMPLETE")

    def test_reject_mixed_proof(self) -> None:
        # Every artifact must be named and hashed by a single sealed run manifest.
        # These fixtures model stale/swapped inputs that loose build.json/tests.log
        # checks cannot distinguish.
        for fixture in ("stale_log", "wrong_commit", "swapped_mode", "missing_worker", "changed_trace", "missing_suite"):
            with self.subTest(fixture=fixture):
                result = verify_bundle(
                    _proof_fixture(fixture),
                    {"run_id": "run-1", "candidate_sha256": "a" * 64, "source_revision": "good-commit", "required_suites": ["turn_loop"], "require_worker_receipt": True},
                )
                self.assertEqual(result["status"], "INCOMPLETE")
        real_regression = verify_bundle(
            _proof_fixture("real_regression"),
            {"run_id": "run-1", "candidate_sha256": "a" * 64, "source_revision": "good-commit", "required_suites": ["turn_loop"], "require_worker_receipt": True},
        )
        self.assertEqual(real_regression["status"], "FAIL")


if __name__ == "__main__":
    unittest.main()
