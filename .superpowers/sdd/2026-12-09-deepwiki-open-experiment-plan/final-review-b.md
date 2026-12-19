# Final review B: Stage 3 (functional wiki), evaluation runner, frontend edit

Reviewer: Opus (read-only). Scope: `fn_rules.py, fn_usecases.py, fn_matrix.py, fn_phrase.py, fn_pages.py, engine_functional.py, evaluate.py`, functional branch of `run.py`, their tests, fixture + golden + canned extraction, frontend edit.
Baseline verified: new suite 187 passed, regression 49 passed, `node --test tests/frontend/wikiVariant.test.mjs` 2 passed.
Throwaway scripts (outside the repo): `C:/Users/doana/AppData/Local/Temp/claude/s/718778264708/scratchpad/review-b/` (`run_fixture.py`, `probe1.py`..`probe4.py`, `uc02_full.py`, outputs `out_en/`, `out_vi/`).

Paths below are relative to `deepwiki-open/api/services/wiki/understanding/` unless stated.

## Verdict in short

The deterministic core (use case grammar, rule merge, state machine, matrix, scenarios, coverage) reproduces FA for the fixture, and the golden file is what FA gives for that code (checked by hand for "approve order"). No fixture special cases in code; the canned extraction claims only facts present in the source. But the guarantees the experiment is meant to test are weaker than they look: the leak repair can rewrite a locked Main Flow unchecked, the slot check misses lower-case state/role names, and several measures in the runner do not measure what GA/FA Appendix A say. Fix the Critical and the Important items marked (E) before the real-model run.

## Findings

### C-1 Critical. Leak repair replaces a whole section without lock, slot or evidence checks
`fn_pages.py:200-202` (`fix_leaks`). When a section has a leak, the model's repair text is accepted if it has no more leaks than before; nothing checks that the numbered steps, their order, the exceptions or the citations are kept. The repaired text then goes through `check_citations`, which removes bad citations but never removes uncited sentences. So on a use case page the "Main Flow" or "Exceptions" section can be reordered, extended or shortened by the model, which is exactly what FA-UC-07 forbids, and sentences without evidence can appear (FA-PRF-05.2, FA App. A "no page sentence without evidence").
How I know: ran it (`probe1.py`, part B): a Main Flow with one leak and two cited steps, repair answer "1. The order is deleted. 2. The system checks the stock. 3. An administrator signs off." -> accepted verbatim, three steps, no citations.
Why it will happen on real repos: template sentences put raw names in the body (`write` template prints the entity class name when the Brief has no business name, `check` prints raw subjects such as `order.getQuantity`); any multi-word class name (`PurchaseOrder`) is a leak, so every template fallback page of such an entity triggers a repair. H2 is computed from `functional_model`, not from pages, so H2 would still report 1.0 while pages show different behaviour.
Smallest fix: for sections whose items come from the model (`Main Flow`, `Alternative and Exception Flows`, `Postconditions`, rules tables) skip the repair call and go straight to `_replacement` of the tokens; for free-text sections accept the repair only if `parse_citations(repaired)` equals the original citations in order and the count of list items is equal, else fall back to token replacement.

### I-1 Important (E). Slot check is case-sensitive, so lower-case state and role names pass
`fn_phrase.py:162-163`, `313-318`. States and roles are matched case-sensitively and word-bounded. A business-wording model writes "pending", "approved", "manager", so the state/role part of FA-UC-08 almost never fires.
How I know: ran it (`probe1.py`, part A): lock passed with sentences "The order changes from approved to cancelled.", "A sales clerk opens the order..." for UC-ORD-02; `templates_used` = 0, all kept. The same sentence with "APPROVED to CANCELLED" was replaced.
Note for the owner: even after the fix, a sentence such as "The system cancels the order." has no number, quote, state or role and passes; FA-UC-08 as written cannot catch it. That is a spec limit, not a code defect.
Smallest fix: compare case-insensitively (`re.search(..., re.I)`) for states and roles in `slot_check`; include `auth.role` keys and permission subjects in `all_roles` (today only Brief actor names, `_vocab` line 166-171).

