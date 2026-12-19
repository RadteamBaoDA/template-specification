import pathlib
import sys

import pytest

LEARNER = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(LEARNER))
sys.path.insert(0, str(LEARNER / "tests"))

from achl_learner.adapter import AchlFixtureAdapter  # noqa: E402
from achl_learner.beclient import BeClient  # noqa: E402
from achl_learner.proposer import BeProposer  # noqa: E402
from fake_be import FakeBE  # noqa: E402
from fixtures_study import FIXTURES, STUDY, TOKEN  # noqa: E402

GRADER_MARKERS = ("pass_rate", "passed_count", "deterministic_eval_")


@pytest.fixture
def be():
    fake = FakeBE(token=TOKEN, study=STUDY, fixtures=FIXTURES, fail_codes={"d1": "BAD_BOUNDARY"})
    url = fake.start()
    yield fake, BeClient(url, TOKEN)
    fake.stop()


def _rollouts(fake):
    return sum(1 for m, p in fake.requests if p == "/internal/achl/rollouts")


def test_execute_idempotent_by_run_id(tmp_path, be):
    fake, client = be
    adapter = AchlFixtureAdapter(client, STUDY, tmp_path)
    first = adapter.execute("d1", None, "run-1")
    second = adapter.execute("d1", None, "run-1")
    assert first == second
    assert _rollouts(fake) == 1
    assert (first / "done").is_file()


def test_no_grader_markers_in_evidence(tmp_path, be):
    fake, client = be
    adapter = AchlFixtureAdapter(client, STUDY, tmp_path)
    run_dir = adapter.execute("d1", None, "run-markers")
    text = "".join(p.read_text(encoding="utf-8") for p in run_dir.rglob("*") if p.is_file())
    assert not [m for m in GRADER_MARKERS if m in text]
    assert adapter.outcome(run_dir) == {"status": "failed", "failedChecks": ["BAD_BOUNDARY"]}
    assert adapter.score(run_dir, "d1") == {"n_passed": 0, "n_criteria": 1}


def test_validate_tree_rejects_unknown_paths(tmp_path, be):
    _, client = be
    adapter = AchlFixtureAdapter(client, STUDY, tmp_path)
    adapter.validate_tree({"systemprompt.md": "x", "scripts/a.py": "y"})
    with pytest.raises(ValueError, match="guardrails.md"):
        adapter.validate_tree({"guardrails.md": "no"})


def test_beproposer_stage_returns_workspace(tmp_path, be):
    fake, client = be
    proposer = BeProposer(AchlFixtureAdapter(client, STUDY, tmp_path).spec.channels["proposer"],
                          be=client, study_id="study-1")
    ctx = tmp_path / "ctx"
    ctx.mkdir()
    (ctx / "note.md").write_text("context", encoding="utf-8")
    reply = proposer.call("edit it", ctx, "inv1.a1")
    assert reply.ok and reply.workspace == ctx / "harness"
    assert (ctx / "harness" / "systemprompt.md").read_text(encoding="utf-8") == "edited prompt\n"
    select = proposer.call("pick one", ctx, "select.inv1")
    assert select.ok and select.workspace is None


def test_beproposer_rejects_leak_globs_and_maps_refusal(tmp_path, be):
    _, client = be
    proposer = BeProposer(AchlFixtureAdapter(client, STUDY, tmp_path).spec.channels["proposer"],
                          be=client, study_id="study-1")
    ctx = tmp_path / "ctx"
    ctx.mkdir()
    (ctx / "expected_answer.txt").write_text("secret", encoding="utf-8")
    with pytest.raises(ValueError, match="leak-glob"):
        proposer.call("edit", ctx, "inv1.a1")


def test_autotrigger_writes_into_systemprompt():
    from harness2.core import tree as harness_tree
    from achl_learner.substrate import RustAgentSubstrate

    surface = RustAgentSubstrate().surface()
    tree = {"systemprompt.md": "be brief\n",
            "skills/doc-review/SKILL.md": "---\ndescription: review docs\n---\nbody\n"}
    assert harness_tree.autotrigger(surface, tree) == ["doc-review"]
    assert None not in tree
    assert "- Skill `doc-review`: review docs." in tree["systemprompt.md"]
