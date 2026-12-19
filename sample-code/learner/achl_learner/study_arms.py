"""Cheap study arms, in the order the worker runs them (stdlib only).

`run(input)` is the contract-study decision logic (pure: it spends nothing and calls no model). The live per-arm
drafting hook the worker looks up is `run_arm`; it arrives with Task 18 and is absent until then.
"""

ARM_ORDER = ("visible_vs_deferred", "single_workflow", "repair_arm", "recursive_k1")
# Relative cost of each arm; the order above must never put a dearer arm first.
_COST = {"visible_vs_deferred": 1, "single_workflow": 2, "repair_arm": 3, "recursive_k1": 4}
# ponytail: run_arm (Task 18) must consume MAX_EDIT_RETRIES and K2_CHARGES, or the worker can drift from this contract logic.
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
