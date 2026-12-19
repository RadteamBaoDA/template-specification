# Analysis brief — round 15 (read-only)

You are an analyst. Read code and evidence; do NOT edit any file except the report. Write the report to
`D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/analysis-round15.md`
and return only a 10-line summary.

Clone: `D:/Project/AIProject/template-specification/deepwiki-open` (experiment package `api/services/wiki/understanding/`).
Evidence: `deepwiki-open/experiment-evidence/umwelt-os/` (run files `slice<N>-functional_*` / `slice<N>-design_*`, caches `_previous-cache-before-*.json`, audits `accuracy-audit-*.md`). Latest functional run slice27 (audit `accuracy-audit-slice-round14.md`); slice26 is the run before. Latest developer run slice17 (audit `accuracy-audit-developer-slice17.md`).
Spec: `specification/code-wiki/2026-12-09-code-wiki-functional-algorithms.en.md` (FA-RUL-23 line ~349, Q-FA-10 ~575, Q-FA-16 ~581, A.4 point 15 ~777).
Rules: never read or quote `deepwiki-open/.env`; never run git commands that change state; do not call the LLM or start runs. Describe the test repository only as "a web application" in the report.

## Questions (answer each with file:line evidence, a root cause, and a concrete fix proposal or "no sound fix" with reason)

1. **Q-FA-16 — BR-GEN-65 condition 8 checks (slice26) vs 4 checks (slice27).** Find BR-GEN-65 in both runs' wiki outputs/caches. Trace the code path that chooses the condition text (FA-RUL-23: source form vs part-by-part form vs recorded condition; look in fn_rules.py / fn_phrase.py / guards.py and related). Determine what differs between the two runs (model output? merge order? dedupe? batch boundaries? a different fact id?) and whether a deterministic code fix makes the 8-check form stable. Propose the fix as exact function + behaviour + a must-pass test.

2. **Q-FA-10 — template goal sentences.** Find where the use case goal comes from (prompt, parsing, fallback to "<Actor> <verb> <object> (Goal)" template). Count template-shaped goals in slice27 vs slice26 vs an older round. Root cause: does the model return the template, or does code fall back (parse failure, validation rejection, truncation, batch size)? If code falls back, propose a fix (e.g. retry, better prompt line, code-built goal from the use case's route/effect facts). If it is model output only, propose the cheapest robust option (code-built goal sentence from facts is preferred over asking the model again) and say what it costs.

3. **NW3 ("AI-proposed plans", goals/tools.py:3-4) and NW4 (UC-ACC-04 step 2, deletion_worker.py:172-184)** from the round 14 audit. For each: where the sentence was produced (which prompt/phrase step), why existing checks did not catch it, and whether a narrow, low-false-positive check is possible. If not, say "model wording, no sound check".

4. **Scope hint (wave Z3 item 5) effect.** It aims to stop the developer overview from naming folders that are not indexed in a partial run (e.g. `apps/web/modules`). From existing evidence only, compare developer runs before Z3 (slice13–16) and after (slice17): count claims about un-indexed folders/modules in overview/rollup pages. Say whether an effect is measurable from these runs, and what the honest statement for the spec is.

5. **Developer slice17 after Z4:** the one new false removal (chained dangling sentence after the :208 removal). Is there a narrow fix? Propose it with a test, or rule it as accepted.

## Report format
Per question: Finding (with evidence), Root cause, Proposal (function, behaviour, test name + assertions), Risk of false positives, Verdict (fix / no sound fix). End with a short ordered fix list for one implementation wave (X12), each item tagged functional/developer.
