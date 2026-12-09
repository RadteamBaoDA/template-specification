# Companion — Code Wiki: System Brief and Functional Wiki Algorithms

| Field | Value |
|---|---|
| Document ID | SPEC-CWIKI-001-FA |
| Version | 1.0, aligned with SPEC-CWIKI-001 v1.6 (2026-12-09) |
| Audience | Implementation agents and engineers |
| Normative for | SPEC-CWIKI-001 §8 (profile `functional@1`), §9 steps S3b, S4b, S5b, S5c |
| Reads with | `2026-12-09-code-wiki-design.en.md` (main spec), `2026-12-09-code-wiki-skill-packs.en.md` (packs, fact kinds) |

---

## 0. Purpose, inputs, terms

**Purpose.** Two additions to the main pipeline, both working from code only, with no maintainer:

1. **System Brief** (S5b): one evidence-backed model of the system (actors, capabilities, entities, external systems, key flows, open questions) built before any page is planned. Every later LLM call sees its digest.
2. **Functional wiki** (profile `functional@1`): pages for PM, PO, BA and testers in the chain **UI → use case → behavior**: screens, use cases, business rules, entity lifecycles, permissions, test scenarios.

**Design rule for both.** Structure is decided by code from facts; the LLM only names and phrases what code selected, and code verifies what the LLM returns. A human is never required and never blocks a run (D-34).

**Inputs** (all exist after S1–S5 of the main spec): graph (`g_node`, `g_edge`), facts (companion §3), links and `flow` facts (FR-FACT-40..42), components, summaries (FR-GEN-10..14), settings guidance.

**Terms.**

| Term | Meaning |
|---|---|
| Entry | a point where an actor starts behavior: a `ui.action` with a handler, a provided endpoint not called by any UI of the workspace, a scheduled job, a message consumer, an ISR or task, a CLI command |
| Reach of an entry | the functions reachable from its handler over `calls` edges with confidence ≥ `inferred`, depth ≤ `flows.max_depth` (6) |
| Effect | what a function does to stored data or the outside: `data.effect`, `notify.send`, `messaging.producer`, consumed contract |
| Write entry | an entry whose reach has an effect with `op ∈ {create, update, delete}`, a `notify.send`, a produced message, or a non-GET consumed contract |
| Capability | a group of entries serving one business area (e.g. order management) |
| Confidence | `confirmed`, `inferred`, `unknown` (§3.6) |

New pipeline steps and where they run:

| Step | Job | LLM | Output |
|---|---|---|---|
| S3b Signals | inside `repo.facts` | – | new fact kinds (§1) |
| S4b Labels | inside `run.link` | – | `biz.label` facts (§2) |
| S5b Brief | `repo.brief` (after `repo.rollup`) | summarizer role | `brief` record (§3) |
| S5c Functional model | `repo.functional` (after `repo.brief`, only when profile `functional` is enabled) | summarizer role | `fn.*` facts (§4) |
| S6–S10 | per enabled profile | as main spec | pages of each profile |

---

## 1. Signals: new fact kinds (S3b)

All are produced by pack extractors (`ts-query`, `graph-query`, `builtin:`), carry evidence, and are deterministic (FR-FACT-03). They are core kinds: any pack may emit them.

