# Re-review B: fix wave B (functional wiki, evaluation runner)

Reviewer: Opus (read-only). Scope: the items of `fix-wave-b-brief.md` as reported in `fix-wave-b-report.md`, plus the later `no_html` helper in `fn_pages.py`. Paths are relative to `deepwiki-open/api/services/wiki/understanding/` unless stated.
Baseline: `tests/backend/understanding` 236 passed (ran it). Golden `tests/fixtures/order_app.golden.json` mtime 17:59, before the review (18:43) and the wave; suite green, so I-3 kept the golden.
Probe scripts: `C:/Users/doana/AppData/Local/Temp/claude/s/718778264708/scratchpad/rereview-b/` (`p1_c1.py` .. `p7_brackets.py`); the original probes in `review-b/` were rerun too.

## Verdict

Defects remain. The locked part of C-1 is fixed: the step lock and the direct token replacement now hold for Main Flow, exceptions, postconditions, rules and tables (reran `probe1.py` B: the model's 3-step answer is ignored, steps and citations stay). Six Important defects remain or are new. Four come from real input: Next.js paths, FastAPI request models, enum fields that are not status fields, and common words used as role or state names. Two come from the repair and citation paths.

## Important

### R-1 (C-1, remains for free-text sections). An accepted repair can add uncited and invented sentences
`fn_pages.py:246-250`. A free-text section ("Purpose and Scope", "What It Is For", "States") accepts the repair when the citations, the list item count and the headings are unchanged. Nothing checks the sentences. A repair that keeps the one citation and adds "Sales clerks can also delete any order at any time. Administrators bypass the stock check." is accepted (`fixed: 1`), and `check_citations` keeps those sentences because it only removes bad citations. This breaks FA App. A, "no page sentence without evidence", and FA-PRF-05.4. The sentences that the evidence rule in `llm_part` removed can come back through the repair.
How I know: ran it (`p1_c1.py`).
Which sections count as free text is decided only by the three fixed heading texts. Neither the repository nor the model can create such a heading: `cell` and `codespan` remove line breaks, `llm_part` writes one line and skips lines that start with `#`, and the repair must keep the headings.
Smallest fix: after a repair is accepted, run the evidence rule on the repaired text. Split it into sentences. Every sentence must end with a `[path:a-b]()` citation, and its citations must be among those of the original section. Apply `_foreign` against the original section text. If any sentence fails, reject the repair and replace the tokens directly. A simpler alternative: require the same number of sentences as the original, each with the same citations.

### R-2 (I-1 / I-11, new through the vocabulary). The "states" used by the slot check are the values of the first enum field, not of the status field
`fn_phrase.py:187-194` (`_vocab`) takes states from `brief.entities[].states`. `brief.py:71-78, 390-394` fills those from the *first* field that has an enum type or a status-like name. That is the looser check that the wave left in `brief.py` (M-6 note). For a typical model `Task(priority: Priority, status: TaskStatus)` and `User(role: UserRole)`, the Brief states are `Task: [high, low, medium]` and `User: [admin, user]`. The real statuses `todo, in_progress, done` are not in the vocabulary at all. `build_state_machines` correctly finds only `Task.status`.
As a result, I-1 and I-11 miss every real state (a false negative, so the original defect remains on such repositories). They also fire on "high", "low", "medium", "user" and "admin" as states (false positives that cause templates and dropped sentences).
How I know: ran it (`p5_vocab.py`).
Smallest fix, in a wave file: in `_vocab`, build the states the way `fn_rules` does. Take the enum values of fields that `fn_rules.STATUS_RE` accepts, plus the `from`/`to` values of `rule.state_transition` facts. In effect, use `build_state_machines(u, [])` states plus the transition facts. Do not read `brief.entities[].states`.

### R-3 (I-11 / I-1, new). The matcher drops most overview sentences when roles or states are common words, and inflection makes the result arbitrary
`fn_pages.py:107-112` and `fn_phrase.py:179-184`. `_mentions` is exact on word boundaries: "users" does not mention `user`, "completed" does not mention `COMPLETE`, "cancelled" does not mention `CANCELED`, "Administrators" does not mention `admin`. But "new", "open", "done" and "active" do match.
`_foreign` checks the sentence against the records with the same exact matcher. So a record that says "users create tasks" and a sentence that says "A user creates a task" removes the sentence, while "Users mark tasks complete" is kept.
Estimate for roles `user` and `admin` (ran `p2_match.py`, overview records written in a normal style, model answer of 7 sentences): 4 of 7 sentences are removed. Three of them are correct paraphrases of the records ("A user creates a new task", "Each user sees open tasks", "Completed tasks are archived"). The paragraph left is "TaskFlow helps teams manage their work. The admin manages accounts and settings. Users mark tasks complete."
Lifecycle paragraphs are not affected, because their records name the states. The overview and feature paragraphs are the ones that lose content.
Smallest fix: make `_mentions` tolerate inflection, with an optional `(?:e?s|e?d|ing)` before the closing boundary, so that the sentence and the records are compared alike. The remaining common-word cost ("new", "open") is the trade-off the brief accepted. It costs a template in the slot check but a whole sentence in `llm_part`. Worth an owner decision on whether `_foreign` should check a name written in lower case only when it is not an ordinary word.

### R-4 (I-6, remains for FastAPI). Endpoint inputs are empty for FastAPI routes with a Pydantic body
`fn_usecases.py:517-530` (`_api_inputs`). The request-type branch reads `request_type`, `request`, `body` or `dto` from the `contract.http.provides` fact. `extract.py:46` asks only for `{method, path, handler}`, so this branch never fires on real extractions. The test `test_i6_endpoint_trigger_and_inputs` passes only because it sets `request_type` by hand.
The other branch needs a validation fact inside the handler function. In FastAPI the constraints sit in the Pydantic model class (`title: str = Field(..., max_length=100)`). That fact has `fn=None`, or a function that is not the handler.
Ran it (`p4_fastapi.py`): `@router.post("/tasks")` with a `TaskCreate` body gives trigger `POST /tasks` (correct) and the template "External client calls POST /tasks." (correct). But it gives `inputs []`, steps `[actor_action, write]`, and no validation exceptions, although the rules `Task.title max_length` and `required` exist. So the back end of the target gets no `validate_input` step, no validation exceptions and no boundary scenarios.
Smallest fix, without touching `extract.py`: in `_api_inputs`, take as request types the owners (`X` in `X.field`) of api-layer validation targets whose name appears in the handler's source lines `fn.start..fn.end` (the signature `task: TaskCreate`). Read the lines with `_lines(u.root, fn.path)`, already in `fn_phrase.py`. Otherwise, add `request_type?` to `contract.http.provides` in `extract.py` and bump `EXTRACT_PROMPT_VERSION` (the other worker's file).
Could not verify: whether the model writes the target as `TaskCreate.title` or as a bare `title`. With a bare name, neither fix links the input. The only remaining option would then be api-layer rules whose resolved entity is the use case's written entity.

