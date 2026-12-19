# Fix wave Y: diagnosis (read-only)

Scope: engine v2 of the deepwiki-open experiment (`api/services/wiki/understanding/`), slice3-design run on Umwelt-OS.
Nothing was edited. No LLM was called. Measurements come from offline scripts over the saved pages and the analysed
repository (scripts are in the session scratchpad, not in the repo).

Paths below are relative to `deepwiki-open/api/services/wiki/understanding/` unless they start with a repo name.

---

## Q1. Prompt budget

### 1.1 What the evidence stores

`slice3-design_run_report.json` → `meter` keeps only per-step `calls / in_total / out_total / max_in / max_out`
(counted by `llm.py:Run.call` with `tok()` = tiktoken cl100k on the full prompt). No prompt text and no per-block
sizes are stored, so the split below is from the code plus the one part that is stored (the Brief digest).

| Step | calls | max_in | avg_in |
|---|---|---|---|
| write.page | 5 | 14,154 | 11,545 |
| write.section | 24 | 11,123 | 4,460 |
| plan.B | 1 | 10,728 | 10,728 |
| write.purpose | 5 | 1,612 | 1,435 |
| repair | 4 | 2,568 | 1,866 |
| plan.A | 1 | 1,525 | — |
| rollup.component / rollup.repo / brief.* | — | ≤ 1,620 | — |

Measured part: `brief.digest` of the saved wiki = **394 tokens** (sent in every write and plan prompt).

### 1.2 The budget parameter exists and is enforced, but its value is ~21.5K, not 8K

`llm.py:Settings.B(role) = min(budgets_in[role], floor(0.9·context_window) − out(role))`.
With the default `context_window = 32768`: `B(writer) = min(24000, 29491 − 8000) = 21,491`;
`B(planner) = 21,491`; `B(summarizer) = 9,000`; `B(repair) = 8,000`.

The run used the default window (inference: with `DEEPWIKI_UND_CONTEXT_WINDOW=16384`, `B(writer)` would be 10,649 and a
page prompt can exceed B by at most ~0.6K (1.3 below), so 14,154 is impossible; no override found in compose/yml files;
`.env` not read). So every v2 prompt was **inside its configured budget**. The 8K target of the spec exists in code
only as local caps of the functional path:

- `rollup.py:50 ROLLUP_PROMPT_TOKENS = 8000`, used in `reduce()` (line 110) and `summarize_repo()` (line 254) as
  `min(B, 8000)`;
- `fn_phrase.py:41 RULE_PROMPT_TOKENS = 6000`.