| Kind | Key | Attrs | Sources (examples) |
|---|---|---|---|
| `ui.text` | `file:key` or `file:line` | `text`, `lang?`, `key?`, `role` (`label`, `title`, `menu`, `button`, `placeholder`, `tooltip`, `message`), `target?` (fact key of a screen, field or action) | i18n resources (`*.resx`, `messages*.properties`, `i18n/*.json`, `*.po`, `strings.xml`, `.rc` STRINGTABLE); text nodes and attributes in templates (`placeholder`, `title`, `aria-label`, `Text=`, `Content=`, `Caption`); key references (`'ORDER.APPROVE' \| translate`, `Resources.ApproveOrder`) bind a key to its target |
| `ui.message` | node id of the call or throw | `text` or `key`, `severity` (`error`, `warning`, `info`, `success`), `in` (function node id) | exception messages thrown in code, `MessageBox.Show`, toast/snackbar/alert calls, validation `message=`, `ModelState.AddModelError`, `errors.rejectValue` |
| `rule.validation` | `target#constraint` | `target` (field, parameter or entity attribute), `constraint` (`required`, `min`, `max`, `min_length`, `max_length`, `pattern`, `range`, `email`, `unique`, `custom`), `value?`, `message?`, `layer` (`ui`, `api`, `domain`, `db`) | Bean Validation, DataAnnotations, FluentValidation, Angular `Validators`, class-validator, Joi/Zod/Yup schemas, DDL and migrations (`NOT NULL`, `CHECK`, `UNIQUE`, column length) |
| `rule.guard` | node id of the condition | `condition_text` (≤ 200 chars), `negated` (bool), `outcome` (`throw`, `return_error`, `redirect`, `message`), `message?`, `exception_type?`, `in`, `subjects[]` (symbols in the condition) | `if (<cond>) throw …`, `if (<cond>) return <error>`, `Assert`/`require`/`Guard.Against…`/`Objects.requireNonNull`; at most 20 per function |
| `rule.state_transition` | `entity.field:to@node` | `entity`, `field`, `from[]?`, `to`, `in`, `guards[]` (keys of `rule.guard`) | assignment or setter with an enum constant or literal on a field whose type is an enum or whose name matches the status pattern (`status\|state\|stage\|phase`, pack-configurable); SQL `UPDATE t SET status='X' WHERE status='Y'` |
| `rule.calculation` | node id | `target` (entity or DTO field), `expression_text` (≤ 200 chars), `in` | assignment whose right side has arithmetic and whose left side is an entity/DTO field; at most 10 per function |
| `auth.role` | role name | `source` (enum, constant, config, seed data) | role enums and constants, security config, seed SQL |
| `auth.permission` | `subject→object` | `subject` (role, authority or policy), `object` (fact key of screen, action, endpoint or method node), `source` (`annotation`, `guard`, `config`, `template`), `layer` (`ui`, `api`) | `@PreAuthorize/@Secured/@RolesAllowed`, `[Authorize(Roles=…)]`, route guards with `data.roles`, template conditions (`*ngIf="hasRole('X')"`), security config matchers, `if (User.IsInRole(…)) btn.Visible = …` |
| `ui.enable_condition` | `screen#action` | `condition_text`, `kind` (`enabled`, `visible`) | `[disabled]="…"`, `*ngIf` on a button, `btn.Enabled = …` |
| `data.effect` | `function node:entity:op` | `entity`, `op` (`create`, `read`, `update`, `delete`), `via` | calls to repository/DAO/ORM methods by framework rules (Spring Data name prefixes, EF `Add/Update/Remove`, TypeORM/Prisma/Sequelize/GORM methods), SQL verb in `data.query` |
| `data.column` | `table.column` | `type`, `nullable`, `default?`, `comment?` | DDL, migrations, ORM column mappings |
| `notify.send` | node id | `channel` (`email`, `sms`, `push`, `webhook`), `template?`, `in` | mail/SMS/push client calls |
| `test.case` | `file:name` | `name`, `suite`, `kind` (`unit`, `integration`, `e2e`), `given?`, `when?`, `then?`, `targets[]` (function nodes called from the test, or routes visited) | JUnit/xUnit/NUnit/Jest/Jasmine/Mocha/Go/pytest names and display names, Gherkin scenarios, Cypress/Playwright `visit`/`goto` |
| `doc.existing` | path | `kind` (`readme`, `docs`, `openapi`, `changelog`, `adr`), `title`, `headings[]` | `README*`, `docs/**`, `*.md`, OpenAPI/Swagger files |

Rules:

- FA-SIG-01. `rule.guard`, `rule.state_transition`, `rule.calculation` and `ui.message` are extracted only in functions inside the reach of at least one entry (bounds cost and noise).
- FA-SIG-02. `from` of a transition is inferred in the same function, in this order: (1) an enclosing `if`/`switch` branch that compares the same field with constants → those constants; (2) a preceding guard that rejects when the field **differs** from constants (`if (s != PENDING) throw`) → those constants; (3) a preceding guard that rejects when the field **equals** constants → all enum values minus those; (4) SQL `WHERE field = 'Y'` → `Y`; (5) otherwise `from` is absent (any state, reported as unknown).
- FA-SIG-03. `test.case` facts are extracted from test files even though tests stay excluded from summaries (FR-GEN-13). Test names are split into words (camel case, snake case, `should…When…`, `given…when…then…`).
- FA-SIG-04. `doc.existing` text is evidence of the lowest priority and is never copied into pages as fact. Two code checks compare it with facts: endpoints in an OpenAPI file vs `contract.http.provides`, and stack names in the README vs detection; differences become `doc_conflict` unknowns (§3.5).

---

## 2. Business labels (S4b, code only)

Goal: give every node on a flow a business name without asking anyone, by moving user-visible wording along the flows.

- FA-LBL-01. Label sources and base weights:

| Source | Weight | Attached to |
|---|---|---|
| `ui.text` with role `button`/`menu` bound to an action; role `title` bound to a screen | 1.0 | the action / screen |
| `ui.field.label` or bound `ui.text` | 1.0 | the field |
| `data.column.comment`, table comment | 0.9 | the column / entity |
| `ui.message` text | 0.7 | the guard or function that raises it |
| `test.case` name words | 0.6 | its targets |
| `doc.existing` heading whose words match the node name (Jaccard ≥ 0.5) | 0.4 | the node |
| identifier words (split camel/snake case) | 0.3 | the node itself (always present, fallback) |

- FA-LBL-02. Two label classes. **Operation labels** (from actions, menu items, test names) describe what is done. **Thing labels** (from screen titles, field labels, column comments) describe what something is. Operation labels attach to functions, endpoints and jobs; thing labels attach to entities, columns, DTO fields and screens.
- FA-LBL-03. Propagation along edges, weight multiplied by 0.7 per hop, at most 4 hops:
  - operation labels: action → handler → FE→BE link → endpoint handler → the functions on the flow path;
  - thing labels: field → (binding) → DTO property → (same normalized name, or mapper assignment) → entity attribute → column; screen title → the entity most used by the screen's entries.
