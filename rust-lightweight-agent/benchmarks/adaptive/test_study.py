import tempfile
import unittest
from pathlib import Path

from run import FAMILIES, fixture
from study import choose_candidate, source_value


class TestEvidence(unittest.TestCase):
    def test_promotion_requires_a_verified_improvement(self):
        from study import improves
        correct = dict(exit=0, reads=1, route="professional", answer='{"answer":-5}', tokens=100)
        wrong = dict(correct, answer='{"answer":5}')
        self.assertFalse(improves(correct, correct, -5, "professional"))
        self.assertFalse(improves(correct, wrong, -5, "professional"))
        self.assertFalse(improves(correct, dict(correct, tokens=None), -5, "professional"))
        self.assertTrue(improves(wrong, correct, -5, "professional"))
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
