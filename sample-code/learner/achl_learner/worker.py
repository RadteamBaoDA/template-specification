"""Learner worker: poll triggers, study one cell per cycle on unmodified Harness², submit results."""
import contextlib
import shutil
import json
import os
import sys
import time
import zlib
from pathlib import Path
from urllib.error import URLError

from harness2.core.library import has_experience
from harness2.core.schedule import Namespace, run_domain

from . import preflight, study_arms
from .adapter import AchlFixtureAdapter, slug
from .beclient import BeClient, BeError
from .proposer import BeProposer
from .qualify import decide_evidence, new_evaluation_id

POLL_SECONDS = 30
POLICY = {"version": "achl-local-1", "domainRegisteredPreExec": True,
          "allowedFallbackReasons": []}


def run_cycle(be, root):
    """Study the first trigger the BE admits. Returns the study outcome, "skipped" when every trigger was refused, or
    None if nothing is pending. A refused trigger (402/409) never blocks the ones behind it."""
    triggers = be.triggers()
    if not triggers:
        return None
    outcome = "skipped"
    for trigger in triggers:
        outcome = run_study(be, trigger, Path(root))
        if outcome != "skipped":
            break
    return outcome


def run_study(be, trigger, root):
    try:
        study = be.create_study(trigger["studyKey"])
    except BeError as exc:
        if exc.status in (402, 409):
            return "skipped"
        raise
    try:
        outcome = _work(be, trigger, study, root)
        # Fixture deliverables and trajectories are dead weight once the study is closed: no unbounded volume growth.
        shutil.rmtree(Path(root) / "studies" / slug(study["studyId"]), ignore_errors=True)
        return outcome
    except BeError as exc:
        if exc.status == 402:  # budget or unknown charge: the study is over, not broken
            be.patch_study(study["studyId"], "done")
            return "budget"
        if exc.status not in (429, 503):  # busy slot or full queue: transient, like a network error below
            be.patch_study(study["studyId"], "failed")
        raise
    except (URLError, TimeoutError, ConnectionError):
        # Network trouble only: the lease lapses and the next cycle re-leases this study (cached runs are reused).
        # Local OSErrors (EROFS, ENOSPC, EACCES) fall through to `failed`.
        raise
    except Exception:
        be.patch_study(study["studyId"], "failed")
        raise


def _lesson(experience):
    """BE lesson shape: cue, lesson and evidence are required, confidence only when set; extra keys never travel."""
    if not isinstance(experience, dict):
        return None
    out = {k: experience[k] for k in ("cue", "lesson", "evidence", "confidence") if experience.get(k)}
    return out if all(k in out for k in ("cue", "lesson", "evidence")) else None


def _adopted(adapter, mode, last_task):
    """Tree and lesson adopted on the last task of a domain run, or (None, None) for no candidate."""
    summary = Namespace(adapter.spec.name, adapter.substrate.name, mode, 1).task_dir(
        adapter.spec.runs_root, last_task) / "summary.json"
    if not summary.is_file():
        return None, None
    sel = json.loads(summary.read_text(encoding="utf-8"))["selections"].get(mode, {})
    if not sel.get("ok") or sel.get("chosen_tree_is_base") or not sel.get("chosen_label"):
        return None, None
    tree_dir = summary.parent / "harnesses" / sel["chosen_label"]
    if not tree_dir.is_dir():
        return None, None
    experience = sel.get("experience")
    return tree_dir, (_lesson(experience) if has_experience(experience) else None)


def _domain(adapter, prop, root, study, trigger, mode):
    # AR-1: run_domain prints exception text, skill names and notes; discard its output.
    with open(os.devnull, "w") as sink, contextlib.redirect_stdout(sink), \
            contextlib.redirect_stderr(sink):
        return run_domain(
            study["family"],
            study["devFixtureIds"],
            1,
            adapter=adapter,
            prop=prop,
            runs_root=adapter.spec.runs_root,
            library_root=Path(root) / "library" / slug(trigger["cellRef"]),
            modes=(mode,),
            selector_prop=prop,
        )