- FA-LBL-04. A node reached by the same label through several paths gets score `1 − Π(1 − wᵢ)`. A function reached by operation labels of more than 5 distinct entries (of any kind, read or write) is shared code: it keeps only its identifier label.
- FA-LBL-05. Output: one `biz.label` fact per node, `labels[]` = top 3 `{text, lang, class, score, from[]}` (ties by text). Labels stay in their source language; translation to `wiki.language` happens when the Brief names things (§3.3). Preferred language order when one key has several: `wiki.language`, the default locale file, any.

---

## 3. System Brief (S5b)

### 3.1 Record

```json
{
  "purpose":  {"text": "", "confidence": "", "evidence": []},
  "domain":   {"text": "", "confidence": "", "evidence": []},
  "actors":   [{"id": "", "name": "", "kind": "human|system|timer|device", "roles": [], "confidence": "", "evidence": []}],
  "capabilities": [{"id": "", "code": "ORD", "name": "", "description": "", "actors": [], "entries": [], "screens": [],
                    "entities": [], "key_flows": [], "confidence": "", "evidence": []}],
  "entities": [{"id": "", "name": "", "business_name": "", "description": "", "states": [], "confidence": "", "evidence": []}],
  "external_systems": [{"id": "", "name": "", "kind": "http|db|queue|file|mail|other", "direction": "in|out|both",
                        "contracts": [], "confidence": "", "evidence": []}],
  "deployment_units": [], "stack": [],
  "glossary": [{"term": "", "meaning": "", "source": "", "confidence": ""}],
  "unknowns": [{"id": "", "kind": "", "subject": "", "question": "", "impact": 0, "status": "open|resolved|report_only",
                "answer": null, "evidence": []}]
}
```

`evidence` holds fact keys and/or `{path, start, end}` ranges. An item without evidence is not stored.

### 3.2 Skeleton (code)

- FA-BRF-01. **Actors.** One `human` actor per `auth.role`; if screens exist and no role exists, one actor "User". One `system` actor per repo of the workspace that consumes this repo's contracts, plus "External client" when a provided contract has no consumer in the workspace and no UI caller. One `timer` actor when `job.scheduled` facts exist. One `device` actor per `embedded.peripheral` that raises an ISR.
- FA-BRF-02. **Entries.** Collect all entries (§0). For each: reach, effects, write flag, entities touched with weight (write = 2, read = 1), screen (for actions), labels.
- FA-BRF-03. **Capabilities** by primary-entity grouping:
  1. Primary entity of an entry = the touched entity with the highest weight; ties → the entity whose label words overlap the entry's label most; then alphabetical.
  2. Entries without an entity take the primary entity of the majority of entries on the same screen; if still none, they group by the first two segments of their route or path, else by component.
  3. Entities linked by composition (`relations` with cascade or an owning foreign key, e.g. order → order item) merge into the owner's group.
  4. A group with one entry merges into the group with the highest similarity `0.5·J(entities) + 0.3·J(label words) + 0.2·J(components of reach)` when that similarity ≥ 0.3; otherwise it goes to the group "Other".
  5. A group with more than 12 write entries is split by screen.
  6. Between 3 and 25 capabilities per repo: above 25, the smallest groups merge by the same similarity; below 3 nothing is forced.
  7. Capability id = hash of its primary entity key (or its route prefix); `code` = 3–4 upper-case letters from the primary entity name, made unique.
- FA-BRF-04. **Entities** = `data.entity` facts ordered by the number of entries touching them; `states` from the enum of the status field and `rule.state_transition` facts.
- FA-BRF-05. **External systems** = consumed contracts without a provider in the workspace, grouped by base-URL config key or host; data stores from datasource config; brokers from messaging facts; mail/SMS from `notify.send`. Name = host, config key or broker name.
- FA-BRF-06. **Key flows** = per capability the top 3 `flow` facts by (write entry first, label score, path length).
- FA-BRF-07. `deployment_units` and `stack` are copied from build units, entry points and the preset.

### 3.3 Naming (LLM, with consensus)

- FA-BRF-10. One call per capability, per vote. Input, numbered so that the model can refer to items: `[E1…En]` = its entries with their labels, its entities with labels, up to 20 `ui.text` of its screens, up to 10 test names targeting it, the `purpose` of its main components, matching `doc.existing` headings. Output JSON: `name` (≤ 60 chars, in `wiki.language`), `description` (≤ 400 chars; every sentence ends with at least one reference `[En]`), `actors[]` (ids from the given list).
- FA-BRF-11. `brief.consensus_votes` (3) votes per capability at temperature 0.2, each with the evidence list rotated by one third and one of three fixed prompt phrasings.
- FA-BRF-12. Consensus by code:
  - `name`: word-set Jaccard between each pair of votes; the vote with the highest mean similarity (the medoid) wins when that mean ≥ 0.4. Otherwise the name falls back to the top thing label of the primary entity, and an unknown `capability_naming` is recorded.
  - `description`: the medoid vote's description. A sentence is kept only if it has a valid reference. It is `confirmed` when every referenced item is an `exact` fact and at least one other vote has a sentence citing one of the same items; else `inferred`.
  - `actors`: ids named by ≥ 2 votes; plus all actors that code found through `auth.permission`.
