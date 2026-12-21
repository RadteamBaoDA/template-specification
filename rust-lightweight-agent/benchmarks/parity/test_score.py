import hashlib
import json
import pathlib
import tempfile
import unittest

from score import REQUIRED_RELEASE_GATES, SEEDS, load_cases, release_status, score
from proof import REVIEWED_BASELINE, protocol_digest, seal_bundle, verify_bundle
from worker_receipt import expected_receipt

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


WORKER_IMAGE = "sha256:" + "b" * 64
FAMILIES = ("professional", "legal", "office", "web", "code")


def isolation_receipt(run_id):
    return {
        "schema_version": 1, "run_id": run_id, "mechanism": "isolated-vm",
        "external_interfaces": [], "loopback_fixture_only": True,
        "route_probe": {"context": "evaluated_process", "outcome": "blocked", "target": "198.51.100.1"},
        "request_limit": 12, "tool_call_limit": 24, "actual_request_count": 3,
        "actual_tool_call_count": 2, "dispatched_after_limit": False, "blocked_connection_attempts": 1,
        "successful_nonloopback_connections": 0, "descendants_stopped_on_timeout": True,
    }


def proof_evidence(root, run_id, sha, suites):
    python_tests = {"test_score.ScoreTests.test_reject_mixed_proof": "ok"}
    inventory = {"revision": REVIEWED_BASELINE, "rust": {suite: list(tests) for suite, tests in suites.items()},
                 "python": list(python_tests)}
    for name, obj in {
        "inventory.json": inventory, "isolation.json": isolation_receipt(run_id),
        "worker-receipt.json": expected_receipt(run_id, sha, WORKER_IMAGE),
    }.items():
        (root / name).write_text(json.dumps(obj), encoding="utf-8")
    (root / "python-tests.log").write_text(
        "test_reject_mixed_proof (test_score.ScoreTests.test_reject_mixed_proof) ... ok\n", encoding="utf-8")
    return {
        "protocol_digest": protocol_digest(), "worker_image": WORKER_IMAGE,
        "worker_receipts": ["worker-receipt.json"], "python_tests": python_tests, "test_inventory": inventory,
    }


