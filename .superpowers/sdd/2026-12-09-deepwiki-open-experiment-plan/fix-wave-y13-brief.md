# Fix wave Y13 — developer wiki, precision and Y12 regressions only (closing wave)

Source of truth: D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-developer-slice12.md (false removals #6-#8, #23, #24, #29, #41; broken text; must-fix 1-6). Replay on `slice12-design_run_report.json` `pre_check_pages`. Source repo, read-only: C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS.

Rules: read `implementer-rules.md` in this folder first. Files you may change: engine v2 only (engine_v2, writer, page_checks, validate, brief, context, model, llm, plan code, files.py, evaluate.py if a label test needs it) plus a new `tests/backend/understanding/test_und_fixwave_y13.py`. Functional behaviour unchanged; engine v1 (`content.py`, `structure.py`, `prompts.py`) empty diff. Explain any changed existing assertion in the report.

Goal: precision. No new W rule. Target on replay: false removals #6-#8, #23, #24, #29, #41 kept; no new false removal; no right removal from slice12 lost. Each item: must-fire and must-not-fire tests from the audit text.

## Items
1. **Diagram check — containment is not dependency.** An edge from a directory to its own descendant (e.g. `apps/web` -> `apps/web/src/modules/goals`) is layout, not a dependency claim: never remove it (#6-#8). Y12 item 1 made real component directories entities; that is when this started.
2. **Trigger check precision** (#23, #24): do not fire when the sentence states its own condition ("only when", "if", "unless"), when "on each request / per request" sits in a purpose clause ("so that…", "to …"), or when the named function is a per-request dependency (FastAPI `Depends(...)` target / dependency function in `dependencies.py`).
3. **Verb check precision:**
   - a. Use the grammatical subject of the sentence, not a name that appears inside a list (#29, `register_task_tools`).
   - b. An inline comparison or negation in the body (`>=`, `<`, `!x`, `not x`) followed by a return/throw/disabled counts as a check (#41, web goals add-milestone `>= 100`).
   - c. For a compound subject "X and Y", judge each name; keep the sentence unless the claim is false for one of them that is defined in the snapshot.
4. **Dangling chain on every removal path.** Run the dangling-opener/pronoun chain after guard, verb, duplicate (via `_map_sentences`/`_rebuild`) and clause-level meta removals, not only some. Keep Y12's page-subject exemption (`ONE_SUBJECT`). Use the audit's ~10 dangling sites as must-fire tests.
5. **Section-anchor cites.** Drop `[Heading]()` cites whose text is not a file path (as `context:` labels already are); if a section is left without a cite, raise `no_citation_section` so the repair pass runs. Sites: architecture `:32` `[Components]()`, `:36` `[Dependencies]()`, `:44` `[Endpoints]()`.
6. **Titles and index labels use the real directory.** Web page titles and index link labels are built from `component_dir` (with `src`), not the component id. Slug and id unchanged. Test: a component under `apps/web/src/modules/goals/` gets a title/label containing `apps/web/src/modules/goals` and slug `component--apps-web-modules-goals`.

Out of scope: model paraphrase W (auth "private", `public.py` "holds routes", `GoalService` facade, "each package exposes…"), the four new W sites, all optional items in the audit.

## Report
Write `fix-wave-y13-report.md` here: per item, change (file:function), tests, replay result (false removals before/after, removals count, any new fire classified). Reply only with status, one-line suite summary (`.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` from the clone root, baseline 1138), gates, concerns.