- FA-BRF-13. Entities: 15 per call, output `business_name` and a one-sentence `description` with references; `business_name` = the value given by ≥ 2 votes after normalization (case, accents, plural), else the top thing label.
- FA-BRF-14. Purpose and domain: one call per vote from the capability names and descriptions, the repo summary, `guidance.notes` and matching doc headings; same medoid rule; sentences must reference capabilities or facts.
- FA-BRF-15. Glossary. Candidates: abbreviations and short tokens (≤ 4 letters, or all upper case) that occur in ≥ 5 identifiers across ≥ 2 files, plus user and pack glossary terms. Each candidate goes to the LLM with the labels, comments and column comments found next to it (20 terms per call); the expansion given by ≥ 2 votes wins; otherwise an unknown `abbreviation` is recorded. User glossary entries are copied, never re-derived.

### 3.4 Verification (code)

- FA-BRF-20. Every referenced item must exist; a sentence with an invalid reference is removed.
- FA-BRF-21. Technology claims: a sentence naming a technology from the pack catalogue (e.g. Kafka, Redis, Oracle) is kept only if a fact of the kinds the pack maps to that technology exists (`claims:` table in the pack); else removed.
- FA-BRF-22. A number in a sentence must equal a count code can compute from the referenced items; else the sentence is removed.
- FA-BRF-23. "Capability C uses component/entity X" must hold in the reach or effects of C's entries; else removed.
- FA-BRF-24. Removed sentences are counted in the run report (`brief.removed_sentences`).

### 3.5 Open questions and self-resolution

- FA-BRF-30. Code lists unknowns:

| Kind | Raised when | Evidence retrieved by code | Mode |
|---|---|---|---|
| `unresolved_contract` | a consumed contract has no provider and its URL or topic comes from a config key or variable | config facts for the key, env/compose/Kubernetes/Helm files, BM25 over the redacted code for the variable name | LLM |
| `component_purpose` | a component summary is degraded, or the component has a generic name (`util`, `common`, `helper`, `misc`, `core`, `base`, `shared`) and ≥ 10 files | its top 10 callers by fan-in, tests targeting it, labels on its nodes | LLM |
| `entity_meaning` | an entity has no label with score ≥ 0.5 | its columns and comments, fields bound to it, messages mentioning it | LLM |
| `abbreviation` | no majority in FA-BRF-15 | labels and comments next to its uses | LLM |
| `capability_naming` | no consensus in FA-BRF-12 | all labels of the capability | LLM (single vote with quote) |
| `orphan_entry` | a write entry has no label above 0.3 and no entity | its handler body and callers | LLM |
| `state_gap` | an enum value of a status field has no transition into it, or a transition has no `from` | – | report only |
| `ui_only_permission` | an action is restricted by role in the UI but its endpoint has no `auth.permission` | – | report only |
| `rule_inconsistency` | the same target has different constraint values in different layers (§4.3) | – | report only |
| `doc_conflict` | FA-SIG-04 | – | report only |
| `truncated_flow` | a flow stopped at `flows.max_depth` or at an unresolved dynamic call inside a write entry | – | report only |

- FA-BRF-31. `impact` = number of capabilities, use cases and pages that reference the subject. LLM-mode unknowns are processed by descending impact, at most `brief.max_questions` (20) per repo; the rest stay `open`.
- FA-BRF-32. One call per question: the question, the excerpts (each labelled) and the instruction to answer only from them. Output `{answer, quote, label}`. Code checks that `quote` occurs verbatim (whitespace-normalized) in the excerpt with that label. Found → `resolved`, the answer is stored with confidence `inferred` and its evidence; not found, or the answer is "not in the excerpts" → stays `open`.
- FA-BRF-33. Open and report-only unknowns are written into the wiki ("Open questions" sections, §5) and exposed as the **exception queue**: the 10 open unknowns with the highest impact (`GET …/brief/questions`). An answer posted by a person is stored as guidance, applied in the next run with confidence `confirmed` and source `human`. `brief.review` (default `off`) makes a run wait after S5b only when an admin turns it on.

### 3.6 Confidence

| Level | Assigned when | Wording in pages |
|---|---|---|
| `confirmed` | the item is computed from `exact` facts only; or its label score ≥ 0.8 from `ui.text` or a column comment; or a person answered | plain statement |
| `inferred` | named by LLM consensus; label score 0.5–0.8; a resolved unknown; any `inferred` fact or edge involved | "appears to", "based on naming" (profile wording table per language) |
| `unknown` | everything else | stated as not determined from code, listed under Open questions |

### 3.7 Stability across runs

- FA-BRF-40. Item ids are stable (FA-BRF-03, step 7); a capability of the new run matches a previous one when the Jaccard of their entry keys ≥ 0.6, and then keeps the previous id, code and name unless the new consensus name wins with mean similarity ≥ 0.7 (avoids renaming on every run).
- FA-BRF-41. Feedback lowers confidence in the next run: a capability whose L2 probes failed (accuracy < 0.5), or with a reader flag on its pages, becomes `inferred` and gets an unknown of its kind.

### 3.8 Digest

- FA-BRF-50. The digest (≤ 1,500 tokens) = purpose, domain, actors, capabilities (name + first sentence), entity business names, external systems, count of open unknowns. It is placed in the `<shared>` part of every planner and writer prompt of every profile (FR-GEN-42, FR-GEN-71). When the digest exceeds the limit, capabilities are cut by ascending number of entries.

