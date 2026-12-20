"""Harness² integration (container): unmodified demo, run_task through the fake BE, worker cycles."""
import json
import pathlib
import subprocess
import sys


LEARNER = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(LEARNER))
sys.path.insert(0, str(LEARNER / "tests"))

from achl_learner import worker  # noqa: E402
from achl_learner.adapter import AchlFixtureAdapter  # noqa: E402
from achl_learner.beclient import BeClient  # noqa: E402
from achl_learner.proposer import BeProposer  # noqa: E402
from fake_be import FakeBE  # noqa: E402
from fixtures_study import FIXTURES, STUDY, TOKEN  # noqa: E402

from harness2.core.schedule import run_task  # noqa: E402


def test_h2_demo_unmodified(tmp_path):
    out = tmp_path / "demo"
    proc = subprocess.run(["harness2-demo", "--output", str(out), "--k", "2"],
                          capture_output=True, text=True, timeout=600)
    assert proc.returncode == 0, proc.stderr[-2000:]
    result = json.loads((out / "demo.json").read_text(encoding="utf-8"))
    assert result["n_tasks"] == 2
    assert result["execution_count"] == 28


def test_run_task_k1_agg_and_seq_through_fake_be(tmp_path):
    fake = FakeBE(token=TOKEN, study=STUDY, fixtures=FIXTURES)
    client = BeClient(fake.start(), TOKEN)
    try:
        adapter = AchlFixtureAdapter(client, STUDY, tmp_path)
        prop = BeProposer(adapter.spec.channels["proposer"], be=client, study_id="study-1")
        res = run_task("d1", 1, adapter=adapter, prop=prop, runs_root=adapter.spec.runs_root,
                       modes=("agg", "seq"), selector_prop=prop)
        assert res.status == "ok", res.errors
    finally:
        fake.stop()


def test_worker_unreproduced_patches_and_skips(tmp_path):
    fake = FakeBE(token=TOKEN, study=STUDY, fixtures=FIXTURES,
                  triggers=[{"studyKey": "k1", "cellRef": "cell/1", "code": "BAD_BOUNDARY",
                             "fixtureIds": ["d1"]}])
    client = BeClient(fake.start(), TOKEN)
    try:
        assert worker.run_cycle(client, tmp_path) == "unreproduced"
        assert fake.patches == ["unreproduced"]
    finally:
        fake.stop()


def test_worker_reproduced_submits_candidate_and_evaluation(tmp_path):
    fake = FakeBE(token=TOKEN, study=STUDY, fixtures=FIXTURES,
                  fail_codes={"d1": "BAD_BOUNDARY"},
                  triggers=[{"studyKey": "k1", "cellRef": "cell/1", "code": "BAD_BOUNDARY",
                             "fixtureIds": ["d1"]}])
    client = BeClient(fake.start(), TOKEN)
    try:
        assert worker.run_cycle(client, tmp_path) == "review"  # the fake's candidate status
        assert fake.patches == ["reproduced", "done"]
        assert len(fake.evaluations) == 1 and len(fake.candidates) == 1
        body = fake.candidates[0]
        assert body["evaluationId"] == fake.evaluations[0]["evaluationId"]
        # Zero-width paired deltas on two holdout groups cannot clear the bootstrap: hold.
        assert body["evidence"]["decision"] == "hold"
        assert "L2_BOOTSTRAP_HOLD" in body["evidence"]["reasonCodes"]
        assert body["suiteResults"]["L3"] == "UNSUPPORTED_DOMAIN"
    finally:
        fake.stop()


def test_worker_untagged_reproduction_is_unreproduced_not_failed(tmp_path):
    untagged = [{k: v for k, v in f.items() if k != "codes"} for f in FIXTURES]
    fake = FakeBE(token=TOKEN, study=STUDY, fixtures=untagged, fail_codes={"d1": "BAD_BOUNDARY"},
                  triggers=[{"studyKey": "k1", "cellRef": "cell/1", "code": "BAD_BOUNDARY",
                             "fixtureIds": ["d1"]}])
    client = BeClient(fake.start(), TOKEN)
    try:
        assert worker.run_cycle(client, tmp_path) == "unreproduced"
        assert fake.patches == ["unreproduced"]
    finally:
        fake.stop()