### I-2 Important (E). The use case walk ignores the reach depth (FA: depth <= 6)
`fn_usecases.py:185-200`. `_visit` follows every edge with no depth limit, and the use case `reach`, rules and steps are taken from that walk, while `Entry.reach` (graph.py:210) stops at 6. Steps and rules from deep shared code enter the use case.
How I know: ran it (`probe2.py`, D): 10-function chain, `delete Audit` at depth 8 -> entry reach 7, but the use case has a `write` step for Audit (merged with the Order write) and `reach` of 10.
Smallest fix: pass `set(e.reach)` of the entries to `_visit` and skip edges whose `dst` is not in it.

### I-3 Important. Validation merge key ignores the entity: same field name on two entities becomes one rule
`fn_rules.py:103-106` (`norm_target` = last name segment), used again in `fn_usecases.py:375,452` and `fn_matrix.py:148`. `Customer.name max 50` and `Product.name max 200` merge into one rule; the second value and message are dropped silently (same layer -> `setdefault`), or are flagged as a false inconsistency when layers differ. Use cases then pick up validations of other entities whose field has the same name as an input.
How I know: ran it (`probe2.py`, E): result one rule `BR-GEN-01 name:max_length`, entity Customer, values `{api: 50}`, Product rule gone.
Smallest fix: key `(entity_of_target(...) or "", norm_target, constraint)`; keep the name-only merge only for targets with no resolvable entity (the UI field / DTO -> entity chain of FA-RUL-01).

### I-4 Important. State test scenarios when the transition has no `from`
`fn_matrix.py:185`. When the precondition values are empty (FA-SIG-02 rule 5: `from` absent = any state, common on real code), every state, including the ones the code accepts, gets a "rejected" scenario.
How I know: ran it (`probe2.py`, C): with `from` removed, UC-ORD-02 gets "status is APPROVED / CANCELLED / PENDING -> action rejected".
Smallest fix: `if not pre.get("values"): continue`.

### I-5 Important. Success messages given as text (no i18n key) are dropped
`fn_usecases.py:443`. The `result` step reads only `ok.attrs["key"]`; a literal `toast.success("Saved")` has no key, so the message is lost, and when there is no navigation no `result` step is emitted at all. The error-handler path (line 468) does fall back to `text`.
How I know: read it. Real repos without i18n (deepwiki-open itself) are affected.
Smallest fix: `message = ctx.text_of_key(ok.attrs.get("key")) or ok.attrs.get("text") if ok else None`.

### I-6 Important. Endpoint, job and consumer use cases have no inputs and no trigger
`fn_usecases.py:345-352`, `485-490`; `fn_phrase.py:39-40`. FA-UC-03: inputs for endpoints are the request DTO fields; trigger is the endpoint, cron, topic. Code builds inputs only for UI actions with a `form`, and the trigger only from screen + label. Backend-only repos therefore get no `validate_input` step, no validation exceptions and no boundary scenarios, the page shows "Trigger: — on —", and the template sentence for step 1 is "External client opens ." (ran it: `probe2.py`, merged()).
Smallest fix: for non-UI entries set `trigger = {"label": "<METHOD path>" | cron | topic}` from the entry fact and add an `actor_endpoint` template ("{actor} calls {label}."); inputs from api-layer `rule.validation` targets declared in the handler's request type (or the DTO fact once one exists).

### I-7 Important. Merged steps render Python lists in sentences
`fn_usecases.py:279-288` makes slot values lists when adjacent steps merge (FA: "one write step for order and order items"); `fn_phrase.py:211-245` formats them with `str()`.
How I know: ran it (`probe2.py`, merged()): "The system creates ['Order', 'OrderItem']." With different ops the verb is empty ("The system  ...").
Smallest fix: in `_step_slots`, join list values with ", " after `_entity_name` per item; for a list `op` use the verbs joined with "/".

### I-8 Important. One transport error in phrasing fails the whole wiki
`engine_functional.py:68-70`. `phrase_rules` and the `asyncio.gather` of `phrase_use_case` run outside any per-page guard; `Run.call` re-raises after retries.
How I know: ran it (`probe3.py`): a `TimeoutError` on `uc.phrase` or `rule.phrase` -> `generate_functional` raises, task FAILED; the same error on `fn.page` only gives placeholders. With ~120 use case calls on a real repo one timeout loses the run and H2/H3.
Smallest fix: in `phrase_use_case` and `_phrase_batch`, `except Exception` around `run.call_json` -> treat as `None` (templates) and count it in the report (`phrase_errors`).