---

## 4. Functional model (S5c)

Derived by code from facts and the Brief; stored as facts of pack `core`: `fn.use_case`, `fn.rule`, `fn.state_machine`, `fn.permission_matrix`, `fn.screen_spec`, `fn.test_scenario`.

### 4.1 Use cases

- FA-UC-01. Candidates from entries:

| Entry | Use case |
|---|---|
| write entry from a UI action | one **command** use case per handler (several actions calling the same handler become triggers of one use case) |
| read-only actions of one screen (search, filter, sort, page, open detail) | one **query** use case per screen ("View/Search <entity>") |
| create and update through the same form | two use cases (rules differ) |
| endpoint without a UI caller | one use case, actor = system client |
| scheduled job / message consumer / ISR or task | one use case, actor = timer / producing system / device |

- FA-UC-02. Id `UC-<capability code>-<nn>`, numbered by handler qualified name within the capability; an alias table keeps the id of a handler across runs.
- FA-UC-03. Fields computed by code:

| Field | Rule |
|---|---|
| `actors` | subjects of `auth.permission` on the action, its screen, its endpoint or handler (class-level permissions apply to methods); none → "Any authenticated user" when a global authentication filter fact exists, else "User (not determined)" |
| `trigger` | screen + action label (or endpoint, cron expression, topic, interrupt) |
| `inputs` | `ui.field` facts of the form the action submits; for endpoints the request DTO fields |
| `preconditions` | (1) the permission; (2) the screen is reachable: shortest navigation path from a menu or root route (BFS over `ui.navigation`); (3) state: `from` values of the transitions in reach, and guards whose subjects include a status field; (4) `ui.enable_condition` of the action |
| `main_flow` | FA-UC-04 |
| `exceptions` | FA-UC-05 |
| `postconditions` | write effects, state transitions, `notify.send`, produced messages, calls to external systems with a non-GET method |
| `rules` | ids of `fn.rule` facts whose source facts lie in reach |
| `confidence` | `confirmed` when every step comes from `exact` facts and edges; `inferred` when any is `inferred`; a `truncated_flow` unknown adds the note "flow may be incomplete" |

- FA-UC-04. Main flow by a fixed step grammar. Code walks the reach from the handler in depth-first order, visiting calls in source line order, and emits a step for each significant event; all other calls are skipped:

| # | Step type | Emitted for | Slots |
|---|---|---|---|
| 1 | `actor_action` | the trigger | actor, action label, screen, inputs |
| 2 | `validate_input` | `rule.validation` of layer `ui` or `api` on the inputs | rule ids |
| 3 | `check` | a `rule.guard` on the success path (the flow continues when it does not fire) | guard key, subjects |
| 4 | `read` | `data.effect` read of an entity other than the primary one | entity |
| 5 | `calculate` | `rule.calculation` | target, rule id |
| 6 | `write` | `data.effect` create/update/delete | entity, op |
| 7 | `transition` | `rule.state_transition` | entity, from, to |
| 8 | `notify` / `publish` / `call_external` | `notify.send` / `messaging.producer` / consumed contract | channel or topic or system |
| 9 | `result` | navigation after success and a `ui.message` of severity `success` or `info` | target screen, message |

  Adjacent steps of the same type merge (one `write` step for order and order items). At most 12 steps; beyond that, `check` steps merge into one "System checks N conditions (see rules)". Every step keeps its evidence ranges and source fact keys.
- FA-UC-05. Exceptions: one per `rule.guard` and per `rule.validation` with a message in reach; one for permission denial when `auth.permission` exists; one per `catch` block or client error handler that shows a `ui.message` of severity `error`. Each has `condition` (the guard or rule), `outcome` (message text, redirect, error code) and "no data is changed" when the guard precedes every write step. Validations on the same field merge. At most 15 per use case; the rest is a count with a link to the rule catalogue.
- FA-UC-06. Phrasing (LLM, one call per use case, input ≤ 4,000 tokens, output ≤ 1,000). Input: the Brief digest, the use case JSON with numbered steps and exceptions, labels of every slot, and for each `check`/exception the condition text with ±5 source lines. Output JSON: `title` (verb + object), `goal` (one sentence), and one sentence per step id and exception id, in `wiki.language`, business wording, no identifiers.
- FA-UC-07. Step lock (code): the output must contain exactly the given step and exception ids, each once, in the given order. A missing, extra or reordered id rejects the whole output; after one retry the page uses template sentences built by code from the slots (per-language templates per step type). The LLM never adds, removes or reorders behavior.
- FA-UC-08. Slot check (code): numbers, quoted message texts, state names and role names in a sentence must be those of its step's slots; a sentence that fails is replaced by its template sentence.

### 4.2 Screen specifications

- FA-SCR-01. One `fn.screen_spec` per `ui.screen`, built by code: purpose (LLM, one sentence from title, labels, entries); fields table (label, control type, required, rule ids, default, bound entity attribute with its business name); actions table (label, use case id, enable condition); navigation in and out; messages the screen can show; wireframe (FR-FACT-31) when layout facts exist.

### 4.3 Business rules

