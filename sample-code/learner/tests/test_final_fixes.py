"""Final-review fix wave (B-I1..I3, B-M1..M4): each test fails on the code before the fix."""
import copy
import pathlib
import sys
from urllib.error import URLError

import pytest

LEARNER = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(LEARNER))
sys.path.insert(0, str(LEARNER / "tests"))

from achl_learner import beclient, study_arms, worker  # noqa: E402
from achl_learner.adapter import AchlFixtureAdapter  # noqa: E402
from achl_learner.beclient import BeClient  # noqa: E402
from fake_be import FakeBE  # noqa: E402
from fixtures_study import FIXTURES, STUDY, TOKEN  # noqa: E402

TRIGGER = {"studyKey": "k1", "cellRef": "cell/1", "code": "BAD_BOUNDARY", "fixtureIds": ["d1"]}


def test_i1_long_timeout_covers_two_queued_be_requests():
    assert beclient.LONG_TIMEOUT >= 2 * 15 * 60 + 300


def test_i2_validate_tree_enforces_one_prompt_and_one_skill(tmp_path):
    adapter = AchlFixtureAdapter(BeClient("http://127.0.0.1:1", TOKEN), STUDY, tmp_path)
    adapter.validate_tree({"systemprompt.md": "p", "skills/a/SKILL.md": "s"})
    with pytest.raises(ValueError, match="exactly one"):
        adapter.validate_tree({"systemprompt.md": "p", "skills/a/SKILL.md": "s", "skills/b/SKILL.md": "s"})
    with pytest.raises(ValueError, match="exactly one"):
        adapter.validate_tree({"systemprompt.md": "p"})


def test_i3_a_refused_first_trigger_does_not_starve_the_next(tmp_path, monkeypatch):
    second = dict(TRIGGER, studyKey="k2")
    fake = FakeBE(token=TOKEN, study=STUDY, fixtures=FIXTURES, fail_codes={"d1": "BAD_BOUNDARY"},
                  triggers=[TRIGGER, second], refuse_keys={"k1": 409})
    seen = []
    monkeypatch.setattr(worker, "_work", lambda be, trigger, study, root: seen.append(trigger["studyKey"]) or "done")
    try:
        assert worker.run_cycle(BeClient(fake.start(), TOKEN), tmp_path) == "done"
    finally:
        fake.stop()
    assert seen == ["k2"]


def test_i3_all_refused_is_skipped(tmp_path):
    fake = FakeBE(token=TOKEN, study=STUDY, fixtures=FIXTURES, triggers=[TRIGGER], refuse_keys={"k1": 402})
    try:
        assert worker.run_cycle(BeClient(fake.start(), TOKEN), tmp_path) == "skipped"
    finally:
        fake.stop()


def test_m1_lesson_is_normalised_to_the_be_shape():
    assert worker._lesson({"cue": "c", "lesson": "l", "evidence": "e", "confidence": "", "edits": ["x"]}) == \
        {"cue": "c", "lesson": "l", "evidence": "e"}
    assert worker._lesson({"cue": "c", "lesson": "", "evidence": "e"}) is None


def _study_run(tmp_path, monkeypatch, error):
    fake = FakeBE(token=TOKEN, study=STUDY, fixtures=FIXTURES, triggers=[TRIGGER])
    monkeypatch.setattr(worker, "_work", error)
    try:
        client = BeClient(fake.start(), TOKEN)
        try:
            out = worker.run_study(client, TRIGGER, tmp_path)
        except Exception as exc:  # noqa: BLE001
            out = type(exc).__name__
        return out, fake.patches
    finally:
        fake.stop()


def test_m2_transient_errors_do_not_fail_the_study(tmp_path, monkeypatch):
    def boom(status):
        def f(*a):
            raise beclient.BeError(status)
        return f

    assert _study_run(tmp_path, monkeypatch, boom(503)) == ("BeError", [])
    assert _study_run(tmp_path, monkeypatch, boom(402)) == ("budget", ["done"])
    assert _study_run(tmp_path, monkeypatch, boom(500)) == ("BeError", ["failed"])

    def net(*a):
        raise TimeoutError()

    assert _study_run(tmp_path, monkeypatch, net) == ("TimeoutError", [])