### I-9 Important. Use case notes are never shown (truncated flow, exceptions over 15)
`fn_usecases.py:471-483` writes `notes` ("flow may be incomplete", "+N more in the rule catalogue"); nothing in `fn_pages.py` (`uc_body`, 536-587) renders them, and there is no "Open Questions" section on use case pages (FA-PRF-04). A reader sees a truncated flow as complete.
How I know: read it (`grep notes` finds no reader).
Smallest fix: in `uc_body`, after Summary, add `> Note: ...` lines for `uc.notes` with `cites(ev)`, and an "Open Questions" section when any.

### I-10 Important. Evidence refs written after the period drop the sentence or attach the wrong evidence
`fn_pages.py:99-113` (`llm_part`) splits on `(?<=[.!?])\s+` before reading refs. The common style "Sentence. [E1] Next sentence. [E2]" drops the first sentence and gives E1's evidence to the second.
How I know: ran it (`probe4.py`): `'Sales create orders. [E1] Managers approve them. [E2]'` -> `'Managers approve them. [a.java:1-3]()'`, removed 1.
Smallest fix: before splitting, move refs that follow a sentence end back onto it: `re.sub(r"([.!?])\s*((?:\[E\d+\]\s*)+)", r" \2\1 ", line)`, or split on `(?<=[.!?])\s+(?!\[E)` and attach a leading ref group to the previous sentence.

### I-11 Important. FA-PRF-05.4 not implemented for model-written paragraphs
`fn_pages.py:331, 373, 491` (overview narrative, feature description, lifecycle paragraphs). Only the presence of an `[E#]` ref is checked; no check removes sentences naming a role, state, rule id or use case id not in the page context. With a real model (and with repo text in the records, which can carry instructions), invented behaviour ("managers can also cancel orders") survives as long as it carries `[E1]`.
How I know: read it.
Smallest fix: in `llm_part`, take the allowed names (roles, states, ids) from the records passed in and drop a sentence that `_mentions` (case-insensitive) any other known role/state/`BR-`/`UC-` id; count it in `removed`.

### I-12 Important. Every enum-typed field gets a lifecycle page
`fn_rules.py:217`. `typ in enums or STATUS_RE.search(name)` makes a state machine for any enum field (Role, Currency, Priority). FA-STM-01 is per (entity, status field). Real repos will get "Lifecycle" pages with every value listed as a final state and "no transition found".
How I know: read it.
Smallest fix: require `STATUS_RE.search(name)` or at least one `rule.state_transition` on that field; drop machines with no transitions unless the field name is a status name.

### I-13 Important (runner). G1 coverage is read from `build_frame`, not from what was published
`evaluate.py:119-128`. `components_covered` uses the frame slots recomputed from `u`; in `comprehensive` the frame gives every component a scope by construction, so the value is 1.0 whatever the planner or writer did; a component page that failed (placeholder) still counts.
How I know: read it (`frame.py:217-235` gives every remaining component a grouped slot).
Smallest fix: count a component as covered only if a published page whose content is not the `PLACEHOLDER` has it in scope (map `res.structure.pages` ids to slot scopes), or it appears in the architecture diagram of a non-placeholder page.

### I-14 Important (runner). H1 "ungrounded sentences removed" reports the wrong counter
`evaluate.py:215-216` uses `report["removed_sentences"]` = sentences of functional pages without an `[E#]` ref. FA App. A H1 means sentences removed by Brief verification (AC-71), which are counted in `brief.stats["removed_sentences"]` (`brief_naming.py:284-432`).
How I know: read it.
Smallest fix: `"removed_sentences": (u.brief.stats or {}).get("removed_sentences", 0)`, keep the page counter under another name.

