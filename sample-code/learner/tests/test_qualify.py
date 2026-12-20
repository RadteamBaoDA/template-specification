"""Tests for achl_learner.qualify (D-5 evidence decision + paired cluster bootstrap).

Run from the worktree root:
    py -3.12 -m unittest discover -s sample-code/learner/tests -p "test_qualify.py" -v
The sys.path insert below makes `achl_learner` importable without installing it.
"""
import copy
import json
import pathlib
import re
import sys
import unittest

LEARNER_DIR = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(LEARNER_DIR))

from achl_learner.qualify import (  # noqa: E402
    decide_evidence,
    mulberry32,
    new_evaluation_id,
    paired_bootstrap,
)

# Read-only reference fixture in the rust-lightweight-agent benchmark (worktree root).
QUAL_CASES = pathlib.Path(__file__).resolve().parents[3] / (
    "rust-lightweight-agent/benchmarks/achl/qualification-cases.json"
)


def _example():
    with QUAL_CASES.open(encoding="utf-8") as fh:
        return copy.deepcopy(json.load(fh)["bootstrapExample"])


def _base(**over):
    inp = {
        "policy": {"version": "d5-v1", "allowedFallbackReasons": []},
        "parentDigest": "p1",
        "liveParentDigest": "p1",
        "devGroups": ["d1"],
        "holdoutGroups": ["h1"],
        "negativeControlsPresent": True,
        "internal": {"L0": "PASS", "L1": "PASS", "L2": "PASS"},
        "externalHistory": [{"suiteId": "wb-office", "status": "PASS"}],
    }
    inp.update(over)
    return inp


class MulberryTests(unittest.TestCase):
    def test_mulberry32_matches_js(self):
        # Printed once with node using the JS formula from qualification.test.mjs, seed 42.
        expected = [
            0.6011037519201636,
            0.44829055899754167,
            0.8524657934904099,
            0.6697340414393693,
            0.17481389874592423,
        ]
        rng = mulberry32(42)
        self.assertEqual([rng() for _ in range(5)], expected)


class BootstrapTests(unittest.TestCase):
    def test_bootstrap_example(self):
        out = paired_bootstrap(_example())
        self.assertTrue(out["ok"])
        self.assertEqual(out["ciLower"], 0.38125)
        self.assertEqual(out["baseCoverage"], 1.0)
        self.assertEqual(out["candCoverage"], 1.0)

    def test_missing_grade_lowers_coverage_holds(self):
        p = _example()
        p["tasks"][0]["candidateSeeds"] = [0.8, None]  # one null seed => task ungraded
        out = paired_bootstrap(p)
        self.assertFalse(out["ok"])
        self.assertLess(out["candCoverage"], out["baseCoverage"])

    def test_zero_score_is_valid_not_missing(self):
        p = _example()  # office/legal baseline [0, 0] must still count as graded
        out = paired_bootstrap(p)
        self.assertEqual(out["baseCoverage"], 1.0)

    def test_insufficient_groups_holds(self):
        p = _example()
        p["tasks"] = [t for t in p["tasks"] if t["domain"] != "web" or t["groupId"] == "g-web-1"]
        out = paired_bootstrap(p)
        self.assertFalse(out["ok"])
        self.assertEqual(out["reason"], "INSUFFICIENT_GROUPS")

    def test_replicates_below_minimum_holds(self):
        p = _example()
        p["replicates"] = 9999
        out = paired_bootstrap(p)
        self.assertFalse(out["ok"])
        self.assertEqual(out["reason"], "INVALID_PARAMETERS")


