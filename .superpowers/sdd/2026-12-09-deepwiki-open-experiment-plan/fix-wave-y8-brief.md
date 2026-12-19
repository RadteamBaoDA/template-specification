# Fix wave Y8 — developer wiki (engine v2), from audit accuracy-audit-developer-slice7.md

Source of truth for every item: D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-developer-slice7.md (each W has page:line and source file:line). Source repo (read-only): C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS. Real run to replay: slice7-design_run_report.json (`pre_check_pages`) in the same evidence folder.

Files you may change: api/services/wiki/understanding/{engine_v2,writer,page_checks,validate,brief,context,model,llm}.py and new tests. Do NOT change functional files (fn_*.py, reach.py, catches.py, graph.py, origins.py, guards.py, ui_errors.py, parsers.py) — wave X4 is editing them now. If an item needs data those files compute, read it from what they already return; do not edit them.

Tests: tests/backend/understanding/test_und_fixwave_y8.py. Test-first. Each rule gets one passing case and one case that must NOT fire (the false-removal guard).

## Items

1. Raise claims (audit cause 1; core-auth:197, tasks:144/162, web-tasks:102).
   a. A claim "X raises E" / "throws E" / "fails with E" survives only if E appears in a `raise`/`throw` statement reachable in X (own body or one call hop). E only inside an `except`/`catch` clause does not count. Otherwise remove the clause.
   b. A claim "X does not raise" / "never fails" is removed when X's body contains any `raise`/`throw`.
   c. Guard facts given to the writer carry `exit: return|raise|redirect` from the guard body. For `return` the hint text reads "returns without an error". The writer prompt states that such a guard must not be described as an error.
2. Call-pair, verb families (cause 2; tasks:40, tasks:43, key_flows:202). Extend the Y7 call-pair check.
   a. "X <verb> … through/via/using Y" where Y is a code span and X has no call edge to Y (one hop) → remove the clause.
   b. Verb-to-callee families: "reconciles" needs a callee whose name contains `reconcil`; "validates"/"checks" + an object noun needs a callee whose name contains `valid` or `check` or the noun. If X has no such callee (one hop), remove the clause.
   Keep the Y7 guard: never fire when X is not a code span with a known function.
3. Exclusivity (cause 3; core-auth:34, :135). The phrases "the only place", "only <file/module> (reads|writes|creates|updates|deletes)", "exclusively" + a model/table noun: check the write/read facts of that model. If any fact sits outside the named file, remove the claim.
4. Counts (cause 4; arch:75 says 3 route modules (truly 4), account:58 says 4 endpoints (truly 10)). A number word or digit followed by `endpoints|routes|route modules|handlers|tables|models|pages` is recomputed from the contract table or fact list for that scope. On a mismatch, replace the number with the computed one. If the scope is unclear, remove the number (keep the noun phrase).
5. Conditions on reads and triggers (cause 5; key_flows:103, :111). Read facts carry their enclosing `if` condition the same way write facts do (Y7). The writer hint shows "only when <cond>". The clause "on each request"/"on every request"/"always" with a route handler as subject is removed when that handler's fact has a condition.
6. Single items:
   a. Component symbol lists (core-auth:55): in a sentence that lists code spans and cites one file, keep only the spans that occur in that file's text. Drop the others (if all are dropped, drop the sentence).
   b. Caller-less facade (goals:85, `GoalService`): a class or function with zero callers in the call graph (excluding its own definition and tests) gets the writer hint "no callers found; do not describe as a used path". A sentence calling it a write/read path is removed.
   c. Test-only hint (goals:101, `_get`): registrations and value references (function passed as an argument, put in a dict/list, decorator registration) count as callers. Do not emit "used only by tests" for them.
   d. Dangling pronoun (configuration:75): when a unit is removed and the next sentence starts with It/This/These/They/That and has no noun antecedent in the same sentence, remove that sentence too.
7. Presentation:
   a. Sources lines shifted (arch:77-93) and Sources lines with prose (arch:30): a Sources line holds only citations. Strip prose from it. Each Sources line attaches to the paragraph whose claims it cites — check the alignment step and fix the off-by-one.
   b. Internal labels (arch:75 "table:http_endpoints"): `table:`/`fact:`/`context:` tokens never reach the page. Strip them.
   c. `[context:none]` mapped to files (configuration:77): a cite with no context produces no file list. Drop it.
   d. Meta phrases the patterns miss: "available material", "sources do not show", "snippet does not show", "the provided (code|context|snippets)". Add them to the meta removal (clause level, as in Y3).
   e. An empty paragraph left with an orphan Sources line (core-auth:91-92) → remove both.
   f. `truncated_tails` in the run report stores the list of cut tails (page, text up to 300 chars), not a count.

Out of scope (audit: no sound rule): tasks:153, account:93/97 (invented meaning of a condition), key_flows:194 (self-contradiction), core-auth:197 per-branch effects beyond item 1c.

## Replay
After the code, replay page_checks on slice7 `pre_check_pages`. In the report give, per item: fired n times, and for each fire whether the removed or changed text was W in the audit (true) or C (false). Any false fire on a C element → tighten the rule. Report the before/after count of removals.

Gates: the full suite (`.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider`) is green; the v1 diff (content.py/structure.py/prompts.py) is empty.