That is why the functional path stayed under 8K on the whole repository and v2 did not: the cap is a constant of two
modules, not part of `Settings.B`. GA Appendix A.3 already says this ("a smaller budget needs the setting, not a new
rule; not run with a small budget").

### 1.3 How each big prompt is built, and where it can still leak past B

**write.page** — `engine_v2.py:_write_content_page` → `context.py:assemble(page, u, snap, settings, fixed_tokens=_fixed_tokens(...))`
→ `writer.py:write_page` → `build_page_prompt` (page mode when `writer.py:fits(ctx)`).
- Parts: system (~170) + `<shared>` = block 1 repo summary (cap 5 %) + block 7 glossary (cap 5 %, empty here:
  `glossary_candidates 0`) + digest (394) + page tag/outline (~250) + related (~50–80) + generated (~60) +
  `<context>` blocks 2–6: block 2 fact rows (cap 20 % ≈ 4.2K), block 3 summaries (20 % ≈ 4.2K), **block 4 symbol bodies
  (40 % + all spare ≈ 8.4K+)**, blocks 5, 6 (5 % each). The big ones are block 4, then 2 and 3.
- Leak: `engine_v2.py:_fixed_tokens` counts system + page tag + outline only. The digest, related list, generated list
  and XML wrappers are not in it, so a page prompt can exceed B by ≈ 0.5–0.6K (digest 394 + related + generated). With
  B = 8,000 a page prompt could still reach ~8.6K.

**write.section** — `writer.py:write_page` (section branch) and `write_section` (validate's `write_missing`) →
`_section_prompt`: `base` = full page prompt without context; `room = B(writer) − tok(base)`; items of the section
cut by `_cut(items, room)`.
- Parts: base ≈ 1.2–1.6K (system, shared incl. digest, outline, related, generated, section tag) + the items that
  `assign_items` gave this section. 11,123 = base + ~9.7K of items: BM25 assignment put most bodies into one section.
- Already bounded by B, up to two small leaks: `_cut` sums `tok(item)` but the items are joined with `"\n\n"` (≈ +1 per
  item), and when `tok(base) > B` the prompt is `base` alone (cannot happen at 8K: base ≤ ~1.7K).

**plan.B** — `planner.py:pass_b` → `_select_group` → `_prompt_b(u, group)` = `_SYSTEM_B` (~45) + `_shared(u)` (digest
394 + repo purpose/style ~60) + one `_page_block` per page (≤ 40 numbered candidates, each "path — file purpose",
≈ 40–60 tokens a line) + `_OUT_B` (~40).
- Grouping: `per_call = max(1, min(8, B(planner) // largest_block))`. With B = 21,491 all pages that need pass B
  (topic pages + pages with > 25 candidates; ≤ 8 here) went into **one call**: 10,728 = ~0.55K fixed + ~10.2K of page
  blocks.
- Leak: `per_call × largest ≤ B` ignores system + shared + out schema, so even a correct B can be exceeded by ~0.55K.

**plan.A** (`pass_a`), **repair** (`validate._repair_round`), roll-up and brief are not a problem: plan.A packs rows with
`fits()` against B; repair is bounded by one section + ≤ 200 labels (`MAX_LABELS`), measured max 2.6K (not enforced
against `B(repair)`, but its worst case is ~5K).

### 1.4 Smallest change that guarantees every v2 prompt ≤ a configured cap

Rule Y1 (cap in the setting) — `llm.py:Settings`:
```python
prompt_max: int = 8000            # env DEEPWIKI_UND_PROMPT_MAX; the spec's small-context target

def room(self, role):             # the old B: what the window allows
    return min(self.budgets_in[role], floor(0.9 * self.context_window) - self.out(role))

def B(self, role):                # every prompt of `role` stays ≤ this
    return min(self.room(role), self.prompt_max)
```
Effect on other callers (checked, all `.B(` call sites): `extract.py:404` chunk limit stays 3,000
(`min(8000 − overhead, extract_out // 2)`) so the extraction cache keys do not change; `rollup.py`/`fn_phrase.py`
unchanged (they already take `min(B, 8000/6000)`; `ROLLUP_PROMPT_TOKENS` becomes redundant, can stay);
`brief_naming.py:774` 9,000 → 8,000 (its prompts are < 0.6K). **The functional path does not change.**

Rule Y2 (page mode only when the real page prompt fits) — `writer.py:write_page`:
```python
prompt = build_page_prompt(page, ctx, digest, depth, run.settings.language, related)
if fits(ctx) and tok(prompt) <= run.settings.B("writer"):     # else section mode
```
and `context.py:assemble` takes its evidence budget from `settings.room("writer") − fixed_tokens` instead of
`settings.B("writer") − fixed_tokens`. Why both: with the cap inside `assemble`, the whole page's evidence (also in
section mode, which splits the same `ctx.items`) would shrink to ~7.4K; with `room()` the page keeps today's ~21K of
evidence and only each **call** is capped. Page mode then happens only for pages whose full prompt is ≤ 8K; all others go
to section mode, where `_section_prompt` already cuts each section to B.

Rule Y3 (separator margin) — `writer.py:_cut`: count `tok(text) + 1` per item (same as `rollup.pack`), and `continue`
instead of `break` so a smaller later item (a fact row) can still fit after a large body did not.

Rule Y4 (plan.B packing by the real prompt) — `planner.py:pass_b`: replace the `per_call` formula with greedy packing:
```python
room = settings.B("planner") - tok(_prompt_b(u, []))
groups, cur, used = [], [], 0
for p in need:
    n = tok(_page_block(p, u)) + 1
    if cur and (used + n > room or len(cur) == 8):
        groups.append(cur); cur, used = [], 0
    cur.append(p); used += n
if cur: groups.append(cur)
```
A single page block larger than `room` (≈ 7.4K; a 40-candidate block is ~2–2.5K, so not seen here): `_page_block`
gets a `limit` and drops candidates from the tail (they are ranked by `frame.file_key` / BM25 + fan-in) until it fits.
No merge is needed: each page sits in exactly one group and `_select_group` already writes per page key.

Reuse of the functional helper: `rollup.pack(items, room)` is the same greedy packing; it can be called on the page
blocks and the groups mapped back by index, but its `_fit` cuts an oversized block by characters (cuts a candidate line
and the closing `</page>`), so a candidate-count trim is better for plan.B. `rollup.reduce` is **not** reusable for
writing (prose cannot be merged by code) and is not needed for plan.B (no merge step).

Size: Y1 ~8 lines, Y2 ~3 lines, Y3 ~2 lines, Y4 ~12 lines; tests: one per rule (fake LLM, tiny budget, assert
`max_in ≤ cap` per step in `run.meter.summary()`). The G3 check of the spec (B forced small) then becomes a real run.

### 1.5 Quality cost

- Page mode becomes rare at 8K (all 5 page-mode pages of this run had prompts of 11.5K on average) → ~5 more
  section-mode pages: about +25 write.section and +5 write.purpose calls on the slice, base (~1.5K) repeated per
  section, ≈ +20–30 % input tokens.
- Section mode is where the remaining vague items come from in this run: the architecture.md duplicates are
  write.purpose copying section openers (Q3), and sections written apart repeat each other. Y5 (Q3) offsets part of it.
- Per-section evidence: a section whose assigned items exceed ~6.5K loses its tail (symbol bodies come last in
  `ctx.items` order). The skew of `assign_items` (one section got ~9.7K here) makes this the main loss; it is visible
  in the `no_citation_section` / short-section issues, not silent.
- plan.B split: the model sees only the page keys of its own group, so `related` choices narrow; `related_by_code`
  still fills pages left without related. Negligible.

---

## Q2. Wrong developer statements left (audit Part 2, "Every W in slice3")

| # | Page:line | Statement | Code check on the page? |
|---|---|---|---|
| 1 | architecture.md:217 | "checkbox is limited to the administrator viewer" (code: `disabled={isAdminViewer \|\| …}`) | No: polarity of enable/disable conditions, no sound rule |
| 2 | core-auth.md:146 | "Each authenticated request refreshes `last_seen_at`" | No sound rule (2d) |
| 3 | modules-tasks.md:21 | "It also publishes task change events." | Not on the page (no name in the sentence); upstream fact line (2b) |
| 4 | modules-tasks.md:37 | bullet "Publish task change events." | same as 3 |
| 5 | modules-tasks.md:88 | "The module publishes three events … `task.created` …" | Partly: names present; rule in 2b (with negation guard) |
| 6 | modules-tasks.md:88 | "emitted through the producer bindings `tasks.emit.task.created` …" | **Yes**: identifier rule (2a) |
| 7 | modules-tasks.md:65 | "`create_task_in_uow` creates tasks and reconciles goal links" | No (2c: measured 7 % precision) |
| 8 | modules-tasks.md:172 | "Fence validation does not raise." | Narrow rule possible (2d), reach 1 |

### 2a. Identifier check and `tasks.emit.task.created`

Why it survived: `page_checks.py:_known`, dotted branch (lines 298–300):
```python
segs = [x for x in tok.split(".") if x]
if len(segs) >= 2:                              # dotted name: last segment, and one other segment
    return occurs(segs[-1]) and any(occurs(x) for x in segs[:-1])
```
`occurs(w)` is "w is a known name, or every `\w+` part of w is a word of the snapshot". `created` and `tasks` are both
words of the repository, so any dotted name ending in a common word passes. Tokenisation is not the issue (`_token`
keeps the full dotted span; dotted names are not skipped); the rule is too loose.

Root cause found on the way: the name is **not invented by the writer**. It is the key of an extracted fact. The saved
Brief has `external_systems[*].evidence = ["messaging.producer:tasks.emit.task.created", …]`; `context.py:_row` prints
`| {f.id} | attrs | [label]() |`, so the writer saw `messaging.producer:tasks.emit.task.created` as a fact id in block 2
and called it a "producer binding". Fact keys of LLM-extracted facts come straight from the extraction answer
(`extract.py:493 key=x.key`).

Rule Y6 (output check) — `page_checks.py:_known`, a dotted name with **≥ 3 segments** is known only if
(a) it occurs literally in the snapshot text (`_word(tok, text)`), or (b) every adjacent pair `a.b` (also `a?.b`)
occurs literally, or (c) a prefix of the segments is a module path of the snapshot (`a/b/c.py`, or a directory) and
the rest are words. Two-segment names keep today's rule.

Measured on all 15 slice3 pages (51 distinct dotted code spans, snapshot approximated by the included dirs):

| Variant | Spans that would be removed |
|---|---|
| today | 0 |
| literal or module path, all dotted names | 14: the 3 `tasks.emit.*` + `GoalCreate.unique_milestones`, `TaskActions.delete`, `AcceptPlanButton.onClick`, `goals.enabled`, `tasks.id`, … (most are real `Class.member` names; in the real check `u.functions` qualified names would save some, not all) |
| **Y6 (≥ 3 segments only)** | **3: exactly the `tasks.emit.task.created/updated/deleted` spans**; the other 3-segment spans (`core.workspaces.admission.admit_scope`, `request.app.state.settings`, `vm.remove.mutate`) occur literally |

False-removal risk: low. Module paths pass (c) or literally (Python imports write them); `obj.attr.attr` chains are
written in code; 3-segment config keys that live only as nested YAML/TOML (`auth.session.idle_hours`) would be
removed; none on these pages. The removal unit is the sentence (`_unit`), so on line 88 only the second sentence
goes; the first ("The module publishes three events …") stays (W #5).

Rule Y6b (root cause, optional) — `context.py:_row`: print the fact key only when it occurs in the fact's quote
(`f.key in f.quote`); otherwise print `kind` + attrs. Keeps real keys (routes, table names) and hides model-made ids.
`assign_items` uses the item name (`f.id`), not the row text, so assignment does not change. ~3 lines; risk: rows lose an
id the writer could cite as a name, which is the point.

Size Y6: ~15 lines + 1 test.

### 2b. "Publishes events" where the code only declares them

Repository facts: `modules/tasks/descriptor.py:25 emitted_events: tuple[str, ...] = ("task.created", "task.updated",
"task.deleted")` is a dataclass field; outside tests the string `task.created` occurs nowhere else; create/update/delete
pass `[]` to `commit_with_replay` (`modules/tasks/public.py:475-477`).

What the understanding model has: `Fact.fn` (`model.py:67`), set by `extract.py:assign_functions` to the enclosing
function. A fact quoted from a class body or module level has `fn = None`. So "declared, not emitted" is available
by code as: a `messaging.producer` fact with `fn is None`, and no `messaging.producer` fact with the same topic has
`fn` set. (Expected for this fact; the facts list itself is not saved in the evidence, so `fn = None` here is
**(unverified)** but follows from the class-body location.)

The same facts were also turned into three "external systems" of the Brief (`brief.py:_external`, lines 445–449,
direction `out`); the digest every writer prompt carries says `External systems: task.created, task.deleted,
task.updated`. That primes "publishes" on every page.

Rule Y7 (context line, upstream):
- `context.py:_row`: for `messaging.producer` / `messaging.consumer` facts with `fn is None`, add the attribute
  `site=declaration (no publish call found)`; the writer then sees the distinction in block 2.
- `brief.py:_external`: skip producer/consumer facts with `fn is None` (a declaration is not a connection to an
  external queue). This also fixes the functional wiki's external-systems list, which shows the same three entries.
- `frame.py:85` outline purpose "endpoints, events and calls this component exposes or uses" can stay.

Reach: all three W (#3–5) in principle, but it is a hint to the model, not a guarantee. Risk: a real publish written at
module level (rare for producers; consumers registered at import time are real, so apply the consumer half only to
`brief._external`, or not at all). Size ~8 lines.

Rule Y7b (output check, optional): remove a sentence that has a publish verb (`publish|emit|produce|send`) and a
backticked topic whose every producer fact is declaration-only, unless the sentence has a negation (`no|not|never|
without|none`). Reach: #5 only (line 88); #3 and #4 name no topic. Risk: a correct sentence "declares `task.created`
but emits it nowhere" is protected by the negation guard; "the descriptor lists the events `task.created` it will
emit" would be removed (wrong-ish anyway). Size ~15 lines.

### 2c. Function attribution (`create_task_in_uow` "reconciles goal links")

Repository: `create_task_in_uow` (`public.py:390-445`) validates and adds; `create_task` calls it and then
`goal_public.reconcile_task_milestone` (`public.py:468-474`).

A code check would map a verb of a sentence whose subject is a backticked function `f` to functions named after that
verb (`reconciles` → `reconcile_*`) and require that `f` reaches one of them (`page_checks._reaches`, 3 hops). Measured
with the cheaper text form (verb stem must occur in `f`'s own body text): 62 sentences on the 15 pages start with a
known function; **15 are flagged, 1 is the real error (#7), 14 are correct sentences** (verbs such as calls, checks,
applies, loads, starts match function first-words like `check_*`, `apply_*`). Precision ≈ 7 %.

The call-graph form is worse: the run resolved 131 exact + 359 inferred calls against 1,421 unknown
(`stats.calls_unknown`), so "f does not reach g" is mostly missing edges. **No sound rule; keep as a known limit.**
Optional context aid (not a check): add the resolved callees to each block-4 excerpt header
(`<source label="…" calls="_validate_references, flush">`, ~10 tokens per symbol) so the writer can see that
`create_task_in_uow` does not call the reconcile function. Effect unmeasured.

### 2d. Unconditional claims about conditional actions

- #2 "Each authenticated request refreshes `last_seen_at`": the write is at `core/auth/dependencies.py:132`, nested in
  `if isinstance(idle_hours, int)…` → `if seen is not None` → `if now - seen > timedelta(seconds=300)`. A check
  "universal quantifier (each/every/always/all) + the cited line is nested under an `if`" is cheap to write but not
  sound: most code lines are under some `if`, and the quantifier is often right ("every request is authenticated").
  It could only raise an issue, not remove text. **No sound rule.**
- #8 "Fence validation does not raise.": the paragraph cites `public.py:226-229` etc.; the enclosing function
  `validate_export_fences` raises at line 225. Narrow rule: a sentence whose predicate is exactly `does not|doesn't|
  never raise|throw` with nothing after it, in a paragraph whose cited ranges lie in a function whose body contains
  `raise`/`throw` → remove. Sound for the bare unconditional form; reach 1 sentence on 15 pages. Low value (YAGNI
  unless it recurs).
- #1 (UI permission inversion) also belongs here: no code rule; the possible aid is rendering `ui.enable_condition`
  facts as "disabled when: …" in block 2 (unverified whether this fact was extracted for `task-list.tsx:184`).

---

## Q3. Vague items

### 3a. Meta sentences that escaped `strip_meta`

`page_checks.py:_META_SENT` matches `provided context`, `the context does/shows/…`, `already on this page`,
`this page cannot`, `as requested`, `not in the context`. Escaped (audit V list + grep of all 15 pages):

| Page:line | Text | Escaped because |
|---|---|---|
| architecture.md:25 | "This page describes how the system is divided …" | no pattern (and is the Purpose opener) |
| architecture.md:25 | "The `apps/web` root itself has no description in the provided material." | `provided material` |
| architecture.md:35 | "… covered on the Data and Persistence section of this page, and … covered in their own sections." | `section of this page` |
| architecture.md:95 | "The groups below follow the resource each endpoint serves." | lead-in, not meta |
| core-auth.md:94 | "… is the package entry file and declares no key symbols." | echoes the prompt's "key symbols:" |
| apps-web-goals.md:77 | "The module emits no events in the provided text." | `provided text` |
| apps-web-tasks.md:65 | "The provided source does not show this module emitting …" | `provided source` |
| modules-goals.md:46 | "… is a single line in the provided text." / "… no exported symbols that can be identified from the context." | `provided text`, `from the context` |
| configuration.md:26, :67 | "Two entries have no default in the context: `ERASURE_OWNER` …" / "The only explicit on/off switch in the context is `goals.enabled` …" | `in the context` (but carry facts) |
| key_flows.md:38 | "… because the provided contract table has more rows than are shown." | `provided contract table` |
| overview.md:22, :86, :114 | "The text provided for the `apps/web` root has no description, so this page does not describe …" / "The provided text does not name their consumers." / "… as shown in the provided code:" | `text provided`, `provided text/code`, `this page does not` |

Rule Y8 — add to `_META_SENT`:
```
(?<![\w-])provided (?:material|text|source|sources|code|contract table|information|excerpts?)\b
| \bthe text provided\b
| \bthis page (?:does not|doesn't)\b
| \bsections? of this page\b | \bcovered in (?:their|its) own sections?\b
| \bno (?:key|exported) symbols\b
```
and, only for sentences **without an inline code span**, `\b(?:in|from) the context\b(?! of\b)`.
Measured on the 15 pages: 12 sentences hit; 9 are pure meta (V); 3 are hedged but informative and would be lost
(apps-web-goals:77 "emits no events", apps-web-tasks:65 "does not show … emitting", overview:114 list lead-in); the
code-span guard keeps configuration:26/:67, which carry facts. `(?<![\w-])` keeps "user-provided text"; `(?! of)` keeps
"in the context of a request". Not proposed: dropping "This page describes/lists/introduces …" (4 pages open their
Purpose and Scope with it; it is the scope sentence the prompt asks for; author's call) and "below" lead-ins
(they introduce a table or diagram). Size: 1 regex edit + test lines.

### 3b. Duplicate sentences (architecture.md:27/41, 31/74)

Measured cause: architecture.md was written in section mode; 27, 31, 35 are in **Purpose and Scope** and repeat the
openers of Components (41), Dependencies (74) and Data and Persistence (167): `write.purpose` is given the first
paragraph of every section (`writer.py:write_page`, `firsts`) and copies sentences.

Offline scan of all 15 pages (sentences ≥ 8 words, outside code/tables/headings/Sources lines, citations stripped,
case and spaces normalised):

| Rule | Hits | True duplicates |
|---|---|---|
| exact | 3 units, all architecture.md (27→41 ×2, 31→74 ×1) | 3 / 3 |
| near, Jaccard ≥ 0.7 | 2 more (architecture 35/167; core-auth 32/70 = Purpose vs body) | 2 / 2, but 27/41's last sentence (0.64) and 31/74's merged sentence (containment 0.89, Jaccard 0.31) are still missed |

Rule Y5 — `page_checks.py:drop_duplicate_sentences(md)`, called in `validate._clean` after `strip_meta`: exact
duplicates only (normalised as above, ≥ 8 words); when one copy is in "Purpose and Scope" and the other in a body
section, drop the Purpose copy (it is the derived one) unless that empties the Purpose section, else keep the first;
a paragraph left empty also loses its `Sources:` line. Safe: 0 false hits on 15 pages; short generic sentences are
excluded by the 8-word floor; tables and lists untouched. Near-duplicate removal is **not** proposed: it misses the
real cases anyway and starts eating the Purpose summaries that are meant to restate the body. Size ~25 lines + test.
Upstream alternative (prompt, model-dependent): tell `write.purpose` to summarise, not copy, the given first paragraphs.

---

## Ranked list

**Sound + cheap**
1. Y1 + Y2 + Y3: prompt cap in `Settings.B` (`prompt_max`, default 8,000), page mode only when the real page prompt
   ≤ B, evidence assembled with `room()`; separator margin in `_cut`. Guarantees write.page / write.section /
   write.purpose / plan.A ≤ cap; functional path unchanged. ~13 lines.
2. Y4: plan.B packed by real prompt size (tail-trim a single oversized page). ~12 lines.
3. Y6: dotted names with ≥ 3 segments must occur literally / as adjacent pairs / as a module path. Fixes W #6;
   measured 3 removals, all wrong, of 51 dotted spans. ~15 lines. (Y6b: hide model-made fact keys in block-2 rows.)
4. Y5: exact duplicate sentence drop (Purpose copy goes first). 3 units, 0 false. ~25 lines.
5. Y8: meta patterns. 12 hits: 9 V removed, 3 hedged sentences lost. 1 regex.
6. Y7: declaration-only producer facts marked in block 2 and left out of the Brief's external systems. Upstream for
   W #3–5 (hint, not a guarantee); also corrects the functional external-systems list. ~8 lines.

**Sound + larger / low reach**
7. Y7b: output check on publish claims naming a declaration-only topic (negation guard). Reach W #5 only. ~15 lines.
8. Bare "does not raise" vs a `raise` in the cited function (W #8). Reach 1. Skip unless it recurs.
9. Callees in block-4 excerpt headers (aid for W #7); unmeasured, adds ~10 tokens per symbol.

**No sound rule (known limits)**
- W #7 function attribution: verb↔function-name check measured 1 true of 15 flags; call graph has 1,421 unresolved
  calls against 490 resolved.
- W #2 conditional action stated as unconditional; W #1 enable/disable polarity in UI code.
- Near-duplicate sentence removal; dropping "This page describes …" openers.