### R-5 (M-2). The functional citation form is not the developer wiki form
`fn_pages.py:272-280`. The developer wiki (`engine_v2.py:105` → `content.py:73-82, 128-143`) produces `[path:a-b](url#L..)` without angle brackets. For a local repository or an unknown host it leaves `[path:a-b]()` unchanged.
The functional pages produce `[path:a-b](<url#L..>)`. For local repositories they produce `[path:a-b](<path>)`, a relative link that the app resolves against the page URL. `evaluate.py` always runs with `type="local"` (lines 290, 306). In that run the two engines give different text for the same citation, and a checker that reads `[...]()` (as `evaluate.py:366` does for v1 through `parse_citations`) finds no citation at all on functional pages. The brief asked for the same form because a script checks the citations.
`check_citations` still runs on the pre-render form (`engine_functional.py:119-121`, `page_files` too). That part is right.
How I know: read it. I did not see the checking script.
Smallest fix: `return _citation_link(path, a, b, url_ctx) or m.group(0)` (import `_citation_link` from `content.py`). This gives byte-identical output to the developer wiki. Change `test_render_citations` to compare with `post_process_wiki_content` output, and change the end-to-end check at `test_und_engine_functional.py:45` to "the line contains a citation" (`_CITE` or a resolved link). For the local fixture the citation then stays `[path:a-b]()`.

### R-6 (in the changed `fix_leaks` path; the cause is older than the wave). Citations of paths with `[...]` segments are destroyed by the leak replacement
`fn_pages.py:40` (`_SKIP`). The link pattern `\[[^\[\]\n]*\]\(...\)` does not match `[src/app/[owner]/[repo]/page.tsx:3-5]()`. The path is in the snapshot, so it counts as a leak, and `fix_leaks` now sends every leak of a built section straight to `_replacement`.
Ran it (`p7_brackets.py`): the line becomes `[src app owner repo page tsx:3-5]()`. That is no longer a citation, so `check_citations` and `render_citations` skip it, the sentence keeps no evidence, and the report counts a "replaced leak".
Next.js dynamic routes (`app/[id]/page.tsx`) are the normal layout of the target's front end, and deepwiki-open itself has `src/app/[owner]/[repo]/page.tsx` (plan-head pitfall 6).
Smallest fix: put the citation pattern first in `_SKIP`, `_CITE.pattern + "|" + ...`, so that it uses `validate.PATH`, which allows bracket segments.

## Minor

