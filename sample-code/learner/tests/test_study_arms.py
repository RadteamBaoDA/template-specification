"""run_arm (live cheap arms): edits stay within approved refs, bounded retries, K2 arms are not cheap."""
import copy
import pathlib
import sys

LEARNER = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(LEARNER))
sys.path.insert(0, str(LEARNER / "tests"))

from achl_learner import study_arms  # noqa: E402
from achl_learner.adapter import AchlFixtureAdapter  # noqa: E402
from achl_learner.beclient import BeClient  # noqa: E402
from fake_be import FakeBE  # noqa: E402
from fixtures_study import FIXTURES, STUDY, TOKEN  # noqa: E402


def _arm(tmp_path, arm, fixer, study=STUDY):
    fake = FakeBE(token=TOKEN, study=study, fixtures=FIXTURES, fail_codes={"d1": "BAD_BOUNDARY"}, fixer=fixer)
    try:
        adapter = AchlFixtureAdapter(BeClient(fake.start(), TOKEN), study, tmp_path)
        for fid in study["devFixtureIds"]:  # the worker's reproduction step runs first
            adapter.execute(fid, None, f"{study['studyId']}/reproduce/{fid}")
        res = study_arms.run_arm({"arm": arm, "studyId": study["studyId"], "devFixtureIds": study["devFixtureIds"],
                                  "code": "BAD_BOUNDARY", "adapter": adapter})
        return res, adapter, fake
    finally:
        fake.stop()


def _ids(body):
    return {i["id"] for i in body["packageDraft"]["items"]}


def test_single_workflow_switches_to_the_other_approved_skill(tmp_path):
    res, adapter, fake = _arm(tmp_path, "single_workflow", lambda d: "workbook-reconcile@1" in {i["id"] for i in d["items"]})
    assert res["resolved"] is True and res["lesson"] is None
    tree = pathlib.Path(res["tree"])
    assert (tree / "skills/workbook-reconcile/SKILL.md").is_file()
    assert not (tree / "skills/workbook-enumerate").exists()
    cand = [b for b in fake.rollout_bodies if "packageDraft" in b]
    # the approved ref keeps its catalog id, and the parent's prompt is untouched
    assert cand and _ids(cand[0]) == {"office-base", "workbook-reconcile@1"}


def test_visible_vs_deferred_defers_the_tools_the_baseline_never_used(tmp_path):
    res, adapter, fake = _arm(tmp_path, "visible_vs_deferred", lambda d: bool(d["manifest"].get("deferred")))
    assert res["resolved"] is True
    guidance = (pathlib.Path(res["tree"]) / "tool_descriptions/tool_guidance.md").read_text(encoding="utf-8")
    assert "active: run" in guidance and "deferred:" in guidance and "browse" in guidance.split("deferred:")[1]
    manifest = [b for b in fake.rollout_bodies if "packageDraft" in b][0]["packageDraft"]["manifest"]
    assert manifest["active"] == ["run"] and "run" not in manifest["deferred"]


def test_unresolved_arm_retries_at_most_max_edit_retries(tmp_path):
    res, _, fake = _arm(tmp_path, "visible_vs_deferred", lambda d: False)
    assert res["resolved"] is False
    tries = [b for b in fake.rollout_bodies if "packageDraft" in b and b["fixtureId"] == "d1"]
    assert len(tries) == study_arms.MAX_EDIT_RETRIES + 1


def test_k2_arms_are_not_cheap_and_cheap_arms_charge_no_k2(tmp_path):
    assert study_arms.charges_for("recursive_k1") == study_arms.K2_CHARGES
    assert study_arms.charges_for("single_workflow") == ()
    for arm in ("repair_arm", "recursive_k1"):
        res, _, fake = _arm(tmp_path / arm, arm, lambda d: True)
        assert res is None and not [b for b in fake.rollout_bodies if "packageDraft" in b]


def test_no_alternate_or_no_budget_is_no_candidate(tmp_path):
    bare = copy.deepcopy(STUDY)
    bare["alternateItems"] = []
    res, _, _ = _arm(tmp_path / "a", "single_workflow", lambda d: True, bare)
    assert res is None or res["resolved"] is False
    broke = copy.deepcopy(STUDY)
    broke["budgetUsd"] = 0
    res, _, fake = _arm(tmp_path / "b", "single_workflow", lambda d: True, broke)
    assert res is None and not [b for b in fake.rollout_bodies if "packageDraft" in b]
