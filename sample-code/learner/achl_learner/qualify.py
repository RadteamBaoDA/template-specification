"""D-5 evidence decision and paired cluster bootstrap (stdlib only).

Mirrors evaluatePairedBootstrap / the evidence precedence in
rust-lightweight-agent/benchmarks/achl. Risk class is NOT computed here; the BE
combines `policyValid`/`decision` with the risk gate later.
"""
import math
import re
import uuid

_MASK = 0xFFFFFFFF


def _imul(x, y):
    # 32-bit wraparound of Math.imul; only the low 32 bits of the product matter.
    return (x * y) & _MASK


def mulberry32(seed):
    a = seed & _MASK

    def nxt():
        nonlocal a
        a = (a + 0x6D2B79F5) & _MASK
        t = _imul(a ^ (a >> 15), 1 | a)
        t = (t + _imul(t ^ (t >> 7), 61 | t)) & _MASK ^ t
        return ((t ^ (t >> 14)) & _MASK) / 4294967296

    return nxt


def _seq_sum(values):
    # Explicit left-to-right loop: Python's built-in sum() uses compensated
    # summation for floats, which would drift from the JS reference bit-wise.
    total = 0.0
    for v in values:
        total += v
    return total


def _strict_seed_mean(vals):
    """None if the list is empty or any entry is null/non-finite; 0.0 is a valid score."""
    if not isinstance(vals, list) or len(vals) == 0:
        return None
    for v in vals:
        if isinstance(v, bool) or not isinstance(v, (int, float)) or not math.isfinite(v):
            return None
    return _seq_sum(vals) / len(vals)


def _is_finite_number(v):
    return isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v)


def paired_bootstrap(p):
    """Stratified paired cluster bootstrap over (domain, groupId) groups."""
    tasks = p.get("tasks")
    if not isinstance(tasks, list) or len(tasks) == 0:
        return {"ok": False, "reason": "EMPTY_TASKS"}

    min_benefit = p.get("minBenefit")
    comparisons_m = p.get("comparisonsM", 1)
    replicates = p.get("replicates", 10000)
    seed = p.get("seed")
    score_min = p.get("scoreMin", 0)
    score_max = p.get("scoreMax", 1)
    if (
        not _is_finite_number(min_benefit)
        or not isinstance(comparisons_m, int) or isinstance(comparisons_m, bool)
        or comparisons_m < 1
        or not isinstance(replicates, int) or isinstance(replicates, bool)
        or replicates < 10000
        or not isinstance(seed, int) or isinstance(seed, bool)
        or not _is_finite_number(score_min)
        or not _is_finite_number(score_max)
        or score_min > score_max
    ):
        return {"ok": False, "reason": "INVALID_PARAMETERS"}

    if not all(isinstance(t, dict) and _hashable(t.get("domain")) and _hashable(t.get("groupId"))
               for t in tasks) or not _hashable_list(p.get("registeredDomains")):
        return {"ok": False, "reason": "INVALID_PARAMETERS"}

    assigned = len(tasks)
    base_graded = 0
    cand_graded = 0
    sens_sum = 0.0
    by_domain = {}  # domain -> {groupId -> [deltas]}; insertion order matters for the draw
    for t in tasks:
        b_mean = _strict_seed_mean(t.get("baselineSeeds"))
        c_mean = _strict_seed_mean(t.get("candidateSeeds"))
        if b_mean is not None:
            base_graded += 1
        if c_mean is not None:
            cand_graded += 1
        c_val = score_min if c_mean is None else c_mean
        b_val = score_max if b_mean is None else b_mean
        sens_sum += c_val - b_val
        if b_mean is not None and c_mean is not None:
            by_domain.setdefault(t.get("domain"), {}).setdefault(t.get("groupId"), []).append(
                c_mean - b_mean
            )

    base_cov = base_graded / assigned
    cand_cov = cand_graded / assigned
    sensitivity = sens_sum / assigned
    registered = p.get("registeredDomains")
    domains = registered if isinstance(registered, list) and registered else list(
        dict.fromkeys(t.get("domain") for t in tasks)
    )

    domain_groups = []
    for d in domains:
        groups = by_domain.get(d)
        if groups is None or len(groups) < 2:
            return {
                "ok": False,
                "reason": "INSUFFICIENT_GROUPS",
                "baseCoverage": base_cov,
                "candCoverage": cand_cov,
                "conservativeSensitivity": sensitivity,
            }
        domain_groups.append(
            [{"sum": _seq_sum(deltas), "count": len(deltas)} for deltas in groups.values()]
        )

    rng = mulberry32(seed)
    boot = []
    for _ in range(replicates):
        total_sum = 0.0
        total_n = 0
        for gs in domain_groups:
            ng = len(gs)
            for _ in range(ng):
                pick = gs[int(rng() * ng)]
                total_sum += pick["sum"]
                total_n += pick["count"]
        boot.append(total_sum / total_n)
    boot.sort()

    alpha = 0.05 / comparisons_m
    ci_lower = boot[math.floor((alpha / 2) * replicates)]
    ci_upper = boot[min(replicates - 1, math.floor((1 - alpha / 2) * replicates))]
    ok = ci_lower > min_benefit and cand_cov >= base_cov and sensitivity > 0
    return {
        "ok": ok,
        "ciLower": ci_lower,
        "ciUpper": ci_upper,
        "candCoverage": cand_cov,
        "baseCoverage": base_cov,
        "conservativeSensitivity": sensitivity,
        "reason": "OK" if ok else "BOOTSTRAP_NOT_PASSING",
    }


def _hold(codes, **extra):
    return {"decision": "hold", "policyValid": True, "evidenceSource": "none",
            "reasonCodes": codes, **extra}


def _hashable(v):
    try:
        hash(v)
    except TypeError:
        return False
    return True