### I-15 Important (runner). H2 matches golden use cases by id and exceptions by rule id
`evaluate.py:180-189`, `165-166`. Use case ids depend on capability codes and on how many command use cases sort before; rule ids depend on every extracted validation. One extra fact from the real model (another capability, one more validation) shifts ids, and H2 drops to 0 for use cases whose steps are right.
How I know: read it (`brief.py:56-64` code from entity name, `fn_rules.py:186-193` numbering).
Smallest fix: match a golden use case by `handler` (by `screen` for queries); in `_exc_match` compare `rule` through the rule's message/merge key instead of its id (or drop `rule` from the comparison when `outcome` is present).

### Minor findings

- M-1 `fn_rules.py:162`, `fn_phrase.py:466-468, 505`, `fn_matrix.py:158-160`, `fn_pages.py:39, 530-533`: code text in business bodies not caught by the leak check: transition statements `Order.status may change ...` (ledger item, confirmed on the Rules page and UC Business Rules section), rule fallback "Condition: `...`" put in the statement column (FA-RUL-04 says traceability column), boundary titles "Boundary values of customername", raw field name in state preconditions, raw `condition_text` in enable preconditions; the leak check skips inline code, so anything in backticks passes. Fix: phrase transitions with a template ("{entity} can change from {from} to {to}"), use `_target_label` for boundary titles, move fallback conditions to Traceability.
- M-2 `fn_pages.py:224-225`: `render_citations` drops line ranges (ledger item); for local repos (the fixture) the link is a bare relative path, so a reader cannot see which lines back a sentence. Fix: append `_line_anchor(...)` from `content.py:60` and keep `path:a-b` as the link title.
- M-3 `fn_pages.py` (headings, `_pre_text`, lifecycle text), `fn_usecases.py:486`, `fn_phrase.py:337`: fixed headings and fixed sentences are English in `vi` pages (ledger item), query titles "View/Search X" are English, the phrase prompt says "in vi" (raw code; `llm_part` uses `language_name`).
- M-4 `fn_pages.py:335-340`: Features table has 3 header columns and 2 cells per row (name and description share a cell). Seen in `out_vi/fn-overview.md`.
- M-5 `fn_pages.py:214-221`: citation check allows any fact range of the cited files (ledger item). Harmless while citations are code-generated; matters only with C-1 (repair can move a citation inside the same file).
- M-6 `fn_rules.py:11`: `STATUS_RE` has no word boundaries: `statement`, `useState`, `response.status_code` count as status; an HTTP status guard loses its `check` step and is classed `state`.
- M-7 `fn_usecases.py:297-321`: the "more than 12" test runs before adjacent merging, so checks are collapsed even when merging alone would bring the flow under 12; after collapsing, more than 12 steps can remain.
- M-8 `fn_matrix.py:116-141`: main scenario expected = success message only (FA: postconditions and message); exception titles "Exception E1: guard" instead of the condition.
- M-9 `fn_matrix.py:219-243`, `fn_pages.py:460-468`: tests that reach the use case but match no scenario are not listed (FA-TST-02 "are listed").
- M-10 `fn_phrase.py:471-490`: rule phrasing gets no ±5 source lines and no subject labels (FA-RUL-04).
- M-11 `fn_rules.py:140`: `authorization` class only on exact subject match (`MANAGER`), not `user.role`, `currentUser.id`.
- M-12 `fn_rules.py:250-263`: state names are written into Mermaid unescaped; literals with spaces or punctuation break the diagram; functional pages are not Mermaid-checked.
- M-13 `fn_pages.py:345-356`: matrix has one column per use case id, not grouped by capability (FA-PRM-01); unreadable at 100+ use cases.
- M-14 `fn_pages.py:390-392`: query use cases are full sections on the Feature page; FA-PRF-03 says always a table.
- M-15 `fn_usecases.py:507-511`: create and update through the same handler stay one use case (FA-UC-01 row 3).
- M-16 `fn_pages.py:543`: confidence note only on use case bodies; overview/feature pages built from `inferred` Brief items have none (FA-PRF-05.3).
- M-17 `api/services/wiki/tasks.py` `TaskRegistry.submit`: a `?wiki_type=functional` request on a repo that already has any cache returns `from_cache` and shows the old wiki; the person must use "Refresh wiki" (PC-26/27 accepted; say so in the run instructions).
- M-18 `fn_pages.py:70-71` (`cell`): repo text (labels, messages, test names, conditions) goes verbatim into Markdown rendered with `rehype-raw` (`src/components/Markdown.tsx:5,202`). Same renderer risk as v1, but here repo text reaches the page without a model in between. Exploitability not verified.
- M-19 `tests/backend/understanding/test_und_engine_functional.py:21-28`: the "no sentence without evidence" assertion skips table rows and `>` lines, and the echo fake always passes the lock, so the end-to-end test never renders a template-fallback page.
- M-20 `fn_usecases.py:387-392`: confidence becomes `inferred` if any walked edge is inferred, even one that produced no step.
- M-21 `evaluate.py:150-158`: H1 precision counts two model capabilities with the same primary entity as two correct ones.
- M-22 `fn_phrase.py:355-361`: the 4,000-token cap drops excerpts only; a large digest still exceeds it (H3 would show it).