- FA-RUL-01. `fn.rule` = merged `rule.validation`, `rule.guard`, `rule.state_transition`, `rule.calculation`. Merge keys: validations by normalized `(target, constraint)` across layers, where a UI field, its DTO property, the entity attribute and the column are one target (binding chain of FA-LBL-03); guards by normalized condition text + message; transitions by `(entity, field, from, to)`.
- FA-RUL-02. A merged validation records `enforced_at[]` (layers). Different values for the same constraint in different layers (UI max length 50, column length 30), or a rule present in the UI but in no server layer, create a `rule_inconsistency` unknown and an "Inconsistency" flag in the catalogue.
- FA-RUL-03. Id `BR-<capability code>-<nn>`; the capability is that of the target's entity, or `GEN` when the rule belongs to several.
- FA-RUL-04. Statements. Standard constraints use per-language templates filled by code ("<label> is required", "<label> must be at most {value} characters"). Guards and calculations are phrased by the LLM in batches of 20, each with its condition text, ±5 source lines, subject labels and message; output one sentence per rule id; the slot check of FA-UC-08 applies; a rejected sentence falls back to "Condition: `<condition_text>`" shown in the traceability column.
- FA-RUL-05. Rule class: `validation`, `authorization` (guards whose subjects are roles or the current user), `state`, `calculation`, `integrity` (layer `db` only).

### 4.4 Entity lifecycles

- FA-STM-01. One `fn.state_machine` per (entity, status field): states = all values of the enum (or all literals seen); transitions from `rule.state_transition`, each labelled with the use case titles that perform it; initial state = field default, constructor assignment or column default; final states = states without outgoing transitions.
- FA-STM-02. Rendered by code as `stateDiagram-v2`; a transition without `from` is drawn from a `[any]` pseudo-state; values with no incoming transition are listed under "No transition found in code".

### 4.5 Permission matrix

- FA-PRM-01. `fn.permission_matrix`: rows = roles, columns = use cases grouped by capability; a cell is "allowed" when an `auth.permission` grants the role on the use case's action, screen, endpoint or handler. Screen-level and class-level permissions inherit downward. A cell is marked "UI only" when the grant or restriction exists only in layer `ui` (`ui_only_permission`).
- FA-PRM-02. When no `auth.*` fact exists, the matrix is replaced by the statement "No role restriction found in code".

### 4.6 Test scenarios

- FA-TST-01. `fn.test_scenario` per use case, generated by code:

| Id | Scenario | Expected result |
|---|---|---|
| `TS-<UC>-01` | main flow | postconditions and the success message |
| one per exception | the condition holds | the outcome; no data change when the guard precedes the writes |
| boundary set per numeric or length validation | values at `min−1`, `min`, `max`, `max+1` (one table) | rejected / accepted |
| one per role without permission | actor lacks the permission | denied or action not visible |
| one per state outside `from` | entity in another state | rejected with the guard's message |

  At most 30 per use case (boundary sets count as one).
- FA-TST-02. Existing coverage: `test.case` facts whose targets intersect the use case's handler or reach are listed. A scenario is "likely covered" when a listed test's name words overlap the scenario's condition or message words with Jaccard ≥ 0.5, else "no matching test found". The page states that coverage is estimated from names.
- FA-TST-03. Scenario titles and steps use the same per-language templates as FA-UC-07; no LLM call is needed.

---

## 5. Profile `functional@1`

- FA-PRF-01. Enabled per workspace by `wiki.profiles: [wiki, functional]` (default `[wiki]`). Profiles share S1–S5c results; planning, writing, validation, publishing and evaluation run per profile; pages are stored with their profile and each profile has its own tree and publication pointer scope.
- FA-PRF-02. Document types:

| # | Document | Scope | Page key | Built from | LLM writes |
|---|---|---|---|---|---|
| 1 | System Overview | repo | `fn-overview` | Brief | narrative from the digest |
| 2 | Actors and Permissions | repo | `fn-actors` | actors, permission matrix | one paragraph per actor |
| 3 | Feature | capability | `fn-feature--<cap id>` | capability, its use cases, screens, entities | description, how the parts fit |
| 4 | Use Case | command use case | `fn-uc--<uc id>` | `fn.use_case` | FA-UC-06 output, nothing else |
| 5 | Screen Specification | screen | `fn-screen--<screen key>` | `fn.screen_spec` | purpose and usage notes |
| 6 | Business Rules Catalogue | capability | `fn-rules--<cap id>` | `fn.rule` | nothing (statements already phrased) |
| 7 | Entity Lifecycle | entity with a state machine | `fn-lifecycle--<entity>` | `fn.state_machine` | one paragraph per state |
| 8 | Jobs, Notifications and Integrations | repo | `fn-background` | jobs, consumers, `notify.send`, external systems | business description of each |
| 9 | Test Scenarios | capability | `fn-tests--<cap id>` | `fn.test_scenario` | nothing |
| 10 | Business Glossary | repo | `fn-glossary` | Brief glossary, thing labels | nothing beyond FA-BRF-15 |
| 11 | Open Questions | repo | `fn-open-questions` | unknowns | nothing |

