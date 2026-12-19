"""Cheap study arms, in the order the worker runs them (stdlib only).

`run(input)` is the contract-study decision logic (pure: it spends nothing and calls no model). `run_arm(request)` is
the live per-arm hook the worker looks up: it edits the parent tree with approved refs only (no model call, no K2
charge), runs the edit on the reproduced dev fixtures through the BE, and reports whether they now pass.
"""
import re
import shutil
from pathlib import Path

ARM_ORDER = ("visible_vs_deferred", "single_workflow", "repair_arm", "recursive_k1")
# Relative cost of each arm; the order above must never put a dearer arm first.
_COST = {"visible_vs_deferred": 1, "single_workflow": 2, "repair_arm": 3, "recursive_k1": 4}
MAX_EDIT_RETRIES = 1
K2_CHARGES = ("editor", "judge", "teacher")


def _blind_sum_passes(cx):
    """A blind-sum candidate passes only if it claims no derived sheet, misses no source sheet, and its total
    equals the sum of the non-derived amounts."""
    sheets = cx.get("sheets") or []
    claimed = set(cx.get("candidateClaimedSheets") or [])
    sources = [s for s in sheets if not s.get("derived")]
    derived_names = {s["name"] for s in sheets if s.get("derived")}
    if claimed & derived_names:
        return False
    if any(s["name"] not in claimed for s in sources):
        return False
    return cx.get("candidateReportedTotal") == sum(s["amount"] for s in sources)


def _edit_attempts(attempts):
    """At most MAX_EDIT_RETRIES retries: returns (completed, retries_used)."""
    for n, a in enumerate(attempts[: MAX_EDIT_RETRIES + 1]):
        if a.get("valid"):
            return True, n
    return False, min(len(attempts), MAX_EDIT_RETRIES + 1) - 1


def run(inp):
    out = {"armOrder": list(ARM_ORDER), "paidWorkPerformed": False, "reasonCodes": []}
    repro = inp.get("reproduction")
    if repro and repro.get("attempted") and not repro.get("reproduced"):
        out["stop"] = "BASELINE_DID_NOT_REPRODUCE"
        out["disposition"] = "unreproduced_deferred"
        out["reasonCodes"] = ["BASELINE_DID_NOT_REPRODUCE"]
        return out
    cx = inp.get("workbookCounterexample")
    if cx is not None:
        out["cheapestArmFirst"] = [_COST[a] for a in ARM_ORDER] == sorted(_COST.values())
        out["blindSumPassedCounterexample"] = _blind_sum_passes(cx)
        out["reasonCodes"].append("DERIVED_COUNTEREXAMPLE_CHECKED")
    attempts = inp.get("editAttempts")
    if attempts is not None:
        budget = inp.get("budget") or {}
        out["maxEditRetries"] = MAX_EDIT_RETRIES
        out["chargesIncluded"] = sorted(K2_CHARGES)
        done, retries = _edit_attempts(attempts)
        out["editRetries"] = retries
        # budgetUsd is the BE's remaining budget (budget.remaining, as production passes it); at 0 the BE refuses paid work.
        within = budget.get("budgetUsd", 0) > 0
        if not done:
            out["disposition"] = "edit_invalid_after_retry"
            out["reasonCodes"].append("EDIT_INVALID_AFTER_RETRY")
        elif not within:
            out["disposition"] = "budget_exhausted"
            out["reasonCodes"].append("K2_BUDGET_EXHAUSTED")
        else:
            out["disposition"] = "budgeted_k2_completed"
            out["paidWorkPerformed"] = True
            out["reasonCodes"].append("K2_COMPLETED")
    return out


def _name(item_id):
    return re.split(r"@", item_id, maxsplit=1)[0]


def charges_for(arm):
    """Charge kinds an arm bills beyond solver rollouts. Only the K2 arms (model-drafted edits) bill any."""
    return K2_CHARGES if arm in _K2_ARMS else ()


_K2_ARMS = ("repair_arm", "recursive_k1")