## Other checks (no defect found)

- Golden vs FA for "approve order" (reasoned from `OrderService.java`, `OrderRepository.java`, `order-detail.component.*`, `OrderController.java`): reach = component handler -> api service -> link -> controller -> service; status guard (line 36) gives no step, a precondition `PENDING` (from the SQL `WHERE` per FA-SIG-02 rule 4) and exception E1; stock guard (39) gives `check` and E2; `findById` reads the primary entity, no step; `markApproved` line carries `write` then `transition`; `notify`; `result` from navigation + success toast. Exceptions: two guards, permission, error toast. Postconditions write/transition/notify. Golden equals this. Coverage: `shouldRejectWhenStockEmpty` marks E2, as AC-79 wants.
- Canned extraction vs source: every fact's quote is in the file and the attributes match the code (checked all files). `notify.send.template` "Order approved" is a paraphrase of a concatenated subject; unused.
- No fixture names, ids or messages special-cased in `fn_*.py`, `engine_functional.py`, `evaluate.py`, `run.py`.
- Step lock: ids must equal steps and exceptions in order; added, missing, reordered and duplicate ids are rejected; one retry; then templates (tests cover add and reorder; I read the duplicate case).
- Non-JSON model output: `call_json` repair then `None` -> templates (ran it: 20 templates, page complete, see Appendix 2).
- v1 run (PC-32): patches set and restored in `finally`; `prompt_builder` is looked up at call time in `research.py:303`; the runner is a separate CLI process, so a later normal request is not affected. Output file names are fixed (`<target>_<run>.json`), nothing from the model or repo builds a path; fact paths come from the snapshot, which drops symlinks and outside paths.
- `self` target: 230 files, `.venv` excluded by `api/config/repo.json`.
- Frontend: `wikiVariantFromParams` returns only the five recognised values; default requests spread `{}` and are unchanged; the helper and the `page.tsx` edit are valid TypeScript as far as reading goes (`ReadonlyURLSearchParams.get` matches the parameter type; existing code already uses `searchParams` non-null). `node --test` 2 passed. Not compiled.

## FA coverage (Appendix A scope)

