# Companion — Code Wiki: System Brief and Functional Wiki Algorithms

| Field | Value |
|---|---|
| Document ID | SPEC-CWIKI-001-FA |
| Version | 1.4, aligned with SPEC-CWIKI-001 v1.6 (2026-12-11). Change note 1.4, final round (audit round 14 and wave X11: FA-RUL-26 qualifier kept, FA-RUL-27 try/except-raises form, FA-UC-38 condition-check step names the rule; Q-FA-11 partly resolved, BR-GOA-91 resolved, Q-FA-16 added, Q-FA-10 and FA-RUL-23 updated; AC-178..AC-180; the round 14 row in Appendix A.4). Change note 1.4, closing (audit round 13 and waves X9, X10, X10b, Z1, Z2: FA-RUL-17 narrowed to entity lookups and closes Q-FA-14; FA-RUL-21 error-code condition on a non-remapped guard closes Q-FA-15; FA-RUL-22 "given"/"supplied" per operand; FA-RUL-23 partial condition; FA-RUL-24 code spans and escaping; FA-RUL-25 distinct fact ids for rules with one key and different content; AC-167..AC-172; the round 13 row and slice 23 to 26 in Appendix A.4, which states that the functional track is closed). Change note 1.4 (audit rounds seven to twelve, Appendix A.4; waves X1 to X8; the last additions are the sources of a row's condition (FA-RUL-19), state-dependent rules matched on code text only (FA-STM-10), the lead-in strip (FA-RUL-20), AC-151..AC-153, Q-FA-14 and Q-FA-15, and the rows for rounds 11 and 12; the `(unverified)` marks of FA-SCR-07, FA-RUL-17 and FA-RUL-19 are removed because rounds 11 and 12 read their output): stored-data checks and pre-empted rows (FA-UC-28, FA-UC-29); status of an exception row, redirect row, template writes (FA-UC-30..32); fresh identity, dominance and dead guards (FA-UC-33, FA-UC-34, D-39); remap per use case and shown text bound through the trigger component (FA-UC-35, FA-UC-36); schema size bounds (FA-UC-37); navigation sniffer, control wrappers, polarity of enable conditions, operand origin, stored provenance (FA-SIG-12..16); rule merge, Field Limits owner key, operand origin in statements, restated and dedupe clauses, multi-rule rows (FA-RUL-15..19); Enabled/Disabled cells (FA-SCR-07); lifecycle states, order and from-state (FA-STM-08, FA-STM-09); test scenario additions (FA-TST-04); presentation and the escaping of boundary rows (FA-PRF-15, FA-PRF-16); AC-116..AC-133; D-39 and D-40; Q-FA-1 updated, Q-FA-10..13 added. Change note 1.3 (audit round six and the mock-screen request, Appendix A.3): guards found by code and form-control kinds (FA-SIG-10, FA-SIG-11); reachability per entry replaces internal checks (FA-UC-21 withdrawn, FA-UC-22); actor of a use case, text shown to the user, result returned by the route, direction of check steps, exception limit (FA-UC-23..27); calculation statements by code and batches sized by tokens (FA-RUL-13, FA-RUL-14); mock screens (FA-SCR-02..06); diagrams by code (§4.7, FA-DGM-01..08); coverage without statements of absence (FA-TST-02); page outlines with diagrams, less prose, escaping of repository text (FA-PRF-04, FA-PRF-12..14); AC-100..AC-115; Q-FA-1 and Q-FA-6 updated, Q-FA-7..9 added. Change note 1.2 (results of the real-repository runs, Appendix A.2): call resolution by imports and type use (§0, FA-SIG-05..09); labels from namespaced catalogues (FA-LBL-06..08); use cases from client calls, verb-compatible triggers, capability and goal of a use case, conditional effects, check steps, shared error handlers, no statements of absence (FA-UC-09..21); rule ownership and code-built wording (FA-RUL-06..12); lifecycles from enumerations and free assignment (FA-STM-03..07); citation display and one wiki tree (FA-PRF-09..11); loose naming consensus and route prefixes (FA-BRF-03, FA-BRF-12); AC-84..AC-99; the decision proposed for the main spec is in §8. Change note 1.1: label ranking by tier and score (FA-LBL-05); use case numbering, status guards, order of events on one line, exception scope (FA-UC-02, 04, 05); rule numbering and classes (FA-RUL-03, 05); test coverage measure (FA-TST-02); experiment-only rules (Appendix A) |
| Audience | Implementation agents and engineers |
| Normative for | SPEC-CWIKI-001 §8 (profile functional@1), §9 steps S3b, S4b, S5b, S5c |
| Reads with | 2026-12-09-code-wiki-design.en.md (main spec), 2026-12-09-code-wiki-skill-packs.en.md (packs, fact kinds) |

---

## 0. Purpose, inputs, terms

**Purpose.** Two additions to the main pipeline, both working from code only, with no maintainer:

1. **System Brief** (S5b): one evidence-backed model of the system — actors, capabilities, entities, external systems, key flows, open questions — built before any page is planned. Every later LLM call sees its digest.
2. **Functional wiki** (profile functional@1): pages for PM, PO, BA and testers in the chain **UI → use case → behavior**: screens, use cases, business rules, entity lifecycles, permissions, test scenarios.

**Design rule for both.** Structure is decided by code from facts; the LLM only names and phrases what code selected, and code verifies what the LLM returns. A human is never required and never blocks a run (D-34).

**Inputs** (all exist after S1–S5 of the main spec): graph (g_node, g_edge), facts (companion §3), links and flow facts (FR-FACT-40..42), components, summaries (FR-GEN-10..14), settings guidance.

**Terms.**

| Term | Meaning |
|---|---|
| Entry | a point where an actor starts behavior: a ui.action with a handler, a provided endpoint not called by any UI of the workspace, a scheduled job, a message consumer, an ISR or task, a CLI command |
| Reach of an entry | the functions reachable from its handler over calls edges with confidence ≥ inferred, depth ≤ flows.max_depth (6) |
| Effect | what a function does to stored data or the outside: data.effect, notify.send, messaging.producer, consumed contract |
| Write entry | an entry whose reach has an effect with op ∈ {create, update, delete}, a notify.send, a produced message, or a non-GET consumed contract |
| Capability | a group of entries serving one business area (e.g. order management) |
| Client call entry | a UI function that sends a request to a provided contract (an HTTP client function such as createTask() calling POST /tasks) and is not bound to a ui.action by a fact (FA-UC-09) |
| Type use | a function names a class in its signature or body (parameter type, constructor call, annotation); the class's validation facts then belong to that function (FA-SIG-06) |
| Walk | the ordered visit of the reach of one entry used to build its main flow (FA-UC-04) |
| Confidence | confirmed, inferred, unknown (§3.6) |

New pipeline steps and where they run:

| Step | Job | LLM | Output |
|---|---|---|---|
| S3b Signals | inside repo.facts | – | new fact kinds (§1) |
| S4b Labels | inside run.link | – | biz.label facts (§2) |
| S5b Brief | repo.brief (after repo.rollup) | summarizer role | brief record (§3) |
| S5c Functional model | repo.functional (after repo.brief, only when profile functional is enabled) | summarizer role | fn.* facts (§4) |
| S6–S10 | per enabled profile | as main spec | pages of each profile |

---

## 1. Signals: new fact kinds (S3b)

All are produced by pack extractors (ts-query, graph-query, builtin:), carry evidence, and are deterministic (FR-FACT-03). They are core kinds: any pack may emit them.

| Kind | Key | Attrs | Sources (examples) |
|---|---|---|---|
| ui.text | file:key or file:line | text, lang?, key?, role (label, title, menu, button, placeholder, tooltip, message), target? (fact key of a screen, field or action) | i18n resources (*.resx, messages*.properties, i18n/*.json, *.po, strings.xml, .rc STRINGTABLE); text nodes and attributes in templates (placeholder, title, aria-label, Text=, Content=, Caption); key references ('ORDER.APPROVE' \| translate, Resources.ApproveOrder) bind a key to its target |
| ui.message | node id of the call or throw | text or key, severity (error, warning, info, success), in (function node id) | exception messages thrown in code, MessageBox.Show, toast/snackbar/alert calls, validation message=, ModelState.AddModelError, errors.rejectValue |
| rule.validation | target#constraint | target (field, parameter or entity attribute), constraint (required, min, max, min_length, max_length, pattern, range, email, unique, custom), value?, message?, layer (ui, api, domain, db) | Bean Validation, DataAnnotations, FluentValidation, Angular Validators, class-validator, Joi/Zod/Yup schemas, DDL and migrations (NOT NULL, CHECK, UNIQUE, column length) |
| rule.guard | node id of the condition | condition_text (≤ 200 chars), negated (bool), outcome (throw, return_error, redirect, message), message?, exception_type?, in, subjects[] (symbols in the condition) | if (<cond>) throw …, if (<cond>) return <error>, Assert/require/Guard.Against…/Objects.requireNonNull; at most 20 per function |
| rule.state_transition | entity.field:to@node | entity, field, from[]?, to, in, guards[] (keys of rule.guard) | assignment or setter with an enum constant or literal on a field whose type is an enum or whose name matches the status pattern (status\|state\|stage\|phase, pack-configurable); SQL row update on t setting status='X' where status='Y' |
| rule.calculation | node id | target (entity or DTO field), expression_text (≤ 200 chars), in | assignment whose right side has arithmetic and whose left side is an entity/DTO field; at most 10 per function |
| auth.role | role name | source (enum, constant, config, seed data) | role enums and constants, security config, seed SQL |
| auth.permission | subject→object | subject (role, authority or policy), object (fact key of screen, action, endpoint or method node), source (annotation, guard, config, template), layer (ui, api) | @PreAuthorize/@Secured/@RolesAllowed, [Authorize(Roles=…)], route guards with data.roles, template conditions (*ngIf="hasRole('X')"), security config matchers, if (User.IsInRole(…)) btn.Visible = … |
| ui.enable_condition | screen#action | condition_text, kind (enabled, visible) | [disabled]="…", *ngIf on a button, btn.Enabled = … |
| data.effect | function node:entity:op | entity, op (create, read, update, delete), via | calls to repository/DAO/ORM methods by framework rules (Spring Data name prefixes, EF Add/Update/Remove, TypeORM/Prisma/Sequelize/GORM methods), SQL verb in data.query |
| data.column | table.column | type, nullable, default?, comment? | DDL, migrations, ORM column mappings |
| notify.send | node id | channel (email, sms, push, webhook), template?, in | mail/SMS/push client calls |
| test.case | file:name | name, suite, kind (unit, integration, e2e), given?, when?, then?, targets[] (function nodes called from the test, or routes visited) | JUnit/xUnit/NUnit/Jest/Jasmine/Mocha/Go/pytest names and display names, Gherkin scenarios, Cypress/Playwright visit/goto |
| doc.existing | path | kind (readme, docs, openapi, changelog, adr), title, headings[] | README*, docs/**, *.md, OpenAPI/Swagger files |

Rules:

- FA-SIG-01. rule.guard, rule.state_transition, rule.calculation and ui.message are extracted only in functions inside the reach of at least one entry (bounds cost and noise).
- FA-SIG-02. from of a transition is inferred in the same function, in this order: (1) an enclosing if/switch branch that compares the same field with constants → those constants; (2) a preceding guard that rejects when the field **differs** from constants (if (s != PENDING) throw) → those constants; (3) a preceding guard that rejects when the field **equals** constants → all enum values minus those; (4) SQL WHERE field = 'Y' → Y; (5) otherwise from is absent (any state, reported as unknown).
- FA-SIG-03. test.case facts are extracted from test files even though tests stay excluded from summaries (FR-GEN-13). Test names are split into words (camel case, snake case, should…When…, given…when…then…).
- FA-SIG-04. doc.existing text is evidence of the lowest priority and is never copied into pages as fact. Two code checks compare it with facts: endpoints in an OpenAPI file vs contract.http.provides, and stack names in the README vs detection; differences become doc_conflict unknowns (§3.5).
- FA-SIG-05. Calls are resolved through imports before any name rule. For each file, code reads its import table (module → file of the snapshot, imported symbol → file). A call module.f() or f() on an imported symbol resolves to f in that file with confidence exact. When the import resolves to a snapshot file that has no such function, the call is unknown; it MUST NOT fall back to a function of the same name in the calling file (a route handler create_task that calls public.create_task is not a call to itself). Name-based rules apply only to calls that no import explains, and give at most inferred.
- FA-SIG-06. Type use. For each function, code records the classes it names (FA §0). rule.validation facts declared on a class (request schema, DTO, form model) are attached to every function that uses the class and are owned by that class (target = Class.field). Guards inside methods of the class are attached the same way only for validator methods (methods the framework runs on construction).
- FA-SIG-07. auth.permission also comes from guards injected into a handler, with source: guard: a dependency parameter or decorator whose callee enforces access (FastAPI Depends(...) / Security(...), NestJS @UseGuards, Express or Koa middleware listed in the route registration, Spring method interceptors). subject = the guard's name words (require_workspace_write → "workspace write"); a guard applied to a router or controller applies to its handlers.
- FA-SIG-08. Enumerations. data.enum is produced for enum classes, for literal-union type aliases (Python Name = Literal["a", "b"], TypeScript type Name = 'a' | 'b') and for CHECK (col IN (...)) constraints, with values[] in source order.
- FA-SIG-09. state.assign (key function node:entity.field, attrs entity, field, on_create): an assignment to a status field (pattern of rule.state_transition) whose right side is not a constant, for example task.status = next_status or status=payload.status in a constructor (on_create: true). It records that the function sets the state to a value it receives; it is not a transition.
- FA-SIG-10. Guards found by code. After extraction, a line scan of the handler, service and schema files adds a rule.guard fact for every `raise` (or `throw`) that stands directly under an `if` and lies outside the range of every extracted rule.guard and rule.validation fact. Attributes: condition = the text of the `if` test; exception_type; message = the string literal of the raise, or the `message` (else first string) of the module constant the raise names; status when the raise carries one. A raise in a validator of a schema class gives a rule.validation fact. Such a fact is used like an extracted one: it reaches a use case only through a function on that use case's walk (FA-UC-22). Limits: a raise in an `else` branch and a raise with no `if` above it are not found (Q-FA-8).
- FA-SIG-11. Control kind of a form field. When ui.field has no control attribute, a scan of the element that carries the field's name gives it: the tag or component name (input with its type, textarea, select, checkbox, switch, radio, date picker) mapped by the pack's control table. A field with no match keeps control "text (assumed)", and pages show the word "assumed". **(unverified: the scan found no field without a control in the experiment's slice.)**
- FA-SIG-12. Navigation sniffer. A scan of the UI files adds a ui.navigation fact for each `<Link href=…>` or `to=…`, `router.push(…)`, `navigate(…)` and `redirect(…)` whose argument is a string or a template literal. A template literal gives the path with `{param}` for each substitution. A target path that matches no screen of the snapshot becomes an external-path node, so that the edge is kept. The facts feed FA-DGM-04 and the reachability of FA-UC-03. **(unverified: on the experiment slice the sniffer found 3 edges and none started at a screen of a feature, so the navigation diagram was not drawn there.)**
- FA-SIG-13. Control wrappers. The control kind of FA-SIG-11 is also read from the tag-name suffix of a wrapper component (…Input, …Select, …Checkbox) and through one import hop: a local component whose returned root element is a known control takes the kind of that control. A wrapper that resolves to no control keeps "text (assumed)".
- FA-SIG-14. Enable condition and its polarity. ui.enable_condition stores the prop the expression came from (`disabled` or `enabled`) next to condition_text. The `disabled` prop is read for every control kind, including controls drawn in a list item (`.map(…)`), not only for buttons.
- FA-SIG-15. Operand origin. For each operand of a rule.guard condition, code resolves one hop to the caller's argument expression and tags its origin: `payload` (a request body, query, path, header, cookie or form value, or a model built from one), `db` (the result of a read, query, load or get call, or of a locked-row load), `other`. The tag is stored with the guard and is used by FA-UC-28 and FA-RUL-17.
- FA-SIG-16. Stored provenance by write sites. A stored attribute or JSON key has a size bound N when every write site of it in the snapshot (an assignment, a key of a dict literal assigned to it, an `append` to it) takes its value from a request value with a proven size bound N (FA-UC-37), or from a collection of at most N elements built one per element from such a value. One write site without proof gives no bound. A guard that needs more than N elements is then unreachable for every reader (FA-UC-22).

---

## 2. Business labels (S4b, code only)

Goal: give every node on a flow a business name without asking anyone, by moving user-visible wording along the flows.

- FA-LBL-01. Label sources and base weights:

| Source | Weight | Attached to |
|---|---|---|
| ui.text with role button/menu bound to an action; role title bound to a screen | 1.0 | the action / screen |
| ui.field.label or bound ui.text | 1.0 | the field |
| data.column.comment, table comment | 0.9 | the column / entity |
| ui.message text | 0.7 | the guard or function that raises it |
| test.case name words | 0.6 | its targets |
| doc.existing heading whose words match the node name (Jaccard ≥ 0.5) | 0.4 | the node |
| identifier words (split camel/snake case) | 0.3 | the node itself (always present, fallback) |

- FA-LBL-02. Two label classes. **Operation labels** (from actions, menu items, test names) describe what is done. **Thing labels** (from screen titles, field labels, column comments) describe what something is. Operation labels attach to functions, endpoints and jobs; thing labels attach to entities, columns, DTO fields and screens.
- FA-LBL-03. Propagation along edges, weight multiplied by 0.7 per hop, at most 4 hops:
  - operation labels: action → handler → FE→BE link → endpoint handler → the functions on the flow path;
  - thing labels: field → (binding) → DTO property → (same normalized name, or mapper assignment) → entity attribute → column; screen title → the entity most used by the screen's entries.
- FA-LBL-04. A node reached by the same label through several paths gets score 1 − Π(1 − wᵢ). A function reached by operation labels of more than 5 distinct entries (of any kind, read or write) is shared code: it keeps only its identifier label.
- FA-LBL-05. Output: one biz.label fact per node, labels[] = top 3 {text, lang, class, score, origin, from[]} ordered by tier, then score descending, then text, where origin is the base weight of the label's source (FA-LBL-01) and tier 1 is user-visible wording (origin ≥ 0.9: UI text, field labels, column and table comments), tier 2 the rest (messages, test names, doc headings). The first label of this order is the node's top business label. The identifier label is stored next to them as the fallback and does not take one of the 3 places. So a label that travelled from a button is not pushed out by a test name or a message on the same node, and inside tier 1 a label set on the node itself (a table comment, 0.9) stays ahead of labels that travelled to it (a screen title after one hop, 0.7). Labels stay in their source language; translation to wiki.language happens when the Brief names things (§3.3). Preferred language order when one key has several: wiki.language, the default locale file, any.
- FA-LBL-06. Text keys of namespaced catalogues. A catalogue file under a language directory (locales/en-us/tasks.json) gives keys <namespace>.<flattened key>, namespace = file name. The language of a file is matched on the primary subtag (en-us serves en). A key used in code is looked up in this order: (1) the exact key; (2) the namespaces the using file declares (useTranslations('tasks'), getTranslations, t = i18n.getFixedT(...), read by code) joined with the key; (3) a unique key of any namespace that ends with the used key. No match, or more than one in step 3, leaves the identifier label.
- FA-LBL-07. A ui.message text never becomes the label of a screen, field or action. A screen is labelled, in order, by its title text, its route, its component name; an action by its bound text, else by the words of its handler name.
- FA-LBL-08. A thing label reaches a DTO property or an entity attribute only through a binding to that class or entity (FA-LBL-03) or from its own declaration. Two classes never share a label because their field names are equal. A field without a label is named from its owner and its words ("Task title").

---

## 3. System Brief (S5b)

### 3.1 Record

~~~json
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
~~~

evidence holds fact keys and/or {path, start, end} ranges. An item without evidence is not stored.

### 3.2 Skeleton (code)

- FA-BRF-01. **Actors.** One human actor per auth.role; if screens exist and no role exists, one actor "User". One system actor per repo of the workspace that consumes this repo's contracts, plus "External client" when a provided contract has no consumer in the workspace and no UI caller. One timer actor when job.scheduled facts exist. One device actor per embedded.peripheral that raises an ISR.
- FA-BRF-02. **Entries.** Collect all entries (§0). For each: reach, effects, write flag, entities touched with weight (write = 2, read = 1), screen (for actions), labels.
- FA-BRF-03. **Capabilities** by primary-entity grouping:
  1. Primary entity of an entry = the touched entity with the highest weight; ties → the entity whose label words overlap the entry's label most; then alphabetical.
  2. Entries without an entity take the primary entity of the majority of entries on the same screen; if still none, they group by their route prefix, else by component. The route prefix is the leading technical segments (api, rest, v<N>) plus one more segment, and at least two segments (/api/v1/tasks/{id} → /api/v1/tasks), so that a versioned API does not fall into one group.
  3. Entities linked by composition (relations with cascade or an owning foreign key, e.g. order → order item) merge into the owner's group.
  4. A group with one entry merges into the group with the highest similarity 0.5·J(entities) + 0.3·J(label words) + 0.2·J(components of reach) when that similarity ≥ 0.3; otherwise it goes to the group "Other".
  5. A group with more than 12 write entries is split by screen.
  6. Between 3 and 25 capabilities per repo: above 25, the smallest groups merge by the same similarity; below 3 nothing is forced.
  7. Capability id = hash of its primary entity key (or its route prefix); code = 3–4 upper-case letters from the primary entity name, made unique.
- FA-BRF-04. **Entities** = data.entity facts ordered by the number of entries touching them; states from the enum of the status field and rule.state_transition facts.
- FA-BRF-05. **External systems** = consumed contracts without a provider in the workspace, grouped by base-URL config key or host; data stores from datasource config; brokers from messaging facts; mail/SMS from notify.send. Name = host, config key or broker name.
- FA-BRF-06. **Key flows** = per capability the top 3 flow facts by (write entry first, label score, path length).
- FA-BRF-07. deployment_units and stack are copied from build units, entry points and the preset.

### 3.3 Naming (LLM, with consensus)

- FA-BRF-10. One call per capability, per vote. Input, numbered so that the model can refer to items: [E1…En] = its entries with their labels, its entities with labels, up to 20 ui.text of its screens, up to 10 test names targeting it, the purpose of its main components, matching doc.existing headings. Output JSON: name (≤ 60 chars, in wiki.language), description (≤ 400 chars; every sentence ends with at least one reference [En]), actors[] (ids from the given list).
- FA-BRF-11. brief.consensus_votes (3) votes per capability at temperature 0.2, each with the evidence list rotated by one third and one of three fixed prompt phrasings.
- FA-BRF-12. Consensus by code:
  - name: word-set Jaccard between each pair of votes; the vote with the highest mean similarity (the medoid) wins when that mean ≥ 0.4. Below 0.4, when the medoid shares at least one content word with another vote, its name is kept with confidence inferred and an unknown capability_naming is recorded; when no two votes share a word, the name falls back to the top thing label of the primary entity, with the same unknown.
  - description: the medoid vote's description. A sentence is kept only if it has a valid reference. It is confirmed when every referenced item is an exact fact and at least one other vote has a sentence citing one of the same items; else inferred.
  - actors: ids named by ≥ 2 votes; plus all actors that code found through auth.permission.
- FA-BRF-13. Entities: 15 per call, output business_name and a one-sentence description with references; business_name = the value given by ≥ 2 votes after normalization (case, accents, plural), else the top thing label.
- FA-BRF-14. Purpose and domain: one call per vote from the capability names and descriptions, the repo summary, guidance.notes and matching doc headings; same medoid rule; sentences must reference capabilities or facts.
- FA-BRF-15. Glossary. Candidates: abbreviations and short tokens (≤ 4 letters, or all upper case) that occur in ≥ 5 identifiers across ≥ 2 files, plus user and pack glossary terms. Each candidate goes to the LLM with the labels, comments and column comments found next to it (20 terms per call); the expansion given by ≥ 2 votes wins; otherwise an unknown abbreviation is recorded. User glossary entries are copied, never re-derived.

### 3.4 Verification (code)

- FA-BRF-20. Every referenced item must exist; a sentence with an invalid reference is removed.
- FA-BRF-21. Technology claims: a sentence naming a technology from the pack catalogue (e.g. Kafka, Redis, Oracle) is kept only if a fact of the kinds the pack maps to that technology exists (claims: table in the pack); else removed.
- FA-BRF-22. A number in a sentence must equal a count code can compute from the referenced items; else the sentence is removed.
- FA-BRF-23. "Capability C uses component/entity X" must hold in the reach or effects of C's entries; else removed.
- FA-BRF-24. Removed sentences are counted in the run report (brief.removed_sentences).

### 3.5 Open questions and self-resolution

- FA-BRF-30. Code lists unknowns:

| Kind | Raised when | Evidence retrieved by code | Mode |
|---|---|---|---|
| unresolved_contract | a consumed contract has no provider and its URL or topic comes from a config key or variable | config facts for the key, env/compose/Kubernetes/Helm files, BM25 over the redacted code for the variable name | LLM |
| component_purpose | a component summary is degraded, or the component has a generic name (util, common, helper, misc, core, base, shared) and ≥ 10 files | its top 10 callers by fan-in, tests targeting it, labels on its nodes | LLM |
| entity_meaning | an entity has no label with score ≥ 0.5 | its columns and comments, fields bound to it, messages mentioning it | LLM |
| abbreviation | no majority in FA-BRF-15 | labels and comments next to its uses | LLM |
| capability_naming | no consensus in FA-BRF-12 | all labels of the capability | LLM (single vote with quote) |
| orphan_entry | a write entry has no label above 0.3 and no entity | its handler body and callers | LLM |
| state_gap | an enum value of a status field has no transition into it, or a transition has no from | – | report only |
| ui_only_permission | an action is restricted by role in the UI but its endpoint has no auth.permission | – | report only |
| rule_inconsistency | the same target has different constraint values in different layers (§4.3) | – | report only |
| doc_conflict | FA-SIG-04 | – | report only |
| truncated_flow | a flow stopped at flows.max_depth or at an unresolved dynamic call inside a write entry | – | report only |

- FA-BRF-31. impact = number of capabilities, use cases and pages that reference the subject. LLM-mode unknowns are processed by descending impact, at most brief.max_questions (20) per repo; the rest stay open.
- FA-BRF-32. One call per question: the question, the excerpts (each labelled) and the instruction to answer only from them. Output {answer, quote, label}. Code checks that quote occurs verbatim (whitespace-normalized) in the excerpt with that label. Found → resolved, the answer is stored with confidence inferred and its evidence; not found, or the answer is "not in the excerpts" → stays open.
- FA-BRF-33. Open and report-only unknowns are written into the wiki ("Open questions" sections, §5) and exposed as the **exception queue**: the 10 open unknowns with the highest impact (GET …/brief/questions). An answer posted by a person is stored as guidance, applied in the next run with confidence confirmed and source human. brief.review (default off) makes a run wait after S5b only when an admin turns it on.

### 3.6 Confidence

| Level | Assigned when | Wording in pages |
|---|---|---|
| confirmed | the item is computed from exact facts only; or its label score ≥ 0.8 from ui.text or a column comment; or a person answered | plain statement |
| inferred | named by LLM consensus; label score 0.5–0.8; a resolved unknown; any inferred fact or edge involved | "appears to", "based on naming" (profile wording table per language) |
| unknown | everything else | stated as not determined from code, listed under Open questions |

### 3.7 Stability across runs

- FA-BRF-40. Item ids are stable (FA-BRF-03, step 7); a capability of the new run matches a previous one when the Jaccard of their entry keys ≥ 0.6, and then keeps the previous id, code and name unless the new consensus name wins with mean similarity ≥ 0.7 (avoids renaming on every run).
- FA-BRF-41. Feedback lowers confidence in the next run: a capability whose L2 probes failed (accuracy < 0.5), or with a reader flag on its pages, becomes inferred and gets an unknown of its kind.

### 3.8 Digest

- FA-BRF-50. The digest (≤ 1,500 tokens) = purpose, domain, actors, capabilities (name + first sentence), entity business names, external systems, count of open unknowns. It is placed in the <shared> part of every planner and writer prompt of every profile (FR-GEN-42, FR-GEN-71). When the digest exceeds the limit, capabilities are cut by ascending number of entries.

---

## 4. Functional model (S5c)

Derived by code from facts and the Brief; stored as facts of pack core: fn.use_case, fn.rule, fn.state_machine, fn.permission_matrix, fn.screen_spec, fn.test_scenario.

### 4.1 Use cases

- FA-UC-01. Candidates from entries:

| Entry | Use case |
|---|---|
| write entry from a UI action | one **command** use case per handler (several actions calling the same handler become triggers of one use case) |
| read-only actions of one screen (search, filter, sort, page, open detail) | one **query** use case per screen ("View/Search <entity>") |
| create and update through the same form | two use cases (rules differ) |
| endpoint without a UI caller | one use case, actor = system client |
| scheduled job / message consumer / ISR or task | one use case, actor = timer / producing system / device |

- FA-UC-02. Id UC-<capability code>-<nn>. Within a capability, command use cases are numbered first, by handler qualified name; query use cases follow, by screen key. An alias table keeps the id of a handler (of a screen, for query use cases) across runs.
- FA-UC-03. Fields computed by code:

| Field | Rule |
|---|---|
| actors | subjects of auth.permission on the action, its screen, its endpoint or handler (class-level permissions apply to methods); none → "Any authenticated user" when a global authentication filter fact exists, else "User (not determined)" |
| trigger | screen + action label (or endpoint, cron expression, topic, interrupt) |
| inputs | ui.field facts of the form the action submits; for endpoints the request DTO fields |
| preconditions | (1) the permission; (2) the screen is reachable: shortest navigation path from a menu or root route (BFS over ui.navigation); (3) state: from values of the transitions in reach, and guards whose subjects include a status field; (4) ui.enable_condition of the action |
| main_flow | FA-UC-04 |
| exceptions | FA-UC-05 |
| postconditions | write effects, state transitions, notify.send, produced messages, calls to external systems with a non-GET method |
| rules | ids of fn.rule facts whose source facts lie in reach |
| confidence | confirmed when every step comes from exact facts and edges; inferred when any is inferred; a truncated_flow unknown adds the note "flow may be incomplete" |

- FA-UC-04. Main flow by a fixed step grammar. Code walks the reach from the handler in depth-first order, visiting calls in source line order, and emits a step for each significant event; all other calls are skipped:

| # | Step type | Emitted for | Slots |
|---|---|---|---|
| 1 | actor_action | the trigger | actor, action label, screen, inputs |
| 2 | validate_input | rule.validation of layer ui or api on the inputs | rule ids |
| 3 | check | a rule.guard on the success path (the flow continues when it does not fire). A guard whose subjects include a status field gives no step: it is a state precondition (FA-UC-03) and an exception (FA-UC-05) | guard key, subjects |
| 4 | read | data.effect read of an entity other than the primary one | entity |
| 5 | calculate | rule.calculation | target, rule id |
| 6 | write | data.effect create/update/delete | entity, op |
| 7 | transition | rule.state_transition | entity, from, to |
| 8 | notify / publish / call_external | notify.send / messaging.producer / consumed contract | channel or topic or system |
| 9 | result | navigation after success and a ui.message of severity success or info | target screen, message |

  Adjacent steps of the same type merge (one write step for order and order items). At most 12 steps; check and validate_input steps are limited by FA-UC-14. Events on the same source line are ordered by step type number (a statement that updates a row and changes its status gives write, then transition); facts of a line come before the calls of that line. Every step keeps its evidence ranges and source fact keys.
- FA-UC-05. Exceptions: one per rule.guard in reach; one per rule.validation with a message whose target is an input of the use case (validations are declared on fields and DTOs, not called, so the reach does not contain them); one for permission denial when auth.permission exists; one per catch block or client error handler that shows a ui.message of severity error. Each has condition (the guard or rule), outcome (message text, redirect, error code) and "no data is changed" when the guard precedes every write step. Validations on the same field merge. At most 25 per use case (FA-UC-27; 15 before 1.3); the rest is a count with a link to the rule catalogue.
- FA-UC-06. Phrasing (LLM, one call per use case, input ≤ 4,000 tokens, output ≤ 1,000). Input: the Brief digest, the use case JSON with numbered steps and exceptions, labels of every slot, and for each check/exception the condition text with ±5 source lines. Output JSON: title (verb + object), goal (one sentence), and one sentence per step id and exception id, in wiki.language, business wording, no identifiers.
- FA-UC-07. Step lock (code): the output must contain exactly the given step and exception ids, each once, in the given order. A missing, extra or reordered id rejects the whole output; after one retry the page uses template sentences built by code from the slots (per-language templates per step type). The LLM never adds, removes or reorders behavior.
- FA-UC-08. Slot check (code): numbers, quoted message texts, state names and role names in a sentence must be those of its step's slots; a sentence that fails is replaced by its template sentence.
- FA-UC-09. Client call entries. A client call entry (§0) gives use cases as follows. Code finds the call sites of the client function in UI files; each call site belongs to a screen (the screen of its file or of the nearest component that a screen renders) and to a trigger: the ui.action whose handler contains the call site or reaches it within 2 calls. Call sites are grouped by (screen, trigger); each group is one use case (a checkbox that patches a task and a form that patches the same task are two use cases), at most 4 groups per client function, the rest merge into the group with the most call sites. The entry's reach continues on the provider side through the FE→BE link. A client function with no call site in a UI file gives one use case with the trigger "not determined".
- FA-UC-10. Verb compatibility of a trigger. A ui.action is accepted as the trigger of a client call entry only when it shares a verb class with the call: the class of the HTTP method (POST create/submit/add/new, PUT/PATCH update/edit/save/set/toggle/mark/rename/move, DELETE delete/remove/archive/cancel, GET load/list/open/search/view), or the first word of the client function name, or a word of the path after its last parameter (/goals/{id}/accept → accept). The action's words are those of its label and of its handler name. No compatible action → the trigger is worded from the screen ("User submits <screen label>" for a form, else "User uses <screen label>") and an orphan_entry unknown is not raised.
- FA-UC-11. Title of a use case. For a client call entry the title's verb and object come from the client function name (deleteTask → "Delete task"), replaced by the bound text of the trigger only when that text passes FA-UC-10. For other entries: the action label, else the handler name words. The phrasing call (FA-UC-06) may reword the title but its content words MUST come from this title, the trigger label or the primary entity's label.
- FA-UC-12. Capability and primary entity of a use case. The capability is the one that owns the use case's first entry (for a client call entry: the provider-side handler). The primary entity is the entity of the first write at depth ≤ 1 from the handler (the handler or a function it calls directly); when there is none, the first write of the walk; when the use case writes nothing, the entity read most. Goal, title and postconditions name the primary entity only.
- FA-UC-13. Conditional effects. A write is **conditional** when it lies in another component than the handler's, or behind a branch or a non-throwing guard on the walk. Conditional writes are listed under postconditions as "Side effects (conditional)" and worded with "may" ("may update the Goal record"); they never appear in the title or the goal.
- FA-UC-14. Checks in the main flow. rule.validation facts reach a use case through type use (FA-SIG-06) of the functions on its walk, in addition to FA-UC-05. The main flow shows at most 3 check steps (the first three guards in walk order) and one validate_input step worded "The system validates the request."; every validation and every further guard is listed once, under exceptions and in the rule catalogue. This replaces the merge of check steps beyond 12 steps (FA-UC-04).
- FA-UC-15. Shared error handlers. A guard that maps exception types to error responses in a function shared by several handlers (a wrapper, a decorator, a catch chain) gives an exception to a use case only for the exception types raised on that use case's walk. A catch/except block is never an item by itself.
- FA-UC-16. No statements of absence. A page MUST NOT state that something does not exist because no fact was found ("no data is changed", "no exception", "no state changes", "no role restriction found in code", "no transition found in code"). An empty subsection is not printed. "No data is changed" in FA-UC-05 is printed only when the use case has at least one write step and the guard precedes all of them. A use case with fewer than 2 main-flow steps after the trigger, or with a truncated_flow unknown, ends with the line "Coverage: the analysed code path for this use case is incomplete." FA-STM-02 and FA-PRM-02 change accordingly: states without incoming transition are listed without a claim, and a missing permission source gives "Permissions were not determined from code".
- FA-UC-17. Preconditions from permissions are worded from the subject ("Requires workspace write."); state preconditions as in FA-UC-03.
- FA-UC-18. Use cases split from one client call (FA-UC-09) share the provider-side walk: steps, exceptions, rules and effects are the same; only trigger, screen, title and client-side steps differ.
- FA-UC-19. Branch qualifier. A guard, check or effect that lies inside a branch of the walk carries the branch's condition as a qualifier ("only when a plan is accepted") in its exception, rule statement and test scenario. Qualified exceptions are listed after the unqualified ones. A use case whose trigger cannot make the condition true still lists them, qualified; reachability from the trigger is not decided.
- FA-UC-20. Actor of an endpoint with a UI caller in the workspace: the human actor of the calling screen (permission subjects, else the default human actor of FA-BRF-01). "External client" is used only for a provided contract with no UI caller. An injected dependency is a permission (FA-SIG-07) only when its name carries an access word (require, auth, permission, role, scope, owner, admin, access, login, current user, verify) or its own walk rejects with an unauthenticated or forbidden outcome; other dependencies (a cache handle, a database session) give no precondition. A permission precondition cites the guard's declaration at the handler or router.
- FA-UC-21. Withdrawn in 1.3. The rule of 1.2 (a guard more than one call below the handler chain, in a function reached by three or more entries, is an internal check) hid rejections a user can trigger (a goal link that does not exist, a missing session on change password). FA-UC-22 replaces it. The id is not reused.
- FA-UC-22. Reachability per entry. A guard, step or effect on the walk is removed from a use case only when the source proves that it cannot run for that entry. Proof is one of the following, and it MUST hold on every call path from the entry to the fact:
  1. the fact lies in a branch `if p` / `if p is not None`, or is a guard whose own test needs p, and every call site on the path omits p (default None, False, 0 or empty) or passes such a literal; `f(p=p)` passes the question to the caller's own binding;
  2. the guard tests a size (`len(x) > n`, more than n distinct values) and the argument is written at the call site as a collection of k elements with k ≤ n (`[task_id]`, `{old_goal_id, new_goal_id}`, also through a local name assigned once);
  3. the guard rejects duplicates and the argument passed a de-duplication the source shows (`set(...)`, `sorted(set(...))`, `dict.fromkeys(...)`).
  4. a function on the path catches the guard's exception type and neither raises again nor returns an error (the rejection never leaves the server).
  Everything else (derived values, `*args`, handlers called by a framework, a language the analyser does not parse) is "not decided", and the fact stays. A removed fact gives no exception, no arm in the sequence diagram and no test scenario for that use case; it is recorded in the use case's unreachable[] with the reason, and its rule stays in the catalogue. There is no rule on call depth or on the number of entries that reach a function.
- FA-UC-23. Actor of a use case, by code, first match: (1) a role of an auth.permission on the walk; (2) an access guard in the handler chain (a `require_*` dependency, an "authentication required" rejection): "Signed-in user", or "User with <words> access" when the dependency names more than sign-in (require_workspace_write gives "User with workspace write access"); (3) a browser-style check (cookie, session token, CSRF, Origin) on an endpoint a screen calls, with no access guard: "Visitor"; (4) an endpoint no screen calls: "External client"; (5) a UI entry with nothing on the handler side: "User (not determined)". The actor is a field of the use case. Generic actor words (User, Client, Visitor) are not given to the title and goal prompt, and a title or goal that names one falls back to the text built by code (FA-UC-11).
- FA-UC-24. Text shown to the user. For each exception the client's text is searched in the UI files of the use case (its screens, the files of its UI functions, the files that call its client function, and the modules they import, one level): first the error code literal, then the message literal, then a test of the HTTP status (`status === 409`, `case 409:`, `[401, 403].includes(status)`). A translation key within 6 lines after the hit that the catalogue resolves gives the text; when the test stores a flag or a value, the flag is followed inside the file and into the component that receives it as a prop (one hop). A status-only hit is refused when (a) the same condition names an error code the exception does not carry, or (b) the hit lies outside the UI functions on the walk, their direct UI callers and the use case's own screen component. Two exceptions with the same status both get the text when the client tests only the status: that is what the user sees. Nothing is matched by word similarity; a key the catalogue does not know is not used; a cell with no hit stays empty.
- FA-UC-25. Result of an exception. When a function on the walk between the entry and the guard catches the guard's exception type (also in a tuple, or a base class the source shows) and raises or returns another status or message, the exception shows the catcher's status and message. This is decided only when every call path to the guard gives the same catcher; with mixed paths the row keeps the guard's own result. The order of validators is not guessed.
- FA-UC-26. Direction of a check step. Rules are phrased before use cases. An exception of a guard uses the rule's statement. A check step in the main flow keeps the LLM's sentence only when the guard is in reject form (the test leads to the raise) and the sentence says that the system rejects; otherwise the step is built by code: "The system verifies <subject>."
- FA-UC-27. A use case lists at most 25 exceptions, unqualified ones first (FA-UC-19); when more exist the list ends with "+N more in the rule catalogue".
- FA-UC-28. Stored-data checks. Code classifies the origin first (FA-SIG-15). A guard on a value that comes from a route parameter (path, query, body, header, cookie, form), directly or through a model built from one, is request data: it is a normal exception row (E), never a stored-data row, and it keeps its arm in the sequence diagram. A guard is a **stored-data check** only when every value its condition tests comes from storage on this walk: an attribute of a row loaded from storage, an element of a collection loaded from storage or an attribute of that element, or a loop variable over such a collection, and no value is derived from the request, the clock or a random source. A validator of a type that is not reachable from the handler's parameter types (a response or internal model) is also a stored-data check. Stored-data checks are kept, in a table "Consistency checks on stored data" (When · Result · Rule; ids C<n>) on the use case page. They are left out of the break arms of the sequence diagram, of the exception summaries of the Feature page and of the test scenarios. When the origin of one tested value is not proven, the row stays a normal exception. The statement stays true (the check exists); it no longer says that a user can trigger it. **(author's call: a stored-data guard that a user can in fact trigger through an earlier request that wrote unvalidated data is shown as a consistency check.)**
- FA-UC-29. Pre-empted rows. When a later guard on the same path is normally pre-empted by an earlier guard (the earlier one rejects the same case, and the later one is reached only through a query predicate or a row lock that code cannot prove), the When cell of the later row starts with "Normally pre-empted by E<n>" and the row is left out of the test scenarios. The row is not dropped: there is no sound static proof. A guard of an inner function that repeats the rule of an outer validator (a twin) is merged into the outer row, and its evidence is kept as "also checked later at <cite>". A pre-empted inner twin is not listed in the Business Rules of a use case or in the rule catalogue (FA-RUL-15).
- FA-UC-30. Status of an exception row.
  1. A guard in a validator method, or a field constraint, of a class that is a body, query or path parameter type of the entry handler (or is nested in one) has the framework's validation status: 422 for a FastAPI or pydantic handler, unless an app-level handler for the validation error remaps it. When that handler returns a literal message and puts the validator text in a details list, the Result is `422: "<envelope message>" (detail: "<validator text>")`. A validator guard belongs to its class (fact_classes); it is a request guard only through FA-SIG-06.
  2. App-level exception handlers are resolved by decorator and by `add_exception_handler`, in base-class order, with a literal `JSONResponse` as the result. When several apps in the snapshot disagree, no verdict is given.
  3. An exception class raised on the path that no handler maps (route, router, app) gives status 500 with the framework default (marked "framework default"), or the message of the app's catch-all handler when there is one. Its "Shown to the user" text is the client's fallback; the test scenario expects that, not the inner message.
  4. A status that is not known renders "—". A row is never printed with status 0.
- FA-UC-31. Redirect row. A handler that neither raises again nor reads the exception variable swallows the exception. When the catching handler, or an early-exit branch, returns a response with a literal 3xx status and a literal location (header or redirect helper argument), the swallowed rows are replaced by one row: When "any of the <n> checks of this step fails", Result "Redirect to <location>". The visible outcome is kept; the cost is one summary row instead of one row per check. A swallowing handler with no visible outcome gives no row.
- FA-UC-32. Template writes. A conditional write step (FA-UC-13), its postcondition line and its "Side effects (conditional)" entry are written by template only, never by the model: "The system may update <entity> (<fields>) when <gate>". The gate is omitted when it is not made of plain names. There is no purpose clause. A non-enumeration transition is rendered as a write. An action on a failure path is not a step of the main flow (early-return dominance and the verdict of the handler on that edge). When such an action is recorded in unreachable[] with a known handler, it is rendered in the Result cell of the row or rows that handler serves ("<result>; the system then <action label>"); when the row cannot be identified it is not rendered. The goal fallback of FA-UC-11 skips check-only steps and raw constants.
- FA-UC-33. Fresh identity. A value produced in this call by an identifier generator (`uuid1/4/7()`, `uuid.uuid*`, `ULID()`, `nanoid()`, `cuid()`, a column `default=` or `default_factory=` of such a call, `secrets.token_*`) and carried by assignment, constructor keyword, attribute access and return to a later comparison cannot be equal to, or contained in, a value loaded from storage before it was generated. A conditional write or guard whose gate is made only of such membership or equality tests (`x.id in stored`, `x.id == row.f`, a `changed` flag set only inside such a branch) is unreachable for that use case. The effect, its step, its postcondition line, its "Side effects (conditional)" entry and the guards inside that branch are dropped for that use case only, and recorded in unreachable[] (FA-UC-22). A carry that is not proven keeps the text. Decision D-39.
- FA-UC-34. Dominance and dead guards. A guard is dead for a path when an earlier exit on the same path already handles the same condition: the earlier test is on the same variable or attribute with the same or the negated truthiness (`if token: … if token is None: raise`; `x is None` counts as falsy). The row of a dead guard is dropped. Other invariants are not proven (Q-FA-13). A fact joins a use case by name only when its function is on the walk of that use case. The from-state of a transition uses dominance as in FA-STM-09.
- FA-UC-35. Remap per use case. When a function on a use case's path catches the guard's exception type and raises another status or message (`except T [as e]: … raise <error>(status=<literal>, detail=<literal or dict with a literal message>)`, or a framework error type an app handler maps), the use case lists the remapped statement and status. The remapped statement keeps the "when" clause of the raise site on that path. The raw rule id is dropped from the use case's rule list only when both hold: (a) every row of that rule on this use case is remapped, and (b) the rule states a raised message that differs from the remapped message. A domain exception with no message (a code-only "not found" or "conflict") keeps its rule id. The Rule cell of a row and the rule list of its use case MUST agree: an id dropped from the list is dropped from the cell. The catalogue keeps the raised text. A test `hasattr(x, "m")` is treated as true under the stated condition, so that the remap applies. The remap also reaches the steps, the shown-text resolution and, when all use-case rows of the rule agree, the catalogue and the feature rule list.
- FA-UC-36. Shown text, binding. The "Shown to the user" cell and the "expected" text of a test row bind to the UI component that the use case's own trigger control reaches (the screen or form whose control starts the use case). Binding follows the error value, not the file: from the mutation or hook the trigger calls, code collects the components that render that error value or a value derived from it (`conflict = mutation.error … status === 409`) through props and the variables it is assigned to, in the same file or through a helper one import hop away. A text that reads the error value of this use case's mutation is bound. A text of a handler that reads another mutation, or that sits on another screen, is never bound, even when both call the same client function. A handler that shows one text for every error with no status test gives that text to every row of its use case. A screen with no ui.screen fact still has a trigger component. A "(shown as …)" note is never written into When cells, rule statements or other use cases: the Shown column is its only place. When nothing binds, the cell renders "—". This rule says where a hit of FA-UC-24 may bind. **(unverified: Shown cells of the create-task use case read "—" because the module that holds the text lies outside the slice; no whole-repository run was made in rounds seven to ten.)**
- FA-UC-37. Schema size bounds. A size bound taken from the request schema (`Field(max_length=…)`, `max_items`, `conlist`) at the framework boundary flows through attribute access, call arguments, comprehensions (at most one element per source element), loop-append, and `dict.fromkeys` or `set` de-duplication. A BoolOp joins the proofs: `len(x) > N or len(set(x)) != len(x)` is unreachable when both disjuncts are. These proofs extend FA-UC-22 items 2 and 3.
- FA-UC-38. Condition-check step that falls back to the template. A condition-check step of a use case that has a rule statement and no catcher `shown` message, and whose model sentence is not kept (the template branch), names the rule and its statement: "does not break this rule: BR-xxx: Rejected with "<message>" when <condition>". A model sentence that passes the checks is left as it is. Wave X11. Live in round 14: 46 such steps, 36 correct, 0 wrong, 10 vague (the 10 name only a message, so they are vague, not false). The rule applies to every template condition step, not to one use case.

### 4.2 Screen specifications

- FA-SCR-01. One fn.screen_spec per ui.screen, built by code: purpose (LLM, one sentence from title, labels, entries); fields table (label, control type, required, rule ids, default, bound entity attribute with its business name); actions table (label, use case id, enable condition); navigation in and out; messages the screen can show; wireframe (FR-FACT-31) when layout facts exist.
- FA-SCR-02. Mock screen. For a ui.screen with at least one field or action, code builds a low-fidelity wireframe as inline HTML: a title bar (screen title; route when known), hint texts, the fields in source order (label, a box for the control kind, the mark `*` when required), then one row of actions. No LLM call. Controls are plain block elements with inline style (bordered boxes); form elements (`input`, `select`, `textarea`, `button`) MUST NOT be used, because site style sheets restyle them and they vanish in some themes. Only neutral colours and `currentColor`; no script, no image, no class names. Every text taken from the repository is HTML-escaped (FA-PRF-14).
- FA-SCR-03. Required = the field fact says so, or a required or minimum-length ≥ 1 rule of the screen's own use cases names the field. At most one action is drawn as primary: the first action in source order whose handler is a command. When a field and an action carry the same label (a button made from a checkbox's accessible label), only the field is drawn.
- FA-SCR-04. Rules under a field. Candidates are only the rules of the use cases this screen triggers; a rule of another use case is never taken because the field name matches. Per field at most one rule per constraint kind (length or range, required, format, uniqueness, other): the rule whose subject equals the field name, else the first by rule id. A line that is a bare identifier or an error code is dropped. The mock shows at most 2 rule lines per field.
- FA-SCR-05. Element table under each mock: Element · Type · Rule or condition · Use case. The condition of an action is its ui.enable_condition, shown as code. The table and the mock use the same selection (FA-SCR-04).
- FA-SCR-06. Placement and limits. Mocks stand in the Screens section of the Feature page (at most 4 per feature, screens with the most fields first) and in the Layout section of a Screen Specification page. The page states once: "Mock built from code: the order of fields follows the source, not the layout." A control kind marked "assumed" (FA-SIG-11) is shown as such.
- FA-SCR-07. Enabled/Disabled cells. The cell takes its polarity from the source prop (FA-SIG-14). `disabled={e}` renders "Disabled when <e in words>". "Enabled when" is written only for a prop the code itself named `enabled`, or after negating `e` when the negation reads cleanly; otherwise the Disabled form is used. Words: `!x` → "x is not set"; `x` or `!!x` → "x is set"; `a || b` → "a or b"; `a && b` → "a and b"; `x.isPending` → "x is in progress"; identifiers are split into words. An expression that does not fit these forms stays in a code span. The expression is never cut at a fixed operand count: it is shown whole when it has at most 160 characters, else it is cut at an operand boundary and ends with "…". Audit round 11 read the output: the "Delete goal" cell shows all five operands.

### 4.3 Business rules

- FA-RUL-01. fn.rule = merged rule.validation, rule.guard, rule.state_transition, rule.calculation. Merge keys: validations by normalized (target, constraint) across layers, where a UI field, its DTO property, the entity attribute and the column are one target (binding chain of FA-LBL-03); guards by normalized condition text + message; transitions by (entity, field, from, to).
- FA-RUL-02. A merged validation records enforced_at[] (layers). Different values for the same constraint in different layers of the same owner chain (UI max length 50, column length 30) create a rule_inconsistency unknown and an "Inconsistency" flag in the catalogue. A rule found in one layer only is not an inconsistency; when that layer is the UI, the catalogue marks it "UI only".
- FA-RUL-03. Id BR-<capability code>-<nn>; the capability is that of the target's entity, or GEN when the rule belongs to several. Numbering order within a capability: rule class in the order of FA-RUL-05, then source kind (validation, guard, transition, calculation), then merge key.
- FA-RUL-04. Statements. Standard constraints use per-language templates filled by code ("<label> is required", "<label> must be at most {value} characters"). Guards and calculations are phrased by the LLM in batches of 20, each with its condition text, ±5 source lines, subject labels and message; output one sentence per rule id; the slot check of FA-UC-08 applies; a rejected sentence falls back to "Condition: <condition_text>" shown in the traceability column.
- FA-RUL-05. Rule class: validation (validations, and guards that fall in no other class), authorization (guards whose subjects are roles or the current user), state (transitions, and guards whose subjects include a status field), calculation, integrity (layer db only).
- FA-RUL-06. Ownership in the merge key. The target of a validation includes its owner class (LoginRequest.password); validations of two classes merge only when the binding chain of FA-LBL-03 links both to the same entity attribute. A use case shows only the facts of a merged rule that are on its walk or type use (a 12–128 limit of another class in the same file is not shown on login, whose own limit is 1–128).
- FA-RUL-07. Collections. A length constraint on a list, set or map field counts items and is worded so ("Milestones may contain at most 100 items"), never as characters.
- FA-RUL-08. Statements of standard constraints are built by code from the constraint type, including combined bounds ("Title must be between 1 and 500 characters long", "<label> is required", "<label> must match the required format"). No LLM call.
- FA-RUL-09. Guard statements use the frame Rejected with "<message>" when <condition>. The message is copied verbatim from the fact; the LLM words only the condition clause (FA-RUL-04 batch), and code states the condition in the rejecting sense (a guard recorded as "must hold" is negated by the frame, not by the model). An error code (stale_revision) is shown as a code in the Traceability column, not as a message.
- FA-RUL-10. Capability of a rule, first match: (1) the capability of the use cases whose walk contains the rule's fact, when they all agree; (2) the capability of the functions that use the rule's owner class; (3) the capability whose entries lie in the same component as the rule's file; (4) the capability of the target's entity; else GEN. The "applies to" column lists exactly the use cases of (1) and (2); a statement MUST NOT name another operation.
- FA-RUL-11. Direction of a guard comes from code, never from the LLM. Code reads the guard's source form: if <cond> followed by a throw, raise or error return in its block gives the rejecting condition <cond> verbatim; an assertion form (assert <cond>, require(<cond>), Guard.Against…) gives the condition that must hold, negated by the frame. The phrasing input states the direction ("rejected when this is true") with the source lines; the LLM words the condition only. When the form is not recognised, the statement is Rejected with "<message>" (condition: <condition_text>) with no "when" clause. This replaces the negated attribute as the source of direction.
- FA-RUL-12. For a guard, the slot check of FA-UC-08 also accepts numbers, quoted literals, state names and role names that occur in the source lines shown to the LLM for that guard. The state names of the entity are never listed in the phrasing input (a listed name is echoed into the sentence); a state name may appear in a statement only when it is a value of the entity's enumeration or a literal of the guard's lines.
- FA-RUL-13. Calculation statements by code. For a rule.calculation fact, code reads the right-hand side from the fact's own source lines: a plain assignment, a keyword argument, a return, a conditional expression, or an if/else pair that assigns the same target. When it is readable and at most 160 characters, the statement is built by template: "<Target> is calculated as `<expression>`", or "<Target> is `<a>` when `<condition>`, otherwise `<b>`"; the expression stays in a code span. Only an unreadable calculation goes to the LLM.
- FA-RUL-14. Rule batches are sized by tokens, not by count: a batch is closed when the next rule (with its source lines) would bring the prompt over functional.rule_batch_tokens (default 5,000). A batch gets at most one repair call, which carries only the rules that failed the slot check.
- FA-RUL-15. Rule merge. Two raise sites merge into one rule or one row only when the message, the status and the normalised condition are all equal; otherwise they stay as separate rows. Each row takes its condition from the raise site on its own path; an "only when <param>" qualifier whose parameter is not on that path is dropped. A response-model validator is never the twin of a request guard: when twins share a message, the request-reachable guard is the exception row and the response-projection twin is dropped, never the reverse. Two rules with the same normalised statement and the same target are one rule (the lower id stays, references to the other are redirected). A pre-empted inner twin is not listed (FA-UC-29). Several raise sites that share a message but differ in condition read as duplicates; that is accepted. **(author's call)**
- FA-RUL-16. Field Limits table. A table "Field Limits" (Field · Limit · Rule id) is built by code on the Feature page, after the mock screens, from the validation rules of the feature's use cases; at most 20 rows, the rest linked to the rule catalogue. The merge key of a limit includes its owner entity, so that "Task title at least 1 character" and "Goal title at least 1 character" are two rows. Rows are unique by (entity, field, limit).
- FA-RUL-17. Operand origin in statements. The origin tag of FA-SIG-15 goes to the phrasing step, attached to the worded form of the operand and not to its raw name. A model-worded statement that says "supplied", "given", "provided", "in the request" or "with the request" about an operand not tagged `payload` is rejected, and the code-built statement is used (the check is per operand, FA-RUL-22). For two `db` operands read at different points (an unlocked read, then a locked read), the code-built statement says "changed between the first read and the locked read". When a guard tests `x is None` or `not x` and `x` was assigned on the same path from a read, get, load or query call, the statement is "the <entity> is not found" (this wording applies only to an entity lookup: `get`, `one`, `first`, `scalar_one` or `scalar_one_or_none`, a `select(Model)` of a whole model, or a select of a primary-key `id` column; a select of another column such as `select(Task.goal_id)` is a nullable value, not a lookup, and gets the code-built condition), with the entity taken from the call's model or table (`select(Goal)`, `session.get(Goal, …)`), else from the callee name without its verb and its `_for_*`, `_row` or `_by_id` suffix; when the assignment is not found, or the entity cannot be named, the code span stays. A **read** is a call made on, or given, the session or store; a name alone is no read (`settings.token.get_secret_value()` is not one). Each "or"/"and" part of a compound condition is treated on its own: a part that is a bare local read gives "the <entity> is not found", any other part stays a code span, and the parts are joined by "or"/"and". A model sentence that says "is None", "is not None" or "is null" for such a rule is refused. Audit round 12 read the output: 24 "is not found" statements, all true to the source. The narrowing to entity lookups (Q-FA-14) was built in wave X9; round 13 confirmed it (BR-GOA-66 moved from vague to correct).
- FA-RUL-18. Clauses of a statement. A "when" clause is dropped when its content words are a subset of the content words of the message ("Invalid token … when the token is invalid"); the raise-site condition is used instead when one exists, else the clause is omitted. When the proof of de-duplication holds on every caller (FA-UC-22 item 3), a model-worded statement that carries "repeat", "duplicate", "unique" or "more than once" about that collection loses that clause; when no clause is left, the code-built statement is used. A guard with a validator envelope follows FA-UC-30.
- FA-RUL-19. Condition of a row of a guard, for rows of one rule and of several rules alike. When the model's sentence for the row is not kept, the row reads "If <condition>, the system shows "<outcome>"." (vi: "hoặc" joins). The condition of a rule comes from these sources, in order:
  1. (a) the rule's own worded "when" clause;
  2. (b) the raise-site condition as a code span; it is preferred over (a) when the rule's clause leaves out a check that the raise site has;
  3. (c) "the <entity> is not found" for `x is None` after a read on the same path (FA-RUL-17).
  A row of two or more rules joins the conditions of its rules with "or"; each "or"/"and" part of a compound condition is treated on its own by the same three sources. A rule with no "when" clause gives (b), then (c), never its guard statement ("Rejected with … (HTTP n)" read as nonsense inside "If …"). The sentence "If the condition is not met" is used only when (a) to (c) all give nothing for a rule (a condition of unknown form, or a span of more than 160 characters). A rule with no user message (a code-only "not found" or "conflict") whose model sentence and repair were both refused tries (c), then (b), before "could not be worded in business terms". Audit rounds 11 and 12 read the output: the 4 multi-rule rows and 7 of the 8 one-rule rows that had no condition now carry a true one; the eighth (BR-GOA-91, unknown form) keeps the old sentence.
- FA-RUL-20. Lead-in of a repaired clause. The repair prompt asks for one clause that completes "The request is rejected when …", and the model may return the lead-in as well. A leading "The request is rejected when" or "Rejected when" (any case, and the vi form) is removed from a repaired clause before it is put after "when"; a clause that is only the lead-in becomes empty. A statement never reads "when The request is rejected when …". Audit round 12: 21 hits in round 11, 0 after.
- FA-RUL-21. Error-code condition on a guard that is not remapped. A guard that is not remapped keeps `Rejected with "<message>"` (X4 M5 stays). One narrow exception: when the guard's condition is an error-code comparison, that is an attribute or call result named `sqlstate`, `pgcode`, `errno` or `code` compared with a literal, the condition is appended as a code span (for example `getattr(cause, "sqlstate", None) == "55P03"`). Any other condition on such a guard is not appended. Decision under the owner's delegation, closes Q-FA-15 **(author's call)**. Confirmed live in slice 23 (BR-GEN-50 shows the 55P03 condition).
- FA-RUL-22. "Given" and "supplied" per operand. The rejection of FA-RUL-17 is decided per operand. The operands are read from the rule's own source condition (the form chosen by FA-RUL-23), and from the fact's recorded condition only when the source form gives none. An operand is matched in a sentence by its worded name and by its stem without a trailing `_id` (`goal_id` matches "goal", "goal id"). Stems of one or two letters are ignored (`Task.id` would give "id", `.is_` would give "is"). Only the clause that holds the word "given", "supplied", "provided" or "in the request" is searched; clauses end at a comma, a semicolon, "and", "or", "when", "if", "unless", "while", "because" or "but". The sentence is rejected when that clause names an operand that is not tagged `payload`. It is kept when it says "given" only about a `payload` operand, even if the rule also has a `db` operand. Known limit: a clause that names a payload operand and also the words of a `db` operand is still rejected.
- FA-RUL-23. Source condition and partial conditions. A rule's condition text is the source form (the longest form of the raise site). A part-by-part form replaces the recorded condition only when it has at least as many comparisons as the recorded one; a recorded condition with strictly more comparisons is kept (BR-GEN-65 lost four of its eight parts before this rule). A recorded condition that is only a placeholder with no comparison is replaced. Live effect not stable: round 14 shows BR-GEN-65 with 4 of its 8 checks again, although slice 26 showed all 8 (Q-FA-16). **(unverified: cause not traced)**
- FA-RUL-24. Code spans and escaping in cells. A table cell is split into code spans (a backtick run closed by a run of the same length, on one line) and text. Inside a span the text is built from the raw source and is not HTML-escaped; only `|` is escaped (once, never doubled) and the span is fenced by backticks. Outside a span `<`, `>` and `|` are escaped as before (FA-PRF-16, AC-133). A span that crosses a line break is not matched, so its `<` is escaped (safe, but it shows `&lt;`). This removed the `&lt;=` that appeared inside 8 code spans in round 13.
- FA-RUL-25. Distinct fact ids for rules of one key. Rule facts that share a fact key but differ in condition or message get distinct ids: a duplicate index is added to the id and never to the key, so no page shows it. This applies to `rule.validation` and `rule.guard` facts (two export checks with the key `export_page.owner_kind_limit` and different messages are two rules, each citing its own file: BR-GEN-68 and BR-GEN-70). Rules with equal condition and message stay one rule with one id. Every other fact kind keeps merging by key (an entity declared in a web type and in a backend model stays one entity). Rule citations and the Traceability rows resolve by fact id, and validation facts of the `custom` constraint also group by their message. Wave X10b first added the suffix to the key of every colliding fact; that split the Task entity into two lifecycles and showed `#n` in Traceability (slice 24), and wave Z1 reverted it to the id of rule facts only (slice 25). Wave Z2 extended the id to guard facts (slice 26).
- FA-RUL-26. Qualifier kept. A model sentence for a rule is refused (then repaired, and if the repair is refused too, the code-built statement adds the raise-site condition as a code span) when an operand of the rule's condition has a distinguishing last segment that the sentence does not name while it names the stem. The segments of an attribute operand are split on `_`; the generic tails `id`, `at`, `on`, `value` and `data` are removed first; at least two words must remain. If the last remaining word (`hash` in `token_hash`) has no word in the sentence and an earlier word (`token`) has, the sentence is refused. A word is present by a prefix match of 5 letters, so a near-synonym counts as named. Known limit: `expires_at` has one word left after its generic tail, so it is not covered. This is a partial answer to Q-FA-11 for attribute-chain qualifiers only. Wave X11. Live in round 14: BR-AUT-13 and BR-AUT-10 keep their qualifiers.
- FA-RUL-27. Try/except-raises guard form. A `try` whose body is one statement that contains a call, and whose `except` clause raises a different exception, is a guard. Its condition is built by code, with no model call, as the code span "`<call> raises <E1> or <E2>`" (the caught types, joined by "or"), for example `ZoneInfo(filter.timezone) raises ZoneInfoNotFoundError or ValueError`. A bare `raise` or `raise e` in the `except` clause stays unrecognised and gives no guard. A `try` body of more than one statement stays form unknown. Wave X11; this resolves BR-GOA-91. Live in round 14: BR-GOA-91 shows the form and "If the condition is not met" appears 0 times.

### 4.4 Entity lifecycles

- FA-STM-01. One fn.state_machine per (entity, status field): states = all values of the enum (or all literals seen); transitions from rule.state_transition, each labelled with the use case titles that perform it; initial state = field default, constructor assignment or column default; final states = states without outgoing transitions.
- FA-STM-02. Rendered by code as stateDiagram-v2; a transition without from is drawn from a [any] pseudo-state; values with no incoming transition are listed under "States without a recorded transition" (no claim that none exists, FA-UC-16).
- FA-STM-03. One machine per (entity, status field) over all declarations of the entity (ORM model, schema, client type): states are the union, in the order of the first enumeration; the initial state is the column default, else the first declared default.
- FA-STM-04. States come from the field's enumeration (FA-SIG-08): the declared type of the field, else an enumeration named <Entity><Field> after normalization (TaskStatus for Task.status).
- FA-STM-05. A value that is not a plain constant (a call such as now(), null, an expression) is not a state. A field with such "transitions" only, and no status-pattern name, has no lifecycle (a soft-delete timestamp is an effect, not a state).
- FA-STM-06. Free assignment. When a state.assign fact (not on_create) lies on the walk of a use case, the machine records that use case in free_in[] and the page states, by code: "The server accepts any of the states above when the <field> is changed in: <use case titles>. A screen may offer fewer values." When the client call site of a use case passes literals for the field (a checkbox that sends done or todo), the page adds "<use case title> sends: <values>." with the call site as evidence. When guards on those walks mention the field, a pointer to the page's rule list follows.
- FA-STM-07. Page parts: States (list, initial marked) · Changes of State (transitions and the sentence of FA-STM-06) · Rules That Depend on the State (rules whose condition names the field or one of its values; at most 12) · Diagram (only with at least one transition) · Traceability (only with rows). A machine with no state, no transition and no initial value gives no page.
- FA-STM-08. States and order. The states of a field are every literal assigned to it, every literal compared with it, and every literal passed as an argument whose parameter is later assigned to the field (one hop). An order edge a → b is drawn when, in one function, a branch guarded by `<o>.f == "a"` (or a dict or match mapping "a" to a call or value) leads to an assignment of "b" to the same field, or to a call that passes "b" into a parameter assigned to the field (one hop into a helper). A chain is drawn when the code sets the states in order on the same path. When no edge is found, the states are listed without edges under the sentence "The order of these states is not determined from the code." (an allowed sentence of absence: it qualifies a diagram). A field whose assigned values are not literals (call results such as `datetime.now(...)`, expressions) is not a state field (FA-STM-05): no lifecycle, and no rule "can change from any state to <expression>". A universe of states without an enumeration is the set of states the code names.
- FA-STM-09. From-state by dominance. The from-state of a transition is taken from a dominating comparison in the same function, plus one hop to the callers: the from-sets of the callers are joined by union, because any caller can be the origin. When no origin is found, no `ANY` edge is drawn and no sentence about the origin is written; the record is "The state is set to <to> in: <use case titles>". The prose of "Changes of State" is built by template only.
- FA-STM-10. Rules that depend on the state, matched on code text only. A rule is listed under "Rules That Depend on the State" (FA-STM-07) only when the field name or one of its values (a quoted state name) occurs in the code text of the rule: its guard condition, its raise-site condition, or the expressions of the fields it reads (the condition or expression text of its source facts). The statement of the rule is never searched, because it is model text and may quote a state that the code does not test. Round 11 listed a goal-progress rule under the Goal lifecycle for that reason; round 12 does not.

### 4.5 Permission matrix

- FA-PRM-01. fn.permission_matrix: rows = roles, columns = use cases grouped by capability; a cell is "allowed" when an auth.permission grants the role on the use case's action, screen, endpoint or handler. Screen-level and class-level permissions inherit downward. A cell is marked "UI only" when the grant or restriction exists only in layer ui (ui_only_permission).
- FA-PRM-02. When no auth.* fact exists, the matrix is replaced by the statement "Permissions were not determined from code" (FA-UC-16).

### 4.6 Test scenarios

- FA-TST-01. fn.test_scenario per use case, generated by code:

| Id | Scenario | Expected result |
|---|---|---|
| TS-<UC>-01 | main flow | postconditions and the success message |
| one per exception | the condition holds | the outcome; no data change when the guard precedes the writes |
| boundary set per numeric or length validation | values at min−1, min, max, max+1 (one table) | rejected / accepted |
| one per role without permission | actor lacks the permission | denied or action not visible |
| one per state outside from | entity in another state | rejected with the guard's message |

  At most 30 per use case (boundary sets count as one).
- FA-TST-02. Existing coverage: test.case facts whose targets intersect the use case's handler or reach are listed. Words are compared after stop words are removed and the rest is stemmed. A listed test marks at most one scenario of the use case as "likely covered": the one with the highest overlap coefficient |A∩B| / min(|A|, |B|) between the test's name words and the scenario's condition or message words, when that value is ≥ 0.5 (ties by Jaccard, then scenario id). A test whose name has a negative word (reject, fail, throw, invalid, deny, error, not, cannot, without, forbidden, unauthorized) never marks the main-flow scenario. A scenario that no test marks has an empty coverage cell; the page does not say that a test is missing (FA-UC-16; changed in 1.3: unit tests of schemas exist that the name match does not find). The page states that coverage is estimated from names.
- FA-TST-03. Scenario titles and steps use the same per-language templates as FA-UC-07; no LLM call is needed.
- FA-TST-04. Additions in 1.4. A stored-data check (FA-UC-28), a pre-empted row (FA-UC-29) and a guard removed by FA-UC-22 or FA-UC-33 give no scenario. The expected result of a scenario is the bound "Shown to the user" text (FA-UC-36) when there is one, else the server message. A row is written only when it has content. In the boundary table of FA-TST-01 the value and the result of every row are escaped as in FA-PRF-14 (FA-PRF-16).

### 4.7 Diagrams built by code

- FA-DGM-01. Every diagram of this profile is built by code from the functional model, as Mermaid text. No LLM writes diagram text. A node label is the business name of the item (entity name, use case title, actor name), never a description sentence, cut at 40 characters. Labels are escaped so that the diagram parses for any repository text (quotes, brackets, pipes, `#`, `<`, `>`); a diagram that fails the syntax check of FR-GEN is not printed.
- FA-DGM-02. Use case flow (sequenceDiagram) on every Use Case page. Participants: the actor, UI (only with a screen), System, Data (only with a read or write), one per external system. One message per main-flow step, in order; writes and reads go System → Data with the entity name; at most 4 exceptions as `break` arms after the step they follow, labelled with the short rule statement. Exceptions removed by FA-UC-22 give no arm.
- FA-DGM-03. Feature map (flowchart LR) on every Feature page: actor → use case → entity, the edge to the entity labelled with C, R, U, D from the use case's write and read steps; a read-only edge is dashed. At most 12 use cases, then the map is split by entity.
- FA-DGM-04. Screen navigation (flowchart) on the Feature page when the capability's screens have at least one ui.navigation between them. **(unverified: no such edge inside one capability in the experiment's slice.)**
- FA-DGM-05. Data (erDiagram) in the Data section of the Feature page: the capability's entities with at most 12 attributes each (name, type, the mark "state" on the status field), and relations from foreign keys. A relation over a nullable key is drawn as optional.
- FA-DGM-06. Context map (flowchart) on the System Overview: actors → capabilities → external systems, edges from the use cases.
- FA-DGM-07. Lifecycle (stateDiagram-v2): FA-STM-02.
- FA-DGM-08. A diagram replaces text. A section that has a diagram or a table does not also carry a paragraph that repeats it (FA-PRF-12).

---

## 5. Profile functional@1

- FA-PRF-01. Enabled per workspace by wiki.profiles: [wiki, functional] (default [wiki]). Profiles share S1–S5c results; planning, writing, validation, publishing and evaluation run per profile; pages are stored with their profile; the profiles publish into one wiki tree per repository (FA-PRF-10), and a run of one profile moves only that profile's part.
- FA-PRF-02. Document types:

| # | Document | Scope | Page key | Built from | LLM writes |
|---|---|---|---|---|---|
| 1 | System Overview | repo | fn-overview | Brief | narrative from the digest |
| 2 | Actors and Permissions | repo | fn-actors | actors, permission matrix | one paragraph per actor |
| 3 | Feature | capability | fn-feature--<cap id> | capability, its use cases, screens, entities | description, how the parts fit |
| 4 | Use Case | command use case | fn-uc--<uc id> | fn.use_case | FA-UC-06 output, nothing else |
| 5 | Screen Specification | screen | fn-screen--<screen key> | fn.screen_spec | purpose and usage notes |
| 6 | Business Rules Catalogue | capability | fn-rules--<cap id> | fn.rule | nothing (statements already phrased) |
| 7 | Entity Lifecycle | entity with a state machine | fn-lifecycle--<entity> (fn-lifecycle--<entity>-<field> when the entity has several machines) | fn.state_machine | one sentence per transition (FA-STM-07) |
| 8 | Jobs, Notifications and Integrations | repo | fn-background | jobs, consumers, notify.send, external systems | business description of each |
| 9 | Test Scenarios | capability | fn-tests--<cap id> | fn.test_scenario | nothing |
| 10 | Business Glossary | repo | fn-glossary | Brief glossary, thing labels | nothing beyond FA-BRF-15 |
| 11 | Open Questions | repo | fn-open-questions | unknowns | nothing |

- FA-PRF-03. Depth. comprehensive: one page per command use case (at most functional.max_use_case_pages, 150; beyond that, the use cases with the fewest steps stay as sections of their Feature page), one page per screen (at most 80, then grouped by capability). concise: use cases and screens are sections of the Feature page; no separate pages. Query use cases are always a table on the Feature page. functional.max_pages (250) caps the profile.
- FA-PRF-04. Outlines (required H2):
  - Use Case: Summary (table: id, goal, actors, trigger, confidence) · Flow (diagram, FA-DGM-02) · Preconditions · Main Flow · Alternative and Exception Flows (table: When · Result · Shown to the user · Rule) · Postconditions · Business Rules · Screens · Test Scenarios (links) · Open Questions (when any) · Traceability.
  - Screen Specification: Purpose · Layout (wireframe when available) · Fields · Actions · Navigation · Messages · Traceability.
  - Feature: What it is for (at most 2 sentences, then the feature map, FA-DGM-03) · Who uses it · Use Cases (table) · Screens (table, navigation diagram, mock screens with their element tables, FA-SCR-02..06) · Data (FA-DGM-05) · Rules (link) · Open Questions · Traceability.
  - System Overview: Purpose and Scope (at most 3 sentences) · Context map (FA-DGM-06) · Capabilities (table: capability, what it does, actors, use cases) · Actors · Roles and Permissions (the matrix of §4.5; only when a role was found; experiment only, Appendix A rule 3) · External systems · Open Questions.
- FA-PRF-05. Writing rules, added to FR-GEN-40:
  1. Business wording; the body has no code identifiers, file paths or framework names. They appear only in the **Traceability** section, as a table item → code location with citations.
  2. Every paragraph, table row and step still has evidence; the publisher renders citations of this profile as collapsed "Evidence" links.
  3. Wording follows confidence (§3.6); every page with inferred or unknown content shows a confidence note at the top.
  4. Behavior comes only from the functional model: the writer does not add steps, rules, roles or states (FA-UC-07 for use cases; for other pages, validation removes sentences that name a role, state, rule id or use case id not in the page's context).
- FA-PRF-06. Code leak check (validation): outside Traceability, a token that equals a symbol name of the graph in camel case, snake case or dotted form (≥ 2 parts), or a path of the snapshot, is a leak; the sentence goes to section repair once, then the token is replaced by its top business label.
- FA-PRF-07. Repos without UI (services, embedded): document 5 (Screen Specification) is skipped; use cases come from endpoints, jobs, consumers, ISRs and tasks with system, timer or device actors; "screen" in outlines is replaced by "interface".
- FA-PRF-08. Context for these pages is mostly structured records, not code. Code excerpts are included only for conditions that need phrasing (±5 lines). Typical cost per repo with 40 screens and 120 use cases: ~120 use case calls (≤ 4K in, ≤ 1K out), ~10 rule batches, ~60 page calls; about 40–80% of the tokens of the developer wiki for the same repo.
- FA-PRF-09. Citation display. A sentence or table cell shows at most 2 citations; a citation is shown as the last two path segments and the line range; consecutive sentences with the same citations show them once, after the last sentence. The Traceability section lists every evidence range without limit. List items that only name an actor or a role carry no citation.
- FA-PRF-10. One wiki tree. The pages of this profile are published into the repository's wiki tree as one top-level section "Functional Specification", placed after the sections of the Wiki profile, with subsections System · Features · Use Cases · Business Rules · Lifecycles · Test Scenarios · Open Questions. A run of one profile replaces only that profile's pages and sections; the other profile's pages stay byte-identical. Removing the functional part leaves the Wiki profile's tree as it was. FA-PRF-01 states the same since 1.2 (decision D-37, §8).
- FA-PRF-11. Feature and System Overview pages receive, besides the Brief, the titles and goals of the capability's use cases and the statements of its rules (worded rules only), so that their text describes behavior and is not a list of sources.
- FA-PRF-12. Less prose. Code cuts the LLM's purpose text to the limits of FA-PRF-04 (a sentence ends at a full stop followed by a space; a citation after the stop stays with its sentence; a stop inside a citation or a number does not end a sentence). Exceptions are a table, not paragraphs. A paragraph that only repeats a table or diagram of the same section is not written. "Who uses it" lists the actors of the capability's use cases when the Brief gives the capability none.
- FA-PRF-13. Names. Page titles, table cells and step texts use an entity's business name only when it has at most 4 words and does not end with a full stop; otherwise they use the entity name (a description sentence is not a name).
- FA-PRF-14. Escaping. Pages of this module are rendered with raw HTML enabled. Every text that comes from the repository or from the LLM and is placed into a page (labels, messages, titles, replacement labels of FA-PRF-06, mock texts, diagram labels) MUST be escaped so that no HTML tag can start; the only raw HTML on a page is the mock markup built by code (FA-SCR-02).
- FA-PRF-15. Presentation by code (1.4). (1) A route path keeps its `{param}` form inside a code span ("DELETE /api/v1/auth/sessions/{session_id}"); it is not humanised. (2) A `{name}` placeholder in a UI label becomes "(name)", one style everywhere; a count placeholder gives "Proposed milestones (count)", never doubled parentheses. (3) Identifiers are split into words and put in lower case; words are never glued ("expectedrevision" is a defect); a CamelCase or UPPER_SNAKE constant is never an entity on a page and never a rule statement. (4) Combined entity labels are one node per entity in maps and "A and B" in text. (5) A label is never cut inside a word: at a word boundary with "…", or not at all when it has at most 60 characters. (6) A check step over several subjects reads "The system checks <subject 1> and <subject 2>."; duplicate subjects in one step are removed. (7) The Goal cell of a use case table is never empty (the template goal fills it). (8) A raw ".;" is written ";".
- FA-PRF-16. Escaping, boundary rows. FA-PRF-14 holds for every table cell without exception. The value and result columns of the boundary-value rows of FA-TST-01, which carry repository text, were not escaped before 1.4; an automated security review found this. Both columns are escaped like every other cell.

---

## 6. Evaluation additions

- FA-EVAL-01. L0 coverage checks of the profile (as pack checks, each_mentioned_in): every ui.screen in a Screen Specification or Feature page; every write entry in a use case; every fn.rule in a catalogue; every auth.role on the Actors page; every rule.state_transition in a lifecycle; every open unknown on the Open Questions page.
- FA-EVAL-02. L1 by code (FR-EVAL-10): "role R can do U" against the matrix; "status goes from A to B" against transitions; "field F is required / at most N" against fn.rule; "message M is shown" against ui.message text.
- FA-EVAL-03. L2 probe templates (answer from facts): "Which roles can {use case}?" · "What happens when {exception condition}?" → message text · "Which states can {entity} move to from {state}?" · "Which screen is used to {use case}?" · "Is {field} required on {screen}?" · "What does {abbreviation} mean?".
- FA-EVAL-04. Brief metrics in the run report: items by confidence, removed_sentences, unknowns raised / resolved / open by kind, naming consensus rate, share of use cases with a truncated_flow note, share of sentences replaced by templates (FA-UC-07/08).

---

## 7. Settings, data, jobs, acceptance tests

**Settings** (workspace): wiki.profiles (string[], default ["wiki"]), brief.consensus_votes (3; 1–5, odd), brief.max_questions (20; 0–50), brief.review (off | on, default off), functional.max_use_case_pages (150), functional.max_pages (250).

**Data.** brief(run_id, repo_id, body JSONB, digest TEXT, stats JSONB, PRIMARY KEY(run_id, repo_id)); brief_alias(repo_id, item_kind, item_id, member_keys JSONB, name, last_run_id); brief_question(id, repo_id, kind, subject, question, impact, status, answer, evidence JSONB, answered_by, run_id). The functional model uses the fact table (kinds fn.*, biz.label). wiki_page gets profile in its key.

**Jobs.** repo.facts (+S3b) → run.link (+S4b) → repo.summarize → repo.rollup → repo.brief (llm, timeout 30 min) → repo.functional (llm, 30 min; only with profile functional) → repo.plan per profile → pages. All calls of a step run in parallel within parallel_requests.

**API.** GET /api/workspaces/{ws}/repos/{repo}/brief (record), GET …/brief/questions (exception queue), POST …/brief/questions/{id}/answer (workspace admin; stored as guidance).

**Acceptance tests** (phase P1d):

| ID | Test |
|---|---|
| AC-70 | Labels: fixture button "Duyệt đơn" bound to an action gives that operation label to the endpoint handler and the service method on its flow; a helper reached from 6 actions keeps only its identifier label |
| AC-71 | Brief verification: a vote sentence "uses Kafka [E2]" with no messaging fact is removed and counted |
| AC-72 | Consensus: three unrelated names from the fake LLM give the fallback name and a capability_naming unknown; two matching votes give their name |
| AC-73 | Self-resolution: an unresolved_contract on dollar-brace {payment.url} is resolved from the compose file with a verified quote; an answer whose quote is not in the excerpts stays open |
| AC-74 | Use case: the "approve order" fixture yields actor MANAGER, precondition status PENDING, steps check stock → update order → transition PENDING→APPROVED → notify, exception "insufficient stock" with its message, postconditions |
| AC-75 | Step lock: an LLM output with an added step is rejected; after the retry the page uses template sentences; steps and order equal the model |
| AC-76 | Rules: a required rule on UI, API and DB merges into one rule with three layers; UI max length 50 vs column length 30 is flagged as an inconsistency |
| AC-77 | Lifecycle: the diagram edges equal the transition facts; an enum value without incoming transition is listed |
| AC-78 | Permissions: the matrix equals the auth.permission facts; a button hidden by role whose endpoint has no permission is marked "UI only" |
| AC-79 | Test scenarios: main, per-exception, boundary, role and state scenarios are generated; an existing test named shouldRejectWhenStockEmpty marks the matching scenario "likely covered" |
| AC-80 | Code leak: a body sentence containing OrderService.approve is repaired or replaced by the business label; Traceability keeps the identifier |
| AC-81 | A backend-only fixture yields use cases from endpoints and a scheduled job with system and timer actors and no Screen pages |
| AC-82 | Enabling functional on a repo already processed for wiki adds 0 summarizer calls for files and reuses the Brief |
| AC-83 | Two runs with the same inputs and a deterministic LLM give identical Brief ids, use case ids and rule ids; renaming one entry keeps the capability id |
| AC-84 | Call resolution: a handler create_task in routes that calls public.create_task through an import gets an exact edge to the function in public; with the import pointing to a file that lacks the function the call is unknown and no edge to the caller's own file exists |
| AC-85 | Type use: a handler with a parameter of class TaskCreate gets that class's validations in its use case; a second class in the same file with another limit on a field of the same name does not appear |
| AC-86 | Labels: key title used in a file that declares namespace tasks resolves to the text of locales/en-us/tasks.json for language en; a message text is never a screen label |
| AC-87 | Client call: createTask() called from a form submit handler and fetchTasks() called on load give two use cases; the action "Load current task" is rejected as trigger of createTask (no common verb); a PATCH call used by a checkbox and by a form gives two use cases |
| AC-88 | Capability and goal: a create-task handler that also recalculates a goal in another component is filed under the task capability, its goal names the task, and the goal update is a conditional side effect worded with "may" |
| AC-89 | Shared error handler: a wrapper mapping NotFound and Conflict gives "not found" to delete-task (raised on its walk) and no such exception to create-task |
| AC-90 | No absence: a use case whose walk has no write prints no "no data is changed"; a use case with one step ends with the coverage line; no page contains "found in code" |
| AC-91 | Rule wording: min_length=1, max_length=500 on a text gives "… must be between 1 and 500 characters long"; max_length=100 on a list gives "… may contain at most 100 items"; a guard with message M gives Rejected with "M" when … with M verbatim |
| AC-92 | Permissions: a handler with an injected guard require_workspace_write gets an auth.permission fact and the precondition "Requires workspace write." |
| AC-93 | Lifecycle: an entity declared in three files with status typed by a literal alias of six values gives one machine with six states in source order and its default as initial; a deleted_at = now() assignment gives no machine; task.status = next_status on the walk of "Edit task" gives the free-assignment sentence naming that use case |
| AC-94 | Citations: no sentence shows more than 2 citations outside Traceability; two consecutive sentences with the same citations show them once |
| AC-95 | One tree: after a functional run on a repo with a published Wiki profile, the Wiki pages are byte-identical, the tree has one more top-level section "Functional Specification", and removing the functional part restores the previous tree |
| AC-96 | Branch qualifier: a guard inside if payload.plan: appears on the create use case as an exception ending "only when a plan is given", after the unqualified exceptions |
| AC-97 | Actors and labels: an endpoint called from a screen has that screen's human actor, not "External client"; a dependency get_redis gives no precondition; TaskCreate.title and GoalCreate.title are labelled "Task title" and "Goal title" when only a milestone form binds a title field |
| AC-98 | Guard direction: if not set(a).issubset(b): raise E("M") gives a statement that rejects when the set is not a subset, also when the LLM answers with the opposite wording of a recorded negated flag; an unrecognised form gives the neutral frame |
| AC-99 | Internal checks: a guard two calls below the handler in a helper reached by three entries is listed under "Internal checks" with no test scenario; the same helper's guard with message "CSRF token is invalid" stays an exception |
| AC-100 | Guard found by code: `if not ok: raise HTTPException(403, detail=_PASSWORD_INCORRECT)` outside every extracted range gives a rule.guard with the constant's message, and the use case whose walk contains the function lists it as an exception; a use case whose walk does not contain the function does not |
| AC-101 | Reachability, literal: a helper rejects more than 100 ids; a use case that calls it with `[task_id]` has no such exception, arm or test scenario, and unreachable[] names the guard and the reason |
| AC-102 | Reachability, omitted argument: a guard under `if idempotency_key is not None` is absent from the create use case whose call omits the argument, and present in the use case that passes a value |
| AC-103 | Reachability, two paths: a helper is reached by two call paths of one use case and only one passes a one-element list; the guard stays |
| AC-104 | Reachability, de-duplication: a guard that rejects duplicate ids is absent from a use case that passes `sorted(set(ids))` |
| AC-105 | Actor: an endpoint with `require_workspace_write` gives "User with workspace write access"; a login endpoint with only a CSRF check gives "Visitor"; neither word appears in the title |
| AC-106 | Shown to the user: the client tests `status === 409` and shows `t('task.conflict')` 3 lines below; both 409 exceptions of the use case show that text; an exception with status 403 shows none |
| AC-107 | Shown to the user, refusals: the test is `status === 409 && code === 'stale_revision'`: an exception with another code gets no text; a status test in a function that belongs to another call gives no text |
| AC-108 | Route result: the service raises TaskConflict("revision is stale") and the route catches TaskConflict and raises 409 "Task changed elsewhere": the exception row shows 409 and the route's message |
| AC-109 | Check step: the guard is `if not allowed: raise` and the LLM writes "The system allows the owner": the step is replaced by "The system verifies <subject>." |
| AC-110 | Mock screen: a screen with 3 fields and 2 actions gives markup with the labels in source order, one primary action, no `input`, `select`, `textarea` or `button` element; a label `<img src=x onerror=alert(1)>` appears escaped |
| AC-111 | Mock rules: the Task form's Title shows the task title rule only, although a goal rule names a field "title"; two length rules on one field show one line; a line "DueInstantOffsetRequired" is not shown |
| AC-112 | Diagrams: a use case with a screen, 4 steps, a write and 6 exceptions gives a sequenceDiagram with participants actor, UI, System, Data and at most 4 `break` arms; an entity whose business name is a sentence is labelled with its entity name; the text passes the syntax check |
| AC-113 | Feature page: "What it is for" has at most 2 sentences; exceptions on a Use Case page are one table with the column "Shown to the user" |
| AC-114 | Coverage: a scenario without a matching test has an empty coverage cell; the page has no sentence that a test is missing |
| AC-115 | Calculation: `progress = done * 100 // total if total else 0` gives "Progress is `done * 100 // total` when `total`, otherwise `0`" with no LLM call |
| AC-116 | Stored-data checks. Given a guard whose tested values are all attributes of rows loaded from storage, or a loop variable over those rows, When the page is built, Then the row is in the table "Consistency checks on stored data", not among the exceptions, the break arms or the test scenarios. Given a guard that tests a query parameter of the route, Then it is a normal exception row with its arm. Given one tested value of unproven origin, Then the row stays a normal exception |
| AC-117 | Pre-empted row. Given two guards on one path where the earlier rejects the same case, When the page is built, Then the later row starts with "Normally pre-empted by E<n>", is not dropped, and has no test scenario. Given an inner guard that repeats the rule of an outer validator, Then one row carries "also checked later at <cite>" and the inner rule is not in the rule list |
| AC-118 | Status. Given a validator of a request-body class and an app handler that returns a literal envelope message, Then the Result reads `422: "<envelope>" (detail: "<validator text>")`. Given a domain exception that no route, router or app handler maps, Then the row says 500 with "framework default", its Shown text is the client fallback, and no row shows status 0 (an unknown status shows "—") |
| AC-119 | Redirect row. Given a callback handler whose six checks all end in a response with a literal 303 and a literal error location, Then one row "any of the 6 checks of this step fails" with Result "Redirect to <location>" replaces six rows |
| AC-120 | Template writes. Given a write behind a branch in another component, Then the step, the postcondition and the side-effect entry read "The system may update <entity> (<fields>) when <gate>" and no clause says why. Given a failure-path action with a known handler, Then it appears only in the Result cell of that handler's row |
| AC-121 | Dead guard. Given `if token: return …` followed on the same path by `if token is None: raise`, Then the raise gives no row. Given an invariant that needs another module's data to be proven, Then the row stays. Given a fact whose function is not on the walk, Then it does not join the use case by name |
| AC-122 | Field Limits. Given `title` with min 1 on a task model and `title` with min 1 on a goal model, Then the table has two rows, "Task title" and "Goal title", and no row appears twice; the table has at most 20 rows |
| AC-123 | Enabled/Disabled. Given `disabled={refreshing}`, Then the cell reads "Disabled when refreshing is set", never "Enabled when". Given a condition of six operands that is at most 160 characters, Then it is shown whole; given a longer one, Then it is cut at an operand boundary and ends with "…". Given a checkbox with `disabled` drawn in a list item, Then the cell exists |
| AC-124 | Navigation and controls. Given `router.push(\`/goals/${id}\`)`, Then a ui.navigation fact with the path `/goals/{id}` exists, and a path with no screen is an external-path node. Given a local component `TitleField` whose root element is an `input` of type text, Then its field has control "text" and not "text (assumed)" |
| AC-125 | Fresh identity. Given a reconcile helper that writes a goal only when `new_task.id in stored_ids` and `new_task.id` comes from `uuid4()` in this call, Then the create use case has no such write, step, postcondition or side-effect line, and unreachable[] names the reason. Given an id loaded from storage in the same comparison, Then the write stays |
| AC-126 | Shown text. Given two use cases that call the same client function from two screens, each with its own error text, Then each row shows only the text read from the error value of its own mutation, also when the panel is a sibling component that receives the error as a prop. Given a text on a screen that reads another mutation, Then it is not shown on this use case. Given no binding, Then the cell is "—" |
| AC-127 | Rule merge. Given two raise sites with the same message and different conditions, Then there are two rows, each with the condition of its own site. Given a request guard and a response-model validator with the same message, Then the request guard is the row and the validator is not its twin. Given a login handler with a per-address throttle row and a lock row of the same message, Then both rows remain |
| AC-128 | Remap per use case. Given a route that catches a lock error and raises 503, Then the use case shows 503 with the raise-site condition ("when the owner row lock is not available"), and the raw rule id with its 409 text is not in the use case's rule list while the Rule cell of the row agrees with the list. Given a "not found" exception with no raised message that the route maps to 404, Then its rule id stays in the list |
| AC-129 | Operand origin. Given a guard `task.goal_id != locator` where `locator` is the result of an unlocked read in the caller, Then no statement says "supplied with the request"; given two reads (unlocked, then locked), Then the code-built statement says "changed between the first read and the locked read" |
| AC-130 | Statements. Given the message "CSRF token is invalid" and the model clause "when the CSRF token is invalid", Then the clause is dropped. Given a de-duplicated argument and a model statement with "or repeat …", Then the clause is removed. Given a row of two rules whose model clause is missing, Then the row reads "<clause 1> or <clause 2>" and never "If the condition is not met". Given `goal is None` after a `get` call for a goal, Then the statement reads "the goal is not found" |
| AC-131 | Lifecycle. Given `phase` set to ten literals by helpers one hop apart, Then all ten are states and the edges follow the order the code sets; given no order, Then the states are listed without edges under "The order of these states is not determined from the code."; given `deleted_at = now()`, Then no lifecycle. Given a state set in a function whose callers have different from-states, Then the from-set is their union, and no `ANY` edge is drawn |
| AC-132 | Placeholders. Given the route `DELETE /api/v1/auth/sessions/{session_id}`, Then the code span keeps `{session_id}`. Given a label "Proposed milestones {count}", Then it reads "Proposed milestones (count)" with no doubled parentheses. Given the key `SESSION_COOKIE`, Then it is not an entity on any page |
| AC-133 | Escaping. Given a validation message `<img src=x onerror=alert(1)>` that reaches a boundary-value row (value or result), Then the cell shows it escaped and no HTML tag starts in any table cell of the page |
| AC-151 | State-dependent rules (FA-STM-10). Given a rule whose model statement quotes the state "completed" while its guard reads a milestone `completed` flag of another entity, When the Goal lifecycle page is built, Then the rule is not listed under "Rules That Depend on the State". Given a guard whose condition tests `status == "active"`, Then it is listed. Given a calculation whose source expression reads the status field, Then it is listed |
| AC-152 | Lead-in (FA-RUL-20). Given a repair answer "The request is rejected when the goal is not found" for a guard, When the statement is built, Then it reads "… when the goal is not found" and never "when The request is rejected when". Given an answer that is only the lead-in, Then the clause is empty and the code-built condition is used |
| AC-153 | Sources of a row's condition (FA-RUL-19). Given a row of one rule with no model sentence and the rule's clause worded, Then the row reads "If <clause>, the system shows …". Given a rule whose clause leaves out a check that its raise site has, Then the raise-site code span is used. Given `goal is None` after a `get` call made on the session, Then the condition is "the goal is not found". Given `row is None or row.expires_at <= now`, Then each part is treated on its own ("the <entity> is not found or `row.expires_at <= now`"). Given none of the three, Then "If the condition is not met" is the only case in which that sentence appears |
| AC-167 | Not-found wording (FA-RUL-17). Given a guard `goal is None` after `session.get(Goal, id)`, Then the statement says "the goal is not found". Must not fire: given the guard `locator is None and not await session.scalar(select(Task.id)…)` where `locator` is `select(Task.goal_id)` (a column select), Then the "not found" words are not used for `locator` and the condition is built from the code (BR-GOA-66). A select of the primary-key `id` column still counts as a lookup |
| AC-168 | Error-code condition (FA-RUL-21). Given a guard that is not remapped, with a message and the condition `getattr(cause, "sqlstate", None) == "55P03"`, Then the row reads `Rejected with "<message>"` and the condition as a code span. Must not fire: given a guard that is not remapped with the condition `x is None`, Then no condition is appended and the row keeps the message alone |
| AC-169 | "Given" per operand (FA-RUL-22). Given the guard of BR-GOA-46 (`goal_id` read from the database, `task_id` from the payload) and the sentence "Rejected when no goal is given and no task …", Then the sentence is rejected and the code-built condition is used. Must not fire: "Rejected when no task ID is given and the goal is absent" (a payload operand only) is kept; a rule with an operand of two letters or fewer in its stem is not matched by that stem |
| AC-170 | Partial condition (FA-RUL-23). Given a recorded condition of 8 comparisons and a part-by-part form of 4, Then all 8 stay. Must not fire: given a fuller source form than the recorded one, Then the source form is used; given a recorded placeholder with no comparison, Then the source form replaces it |
| AC-171 | Code spans (FA-RUL-24). Given the condition `auth_session.expires_at <= datetime.now(UTC)` in a cell, Then the span shows `<=` and no `&lt;` is inside it. Must not fire (security): given `<script>alert(1)</script>` outside a span, Then the cell shows it escaped and no HTML tag starts in any cell; a `|` inside a span is escaped once |
| AC-172 | Distinct fact ids (FA-RUL-25). Given two export guards with the key `export_page.owner_kind_limit`, one per module and with different messages, Then there are two rules, and each rule row and each Traceability row cites only its own file (BR-GEN-68, BR-GEN-70). Must not fire: an entity `Task` declared in a `.ts` type and a `.py` model stays one entity and one lifecycle page, and no page text contains `#1` or `#2`; two guards with equal condition and message stay one rule |
| AC-178 | Qualifier kept (FA-RUL-26). Given the rule `auth_session.token_hash == x` and the model sentence "Rejected when the session token matches", Then the sentence is refused and repaired; if the repair is refused too, the statement is code-built with the condition as a code span. Must not fire: "Rejected when the session token hash does not match" is kept; the operands `goal_id`, `created_at`, `x.value` and `x.data` (generic tails, one word left) never fire; a sentence that names `expires` for `expires_at` is not checked (known limit) |
| AC-179 | Try/except-raises (FA-RUL-27). Given `try: tz = ZoneInfo(filter.timezone)` followed by `except (ZoneInfoNotFoundError, ValueError): raise HTTPException(400, "Invalid timezone")`, Then the rule reads "when `ZoneInfo(filter.timezone) raises ZoneInfoNotFoundError or ValueError`" with no model call, and "If the condition is not met" does not appear. Must not fire: an `except` that is only `raise` or `raise e` gives no guard; a `try` body of two statements stays form unknown |
| AC-180 | Condition-check step (FA-UC-38). Given a condition-check step with a rule BR-AUT-18 and no catcher message, whose model sentence is not kept, Then the step reads "does not break this rule: BR-AUT-18: Rejected with "<message>" when <condition>". Must not fire: a step whose model sentence passes the checks is left as it is; a step that has a catcher `shown` message keeps that message |

---

## 8. Changes this version asks of the main spec

These are proposals until the owner accepts them; the main spec (v1.6) is not edited by this companion.

| # | Proposed change | Source |
|---|---|---|
| 1 | New decision D-37: all enabled profiles publish into one wiki tree per repository; the functional profile is one top-level section; a run of one profile never rewrites another profile's pages (FA-PRF-10). FR-PROF-05 "publishing … separately" is read as "separately per profile part of the same tree" | Owner (2026-12-09: one wiki, not separate wikis) |
| 2 | New decision D-38: pages never state absence from missing facts (FA-UC-16); applies to both profiles | Author's call, from the first accuracy check (21 % wrong statements, most of them "no …" sentences) |
| 3 | FR-FACT: the graph input SHOULD give resolved imports per file; when it does not, the fact layer resolves calls by FA-SIG-05 | Author's call |
| 4 | Fact kinds state.assign (FA-SIG-09) and literal-union data.enum (FA-SIG-08) added to the core kinds of the pack companion | Author's call |
| 5 | New decision D-39: fresh identity. An id generated in this call cannot be in data loaded before it; a gate made only of such tests is false for that use case (FA-UC-33). This reverses the ruling of the round-seven diagnosis that no sound rule existed. Costs: a write that a later concurrent request could trigger is not shown on the create page; it is shown on the page of that other request | Owner's goal (no issue left), audit round seven; confirmed by rounds eight to ten (no W from this rule) |
| 6 | New decision D-40: rules are for accuracy. A rule is added when it removes or corrects a statement that the source contradicts. A loss of completeness that a rule causes is restored only by narrowing that rule, never by switching it off or by adding a second rule on top. Round ten applied it: X6 item 3 dropped 13 correct rule-list entries, and FA-UC-35 narrows it | Author's call, from the cost seen in rounds eight and ten |

Open points raised by the runs (to be numbered in the main spec's list when accepted):

| # | Open point | What the runs showed |
|---|---|---|
| Q-FA-1 | Reachability of a guard per entry point. FA-UC-22 (1.3) decides it for omitted or literal arguments, collections of known size and de-duplicated values, in the language the analyser parses (Python in the experiment); 1.4 adds schema size bounds (FA-UC-37), stored provenance (FA-SIG-16), a catcher that does not re-raise, fresh identity (FA-UC-33) and same-name dead guards (FA-UC-34). Still open: arguments derived by computation, validator order, and client-side languages | plain static analysis on the product's graph (constant propagation over the call graph); done in part |
| Q-FA-2 | Order of checks and which message the user sees: schema validators run before service code; an error-mapping layer turns exceptions into status codes; the UI maps error keys to locale texts. Pages quote API messages where the user sees a UI text | needs the client-side error mapping as facts (ui.message bound to an error key) |
| Q-FA-3 | Closed in 1.3 by FA-RUL-13: 12 of the 13 calculation rules of the slice get a statement built by code; a formula that spans several statements still goes to the LLM | — |
| Q-FA-4 | Actor and intent are not in code: "User (not determined)" and "External client" remain where no permission subject exists | guidance notes or an answered open question (FA-BRF-33) |
| Q-FA-5 | Invariants that span modules (deleting a goal detaches its tasks first, so a task's goal always exists) make some guards unfireable; the model cannot know | whole-program data flow; out of scope for v1 |
| Q-FA-6 | Closed in 1.3 for the measured prompts: roll-up in levels and rule batches by tokens (FA-RUL-14; generation companion §3) bring the largest prompt of a slice run to 4.5K tokens (rule batch); the whole-repository figure is in Appendix A.3 | — |
| Q-FA-7 | Lifecycles of entities whose states are plain strings set in several modules (account deletion phases, owner state) are built from string matches, not from the state machine; audit round six found 7 wrong statements on two such pages | a lifecycle only from an enumeration or a transition table; otherwise a list of observed values with no edges |
| Q-FA-8 | The guard scan of FA-SIG-10 is line based: it misses a raise in an `else` branch and a raise not under an `if`; validator errors of schema classes arrive with no subject | the same scan on the syntax tree of the product's analyser |
| Q-FA-9 | Mock screens show source order, not layout, and the control kind is assumed when a component library hides it | layout facts (FR-FACT-31) where the pack can read them; a per-library control table |
| Q-FA-10 | Goal sentences of use cases fall back to the template shape ("<Actor> accept plan (Goal)") when the model returns the template. No sound rule: it is model output. A check can only flag the shape and ask again. Nine use case goals in round ten. Round 14 found every sampled use case goal is the template sentence, which is worse than round 10 | **no sound rule** |
| Q-FA-11 | A model rewording drops a qualifier ("no active account" becomes "no account"; "the task reference is missing" for a lookup key). Three statements in round ten. The change is not a fact lost from the index, so no code fact can detect it in general. **Partly resolved** in wave X11 by FA-RUL-26 for attribute-chain qualifiers (`token_hash`, AC-178): BR-AUT-13 and BR-AUT-10 keep theirs in round 14. Not covered: `expires_at`, and a qualifier that is not the last segment of an attribute operand | **partly resolved** (author's call, under the owner's delegation) |
| Q-FA-12 | Guards whose reachability depends on data: a guard that fires only for values the request cannot produce, or that depend on rows written by another module. FA-UC-22, FA-UC-33 and FA-UC-37 decide the provable shapes; the rest is "not decided" and the row stays | **no sound rule** beyond those shapes (whole-program data flow) |
| Q-FA-13 | Invariant raises other than same-name truthiness (FA-UC-34): a raise that another module's invariant makes dead, such as a check on a hashed or derived value. Two rows named in round eight stay | **no sound rule** |
| Q-FA-14 | **Resolved** in wave X9, confirmed in round 13 (BR-GOA-66 moved from vague to correct). The not-found wording (FA-RUL-17) read a nullable column as "not found": in BR-GOA-66 the guard is `locator is None and not await session.scalar(select(Task.id)…)`, where `locator` is `select(Task.goal_id)`. FA-RUL-17 now applies the wording only to entity lookups; a column select gets the code-built condition (AC-167) | **resolved** (author's call, under the owner's delegation) |
| Q-FA-15 | **Resolved** by a narrow exception, X4 M5 stays. A guard that is not remapped keeps `Rejected with "<message>"`; when its condition is an error-code comparison (`sqlstate`, `pgcode`, `errno`, `code` against a literal), the condition is appended as a code span (FA-RUL-21, AC-168). Confirmed live in slice 23: BR-GEN-50 shows `getattr(cause, "sqlstate", None) == "55P03"`. Round 13 read the 9 rows with the 55P03 condition as correct (model wording); the code path itself was first seen live in slice 23 | **resolved** (author's call, under the owner's delegation) |
| Q-FA-16 | The fuller condition of FA-RUL-23 is not stable across runs. Round 14 (slice 27) shows BR-GEN-65 with 4 of its 8 checks again; slice 26 showed all 8. Cause unknown **(unverified: not traced)**. The next run that shows it should compare the recorded and the source forms of this rule before the choice of FA-RUL-23 | **open** |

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
| Pack extractors for §1 facts | none | the same per-file call also returns the §1 facts as JSON with {start, end, quote}; code keeps a fact only when its quote occurs (whitespace-normalized) in the file within start−3 … end+3 (quote grounding). i18n files, test names and route tables are parsed by plain code where trivial |
| Linker, flows | none | BFS over the resolved calls from each entry, depth ≤ 6 |
| Summaries | none | the per-file call also returns purpose (FR-GEN-10 shape); component = directory |
| Queue, PostgreSQL | task registry in memory | results kept in the existing wiki cache JSON next to the pages (brief, functional_model) |

**Experiment-only rules.** (1) A fact that passes quote grounding counts as exact for §3.6, so "confirmed" in the experiment means "quoted from the file", which is weaker than a parser fact; H1 results are read with that in mind. (2) Small files are not skipped: every code file with at least 3 non-blank lines goes to the per-file call, because no parser supplies its facts. (3) The permission matrix (§4.5) is shown as a section of System Overview, because document 2 is not in the page list. (4) One wiki per repository and language: the functional pages are merged into the repository's wiki cache file under one top-level section (FA-PRF-10) and the pages written by the original engine are not touched; removing the functional part restores the file's previous tree. Regenerating the code wiki with the original engine replaces the file, so the functional part is generated again after it. The evaluation writes its results to its own directory. (5) Function ranges returned by the extraction call can end early (16 of 226 Python functions on the test slice, mostly functions that cross a chunk boundary), which drops every call after the recorded end; after extraction, code extends each range to the function's real end (indentation for Python, brace matching for TypeScript and JavaScript; a range is only extended) and scans the added lines for calls. The product's graph input has true ranges and does not need this. (6) Write effects, enumerations, injected guards and status assignments that the extraction call missed are added by small plain-code idiom tables (FA-SIG-07..09); in the product these are pack extractors.

**Scope.** New wiki type functional next to comprehensive / concise in the wiki task request. New package api/services/wiki/understanding/ with: signal extraction (per-file call + quote grounding), label propagation (§2), Brief (§3.2–3.6, unknown resolution limited to unresolved_contract, component_purpose, capability_naming), functional model (§4.1, 4.3, 4.4, 4.5, 4.6), functional page generation (§5 documents 1, 3, 4, 6, 7, 9, 11) built from the model without RAG, with step lock and slot check. Task states gain UNDERSTANDING before DETERMINING_STRUCTURE; for type functional the structure is built by code from the model. Existing types keep working unchanged.

**Out of scope for the experiment:** PostgreSQL, OpenSearch, packs, redaction, the queue, L1 judging, cross-run stability, Screen Specification wireframes.

**Test repos.** (1) A fixture app written for the test (about 20 files: an Angular-style UI with an i18n file, a Spring-style backend, a SQL migration, unit tests) implementing "create order" and "approve order" with roles, a stock guard, status transitions and a notification, plus a golden file listing the expected capabilities, use cases, steps, exceptions, rules and transitions. (2) deepwiki-open itself (Next.js UI + FastAPI), as a real repo without a golden file, read by a person.

**Checks.** Unit tests with a deterministic fake LLM for AC-70, 71, 72, 73, 74, 75, 76, 77, 78, 79, 80, 83 at experiment scale. One end-to-end run on the fixture with the configured generator model, reporting H1–H3 measures and the page output. Expected: capability recall and precision ≥ 0.8 on the fixture; every golden step and exception present; no page sentence without evidence; largest prompt ≤ 8K tokens.

**Constraints.** The local clone has uncommitted user changes (api/chat/_stream.py, api/clients/anthropic.py, api/config/embedder.json, api/config/generator.json, api/rag/pipeline.py, tests/test_token_budget_embeddings.py): they must not be reverted or overwritten, and nothing is committed in that clone.

### A.2 Results on a real repository

Repository: a private web application, 3,047 files, 1,491 sent to the model (3.5 M source tokens), Python (FastAPI) backend and TypeScript (Next.js) front end with locale catalogues. One small model was used for every call. A slice of five directories (tasks, goals, sign-in, account, one locale; 64 files) was regenerated after every fix wave in about 2 minutes, and its pages were read against the source by a reviewer model of a higher tier, statement by statement (18 pages per round; each statement is correct, wrong, unsupported or vague; each citation right, near, wrong or missing).

| Round | Algorithm state | Statements | Correct | Wrong | Vague | Citations right / wrong |
|---|---|---|---|---|---|---|
| 1 | v1.1 of this document | 299 | 55.9 % | 20.7 % | 22.7 % | 56.2 % / 21.1 % |
| 2 | + FA-SIG-05, 06, FA-UC-09..16, FA-RUL-08 | 633 | 61.6 % | 13.7 % | 24.6 % | 68.2 % / 8.5 % |
| 3 | + FA-RUL-06, 07, 09, FA-UC-13, 15, FA-SIG-07 | 592 | 65.4 % | 14.0 % | 20.4 % | 66.9 % / 10.1 % |
| 4 | + FA-STM-03..07, range repair (rule 5), FA-RUL-10, FA-UC-18..20, FA-LBL-08 | 798 | 63.8 % | 15.4 % | 20.4 % | 68.2 % / 5.0 % |
| 5 | + FA-RUL-11, FA-UC-21, FA-STM-06 wording | 747 | 65.5 % | 6.3 % | 28.0 % | 65.6 % / 5.6 % |

How to read it:

1. The pages carry 2.5 times more statements than at the start, and the share of wrong statements fell from 20.7 % to 6.3 %. The share of correct statements stayed near 65 %: from round 4 to round 5 most wrong statements were removed or replaced by a neutral line, not corrected, so the vague share rose. Round 5 was read before FA-RUL-12; 20 of its vague statements ("could not be worded") are gone in the run after it.
2. The largest single gains came from facts, not wording: import-based call resolution (exact call edges on the slice 0 → 122), type use, and the repair of function ranges (157 calls added on the slice) put the real checks, the write step and the side effects on the update and delete use cases.
3. Statements of absence were the largest error class of round 1 and are gone (FA-UC-16).
4. Lifecycle pages: with FA-STM-03..07 the two main entities have no wrong statement; the remaining errors are on a background-job entity whose phase sequence is written as string assignments in a loop.
5. Remaining error classes are listed as Q-FA-1..6 in §8. The reviewer's judgement: reachability per entry point, order of checks, what the client sends, formulas and the mapping of errors to UI texts can be decided by static analysis; actor and intent, and invariants that span modules, cannot be read from code.

Whole repository, last run (final algorithm):

| Measure | Value |
|---|---|
| Run time | 24 minutes for the functional part (extraction from cache: 1,435 files, no new extraction call); the extraction itself took about 3 hours once at 8 parallel requests |
| Model calls | 895 calls, 2.67 M tokens in, 0.44 M out; one model id in every call |
| Model | 25 capabilities, 462 use cases (2,481 steps), 201 entities, 10 actors, 482 entries |
| Call edges | 8,429 exact, 10,488 inferred, 3,261 ambiguous, 28,979 unknown (mostly library calls) |
| Pages | 250 functional pages (the cap): System 1, Features 26, Use Cases 121, Business Rules 26, Lifecycles 50, Test Scenarios 25, Open Questions 1; the other use cases are sections of their Feature page |
| One wiki | the 15 pages of the original engine are byte-identical before and after; the tree has one more top-level section |
| Citations (by script) | file exists 100 %, line range valid 99.94 %, with line range 99.75 % |
| Failures | 0 failed pages, 0 phrasing errors; 2,706 sentences from templates (steps and exceptions the slot check refused or that need no model); 139 of about 5,700 rules not worded |
| Largest prompts | repo roll-up 22.0K tokens, rule batch 11.9K, component roll-up 8.9K; all others under 8K (Q-FA-6) |

### A.3 Results after 1.3 (audit round six, mock screens, diagrams)

Round six read the same sample as round five, plus the new page elements. The reviewer read 1,090 statements of the slice run made before the last fixes (FA-UC-22 items 2–4, FA-UC-25, FA-TST-02 as changed).

| View | Statements | Correct | Wrong | Vague |
|---|---|---|---|---|
| Round 5 | 747 | 65.5 % | 6.3 % | 28.0 % |
| Round 6, the element types of round 5 | 791 | 69.8 % | 7.2 % | 22.6 % |
| Round 6, all elements | 1,090 | 71.5 % | 6.6 % | 21.6 % |

New elements, round six (correct / wrong / unsupported / vague):

| Element | Statements | C / W / U / V |
|---|---|---|
| Exception rows (When and Result) | 106 | 71 / 20 / 0 / 15 |
| "Shown to the user" cells (filled on 8 of 106 rows) | 8 | 7 / 1 / 0 / 0 |
| Sequence diagram arrows | 129 | 89 / 9 / 1 / 30 |
| Feature map edges | 53 | 43 / 1 / 0 / 9 |
| ER attributes; relations | 39; 2 | 39 / 0 / 0 / 0; 1 / 1 / 0 / 0 |
| Mock screen elements | 45 | 41 / 2 / 0 / 2 |
| Rules shown on mock screens | 23 | 7 / 1 / 0 / 15 |
| Context map edges | 15 | 9 / 0 / 0 / 6 |
| Rules from guards found by code (FA-SIG-10) | 27 | 23 / 0 / 0 / 4 |
| Actor cells of use cases | 12 | 12 / 0 / 0 / 0 |

How to read it:

1. Mock elements, ER attributes, feature map edges and actor cells are built by code from facts and are mostly correct. The weak new element is the exception row: 20 of 106 wrong.
2. The wrong share did not fall in round six. The cause was one rule: FA-UC-21 (internal checks) had hidden shared guards, and its removal brought them back on every use case that calls the helper (28 wrong statements). FA-UC-22 items 2–4 were added after this reading; on the slice they remove 26 more guards that the source proves unreachable (exception rows 223 → 193).
3. Ten wrong statements showed the message of the inner check where the route returns another one (FA-UC-25); eleven were "no matching test found" lines for scenarios that unit tests cover (FA-TST-02 as changed).
4. The vague share fell because exception paragraphs became table rows and repeated paragraphs were removed (FA-PRF-12); words outside tables, code and diagrams on a use case page fell by about 45 %.
5. Rules shown under mock fields were mostly vague (raw conditions such as `disabled`); FA-SCR-04 was tightened after this reading.
6. Not decided by code and still wrong: guards whose reachability depends on data (Q-FA-1), order of validators (Q-FA-2), lifecycles from string matches (Q-FA-7).

Whole repository, run after all rules of 1.3:

| Measure | Value |
|---|---|
| Run time | 36 minutes for the functional part, extraction from cache |
| Model calls | 1,127 calls, 3.24 M tokens in, 0.60 M out; one model id in every call |
| Model | 25 capabilities, 462 use cases, 201 entities, 482 entries; 1,138 guards added by FA-SIG-10 |
| Pages | 250 functional pages; the 15 pages of the original engine are byte-identical before and after |
| Diagrams and mocks | 415 sequence diagrams, 26 flowcharts (feature maps, context map), 16 ER diagrams, 35 state diagrams; 72 mock screens; no form or script element on any page |
| Citations (by script) | file exists 100 %, line range valid 99.94 %, with line range 99.72 % |
| Failures | 0 failed pages, 0 phrasing errors; 293 rule repair calls, 235 accepted |
| Largest prompts | component part 7.9K tokens, roll-up group 7.9K, component 7.6K, capability naming 7.5K, rule batch 5.9K; all under 8K |
| Rendering (browser, one feature page of the slice) | 4 diagrams drawn with no syntax error; 4 mock screens drawn, controls visible in the dark theme |

Recheck after the last fixes (the reviewer re-read every changed, new and removed statement of the same sample on the next slice run; unchanged statements keep their class):

| View | Statements | Correct | Wrong | Vague |
|---|---|---|---|---|
| All elements | 1,011 | 70.5 % | 2.9 % | 26.6 % |
| Element types of round 5 | 719 | 66.1 % | 3.2 % | 30.7 % |
| All elements, without the test scenario page | — | 74.6 % | 2.9 % | 22.5 % |
| Exception rows | 91 | 69 correct, 9 wrong, 13 vague | | |
| Mock screen elements; rules on mocks | 43; 13 | 42 correct, 0 wrong, 1 vague; 4 correct, 0 wrong, 9 vague | | |

1. Of the 72 wrong statements of round six: 6 are now correct, 30 are removed (all 24 dropped guard rows were checked against the source, and each removal is right), 11 are now vague, 25 are still wrong. Four new wrong statements appeared.
2. The 29 wrong statements that remain: guard reachability that depends on data or on a path the analyser does not decide (11), the inner message where validator order decides what the user gets (8), text carried from the LLM that the cited code does not say (4), effects the create path never runs (3), a UI text taken from another action of the same component (2: the delete-conflict text on the update page, a limit of FA-UC-24 rule (b)), a read/write letter on the feature map (1).
3. The vague share rose because an empty coverage cell on the test page is counted as vague where round six counted "no matching test found" as wrong.
4. Facts lost by the fixes, to restore in the product: the rule "confirmation must equal the password" is no longer shown at the confirmation field (it belongs to no single field, FA-SCR-04); the enable condition of an action that was merged into its field (FA-SCR-03) is dropped with the action; numeric limits that stood in the long purpose text are now only in the rule catalogue.
5. Lifecycle pages built from string matches are still wrong on two entities (Q-FA-7).

### A.4 Results after 1.4 (audit rounds 7–12)

The slice is 5 directories of the same web application as in A.2 and A.3. One small model was used for every call, and the largest prompt of every run stayed under 8K tokens. After each fix wave (X1 to X8) the slice was regenerated and a reviewer model of a higher tier read it against the source, statement by statement, as in A.2. Counts are by hand, about ±5 %. Unchanged statements keep the class of the earlier round. The start row is the recheck of A.3.

| Round | Run | Fix wave read | All elements | C | W | V | Old element types | C | W | V |
|---|---|---|---|---|---|---|---|---|---|---|
| start (recheck of A.3) | slice 15 | – | 1,011 | 70.5 % | 2.9 % (29) | 26.6 % | 719 | 66.1 % | 3.2 % (23) | 30.7 % |
| 7 | slice 16 | X1, X2 | 1,064 | 72.8 % | 1.9 % (20) | 25.3 % | 785 | 70.6 % | 2.5 % (20) | 26.9 % |
| 8 | slice 17 | X3, X4 | 1,021 | 72.4 % | 3.5 % (36) | 24.1 % | 723 | 69.6 % | 2.6 % (19) | 27.8 % |
| 9 | slice 18 | X5 | 1,035 | 74.9 % | 0.4 % (4) | 24.7 % | 758 | 72.0 % | 0.5 % (4) | 27.4 % |
| 10 | slice 19 | X6 | 1,040 | 74.7 % | 0.0 % (0) | 25.3 % | 746 | 71.2 % | 0.0 % (0) | 28.8 % |
| 11 | slice 20 | X7 | 1,055 | 75.5 % | 0.1 % (1) | 24.5 % | 761 | 72.1 % | 0.1 % | 27.7 % |
| 12 | slice 21 | X8 | 1,054 | 76.9 % | 0.0 % (0) | 23.1 % | 760 | 74.1 % | 0.0 % | 25.9 % |
| 13 (scoped, estimate) | slice 22 | X9 | 1,054 | 76.9 % | 0.0 % (0) | 23.1 % | – | 74.2 % | 0.0 % | 25.8 % |
| 14 (full audit) | slice 27 | X11 | 1,053 | 78.5 % | 0.1 % | 21.4 % | 760 | 76.6 % | 0.0 % | 23.4 % |

"Old element types" are all elements except sequence arrows and break arms, Shown cells, feature-map edges, mock elements and mock rule cells, ER items, Field Limits rows and stored-data rows. They are the types of round five, so that rounds compare.

Two groups that moved most:

| Group | Round 7 | Round 8 | Round 9 | Round 10 |
|---|---|---|---|---|
| Exception rows (n: C / W / V) | 99: 86 / 7 / 6 | 92: 79 / 4 / 9 | 98: 87 / 2 / 9 | 98: 84 / 0 / 14 |
| Shown cells (n: C / W / V) | 13: 13 / 0 / 0 | 40: 29 / 11 / 0 | 17: 17 / 0 / 0 | 29: 29 / 0 / 0 |

How to read it:

1. W fell from 2.9 % to 0 over four rounds, and C rose from 70.5 % to 74.7 %. The rules of FA-UC-28..37, FA-RUL-15..19 and FA-STM-08..09 are the ones that survived these audits.
2. Waves X3 and X4 caused a regression: W rose from 1.9 % to 3.5 % in round 8. Of the 36 W, 34 were new. Three causes made 34 of them: the shown text was bound by the client function, so the text of a task list was shown on a task form (23 W, with one break arm and 11 test rows); rules were merged by message across raise sites with different conditions (6 W); and a `disabled` expression was worded "Enabled when" (5 W). Wave X5 fixed all three (FA-UC-36, FA-RUL-15, FA-SCR-07). In round 9, 35 of the 36 were gone: 20 fixed, 11 removed with the wrong text, 4 now vague.
3. Round 9 found 3 new W, all one cause: a guard operand worded from its parameter name without its origin ("supplied with the request" for a database read). Wave X6 closed it with the origin tags (FA-SIG-15, FA-RUL-17). The remaining W of round 9 (a raw rule id on a remapped use case) was closed by FA-UC-35.
4. W reached 0 of 1,040 elements in round 10. The reviewer's verdict was that no sound accuracy rule is left with more than one instance. Round 10 found no new W outside the sample either.
5. Completeness was lost and restored three times. Round 8: 7 real facts were lost by the rule merge (for example an "at most 100 references" row on the edit-goal and accept-plan use cases, the login per-address throttle row, the change-password 401 cases). Wave X5 restored them (FA-RUL-15). Round 9: 12 correct Shown cells were lost because the trigger scope was too narrow, and the remapped rows lost their raise-site condition. Wave X6 restored the cells (FA-UC-36) and the condition (FA-UC-35). Round 10: 13 correct rule-list entries were dropped by the remap rule (it fired on domain exceptions with no message), 3 multi-rule rows had no condition, and 7 conditions were a bare local name. Wave X7 narrowed the remap rule (FA-UC-35) and built the missing conditions (FA-RUL-19, FA-RUL-17); round 11 read the output: all 13 entries are back, and the list and the Rule cells agree on all 71 pages.
6. C stayed flat from round 9 to round 10 (74.9 % to 74.7 %) and fell 0.8 points on old types, because of those completeness losses. D-40 states the policy: the loss is repaired by narrowing the rule.
7. The "—" in 153 Shown cells of round 10 is by design (FA-UC-36). It reads as "nothing is shown" where the screen shows a text that the slice cannot see; the whole-repository run is expected to fill it. **(unverified: no whole-repository run was made in rounds 7–10.)**

Remaining causes after round 10. None of them is a wrong statement (W); they move statements between correct and vague:

| Cause | Instances in the sample | Status |
|---|---|---|
| Template goal sentences returned by the model (Q-FA-10) | 9 use case goals | **no sound rule** |
| Model rewording that drops a qualifier (Q-FA-11) | 3 statements | **no sound rule** |
| Guards whose reachability depends on data (Q-FA-12) | row stays | **no sound rule** |
| Invariant raises other than same-name truthiness (Q-FA-13) | 2 rows | **no sound rule** |
| Rows with a raw code condition, duplicate-looking rules, use case names with a code word | many, all correct | presentation only |

Rounds 11 and 12 (the sample is the same 18 pages; round 12 is a scoped re-check of the pages that wave X8 changed,; the last row of the table leaves out the test scenario page):

| View | Round 11 | Round 12 |
|---|---|---|
| All elements | 1,055: C 75.5 % / W 0.1 % / V 24.5 % | 1,054: C 76.9 % / W 0 % / V 23.1 % |
| Old element types | 761: C 72.1 % / W 0.1 % / V 27.7 % | 760: C 74.1 % / W 0 % / V 25.9 % |
| Without the test scenario page | – | C 80.6 % / W 0 % / V 19.4 % |

How to read rounds 11 and 12:

8. W reached 0 in round 10 and again in round 12. The one W of round 11 came from matching model text: the lifecycle list of rules that depend on the state matched a quoted state name in the model's statement (FA-STM-10 now matches code text only).
9. Completeness rose through conditions built by code: the 13 dropped rule-list entries and the multi-rule rows of round 10 came back (round 11), and 7 of the 8 one-rule rows that kept "If the condition is not met" got a true condition, with every "could not be worded" and every lead-in echo gone (round 12; FA-RUL-17, FA-RUL-19, FA-RUL-20). C is the best of the series on all views.
10. What stays model-dependent: template goals (Q-FA-10), qualifiers lost in reworded rules (Q-FA-11, partly resolved by FA-RUL-26 in wave X11), BR-GOA-91 (a form that code did not recognise, so the old sentence stayed; resolved in wave X11 by FA-RUL-27), and the 55P03 condition on rules that are not remapped. The last one was an owner decision, because fixing it reverses an earlier rule (X4 M5); it is Q-FA-15, closed by a narrow exception (FA-RUL-21).
11. Round 12 moved 3 statements from correct to vague: the not-found wording read a nullable column as "not found" (BR-GOA-66, Q-FA-14), and two model rewrites lost a condition or named a message instead of a rule (UC-GOA-08 E7, UC-OWN-03 step 5). None is a W.

12. Round 13 (wave X9, slice 22) was a scoped re-score of the rows that the wave changed, not a full audit; the figures are estimates (C 811 of 1,054, W 0, V 243 on all elements; 74.2 / 0 / 25.8 on old types). Results: the 55P03 condition was on all 9 rows (correct, model wording); BR-GOA-66 moved from vague to correct (Q-FA-14); BR-GEN-65 moved from correct to vague (4 of its 8 parts lost); not-found rows were 20 correct and 2 vague. Round 13 found one W outside the sample, BR-GEN-70, which said "not goals" where the code checks `!= "tasks"`, with a citation of the goals export guard. The audit read it as model wording on a rule with a wrong citation: two export guards of one key were merged into one rule, so the goal file was cited. Waves X10, X10b, Z1 and Z2 (FA-RUL-25) split the rules and fixed the citation (slice 26). BR-GOA-46 ("no goal is given", wrong about the origin of the operand) was fixed by FA-RUL-22.
13. After the closing waves (live checks by grep of the target rows, no full audit). Slice 23 (X9, X10): BR-GEN-65 has all 8 parts; BR-GEN-50 shows the 55P03 code span; the `&lt;` inside code spans is gone; not-found rows fell from 22 to 5 because the rows are model-worded (4 sampled, all true). Slice 24 (X10b): BR-GEN-70 cites `tasks/public.py:154-155`; but the Task entity split into two lifecycles and `#n` showed in Traceability. Slice 25 (Z1) reverted that: one Task lifecycle page again, no `#n` in page text. Slice 26 (Z2): BR-GEN-68 and BR-GEN-70 cite their own files in the rows and in Traceability; BR-GOA-46 uses the code-built statement (`goal_id is None` and the query returns no row), which is true; the remaining "given" and "supplied" are payload operands; 71 pages, no `#n`, counters unchanged ("If the condition is not met" 1, "could not be worded" 0, rejected rows 174). These checks read only the target rows; a regression in other rows is not excluded **(unverified: no full audit followed X9, X10, X10b, Z1 and Z2)**.
14. The functional track is closed. W is 0 in rounds 10, 12 and 13 on the audited sample, and the open points Q-FA-14 and Q-FA-15 are resolved. BR-GOA-91 is resolved (round 14, FA-RUL-27). What stays model-dependent is Q-FA-10, Q-FA-12 and Q-FA-13, with Q-FA-11 partly resolved; Q-FA-16 is open (cause unknown).

15. Round 14 (wave X11, slice 27) was a full audit of the 18-page sample. All elements 1,053: C 78.5 % / W 0.1 % / V 21.4 %. Old element types 760: 76.6 % / 0 / 23.4 %. Without the test scenario page, 927 elements: 82.5 % / 0.1 % / 17.4 %. The audit moved 25 statements from vague to correct and 6 from correct to vague. Two new W, both model wording: NW3 "AI-proposed plans" (on the goal/task feature page, the overview and a use case title), and NW4, step 2 of UC-ACC-04 (outside the sample). Borderline BR-GOA-79 and UC-GOA-06 E11 were scored V. Wave X11 checks: 15 checked, 14 correct, 1 vague (BR-GEN-65, Q-FA-16); the 46 template condition steps of FA-UC-38 were 36 correct, 10 vague. Template goals are worse than in round 10 (Q-FA-10). The functional track stays closed: the only W is model wording, and V is lower than in round 12 (23.1 %).

Final slice runs took about 3 minutes (177 s and 172 s), 71 pages, one small model for every call, largest prompt under 8K tokens, and no form or script element on any page.
