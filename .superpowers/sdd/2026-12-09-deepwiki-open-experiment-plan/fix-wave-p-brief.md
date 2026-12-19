# Fix wave P — guard polarity, leaked state list, internal checks, free-assignment wording

Repository: `d:/Project/AIProject/template-specification/deepwiki-open`. Read
`D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/implementer-rules.md`
first (binding). Package: `api/services/wiki/understanding/`. You may edit any file of the package except
`extract.py` and `run.py`. Tests: `tests/backend/understanding/test_und_fixwave_p.py` (new); change an existing
assertion only where this brief changes the behaviour it pins, and list each one in the report. Python 3.11 in the
image: no nested same-type quotes inside f-strings. No new model call kinds. Extraction prompt and
`EXTRACT_PROMPT_VERSION` unchanged.

## Evidence

Fourth audit: `d:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-slice-round4.md`
(pages in `…/umwelt-os/slice7-functional_pages/`, model in `…/umwelt-os/slice7-functional_wiki.json`; source at
`~/.adalflow/repo/RadteamBaoDA_Umwelt-OS`, read only). For every item: reproduce the audit's example offline
first, find the real cause, fix the cause; where my guess is wrong, fix the real one and say so in the report.

## P1 — no invented states

Rule statements end with a state list that is not in the code: BR-TAS-51 "…; states: complete, completed, done",
also BR-TAS-54/59, BR-GOA-24, on 12 pages. Find where the list comes from (a slot list for the slot check, or
synonyms) and never print it. A state name may appear in a statement only if it is a value of the machine's
enumeration or a literal of the guard's source lines.

## P2 — guard direction comes from the source, not from the model

BR-TAS-26 (delete: code rejects when no live task is found, `modules/tasks/public.py:795-802`) and BR-GOA-19
(error fires when the set is NOT a subset, `modules/tasks/public.py:944-945`) are stated inverted. Rule: for a
guard fact, code reads the source lines of the fact: when the guard is `if <cond>:` (also `elif`, TS `if (<cond>)`)
followed by a raise/throw/error return inside its block, the rejecting condition is `<cond>` taken verbatim from
the source (multi-line conditions joined); when it is an assertion form (`assert <cond>`, `require(<cond>)`,
`if not <cond>: raise` is the first case with `not <cond>`), the must-hold condition is `<cond>` and the frame
negates it. The phrasing input gives the model that condition with its direction fixed ("the request is rejected
when this is true") and ±5 source lines; the model only words it. When the source form is not recognised, the
statement uses the neutral frame `Rejected with "<message>" (condition: <condition_text as recorded>)` without a
"when" clause. Report how many guards on the slice fall in each of the three cases.

## P3 — free-assignment sentence

The Task lifecycle says the status "can be set to any of the states above in: Mark task state, …"; the list screen
sends only done/todo. New fixed sentence: `The server accepts any of the states above when the <field> is changed
in: <use case titles>. A screen may offer fewer values.` When a use case's client-side call site passes a literal
or a two-value choice for the field (`status: checked ? 'done' : 'todo'`), add for that use case
`<title> sends: done, todo.` — only when code finds the literals in the call site's argument within 10 lines;
otherwise nothing.

## P4 — internal checks are not user-facing exceptions

Delete / Mark / Update task list guards that cannot fire on those paths (two-goal lock, two-goal reconcile,
lookup of more than 100 ids, "goal missing/foreign" on delete; `modules/tasks/public.py:377,583-588,803-805`) as
exceptions and in 10 test rows. Rule: a guard is an **internal check** when it lies more than one call below the
provider-side handler chain (handler -> public function counts as the chain; helpers below that are deeper) AND
its function is reached by three or more entries. Internal checks get no exception item and no test row; the use
case shows one line at the end of the exceptions: `Internal checks: <rule ids>` and the rules stay in the
catalogue. Validation rules and guards in the handler chain are unaffected. Report per use case of the tasks
capability: exceptions before/after, internal checks moved.

## Small

- Lifecycle States list: one citation run after the last bullet when all bullets have the same citations
  (the existing "repeated citation run" rule), not on every bullet.

## Acceptance on the real repository (offline, no model)

Slice `tasks,goals,auth,account,en-us`, from the extraction cache with a stub model; scripts of previous workers
in `C:/Users/doana/AppData/Local/Temp/claude/s/718778264708/scratchpad/` (`offline_*.py`; reports
`fix-wave-{n,o}-report.md` next to this brief say how they ran it). Read the cache or a copy only; never write to
`~/.adalflow/wikicache/understanding`; no docker, no real model. Show before/after for P1–P4 as named above, with
the phrasing input (condition + direction) for BR-TAS-26 and BR-GOA-19.

## Verify

- `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider` — all pass (392 before you
  start, plus yours). Golden: list every difference with its reason before updating exactly those.
- `.venv/Scripts/python -m pytest tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` (79 passed).
- `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` prints nothing.

## Report

Write `D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/fix-wave-p-report.md`:
status, test summary lines, per item the real cause found and what changed (file:line), acceptance figures,
changed assertions / golden differences, anything not verified or not done. Final message to the controller:
status, test summary lines, acceptance table, concerns — under 30 lines.