class DecideEvidenceTests(unittest.TestCase):
    def test_pass_is_official_and_internal(self):
        out = decide_evidence(_base())
        self.assertEqual(out["decision"], "eligible")
        self.assertTrue(out["policyValid"])
        self.assertEqual(out["evidenceSource"], "official_and_internal")

    def test_policy_missing_conflicting_or_unversioned_holds(self):
        for policy in ({"missing": True, "version": "d5-v1"},
                       {"conflicting": True, "version": "d5-v1"},
                       {"allowedFallbackReasons": []}):
            with self.subTest(policy=policy):
                out = decide_evidence(_base(policy=policy))
                self.assertEqual(out["decision"], "hold")
                self.assertFalse(out["policyValid"])
                self.assertEqual(out["evidenceSource"], "none")

    def test_group_leakage_rejects(self):
        out = decide_evidence(_base(devGroups=["g"], holdoutGroups=["g"]))
        self.assertEqual(out["decision"], "reject")
        self.assertIn("GROUP_LEAKAGE_DETECTED", out["reasonCodes"])

    def test_external_fail_rejects_and_preserves_verdict(self):
        out = decide_evidence(_base(externalHistory=[{"status": "FAIL"}]))
        self.assertEqual(out["decision"], "reject")
        self.assertEqual(out["preservedOriginalVerdict"], "FAIL")
        self.assertFalse(out["suspendActiveCanary"])
        self.assertEqual(out["evidenceSource"], "none")

    def test_external_fail_after_canary_suspends_canary(self):
        out = decide_evidence(_base(activeCanary=True, externalHistory=[{"status": "FAIL"}]))
        self.assertEqual(out["decision"], "reject")
        self.assertTrue(out["suspendActiveCanary"])
        self.assertTrue(out["fallbackToPreviousRelease"])

    def test_external_fail_beats_later_outage(self):
        hist = [{"status": "FAIL"},
                {"status": "INFRA_ERROR", "retryCount": 2, "verifiedOutage": True}]
        out = decide_evidence(_base(policy={"version": "d5-v1", "retryLimit": 2,
                                            "allowedFallbackReasons": ["BLOCKED_INFRA"]},
                                    externalHistory=hist))
        self.assertEqual(out["decision"], "reject")
        self.assertEqual(out["preservedOriginalVerdict"], "FAIL")

    def test_stale_parent_holds(self):
        out = decide_evidence(_base(parentDigest="p-old", liveParentDigest="p-new"))
        self.assertEqual(out["decision"], "hold")

    def test_missing_negative_controls_hold(self):
        out = decide_evidence(_base(negativeControlsPresent=False))
        self.assertEqual(out["decision"], "hold")
        self.assertIn("MISSING_NEGATIVE_CONTROLS", out["reasonCodes"])

    def test_internal_fail_rejects(self):
        out = decide_evidence(_base(internal={"L0": "PASS", "L1": "FAIL", "L2": "PASS"}))
        self.assertEqual(out["decision"], "reject")
        self.assertIn("INTERNAL_SUITE_FAILED", out["reasonCodes"])

    def test_failing_bootstrap_holds(self):
        p = _example()
        p["minBenefit"] = 0.9  # ciLower 0.38 cannot exceed this
        out = decide_evidence(_base(internal={"L0": "PASS", "L1": "PASS", "L2": "PASS",
                                              "L2Bootstrap": p}))
        self.assertEqual(out["decision"], "hold")

    def test_passing_bootstrap_is_eligible(self):
        out = decide_evidence(_base(internal={"L0": "PASS", "L1": "PASS", "L2": "PASS",
                                              "L2Bootstrap": _example()}))
        self.assertEqual(out["decision"], "eligible")

    def test_missing_external_state_holds(self):
        out = decide_evidence(_base(externalHistory=[]))
        self.assertEqual(out["decision"], "hold")
        self.assertIn("MISSING_EXTERNAL_STATE", out["reasonCodes"])

    def test_unknown_external_status_holds(self):
        out = decide_evidence(_base(externalHistory=[{"status": "MISSING_GRADE"}]))
        self.assertEqual(out["decision"], "hold")
        self.assertIn("EXTERNAL_MISSING_GRADE", out["reasonCodes"])

    def test_license_legally_mandatory_holds_without_fetch(self):
        pol = {"version": "d5-v1", "legallyMandatoryExternal": True,
               "allowedFallbackReasons": ["BLOCKED_LICENSE"]}
        out = decide_evidence(_base(policy=pol, externalHistory=[{"status": "BLOCKED_LICENSE"}]))
        self.assertEqual(out["decision"], "hold")
        self.assertIs(out["fetchedRestrictedAssets"], False)

    def test_license_registered_exception_is_internal_only(self):
        pol = {"version": "d5-v1", "legallyMandatoryExternal": False,
               "allowedFallbackReasons": ["BLOCKED_LICENSE"]}
        out = decide_evidence(_base(policy=pol, externalHistory=[{"status": "BLOCKED_LICENSE"}]))
        self.assertEqual(out["decision"], "eligible")
        self.assertEqual(out["evidenceSource"], "internal_only")

    def test_license_unregistered_exception_holds(self):
        out = decide_evidence(_base(externalHistory=[{"status": "BLOCKED_LICENSE"}]))
        self.assertEqual(out["decision"], "hold")

    def test_agent_crash_is_not_outage_holds(self):
        pol = {"version": "d5-v1", "retryLimit": 2, "allowedFallbackReasons": ["BLOCKED_INFRA"]}
        hist = [{"status": "INFRA_ERROR", "retryCount": 2, "isAgentCrash": True,
                 "verifiedOutage": False}]
        out = decide_evidence(_base(policy=pol, externalHistory=hist))
        self.assertEqual(out["decision"], "hold")
        self.assertIn("AGENT_CRASH_NOT_OUTAGE", out["reasonCodes"])

    def test_infra_below_retry_limit_schedules_retry(self):
        pol = {"version": "d5-v1", "retryLimit": 3, "allowedFallbackReasons": ["BLOCKED_INFRA"]}
        hist = [{"status": "INFRA_ERROR", "retryCount": 1, "verifiedOutage": True}]
        out = decide_evidence(_base(policy=pol, externalHistory=hist))
        self.assertEqual(out["decision"], "hold")
        self.assertIs(out["retryScheduled"], True)

    def test_infra_missing_retry_count_counts_as_zero(self):
        pol = {"version": "d5-v1", "retryLimit": 1, "allowedFallbackReasons": ["BLOCKED_INFRA"]}
        hist = [{"status": "INFRA_ERROR", "verifiedOutage": True}]
        out = decide_evidence(_base(policy=pol, externalHistory=hist))
        self.assertIs(out["retryScheduled"], True)

    def test_infra_verified_outage_at_limit_is_internal_only(self):
        pol = {"version": "d5-v1", "retryLimit": 2, "allowedFallbackReasons": ["BLOCKED_INFRA"]}
        hist = [{"status": "INFRA_ERROR", "retryCount": 2, "verifiedOutage": True}]
        out = decide_evidence(_base(policy=pol, externalHistory=hist))
        self.assertEqual(out["decision"], "eligible")
        self.assertEqual(out["evidenceSource"], "internal_only")

    def test_infra_unverified_outage_holds(self):
        pol = {"version": "d5-v1", "retryLimit": 2, "allowedFallbackReasons": ["BLOCKED_INFRA"]}
        hist = [{"status": "INFRA_ERROR", "retryCount": 2, "verifiedOutage": False}]
        out = decide_evidence(_base(policy=pol, externalHistory=hist))
        self.assertEqual(out["decision"], "hold")

    def test_unsupported_domain_registered_is_internal_only(self):
        pol = {"version": "d5-v1", "domainRegisteredPreExec": True, "allowedFallbackReasons": []}
        out = decide_evidence(_base(policy=pol, externalHistory=[{"status": "UNSUPPORTED_DOMAIN"}]))
        self.assertEqual(out["decision"], "eligible")
        self.assertEqual(out["evidenceSource"], "internal_only")

    def test_unsupported_domain_unregistered_holds(self):
        out = decide_evidence(_base(externalHistory=[{"status": "UNSUPPORTED_DOMAIN"}]))
        self.assertEqual(out["decision"], "hold")

    def test_no_risk_derived_decision_leaks_out(self):
        for kind in ("novel_text", "new_prompt", "model_route", "code"):
            with self.subTest(kind=kind):
                out = decide_evidence(_base(effectiveDiff=[{"kind": kind}]))
                self.assertIn(out["decision"], {"hold", "reject", "eligible"})

    def test_reject_and_hold_force_evidence_source_none(self):
        out = decide_evidence(_base(externalHistory=[{"status": "FAIL"}]))
        self.assertEqual(out["evidenceSource"], "none")
        out = decide_evidence(_base(negativeControlsPresent=False))
        self.assertEqual(out["evidenceSource"], "none")

    def test_missing_evidence_holds(self):
        for key, code in (("parentDigest", "STALE_PARENT_RELEASE"),
                          ("liveParentDigest", "STALE_PARENT_RELEASE"),
                          ("negativeControlsPresent", "MISSING_NEGATIVE_CONTROLS")):
            with self.subTest(key=key):
                inp = _base()
                inp.pop(key, None)
                out = decide_evidence(inp)
                self.assertEqual(out["decision"], "hold")
                self.assertEqual(out["reasonCodes"], [code])
        for lvl in ("L0", "L1", "L2"):
            with self.subTest(level=lvl):
                inp = _base()
                inp["internal"] = {k: v for k, v in inp["internal"].items() if k != lvl}
                out = decide_evidence(inp)
                self.assertEqual(out["decision"], "hold")
                self.assertEqual(out["reasonCodes"], ["INTERNAL_SUITE_MISSING"])

    def test_external_status_is_enum_only(self):
        out = decide_evidence(_base(externalHistory=[{"status": "secret token abc"}]))
        self.assertEqual(out["reasonCodes"], ["EXTERNAL_UNKNOWN"])
        out = decide_evidence(_base(externalHistory=[{"status": "TIMEOUT"}]))
        self.assertEqual(out["reasonCodes"], ["EXTERNAL_TIMEOUT"])
        for latest in ({}, {"status": None}):
            out = decide_evidence(_base(externalHistory=[latest]))
            self.assertEqual(out["reasonCodes"], ["MISSING_EXTERNAL_STATE"])


