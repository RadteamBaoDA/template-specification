import pathlib
import sys

import pytest
from harness2.core.context import GRADER_VERDICT_MARKERS as GRADER_MARKERS
from harness2.core.proposer import ProposerError

LEARNER = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(LEARNER))
sys.path.insert(0, str(LEARNER / "tests"))

from achl_learner.adapter import AchlFixtureAdapter  # noqa: E402
from achl_learner.beclient import BeClient  # noqa: E402
from achl_learner.proposer import BeProposer  # noqa: E402
from fake_be import FakeBE  # noqa: E402
from fixtures_study import FIXTURES, STUDY, TOKEN  # noqa: E402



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
    adapter.validate_tree({"systemprompt.md": "x", "skills/a/SKILL.md": "y"})
    with pytest.raises(ValueError, match="guardrails.md"):
        adapter.validate_tree({"guardrails.md": "no"})
    for rel in ("scripts/a.py", "plugin/h.ts", "sub_agents/h/AGENT.md"):
        with pytest.raises(ValueError, match="not packaged"):
            adapter.validate_tree({rel: "y"})


def test_beproposer_stage_returns_workspace(tmp_path, be):
    fake, client = be
    proposer = BeProposer(AchlFixtureAdapter(client, STUDY, tmp_path).spec.channels["proposer"],
                          be=client, study_id="study-1")
    ctx = tmp_path / "ctx"
    ctx.mkdir(parents=True)
    (ctx / "note.md").write_text("context", encoding="utf-8")
    reply = proposer.call("edit it", ctx, "inv1.a1")
    assert reply.ok and reply.workspace == ctx / "harness"
    assert (ctx / "harness" / "systemprompt.md").read_text(encoding="utf-8") == "edited prompt\n"
    select = proposer.call("pick one", ctx, "select.inv1")
    assert select.ok and select.workspace is None


def test_beproposer_maps_leak_glob_to_proposer_error(tmp_path, be):
    _, client = be
    proposer = BeProposer(AchlFixtureAdapter(client, STUDY, tmp_path).spec.channels["proposer"],
                          be=client, study_id="study-1")
    ctx = tmp_path / "ctx"
    ctx.mkdir(parents=True)
    (ctx / "expected_answer.txt").write_text("secret", encoding="utf-8")
    with pytest.raises(ProposerError) as exc:
        proposer.call("edit", ctx, "inv1.a1")
    assert "expected_answer" not in str(exc.value)


@pytest.mark.parametrize("status", [402, 412])
def test_beproposer_maps_refusal_statuses(tmp_path, status):
    fake = FakeBE(token=TOKEN, study=STUDY, fixtures=FIXTURES,
                  errors={"/internal/achl/editor-sessions": status})
    client = BeClient(fake.start(), TOKEN)
    try:
        proposer = BeProposer(
            AchlFixtureAdapter(client, STUDY, tmp_path).spec.channels["proposer"],
            be=client, study_id="study-1")
        ctx = tmp_path / "ctx"
        ctx.mkdir()
        with pytest.raises(ProposerError, match=str(status)):
            proposer.call("edit", ctx, "inv1.a1")
    finally:
        fake.stop()


def test_beproposer_maps_network_failure(tmp_path):
    client = BeClient("http://127.0.0.1:9", TOKEN)
    proposer = BeProposer(AchlFixtureAdapter(client, STUDY, tmp_path).spec.channels["proposer"],
                          be=client, study_id="study-1")
    ctx = tmp_path / "ctx"
    ctx.mkdir(parents=True)
    with pytest.raises(ProposerError):
        proposer.call("edit", ctx, "inv1.a1")


def _proposer_with_tree(tmp_path, files=None, tar_override=None):
    import base64
    fake = FakeBE(token=TOKEN, study=STUDY, fixtures=FIXTURES, tree_files=files)
    url = fake.start()
    client = BeClient(url, TOKEN)
    if tar_override is not None:
        client.editor_session = lambda *a, **k: {"treeTarB64": base64.b64encode(
            tar_override).decode("ascii"), "text": "", "chargeUsd": 0}
    proposer = BeProposer(AchlFixtureAdapter(client, STUDY, tmp_path).spec.channels["proposer"],
                          be=client, study_id="study-1")
    ctx = tmp_path / "ctx"
    ctx.mkdir(parents=True)
    return fake, proposer, ctx