def _gates(study, rollout_parent, reproduced, diff, valid):
    """Evidence inputs derived from what the study actually did (not literals)."""
    return {
        "parentDigest": rollout_parent,
        # the lease reply's digest; the BE rechecks it against the live parent on submit
        "liveParentDigest": study["parentRelease"]["digest"],
        # a baseline rollout reproduced the failure code = the negative control exists
        "negativeControlsPresent": bool(reproduced),
        "L0": "FAIL" if any(d["kind"] in ("code", "unknown") for d in diff) else "PASS",
        "L2": "PASS" if valid else "FAIL",
    }


def _bootstrap(adapter, study, per_task):
    tasks = [{"domain": study["family"], "groupId": adapter.group_of(fid),
              "baselineSeeds": [1.0 if b else 0.0], "candidateSeeds": [1.0 if c else 0.0]}
             for fid, b, c in per_task]
    return {"tasks": tasks, "registeredDomains": [study["family"]], "minBenefit": 0.0,
            "comparisonsM": 1, "replicates": 10000,
            "seed": zlib.crc32(study["studyId"].encode("utf-8")),
            "scoreMin": 0, "scoreMax": 1}


def _work(be, trigger, study, root):
    study_id = study["studyId"]
    adapter = AchlFixtureAdapter(be, study, Path(root) / "studies" / slug(study_id))
    prop = BeProposer(adapter.spec.channels["proposer"], be=be, study_id=study_id)
    dev = study["devFixtureIds"]
    code = trigger["code"]

    # 4. Reproduce the trigger code on baseline rollouts of the dev fixtures.
    baseline = [adapter.execute(fid, None, f"{study_id}/reproduce/{fid}") for fid in dev]
    # Same rule as the BE (PATCH reproduced): only a fixture tagged with the study code is evidence.
    index = adapter._index()
    reproduced = [fid for fid, rd in zip(dev, baseline)
                  if code in index[fid].get("codes", [])
                  and code in (adapter.outcome(rd) or {}).get("failedChecks", [])]
    if not reproduced:
        be.patch_study(study_id, "unreproduced")
        return "unreproduced"
    be.patch_study(study_id, "reproduced")

    # 5. Cheap arms, in study_arms.ARM_ORDER (study_arms.run is the contract study decision logic, a different contract).
    # Contract: study_arms.run_arm(request) -> {"resolved": bool, "tree": Path, "lesson": ...} | None.
    candidate, lesson = None, None
    for arm in study_arms.ARM_ORDER:
        res = study_arms.run_arm({"arm": arm, "studyId": study_id, "devFixtureIds": dev,
                                  "code": code, "adapter": adapter}) or {}
        if res.get("resolved") and res.get("tree"):
            candidate, lesson = Path(res["tree"]), _lesson(res.get("lesson"))
            break

    # 6. Full recursion on the dev fixtures, while the study budget covers it.
    def spent():
        return adapter.spent_usd + sum(r.cost_usd for r in prop._calls)

    def remaining():
        return float(study["budgetUsd"]) - spent()

    if candidate is None and remaining() > 0:
        before = spent()
        _domain(adapter, prop, root, study, trigger, "agg")
        candidate, lesson = _adopted(adapter, "agg", dev[-1])
        agg_cost = spent() - before
        if candidate is None and agg_cost > 0 and remaining() >= 2 * agg_cost:
            _domain(adapter, prop, root, study, trigger, "seq")
            candidate, lesson = _adopted(adapter, "seq", dev[-1])

    # 7. An abstention or a tree with code or unknown components means no candidate.
    if candidate is not None:
        if any(d["kind"] in ("code", "unknown") for d in adapter.draft(candidate)["diff"]):
            candidate = None
    if candidate is None:
        be.patch_study(study_id, "done")
        return "no-candidate"

    # 8. Holdout rollouts for baseline and candidate (never the fixtures that produced it).
    per_task = []
    package_digest = ""
    adapter.lesson = lesson or adapter.lesson  # the package that runs on holdout is the one that is submitted, lesson included
    lesson = adapter.lesson
    for fid in study["holdoutFixtureIds"]:
        b = adapter.outcome(adapter.execute(fid, None, f"{study_id}/holdout-base/{fid}"))
        cand_run = adapter.execute(fid, candidate, f"{study_id}/holdout-cand/{fid}")
        package_digest = adapter.package_digest(cand_run) or package_digest
        c = adapter.outcome(cand_run)
        per_task.append((fid, (b or {}).get("status") == "ok", (c or {}).get("status") == "ok"))

    # 9. Evidence decision with the official suites registered as UNSUPPORTED_DOMAIN.
    regression = any(b and not c for _, b, c in per_task)
    bootstrap = _bootstrap(adapter, study, per_task)
    draft = adapter.draft(candidate)
    try:
        adapter.validate_paths({d["path"]: (candidate / d["path"]).read_text(
            encoding="utf-8", errors="replace") for d in draft["diff"]})
        valid = True
    except ValueError:
        valid = False
    gates = _gates(study, adapter.rollout_parent, reproduced, draft["diff"], valid)
    parent = gates["parentDigest"]
    internal = {"L0": gates["L0"], "L1": "FAIL" if regression else "PASS", "L2": gates["L2"],
                "L2Bootstrap": bootstrap}
    evidence = decide_evidence({
        "policy": POLICY,
        "devGroups": [adapter.group_of(f) for f in dev],
        "holdoutGroups": [adapter.group_of(f) for f, _, _ in per_task],
        "externalHistory": [{"status": "UNSUPPORTED_DOMAIN"}],
        "activeCanary": False,
        "parentDigest": parent,
        "liveParentDigest": gates["liveParentDigest"],
        "negativeControlsPresent": gates["negativeControlsPresent"],
        "internal": internal,
    })

    # 10. Submit the evaluation and the candidate; the BE classifies risk and applies the decision.
    evaluation_id = new_evaluation_id()
    be.evaluation({
        "studyId": study_id,
        "evaluationId": evaluation_id,
        "packageDigest": package_digest,
        "parentDigest": parent,
        "scoreStatus": "UNSUPPORTED_DOMAIN",
        "verdicts": [{"fixtureId": f, "baseline": b, "candidate": c} for f, b, c in per_task],
        "costs": {"usd": spent()},
    })
    try:
        result = be.candidate({
            "studyId": study_id,
            "items": draft["items"],
            "manifest": draft["manifest"],
            "diff": draft["diff"],
            "lesson": lesson,
            "evaluationId": evaluation_id,
            "evidence": evidence,
            "suiteResults": {"L0": internal["L0"], "L1": internal["L1"], "L2": internal["L2"],
                             "L3": "UNSUPPORTED_DOMAIN"},
        })
    except BeError as exc:
        # This exact package is already a held release; the BE never resurrects it (held -> candidate is refused).
        # The study is finished, not broken: only a changed package makes a new release.
        if exc.status == 409 and "release_held" in exc.body:
            be.patch_study(study_id, "done")
            return "held"
        raise

    # 11. Done.
    be.patch_study(study_id, "done")
    return result.get("status", "submitted")


def be_from_env(env):
    """BE client from the compose names (AGENT_LEARNER_URL/TOKEN); the older ACHL_BE_URL/ACHL_LEARNER_TOKEN still work."""
    url = env.get("AGENT_LEARNER_URL") or env.get("ACHL_BE_URL")
    token = env.get("AGENT_LEARNER_TOKEN") or env.get("ACHL_LEARNER_TOKEN")
    if not url or not token:
        raise SystemExit("AGENT_LEARNER_URL and AGENT_LEARNER_TOKEN must be set")
    return BeClient(url, token)


def main(argv=None):
    preflight.check()
    root = Path(os.environ.get("ACHL_LEARNER_ROOT", "/data"))
    be = be_from_env(os.environ)
    while True:
        try:
            print(f"cycle: {run_cycle(be, root)}", flush=True)
        except Exception as exc:  # log the type only: messages may carry BE detail
            print(f"cycle error: {type(exc).__name__}", file=sys.stderr, flush=True)
        time.sleep(POLL_SECONDS)


if __name__ == "__main__":
    raise SystemExit(main())
