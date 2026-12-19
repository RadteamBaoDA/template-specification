# Fix wave X12 (round 15) — brief

Source: Opus analysis round 15 (findings quoted below; they are your requirements). Clone: `D:/Project/AIProject/template-specification/deepwiki-open`, package `api/services/wiki/understanding/`. Branch `code-wiki-experiment` (do not commit; controller commits).

## Constraints (binding)
- Never read or quote `deepwiki-open/.env`. No `git commit/stash/checkout --/reset`.
- Engine v1 unchanged: `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` must print nothing.
- `grep -c "no_html(_replacement" api/services/wiki/understanding/fn_pages.py` must stay 1.
- Do not touch: `api/chat/_stream.py`, `api/clients/anthropic.py`, `api/config/embedder.json`, `api/config/generator.json`, `api/rag/pipeline.py`, `tests/test_token_budget_embeddings.py`.
- New tests in `tests/backend/understanding/test_und_fixwave_x12.py`. Suite (from clone root) must be green, baseline 1290:
  `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider`
- Smallest correct change; reuse existing helpers. Mark each change with a `# X12-n` comment.

## Item 1 [functional] — BR-GEN-65 statement loses half its condition (Q-FA-16)
Finding: rule's `condition_text` (source form, via `fn_rules._stated_condition` / `guard_form`) has all 8 parts. When the model sentence is refused, `fn_phrase.py:1414-1420` calls `_not_found(r, r.condition_text, tpl)`; `_not_found` (`fn_phrase.py:1085-1096`) prints `r.missing_parts`, which `rule_missing` (`fn_phrase.py:1074-1082`) computes by `missing_parts(reach, fact)` (`origins.py:371-378`) from `fact.attrs["condition_text"]` = recorded 4-part form. Z2/2 fixed the same drift for `rule_operands` (`fn_phrase.py:1058-1063`) but not `rule_missing`.
Fix:
- `rule_missing`: when `r.condition_text` differs from `fact.attrs["condition_text"]`, pass `fact.model_copy(update={"attrs": {**fact.attrs, "condition_text": r.condition_text}})` to `missing_entity` and `missing_parts` (mirror the Z2 change in `rule_operands`).
- `_not_found`: coverage guard — if the joined parts (normalised whitespace) differ from normalised `cond`, recompute parts from `cond`; the statement never has fewer parts than the condition.
Test `test_x12_1_missing_parts_follow_the_stated_condition` (reuse `_fact`/`_world` style from `test_und_fixwave_x8.py:100-110`): source `owner = await session.get(Owner, 1)` then multi-line `if (owner is None or owner.a != "x" or owner.b is not None or owner.c != 1): raise ValueError("m")`; fact condition = 2-part prefix, rule condition = 4-part source form. After `rule_missing`, `_not_found(r, r.condition_text, TEMPLATES["en"])` names the owner as not found and includes all 4 parts. `test_x8_4_*` stay green.

## Item 2 [functional] — template goal sentences are a code fallback (Q-FA-10)
Finding: `fn_phrase.py:966-993` refuses model goals in order no_model_goal / slot_check / conditional_effect_entity / generic_actor (`actors.mentions_generic_actor`, `actors.py:88-99`). 19 of 25 fallbacks in the last run are `generic_actor`. The first step's slots carry `actor=<generic actor>` (`fn_phrase.py:533-535`, filled at `fn_usecases.py:840`) and the prompt prints every slot (`fn_phrase.py:762-764`), so the model echoes it. The chooses-mode fallback (`:977-978`) "<actor> <action> (<Entity>)" puts the generic actor back.
Fix:
- Add `actors.neutral_actor(text: str) -> str`: replace each generic-actor match (the `_GENERIC_WORDS` patterns, with any leading a/an/the) by "the user"; "external client" -> "the client"; capitalise at sentence start.
- In `phrase_use_case`: `goal = neutral_actor(got.goal.strip()) if got else ""` before the checks; keep the other checks unchanged.
- Fallback: when `is_generic_actor(uc.actors[0])` (or the equivalent helper), use the title form (`title_fb.rstrip(".") + "."`) instead of "<actor> <action> (<Entity>)". When the trigger label still has a placeholder like "(title)" / "(state)", use `uc.title`.
- Record refused model goals in the run report as `goal_refused[uc.id] = got.goal` next to `goal_reasons` (same place `goal_reasons` is written).
Tests (fake `Run.call` pattern from `test_und_fixwave_x2.py:518-531`):
- `test_x12_2_generic_actor_in_goal_is_neutralised`: "A user with workspace write access edits a goal's title and milestones." -> "The user edits a goal's title and milestones." with empty goal reason; "Visitor signs in with email and password." -> "The user signs in with email and password."; "Issue a CSRF token to an external client." -> "Issue a CSRF token to the client."
- `test_x12_2_goal_checks_still_refuse`: a goal with an unknown number still gives `slot_check`.
- `test_x12_2_fallback_names_no_generic_actor`: model down -> `not mentions_generic_actor(out["goal"])`.
- `test_s3_*` stay green.