- m1 `fn_phrase.py:344-347` (I-1). An allowed role is compared by its whole normalised name. When the actor slot is `Any authenticated user` or `User (not determined)` and `user` is a known role, "The user clicks Save…" fails and becomes a template. Ran it (`p6_slot.py`). With role `user` this hits the first step of every use case without a permission subject, and raises H2 `template_share`. Fix: a mentioned name is allowed when any allowed value `_mentions` it.
- m2 `fn_rules.py:21-34` (M-6). These names still count as status: `request.state`, `request.state.user` (the Starlette/FastAPI pattern `if not request.state.user: raise HTTPException(401)`), `app.state`, `self.state`, `setState`, `getState`. Their guard loses its `check` step and is classed `state` instead of `authorization`. Ran it (`p3_status.py`). `status`, `task_status`, `taskStatus` and `state` are True; `useState`, `status_code`, `statement`, `is_active`, `HTTPStatus` and `statusText` are False, as intended. Fix: for dotted names test only the last segment, and add `set`/`get` to the excluded previous parts.
- m3 `fn_pages.py:254-255` (M-18 residue). `_replacement` inserts the top business label (repository text, for example an i18n value with `<b>` or `|`) unescaped into every section, table cells included. Fix: `cell(_replacement(...))`.
- m4 `fn_rules.py:291-292` (M-12 / M-18). `_mm` does not escape `<` in state descriptions and transition labels. The labels carry model-written use case titles, and `src/components/Mermaid.tsx:9-15` runs with `securityLevel: 'loose'` and `htmlLabels: true`. Exploitability not verified (Mermaid's own sanitiser may strip scripts). Fix: `.replace("<", "&lt;")` in `_mm`.
- m5 `fn_matrix.py:152`, `fn_phrase.py:280` (M-1). `_target_label` receives the normalised target (`customername`). When no UI field or column label exists, the boundary title and the validation exception show "customername". Fix: pass the original input name (`uc.inputs` item, `Rule.target` before `norm_target`).
- m6 `evaluate.py:169-175` (I-15). `_rule_key` gives every guard without a message the same key `("guard", None)`. After I-3, two validation rules of different entities share `(source, target, constraint)`. H2 can then match a step's rule to the wrong rule. Fix: add `entity` to the validation key, and the normalised `condition_text` to the guard key.

## Items checked with no defect found

- C-1 (locked part): only the three free-text headings go to repair, and every other leak is replaced directly. Reran `probe1.py` B and read `_repairable` and `_shape`.
- I-2: `_visit` follows only edges inside the union of the entries' reach (`graph.reach` includes the handler). Reran `probe2.py` D.
- I-3: entity-aware groups. Reran `probe2.py` E: two rules (Customer 50, Product 200). `rules_for_inputs` keeps the rule of the use case's entity. Golden unchanged and passing.
- I-4: no state scenarios when `values` is empty. Reran `probe2.py` C.
- I-5, I-7 (reran: "The system creates Order, OrderItem."), I-8 (catch in `phrase_use_case` and `_phrase_batch`, `phrase_errors` reported), I-9 (`> Note:` lines and an Open Questions section), I-10 (reran `probe4.py`: refs after the period are kept and attached correctly), I-12.
- I-13: coverage only through non-placeholder pages. Counting a component through a page's `filePaths` is generous, but it fits "plan covers every component". I-14: correct counter.
- I-15: lookup by handler or screen, and rule ids canonicalised (see m6).
- M-1 (see m5), M-4, M-12 (see m4), M-18 (see m3).
- `no_html`: applied to `llm_part` sentences and to the repair answer. Every other model text (steps, exceptions, title, goal, rule statements) goes through `cell`. `react-markdown` 10 keeps its default `urlTransform`, so `javascript:` links in model text are stripped.
- Section choice for repair cannot be influenced by repository or model text (see R-1).

## The three changed assertions

- `test_rule_statement_guard_fallback`: the change is justified by M-1. The `r.condition_text` part is true already before phrasing (guard rules carry it from the merge), so the assertion only pins the fixed sentence. The Traceability rendering is covered separately by `test_m1_unworded_rule_condition_in_traceability_column`. Acceptable.
- `test_render_citations`: it pins a form that differs from the developer wiki (angle brackets, and `(<src/a.py>)` for local repositories) and never compares with `content.py`. It should assert equality with `post_process_wiki_content` (see R-5).
- End-to-end evidence check (`"[evidence]("` → `"](<"`): it has the same strength as before. It is still a line-level check, and the M-19 weakness remains. It has to change again once R-5 is fixed (local citations stay `[path:a-b]()`).

## Could not verify

- The script that checks the run's citations (R-5): its regular expression decides whether the angle-bracket form breaks it.
- How a real model writes validation targets for Pydantic models (`Model.field` or bare `field`), which affects R-4.
- Real-model behaviour against the lock, the repair and `_foreign`. Inferred from the code and from fake answers.
- Browser rendering of Mermaid labels with `<` (m4).