class InputShapeTests(unittest.TestCase):
    def test_policy_not_a_dict_holds_as_invalid_input(self):
        out = decide_evidence({"policy": "x"})
        self.assertEqual(out["decision"], "hold")
        self.assertFalse(out["policyValid"])
        self.assertEqual(out["reasonCodes"], ["INVALID_INPUT"])

    def test_wrong_container_shapes_hold_as_invalid_input(self):
        for over in ({"externalHistory": "PASS"}, {"externalHistory": ["PASS"]}, {"internal": ["L0"]}):
            out = decide_evidence(_base(**over))
            self.assertEqual(out["decision"], "hold", over)
            self.assertEqual(out["reasonCodes"], ["INVALID_INPUT"], over)

    def test_non_numeric_retry_count_holds_as_invalid_input(self):
        out = decide_evidence(_base(externalHistory=[{"status": "INFRA_ERROR", "retryCount": "two"}]))
        self.assertEqual(out["decision"], "hold")
        self.assertEqual(out["reasonCodes"], ["INVALID_INPUT"])

    def test_non_dict_input_holds_as_invalid_input(self):
        for bad in (None, ["policy"], "policy", 7):
            with self.subTest(inp=bad):
                out = decide_evidence(bad)
                self.assertEqual(out["decision"], "hold")
                self.assertFalse(out["policyValid"])
                self.assertEqual(out["reasonCodes"], ["INVALID_INPUT"])

    def test_non_iterable_or_unhashable_group_lists_hold_as_invalid_input(self):
        for over in ({"devGroups": 5},
                     {"holdoutGroups": [["h1"]]},
                     {"policy": {"version": "d5-v1", "allowedFallbackReasons": [{"x": 1}]}}):
            with self.subTest(over=over):
                out = decide_evidence(_base(**over))
                self.assertEqual(out["decision"], "hold")
                self.assertEqual(out["reasonCodes"], ["INVALID_INPUT"])

    def test_non_finite_retry_values_hold_as_invalid_input(self):
        inf, nan = float("inf"), float("nan")
        cases = (
            _base(externalHistory=[{"status": "INFRA_ERROR", "retryCount": inf}]),
            _base(externalHistory=[{"status": "INFRA_ERROR", "retryCount": nan}]),
            _base(policy={"version": "d5-v1", "retryLimit": inf},
                  externalHistory=[{"status": "INFRA_ERROR", "retryCount": 0}]),
        )
        for inp in cases:
            with self.subTest(inp=inp):
                out = decide_evidence(inp)
                self.assertEqual(out["decision"], "hold")
                self.assertEqual(out["reasonCodes"], ["INVALID_INPUT"])

    def test_malformed_bootstrap_holds_without_crash(self):
        out = decide_evidence(_base(internal={"L0": "PASS", "L1": "PASS", "L2": "PASS",
                                              "L2Bootstrap": "x"}))
        self.assertEqual(out["reasonCodes"], ["INVALID_INPUT"])
        p = _example()
        p["tasks"][0] = 1  # non-dict task
        self.assertEqual(paired_bootstrap(p)["reason"], "INVALID_PARAMETERS")
        p = _example()
        p["tasks"][0]["domain"] = ["web"]  # unhashable domain
        self.assertEqual(paired_bootstrap(p)["reason"], "INVALID_PARAMETERS")
        p = _example()
        p["registeredDomains"] = [["web"]]
        self.assertEqual(paired_bootstrap(p)["reason"], "INVALID_PARAMETERS")

    def test_empty_external_status_is_missing_not_unknown(self):
        out = decide_evidence(_base(externalHistory=[{"status": ""}]))
        self.assertEqual(out["reasonCodes"], ["MISSING_EXTERNAL_STATE"])


class EvaluationIdTests(unittest.TestCase):
    def test_format(self):
        self.assertRegex(new_evaluation_id(), re.compile(r"^eval-[0-9a-f]{32}$"))


if __name__ == "__main__":
    unittest.main()