| Requirement | Implemented | Notes |
|---|---|---|
| FA-UC-01 candidates | partly | UI command/query, endpoint, job, consumer yes; same-form create/update not split (M-15) |
| FA-UC-02 ids | partly | numbering yes; alias table across runs no (cross-run stability is out of scope) |
| FA-UC-03 fields | partly | actors, preconditions, postconditions, rules, confidence yes; endpoint inputs and non-UI trigger no (I-6); truncated note computed but not shown (I-9) |
| FA-UC-04 step grammar | partly | types, order, same-line order, status guards, merging yes; no depth limit (I-2); merged slots render badly (I-7); text messages lost (I-5) |
| FA-UC-05 exceptions | yes | guard, validation (merged per field), permission, error handler, no-data-change, cap 15 (count not shown, I-9) |
| FA-UC-06 phrasing | yes | one call per use case, ≤4K in (excerpts dropped first), ≤1K out |
| FA-UC-07 step lock | partly | enforced on the phrase output; bypassed by leak repair (C-1) |
| FA-UC-08 slot check | partly | numbers and quotes yes; states and roles only upper-case (I-1) |
| FA-RUL-01 merge | partly | guards and transitions yes; validations over-merge across entities (I-3) |
| FA-RUL-02 inconsistency | yes | different values across layers, UI-only rule, unknown raised |
| FA-RUL-03 ids | yes | |
| FA-RUL-04 statements | partly | templates and batches yes; no ±5 lines / subject labels; fallback in body; transitions not phrased (M-1, M-10) |
| FA-RUL-05 classes | partly | exact role match only (M-11) |
| FA-STM-01 machine | partly | correct for status fields; every enum field also gets one (I-12) |
| FA-STM-02 diagram | yes | `[any]`, no-incoming list; names unescaped (M-12) |
| FA-PRM-01 matrix | yes | cells, inheritance by screen/class, UI only; not grouped by capability (M-13) |
| FA-PRM-02 no auth | yes | |
| FA-TST-01 scenarios | partly | all kinds generated; wrong state scenarios when `from` absent (I-4); main expected lacks postconditions (M-8) |
| FA-TST-02 coverage | partly | marking rule exact; non-matching tests not listed (M-9) |
| FA-TST-03 templates | yes | en and vi |
| FA-PRF-01 (as App. A: wiki type `functional`) | yes | request flag + `UNDERSTANDING` state + code-built structure |
| FA-PRF-02 documents 1,3,4,6,7,9,11 | yes | keys as specified; matrix in Overview (App. A rule 3) |
| FA-PRF-03 depth | partly | use case pages / folding yes; queries not a table (M-14) |
| FA-PRF-04 outlines | partly | use case page lacks Open Questions / notes (I-9) |
| FA-PRF-05 writing rules | partly | 05.2 yes (refs, but see I-10); 05.1 leaks remain (M-1); 05.3 only use cases (M-16); 05.4 no (I-11) |
| FA-PRF-06 leak check | partly | detection yes; repair unchecked (C-1); inline code skipped (M-1) |
| FA-PRF-07 no UI | partly | "Interfaces", no screen pages; endpoint use cases lack trigger/inputs (I-6) |

## Could not check

- No real model was called: behaviour of a real model against the lock, slot check and evidence rule is inferred from the code and the probes above.
- v1 run end to end (needs embedder and model); `self` target not generated.
- TypeScript not compiled (no `node_modules`); Mermaid output not rendered in a browser.
- Whether `rehype-raw` + react-markdown in this version executes injected HTML (M-18).

## Appendix 1. "Approve order" use case page, fake model (echo), language en, comprehensive

Produced by `generate_functional` on `tests/fixtures/order_app` with `fixture_fake()` (`run_fixture.py`). The echo fake answers every step with "The system performs this step.", which passes the lock and the slot check, so no template is used. "Chi tiết đơn hàng" as the entity name of Order comes from the echo answer to the Brief entity naming call.