## Item 3 [functional] — "AI-proposed plans" with no AI in code (NW3)
Finding: the brief's domain line ("… AI-proposed goal plans …", `confidence: inferred, evidence: []`) is written by `brief.purpose` (`brief_naming.py:476-521`) from capability lines + README-based repo summary; the digest carries it into every page and the UC-GOA-01 title. `verify_sentence` (`brief_naming.py:295-330`) has `TECH_CLAIMS` (`:93-98`) only for brokers/caches/databases/SMTP; `fn_pages.llm_part._foreign` (`fn_pages.py:126-131`) checks role/state/BR/UC names only.
Fix: claim pattern `_AI_CLAIM = r"\bAI\b|\bLLM\b|artificial intelligence|machine[- ]learning|language model"`; evidence class = same terms plus `openai|anthropic|model_gateway|llm` (case-insensitive). Refuse a sentence with a claim term when its evidence has no evidence-class term:
- `brief_naming.verify_sentence`: evidence = cited capabilities' name, description, entry lines and screen `ui.text` (code-sourced text only; not model-written component purposes).
- `fn_pages.llm_part`: evidence = the records pool, next to `_foreign`.
- use-case title check: evidence = allowed pool plus excerpts.
Test `test_x12_4_ai_origin_needs_ai_evidence`: domain sentence citing a capability with no AI evidence is refused; same sentence citing a capability with entry `POST /api/v1/model_gateway/chat` passes; `llm_part` drops "plans proposed by AI [E1]" when records have no AI word and keeps it when a record says "OpenAI-compatible connector".

## Item 4 [developer] — chained dangling removes a true same-subject sentence
Finding: in `page_checks._map_sentences` (`page_checks.py:1155-1160`), after a check removes a sentence, the next sentence is chained when `_PRONOUN_LED` (`:1175`) matches. Example (component core-auth): removed "It returns `None` and rolls back the session when … cannot be locked, …"; then true "It also returns `None` when the subject or the owner's identity is bound to a different issuer or subject." was chained away. Both refer to the same function.
Fix (only in `_map_sentences`, which has the check `fn`): when `prev_gone` and the chain test holds, do NOT chain if all three hold: (1) `x` and `prev_x` open with the same pronoun ("It" or "They"); (2) `x` does not match `\b(?:do|does|did) so\b|\bthe same\b|\blikewise\b|\bas well\b`; (3) `fn(x) == x`. Other chain sites (`_dangling_after`, `strip_meta`, `drop_duplicate_sentences`) unchanged.
Tests: `test_x12_3_same_subject_follow_up_kept_when_the_check_keeps_it` (paragraph above, `fn` drops sentences containing "cannot be locked"; "different issuer" sentence stays; log has one entry for the check and no `dangling` entry); `test_x12_3_chain_still_fires_after_a_named_subject` ("`a.py` defines `x`. It also defines `y`." -> second chained); `test_x12_3_chain_still_fires_on_does_so`.
Replay: re-run page checks on `pre_check_pages` of `experiment-evidence/umwelt-os/slice13-design_run_report.json`, `slice17-design_run_report.json`, `slice18-design_run_report.json` (use the replay approach in `fix-wave-z4-report.md`, same folder as this brief). Expect slice17 79 -> 78 removals, slice13 0 diff; report slice18 diff (list each changed removal).

## Report
Write the full report to `fix-wave-x12-report.md` (same folder as this brief): per item, files/functions changed, tests added, suite result, gate outputs, replay counts, concerns. Return only: status (DONE / DONE_WITH_CONCERNS / BLOCKED), suite count line, gates, one line per concern.
