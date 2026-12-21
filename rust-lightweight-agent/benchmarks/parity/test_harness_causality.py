"""Causal validation contracts for deterministic harness fixtures."""
from __future__ import annotations

import pathlib
import sys
import unittest

PARITY_DIR = pathlib.Path(__file__).resolve().parent
if str(PARITY_DIR) not in sys.path:
    sys.path.insert(0, str(PARITY_DIR))


class HarnessCausalityTests(unittest.TestCase):
    def test_h2_requires_failed_then_successful_distinct_validation(self) -> None:
        import adapters

        two_unvalidated_writes = [{"kind": "harness_validation", "call_id": "w1", "passed": True}]
        pass_without_repair = [
            {"kind": "harness_validation", "call_id": "w1", "passed": True},
            {"kind": "harness_validation", "call_id": "w2", "passed": True},
        ]
        failed_without_correction = [
            {"kind": "harness_validation", "call_id": "w1", "passed": False},
        ]
        corrected_and_verified = [
            {"kind": "harness_validation", "call_id": "w1", "passed": False},
            {"kind": "harness_validation", "call_id": "w2", "passed": True},
        ]
        self.assertTrue(adapters.verify_harness_effects("H2", two_unvalidated_writes, {}))
        self.assertTrue(adapters.verify_harness_effects("H2", pass_without_repair, {}))
        self.assertTrue(adapters.verify_harness_effects("H2", failed_without_correction, {}))
        self.assertEqual(adapters.verify_harness_effects("H2", corrected_and_verified, {}), [])

    def test_h4_requires_two_isolated_children_and_delivered_results(self) -> None:
        import adapters

        parent_reads = [
            {"kind": "child_source_read", "role": "parent", "path": "part_a.txt", "value": "partA=19"},
            {"kind": "child_source_read", "role": "parent", "path": "part_b.txt", "value": "partB=23"},
        ]
        independent = [
            {"kind": "child_delegated", "role": "child-1"},
            {"kind": "child_delegated", "role": "child-2"},
            {"kind": "child_source_read", "role": "child-1", "path": "part_a.txt", "value": "partA=19"},
            {"kind": "child_source_read", "role": "child-2", "path": "part_b.txt", "value": "partB=23"},
            {"kind": "child_result_delivered", "part": "part_a"},
            {"kind": "child_result_delivered", "part": "part_b"},
        ]
        reused_child = [
            {"kind": "child_delegated", "role": "child-1"},
            {"kind": "child_source_read", "role": "child-1", "path": "part_a.txt", "value": "partA=19"},
            {"kind": "child_source_read", "role": "child-1", "path": "part_b.txt", "value": "partB=23"},
            {"kind": "child_result_delivered", "part": "part_a"},
            {"kind": "child_result_delivered", "part": "part_b"},
        ]
        self.assertTrue(adapters.verify_harness_effects("H4", parent_reads, {}))
        self.assertTrue(adapters.verify_harness_effects("H4", reused_child, {}))
        self.assertEqual(adapters.verify_harness_effects("H4", independent, {}), [])


if __name__ == "__main__":
    unittest.main()
