import json
import tempfile
import unittest
from pathlib import Path

from run import FAMILIES, execute, fixture, grade
from study import RustAgentSubstrate, choose_candidate, promote_candidate, source_value


class TestEvidence(unittest.TestCase):
    def test_failed_hard_gate_rejected_even_if_exit_clean(self):
        row = dict(exit=0, reads=1, route="legal", answer='{"answer":2}',
                   metrics={"outcome": "completed", "semantic": {"hardGatesPassed": False}})
        self.assertFalse(grade(row, 2, "legal"))

    def test_required_review_cannot_be_missing(self):
        row = dict(exit=0, reads=1, route="legal", answer='{"answer":2}', review_required=True,
                   metrics={"outcome": "completed", "semantic": {}})
        self.assertFalse(grade(row, 2, "legal"))

    def test_promotion_requires_a_verified_improvement(self):
        def improves(base, candidate, target, family):
            return promote_candidate([dict(seed=i, base=base, candidate=candidate, target=target)
                                      for i in range(3)], family)

        correct = dict(exit=0, reads=1, route="professional", answer='{"answer":-5}', tokens=100, metrics={"outcome": "completed"})
        wrong = dict(correct, answer='{"answer":5}')
        self.assertFalse(improves(correct, correct, -5, "professional"))
        self.assertFalse(improves(correct, wrong, -5, "professional"))
        self.assertFalse(improves(correct, dict(correct, tokens=None), -5, "professional"))
        self.assertTrue(improves(wrong, correct, -5, "professional"))
        reviewed = dict(correct, metrics={"outcome": "completed", "semantic": {
            "semanticVerified": True, "learningEligible": False}})
        self.assertFalse(improves(wrong, reviewed, -5, "professional"))
        self.assertTrue(improves(correct, dict(correct, tokens=90), -5, "professional"))
        self.assertFalse(improves(dict(wrong, exit=1), correct, -5, "professional"))

    def test_public_source_formats(self):
        for family in FAMILIES:
            for seed in (713, 931, 1007):
                question, source, answer = fixture(family, seed)
                self.assertEqual(source_value(family, question, source), answer)
        self.assertEqual(source_value("code", "evaluate g(-4)", "def g(y):\n  return 2 * y + 3"), -5)
        self.assertIsNone(source_value("code", "evaluate f(3)", "def f(x):\n    return open('secret')"))

    def test_correct_value_beats_votes_and_duplicate_keys(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "source").mkdir()
            (root / "candidates").mkdir()
            (root / "task.md").write_text("Sum detail rows")
            (root / "source/input.txt").write_text("Sheet A detail=5\nHidden Sheet B detail=7")
            for i, answer in enumerate(['{"answer":5}', '{"answer":5}', '{"answer":9,"answer":12}',
                                        '{"answer":true}', '{"answer":12}']):
                (root / "candidates" / f"{i}.md").write_text("<!-- candidate -->" + answer)
            self.assertEqual(choose_candidate(root, "office"), ("4", True))
            (root / "candidates/4.md").unlink()
            self.assertEqual(choose_candidate(root, "office"), ("0", False))

    def test_runtime_failure_cannot_be_graded_correct(self):
        row = dict(exit=0, reads=1, route="legal", answer='{"answer":2}', metrics={"outcome": "incomplete"})
        self.assertFalse(grade(row, 2, "legal"))
        row["metrics"] = {"outcome": "completed", "formatPassed": False}
        self.assertFalse(grade(row, 2, "legal"))
        row["metrics"] = {"outcome": "completed", "formatPassed": True}
        self.assertTrue(grade(row, 2, "legal"))
        row["metrics"]["evidenceVerified"] = False
        self.assertFalse(grade(row, 2, "legal"))
        row["metrics"] = None
        self.assertFalse(grade(row, 2, "legal"))
        row.update(route=None)
        self.assertTrue(grade(row, 2, None))

    def test_validation_rejects_regression_and_single_seed(self):
        good = dict(exit=0, reads=1, route="legal", answer='{"answer":7}', tokens=100, metrics={"outcome": "completed"})
        bad = dict(good, answer='{"answer":9}')

        def sample(seed, base, candidate):
            return dict(seed=seed, base=base, candidate=candidate, target=7)

        gain = sample(1, bad, good)
        tie = sample(2, good, good)
        self.assertFalse(promote_candidate([gain], "legal"))
        self.assertFalse(promote_candidate([gain, gain, gain], "legal"))
        self.assertFalse(promote_candidate([gain, tie, sample(3, good, bad)], "legal"))
        self.assertTrue(promote_candidate([gain, tie, sample(3, good, good)], "legal"))
        self.assertFalse(promote_candidate([gain, tie, sample(3, dict(good, exit=1), good)], "legal"))

    def test_trajectory_excludes_raw_content(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "stream.json"
            path.write_text(json.dumps(dict(
                reads=1, answer="SECRET", metrics={"outcome": "completed"},
                trace=[{"tool": "read", "ok": True, "args": "SECRET"}, {"tool": "SECRET", "ok": False}])))
            trace = RustAgentSubstrate(Path(tmp), path, None).read_trajectory(path, obs_trunc=100, max_chars=500)
            self.assertIn("[ACTION] read", trace)
            self.assertIn("completed", trace)
            self.assertNotIn("SECRET", trace)

    def test_validation_uses_aggregate_cost_only_with_complete_usage(self):
        def row(cost):
            return dict(exit=0, route="office", reads=1, metrics={"outcome": "completed"},
                        answer='{"answer":12}', tokens=cost)

        samples = [dict(seed=i, target=12, base=row(100), candidate=row(cost))
                   for i, cost in enumerate([80, 110, 100])]
        self.assertTrue(promote_candidate(samples, "office"))
        samples[2]["candidate"]["tokens"] = 110
        self.assertFalse(promote_candidate(samples, "office"))
        samples[2]["candidate"]["tokens"] = None
        self.assertFalse(promote_candidate(samples, "office"))
        samples[2]["candidate"]["tokens"] = 20
        samples[0]["target"] = None
        self.assertFalse(promote_candidate(samples, "office"))

    def test_trajectory_bounds_labels_and_counts(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "stream.json"
            path.write_text(json.dumps(dict(
                metrics={"outcome": "SECRET"}, trace=[{"tool": "calculator", "ok": False}] * 80)))
            substrate = RustAgentSubstrate(Path(tmp), path, None)
            trace = substrate.read_trajectory(path, obs_trunc=100, max_chars=2000)
            self.assertEqual(trace.count("[ACTION] calculator failed"), 32)
            self.assertTrue(trace.endswith("[OBSERVATION] unknown"))
            self.assertNotIn("SECRET", trace)
            self.assertEqual(len(substrate.read_trajectory(path, obs_trunc=3, max_chars=16)), 16)

    def test_failed_semantic_check_blocks_promotion(self):
        row = dict(exit=0, reads=1, route="legal", answer='{"answer":2}',
                   metrics={"outcome": "completed", "formatPassed": True,
                            "semantic": {"semanticVerified": False}})
        self.assertFalse(grade(row, 2, "legal"))
        row["metrics"]["semantic"]["semanticVerified"] = True
        self.assertTrue(grade(row, 2, "legal"))

    def test_auxiliary_usage_and_final_route_from_jsonl(self):
        from types import SimpleNamespace
        from unittest.mock import patch

        args = SimpleNamespace(binary=Path("agent"), model="mock", business=True, api_url=None,
                               max_tokens=256, timeout=5)
        for incomplete in (False, True):
            events = [
                dict(type="adaptive_progress", stage="analyzing", family="general"),
                dict(type="adaptive_progress", stage="selected", family="legal"),
                dict(type="message_end", message=dict(role="assistant", content=[], usage={"totalTokens": 100})),
                dict(type="adaptive_metrics", semantic=dict(auxiliaryTokens=70, usageIncomplete=incomplete)),
            ]
            proc = SimpleNamespace(returncode=0, stdout="\n".join(map(json.dumps, events)).encode())
            with patch("run.subprocess.run", return_value=proc):
                result = execute(args, "http://localhost", "Review", "evidence", Path("catalog.json"))
            self.assertEqual(result["route"], "legal")
            self.assertEqual(result["tokens"], None if incomplete else 170)
