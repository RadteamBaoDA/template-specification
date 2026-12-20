"""Worker contract tests (container): AR-1 stdout silence, arm contract, derived evidence gates."""
import pathlib
import sys

LEARNER = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(LEARNER))
sys.path.insert(0, str(LEARNER / "tests"))

from achl_learner import study_arms, worker  # noqa: E402
from achl_learner.beclient import BeClient  # noqa: E402
from fake_be import FakeBE  # noqa: E402
from fixtures_study import FIXTURES, STUDY, TOKEN  # noqa: E402

TRIGGER = {"studyKey": "k1", "cellRef": "cell/1", "code": "BAD_BOUNDARY", "fixtureIds": ["d1"]}


def test_domain_run_writes_nothing_to_stdout_or_stderr(monkeypatch, capsys, tmp_path):
    class Adapter:
        class spec:
            runs_root = tmp_path

    def noisy(*a, **k):
        print("secret/skill-name")
        print("secret/path", file=sys.stderr)
        return None

    monkeypatch.setattr(worker, "run_domain", noisy)
    worker._domain(Adapter, None, tmp_path, STUDY, TRIGGER, "agg")
    out = capsys.readouterr()
    assert out.out == "" and out.err == ""


def _cycle(tmp_path, monkeypatch, arm, calls):
    fake = FakeBE(token=TOKEN, study=STUDY, fixtures=FIXTURES, fail_codes={"d1": "BAD_BOUNDARY"},
                  triggers=[TRIGGER])
    client = BeClient(fake.start(), TOKEN)
    monkeypatch.setattr(study_arms, "run_arm", arm, raising=False)
    monkeypatch.setattr(worker, "run_domain", lambda *a, **k: calls.append(1))
    try:
        return worker.run_cycle(client, tmp_path), fake
    finally:
        fake.stop()


def test_resolved_arm_skips_full_recursion(tmp_path, monkeypatch):
    cand = tmp_path / "cand"
    cand.mkdir()
    (cand / "systemprompt.md").write_text("fixed\n", encoding="utf-8")
    calls = []
    status, fake = _cycle(tmp_path, monkeypatch,
                          lambda req: {"resolved": True, "tree": cand, "lesson": None}, calls)
    assert calls == [] and status == "review" and len(fake.candidates) == 1
    # the evaluation names the package the BE ran on holdout; the lesson (none here) travels with that package
    assert fake.evaluations[0]["packageDigest"] == "sha256:cand-plain"


def test_lesson_candidate_is_evaluated_with_its_lesson(tmp_path, monkeypatch):
    cand = tmp_path / "cand"
    cand.mkdir()
    (cand / "systemprompt.md").write_text("fixed\n", encoding="utf-8")
    lesson = {"cue": "c", "lesson": "l", "evidence": "e", "confidence": "high"}
    status, fake = _cycle(tmp_path, monkeypatch,
                          lambda req: {"resolved": True, "tree": cand, "lesson": lesson}, [])
    holdout = [b for b in fake.rollout_bodies if b["fixtureId"].startswith("h") and "packageDraft" in b]
    assert holdout and all(b["packageDraft"]["lesson"] == lesson for b in holdout)
    assert fake.evaluations[0]["packageDigest"] == "sha256:cand-lesson"
    assert fake.candidates[0]["lesson"] == lesson


def test_unresolved_arm_runs_full_recursion(tmp_path, monkeypatch):
    calls = []
    status, _ = _cycle(tmp_path, monkeypatch, lambda req: {"resolved": False}, calls)
    assert calls and status == "no-candidate"


def test_evidence_gates_follow_their_inputs():
    base = dict(study=STUDY, rollout_parent="sha256:parent", reproduced=["d1"],
                diff=[{"path": "systemprompt.md", "kind": "prompt"}], valid=True)
    gates = worker._gates(**base)
    assert gates == {"parentDigest": "sha256:parent", "liveParentDigest": "sha256:parent",
                     "negativeControlsPresent": True, "L0": "PASS", "L2": "PASS"}
    assert worker._gates(**{**base, "reproduced": []})["negativeControlsPresent"] is False
    assert worker._gates(**{**base, "rollout_parent": "sha256:old"})["parentDigest"] == "sha256:old"
    assert worker._gates(**{**base, "valid": False})["L2"] == "FAIL"
    code = [{"path": "scripts/a.py", "kind": "code"}]
    assert worker._gates(**{**base, "diff": code})["L0"] == "FAIL"


def test_be_client_reads_the_compose_env_names_first():
    be = worker.be_from_env({"AGENT_LEARNER_URL": "http://127.0.0.1:8789", "AGENT_LEARNER_TOKEN": "t" * 40,
                             "ACHL_BE_URL": "http://old", "ACHL_LEARNER_TOKEN": "old"})
    assert be.base_url == "http://127.0.0.1:8789"
    old = worker.be_from_env({"ACHL_BE_URL": "http://old", "ACHL_LEARNER_TOKEN": "old"})
    assert old.base_url == "http://old"


def test_held_release_conflict_ends_the_study_as_held(tmp_path, monkeypatch):
    cand = tmp_path / "cand"
    cand.mkdir()
    (cand / "systemprompt.md").write_text("fixed\n", encoding="utf-8")
    fake = FakeBE(token=TOKEN, study=STUDY, fixtures=FIXTURES, fail_codes={"d1": "BAD_BOUNDARY"}, triggers=[TRIGGER],
                  errors={"/internal/achl/candidates": (409, {"error": "release_held"})})
    client = BeClient(fake.start(), TOKEN)
    monkeypatch.setattr(study_arms, "run_arm", lambda req: {"resolved": True, "tree": cand, "lesson": None}, raising=False)
    monkeypatch.setattr(worker, "run_domain", lambda *a, **k: None)
    try:
        status = worker.run_cycle(client, tmp_path)
    finally:
        fake.stop()
    assert status == "held" and fake.patches[-1] == "done" and "failed" not in fake.patches