def test_untar_rejects_oversize_and_links(tmp_path):
    import io
    import tarfile
    fake, proposer, ctx = _proposer_with_tree(tmp_path, {"big.md": "x" * (9 * 1024 * 1024)})
    try:
        with pytest.raises(ProposerError):
            proposer.call("edit", ctx, "inv1.a1")
    finally:
        fake.stop()
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w") as tar:
        link = tarfile.TarInfo("l")
        link.type = tarfile.SYMTYPE
        link.linkname = "systemprompt.md"
        tar.addfile(link)
    fake, proposer, ctx = _proposer_with_tree(tmp_path / "b", tar_override=buf.getvalue())
    try:
        with pytest.raises(ProposerError):
            proposer.call("edit", ctx, "inv1.a1")
    finally:
        fake.stop()


def test_untar_rejects_too_many_members(tmp_path):
    fake, proposer, ctx = _proposer_with_tree(tmp_path, {f"f{i}.md": "" for i in range(2001)})
    try:
        with pytest.raises(ProposerError):
            proposer.call("edit", ctx, "inv1.a1")
    finally:
        fake.stop()


def test_base_tree_round_trips_ids_and_edit_gets_new_id(tmp_path, be):
    _, client = be
    adapter = AchlFixtureAdapter(client, STUDY, tmp_path)
    base = adapter.base_harness()
    ids = {i["kind"]: i["id"] for i in adapter.draft(base)["items"]}
    assert ids == {"prompt": "office-base", "skill": "workbook-enumerate@1"}
    assert all(i["sha256"] for i in adapter.draft(base)["items"])
    (base / "skills/workbook-enumerate/SKILL.md").write_text("# changed\n", encoding="utf-8")
    ids = {i["kind"]: i["id"] for i in adapter.draft(base)["items"]}
    assert ids["prompt"] == "office-base" and ids["skill"] != "workbook-enumerate@1"


def test_autotrigger_writes_into_systemprompt():
    from harness2.core import tree as harness_tree
    from achl_learner.substrate import RustAgentSubstrate

    surface = RustAgentSubstrate().surface()
    tree = {"systemprompt.md": "be brief\n",
            "skills/doc-review/SKILL.md": "---\ndescription: review docs\n---\nbody\n"}
    assert harness_tree.autotrigger(surface, tree) == ["doc-review"]
    assert None not in tree
    assert "- Skill `doc-review`: review docs." in tree["systemprompt.md"]


def test_base_draft_inherits_parent_tools(tmp_path, be):
    _, client = be
    adapter = AchlFixtureAdapter(client, STUDY, tmp_path)
    assert adapter.draft(adapter.base_harness())["manifest"] == {}


def test_cached_baseline_still_records_rollout_parent(tmp_path, be):
    _, client = be
    AchlFixtureAdapter(client, STUDY, tmp_path).execute("d1", None, "run-1")
    resumed = AchlFixtureAdapter(client, STUDY, tmp_path)
    resumed.execute("d1", None, "run-1")
    assert resumed.rollout_parent == STUDY["parentRelease"]["digest"]


def test_malformed_base64_is_proposer_error(tmp_path):
    fake, proposer, ctx = _proposer_with_tree(tmp_path)
    proposer.be.editor_session = lambda *a, **k: {"treeTarB64": "!!notbase64!!", "text": ""}
    try:
        with pytest.raises(ProposerError):
            proposer.call("edit", ctx, "inv1.a1")
    finally:
        fake.stop()


def test_holdout_reply_without_task_content_is_handled(tmp_path, be):
    fake, client = be
    adapter = AchlFixtureAdapter(client, STUDY, tmp_path)
    run_dir = adapter.execute("h1", None, "hold-base")
    assert adapter.outcome(run_dir) == {"status": "ok", "failedChecks": []}
    assert adapter.deliverable_files(run_dir) == {} and adapter.trajectory(run_dir, obs_trunc=100) == ""
    assert adapter.package_digest(run_dir) == STUDY["parentRelease"]["digest"]


def test_lesson_travels_with_the_package_that_is_rolled_out(tmp_path, be):
    fake, client = be
    adapter = AchlFixtureAdapter(client, STUDY, tmp_path)
    tree = tmp_path / "tree"
    tree.mkdir()
    (tree / "systemprompt.md").write_text("p\n", encoding="utf-8")
    adapter.lesson = {"cue": "c", "lesson": "l", "evidence": "e", "confidence": "high"}
    run_dir = adapter.execute("h1", tree, "hold-cand")
    assert fake.rollout_bodies[-1]["packageDraft"]["lesson"] == adapter.lesson
    assert adapter.package_digest(run_dir) == "sha256:cand-lesson"
    adapter.lesson = None
    adapter.execute("h2", tree, "hold-plain")
    assert "lesson" not in fake.rollout_bodies[-1]["packageDraft"]
