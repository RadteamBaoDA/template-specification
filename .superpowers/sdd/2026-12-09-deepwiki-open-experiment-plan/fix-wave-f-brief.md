# Fix wave F — functional pages: readable citations, real content

Repository: `d:/Project/AIProject/template-specification/deepwiki-open`. Read
`D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/implementer-rules.md`
first (binding). Files you may edit: `api/services/wiki/understanding/fn_pages.py` and tests under
`tests/backend/understanding/` (new file `test_und_fixwave_f.py`; change an existing assertion only where this
brief changes the behaviour it pins, and list each one in the report). Python 3.11 in the image: no nested
same-type quotes inside f-strings.

## Why

The owner opened the functional wiki produced by the real model and saw this on every page:

```
The Authentication and Account Management feature is a defined area of the system that exposes eight endpoints.
[core/auth/routes.py:286-287](…) [core/auth/routes.py:1031-1032](…) … (8 links)
The available record confirms only this count … (the same 8 links again)
- actor-external-client (the same 8 links again)
```

Two defects: (1) every sentence, list item and table cell carries the full evidence list of the whole feature, so
the page is mostly links; (2) the paragraph has nothing to say because the model was given one record (the
capability description), not the use cases and rules the code already computed.

## F1 — citation limit in running text

`cites(labels: list[str], limit: int = 2) -> str`: de-duplicate as today, then keep the first `limit` labels;
`limit=0` means all. Every call keeps the default except the rows of the `Traceability` tables (the five places
that follow a `"Traceability"` heading line), which pass `limit=0`. `llm_part` builds each sentence's citations
through `cites(labels)` already, so model sentences get at most 2.

## F2 — short citation label

`render_citations`: the link target stays as `_citation_link` builds it; the visible label becomes the last two
path segments plus the line part, e.g. `[core/auth/routes.py:286-287](url)` -> `[auth/routes.py:286-287](url)`,
`[README.md:1-3](url)` unchanged. Implement by splitting the returned link once on `"]("` and shortening the label
part; a citation `_citation_link` cannot resolve stays as it is today.

## F3 — no repeated citation run inside one paragraph

In `llm_part`, when a sentence's citation string equals the previous sentence's citation string, the previous
sentence drops its citations (the run is cited once, at its end). Result for three sentences citing A, A, B:
`S1 S2 [A] S3 [B]`.

`_all_cited` (used by `fix_leaks`) must treat a sentence without its own citation as cited when a later sentence
of the same paragraph carries one; read `_all_cited` and `_sentences` and adjust so a paragraph built by the new
`llm_part` is still accepted. Add a test for exactly that.

## F4 — feature paragraph gets real records

`PageBuilder.feature`: the records passed to `_part` become, in this order:
1. the capability description (as today), when not empty;
2. for each use case of the capability, at most 12: text `Use case "<title>": <goal>` where title is
   `self.uc_title(uc)` and goal is `self.goals.get(uc.id, "")`; when the goal is empty the text is
   `Use case "<title>"`; labels `self.uc_ev[uc.id]`; skipped when the title is empty or equals `uc.id`;
3. for each rule of the capability, at most 8, in the stored order: the rule's worded statement, labels
   `self.labels_of(rule.facts)`. Read `rules_page` in the same file to see how a rule's worded statement is taken
   from `self.phrased` and reuse that exact expression (make a small helper if `rules_page` has it inline); a rule
   with no worded statement is skipped.
Records with no labels are dropped (as today).

`PageBuilder.overview`: each capability record becomes
`<name>: <description> Use cases: <t1>; <t2>; …` with at most 6 use-case titles (same title rule as above); the
`Use cases:` part is left out when there is none.

## F5 — actor names

"Who Uses It" prints `cap.actors` ids (`actor-external-client`). Print the actor's `name` instead: build
`self.actor_name = {a.id: a.name for a in brief.actors}` in `__init__`; fall back to the id. Apply the same map
where the use-case table of `feature` prints `uc.actors`, and in `uc_body` if it prints actors (read it). Check
whether `uc.actors` holds ids or names before changing; do not double-map.

## Tests (`tests/backend/understanding/test_und_fixwave_f.py`)

- `cites` default keeps 2 of 5 labels; `limit=0` keeps 5; duplicates removed before the limit.
- `render_citations` shortens `a/b/c/d.py:3-9` to `c/d.py:3-9` and keeps the URL with the full path.
- `llm_part` with a fake run answering three sentences `[E1]`, `[E1]`, `[E2]`: output has exactly two citation
  groups, in the F3 order.
- a paragraph from that output passes `_all_cited`.
- `feature` page built from the existing golden/fixture understanding (see how `test_und_fn_pages.py` builds a
  `PageBuilder`): the prompt sent for the "What It Is For" part contains a `Use case "` record; no line of the page
  outside the Traceability table has more than 2 citations.
- "Who Uses It" shows the actor name, not the id.

## Verify

- `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider` — everything passes. The
  golden file `order_app.golden.json` holds Stage 1 and use-case/rule data, not page text: it must not change.
  Page-text assertions in `test_und_fn_pages.py` / `test_und_engine_functional.py` that pin the old citation
  layout may be updated; list each in the report with old and new value.
- `.venv/Scripts/python -m pytest tests/backend/services/test_wiki_task.py tests/backend/routers/test_wiki_tasks_api.py tests/backend/schemas/test_wiki.py tests/backend/services/test_wiki_content.py tests/backend/services/test_wiki_structure.py -q -p no:cacheprovider`

## Report

Write `D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/fix-wave-f-report.md`:
status, test summary lines, per item F1–F5 what changed (file:line), changed assertions and golden files, anything
not verified. Final message to the controller: status, the two test summary lines, concerns — under 15 lines.