```markdown
## Summary

- Id: UC-ORD-02 [evidence](<ui/src/app/orders/order-detail.component.html>)
- Goal: Goal of the use case. [evidence](<ui/src/app/orders/order-detail.component.html>)
- Actors: MANAGER [evidence](<ui/src/app/orders/order-detail.component.html>)
- Trigger: Duyệt đơn on Chi tiết đơn hàng [evidence](<ui/src/app/orders/order-detail.component.html>)
- Confidence: confirmed [evidence](<ui/src/app/orders/order-detail.component.html>)

## Preconditions

- Only MANAGER can run this use case. [evidence](<ui/src/app/orders/order-detail.component.html>)
- The user reaches the screen through Danh sách đơn hàng > Chi tiết đơn hàng. [evidence](<ui/src/app/orders/order-detail.component.html>)
- Chi tiết đơn hàng status is one of: PENDING. [evidence](<ui/src/app/orders/order-detail.component.html>)

## Main Flow

1. The system performs this step. [evidence](<ui/src/app/orders/order-detail.component.html>)
2. The system performs this step. [evidence](<backend/src/main/java/com/acme/order/service/OrderService.java>)
3. The system performs this step. [evidence](<backend/src/main/java/com/acme/order/domain/OrderRepository.java>)
4. The system performs this step. [evidence](<backend/src/main/java/com/acme/order/domain/OrderRepository.java>)
5. The system performs this step. [evidence](<backend/src/main/java/com/acme/order/service/NotificationService.java>)
6. The system performs this step. [evidence](<ui/src/app/orders/order-detail.component.ts>) [evidence](<ui/src/app/orders/order-detail.component.ts>)

## Alternative and Exception Flows

- The request is rejected. [evidence](<backend/src/main/java/com/acme/order/service/OrderService.java>)
- The request is rejected. [evidence](<backend/src/main/java/com/acme/order/service/OrderService.java>)
- The request is rejected. [evidence](<ui/src/app/orders/order-detail.component.html>)
- The request is rejected. [evidence](<ui/src/app/orders/order-detail.component.ts>)

## Postconditions

- The system performs this step. [evidence](<backend/src/main/java/com/acme/order/domain/OrderRepository.java>)
- The system performs this step. [evidence](<backend/src/main/java/com/acme/order/domain/OrderRepository.java>)
- The system performs this step. [evidence](<backend/src/main/java/com/acme/order/service/NotificationService.java>)

## Business Rules

- BR-ORD-05: The condition must hold. [evidence](<backend/src/main/java/com/acme/order/service/OrderService.java>)
- BR-ORD-06: The condition must hold. [evidence](<backend/src/main/java/com/acme/order/service/OrderService.java>)
- BR-ORD-07: Order.status may change from PENDING to APPROVED [evidence](<backend/src/main/java/com/acme/order/domain/OrderRepository.java>)

## Screens

- Chi tiết đơn hàng [evidence](<ui/src/app/orders/order-detail.component.ts>)

## Test Scenarios

- [Test Scenarios: entity Order: Đơn hàng](fn-tests--cap-3b0443a9) [evidence](<ui/src/app/orders/order-detail.component.html>)

## Traceability

| Item | Code |
|---|---|
| S1 | — [evidence](<ui/src/app/orders/order-detail.component.html>) |
| S2 | `OrderService.approve` [evidence](<backend/src/main/java/com/acme/order/service/OrderService.java>) |
| S3 | `OrderRepository.markApproved` [evidence](<backend/src/main/java/com/acme/order/domain/OrderRepository.java>) |
| S4 | `OrderRepository.markApproved` [evidence](<backend/src/main/java/com/acme/order/domain/OrderRepository.java>) |
| S5 | `NotificationService.notifyApproved` [evidence](<backend/src/main/java/com/acme/order/service/NotificationService.java>) |
| S6 | `OrderDetailComponent.approve` [evidence](<ui/src/app/orders/order-detail.component.ts>) [evidence](<ui/src/app/orders/order-detail.component.ts>) |
| E1 | `OrderService.approve` [evidence](<backend/src/main/java/com/acme/order/service/OrderService.java>) |
| E2 | `OrderService.approve` [evidence](<backend/src/main/java/com/acme/order/service/OrderService.java>) |
| E3 | — [evidence](<ui/src/app/orders/order-detail.component.html>) |
| E4 | `OrderDetailComponent.approve` [evidence](<ui/src/app/orders/order-detail.component.ts>) |
| UC-ORD-02 | `OrderDetailComponent.approve` [evidence](<ui/src/app/orders/order-detail.component.html>) |
```

## Appendix 2. Same page when the model answers non-JSON (all template sentences)

Same run with `uc.phrase` and `rule.phrase` answering plain text (`uc02_full.py`): lock fails twice, every step and exception uses the en template.

