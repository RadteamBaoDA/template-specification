# Fix wave Q2 — calculation statements, prompt sizes, refused sentences

Read `fix-wave-q-common.md` (same folder) first. Your files: `fn_phrase.py`, `fn_rules.py`, `rollup.py`, `llm.py`,
`textutil.py`, new modules you add. Not yours: `fn_usecases.py`, `fn_pages.py`, `fn_matrix.py`, `graph.py`,
`parsers.py`, `labels.py`, `brief.py`, `guards.py`. Tests: `tests/backend/understanding/test_und_fixwave_q2.py`.
Report: `fix-wave-q2-report.md` (same folder).

## D — calculation rules say what is calculated

Audit: every calculation rule is an empty line ("No calculation logic…" / "could not be worded") although each
formula is one line: goal progress, `completed_at`, login backoff (`modules/goals/public.py:296-302`;
`modules/tasks/public.py:515-522`). Rule: the statement of a calculation is built by code, no model:
`<Target label> is calculated as <expression>.` — target label = the business label of the target field, else
`<Entity label> <field words>`; the expression is the right-hand side read from the fact's source lines
(multi-line joined, at most 160 characters, cut at a token boundary with `…`), shown as code
(`` `completed / total * 100` ``) with identifiers left as written. A conditional assignment
(`x = a if cond else b`, or assignments to the same target in an `if/else` within the fact's lines) is worded
`<Target label> is <a> when <cond>, otherwise <b>.` with the parts as code. When the source lines cannot be read
or no assignment to the target is found in them: `<Target label> is calculated in code (see Traceability).`
Never the "could not be worded" sentence for a calculation. The model may still be asked to word the expression
in business terms; its sentence is used only when it passes the slot check, where numbers and quoted literals of
the fact's source lines are allowed (same idea as for guards in `_phrase_batch`); otherwise the code-built
sentence stays.

Report: the statements of all calculation rules of the slice before/after.

## E — prompts stay under the small-context budget

Whole-repository run: `rollup.repo` prompt 22,001 tokens, `rule.phrase` 11,937, `rollup.component` 8,903;
target: every prompt <= the run's input budget (`B`, default as configured in `llm.py`; treat 8,000 as the target
when the configured budget is larger).

1. `rule.phrase`: batches are cut by tokens, not by count: add rules to a batch while the prompt stays under
   min(B, 6,000) tokens and at most 20 rules; a single rule whose source lines alone exceed the limit gets its
   excerpt cut to the guard's own lines, then to 20 lines.
2. `rollup.repo`: when the component records do not fit, roll up in levels: split the components (in the
   existing deterministic order) into groups that fit, one call per group producing the same record shape as the
   repo roll-up restricted to that group (step name `rollup.group`), then the repo call over the group records.
   Recursion until it fits. Same output shape as today for the callers; fake model path must keep working.
3. `rollup.component`: when a component's file summaries do not fit, the same grouping inside the component
   (step `rollup.component.part`), then the component call over the parts.

Tests with the fake model: a repo of 60 components with long summaries gives a repo prompt under the budget and
the same record shape; determinism (same input, same groups). Report: on the whole-repository cache (offline,
stub model; the previous workers' scripts can load all 1,434 records — say how long it took) the largest prompt
per step before/after.

## F — a refused sentence gets one more try

139 rules of the whole repository and 3 of the slice end without a worded condition because the slot check
refused the model's clause (examples in the service log of the last run were numbers derived from constants:
"position is outside 0 to 99" for `< 100`). Rule: refused items of a batch go into one repair call (step
`rule.phrase.repair`, at most one per batch) that gives, per item, the refused text and the exact reason
(the number / quoted text / state / role that is not in the rule or its source lines) and asks for the clause
again without it. Still refused: as today. For that, `slot_check` (or a sibling) must return the offending
token; keep the boolean form for existing callers. Count repairs and their success in the run report next to
`templates_used` (`rule_repairs`, `rule_repairs_ok`).

Report: with a fake model that first answers with an out-of-slot number and then a clean clause, the rule ends
worded; counts.
