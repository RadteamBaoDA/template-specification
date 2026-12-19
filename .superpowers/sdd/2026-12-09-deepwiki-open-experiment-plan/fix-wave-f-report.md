# Fix wave F report: functional pages, readable citations, real content

Status: DONE_WITH_CONCERNS

Files edited: `api/services/wiki/understanding/fn_pages.py` (only file under `api/`).
Files created: `tests/backend/understanding/test_und_fixwave_f.py` (LF, UTF-8, verified 0 CR bytes).
Existing test assertions changed: none. Golden files changed: none.
Not committed, no packages installed, no subagents used.

Test summary:
- `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider` -> 314 passed, 72 warnings
- `.venv/Scripts/python -m pytest tests/backend/services/test_wiki_task.py tests/backend/routers/test_wiki_tasks_api.py tests/backend/schemas/test_wiki.py tests/backend/services/test_wiki_content.py tests/backend/services/test_wiki_structure.py -q -p no:cacheprovider` -> 49 passed, 2 warnings

Note: mid-run, 3 failures in `test_und_fixwave_g.py` (another worker's area, `_prefix` / `i18n_ns`) were present; they passed on the final run.

## Per item

- **F1 `cites` limit** (`fn_pages.py:70`): `cites(labels, limit=2)`, de-duplicates then slices; `limit=0` keeps all. Traceability rows pass `limit=0` at lines 479 (overview), 542 (feature), 564 (rules), 631 (lifecycle), 713-714 (use-case page).
- **F2 short label** (`fn_pages.py:313-327`): `render_citations` runs `_short_label` on the resolved link. It partitions on `](`, keeps the last two path segments and the line part in the label, and keeps the target URL unchanged. Unresolvable citations are unchanged.
- **F3 repeated run** (`fn_pages.py:130-153`): `llm_part` collects `(sentence, group)` pairs and drops the group of a sentence whose group equals the next one's. `A, A, B` gives `S1 S2 [A] S3 [B]`.
- **F3 `_all_cited`** (`fn_pages.py:261-270`): checked per line (paragraph). Walking a paragraph backwards, a sentence without its own citation is accepted when a later sentence in the same paragraph has one.
- **F4 feature records** (`fn_pages.py:492-503`): capability description, then use-case records `Use case "<title>"` (goal appended when non-empty, labels `uc_ev`), then rule records (`r.statement`, labels from `r.facts`). Records with no labels are still dropped.
- **F4 overview** (`fn_pages.py:443-448`): each capability record gets `Use cases: t1; t2; ...` with at most 6 titles; the part is omitted when there are none.
- **F4 helper** (`fn_pages.py:381-384`): `titled()` applies the title rule (non-empty, not equal to the id).
- **F5 actor names** (`fn_pages.py:368`, `377-379`): `self.actor_name` map and `actor()` with id fallback. Applied to `cap.actors` in "Who Uses It" (line 502). Not applied to `uc.actors` (see deviations).

## Deviations and concerns

1. The brief's test "no line outside the Traceability table has more than 2 citations" cannot hold for a paragraph. `llm_part` joins sentences with a space, so a paragraph is one line. The test instead counts citation runs (adjacent citation groups) and asserts at most 2 labels per run.
2. Brief F4 says "rules_page takes the worded statement from self.phrased". It does not: `rules_page` uses `r.statement` directly. I used `r.statement`.
3. Rule records skip `r.unworded` as well as empty statements, since an unworded statement is the fixed placeholder sentence, not a worded statement.
4. "At most 12" (use cases) and "at most 8" (rules) are applied after skipping untitled use cases and unworded or empty rules. The overview's "at most 6" is also applied after skipping untitled use cases.
5. `uc.actors` is not mapped. Those values are display names ("External client", role keys, "Any authenticated user"), not Actor ids, so the map would be a no-op. The map is applied to `cap.actors`, which holds ids. Applies to the feature use-case table and `uc_body`, so no double-mapping.
6. Added a comment on the `- Actors:` line in `uc_body` (fn_pages.py:672).

## Tests added (test_und_fixwave_f.py)

- `test_cites_default_limit_and_zero_means_all`
- `test_render_citations_short_label_keeps_full_url`
- `test_llm_part_cites_a_repeated_run_once_at_its_end` (also covers `_all_cited` on its output)
- `test_all_cited_rejects_an_uncited_tail`
- `test_feature_prompt_has_use_case_record_and_lines_stay_within_two_citations`
- `test_who_uses_it_shows_actor_name_not_id` (fixture capability has no actors, so the test adds `actor-manager` to a copy of the capability)

## Not verified

- No real-model run; the feature page was only checked with `FakeLLM(echo=True)`.
- `fn_pages.py` is untracked in git, so there is no git diff for this wave; line numbers above are from the current file.