def _hashable_list(v):
    """Missing/falsy, or a list whose items can be set members (what `set(v or [])` needs)."""
    if not v:
        return True
    return isinstance(v, list) and all(_hashable(x) for x in v)


def _shape_ok(inp):
    """Containers and counters must have the shape decide_evidence reads; anything else is refused, never a crash."""
    if not isinstance(inp, dict):
        return False
    policy = inp.get("policy") or {}
    history = inp.get("externalHistory") or []
    internal = inp.get("internal") or {}
    if not isinstance(policy, dict) or not isinstance(internal, dict) or not isinstance(history, list):
        return False
    if not all(isinstance(e, dict) for e in history):
        return False
    if not (_hashable_list(inp.get("devGroups")) and _hashable_list(inp.get("holdoutGroups"))
            and _hashable_list(policy.get("allowedFallbackReasons"))):
        return False
    if internal.get("L2Bootstrap") is not None and not isinstance(internal["L2Bootstrap"], dict):
        return False
    if policy.get("retryLimit") is not None and not _is_finite_number(policy.get("retryLimit")):
        return False
    return all(e.get("retryCount") is None or _is_finite_number(e.get("retryCount")) for e in history)


def decide_evidence(inp):
    """D-5 evidence decision. Never sees the risk class; no `review` / R3 outcomes."""
    if not _shape_ok(inp):
        return {**_hold(["INVALID_INPUT"]), "policyValid": False}
    policy = inp.get("policy") or {}
    if policy.get("missing") or policy.get("conflicting") or not policy.get("version"):
        return {"decision": "hold", "policyValid": False, "evidenceSource": "none",
                "reasonCodes": ["POLICY_MISSING_OR_CONFLICTING"]}
    valid = {"policyValid": True}

    dev = set(inp.get("devGroups") or [])
    if any(g in dev for g in (inp.get("holdoutGroups") or [])):
        return {"decision": "reject", **valid, "evidenceSource": "none",
                "reasonCodes": ["GROUP_LEAKAGE_DETECTED"]}

    history = inp.get("externalHistory") or []
    canary = bool(inp.get("activeCanary"))
    if any(e.get("status") == "FAIL" for e in history):
        return {"decision": "reject", **valid, "evidenceSource": "none",
                "preservedOriginalVerdict": "FAIL",
                "suspendActiveCanary": canary, "fallbackToPreviousRelease": canary,
                "reasonCodes": ["POST_CANARY_OFFICIAL_FAILURE" if canary
                                else "OFFICIAL_FAILURE_PERMANENT"]}

    parent, live = inp.get("parentDigest"), inp.get("liveParentDigest")
    if not parent or not live or parent != live:
        return _hold(["STALE_PARENT_RELEASE"], **valid)
    if inp.get("negativeControlsPresent") is not True:
        return _hold(["MISSING_NEGATIVE_CONTROLS"], **valid)

    internal = inp.get("internal") or {}
    if any(internal.get(k) == "FAIL" for k in ("L0", "L1", "L2")):
        return {"decision": "reject", **valid, "evidenceSource": "none",
                "reasonCodes": ["INTERNAL_SUITE_FAILED"]}
    if any(internal.get(k) is None for k in ("L0", "L1", "L2")):
        return _hold(["INTERNAL_SUITE_MISSING"], **valid)
    if internal.get("L2Bootstrap") is not None and not paired_bootstrap(internal["L2Bootstrap"])["ok"]:
        return _hold(["L2_BOOTSTRAP_HOLD"], **valid)

    if not history:
        return _hold(["MISSING_EXTERNAL_STATE"], **valid)
    latest = history[-1]
    status = latest.get("status")
    allowed = set(policy.get("allowedFallbackReasons") or [])
    if status == "PASS":
        source = "official_and_internal"
    elif status == "BLOCKED_LICENSE":
        if policy.get("legallyMandatoryExternal"):
            return _hold(["LICENSE_MANDATORY_HOLD"], **valid, fetchedRestrictedAssets=False)
        if "BLOCKED_LICENSE" not in allowed:
            return _hold(["LICENSE_EXCEPTION_NOT_REGISTERED"], **valid)
        source = "internal_only"
    elif status == "INFRA_ERROR":
        if latest.get("isAgentCrash"):
            return _hold(["AGENT_CRASH_NOT_OUTAGE"], **valid)
        if int(latest.get("retryCount") or 0) < int(policy.get("retryLimit") or 0):
            return _hold(["INFRA_RETRY_PENDING"], **valid, retryScheduled=True)
        if latest.get("verifiedOutage") and "BLOCKED_INFRA" in allowed:
            source = "internal_only"
        else:
            return _hold(["UNVERIFIED_OUTAGE_HOLD"], **valid)
    elif status == "UNSUPPORTED_DOMAIN":
        if not policy.get("domainRegisteredPreExec"):
            return _hold(["DOMAIN_NOT_REGISTERED_PRE_EXEC"], **valid)
        source = "internal_only"
    elif not status:
        return _hold(["MISSING_EXTERNAL_STATE"], **valid)
    else:
        # AR-1: only fixed enums leave the module; free text collapses to UNKNOWN.
        ok = isinstance(status, str) and re.fullmatch(r"[A-Z_]{1,32}", status)
        return _hold([f"EXTERNAL_{status}" if ok else "EXTERNAL_UNKNOWN"], **valid)

    return {"decision": "eligible", **valid, "evidenceSource": source,
            "reasonCodes": ["QUALIFIED_OFFICIAL_AND_INTERNAL" if source == "official_and_internal"
                            else "SCOPED_INTERNAL_ONLY_ELIGIBLE"]}


def new_evaluation_id():
    return "eval-" + uuid.uuid4().hex