- FA-PRF-03. Depth. `comprehensive`: one page per command use case (at most `functional.max_use_case_pages`, 150; beyond that, the use cases with the fewest steps stay as sections of their Feature page), one page per screen (at most 80, then grouped by capability). `concise`: use cases and screens are sections of the Feature page; no separate pages. Query use cases are always a table on the Feature page. `functional.max_pages` (250) caps the profile.
- FA-PRF-04. Outlines (required H2):
  - Use Case: Summary (id, goal, actors, trigger, confidence) · Preconditions · Main Flow · Alternative and Exception Flows · Postconditions · Business Rules · Screens · Test Scenarios (links) · Open Questions (when any) · Traceability.
  - Screen Specification: Purpose · Layout (wireframe when available) · Fields · Actions · Navigation · Messages · Traceability.
  - Feature: What it is for · Who uses it · Use Cases (table) · Screens (table) · Data · Rules (link) · Open Questions.
- FA-PRF-05. Writing rules, added to FR-GEN-40:
  1. Business wording; the body has no code identifiers, file paths or framework names. They appear only in the **Traceability** section, as a table `item → code location` with citations.
  2. Every paragraph, table row and step still has evidence; the publisher renders citations of this profile as collapsed "Evidence" links.
  3. Wording follows confidence (§3.6); every page with `inferred` or `unknown` content shows a confidence note at the top.
  4. Behavior comes only from the functional model: the writer does not add steps, rules, roles or states (FA-UC-07 for use cases; for other pages, validation removes sentences that name a role, state, rule id or use case id not in the page's context).
- FA-PRF-06. Code leak check (validation): outside Traceability, a token that equals a symbol name of the graph in camel case, snake case or dotted form (≥ 2 parts), or a path of the snapshot, is a leak; the sentence goes to section repair once, then the token is replaced by its top business label.
- FA-PRF-07. Repos without UI (services, embedded): document 5 (Screen Specification) is skipped; use cases come from endpoints, jobs, consumers, ISRs and tasks with system, timer or device actors; "screen" in outlines is replaced by "interface".
- FA-PRF-08. Context for these pages is mostly structured records, not code. Code excerpts are included only for conditions that need phrasing (±5 lines). Typical cost per repo with 40 screens and 120 use cases: ~120 use case calls (≤ 4K in, ≤ 1K out), ~10 rule batches, ~60 page calls; about 40–80% of the tokens of the developer wiki for the same repo.

---

## 6. Evaluation additions

- FA-EVAL-01. L0 coverage checks of the profile (as pack checks, `each_mentioned_in`): every `ui.screen` in a Screen Specification or Feature page; every write entry in a use case; every `fn.rule` in a catalogue; every `auth.role` on the Actors page; every `rule.state_transition` in a lifecycle; every open unknown on the Open Questions page.
- FA-EVAL-02. L1 by code (FR-EVAL-10): "role R can do U" against the matrix; "status goes from A to B" against transitions; "field F is required / at most N" against `fn.rule`; "message M is shown" against `ui.message` text.
- FA-EVAL-03. L2 probe templates (answer from facts): "Which roles can {use case}?" · "What happens when {exception condition}?" → message text · "Which states can {entity} move to from {state}?" · "Which screen is used to {use case}?" · "Is {field} required on {screen}?" · "What does {abbreviation} mean?".
- FA-EVAL-04. Brief metrics in the run report: items by confidence, `removed_sentences`, unknowns raised / resolved / open by kind, naming consensus rate, share of use cases with a `truncated_flow` note, share of sentences replaced by templates (FA-UC-07/08).

---

## 7. Settings, data, jobs, acceptance tests

**Settings** (workspace): `wiki.profiles` (string[], default `["wiki"]`), `brief.consensus_votes` (3; 1–5, odd), `brief.max_questions` (20; 0–50), `brief.review` (`off | on`, default `off`), `functional.max_use_case_pages` (150), `functional.max_pages` (250).

**Data.** `brief(run_id, repo_id, body JSONB, digest TEXT, stats JSONB, PRIMARY KEY(run_id, repo_id))`; `brief_alias(repo_id, item_kind, item_id, member_keys JSONB, name, last_run_id)`; `brief_question(id, repo_id, kind, subject, question, impact, status, answer, evidence JSONB, answered_by, run_id)`. The functional model uses the `fact` table (kinds `fn.*`, `biz.label`). `wiki_page` gets `profile` in its key.

**Jobs.** `repo.facts` (+S3b) → `run.link` (+S4b) → `repo.summarize` → `repo.rollup` → `repo.brief` (llm, timeout 30 min) → `repo.functional` (llm, 30 min; only with profile `functional`) → `repo.plan` per profile → pages. All calls of a step run in parallel within `parallel_requests`.

**API.** `GET /api/workspaces/{ws}/repos/{repo}/brief` (record), `GET …/brief/questions` (exception queue), `POST …/brief/questions/{id}/answer` (workspace admin; stored as guidance).

**Acceptance tests** (phase P1d):

| ID | Test |
|---|---|
| AC-70 | Labels: fixture button "Duyệt đơn" bound to an action gives that operation label to the endpoint handler and the service method on its flow; a helper reached from 6 actions keeps only its identifier label |
| AC-71 | Brief verification: a vote sentence "uses Kafka [E2]" with no messaging fact is removed and counted |
| AC-72 | Consensus: three unrelated names from the fake LLM give the fallback name and a `capability_naming` unknown; two matching votes give their name |
| AC-73 | Self-resolution: an `unresolved_contract` on `${payment.url}` is resolved from the compose file with a verified quote; an answer whose quote is not in the excerpts stays `open` |
| AC-74 | Use case: the "approve order" fixture yields actor `MANAGER`, precondition status `PENDING`, steps check stock → update order → transition `PENDING→APPROVED` → notify, exception "insufficient stock" with its message, postconditions |
| AC-75 | Step lock: an LLM output with an added step is rejected; after the retry the page uses template sentences; steps and order equal the model |
| AC-76 | Rules: a `required` rule on UI, API and DB merges into one rule with three layers; UI max length 50 vs column length 30 is flagged as an inconsistency |
| AC-77 | Lifecycle: the diagram edges equal the transition facts; an enum value without incoming transition is listed |
| AC-78 | Permissions: the matrix equals the `auth.permission` facts; a button hidden by role whose endpoint has no permission is marked "UI only" |
| AC-79 | Test scenarios: main, per-exception, boundary, role and state scenarios are generated; an existing test named `shouldRejectWhenStockEmpty` marks the matching scenario "likely covered" |
| AC-80 | Code leak: a body sentence containing `OrderService.approve` is repaired or replaced by the business label; Traceability keeps the identifier |
| AC-81 | A backend-only fixture yields use cases from endpoints and a scheduled job with system and timer actors and no Screen pages |
| AC-82 | Enabling `functional` on a repo already processed for `wiki` adds 0 summarizer calls for files and reuses the Brief |
| AC-83 | Two runs with the same inputs and a deterministic LLM give identical Brief ids, use case ids and rule ids; renaming one entry keeps the capability id |

---

## Appendix A. Experiment on deepwiki-open

**Goal.** Check the riskiest parts of §2–§5 on a real code base at low cost, before the module exists:

| # | Hypothesis | Measured by |
|---|---|---|
| H1 | Evidence gating + consensus give a correct Brief without a person | capability precision/recall against a golden list; number of ungrounded sentences removed |
| H2 | The use case grammar with step lock gives use case pages a BA can read and that match the code | step and exception accuracy against golden use cases; share of template fallbacks |
| H3 | The steps fit a small context | largest prompt and output in tokens per step; calls per file and per use case |

**What deepwiki-open lacks and the substitute for the experiment only.**

| Module needs | deepwiki-open has | Substitute |
|---|---|---|
| Code graph (calls) | none | per-file extraction: one LLM call per source file returns its functions with line ranges and the names they call; calls are resolved by unique name inside the repo (ambiguous names dropped) |
| Pack extractors for §1 facts | none | the same per-file call also returns the §1 facts as JSON with `{start, end, quote}`; code keeps a fact only when its quote occurs (whitespace-normalized) in the file within `start−3 … end+3` (quote grounding). i18n files, test names and route tables are parsed by plain code where trivial |
| Linker, flows | none | BFS over the resolved calls from each entry, depth ≤ 6 |
| Summaries | none | the per-file call also returns `purpose` (FR-GEN-10 shape); component = directory |
| Queue, PostgreSQL | task registry in memory | results kept in the existing wiki cache JSON next to the pages (`brief`, `functional_model`) |

**Scope.** New wiki type `functional` next to `comprehensive` / `concise` in the wiki task request. New package `api/services/wiki/understanding/` with: signal extraction (per-file call + quote grounding), label propagation (§2), Brief (§3.2–3.6, unknown resolution limited to `unresolved_contract`, `component_purpose`, `capability_naming`), functional model (§4.1, 4.3, 4.4, 4.5, 4.6), functional page generation (§5 documents 1, 3, 4, 6, 7, 9, 11) built from the model without RAG, with step lock and slot check. Task states gain `UNDERSTANDING` before `DETERMINING_STRUCTURE`; for type `functional` the structure is built by code from the model. Existing types keep working unchanged.

**Out of scope for the experiment:** PostgreSQL, OpenSearch, packs, redaction, the queue, L1 judging, cross-run stability, Screen Specification wireframes.

**Test repos.** (1) A fixture app written for the test (about 20 files: an Angular-style UI with an i18n file, a Spring-style backend, a SQL migration, unit tests) implementing "create order" and "approve order" with roles, a stock guard, status transitions and a notification, plus a golden file listing the expected capabilities, use cases, steps, exceptions, rules and transitions. (2) deepwiki-open itself (Next.js UI + FastAPI), as a real repo without a golden file, read by a person.

**Checks.** Unit tests with a deterministic fake LLM for AC-70, 71, 72, 73, 74, 75, 76, 77, 78, 79, 80, 83 at experiment scale. One end-to-end run on the fixture with the configured generator model, reporting H1–H3 measures and the page output. Expected: capability recall and precision ≥ 0.8 on the fixture; every golden step and exception present; no page sentence without evidence; largest prompt ≤ 8K tokens.

**Constraints.** The local clone has uncommitted user changes (`api/chat/_stream.py`, `api/clients/anthropic.py`, `api/config/embedder.json`, `api/config/generator.json`, `api/rag/pipeline.py`, `tests/test_token_budget_embeddings.py`): they must not be reverted or overwritten, and nothing is committed in that clone.