```markdown
## Summary

- Id: UC-ORD-02 [evidence](<ui/src/app/orders/order-detail.component.html>)
- Goal: The system shows "Đã duyệt đơn hàng" and opens Danh sách đơn hàng. [evidence](<ui/src/app/orders/order-detail.component.html>)
- Actors: MANAGER [evidence](<ui/src/app/orders/order-detail.component.html>)
- Trigger: Duyệt đơn on Chi tiết đơn hàng [evidence](<ui/src/app/orders/order-detail.component.html>)
- Confidence: confirmed [evidence](<ui/src/app/orders/order-detail.component.html>)

## Preconditions

- Only MANAGER can run this use case. [evidence](<ui/src/app/orders/order-detail.component.html>)
- The user reaches the screen through Danh sách đơn hàng > Chi tiết đơn hàng. [evidence](<ui/src/app/orders/order-detail.component.html>)
- Chi tiết đơn hàng status is one of: PENDING. [evidence](<ui/src/app/orders/order-detail.component.html>)

## Main Flow

1. MANAGER opens Chi tiết đơn hàng and chooses "Duyệt đơn". [evidence](<ui/src/app/orders/order-detail.component.html>)
2. The system checks that stock allows the action (Insufficient stock for this order). [evidence](<backend/src/main/java/com/acme/order/service/OrderService.java>)
3. The system updates Chi tiết đơn hàng. [evidence](<backend/src/main/java/com/acme/order/domain/OrderRepository.java>)
4. Chi tiết đơn hàng changes from PENDING to APPROVED. [evidence](<backend/src/main/java/com/acme/order/domain/OrderRepository.java>)
5. The system sends a notification by email. [evidence](<backend/src/main/java/com/acme/order/service/NotificationService.java>)
6. The system shows "Đã duyệt đơn hàng" and opens Danh sách đơn hàng. [evidence](<ui/src/app/orders/order-detail.component.ts>) [evidence](<ui/src/app/orders/order-detail.component.ts>)

## Alternative and Exception Flows

- If the condition is not met, the system shows "Only pending orders can be approved". [evidence](<backend/src/main/java/com/acme/order/service/OrderService.java>)
- If the condition is not met, the system shows "Insufficient stock for this order". [evidence](<backend/src/main/java/com/acme/order/service/OrderService.java>)
- If the user does not have the required role, the action is denied. [evidence](<ui/src/app/orders/order-detail.component.html>)
- If the request fails, the system shows "Không duyệt được đơn hàng". [evidence](<ui/src/app/orders/order-detail.component.ts>)

## Postconditions

- The system updates Chi tiết đơn hàng. [evidence](<backend/src/main/java/com/acme/order/domain/OrderRepository.java>)
- Chi tiết đơn hàng changes from PENDING to APPROVED. [evidence](<backend/src/main/java/com/acme/order/domain/OrderRepository.java>)
- The system sends a notification by email. [evidence](<backend/src/main/java/com/acme/order/service/NotificationService.java>)

## Business Rules

- BR-ORD-05: Condition: `!stockService.hasStock(order.getQuantity())` [evidence](<backend/src/main/java/com/acme/order/service/OrderService.java>)
- BR-ORD-06: Condition: `order.getStatus() != OrderStatus.PENDING` [evidence](<backend/src/main/java/com/acme/order/service/OrderService.java>)
- BR-ORD-07: Order.status may change from PENDING to APPROVED [evidence](<backend/src/main/java/com/acme/order/domain/OrderRepository.java>)

## Screens

- Chi tiết đơn hàng [evidence](<ui/src/app/orders/order-detail.component.ts>)

## Test Scenarios

- [Test Scenarios: entity Order: Đơn hàng](fn-tests--cap-3b0443a9) [evidence](<ui/src/app/orders/order-detail.component.html>)

## Traceability

| Item | Code |
|---|---|
| S1 | — [evidence](<ui/src/app/orders/order-detail.component.html>) |
| S2 | `OrderService.approve` [evidence](<backend/src/main/java/com/acme/order/service/OrderService.java>) |
| S3 | `OrderRepository.markApproved` [evidence](<backend/src/main/java/com/acme/order/domain/OrderRepository.java>) |
| S4 | `OrderRepository.markApproved` [evidence](<backend/src/main/java/com/acme/order/domain/OrderRepository.java>) |
| S5 | `NotificationService.notifyApproved` [evidence](<backend/src/main/java/com/acme/order/service/NotificationService.java>) |
| S6 | `OrderDetailComponent.approve` [evidence](<ui/src/app/orders/order-detail.component.ts>) [evidence](<ui/src/app/orders/order-detail.component.ts>) |
| E1 | `OrderService.approve` [evidence](<backend/src/main/java/com/acme/order/service/OrderService.java>) |
| E2 | `OrderService.approve` [evidence](<backend/src/main/java/com/acme/order/service/OrderService.java>) |
| E3 | — [evidence](<ui/src/app/orders/order-detail.component.html>) |
| E4 | `OrderDetailComponent.approve` [evidence](<ui/src/app/orders/order-detail.component.ts>) |
| UC-ORD-02 | `OrderDetailComponent.approve` [evidence](<ui/src/app/orders/order-detail.component.html>) |
```