def test_m3_tool_use_is_matched_by_exact_name_not_substring(tmp_path):
    study = copy.deepcopy(STUDY)
    study["parentRelease"]["tools"] = {"active": ["read", "write", "edit", "grep", "find", "ls"], "deferred": []}
    adapter = AchlFixtureAdapter(BeClient("http://127.0.0.1:1", TOKEN), study, tmp_path)
    run = tmp_path / "run"
    run.mkdir()
    # "ls" lives in "xlsx" and "tools", "read" in "already", "edit" in "credit": none of those is a call
    (run / "trajectory.md").write_text("[ACTION] write {}\n[OBSERVATION] already read the xlsx tools credit\n", encoding="utf-8")
    tree = study_arms._visible_vs_deferred(adapter, 0, [("d1", run)])
    guidance = (tree / "tool_descriptions" / "tool_guidance.md").read_text(encoding="utf-8")
    assert guidance.splitlines()[0] == "active: write"


def test_m4_parent_lesson_rides_in_candidates_by_default(tmp_path):
    study = copy.deepcopy(STUDY)
    study["parentRelease"]["items"].append({"id": "lesson-abc", "kind": "lesson", "text": "cue: c1\nlesson: l1\nevidence: e1\nconfidence: high\n"})
    adapter = AchlFixtureAdapter(BeClient("http://127.0.0.1:1", TOKEN), study, tmp_path)
    assert adapter.lesson == {"cue": "c1", "lesson": "l1", "evidence": "e1", "confidence": "high"}
    assert AchlFixtureAdapter(BeClient("http://127.0.0.1:1", TOKEN), STUDY, tmp_path).lesson is None


def test_m7_empty_token_names_the_current_variable():
    with pytest.raises(SystemExit, match="AGENT_LEARNER_TOKEN"):
        worker.be_from_env({"AGENT_LEARNER_URL": "http://x", "AGENT_LEARNER_TOKEN": ""})


def test_m9_study_dir_is_removed_when_the_study_closes(tmp_path, monkeypatch):
    def work(be, trigger, study, root):
        d = pathlib.Path(root) / "studies" / worker.slug(study["studyId"])
        d.mkdir(parents=True)
        (d / "x").write_text("y")
        return "done"

    out, _ = _study_run(tmp_path, monkeypatch, work)
    assert out == "done" and not (tmp_path / "studies" / worker.slug("study-1")).exists()


def test_n8_only_network_errors_leave_the_study_unpatched(tmp_path, monkeypatch):
    class Be:
        patched = []

        def create_study(self, key):
            return {"studyId": "st1"}

        def patch_study(self, study_id, status):
            self.patched.append(status)

    for exc, patched in ((URLError("x"), []), (TimeoutError(), []), (ConnectionResetError(), []), (OSError(30, "read-only"), ["failed"])):
        be = Be()
        be.patched = []
        monkeypatch.setattr(worker, "_work", lambda *a, exc=exc: (_ for _ in ()).throw(exc))
        with pytest.raises(type(exc)):
            worker.run_study(be, {"studyKey": "k"}, tmp_path)
        assert be.patched == patched


def test_n10_multi_line_parent_lesson_round_trips_to_the_same_text(tmp_path):
    lesson = {"cue": "totals\ndiffer", "lesson": "Sum every sheet.\n\nThen recheck.", "evidence": "dev-1 failed", "confidence": "high"}
    text = "".join(f"{k}: {lesson[k]}\n" for k in ("cue", "lesson", "evidence", "confidence"))
    study = copy.deepcopy(STUDY)
    study["parentRelease"]["items"].append({"id": "lesson-abc", "kind": "lesson", "text": text})
    adapter = AchlFixtureAdapter(BeClient("http://127.0.0.1:1", TOKEN), study, tmp_path)
    assert adapter.lesson == lesson
    assert "".join(f"{k}: {adapter.lesson[k]}\n" for k in ("cue", "lesson", "evidence", "confidence")) == text
