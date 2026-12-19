# Fix wave L — use-case pages a product person can read

Repository: `d:/Project/AIProject/template-specification/deepwiki-open`. Read
`D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/implementer-rules.md`
first (binding). Package: `api/services/wiki/understanding/`. You may edit `fn_usecases.py`, `fn_rules.py`,
`fn_phrase.py`, `fn_pages.py`, `fn_matrix.py`, `engine_functional.py`, `brief.py`, `labels.py`; not `extract.py`,
not `run.py`. Tests: `tests/backend/understanding/test_und_fixwave_l.py` (new); change an existing assertion only
where this brief changes the behaviour it pins, and list each one in the report. Python 3.11 in the image: no nested
same-type quotes inside f-strings. No new model call kinds; existing phrasing calls may get better inputs.

## Evidence

After the call graph was fixed, the use case for creating a task (real repository, real model) reads:

```
# UC-GOA-02: Create owner task from submitted task form
- Goal: The system updates Goal.
- Trigger: action handle submit on Could not save the task changes.
1. User (not determined) opens Could not save the task changes. and chooses "action handle submit".
2. The system checks that allows the action (due_date and due_at are mutually exclusive;
   TaskCreate.description.max_length; due_at must include a timezone offset; … 16 items …).
4. The system creates the new task record for the owner.
5. The system calculates ['goal progress progress (goal.progress if goal.manual_progress else …
6. The system saves the updated goal with its new progress and milestone state.
- If the condition is not met, the system shows "".
```

Full page: `experiment-evidence/umwelt-os/slice4-functional_pages/fn-uc--UC-GOA-02.md`; the whole model:
`experiment-evidence/umwelt-os/slice4-functional_wiki.json` (`functional_model`, `brief`). Other use-case pages in
that folder show the same patterns. Also: 133 of 247 rules sit in the catch-all capability `GEN`.

## L1 — capability and goal of a use case

Read how a use case gets `cap` and its goal sentence today. New rule:
- capability = the capability that owns the use case's first entry in the brief (for a client-call entry: the
  capability of the provider endpoint it links to, when the link exists). Entities reached deeper in the walk do
  not move a use case to another capability.
- primary entity / goal = the first `data.effect` with a write op in walk order whose function is at the smallest
  call depth from the provider handler (creating a Task that then recomputes Goal progress is about Task). Later
  writes on other entities are side effects: they stay as steps, and the summary gets a line
  `Side effects: <entity names>`.
The use-case id prefix follows the capability (`UC-TAS-…`).

## L2 — screen label

A screen's label is, in order: its title text (`ui.text` role `title`), its route, else the component name as
words (`TaskForm` -> "Task form"). A `ui.message` text or any non-title text is never a screen label. Find where
"Could not save the task changes." became a label (`labels.py` adds labels to `ui.screen:<key>`; check which fact
kind fed it) and close that path.

## L3 — trigger wording

When the trigger action has a label text: `<Actor> chooses "<label>" on <screen>` (as today). When it has none
(only a handler name such as `handleSubmit`): trigger = `submits <screen>` when the handler's name words contain
submit / save / confirm, else `starts "<use case title>" on <screen>`. Handler-name words such as "action handle
submit" are never shown as a label. The same text is used in the Summary's Trigger line and in step 1.

## L4 — checks are not a main-flow sentence

Main flow gets at most one check step per function position: `The system validates the request.` for checks that
come from request types (the K3 type-use facts) and `The system checks that <one worded condition>` only for a
guard whose failure is an exception of the use case, at most 3 such steps (the nearest to the handler); the
others are not main-flow steps. Every check of the walk appears once in the use case's rules list / exception
flows instead.

Validation wording (deterministic, in `fn_rules.py` where rule statements are built): field name = last segment
of the target, words humanized (`TaskCreate.title` -> "Title"). Merge min and max of one target:
- `min_length` + `max_length` -> `<Field> must be between <a> and <b> characters long`; one of them ->
  `at least` / `at most`.
- `min` / `max` / `range` -> `<Field> must be between <a> and <b>` (or at least / at most).
- `pattern` -> `<Field> must match the required format`; `required` -> `<Field> is required`.
- a fact with a `message` attribute -> the message text as the statement, first letter upper-cased.
A raw key such as `TaskCreate.description.max_length` must never reach a page; if a statement still equals the
fact key, build it from the attrs with the rules above.

## L5 — broken sentences

- A Python list or tuple repr must never be interpolated (`['goal progress` …): find the calculation step text
  and join lists with `, `.
- A calculation step shows the business name of the target and at most 120 characters of the expression; longer
  -> `The system recalculates <target>.`
- An exception item with an empty message: `The request is rejected (<exception type words>)` when an exception
  type is known, else the item is dropped. `shows ""` must not occur.

## L6 — rules in the catch-all capability

After the existing criteria and the K3 type criterion, a rule still without a capability takes the capability
whose use-case walks touch the rule's file (any function of that file on a walk); if several, the one with most
walks through that file; a tie or none -> `GEN`. Report the `GEN` count before and after on the real slice.

## Acceptance on the real repository (offline, no model)

As in the previous wave: rebuild the Understanding and functional model for the slice from the extraction cache
with a stub model (the previous worker left a script; look in
`C:/Users/doana/AppData/Local/Temp/claude/s/718778264708/scratchpad/` for `offline_*.py`; copy what you need, read
the cache only, never write to `~/.adalflow/wikicache/understanding`, do not run docker or a real model). Show:

- the create-task use case: id prefix `UC-TAS`, goal about Task, `Side effects` naming Goal, trigger without
  "action handle", screen label not a message, main flow with ≤ 1 "validates the request" step and no raw keys;
- rule statements of `TaskCreate.title` and `TaskCreate.description` as worded by L4;
- no page text contains `['`, `shows ""`, or a `.max_length` / `.min_length` key;
- `GEN` rule count before / after;
- number of use cases per capability before / after.

## Verify

- `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider` — all pass (341 before you
  start, plus yours). Golden unchanged unless a difference is a direct consequence of L1–L6: then list each
  difference with its reason and update exactly those.
- `.venv/Scripts/python -m pytest tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` (79 passed).

## Report

Write `D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/fix-wave-l-report.md`:
status, test summary lines, per item L1–L6 what changed (file:line), the acceptance figures, changed assertions /
golden differences, anything not verified. Final message to the controller: status, test summary lines, the
acceptance figures in a short table, concerns — under 30 lines.