def _reproduced(adapter, study_id, dev, code):
    """(fixture id, baseline run dir) for each dev fixture whose baseline rollout failed with the trigger code."""
    out = []
    for fid in dev:
        run_dir = adapter.execute(fid, None, f"{study_id}/reproduce/{fid}")  # cached by the worker's reproduction step
        if code in (adapter.outcome(run_dir) or {}).get("failedChecks", []):
            out.append((fid, run_dir))
    return out


def _fresh_tree(adapter, arm, attempt):
    dest = adapter.root / "arms" / f"{arm}-{attempt}"
    shutil.rmtree(dest, ignore_errors=True)
    shutil.copytree(adapter.base_harness(), dest)
    return dest


def _single_workflow(adapter, attempt, reproduced):
    """Replace the parent's skill with the family's other approved skill (attempt n takes the n-th alternate)."""
    alternates = [a for a in adapter.study.get("alternateItems", []) if a.get("kind") == "skill"]
    parent_skills = [i for i in adapter.study["parentRelease"]["items"] if i.get("kind") == "skill"]
    if attempt >= len(alternates) or not parent_skills:
        return None
    tree = _fresh_tree(adapter, "single_workflow", attempt)
    for item in parent_skills:
        shutil.rmtree(tree / "skills" / _name(item["id"]), ignore_errors=True)
    alt = alternates[attempt]
    target = tree / "skills" / _name(alt["id"]) / "SKILL.md"
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(alt["text"], encoding="utf-8")
    return tree


def _visible_vs_deferred(adapter, attempt, reproduced):
    """Keep active only the tools the failing baseline trajectories used. Attempt 0 defers every unused tool; a retry
    defers half of them (milder)."""
    tools = adapter.study["parentRelease"].get("tools") or {}
    active, deferred = list(tools.get("active", [])), list(tools.get("deferred", []))
    seen = "\n".join((Path(d) / "trajectory.md").read_text(encoding="utf-8") for _, d in reproduced)
    called = set(re.findall(r"^\[ACTION\] (\S+)", seen, re.M))  # the BE trajectory format: exact tool names, never substrings
    used = [t for t in active if t in called]
    unused = [t for t in active if t not in used]
    cut = unused if attempt == 0 else unused[: len(unused) // 2]
    if not used or not cut:
        return None
    tree = _fresh_tree(adapter, "visible_vs_deferred", attempt)
    guidance = tree / "tool_descriptions" / "tool_guidance.md"
    guidance.parent.mkdir(parents=True, exist_ok=True)
    guidance.write_text(f"active: {', '.join(t for t in active if t not in cut)}\n"
                        f"deferred: {', '.join(deferred + cut)}\n", encoding="utf-8")
    return tree


_BUILDERS = {"single_workflow": _single_workflow, "visible_vs_deferred": _visible_vs_deferred}


def run_arm(request):
    """{"resolved", "tree", "lesson"} for a cheap arm, or None (K2 arm, nothing to edit, or no budget)."""
    arm, adapter = request["arm"], request["adapter"]
    if charges_for(arm) or arm not in _BUILDERS:
        return None
    study = adapter.study
    if float(study["budgetUsd"]) - adapter.spent_usd <= 0:
        return None
    reproduced = _reproduced(adapter, request["studyId"], request["devFixtureIds"], request["code"])
    if not reproduced:
        return None
    result = None
    for attempt in range(MAX_EDIT_RETRIES + 1):
        tree = _BUILDERS[arm](adapter, attempt, reproduced)
        if tree is None:
            break
        try:
            adapter.validate_tree({str(p.relative_to(tree).as_posix()): p.read_text(encoding="utf-8", errors="replace")
                                   for p in sorted(tree.rglob("*")) if p.is_file()})
        except ValueError:
            continue
        cured = all((adapter.outcome(adapter.execute(fid, tree, f"{request['studyId']}/arm/{arm}/{attempt}/{fid}")) or {})
                    .get("status") == "ok" for fid, _ in reproduced)
        result = {"resolved": cured, "tree": tree, "lesson": None}
        if cured:
            return result
        if float(study["budgetUsd"]) - adapter.spent_usd <= 0:
            break
    return {"resolved": False} if result is None else {**result, "resolved": False}