def _proof_fixture(root, kind: str) -> pathlib.Path:
    status = "FAILED" if kind == "real_regression" else "ok"
    suites = {"turn_loop": {"alpha": status}}
    evidence = proof_evidence(root, "run-1", "a" * 64, suites)
    (root / "tests.log").write_text(
        f"Running tests/turn_loop.rs (target/debug/deps/turn_loop-cafe.exe)\ntest alpha ... {status}\n", encoding="utf-8")
    (root / "test-bin").write_bytes(b"test executable bytes")
    (root / "trace.jsonl").write_text('{"seq":1}\n', encoding="utf-8")
    for mode in ("parallel", "sequential"):
        data = {
            "seed": 713, "binary_sha256": "a" * 64,
            "summary": {arm: {"passed": 5, "count": 5} for arm in ("baseline", "adaptive")},
            "study": [{"family": x, "mode": "sequential" if kind == "swapped_mode" else mode, "k": 2}
                      for x in FAMILIES],
        }
        (root / f"{mode}.json").write_text(json.dumps(data), encoding="utf-8")
    if kind == "missing_worker":
        (root / "worker-receipt.json").unlink()
    if kind == "invalid_worker":
        (root / "worker-receipt.json").write_text('{"status":"complete"}', encoding="utf-8")
    if kind == "wrong_protocol":
        evidence["protocol_digest"] = "0" * 64
    if kind == "incomplete_isolation":
        (root / "isolation.json").write_text(json.dumps({"run_id": "run-1", "external_interfaces": [],
                                                         "loopback_fixture_only": True}), encoding="utf-8")
    if kind == "missing_suite":
        suites = {}
    if kind == "mixed_identity":
        suites["turn_loop"] = {"other": "ok"}
    manifest = {
        **evidence,
        "schema_version": 1,
        "run_id": "run-1",
        "candidate_sha256": "a" * 64,
        "source_revision": "good-commit",
        "files": {f.name: hashlib.sha256(f.read_bytes()).hexdigest() for f in root.iterdir()},
        "suites": suites,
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
    def test_reviewed_archive_uses_repository_root(self) -> None:
        import io
        import tarfile
        from unittest import mock
        import proof

        # No Git history or Cargo toolchain is required inside a fixture run.
        archive = io.BytesIO()
        with tarfile.open(fileobj=archive, mode="w") as tar:
            source = b"import unittest\nclass Reviewed(unittest.TestCase):\n    def test_original(self): pass\n"
            member = tarfile.TarInfo("rust-lightweight-agent/benchmarks/parity/test_original.py")
            member.size = len(source)
            tar.addfile(member, io.BytesIO(source))
        with tempfile.TemporaryDirectory() as td, mock.patch.object(proof, "SUITES", ()), \
                mock.patch.object(proof.subprocess, "run") as git:
            root = pathlib.Path(td)
            git.return_value.stdout = archive.getvalue()
            inventory = proof.freeze_reviewed_inventory(root / "rust-lightweight-agent", root, {})
            self.assertEqual(git.call_args.kwargs["cwd"], root)
            self.assertEqual(git.call_args.args[0][-2:], [REVIEWED_BASELINE, "rust-lightweight-agent"])
            self.assertEqual(inventory["python"], ["test_original.Reviewed.test_original"])

    def test_reviewed_identity_migrations_are_suite_specific(self) -> None:
        from proof import missing_reviewed_tests

        self.assertFalse(missing_reviewed_tests("business", ["one_budget_across_children"],
                                                {"shared_budget_real_retry_race": "ok"}))
        self.assertFalse(missing_reviewed_tests("mcp_parity", ["opencode_config_shape_parses"],
                                                {"unsupported_mcp_config_envelope_is_rejected": "ok"}))
        self.assertTrue(missing_reviewed_tests("business", ["one_budget_across_children"], {}))
        self.assertTrue(missing_reviewed_tests("other", ["one_budget_across_children"],
                                               {"shared_budget_real_retry_race": "ok"}))

    def test_cargo_suite_headers_allow_package_build_directories(self) -> None:
        from proof import _parse_rust_test_log

        with tempfile.TemporaryDirectory() as td:
            path = pathlib.Path(td) / "tests.log"
            path.write_text(r"    Running tests\skill_runtime.rs (D:\build dir\debug\build\rla/492d\out\skill_runtime-492d.exe)"
                            "\ntest approved_script_exact_bytes ... ok\n", encoding="utf-8")
            self.assertEqual(_parse_rust_test_log(path), {"skill_runtime": {"approved_script_exact_bytes": "ok"}})

    def test_verbose_python_ids_include_class_and_method(self) -> None:
        from proof import _parse_python_test_log

        with tempfile.TemporaryDirectory() as td:
            path = pathlib.Path(td) / "python-tests.log"
            path.write_text("test_x (test_run.First) ... ok\n"
                            "test_x (test_run.Second.test_x) ... ok\n"
                            "test_y (test_run.Second.test_y) ... diagnostic\nok\n", encoding="utf-8")
            self.assertEqual(_parse_python_test_log(path), {
                "test_run.First.test_x": "ok", "test_run.Second.test_x": "ok", "test_run.Second.test_y": "ok",
            })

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
        for fixture in ("stale_log", "wrong_commit", "swapped_mode", "missing_worker", "changed_trace", "missing_suite",
                        "invalid_worker", "incomplete_isolation", "wrong_protocol", "mixed_identity"):
            with self.subTest(fixture=fixture), tempfile.TemporaryDirectory() as td:
                result = verify_bundle(
                    _proof_fixture(pathlib.Path(td), fixture),
                    {"run_id": "run-1", "candidate_sha256": "a" * 64, "source_revision": "good-commit", "required_suites": ["turn_loop"], "require_worker_receipt": True},
                )
                self.assertEqual(result["status"], "INCOMPLETE")
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        real_regression = verify_bundle(
            _proof_fixture(pathlib.Path(tmp.name), "real_regression"),
            {"run_id": "run-1", "candidate_sha256": "a" * 64, "source_revision": "good-commit", "required_suites": ["turn_loop"], "require_worker_receipt": True},
        )
        self.assertEqual(real_regression["status"], "FAIL")


if __name__ == "__main__":
    unittest.main()
