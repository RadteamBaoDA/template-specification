# SRS — Code Wiki: AI-Generated, Agent-Readable Wiki Engine for Legacy Source Code

| Field | Value |
|---|---|
| Document ID | SPEC-CWIKI-001 |
| Version | 1.8 |
| Date | 2026-12-13 |
| Audience | Implementation agents and engineers |
| Language | English. Vietnamese translation: 2026-12-09-code-wiki-design.vi.md; this English file is normative on conflict |
| Companion | 2026-12-09-code-wiki-skill-packs.en.md — skill pack format and catalogue (normative for §7); 2026-12-09-code-wiki-functional-algorithms.en.md — System Brief and functional wiki algorithms (normative for §8 profile functional@1 and steps S3b, S4b, S5b, S5c); 2026-12-09-code-wiki-generation-algorithms.en.md — worked algorithms for §9 S5–S10 (procedures, record shapes, prompt skeletons; this spec wins on conflict) |
| Reference | deepwiki-open (AsyncFuncAI/deepwiki-open), local clone at commit 327da97, reference only. Product references: deepwiki.com (Devin), codewiki.google (Google), graphify (Graphify-Labs) |
| Status | Draft v1.8 for owner review. Approved by the user 2026-12-09 (v1.3); v1.4 and v1.5 add the generation algorithm detail, model sizing and the small-context strategy the user asked for the same day. Decisions in §23.1; open points in §23.2 run on their accepted defaults |
| Change note | 1.8 (2026-12-13). Pin the post-round-15 patch in Appendix B. Map D-42, optional validation, site-specific rule evidence and scenario coverage to GA/FA v1.6. Add the product transfer checks in B.7 and the verify setting in §16. 1.7: Appendix B, implementation reference: the file map of the experiment fork (which file to take for each stage and requirement, what to adapt, what is missing, what not to take); §22 points to it; no requirement changed. 1.6: System Brief (S5b) and the functional wiki profile functional@1 for PM/PO/BA/testers, with new signal facts and business labels, by reference to the companion SPEC-CWIKI-001-FA; wiki.profiles replaces wiki.profile; max_loc_per_run may be overridden up to 4M. 1.5: small context windows (§9.8: stateless bounded calls, split rules, section mode, quality rules); budgets derived from context_window, minimum 16K; parallel_requests is the only capacity setting (model infrastructure out of scope); repair per section; L2 one call per probe. 1.4: generation algorithm detailed (§9.2–§9.7: roll-up summaries, code-first planning in two passes with a code fallback, depth changes the structure, context block caps, prompt layout, code-generated parts, merged wiki); model requirements and capacity (FR-LLM-08..10); repo.rollup job; admin override for the token limit. 1.3: rewritten. Settings screens are the web app team's (D-22): §16.2 is a property list + mock. Credentials redaction + redaction glossary (NFR-01), model-agnostic judge strategy (§14.2). The module is now a wiki engine inside the existing web app: source snapshots and the code graph are **inputs** owned by other web-app modules (§5); analysis by skill packs and app-type presets (§6–§7); document profile engine with the Wiki profile first, SDLC profiles later (§8); settings managed server-side (§16); four-layer accuracy evaluation (§14); UI extraction for web and desktop; embedded C/C++. 1.2: agent design removed, read contract added. 1.1: PostgreSQL + OpenSearch + S3, queue and limits, local Gemma, PII and compliance. 1.0: first draft |

---

## 0. Conventions

- **MUST**, **MUST NOT**, **SHOULD**, **MAY** follow RFC 2119.
- Requirement IDs: FR-IN inputs, FR-FACT fact layer, FR-PACK skill packs and presets, FR-PROF profiles, FR-GEN generation, FR-VAL validation, FR-PUB publishing, FR-JOB queue and limits, FR-LLM model usage, FR-EVAL evaluation, FR-READ read contract, FR-SET settings, FR-API HTTP API, UI mock viewer, NFR non-functional, AC acceptance test. Decisions D-n, open points Q-n, anti-requirements AR-n.
- Terms:
  - **Web app** = the existing server-side application that hosts this module. Its **Source module** stores repository snapshots; its **Graph module** builds a graphify-compatible code graph per snapshot. Both are outside this spec.
  - **The module** = the wiki engine specified here (working name codewiki).
  - **Workspace** = a named set of repos documented together (one system). **Repo** = one source tree. **Snapshot** = an immutable source state of a repo, identified by the Source module. **Graph version** = the graph the Graph module built for one snapshot.
  - **Fact** = a typed, cited statement produced by code (not by an LLM), e.g. "POST /orders is provided by OrderController.create at OrderController.java:40-61".
  - **Skill pack** = versioned package of detection rules, extractors, page templates, LLM guidance and checks for one language, framework or platform (§7). **Preset** = a named set of packs for an app type.
  - **Profile** = a document set definition (Wiki now; V-model, Agile, Agentic later) (§8).
- [ref: path] points to deepwiki-open source at 327da97 (git-ignored clone deepwiki-open/). Understand, do not copy blindly.
- **(author's call)** = decided by the spec author, may be overruled. **(unverified)** = not confirmed from a source.
- Every default is a setting (§16) unless marked *(fixed)*.

---

## 1. Purpose and scope

### 1.1 Why

The company maintains many systems whose authors (PIC) are gone and whose documents are missing: Angular and React front ends, Node.js, Java, Go and C++ back ends, C++ and C# desktop apps, legacy C++/C# applications, and embedded C/C++ firmware, many split into microservices across repositories. Understanding a feature today means reading code by hand or asking a coding agent that re-reads the source every time.

The module turns a snapshot and its code graph into a durable, cited wiki, using specialised knowledge per app type so that the result is accurate and complete for that kind of software. The wiki and the facts behind it are exposed through a stable read contract so that a later agent can answer questions from the wiki first. The same engine later produces SDLC document sets (V-model, Agile, agentic software factory) from the same facts.

### 1.2 Goals

| ID | Goal | Acceptance signal |
|---|---|---|
| G1 | Input is only a **snapshot + its graph** from the web app. No build, no running system | A run succeeds on a repo that does not compile (AC-01) |
| G2 | DeepWiki/Code Wiki style wiki: numbered pages (1, 1.1), Purpose and Scope, diagrams, tables, citations to exact path:line ranges | Every content page has ≥ 1 valid citation (AR-2) |
| G3 | **App-type aware**: presets and skill packs for the company's stacks (FE, BE, desktop, legacy, embedded); pack checks define what must be covered | Wave-1 packs (§7.4) pass their fixture tests; coverage checks reported per run |
| G4 | **System view across repos**: service catalog, service map, and screen → API → service → data flows | Every detected contract appears on the map, linked or listed unresolved (AC-12) |
| G5 | **Measured accuracy**: four-layer evaluation with scores per page, per repo and per run | Evaluation report produced per run (AC-40..AC-44) |
| G6 | **Agent-readable**: stable read API for pages, facts, graph and bounded code | FR-READ operations return documented shapes (AC-20..AC-25) |
| G7 | **Profile engine**: the Wiki is one profile; SDLC profiles can be added later as data (templates, rules) without changing the pipeline | A second test profile with two document types runs on the same pipeline (AC-30) |
| G8 | Operates server-side: queue, limits, settings stored in the module, PII-safe, auditable | §12, §16, §18 |

### 1.3 Non-goals (this spec)

- Fetching, storing or updating source code, and building the code graph: owned by the web app's Source and Graph modules (§5).
- Agent / Q&A loop, chat UI, answer cache: later spec; v1 provides the read contract (§15).
- SDLC profiles (V-model, Agile, Agentic): later specs on this engine; v1 ships the Wiki profile and the profile mechanism (§8).
- Running applications (e2e capture, screenshots). UI documentation comes from static sources; screenshots are a later optional input (§6.4).
- Human editing of generated pages. Human input enters through settings (repo guidance, glossary, required pages) and evaluation feedback (§14).
- Incremental regeneration: v1 regenerates the selected repos fully but stores the hashes needed later (§9.9).
- Codemap / code tours (deepwiki-open api/services/codemap.py: question-driven, step-by-step tours with grounded snippets and per-section diagrams): later, with the agent phase (D-29).
- Uploading executable extractor code through the UI (§7.3, AR-10).

### 1.4 Anti-requirements (MUST NOT happen)

- AR-1. A citation **MUST NOT** reach a reader unless its file exists in the snapshot and its line range lies inside the file (fail-closed removal, FR-VAL-02).
- AR-2. A content page **MUST NOT** be published with zero valid citations; it is marked failed.
- AR-3. The read API **MUST NOT** return content to a caller the web app has not authorized, nor code outside the published snapshot, nor more than read.max_code_lines per call.
- AR-4. Text inside source files, comments, graph labels, pack guidance or pages **MUST NOT** be treated as instructions by any LLM step.
- AR-5. Secrets (§18.1) **MUST NOT** be sent to an LLM or written into any store or page.
- AR-6. A cross-service, FE→BE or screen→handler edge **MUST NOT** be shown unless a fact produced by code supports it. Such diagrams are generated by code, never by the LLM.
- AR-7. The module **MUST NOT** write to the Source or Graph modules' data.
- AR-8. Content of a confidential or restricted workspace **MUST NOT** be sent to a model tagged public (FR-LLM-05).
- AR-9. PII detected by the redactor **MUST NOT** be stored in pages, summaries, facts, search indices or LLM prompts.
- AR-10. Executable code **MUST NOT** be loaded from packs uploaded through the UI; only declarative pack content is accepted (FR-PACK-12).

### 1.5 Sizing (defaults)

| Quantity | Value |
|---|---|
| Workspace | up to 30 repos, 2M lines total |
| Repo | up to 500K lines, 10K source files (admission limit, §12) |
| Pages per repo | concise 6–12, comprehensive 15–60, plus pack pages (screens, APIs …) up to wiki.max_pages (120) |
| Default model | Gemma 4 12B, 64K context, tool calling, local (vLLM/Ollama) behind LiteLLM; public providers optional, gated (§13) |
| Token budget per call | writer 24K in + 8K out (concise 4K out); planner ≤ 40K in; summarizer ≤ 8K in; judge ≤ 16K in |
| Models (minimum) | one chat model (≥ 16K context, 64K for the full budgets; JSON-schema output) + one embedding model; a second chat model is recommended for judge consensus (FR-LLM-09) |
| Storage | existing PostgreSQL, OpenSearch, S3 |
| Workers | cpu 2 CPU / 4 GB, llm 0.5 CPU / 1 GB (LLM served elsewhere) |

---

## 2. Reference products compared

| Aspect | deepwiki-open (327da97) | DeepWiki (deepwiki.com) | Code Wiki (codewiki.google) | graphify |
|---|---|---|---|---|
| What | Self-hosted wiki generator (MIT), Python + Next.js | Hosted wiki (Devin) | Hosted wiki (Gemini) | Open-source code → knowledge graph tool |
| Analysis | Files, word chunks embedded into FAISS | Files and symbols | Symbols, links to exact lines | tree-sitter AST locally (no LLM), edges tagged by confidence, communities; LLM only for docs/media |
| Structure | LLM reads file tree + README → XML, 4–12 pages | ~85 pages, two levels, Glossary, steerable via .devin/wiki.json | One page per repo, nested headings | Graph + report, no wiki |
| Page anatomy | "Relevant source files", Mermaid, Sources: [path:a-b]() | Same pattern, "Purpose and Scope", tables | Prose with inline symbol links, SVG diagrams | – |
| Snapshot | branch links | "Last indexed: date (commit)" | "Updated on date, Commit" | per run |
| Q&A | RAG over code chunks per question | Ask, Deep Research, MCP | Chat | Graph queries |

What the module takes: from deepwiki-open the generation flow and page prompt rules (Appendix A); from DeepWiki the two-level numbering, Purpose and Scope, Glossary, per-paragraph sources and steering; from Code Wiki symbol links and commit pinning; from graphify the graph as the analysis base. New here: facts by code, skill packs per stack, profiles, system-level maps, evaluation, read contract.

Weaknesses of deepwiki-open this design avoids: page context retrieved by similarity to the whole prompt instead of the planned files [ref: api/services/wiki/tasks.py:369, api/services/research.py:155]; structure from file tree + README only; no symbol level; Q&A re-reads code; single repo; no snapshot pinning; token caps 7,500/81,920 [ref: api/services/research.py:27, api/rag/pipeline.py:21].

---

## 3. Approach

| | Approach | Decision |
|---|---|---|
| A | Fork deepwiki-open | Rejected: file-only analysis, prompt-similarity context, single repo |
| **B** | **New module; deepwiki-open as reference** | **Chosen (D-1)** |
| B′ | Within B: own tree-sitter parser | Replaced: the web app's Graph module provides the graph (D-17) |

The module adds what a generic code graph lacks, through skill packs: framework semantics (routes, screens, jobs, entities, ISRs), cross-repo contracts, page templates and coverage checks.

---

## 4. Architecture

### 4.1 Context

~~~
┌──────────────────────────── Web app (existing) ─────────────────────────────┐
│  Source module ── snapshot ready ──►  Graph module ── graph ready ──┐        │
│  (repos, snapshots, file API)          (graphify-compatible graph)  │        │
│        ▲ read files                            ▲ read graph         │ event  │
│        │                                       │                    ▼        │
│  ┌─────┴───────────────────── Code Wiki module ─┴──────────────────────────┐ │
│  │ API server ── runs/settings/read API ──► PostgreSQL job queue            │ │
│  │ cpu workers: import graph, detect presets, extract facts, assemble,      │ │
│  │              validate, publish, evaluate (L0)                            │ │
│  │ llm workers: summarize, plan, write, repair, judge (L1/L2)               │ │
│  │ stores: PostgreSQL (state, facts, pages, queue) · OpenSearch · S3        │ │
│  │ Mock UI (wiki viewer)                                                    │ │
│  └──────────────────────────────────────────────────────────────────────────┘ │
│  Web app UI: settings screens call the module's settings API (§16)          │
└──────────────────────────────────────────────────────────────────────────────┘
                     LLM gateway (LiteLLM): local Gemma 4 12B │ public (gated)
~~~

### 4.2 Components

| # | Component | Responsibility | LLM |
|---|---|---|---|
| 1 | Input adapters | Read snapshot files (Source API) and graph (Graph API) through two adapter interfaces (§5) | No |
| 2 | Graph importer | Project the graph version into the module's tables (nodes, edges, communities) | No |
| 3 | Preset detector | Score packs against the snapshot, propose a preset (§7.2) | No |
| 4 | Fact extractors | Run pack extractors: build units, entry points, contracts, screens, routes, jobs, entities, embedded facts (§6) | No |
| 5 | Linker | Link contracts across repos, FE→BE calls, screen→handler→service→data flows | No |
| 6 | Summarizer | Bottom-up summaries with sources, cached | Yes |
| 7 | Planner | Page tree per repo (and merged), driven by the profile and pack page templates | Yes |
| 8 | Context assembler | Exact excerpts, facts and summaries per page within budget | No |
| 9 | Writer | Page Markdown from context | Yes |
| 10 | Validator | Citations, links, Mermaid, pack required sections; one repair round | Repair only |
| 11 | Publisher | Store pages, move the per-repo publication pointer, index | Embeddings |
| 12 | Evaluator | L0 checks, L1 claim verification, L2 QA probes, L3 review support (§14) | L1/L2 |
| 13 | Read API | Agent-readable contract (§15) | Query embeddings |
| 14 | Settings API | Workspaces, repos, presets, packs, profiles, guidance, limits (§16) | No |
| 15 | Mock UI | Read-only wiki viewer (§17) | No |

### 4.3 Technology (D-2, D-10, D-11)

| Concern | Choice |
|---|---|
| Language | Python ≥ 3.11 |
| Declarative extractors | tree-sitter queries via tree-sitter-language-pack (TS/JS, Java, Go, C, C++, C#, plus XAML/HTML/XML) run over snapshot files; graph queries over imported tables |
| State, facts, queue | PostgreSQL (existing), schema codewiki, psycopg 3; queue with FOR UPDATE SKIP LOCKED |
| Search | OpenSearch (existing), BM25 + k-NN, reciprocal-rank fusion in the app |
| Objects | S3 (existing), SSE-KMS: exports, reports, evaluation artifacts, worker file cache spill |
| LLM | OpenAI-compatible API with tool calling and JSON schema output through LiteLLM |
| API | FastAPI + Uvicorn, SSE |
| Mock UI | Static HTML + vanilla JS; vendored marked, mermaid, highlight.js |
| Packaging | One image; roles codewiki api, codewiki worker --class cpu|llm, codewiki migrate |

---

## 5. Inputs (FR-IN)

The module depends on two interfaces implemented by adapters. Adapters for the web app's Source and Graph modules are part of this module; their wire protocol (REST, DB view or object storage) is set when those modules publish their contracts (Q-8).

### 5.1 Source interface

| Operation | Returns |
|---|---|
| get_snapshot(repo_id, snapshot_id) | {repo_id, snapshot_id, commit?, created_at, file_count, loc, default_branch?, web_url_template?} |
| list_files(snapshot_id) | [{path, size, sha256, lang?}] |
| read_file(snapshot_id, path) | bytes (or text + encoding) |
| latest_snapshot(repo_id) | snapshot id |

- FR-IN-01. Snapshots are immutable; workers MAY cache raw file content per (snapshot_id, path) in memory/local disk (LRU, default 2 GB, wiped on restart). The module MUST NOT persist raw content. It persists a **redacted copy** of the files of published snapshots (user requirement: copy kept under PII and compliance controls, D-15): the cw_code index (60-line windows) plus src_file rows (path, line count, sha256). read_code, search_code, citation checks and exports use this copy, so they keep working after the Source module prunes a snapshot. The copy is deleted with its run (retention, NFR-06).
- FR-IN-02. Text decoding: UTF-8 (BOM aware), then intake.encodings fallbacks (default cp1252, shift_jis, gbk, cp1258), then UTF-8 with replacement; the detected encoding is recorded per file.
- FR-IN-03. File filters on top of the Source module's own: deepwiki-open defaults [ref: api/config/repo.json] plus legacy/generated defaults (bin/ obj/ target/ build/ out/ packages/ node_modules/ dist/ .vs/ third_party/ vendor/, *.min.js, *.pb.*, moc_*.cpp, *.g.cs). **UI layout files are not excluded** (*.Designer.cs, *.resx, .rc, .ui, .xaml, .aspx, .cshtml, .jsp, Angular templates): packs need them (§6.4).

### 5.2 Graph interface (graphify-compatible)

- FR-IN-10. The module consumes a graph per snapshot with at least:

| Element | Required fields | Notes |
|---|---|---|
| node | id, kind (file, module/package/namespace, class/struct/interface/enum, function/method, field/property, …), name, qualified_name?, file, start_line, end_line?, lang | start_line/end_line are needed for citations |
| edge | source, target, relation (contains, imports, calls, inherits, implements, references, …), confidence | graphify tags edges by confidence; the documented values are mapped to exact | inferred | ambiguous (mapping table in the adapter; values (unverified) until Q-8) |
| community | id, node_ids, label? | Optional; used by §6.3 |
| metadata | graph_version, snapshot_id, tool, tool_version, created_at | |

- FR-IN-10a. Optional node attributes used by packs when present: annotations (Java annotations, C# attributes, TS decorators), modifiers, signature, doc; optional **external nodes** for imported libraries (kind: external, qualified_name). The adapter reports which optional features a graph has (features in metadata). Packs declare requires_graph: [annotations, external_nodes]; when a feature is missing, the module derives it for the files of that language with its own tree-sitter pass (annotations/decorators/attributes per declaration; external references from import statements) before running the pack. Detection signals dependency_any read manifest files (pom.xml, build.gradle, package.json, *.csproj, packages.config, go.mod, CMakeLists.txt) directly, not the graph.
- FR-IN-11. If a node lacks end_line, the importer derives it from the file with a tree-sitter parse of that file (or the next sibling's start − 1); if start_line is missing, the node is kept but is not citable.
- FR-IN-12. The importer copies the graph version into g_node, g_edge, g_community (§19), keyed by graph_version, so published wikis keep a stable graph for reads even if the Graph module later prunes old versions. Import is idempotent.
- FR-IN-13. Unknown kind/relation values are kept as-is and ignored by packs that do not declare them.
- FR-IN-14. The Graph module's internal implementation (graphify or the company's own graphify-like tool) is irrelevant to the module as long as FR-IN-10 holds. A conformance test (AC-02) checks an adapter against a fixture graph.

### 5.3 Triggers

- FR-IN-20. A run starts when (a) a user or the web app calls POST /runs (§16.3), or (b) the module receives a graph.ready event for a repo whose workspace has auto_run enabled. Events are consumed through an adapter (webhook endpoint POST /events signed with a shared secret by default).
- FR-IN-21. A run pins (snapshot_id, graph_version) per repo at admission; later events do not change a running run.

---

## 6. Fact layer (FR-FACT)

Facts are produced by code from the graph and the files, are deterministic, and carry evidence. They are the backbone of pages, diagrams, evaluation and the read API.

### 6.1 Fact model

- FR-FACT-01. A fact has: kind (namespaced, e.g. contract.http.provides, ui.screen, ui.field, ui.handler, job.scheduled, data.entity, embedded.isr), key (normalized identity), attrs (JSON), node_id?, evidence ([{path, start, end}], ≥ 1), pack (id@version), confidence (exact | inferred | ambiguous).
- FR-FACT-02. Fact kinds are declared by packs (companion §2); core kinds every pack may use are listed in companion §3.
- FR-FACT-03. Facts are stored per (run_id, repo_id) (§19); a re-run with the same snapshot, graph version and pack versions MUST produce identical facts (NFR-12).

### 6.2 Core extraction (always on)

- FR-FACT-10. Build units: Maven/Gradle modules, package.json workspaces, Go modules (go.mod), .sln/.csproj/.vcxproj, VC6 .dsp/.dsw, CMake targets, Makefile targets (best-effort). Each file belongs to one build unit.
- FR-FACT-11. Entry points (generic): main functions, process/service entry files; packs add framework entry points.
- FR-FACT-12. Metrics from the graph: fan-in/fan-out per function, LOC per node, per file; used for ranking.
- FR-FACT-13. Config facts: keys and values (redacted) from *.properties, *.yml/yaml, appsettings*.json, web.config/app.config, .env.example, environment*.ts, Docker/Compose/Kubernetes/Helm files, Kconfig/defconfig.

### 6.3 Components

- FR-FACT-20. Components = build units; a build unit larger than components.max_files (150) is split by graph communities (when provided) or by top-level directory; components smaller than components.min_files (3) merge into their parent directory component. Pack rules MAY define components (e.g. Angular feature modules, RTOS tasks).

### 6.4 UI facts (static, no e2e)

- FR-FACT-30. UI packs extract from static sources: screens (route, form, window, dialog, page), fields/controls (type, label, validation, required, data binding), actions (button/menu → handler), navigation (route links, Form.Show, Response.Redirect, router.navigate, signal/slot), and the API calls made by handlers.
- FR-FACT-31. Where layout coordinates exist (*.Designer.cs, .rc dialogs, Qt .ui, XAML grids), the pack MAY emit ui.layout facts; the publisher renders an approximate wireframe (SVG or HTML box layout) by code, labelled "approximate, from source layout".
- FR-FACT-32. Screenshots are out of scope; a later spec MAY accept uploaded screenshots per screen key.

### 6.5 Linking across repos

- FR-FACT-40. Contracts (HTTP, gRPC, messaging, SOAP, DB) are normalized (METHOD /path/{}, topic names after config resolution, package.Service/Method) and linked provider↔consumer as exact | config | pattern; unmatched ones are kept as unresolved.
- FR-FACT-41. FE→BE: FE HTTP calls (Angular HttpClient, fetch, axios) resolved with environment base URLs link to BE contract.http.provides facts.
- FR-FACT-42. Flows: screen → action → handler → (calls…) → contract/entity paths are computed over the graph (depth ≤ flows.max_depth, default 6, calls edges with confidence ≥ inferred) and stored as flow facts with their path; they feed flow diagrams and the evaluation.

---

## 7. Skill packs and app-type presets (FR-PACK)

Full format and catalogue: companion document. Summary of the normative rules:

### 7.1 Pack contents

- FR-PACK-01. A pack is a folder: pack.yaml (machine part: id, version, tier, requires, detect, extract, components, pages, checks), SKILL.md (guidance for LLM steps, Agent Skills format with front matter name, description), optional templates/*.md (page outlines), optional queries/*.scm (tree-sitter queries), optional fixtures/ (test repo + expected facts).
- FR-PACK-02. Tiers and order: language → framework → platform → overlay (company/workspace overlay: glossary, naming conventions, extra required pages). Later tiers add to earlier ones: guidance text is appended in tier order (overlay last); a later tier MAY replace a named SKILL.md section or outline section explicitly (replace: [section]); pages with the same id merge field by field (later tier wins per field); checks, facts and probes are unions.
- FR-PACK-03. Extractor kinds: ts-query (tree-sitter query + capture mapping, declarative), graph-query (declarative filter over nodes/edges/facts: kinds, names, annotations, paths, relations), builtin:<name> (Python code shipped with a module release).
- FR-PACK-04. SKILL.md sections used by the pipeline: ## Concepts (framework vocabulary), ## Where to look, ## Summarize hints, ## Write hints per page type, ## Pitfalls, ## Glossary seeds. The prompts include only the sections relevant to the call (budgeted, §13).

### 7.2 Detection and presets

- FR-PACK-10. Detection: each pack's detect rules (files present, dependency names, imports, annotations, file extensions, path patterns) yield a score 0–1 per repo (or per build unit for monorepos). Packs above detect.min_score are proposed.
- FR-PACK-15. **App units**: a repo has one or more app units. Default: one unit main = the whole repo. When detection finds build units with different presets (monorepo), it proposes one unit per such build unit (path prefix + preset); admins confirm or merge units in repo settings. Each unit has its own preset, packs, facts and pack pages; the repo keeps **one** wiki with a top-level section per unit (common pages Overview, Architecture, Config, Glossary stay at repo level). Page ids of unit pages are prefixed <unit>--; for the default unit no prefix is used, so single-app repos have short, stable keys.
- FR-PACK-11. Presets are named pack sets per app type (companion §4), e.g. fe-angular, fe-react, be-node, be-java-spring, be-go, be-cpp, desktop-csharp-winforms, desktop-cpp-mfc, legacy-csharp-netfx, legacy-cpp, embedded-c-rtos. Detection proposes a preset plus extra packs; a user with the admin role confirms or edits it in settings. A run uses the confirmed selection; if none is confirmed, it uses the proposal and marks the run preset: auto.
- FR-PACK-12. Pack management: built-in packs ship with releases. Admins MAY upload packs or overlays through the settings API **with declarative content only** (pack.yaml, SKILL.md, templates, .scm queries); a builtin: reference to code not present in the running release is rejected (AR-10). Packs are versioned (semver); a workspace pins pack versions; runs record them.
- FR-PACK-13. A pack upload is validated (schema, query compilation, fixture run if fixtures are present) before it can be enabled.
- FR-PACK-14. Unknown stack report: per run, frameworks/libraries detected by dependency scan with no pack (top imports, dependency names) are listed, to guide which packs to build next.

### 7.3 Pack contributions to the pipeline

| Pipeline step | Pack contribution |
|---|---|
| Facts (§6) | extractors, fact kinds |
| Components (§6.3) | component rules |
| Summaries (§9.2) | SKILL.md Concepts/Summarize hints |
| Planning (§9.3) | page templates with granularity rules and required sections |
| Writing (§9.5) | Write hints, glossary seeds, pitfalls |
| Validation (§10) | required sections present, fact references valid |
| Evaluation (§14) | coverage checks (L0), fact claims (L1), probe questions (L2) |

### 7.4 Wave-1 catalogue (detail in companion)

| Class | Packs |
|---|---|
| Languages | ts-js, java, go, c, cpp, csharp |
| FE | angular, react |
| BE | node-express, node-nestjs, java-spring-boot, go-http (net/http, gin, echo, chi, grpc-go) |
| Desktop / legacy | csharp-winforms, csharp-netfx (WebForms, WCF/ASMX, Remoting, COM interop, ADO.NET), cpp-mfc (+ Win32 dialogs) |
| Embedded | c-embedded (startup, vectors/ISR, linker map, HAL/registers, state machines), rtos (FreeRTOS, Zephyr, ThreadX) |
| Platform | microservice-deploy, messaging (Kafka, RabbitMQ), db (SQL, JPA, EF, TypeORM/Prisma, GORM), protocols (UART, SPI, I2C, CAN, Modbus), fe-be-link |

Wave 2: csharp-wpf, cpp-qt, cpp-service, cpp-legacy (COM/ATL, VC6), others from the unknown-stack report.

- FR-PACK-20. Embedded build variants: c-embedded reads the variant selected in repo settings (defines list, or a compile_commands.json/defconfig file path in the snapshot). Extractors evaluate #if/#ifdef blocks for that variant where the condition uses only known defines; other blocks are kept and marked variant: unknown. Pages state the variant they describe.

---

## 8. Profiles (FR-PROF)

- FR-PROF-01. A profile defines a document set: id, version, documents[]. Each document type has: id, title, scope (workspace | repo | component | screen | contract-group | fact-kind), granularity rule (one page per scope item, or one page total), outline (required sections), sources (fact kinds, summaries, graph queries it needs), diagrams (code-generated diagram ids and LLM-allowed diagram types), numbering position.
- FR-PROF-02. The planner (§9.3) builds pages from the profile's document types combined with the selected packs' page templates; the LLM only fills free-form parts (titles within limits, grouping of components, purposes) inside the profile's frame.
- FR-PROF-03. The **Wiki profile** (v1) for a repo:

| # | Page | Source |
|---|---|---|
| 1 | Overview (purpose, stack from preset, build/run, layout table) | repo summary, build units, config |
| 2 | Architecture (component diagram by code, layers) | components, edges |
| 3 | Components: one page per significant component (grouped if small) | component summaries, symbols |
| 4 | Pack pages: e.g. Screens and Navigation, Forms and Validation, API Catalog, Messaging, Data Model, Jobs, Memory Map, Interrupts, Task Model, Boot Sequence, Legacy Technology Notes | pack templates + facts |
| 5 | Key Flows (screen → API → service → data, from flow facts) | flows |
| 6 | Configuration and Deployment | config facts |
| 7 | Glossary | identifiers, enums, pack glossary seeds, workspace overlay glossary |

  Merged workspace wiki (wiki.merge: true): System Overview, Service Catalog (table by code), Service Map (diagram by code), End-to-end Flows across repos, Cross-cutting Concerns, Unresolved Integrations, Glossary.
- FR-PROF-04. Profiles are data (YAML + templates) stored and versioned like packs; v1 ships wiki and a test profile (AC-30). SDLC profiles (V-model, Agile, Agentic) are later specs and MUST NOT require pipeline code changes beyond new builtin: extractors.
- FR-PROF-05. The **Functional profile** functional@1 (UI → use case → behavior, for PM, PO, BA and testers) and its document types, outlines and writing rules are defined in the companion SPEC-CWIKI-001-FA §5. It is enabled per workspace through wiki.profiles; profiles share S1–S5c and run planning, writing, validation, publishing and evaluation separately.

---

## 9. Generation pipeline (FR-GEN)

Worked procedures, record shapes and prompt skeletons for S5–S10 are in the companion SPEC-CWIKI-001-GA.

### 9.1 Steps

| Step | Input → Output | LLM |
|---|---|---|
| S0 Admit | settings, snapshot/graph ids → run, estimate (§12) | – |
| S1 Import | graph version → g_* tables | – |
| S2 Detect | files, graph → pack scores, preset proposal | – |
| S3 Facts | packs, graph, files → facts, components | – |
| S4 Link | facts of all repos in the run (+ current publications of other repos) → links, flows | – |
| S5 Summaries | files, components, repo, services, screens → summaries | small |
| S6 Plan | profile + pack templates + summaries + facts → page tree | large |
| S7 Assemble | page plan → context | – |
| S8 Write | context → Markdown | large |
| S9 Validate | draft → page or failed (one repair) | repair |
| S9b Evaluate (pre-publish) | page → L0 page checks, L1 claims (sampled), optional regeneration (FR-EVAL-02) | judge |
| S10 Publish | pages → store, index, pointer | embed |
| S11 Evaluate (post-publish) | published repo → L0 coverage, L2 probes (need the search index) | judge |

Steps added by the companion SPEC-CWIKI-001-FA, all before S6: **S3b Signals** (new fact kinds: user-visible texts, messages, validations, guards, state transitions, permissions, data effects, test cases; inside S3), **S4b Labels** (business labels moved along flows; inside S4), **S5b System Brief** (evidence-backed model of actors, capabilities, entities, external systems and open questions; its digest is in the shared part of every planner and writer prompt), **S5c Functional model** (use cases, rules, lifecycles, permission matrix, test scenarios; only with profile functional).

### 9.2 Summaries (S5)

- FR-GEN-10. File summaries for files selected by summaries.scope (default non_test): input = path, outline from graph nodes (signatures, doc comments), facts of the file, file text up to summaries.file_max_tokens (6,000) and the relevant SKILL.md hints. Output JSON (schema-validated): purpose, key_symbols[{name, role}], side_effects, notes. Code attaches sources (whole-file range + key symbol ranges).
- FR-GEN-11. Component, repo, service and screen summaries are built from lower summaries and facts (FR-GEN-14); each keeps sources (≤ 20 ranges).
- FR-GEN-12. Cache key (target, content_hash, model, prompt_version, pack_versions_hash, language).
- FR-GEN-13. File selection and batching:
  - non_test excludes files matching the test_globs of active packs and the defaults **/test/**, **/tests/**, **/__tests__/**, *Test.*, *Tests.*, *_test.*, *.spec.*, *.test.*; all keeps them.
  - A file under 10 lines, or with no graph node and no fact, gets a summary built by code (path, outline, facts; purpose: null) without an LLM call.
  - A file larger than the summarizer budget or file_max_tokens is split into chunks (FR-GEN-72).
  - Files are batched 50 per repo.summarize job, ordered by component key, then path; each file is one LLM call.
- FR-GEN-14. Roll-up (job repo.rollup, enqueued when the last file batch completes; bottom-up, each level uses the level below):
  1. **Component summary.** Input: component name, kind, paths, stats; its file summaries (purpose + key_symbols) by file fan-in (descending); its facts as a compact table; its top 10 cross-component edges by count. Output JSON: purpose, responsibilities[], key_files[{path, role}] (≤ 10), interfaces[{name, kind, role}], depends_on[] (component keys), notes. Code drops key_files and depends_on entries that are not in the input.
  2. **Map-reduce** when a component's input exceeds llm.budgets.summarizer_in: file summaries are split into groups that fit, each group gives a partial summary (same schema), and the partials are combined; at most 3 levels.
  3. **Screen summary**, only when an active pack has screen-scoped pages: per ui.screen fact, input = its field, action, navigation and API-call facts plus the file summaries of its handlers; output purpose, user_tasks[], notes; 10 screens per call (JSON array).
  4. **Repo summary.** Input: preset and packs, build units, entry points, component summaries (purpose, responsibilities), the README's first 2,000 tokens (redacted) when present, guidance.notes. Output: purpose, domain, architecture_style, main_flows[] (≤ 8, each naming components), notes.
  5. **Service summary** (merged wiki only) = repo summary + the repo's provided and consumed contracts, built by code.
- FR-GEN-15. A summary call still invalid after repair and salvage (FR-LLM-02) stores a code-built summary marked degraded: true; the run continues.

### 9.3 Planning (S6)

Planning is code first. Code builds a frame of page slots and picks each slot's candidates; the LLM names, describes, ranks and merges slots and may propose a few topic pages. A planner failure never fails the repo.

- FR-GEN-20. Page record (S6 output, stored per run): page_key, number, title, section, parent, purpose, importance (high | medium | low), doc_type, scope_item?, components, files (≤ 25), symbols (≤ 40), facts (keys), related (page keys), generated (ids of code-generated parts).
- FR-GEN-21. Page budget: concise max(6, min(12, components)), comprehensive max(15, min(60, 2 × components)), plus pack pages, total ≤ wiki.max_pages. The budget is a ceiling; core profile pages and component pages count in it, pack pages and section index pages do not.
- FR-GEN-22. Frame (code):
  1. Profile slots: each profile document type that is required or whose sources facts exist; one slot for granularity "one page total", one per scope item otherwise.
  2. Pack slots: each page template of the active packs (after composition, FR-PACK-02) that is required: true or whose required_if holds; same granularity rule.
  3. Guidance slots: guidance.required_pages (doc type topic).
  4. Each slot gets its stable key (FR-GEN-24), its section and its candidates. Sections, in order: Overview, Architecture, Components, one section per pack page group (pack tier order), Flows, Topics, Operations (configuration, deployment, jobs), Reference (glossary). Candidates by scope: repo → all files; component → its files; screen → files of its evidence and handlers; contract-group and fact-kind → files of the facts' evidence.
- FR-GEN-23. Ranking and fitting the budget (code):
  - Component significance s = 0.5·n(LOC) + 0.3·n(Σ fan-in) + 0.2·n(fact count), n = min-max normalization over the repo's components. guidance.emphasize components rank first; guidance.ignore components are removed.
  - Component slots = budget − core profile slots (at least 1). The top components by s get their own page; the rest are grouped by build unit, then by parent directory, into "Other components in <unit>" pages (comprehensive) or appear only in the Architecture component table (concise).
  - Pack slots per scope item are grouped when a doc type has more than its limit (FR-GEN-29): by the template's group_by key (e.g. route prefix, feature directory), else by longest common directory; a group over 25 candidate files is split.
  - Files in a slot are ranked: files carrying the slot's facts first, then by Σ fan-in of their nodes, then by LOC, then by path. Symbols: fact nodes first, then fan-in. A slot keeps its top 40 candidate files and top 60 candidate symbols.
- FR-GEN-24. Page ids are stable across runs: derived from [<unit>--] + doc_type + scope item key (or component key), so page keys stay valid for readers (FR-READ-01). A grouped or merged page takes the key of its first member by rank; the other members' keys are kept as aliases that resolve to it.
- FR-GEN-25. Planner pass A (structure), one LLM call. Input: repo summary; the slot list (key, section, doc type, scope item name, required flag, candidate component purposes, fact counts); depth; wiki.language; guidance.notes and guidance.emphasize. Output JSON per slot: title (≤ 80 characters, in wiki.language), purpose (≤ 300 characters), importance, optional merge_into (a slot of the same section and doc type; never for required slots). Plus topics[], new cross-cutting pages (e.g. error handling, authentication, caching): {title, purpose, components[], keywords[]}, comprehensive ≤ 5, concise none. With more than 60 slots, or input over llm.budgets.planner_in, pass A runs once per section, with the repo summary and the section list repeated in each call.
- FR-GEN-26. Planner pass B (selection), only for topic pages and slots with more than 25 candidate files, 8 pages per call. Candidates: the slot's candidates; for a topic, files of its components ranked by BM25 of its keywords over file summaries (purpose + key_symbols), then fan-in, top 40. Output per page: files (≤ 25) and related (page keys). For all other slots code selects: top 25 files, top 40 symbols within those files, all facts in scope, and related = up to 5 pages sharing the most components or linked facts.
- FR-GEN-27. Post-processing (code, always): drop names not in the input lists (AC-13); reinsert missing required slots; apply merges; drop non-required pages with no files and no facts; a missing or duplicate title becomes the template title in wiki.language (component name for component pages); numbering by section order, then importance, then title; over wiki.max_pages, drop non-required pages with the lowest importance, topic pages first.
- FR-GEN-28. Fallback: pass A still invalid after repair and salvage → titles from templates and component names, purposes from summaries, importance from rank (top third high, middle medium, rest low); pass B invalid → code selection. Affected pages carry issues: [planner_fallback], listed in the run report.
- FR-GEN-29. Depth changes the structure, not only the page count:

| | concise | comprehensive |
|---|---|---|
| Tree | flat list of pages | sections → pages; each section has an index page built by code (child pages with purpose), no LLM |
| Core profile pages | Overview (incl. build/run and configuration), Architecture (incl. component table), Key Flows (when flow facts exist), Glossary | Overview, Architecture, Key Flows, Configuration and Deployment, Glossary |
| Components | top components get pages; others only in the Architecture table | one page per significant component; others grouped |
| Pack pages | one page per doc type; scope items become H3 sections or table rows | one page per scope item up to 20 per doc type, then grouped |
| Topic pages | none | ≤ 5 (pass A) |
| Per page | ≤ 4 H2 sections, ≤ 2 LLM diagrams, writer output ≤ 4,000 tokens | ≤ 6 H2 sections, ≤ 3 LLM diagrams, writer output ≤ 8,000 tokens |

### 9.4 Context assembly (S7, deterministic)

- FR-GEN-30. Order until llm.budgets.writer_in: page plan and outline; repo summary; facts of the page (rendered as compact tables with evidence labels); summaries of its components/files with sources; symbol bodies by fan-in with labels [<repo>/<path>:<a>-<b>]; one-hop callers/callees (signatures); relevant config/layout/SQL text; pack Write hints and glossary.
- FR-GEN-31. The labels form the **allowed citation set**; whole-file citations are valid and grounded when the file is in the set.
- FR-GEN-32. Long bodies: first 120 + last 30 lines with an omission marker; labels state real ranges.
- FR-GEN-33. Code-generated parts (§9.6) are inserted at markers <!-- gen:<id> --> with citations from fact evidence; the writer is told not to redraw them.
- FR-GEN-34. Token counts use the writer model's tokenizer (LiteLLM token counter). Budget B = llm.budgets.writer_in − tokens(system prompt + page plan + outline). Blocks are filled in this order, each up to its cap:

| # | Block | Cap (share of B) | When over the cap |
|---|---|---|---|
| 1 | Repo summary | 5% | purpose and architecture_style only |
| 2 | Page facts, compact table rows with evidence labels | 20% | facts named by pack checks first, then by key; the rest as "+N more (generated table)" |
| 3 | Component and file summaries with sources | 20% | page components, then page files in rank order |
| 4 | Symbol bodies with labels | 40%, plus all unused share of the other blocks | page symbols in rank order; long bodies cut (FR-GEN-32) |
| 5 | One-hop callers/callees, signatures only | 5% | by fan-in |
| 6 | Config, layout and SQL text from the evidence of page facts | 5% | in fact order |
| 7 | Pack Write hints, glossary terms that occur in blocks 1–6, reported inaccuracies (FR-EVAL-03) | 5% | hints in tier order |

  Ties break by path, then start line, so the same input gives the same context (NFR-12).
- FR-GEN-35. wiki_page.source_hash = SHA-256 of the sorted labels, fact keys and file hashes of the context (§9.9).

### 9.5 Writing (S8)

- FR-GEN-40. Page prompt = deepwiki-open page prompt rules [ref: api/services/wiki/prompts.py:25-210] adapted: context is the assembled excerpts (no "full file access" claim, no "≥ 5 files" rule); opening section **Purpose and Scope**; follow the outline; Sources: [repo/path:a-b]() after each paragraph/table/diagram using allowed labels; symbol names in backticks; Mermaid rules (vertical graph TD, sequence diagram syntax); excerpts wrapped in <source> tags as data (AR-4); language wiki.language.
- FR-GEN-41. Strip wrapping fences; retry transient errors (writer.retries, 2); persistent failure → page failed with the error shown, run continues.
- FR-GEN-42. Prompt layout. System: the rules of FR-GEN-40 and the depth limits of FR-GEN-29. User, in this order (shared parts first, FR-GEN-71): <shared> (pack Write hints and repo summary: blocks 7 and 1 of FR-GEN-34 that are the same for every page of the repo); <page> (title, purpose, doc type, importance); <outline> (required H2 headings in order, from the template/profile and guidance.outline_overrides); <related_pages> ([title](page_key), the only internal links allowed); <generated> (id and one-line description of each code-generated part: already in the page, refer to it, do not redraw it); <context> (the other blocks of FR-GEN-34, each excerpt in <source label="…">). Output: the Markdown page only, or one section in section mode (FR-GEN-73).
- FR-GEN-43. The writer may place <!-- gen:<id> --> markers. Code inserts each marker it did not place at the end of the outline section the template assigns to it (else after the first section) and removes unknown markers.
- FR-GEN-44. Repetition guard (FR-LLM-04): a span of ≥ 50 characters repeated ≥ 3 times, or output that hits max_output_tokens inside an unfinished section, aborts the call; it is retried once.

### 9.6 Code-generated parts

All are deterministic (AC-14): rows and nodes sorted by key, citations from fact evidence.

- FR-GEN-50. Catalog tables (endpoints, screens, jobs, topics, entities, config keys …): one row per fact of the page's kinds; columns from the template's table field (default: key, main attributes, location label).
- FR-GEN-51. Component diagram (graph TD): nodes = components (beyond 30, grouped by build unit as in FR-GEN-23), one subgraph per build unit; edges = calls/imports edges between components with confidence ≥ inferred, aggregated, labelled with their count; top 60 edges by count.
- FR-GEN-52. Service map: nodes = repos or app units; edges = contract link facts, labelled with kind and key (e.g. HTTP GET /orders/{}, topic orders.created); unresolved contracts go dashed to an unresolved node. The edges equal the link facts exactly (AC-12).
- FR-GEN-53. Flow diagram (sequenceDiagram), one per flow fact selected for the page: participants = path nodes grouped by component (screen, handler, service, repository, entity); messages = edges labelled with the callee name; at most 12 messages, a longer path is cut with a note giving the number of omitted steps.
- FR-GEN-54. Data model (erDiagram): entities and fields from data.entity attributes, relations from their attributes; at most 40 entities per diagram, else one diagram per component.
- FR-GEN-55. Glossary: candidate terms = workspace/repo glossary, overlay and pack glossary seeds found in the repo, enum types and values, and domain words (class-name tokens split on case that occur in ≥ 3 components), ranked in that order; at most 150 terms (concise 50). Each term goes to the writer with up to 2 usage excerpts; a definition without a valid citation is removed by validation; user glossary meanings are copied verbatim.
- FR-GEN-56. Wireframes: FR-FACT-31.

### 9.7 Merged workspace wiki

- FR-GEN-60. With wiki.merge: true, after every repo of the run has finished: the page list is fixed by the profile (FR-PROF-03 merged list) and there is no planner pass. Context per page = service summaries (FR-GEN-14) + link and flow facts across repos + generated parts (Service Catalog table, Service Map, cross-repo flow diagrams). Writing and validation are as for repo pages; citations point to fact evidence in each repo.

### 9.8 Small context windows

No step needs a whole file, component, page or repo in one call. Every LLM call works on a bounded unit; when a unit is larger than the role budget B (FR-LLM-03), the step splits it by a fixed rule. The same algorithm runs for every context size, only the split points move, and the quality rules of FR-GEN-78 do not depend on the context size.

- FR-GEN-70. No conversation state. Each call is built from stored records (facts, summaries, plan, drafts) and carries no earlier turns; results pass to later steps only as stored, schema-validated records. No step runs a tool loop (L2 included, FR-GEN-77). Calls of one step run in parallel up to parallel_requests (FR-JOB-12).
- FR-GEN-71. Shared parts first. Every prompt is ordered from most shared to least shared: role rules → pack hints → repo summary → component summary → the item. Model servers with prefix caching then reuse the shared part across calls; output does not change.
- FR-GEN-72. Split rules:

| Step | Unit | When the unit exceeds B | Merge |
|---|---|---|---|
| File summary (S5) | file | split at top-level node boundaries (class, function) into chunks ≤ min(B, file_max_tokens), each with the file outline as header; a single node over the limit is split by lines with a 20-line overlap; at most 8 chunks per file, the rest given as outline only and the summary marked partial: true | one reduce call over the chunk summaries → file summary |
| Component, screen, repo summary | child summaries | groups that fit B | reduce calls, repeated until one result; at most 4 levels |
| Planner pass A | slot list | one call per section; a section over B → slot chunks with the section header repeated | code concatenates, then FR-GEN-27 |
| Planner pass B | pages | pages per call = floor(B / largest candidate list), at least 1 | concatenation |
| Writing (S8) | page | section mode (FR-GEN-73) | join (FR-GEN-73) |
| Repair | page | always per failing section (FR-VAL-07) | the section is replaced |
| Judge (L1) | one claim + its cited ranges | each range cut to the lines around the claim's symbols, with an omission marker | – |
| Glossary | terms | batches of terms per call | concatenation, sorted |

- FR-GEN-73. Section mode. A page is written in one call (page mode) when its context fits B with blocks 1–3 of FR-GEN-34 complete and at least the top 10 symbol bodies (all, if fewer). Otherwise:
  1. Code assigns each context item (fact, summary, symbol body, config text) to exactly one outline section: first by the section's uses in the template or profile outline (fact kinds; symbol roles entry, api, data, config, ui, job); then, for items left, the section with the highest BM25 score of item text (name + summary purpose) against section title + purpose; ties go to the earlier section. A section keeps its items by rank (FR-GEN-23) up to B.
  2. One writer call per H2 section except Purpose and Scope. Input: a shared header (rules, page title and purpose, the full outline with a one-line purpose per section, repo summary purpose, glossary terms) + the section's items. Output: that section only (H2 heading and body), at most min(out(writer), 2,000) tokens. Each call has its own allowed citation set.
  3. Purpose and Scope is written last, from the shared header, the first paragraph of every section and the list of generated parts.
  4. Code joins the sections in outline order, inserts generated parts (FR-GEN-43), removes a Mermaid diagram identical to an earlier one after whitespace normalization, and validates the page as a whole (§10).
  Section calls of one page run in parallel. Every section sees the whole outline with purposes, so sections do not repeat each other.
- FR-GEN-74. Output size limits: file summary ≤ 400 tokens (purpose ≤ 2 sentences, ≤ 8 key_symbols), component summary ≤ 1,500, judge verdict ≤ 200; schemas enforce the counts.
- FR-GEN-75. Excerpt trimming before counting tokens: license header blocks, runs of blank lines, and import/include/using blocks (replaced by one line imports: a, b, c … when ≤ 20 names) are removed. Labels keep the real line ranges; a citation to a range that contains removed lines stays valid.
- FR-GEN-76. Fact values in prompts are given as data with their evidence label; the writer is told to state them as given, never to recompute or rename them.
- FR-GEN-77. L2 probes use one call each: code runs search_wiki for the probe question (top 5 sections, cut to B) and the LLM answers from those sections only (§14.1).
- FR-GEN-78. Quality rules that hold for every context size:
  1. Completeness belongs to code: catalogs, diagrams, service maps and flows come from facts (§9.6), so an item the LLM never saw is still listed; L0 coverage (pack checks) is measured the same way.
  2. Grounding is per call: a citation outside the call's allowed set is removed (FR-VAL-02), so a split never cites what it did not see.
  3. Summaries keep sources at every level (≤ 20 ranges), so pages written from summaries still cite code.
  4. Structural claims are checked against facts and the graph by code (FR-EVAL-10); the same gates (§14.3) apply to every context size.
  5. The run report records each role's context_window, the share of pages written in section mode, the chunked files and the maximum reduce depth, next to the evaluation scores, so a quality drop can be traced to splitting.

### 9.9 Data kept for incremental update (later)

file sha256 from the Source module, node body hashes, summary cache keys, wiki_page.source_hash (hash of the page's context labels, fact keys and file hashes). A later spec regenerates only pages whose source_hash changes.

### 9.10 Validation, publishing, evaluation: §10, §11, §14.

---

## 10. Validation (FR-VAL)

- FR-VAL-01. Parse all citation forms (port of post_process_wiki_content [ref: api/services/wiki/content.py:100], incl. bare filename and [Sources: …]()).
- FR-VAL-02. Valid = file exists in the snapshot and range within its line count; grounded = overlaps the allowed set. Invalid citations are removed (AR-1); counts stored.
- FR-VAL-03. Internal links must resolve to planned pages; others become plain text.
- FR-VAL-04. Mermaid validated with the mermaid parser (Node, when available) or light checks; failing diagrams go to repair; still failing → replaced by a code block with a note.
- FR-VAL-05. Required sections of the outline (profile + packs) must be present (heading match, case-insensitive, translated titles allowed via outline aliases).
- FR-VAL-06. Fact references in the page ([F:<fact-key>] markers the writer may use) must exist.
- FR-VAL-07. Zero valid citations, failing Mermaid, missing required sections or length < validate.min_chars (800) → one repair round. Repair works per section: for each failing section one call with the section draft, its problem list and its allowed labels (not the full context); a missing required section is written in section mode (FR-GEN-73). Still zero citations → failed (AR-2); other problems → published with issues.

---

## 11. Publishing (FR-PUB)

- FR-PUB-01. Pages in PostgreSQL wiki_page (run_id, page_key) with Markdown and front matter (key, number, title, repo, snapshot, graph_version, preset, packs, profile, generated_at, model, status, issues, citations{total, valid, grounded}); evaluation data is joined from eval_result at read time (FR-EVAL-04).
- FR-PUB-02. Citation links: viewer link codewiki://<repo>/<path>#L<a>-L<b> (mock UI code view), or external link from the snapshot's web_url_template (commit-pinned).
- FR-PUB-03. OpenSearch: page sections (≤ 800 tokens, heading path anchor) and summaries into cw_chunks (BM25 + kNN); facts into cw_facts (keyword/text); graph nodes into cw_symbols. Documents carry run_id, snapshot_id.
- FR-PUB-04. Per-repo publication pointer publication(workspace, scope_key, run_id) upserted in one transaction when a repo's pages and index documents are written; readers resolve through it. Previous runs kept retention.keep_runs (3) for rollback.
- FR-PUB-05. Per-repo independence: a failed repo keeps its current publication (marked stale); the merged wiki is built after the run's repos finish, from current publications.
- FR-PUB-06. Export: Markdown zip, JSON, single-file HTML (viewer + cited code ranges ±10 lines, redacted) to s3://…/exports/, tagged with classification.

---

## 12. Job queue, execution and run limits (FR-JOB)

- FR-JOB-01. Queue = PostgreSQL table job; claim with UPDATE … WHERE id = (SELECT … FOR UPDATE SKIP LOCKED LIMIT 1) ordered by priority, fair_rank, created_at (fair_rank = running jobs of the same run) so runs share workers.
- FR-JOB-02. Job kinds: run.admit (cpu) → per repo repo.import (cpu) → repo.detect (cpu) → repo.facts (cpu) → run.link (cpu, once all repos of the run have facts) → repo.summarize × batches of 50 files (llm) → repo.rollup (llm, component/screen/repo summaries, FR-GEN-14) → repo.brief (llm, System Brief, FA §3) → repo.functional (llm, only with profile functional, FA §4) → repo.plan per enabled profile (llm, passes A and B, FR-GEN-25..26) → page.write × pages (llm, includes S7–S9b: L1 for sampled pages before publish) → repo.publish (cpu) → repo.evaluate (cpu for L0 coverage; llm for L2, after publish) → merged workspace.plan/page/publish if enabled → run.finalize.
- FR-JOB-03. Fan-in counters decremented in the same transaction that completes a child; the transaction reaching 0 enqueues the next job; unique index on (run_id, repo_id, kind, payload->>'key') prevents double enqueue.
- FR-JOB-04. Leases with heartbeat (30 s) and a reaper (60 s); jobs idempotent (outputs keyed by hashes or (run_id, key) upserts).
- FR-JOB-05. Retries for transient errors (timeouts, 429, 5xx, connection) with exponential backoff + jitter (30 s → 15 min), max_attempts 4; permanent errors fail at once; a failed page still decrements its counter; a failed repo-level job marks the repo failed.
- FR-JOB-06. Cancel: run CANCELLING, queued jobs cancelled, running jobs stop between LLM calls; pointers untouched.
- FR-JOB-07. One active run per workspace (partial unique index); a second request returns 409 with the active run id.
- FR-JOB-10. Admission limits (overridable by admins within limits.max_override): repos per run 30, files per repo 10K, LOC per repo 500K, LOC per run 2M, estimated tokens per run (60M in / 10M out). Estimate from file token counts, cache hit rate, page budget, evaluation settings; stored in run.estimate.
- FR-JOB-11. Runtime budgets: stop enqueuing LLM jobs at 120% of the estimate or limits.max_tokens_per_run; remaining pages failed: budget, run COMPLETED_WITH_ERRORS. Run wall clock ≤ 24 h. Job timeouts: import 30 min, detect 10, facts 60, summarize batch 20, rollup 30, brief 30, functional 30, plan 15, page 10, publish 30, evaluate 60. Per-file tree-sitter query timeout 10 s in a child process pool, RSS cap 1 GB.
- FR-JOB-12. Parallel LLM requests per model: limits.llm.<model>.parallel_requests (default 16) is the module's only capacity setting; model serving is outside this spec. Slots are PostgreSQL advisory locks shared by all workers. Workers issue calls asynchronously, and calls inside one job (files of a summary batch, sections of a page, judge votes, planner batches) run in parallel within the free slots. RPM/TPM are enforced by LiteLLM; 429 is transient. reserved_interactive slots (default 1) are kept free for read API query embeddings and future interactive use.
- FR-JOB-13. At most limits.max_active_runs (2) runs RUNNING; others wait FIFO.
- FR-JOB-14. Metrics at /metrics: queue depth by kind, latency, retries, slot waits, tokens by model/role/run.
- Run status: PENDING → RUNNING → (CANCELLING →) COMPLETED | COMPLETED_WITH_ERRORS | FAILED | CANCELLED. Repo stage: QUEUED → IMPORTING → DETECTING → EXTRACTING → LINKING → SUMMARIZING → PLANNING → WRITING → PUBLISHING → EVALUATING → PUBLISHED | FAILED | CANCELLED. Progress pushed via LISTEN/NOTIFY to SSE.

---

## 13. LLM usage (FR-LLM)

- FR-LLM-01. Default: Gemma 4 12B, 64K, tool calling, local behind LiteLLM; roles summarizer, planner, writer, repair, judge map to LiteLLM model names (per workspace overridable).
- FR-LLM-02. Structured output via response_format: json_schema when the model entry has structured_output: true; schema validation; one repair call; salvage parsing; then permanent failure.
- FR-LLM-03. Budgets come from each role model's context_window: out(r) = min(max_output_tokens.<r>, floor(0.25 × context_window)), B(r) = min(llm.budgets.<r>_in, floor(0.9 × context_window) − out(r)); before each call prompt_tokens + out(r) ≤ 0.9 × context_window. Units larger than B are split (§9.8). A model with context_window < 16,384 is rejected for any role at admission (422 context_too_small).
- FR-LLM-04. Small-model guardrails: outline given by plan/profile, per-page limits by depth (FR-GEN-29), temperature ≤ 0.3, repetition-loop detection aborts and retries.
- FR-LLM-05. Classification gate: model entries tagged locality: local|public; confidential/restricted workspaces (default confidential) use only local models (AR-8); internal workspaces MAY use public models per role when llm.allow_public is true.
- FR-LLM-06. The judge is model-agnostic: any catalogue model allowed by the gate; reliability comes from the judge strategy in §14.2, not from a specific model.
- FR-LLM-07. Embeddings follow the gate; default local embedding model. Prompt/response bodies are not logged (llm.log_bodies: false).
- FR-LLM-08. Model requirements per role. Every role runs from 16K context upwards (§9.8); the "context for full budgets" column is where no splitting is needed for a typical unit (= (input budget + output cap) / 0.9, FR-LLM-03):

| Role | Calls (comprehensive repo, ~1,000 files, ~20 components) | Context for full budgets | Output | Needs |
|---|---|---|---|---|
| summarizer (files, roll-up) | ~1,000 + ~30 | 12K | JSON, ≤ 400 (roll-up ≤ 1,500) | JSON schema |
| planner | 1–6 | 54K | JSON, ≤ 8,000 | JSON schema |
| writer, repair | 40–60 pages (more calls in section mode), repair per failing section | 36K | Markdown, ≤ 8,000 (concise ≤ 4,000) | Mermaid, wiki.language |
| judge (L1), probe answers (L2) | ~46 per judged page; ≤ 50 probes per repo, one call each | 20K | JSON, ≤ 200 | temperature 0 |
| embedding | page sections, summaries, read API queries | – | 1,024-dim vector | multilingual when wiki.language ≠ en |

- FR-LLM-09. Model set. Minimum: one chat model that meets every role (≥ 16K context, 64K for the full budgets; JSON-schema output) and one embedding model; the default Gemma 4 12B 64K plus a local embedding model is enough. With one chat model the judge equals the writer: the report shows self_judged and L1 gates act only after calibration (FR-EVAL-15). Recommended: a second gate-allowed chat model of another model family in eval.judge_models for cross-model consensus (FR-EVAL-13). Optional: a larger gate-allowed model for planner only (1–6 calls per repo). More models do not add throughput; parallel_requests does (FR-JOB-12).
- FR-LLM-10. Run time depends on parallel_requests and on the model server, which is outside this spec. The run report and metrics give tokens, calls, slot waits and wall time per step (FR-JOB-14) so the setting can be tuned. A maximum-size workspace (~66M in / ~12M out) exceeds the default max_tokens_per_run (60M / 10M) and needs an admin override (max_override.max_tokens_per_run). Re-runs on unchanged snapshots skip file summaries (cache, FR-GEN-12).

---

## 14. Evaluation (FR-EVAL)

### 14.1 Layers

| Layer | What | How | When |
|---|---|---|---|
| L0 Structural | citation validity and grounding; coverage of facts (pack checks: e.g. every HTTP endpoint, screen, scheduled job, ISR, RTOS task mentioned in at least one page); required sections present; orphan pages; unresolved contracts count | code | every run, every repo |
| L1 Claim verification | split each page into atomic claims (LLM, JSON); classify each claim against its cited ranges as supported, contradicted, unverifiable (judge LLM with the cited code only); structural claims ("A calls B", "X exposes POST /y", "screen S has field F") are checked against facts/graph by code first | judge + code | eval.l1: all | sample | off (default sample, 30% of pages, all high importance pages) |
| L2 QA probes | probe questions generated **from facts** by templates in packs (e.g. "Which service consumes topic T?", "Which API does screen S call when saving?", "Which ISR handles UART1?") with the answer known from facts; code retrieves the top 5 wiki sections with search_wiki and an LLM answers in one call from those sections only (no code, no tool loop, FR-GEN-77); scored by exact/fuzzy match against the fact | templates + LLM | eval.l2: on | off (default on, ≤ 50 probes per repo) |
| L3 Human review | per pilot repo, a "golden facts" list (20+ facts with proof files) entered in settings; reviewers rate sampled pages with a rubric (correct / partly / wrong / missing-important); readers flag paragraphs as inaccurate in the viewer | people | continuous |

### 14.2 Judge strategy (model-agnostic)

The judge may be the same model as the writer (e.g. only one local model is allowed for confidential code). These rules make its verdicts reliable enough without naming a model:

- FR-EVAL-10. **Code before LLM**: every claim that can be checked against facts or the graph (calls, inheritance, endpoints, fields, topics, tasks, ISRs, config keys) is decided by code. Only the rest goes to the judge.
- FR-EVAL-11. **Blind verification**: the judge sees one claim and only its cited code ranges (redacted), never the page, the writer prompt or the writer's context; temperature 0; JSON output {verdict: supported|contradicted|unverifiable, quote}.
- FR-EVAL-12. **Quote grounding**: supported and contradicted verdicts MUST include a verbatim quote from the cited code; code checks the quote exists in the cited range; a verdict whose quote is missing or not found becomes unverifiable.
- FR-EVAL-13. **Consensus**: each judged claim is evaluated eval.judge_votes times (default 3) with varied prompt phrasing and evidence order; majority wins; no majority → unverifiable. When a second allowed model exists in the catalogue (eval.judge_models list), votes are spread across models (cross-model consensus).
- FR-EVAL-14. **Calibration**: a calibration set per judge configuration (model + mode) is built automatically from facts and golden facts: true claims generated from facts, plus false claims made by mutation (swap method/class names, change numbers, paths, HTTP methods, topic names, invert conditions). The judge is run on it; precision/recall for contradicted and agreement are stored in judge_calibration. Calibration reruns when the model, prompt version or rule set changes, and weekly on a sample.
- FR-EVAL-15. **Gating uses calibrated judges only**: L1 gates (FR-EVAL-02) apply only when the judge configuration's calibration precision for contradicted ≥ eval.judge_min_precision (default 0.85); otherwise L1 scores are reported as uncalibrated, no badge or regeneration is triggered by them, and the report flags self_judged when judge = writer.
- FR-EVAL-16. **L2 without a judge**: probe answers are compared with the fact values by code (normalized exact match, then token-level fuzzy match ≥ 0.85); the LLM only answers, it never grades.

### 14.3 Scores and gates

- FR-EVAL-01. Page score: faithfulness = supported / (supported + contradicted + unverifiable) (L1), contradicted count, citation validity/grounding (L0). Repo score: L0 coverage per check, mean faithfulness, L2 probe accuracy, L3 golden-fact recall and rubric scores.
- FR-EVAL-02. Gates (settings): a page with contradicted ≥ 1 or faithfulness < eval.page_min (0.8) gets a **low confidence** badge and is listed in the run report; with eval.repair_on_fail: true it gets one regeneration with the contradicted claims as feedback before publishing. A repo below eval.repo_min_coverage (0.9) is published with a warning.
- FR-EVAL-03. Reader flags (POST /feedback) create review items attached to page key + anchor; flags are inputs for the next run's writer (as "reported inaccuracies, verify carefully") and for L3 metrics.
- FR-EVAL-04. Evaluation results are stored per run (eval_result) and joined at read time (pages are not rewritten after publish; badges and scores in the UI and read API come from eval_result), and appear in the run report (S3 JSON + API), and trended across runs.
- FR-EVAL-05. Targets for pilot acceptance: citation validity 100%; grounded ≥ 90%; L0 coverage ≥ 90% per pack check; mean faithfulness ≥ 0.85 with contradicted ≤ 2% of claims; L2 accuracy ≥ 75%; golden-fact recall ≥ 70%.

---

## 15. Agent-readable read contract (FR-READ)

- FR-READ-01. Stable keys: page "<repo>/<page-id>" (_workspace/…), anchors = slugified heading path, symbol "<repo>:<qualified_name>", fact "<repo>:<kind>:<key>", code range "<repo>/<path>:<a>-<b>@<snapshot>".
- FR-READ-02. Current publication by default; run_id/snapshot pin reads; responses state run_id, snapshot_id, graph_version.
- FR-READ-03. Citation formats [W:<page-key>#<anchor>], [C:<repo>/<path>:<a>-<b>], [F:<fact-key>]; resolve validates them.
- FR-READ-04. Bounded and redacted: code ≤ read.max_code_lines (150) per call; results ≤ read.max_results (30); calls returning code are audited.
- FR-READ-05. index.md per workspace (page tree with keys and purposes); pages also as raw Markdown.
- FR-READ-06. Responses carry content_trust: "data".

| Operation | Input | Output |
|---|---|---|
| index | workspace | Markdown index |
| list_pages | workspace, repo? | [{key, number, title, parent, status, purpose, eval}] |
| read_page | key, anchor?, run_id? | {front_matter, markdown} |
| search_wiki | query, repo?, k?, kinds? | [{key, anchor, title, snippet, score, kind}] |
| get_summary | kind, target | {text, sources[]} |
| list_facts | repo?, kind?, query? | [{key, kind, attrs, evidence[], confidence}] |
| find_symbol | name, kind?, repo? | [{key, kind, signature, location, summary?}] |
| get_relations | symbol key, direction, depth? | [{key, location, confidence}] |
| get_flows | screen/contract/symbol key | [{path:[keys], evidence}] |
| get_service_map | workspace, service? | services, contracts, links, unresolved |
| read_code | repo, path, start, end, snapshot? | {lines[], snapshot_id} (redacted, from cw_code) |
| search_code | query, repo?, glob? | [{repo, path, line, text}] |
| resolve | citations[] | [{citation, valid, target, reason?}] |

A thin MCP server over these operations is expected in the agent phase without changes to this module.

---

## 16. Settings and interfaces

### 16.1 Settings model (FR-SET)

- FR-SET-01. Settings live in the module (PostgreSQL), are edited through the settings API by the web app's UI, and are versioned (every change creates a version with author and timestamp; a run records the version it used).
- FR-SET-02. Levels: **deployment** (stores, LLM catalogue, limits, retention; file/env, not UI), **workspace** (UI), **repo** (UI), **pack/profile library** (UI, admin).

| Level | Settings |
|---|---|
| Workspace | name, classification, admin_groups, repos (Source module repo ids), wiki language (one), profile (wiki) and depth, merge, auto_run, model per role (within the gate), evaluation options (l1, l2, gates), pack version pins, overlay pack, limit overrides (admin) |
| Repo | include/exclude globs, app units (path prefix, preset proposed → confirmed, extra packs; FR-PACK-15), embedded variant (defines or config path), guidance: business notes, glossary terms, required pages, page outline overrides, components to emphasize/ignore, golden facts (L3) |
| Library (global admin) | packs and overlays (upload, validate, enable, version), profiles |

- FR-SET-04. **Redaction glossary**: entries {kind: term|regex|config_key|file_glob, value, label, case_sensitive, enabled} at global and workspace scope; regexes are validated (compile, max length 500, linear-time engine re2 or timeout) before saving; versioned like other settings (NFR-01).
- FR-SET-03. Guidance text is passed to planner and writer as context marked "from maintainers", never as instructions overriding AR rules (AR-4).

### 16.2 Settings properties and screen mock (hand-off to the web app team)

The web app team builds the settings, run and library screens (D-22). This module provides the settings API (§16.3), the property list below (also served as JSON Schema at GET /api/settings/schema so forms can be generated and validated), and the mock below as a layout reference only.

~~~
Workspace ▸ billing-platform ▸ Settings
┌ General ────────────────────────────────────────────────────────────────┐
│ Classification [confidential ▾]  Language [Tiếng Việt ▾]  Depth [comprehensive ▾] │
│ Merge system wiki [x]   Auto-run on new graph [ ]                         │
├ Repos ──────────────────────────────────────────────────────────────────┤
│ order-service   preset: be-java-spring (auto 0.94) [Confirm] [Edit packs] │
│ admin-portal    preset: fe-angular (confirmed)  + fe-be-link              │
│ pos-terminal    preset: desktop-csharp-winforms + legacy-csharp-netfx     │
│ meter-fw        preset: embedded-c-rtos  variant: [BOARD_V2, USE_CAN]     │
├ Models (gate: local only) ──────────────────────────────────────────────┤
│ summarizer [gemma-4-12b ▾] planner [gemma-4-12b ▾] writer [gemma-4-12b ▾] judge [gemma-4-12b ▾ ⚠ self-judged] │
├ Evaluation ─────────────────────────────────────────────────────────────┤
│ L1 [sample 30% ▾]  L2 probes [on]  page min faithfulness [0.80]           │
├ Run ────────────────────────────────────────────────────────────────────┤
│ Estimate: 1.9M LOC · ~41M tokens in · 6.2M out · ~9 h   [Run now]         │
└─────────────────────────────────────────────────────────────────────────┘
Repo ▸ order-service ▸ Guidance: notes · glossary · required pages · outlines · golden facts
Library: packs (version, tier, status, fixtures ✓) · overlays · profiles
~~~

**Workspace properties** (edit: workspace admin unless noted)

| Property | Type | Default | Validation / notes |
|---|---|---|---|
| name | string | – | unique, [a-z0-9-]{3,64}; immutable after creation |
| classification | enum internal|confidential|restricted | confidential | lowering it requires global admin |
| admin_groups | string[] | [] | group names from the web app's IdP |
| repos | {source_repo_id, name}[] | [] | source_repo_id must exist in the Source module; ≤ limits.max_repos_per_run |
| wiki.language | enum (lang codes, deepwiki-open list) | en | one per workspace |
| wiki.profiles | string[] (profile id@version) | ["wiki@1"] | enabled profiles only; functional@1 adds the functional wiki (FR-PROF-05) |
| brief.consensus_votes / brief.max_questions / brief.review | int / int / enum off|on | 3 / 20 / off | FA §7; brief.review: on makes a run wait after S5b |
| functional.max_use_case_pages / functional.max_pages | int / int | 150 / 250 | FA §5 |
| wiki.depth | enum concise|comprehensive | comprehensive | |
| wiki.merge | bool | false | merged system wiki (FR-PROF-03) |
| wiki.max_pages | int | 120 | 10–300 |
| auto_run | bool | false | run on graph.ready |
| llm.models.{summarizer,planner,writer,repair,judge} | string (catalogue name) | deployment defaults | must pass the classification gate (FR-LLM-05); UI shows self_judged warning when judge = writer |
| llm.allow_public | bool | false | only for internal; global admin |
| validation.verify_pass | boolean | false | Developer profile only. GA §10 check 41, metered as verify under the repair budget. Separate from eval.l1. |
| eval.l1 | enum all|sample|off | sample | |
| eval.l1_ratio | float | 0.3 | 0.05–1.0 |
| eval.l2 | bool | true | |
| eval.page_min | float | 0.8 | 0–1 |
| eval.repo_min_coverage | float | 0.9 | 0–1 |
| eval.repair_on_fail | bool | false | |
| eval.judge_votes | int | 3 | 1–7, odd |
| eval.judge_models | string[] | [] (= judge role model) | gate-allowed models; > 1 enables cross-model consensus |
| eval.judge_min_precision | float | 0.85 | calibration threshold for gating (FR-EVAL-15) |
| packs.pins | {pack_id: version} | latest enabled | enabled versions only |
| packs.overlay | string (pack id@version) | none | tier overlay only |
| limits.overrides | map (limit → value) | none | ≤ limits.max_override; global admin |

| redaction.glossary | {kind, value, label, case_sensitive, enabled}[] | [] | FR-SET-04; ≤ 2,000 entries |

**Repo properties** (edit: workspace admin)

| Property | Type | Default | Validation / notes |
|---|---|---|---|
| include / exclude | glob[] | [] | valid globs |
| units | {unit, path_prefix, preset, extra_packs[], confirmed}[] | detection proposal, confirmed=false | unit [a-z0-9-]{1,32}, unique; prefixes must not overlap; presets/packs enabled (FR-PACK-15) |
| variant.defines | string[] | [] | embedded only (FR-PACK-20) |
| variant.config_path | string | none | path in snapshot (compile_commands.json, defconfig) |
| guidance.notes | markdown | empty | ≤ 8,000 chars; treated as data (FR-SET-03) |
| guidance.glossary | {term, meaning}[] | [] | ≤ 500 entries |
| guidance.required_pages | {title, purpose}[] | [] | ≤ 20 |
| guidance.outline_overrides | {doc_type, sections[]}[] | [] | doc types of active packs/profile |
| guidance.emphasize / guidance.ignore | path or component key[] | [] | |
| golden_facts | {statement, proof:[{path, start, end}]}[] | [] | proof ranges validated against the latest snapshot |

**Read-only data the screens show** (from the API): detection scores and proposal, unknown-stack report, estimate, run status/progress (SSE), run report with evaluation summary, settings version history (diff, author, time), pack/profile list with validation status.

**Library properties** (edit: global admin): pack/profile upload (zip of declarative content), enabled per version, validation report (FR-PACK-13); global redaction.glossary (same shape as the workspace property).


### 16.3 HTTP API

Authentication: service-to-service token from the web app; the web app passes the end user (X-User, X-User-Groups, X-User-Roles) and has already authorized workspace access. The module checks the service token and two roles: **workspace admin** = user in a group listed in the workspace setting admin_groups, or holding the global role; **global admin** = X-User-Roles contains auth.global_admin_role (default codewiki-admin), required for the pack/profile library and deployment-wide operations. Every call records the user in audit (D-16).

| Method | Path | Purpose |
|---|---|---|
| GET | /api/settings/schema | JSON Schema of workspace, repo and library properties (§16.2) |
| GET/PUT | /api/workspaces/{ws}/settings | workspace settings (versioned) |
| GET | /api/workspaces/{ws}/settings/versions | history with diffs |
| GET/PUT | /api/workspaces/{ws}/repos/{repo}/settings | repo settings, guidance, golden facts |
| GET | /api/workspaces/{ws}/repos/{repo}/detection | pack scores, proposed preset, unknown-stack report |
| GET/POST | /api/library/packs | list, upload (declarative only), validate, enable |
| GET/POST | /api/library/profiles | list, upload, enable |
| GET | /api/workspaces/{ws}/estimate | admission estimate |
| POST | /api/workspaces/{ws}/runs | start run {repos?, overrides?} → 202 / 409 / 422 |
| GET | /api/runs/{id}, /api/runs/{id}/events | status, SSE progress |
| POST | /api/runs/{id}/cancel | cancel |
| POST | /api/workspaces/{ws}/repos/{repo}/rollback | {run_id} |
| GET | /api/runs/{id}/report | run + evaluation report |
| POST | /api/workspaces/{ws}/feedback | reader flag {page_key, anchor, text} |
| POST | /events | graph.ready events (signed) |
| GET | read API routes for §15 under /api/workspaces/{ws}/… (index.md, pages, search, summaries, facts, symbols, relations, flows, services, code, code/search, resolve) | read contract |
| GET | /metrics, /healthz | ops |

### 16.4 Python API (function list)

| Function | Input → Output |
|---|---|
| SourceAdapter.get_snapshot/list_files/read_file/latest_snapshot | §5.1 |
| GraphAdapter.get_graph(snapshot_id) | → GraphVersion{nodes, edges, communities, meta} (streamed) |
| import_graph(run, repo, graph) | → ImportStats |
| detect(repo, snapshot, graph, packs) | → Detection{scores, preset, extra_packs, unknown_stack} |
| load_pack(path_or_blob) / validate_pack(pack) | → Pack / ValidationReport |
| run_extractors(repo, packs, graph, files) | → list[Fact] |
| build_components(repo, graph, facts, packs) | → list[Component] |
| link(run) | → LinkStats (contracts, FE→BE, flows) |
| summarize(targets, llm) | → SummaryStats |
| plan(repo, profile, packs, guidance, llm) | → PageTree |
| render_generated(page, facts) | → dict[marker, markdown] (tables, Mermaid, wireframes) |
| assemble_context(page, budget) | → PageContext |
| write_page(page, ctx, llm) | → PageDraft |
| validate_page(draft, ctx) / repair_page(...) | → ValidationReport / PageDraft |
| publish_repo(run, repo) | → Publication |
| evaluate(run, repo, layers) | → EvalReport |
| estimate(workspace, repos) | → Estimate |
| submit_run / cancel_run / claim_job / execute_job / complete_job / fail_job / llm_slot | §12 |
| read_* | §15 |

All LLM-calling functions take an Llm object (chat, embed) so tests use a fake.

### 16.5 Deployment configuration (file/env)

~~~yaml
postgres: {dsn_env: CODEWIKI_PG_DSN, schema: codewiki}
opensearch: {url: https://opensearch.local:9200, user_env: CODEWIKI_OS_USER, password_env: CODEWIKI_OS_PASSWORD, index_prefix: cw_}
s3: {endpoint: https://s3.local, bucket: codewiki, prefix: prod/, sse: aws:kms, kms_key_id_env: CODEWIKI_S3_KMS_KEY}
source_adapter: {kind: rest, base_url: http://webapp-source.local, token_env: CODEWIKI_SRC_TOKEN}
graph_adapter:  {kind: rest, base_url: http://webapp-graph.local,  token_env: CODEWIKI_GRAPH_TOKEN}
events: {secret_env: CODEWIKI_EVENTS_SECRET}
auth: {service_token_env: CODEWIKI_SERVICE_TOKEN, global_admin_role: codewiki-admin}
llm:
  base_url: http://litellm.local:4000/v1
  api_key_env: CODEWIKI_LLM_API_KEY
  catalogue:
    gemma-4-12b:  {locality: local,  context_window: 65536,  tool_calling: true, structured_output: true}
    public-large: {locality: public, context_window: 200000, tool_calling: true, structured_output: true}
  defaults: {summarizer: gemma-4-12b, planner: gemma-4-12b, writer: gemma-4-12b, repair: gemma-4-12b, judge: gemma-4-12b}
  temperature: {summarizer: 0.1, planner: 0.2, writer: 0.3, judge: 0.0}
  max_output_tokens: {summarizer: 400, rollup: 1500, planner: 8000, writer: 8000, writer_concise: 4000, judge: 2000}
  budgets: {writer_in: 24000, planner_in: 40000, summarizer_in: 8000, judge_in: 16000}
  log_bodies: false
embedding: {model: local-embed, locality: local, dimensions: 1024}
limits:
  max_active_runs: 2
  max_repos_per_run: 30
  max_files_per_repo: 10000
  max_loc_per_repo: 500000
  max_loc_per_run: 2000000
  max_tokens_per_run: {input: 60000000, output: 10000000}
  max_run_hours: 24
  llm: {gemma-4-12b: {parallel_requests: 16, reserved_interactive: 1}, public-large: {parallel_requests: 16, reserved_interactive: 1}}
  max_override: {max_loc_per_repo: 2000000, max_loc_per_run: 4000000, max_tokens_per_run: {input: 150000000, output: 25000000}}
retention: {keep_runs: 3, audit_days: 365, eval_days: 365}
redaction: {rules_version: builtin-1, data_files: schema_only, entropy_min: 4.0, max_findings_per_file: 50}
read: {max_code_lines: 150, max_results: 30}
~~~

Workspace/repo defaults (used when settings are empty): wiki.language: en, depth: comprehensive, merge: false, max_pages: 120, components {max_files: 150, min_files: 3}, summaries {scope: non_test, file_max_tokens: 6000}, writer.retries: 2, validate {mermaid: true, min_chars: 800}, flows.max_depth: 6, eval {l1: sample, l1_ratio: 0.3, l2: on, page_min: 0.8, repo_min_coverage: 0.9, repair_on_fail: false, judge_votes: 3, judge_models: [], judge_min_precision: 0.85}.

Mapping from deepwiki-open settings: providers/models → llm.catalogue + roles; embedder/retriever/splitter → embedding, OpenSearch, heading chunks; repo.json filters → FR-IN-03 + repo include/exclude; lang.json → wiki.language; comprehensive → depth; concurrency/retry env vars → limits, worker slots, writer.retries; auth code → service token.

---

## 17. Mock UI (UI)

Read-only wiki viewer, static files served by the module, using the read API (D-7).

~~~
┌───────────────────────────────────────────────────────────────────────────┐
│ Code Wiki ▾ billing-platform  [ order-service ▾ ]  be-java-spring · a1b2c3d · 2026-12-09  🔍 │
├────────────────────────┬──────────────────────────────────────────────────┤
│ SYSTEM [if merged]     │ 4.2 Screen: Order Entry        ⚠ low confidence  │
│  1 System Overview     │ ▸ Relevant source files (6)                      │
│  2 Service Map         │ ## Purpose and Scope                             │
│ ADMIN-PORTAL           │ …                                                │
│  1 Overview            │ <wireframe, approximate from source layout>      │
│  2 Architecture        │ | Field | Type | Required | Validation | …       │
│  3 Components          │ Sources: order-entry.component.html:12-80 ↗      │
│  4 Screens             │ ~~~mermaid sequenceDiagram (screen→API→service)~~~│
│   4.1 Login            │ ┌─ code view ──────────────────────────────────┐ │
│   4.2 Order Entry ●    │ │ 41  save(): void { this.api.create(…) }      │ │
│  5 Key Flows           │ └──────────────────────────────────────────────┘ │
│  6 Config & Deploy     │ [⚑ Report inaccuracy]   faithfulness 0.74 · 3/41 │
│  7 Glossary            │ On this page: Purpose · Fields · Actions · Flow  │
└────────────────────────┴──────────────────────────────────────────────────┘
~~~

- UI-01. Left: numbered tree (merged section first when published, then repos); failed/stale/low-confidence markers.
- UI-02. Centre: Markdown, Mermaid, tables, code-generated wireframes, collapsible "Relevant source files", "On this page".
- UI-03. Citation click → inline code view (read API code), external link when available.
- UI-04. Symbol names → popover from find_symbol; fact markers → popover from list_facts.
- UI-05. Header: workspace, repo, preset, snapshot, date, stale badge, search.
- UI-06. Page footer: evaluation summary (faithfulness, contradicted/claims) and "Report inaccuracy" (FR-EVAL-03).
- UI-07. Works offline (vendored assets), keyboard navigable, light/dark.

---

## 18. Non-functional requirements

### 18.1 Security, privacy, compliance

- NFR-01. Redaction runs in memory on every file excerpt before it enters a prompt, a page, a summary, a fact attribute, an index document, the cw_code copy or a read API response. Placeholders «redacted:<kind>» keep line count; redaction is deterministic so hashes are stable. Three rule sources, all regex/data driven (no NLP service, D-24):
  1. **Credentials in source code** (built-in rule set, maintained as data in the format of gitleaks rules, port of its default rules allowed under its MIT licence): private keys (PEM/OpenSSH/PGP blocks), cloud keys (AWS access/secret keys, Azure storage keys and SAS tokens, GCP service-account JSON), platform tokens with known prefixes (GitHub, GitLab, Slack, npm, PyPI, Docker Hub, JWT), OAuth client secrets, API keys and passwords in assignments and config (password|passwd|pwd|secret|token|api[_-]?key|client[_-]?secret|private[_-]?key|access[_-]?key|credential as key names in code, .properties, .yml, .json, .xml, web.config/app.config <add key=… value=…>), connection strings with Password=/Pwd=/User ID= + password, credentials in URLs (scheme://user:pass@), LDAP bind passwords, .npmrc/.pypirc/.docker/config.json/.netrc/settings.xml auth entries, high-entropy strings (Shannon entropy ≥ 4.0 over ≥ 20 chars) assigned to key-like names. Files that are credentials by nature are excluded entirely: *.pem, *.key, *.p12, *.pfx, *.jks, *.keystore, id_rsa*, *.kdbx, .env (but .env.example is kept, values redacted).
  2. **PII** (built-in): e-mail, phone (VN/E.164), CMND/CCCD in labelled context, Luhn-valid card numbers, bank accounts/IBAN in labelled context, tax codes, dates of birth in labelled context, public IP addresses.
  3. **Redaction glossary** (managed in settings, FR-SET-04): company-specific items that must be masked — literal terms (customer and partner names, person names, internal host names, project code names, addresses), regex patterns, config key names whose values are always masked, file globs to exclude. Global (global admin) and per workspace (workspace admin), versioned.
- NFR-01a. The redaction rule set version (built-in version + glossary versions) is part of every cache key that holds redacted text (summaries, cw_code, facts); changing the glossary marks affected repos redaction_outdated and the next run re-redacts; the settings UI warns that existing published pages keep the old masking until that run.
- NFR-01b. Redaction counts per kind are reported per run (never the values). A file whose credential findings exceed redaction.max_findings_per_file (default 50) is excluded and listed for review.
- NFR-02. Data files: SQL keeps DDL only; CSV/TSV/JSON/XML fixtures > 4 KB keep headers/first-level keys only (redaction.data_files: schema_only).
- NFR-03. The module stores no raw source. Redacted text lives in pages, facts, summaries, the cw_code copy of published snapshots and exports (AR-9, FR-IN-01).
- NFR-04. TLS to all stores, Source/Graph adapters and LiteLLM; S3 SSE-KMS; objects tagged with workspace and classification.
- NFR-05. Audit (audit table, 365 days): run start/cancel/rollback, settings changes (diff), pack/profile uploads, exports, purges, read calls returning code, LLM calls (model, locality, tokens; no content).
- NFR-06. Retention and purge: runs beyond keep_runs deleted with their pages, facts, index documents and evaluation data; purge removes a workspace/repo from PostgreSQL, OpenSearch and S3 and is audited.
- NFR-07. Egress only to LiteLLM and only to gate-allowed models (AR-8); the gateway MUST disable provider-side logging/retention for public providers (deployment checklist).
- NFR-08. Uploaded packs are data only (AR-10); tree-sitter queries run with timeouts and memory caps; templates are rendered with a sandboxed template engine (no code execution).
- NFR-09. Logs: no keys, raw file content, prompt bodies or PII.

### 18.2 Operation

- NFR-10. Stateless API and workers; horizontal scaling per worker class; forward-only migrations with tested rollback scripts.
- NFR-11. Resumable runs (leases, idempotent jobs, caches).
- NFR-12. Determinism for S1–S4, S7, generated parts, validation and L0.
- NFR-13. Observability: JSON logs with run/job/workspace ids, /metrics, run reports with stage durations, tokens by model/role, cache hit rate, failures, citation and evaluation scores, redaction counts.

### 18.3 Performance

| Item | Target |
|---|---|
| S1–S4 for 500K LOC | ≤ 15 min on one cpu worker (2 CPU) |
| Re-run, unchanged snapshot | 0 summarizer calls |
| Queue claim + complete | ≤ 50 ms p95 at 10K queued jobs |
| Read API page / search | ≤ 300 ms / ≤ 800 ms p95 |

---

## 19. Data model (PostgreSQL schema codewiki, indicative)

~~~text
workspace(name PK, settings_version_id, created_at)
settings_version(id PK, scope [workspace|repo|library], scope_key, body JSONB, author, created_at)
repo(id PK, workspace, source_repo_id, name, settings_version_id, UNIQUE(workspace, name))
pack(id, version, tier, origin [builtin|uploaded], manifest JSONB, skill_md TEXT, files JSONB, status, PRIMARY KEY(id, version))
profile(id, version, body JSONB, templates JSONB, status, PRIMARY KEY(id, version))
run(id UUID PK, workspace, requested_by, status, settings_version_ids JSONB, pack_versions JSONB, profile, limits JSONB,
    estimate JSONB, stats JSONB, created_at, started_at, finished_at, error)
run_repo(run_id, repo_id, snapshot_id, graph_version, units JSONB [{unit, path_prefix, preset, packs}], status, stage, pending_jobs, error, PRIMARY KEY(run_id, repo_id))
job(id PK, run_id, repo_id, kind, payload JSONB, worker_class, status, priority, attempts, max_attempts, not_before,
    lease_until, worker_id, error, created_at, started_at, finished_at)
g_node(graph_version, id, kind, name, qualified_name, file, start_line, end_line, lang, attrs JSONB, fan_in, fan_out, PRIMARY KEY(graph_version, id))
g_edge(graph_version, source, target, relation, confidence, attrs JSONB)
g_community(graph_version, id, label, node_ids JSONB)
detection(run_id, repo_id, scores JSONB, proposal JSONB, unknown_stack JSONB)
fact(run_id, repo_id, kind, key, attrs JSONB, node_id, evidence JSONB, pack, confidence, PRIMARY KEY(run_id, repo_id, kind, key))
link(run_id, kind [contract|fe_be|flow], from_fact, to_fact, match, path JSONB)
component(run_id, repo_id, key, name, kind, node_ids JSONB, stats JSONB)
summary(target_kind, target_key, content_hash, model, prompt_version, pack_hash, language, text, sources JSONB, created_at,
        PRIMARY KEY(target_kind, target_key, content_hash, model, prompt_version, pack_hash, language))
wiki_page(run_id, page_key, number, title, parent_key, doc_type, status, issues JSONB, markdown, front_matter JSONB,
          source_hash, citations JSONB, generated_at, PRIMARY KEY(run_id, page_key))
publication(workspace, scope_key, run_id, published_at, stale, error, PRIMARY KEY(workspace, scope_key))
src_file(run_id, repo_id, path, lines INT, sha256, encoding, PRIMARY KEY(run_id, repo_id, path))   -- redacted copy index (FR-IN-01)
eval_result(run_id, page_key NULL, repo_id, layer, metrics JSONB, details JSONB)
review_item(id PK, workspace, page_key, anchor, text, author, status, created_at)
golden_fact(id PK, repo_id, statement, proof JSONB, created_by)
redaction_rule(id PK, scope [global|workspace], workspace NULL, kind, value, label, case_sensitive, enabled, settings_version_id)
judge_calibration(id PK, model, judge_mode, created_at, precision, recall, agreement, sample_size, details JSONB)
audit(id PK, ts, actor, action, workspace, target, detail JSONB)
~~~

OpenSearch: cw_chunks (page sections, summaries; BM25 + knn_vector), cw_facts (facts; keyword/text), cw_symbols (graph nodes), cw_code (redacted code windows of 60 lines with 10 overlap, BM25 only; written at publish time for published snapshots; the module's redacted source copy, FR-IN-01).

---

## 20. Delivery plan and acceptance tests

| Phase | Scope | Exit |
|---|---|---|
| P1a | Schema, queue, cpu workers, Source/Graph adapters + importer (+ derived features), detection engine, pack loader (declarative + builtin), wave-1 language packs, core facts, linking engine, settings API | AC-01, AC-02, AC-04, AC-50..AC-55 |
| P1b | llm workers, gate, slots, summaries, profile engine + Wiki profile, planner, assembly, writer, validation, generated parts, publishing, cw_code copy, read API subset used by the mock UI (list_pages, read_page, search_wiki, read_code, find_symbol), mock UI, L0 | AC-10..AC-19, AC-22, AC-23, AC-30 |
| P1c | Wave-1 framework/platform packs (FE, BE, desktop/legacy, embedded) with fixtures; app units; UI facts + wireframes; cross-repo links; flows | AC-03, AC-05, AC-06, AC-60..AC-68 |
| P1d | Signals (S3b), business labels (S4b), System Brief (S5b), functional model (S5c), profile functional@1, exception queue API (companion SPEC-CWIKI-001-FA) | AC-70..AC-83 |
| P2 | Rest of the read contract (index, get_summary, list_facts, get_relations, get_flows, get_service_map, search_code, resolve), L1/L2 evaluation, feedback, L3 support | AC-20, AC-21, AC-24..AC-26, AC-40..AC-44 |
| Later | Wave-2 packs; SDLC profiles (V-model, Agile, Agentic) as separate specs; agent; incremental update; codemap / code tours (D-29) | – |

| ID | Test |
|---|---|
| AC-01 | A snapshot whose code does not compile produces a wiki (graph from the fixture Graph adapter) |
| AC-02 | Adapter conformance: a fixture graph in graphify-compatible JSON imports with all nodes/edges; nodes without end_line get derived ranges; a graph without annotations/external nodes reports missing features, and the derived fallback lets the java-spring-boot fixture yield the same facts as with a full graph |
| AC-03 | Detection on fixture repos proposes the expected preset for each wave-1 app class (≥ 0.8 score for the right preset, below threshold for others) |
| AC-04 | Facts are identical across two runs with the same snapshot, graph and pack versions |
| AC-05 | Two-repo fixture: Spring @GetMapping("/orders/{id}") and an Angular HttpClient.get('{env.api}/orders/{id}') produce an exact FE→BE link; a runtime-built URL is listed unresolved |
| AC-06 | Kafka producer (Node) and @KafkaListener (Java) on the same topic produce a contract link |
| AC-10a | Redaction fixture: AWS key, GitHub token, connection string password, .npmrc token, high-entropy apiKey value, and a glossary customer name are masked; id_rsa and .pfx files are excluded; counts reported per kind; changing the glossary marks the repo redaction_outdated |
| AC-10 | A secret in appsettings.json and a CCCD in a C# comment never appear in any LLM request (fake LLM), page, fact, summary or index document |
| AC-11 | Every published page has ≥ 1 valid citation; a fabricated citation is removed; an out-of-range one is removed |
| AC-12 | Service map lists every contract fact; diagram edges equal link facts (no extra edges) |
| AC-13 | Planner output naming a file/fact not provided is dropped; profile-required pages missing from the plan are inserted; a planner response that stays invalid yields the fallback plan (FR-GEN-28) and the repo still publishes |
| AC-14 | Code-generated tables and diagrams are byte-identical across two runs with the same input |
| AC-15 | Killing an llm worker mid-page: the job is re-queued by lease expiry and completes once; no summary recomputed |
| AC-16 | A failed repo keeps its current publication marked stale; other repos publish |
| AC-17 | Mock UI renders tree, page, Mermaid, wireframe and code view offline |
| AC-18 | wiki.language: vi yields Vietnamese prose with unchanged identifiers |
| AC-19 | Same fixture: depth: concise gives a flat page tree, one page per pack doc type and ≤ 12 core and component pages; depth: comprehensive gives sections with code-built index pages and one pack page per scope item |
| AC-20 | index.md lists every published page with key, number, title, purpose |
| AC-21 | Page keys stay stable across a regeneration with the same scope items |
| AC-22 | read_page with an older retained run_id returns that run's content |
| AC-23 | read_code caps lines, redacts, audits |
| AC-24 | resolve rejects fabricated code/wiki/fact citations and accepts real ones |
| AC-25 | get_flows for a fixture screen returns screen → handler → API → service → entity with evidence |
| AC-26 | Same fixture with every role's context_window set to 16K and to 64K: equal L0 coverage, 100% citation validity in both, mean faithfulness differs by ≤ 0.05; the 16K run uses section mode and file chunking and its report shows them |
| AC-30 | A test profile with two document types (one per repo, one per screen) runs without pipeline code changes |
| AC-40 | L0 coverage report lists every pack check with covered/missing items; a removed endpoint section lowers coverage accordingly |
| AC-41 | L1 on a page seeded with one false claim marks it contradicted and sets the low-confidence badge |
| AC-42 | Structural claims ("A calls B") are verified by graph lookup without a judge call |
| AC-43 | L2 probes generated from facts are answered from the wiki; accuracy is reported; with a page removed, accuracy drops for its probes |
| AC-44 | Same model as writer and judge → report shows self_judged: true; a judge verdict whose quote is not in the cited range is downgraded to unverifiable; calibration with mutated claims stores precision/recall, and an uncalibrated judge does not trigger badges |
| AC-50 | Two workers never claim the same job (1,000 jobs, 8 workers) |
| AC-51 | Over-limit repo rejected with 422; admin override within max_override admits it |
| AC-52 | A second run on the same workspace returns 409 |
| AC-53 | Token overrun beyond 120% stops LLM enqueuing; run COMPLETED_WITH_ERRORS |
| AC-54 | confidential workspace with a public writer model is rejected at admission; no request reaches it |
| AC-55 | Uploading a pack that references a builtin: extractor absent from the release is rejected; a declarative pack with fixtures validates and runs |
| AC-60..AC-68 | Per wave-1 pack fixture: expected facts extracted (companion §5 lists the fixture expectations for angular, react, node-*, java-spring-boot, go-http, csharp-winforms, csharp-netfx, cpp-mfc, c-embedded+rtos) |
| AC-70..AC-83 | System Brief and functional wiki: listed in the companion SPEC-CWIKI-001-FA §7 |

---

## 21. Risks

| Risk | Mitigation |
|---|---|
| Graph lacks line ranges or uses unexpected kinds | Adapter conformance test, derived ranges (FR-IN-11), mapping table; Q-8 |
| A 12B local model writes weak pages/JSON | Profile/plan outlines, facts by code, structured output, small pages, validation + repair, evaluation gates, per-role upgrade for internal workspaces |
| Self-judging hides errors | Code-first checks, blind quote-grounded verdicts, consensus votes, calibration with mutated claims, gating only for calibrated judges (§14.2) |
| Framework variety beyond packs | Generic language packs still produce a wiki; unknown-stack report drives new packs; overlays per company |
| Embedded macros/variants | Variant settings, variant: unknown marking, pages state the variant |
| Dynamic URLs/topics/routes | Config resolution, unresolved lists, repo guidance |
| Pattern rules miss names and other free-text PII | Redaction glossary for company terms and names (NFR-01.3); data-file minimization; classification gate keeps confidential code local |

---

## 22. Reuse map (deepwiki-open → module)

| deepwiki-open | Use |
|---|---|
| api/services/wiki/prompts.py page prompt + Mermaid rules | Adapt (FR-GEN-40) |
| api/services/wiki/prompts.py structure prompt | Replaced by profile + pack templates + JSON planner |
| api/services/wiki/structure.py XML salvage | Pattern for JSON salvage (FR-LLM-02) |
| api/services/wiki/content.py citation regexes + host link builders | Port (FR-VAL-01, FR-PUB-02) |
| api/services/wiki/tasks.py state machine, retry, error placeholder | Pattern (§12, FR-GEN-41) |
| api/services/wiki/io.py exports | Pattern (FR-PUB-06) |
| api/config/repo.json, iterate_files | Port filters (FR-IN-03) |
| api/services/codemap.py grounded snippets | Idea for evidence location (FR-IN-11) |
| api/rag/*, api/services/research.py, Next.js UI | Not used |

The code of the experiment fork (engine v2 and the functional track, built on this reuse map) is mapped file by file in Appendix B.

---

## 23. Decisions and open points

### 23.1 Decisions

| ID | Decision | By |
|---|---|---|
| D-1 | Approach B: new module, deepwiki-open as reference | User |
| D-2 | Python, FastAPI, tree-sitter queries for declarative extractors, static mock UI | Author's call |
| D-4 | Workspace of many repos; system maps and flows generated by code | Author's call (user: microservices) |
| D-5 | Embeddings for wiki sections and summaries only; code and facts indexed without vectors | Author's call |
| D-6 | Agent deferred; read contract only | User |
| D-7 | Mock UI read-only static viewer | Author's call |
| D-8 | Wiki first; SDLC profiles (V-model, Agile, Agentic) later on the same engine | User (SDLC wanted), author's call (order) |
| D-9 | Stacks: Angular, React, Node.js, Java, Go, C++, C#, C (desktop, legacy, embedded) | User |
| D-10 | Stores: existing PostgreSQL, OpenSearch, S3 | User |
| D-11 | Queue in PostgreSQL; RPM/TPM in LiteLLM | Author's call (user: queue + limits) |
| D-12 | Default model Gemma 4 12B 64K local; public via LiteLLM gated by classification | User (model), author's call (gate) |
| D-13 | One wiki language per workspace | User |
| D-14 | Per-repo wiki; merged wiki by setting | User |
| D-15 | PII/secret redaction and compliance controls; the module keeps only a redacted copy of published snapshots (cw_code), never raw source | User (requirement), author's call (controls) |
| D-16 | Auth delegated to the web app (service token + user headers); module audits | Author's call |
| D-17 | Source snapshots and the code graph come from existing web-app modules; graph format graphify-compatible | User |
| D-18 | Settings server-side, edited in the web app UI, versioned; no config in repos | User |
| D-19 | Skill packs per language/framework/platform + presets per app type; declarative packs uploadable, code extractors only by release | User (packs, presets), author's call (upload rule) |
| D-20 | Static UI extraction for web and desktop; no e2e in v1 | User (web + frameworks), author's call (no e2e) |
| D-21 | Four-layer evaluation with gates | User (evaluation wanted), author's call (layers) |
| D-22 | Settings/run/library screens are built by the web app team; this module delivers the settings API, JSON Schema of properties (§16.2) and the read-only wiki mock UI | User |
| D-23 | Credentials in source code are redacted by a data-driven built-in rule set plus a managed redaction glossary (global + workspace) | User |
| D-24 | No NLP PII service (Presidio not used) | User |
| D-25 | The Source module does not redact; this module always redacts | User |
| D-26 | Sub-frameworks are chosen in settings per app unit (preset + extra packs), proposed by detection | User (setting), author's call (mechanism) |
| D-27 | Judge strategy is model-agnostic: code-first checks, blind quote-grounded verdicts, consensus, calibration, gating only when calibrated | User (solution, no model named), author's call (design) |
| D-28 | Open points Q-3, Q-8, Q-12 run on the defaults in §23.2 until the user overrides them | User |
| D-29 | Codemap / code tours (pre-built from flow facts or question-driven as in deepwiki-open) are not in v1; deferred to a later spec with the agent phase | User |
| D-30 | wiki.depth changes the structure as well as the page count: concise flat, comprehensive in sections (FR-GEN-29) | User |
| D-31 | Planning is code first (frame, ranking, selection by code; the LLM names, ranks, merges and proposes ≤ 5 topics) with a code fallback; context blocks have fixed caps (FR-GEN-34) | Author's call |
| D-32 | Minimum one chat model (≥ 16K context) + one embedding model; a second chat model is recommended for judge consensus; throughput is set only by parallel_requests, model serving is out of scope; admins may raise the token limit up to 150M in / 25M out (FR-LLM-08..10, FR-JOB-12) | User (parallel requests, no infra), author's call (rest) |
| D-33 | Small context windows: stateless bounded calls, split rules, section mode, completeness and grounding owned by code (§9.8) | User (quality must hold), author's call (design) |
| D-34 | System Brief before planning: built by code from facts, named by LLM consensus, verified by code, with self-resolved open questions; no person is required and none blocks a run (FA §3) | User (minimize human work), author's call (design) |
| D-35 | Functional wiki as a separate profile functional@1 for PM, PO, BA and testers (UI → use case → behavior), delivered in P1d; behavior comes from the functional model, the LLM only phrases it (FA §4–§5) | User |
| D-36 | The algorithms of D-34 and D-35 are tried first on the local deepwiki-open clone (GA Appendix A and FA Appendix A) before the module implements them | User |

### 23.2 Open points

| ID | Question | Accepted default (D-28) |
|---|---|---|
| Q-3 | Pilot repos per app class for fixtures and golden facts | One per wave-1 preset, named before P1c |
| Q-8 | Wire contracts of the Source and Graph modules (protocol, graph JSON schema, edge confidence values, line fields) — **deferred by the user** | REST + graphify-like JSON per §5; adapters isolate the change |
| Q-12 | Retention periods required by compliance | §16.5 defaults (3 runs, audit 365 days) |

---

## 24. Left to the builder

- Internal layout, class names, async details, prompt wording within the rules.
- Tree-sitter queries of built-in packs, graph-query DSL syntax (declarative, documented in the companion), template engine choice (sandboxed).
- Wireframe rendering technique; Mermaid validation mechanism.
- OpenSearch mappings/analyzers, RRF constant, kNN parameters.
- Deployment manifests, worker counts, KMS procedures.
- Fixture repos per pack with expected facts.

---

## Appendix A. deepwiki-open specification (reference, commit 327da97)

### A.1 Stack and layout

- Backend: Python, FastAPI (api/main.py, port PORT default 8001), adalflow for embeddings/RAG, FAISS retriever, provider clients in api/clients/ (OpenAI, OpenRouter, Ollama, Google, Bedrock, Azure, DashScope, LiteLLM, Anthropic).
- Frontend: Next.js (src/), pages / (repo input, processed projects), /[owner]/[repo] (wiki viewer + Ask), /[owner]/[repo]/slides, /[owner]/[repo]/workshop; Next API routes proxy to the backend.

### A.2 Generation flow (server-side task)

1. POST /wiki/tasks with WikiTaskRequest (repo URL or local path, type github/gitlab/bitbucket/local, token, provider, model, language, comprehensive, include/exclude filters) → registry de-duplicates by repo key; pool size DEEPWIKI_MAX_CONCURRENT_WIKI_TASKS (default CPU/2) [ref: api/services/wiki/tasks.py].
2. **INDEXING** (only if no index): clone (api/repository.py, GitHub/GitLab/Bitbucket with token), read files (read_all_documents, UTF-8 then GBK), skip files > 10 × 8,192 tokens, split by words 350/100, embed (batch per embedder), save databases/<repo>.pkl [ref: api/rag/pipeline.py].
3. **DETERMINING_STRUCTURE**: file tree + README → structure prompt (XML, concise 4–6 pages / comprehensive 8–12 pages with sections) → parse_wiki_structure (ElementTree, regex salvage, entity decoding) [ref: api/services/wiki/structure.py].
4. **GENERATING**: per page, page prompt with file links → research_chat (RAG top-k 20 by prompt similarity + system prompt) → strip fences → post_process_wiki_content (rebuild <details>, resolve [path:a-b]() citations into host links with branch and line anchors) [ref: api/services/wiki/tasks.py:369, content.py]. Page concurrency DEEPWIKI_WIKI_PAGE_CONCURRENCY (1), retries DEEPWIKI_WIKI_PAGE_RETRIES (2), error placeholder on failure.
5. **Save**: wikicache/deepwiki_cache_<type>_<owner>_<repo>_<lang>.json with wiki_structure, generated_pages, repo info (token removed), provider, model [ref: api/services/wiki/io.py].
6. Task status PENDING → INDEXING → DETERMINING_STRUCTURE → GENERATING → COMPLETED | FAILED; finished tasks linger DEEPWIKI_WIKI_TASK_TTL_SECONDS (300).

### A.3 Data structures

WikiPage{id, title, content, filePaths[], importance, relatedPages[]}, WikiSection{id, title, pages[], subsections[]}, WikiStructureModel{id, title, description, pages[], sections[], rootSections[]}, WikiCacheData{wiki_structure, generated_pages{}, repo_url, repo, provider, model} [ref: api/schemas/wiki.py]. CodeMap{title, summary, sections[{id, title, guide, diagram, steps[{id, label, code, citation{file_path, start_line, end_line, snippet}}]}]} [ref: api/schemas/codemap.py].

### A.4 HTTP endpoints

| Router | Endpoints |
|---|---|
| system | GET /health, GET /lang/config, GET /models/config |
| auth (/auth) | GET /auth/status, POST /auth/validate |
| repo (/repo) | POST /repo/prepare (SSE indexing progress), GET /repo/index/status |
| wiki | POST /wiki/tasks, GET /wiki/tasks, GET /wiki/tasks/{id}, GET /wiki/tasks/{id}/stream, GET/DELETE /api/wiki_cache, GET /api/processed_projects, POST /export/wiki (markdown/json), GET /local_repo/structure |
| chat | WS /ws/chat, POST /chat/completions/stream |
| codemap | WS /ws/codemap, POST /codemap/stream (NDJSON phases: analyzing → initial_codemap → diagrams), GET /codemap/file |

### A.5 Q&A

research_chat: count tokens of the last message (> 7,500 → no retrieval), RAG retrieve top 20 chunks grouped by file with line ranges, choose system prompt (simple chat or Deep Research first/intermediate/final iteration, max 5 iterations driven by the client), build prompt with history and context, stream; on token-limit error retry without context [ref: api/services/research.py, api/prompts.py].

### A.6 Configuration

api/config/generator.json (default provider, per-provider default model, model params), embedder*.json (embedder client, batch size, model kwargs, retriever top_k, text splitter), repo.json (filters, code/doc extensions, max repo size), lang.json (10 languages, default en). Environment: provider keys (OPENAI_API_KEY, GOOGLE_API_KEY, OPENROUTER_API_KEY, LITELLM_API_KEY, AWS vars, OLLAMA_HOST), DEEPWIKI_EMBEDDER_TYPE, DEEPWIKI_CONFIG_DIR, DEEPWIKI_AUTH_MODE, DEEPWIKI_AUTH_CODE, DEEPWIKI_MAX_CONCURRENT_RAG (4), the wiki task variables above, PORT, LOG_*.

### A.7 Known limitations (as relevant here)

See §2. Also: single repo per wiki, branch-not-commit links, no persistence of task state across restarts, frontend-only features (slides, workshop) depend on the same RAG.

## Appendix B. Implementation reference: experiment fork (file map)

This appendix tells the builder which file of the experiment fork to take for each part of this spec, how much of it, and what is missing. It is a reference, not a requirement: the spec and its companions win on conflict. Paths are relative to the fork root.

### B.1 Pin and status

- Repository: https://github.com/RadteamBaoDA/deepwiki-open, branch `code-wiki-experiment`, commit `7c196bd`. Base: upstream deepwiki-open `327da97` (Appendix A). Changed files: `git diff --name-status 327da97 7c196bd -- api src tests`.
- **Post-round-15 reference (2026-12-13)**. Read the base plus [the 19-file source and test patch](references/2026-12-13-deepwiki-open-7c196bd.patch), SHA-256 `242746524db3fb8ac8a7593cd701102947a3e6e533f359bd6988c456b57199c4` (LF bytes). The base commit alone excludes these edits. Tables below describe the combined tree. In a clean reference checkout at that base, run `git apply --check <patch>`, then `git apply <patch>` once. Skip application in an already patched checkout. Preserve the fork's MIT copyright and permission notice for reused code.
- What it is: an experiment engine inside deepwiki-open. Engine v2 builds the developer wiki (GA A1–A10); the functional track builds the System Brief and the functional wiki (FA §1–§5). Both run as a deepwiki-open wiki task (`engine: v2`, `wiki_type: functional`) and each calls the same `understand()` implementation. These separate calls can reuse cached extractions. FR-PROF-05 requires the product to share the actual S1–S5c result.
- Base at `7c196bd` before the patch. Tests: 81 test files (79 under `tests/backend/understanding`, 1 under `tests/backend/services`, 1 under `tests/frontend`), a fake-LLM fixture helper and a Spring + Angular fixture app. Last suite result: 1324 passed.
- Audits: 15 audit rounds of live runs on a web application, with one small model for every call and an 8,000-token prompt cap (GA Appendix A, FA Appendix A).
- What it is not: no PostgreSQL, OpenSearch or S3 persistence (§19); it writes deepwiki-open's JSON file cache (`wikicache/`). One LLM provider path (deepwiki-open's `ChatStreamer`, one provider and model per task). No authentication, tenancy, settings API, job queue, skill packs, graph import or redaction.
- Language coverage: the route parsers know Spring, FastAPI, Angular and Next.js; the reachability analyses (`reach`, `catches`, `fresh`, `provenance`, `lifecycle`, `origins`) read Python only (stdlib `ast`). Other languages get the LLM-extracted facts and the neutral fallbacks.
- `ponytail:` comments in 21 modules name a known ceiling of a simplification (for example "indentation only", "Python only"). The builder SHOULD read them before taking a module.

### B.2 Pipeline map

| Spec stage | Entry function(s) | File(s) |
|---|---|---|
| S0 Admit (§12) | none | not in the fork (B.4) |
| S1 Import (§5.2) | none: the call graph is built in-process from extracted functions and parsed imports | `graph.py`, `imports.py` |
| S2 Detect (§7.2) | none: framework route parsers are hard-coded | `parsers.py` |
| S3 Facts, S3b Signals (FA §1) | `run_parsers`, `sniff_writes`, `sniff_permissions`, `sniff_enums`, `sniff_assigns`, `sniff_guards`, `resolve_message_constants`, `sniff_navigation`, `sniff_controls`; `extract_all` (LLM, quote-grounded facts); `repair_function_ranges`; `unique_fact_keys` | `parsers.py`, `extract.py`, `ranges.py`, `understand.py` |
| S4 Link (single repo) | `resolve_calls`, `link_http`, `complete_provider_paths`, `bind_templates`, `compute_type_uses`, `resolve_test_targets`, `fan_in`, `find_entries`, `build_components` | `graph.py` |
| S4b Labels (FA §2) | `compute_labels` | `labels.py` |
| S5 Summaries: A1 file summaries | `extract_all` (the file summary comes with the extraction call) | `extract.py` |
| S5: A2 roll-up | `summarize_components`, `summarize_repo` | `rollup.py` |
| S5b System Brief (FA §3) | `build_skeleton`; `build_brief` (naming, verification, unknowns, self-resolution, digest) | `brief.py`, `brief_naming.py` |
| Stage-1 orchestration | `understand` | `understand.py` |
| S6 Plan: A3 frame, A4 rank and budget | `build_frame`, `rank_components`, `budget` | `frame.py` |
| S6: A5 planner | `plan_wiki` (`pass_a`, `pass_b`, `post`, `fallback`) | `planner.py` |
| S7 Assemble: A6 | `assemble`, `render` | `context.py` |
| S8 Write: A7 | `write_page`, `write_section`, `finish_answer` | `writer.py` |
| A8 generated parts | `prepare_tables`, `render_parts`, `insert` | `writer.py`, `generated.py` |
| S9 Validate, A9 | `validate_page` runs checks 1–40 and at most one repair round, then optional check 41 | `validate.py`, `page_checks.py`, `verify.py` |
| Developer wiki engine | `generate_v2` | `engine_v2.py` |
| S5c Functional model (FA §4.1–§4.6) | `merge_rules`, `build_use_cases`, `build_state_machines`, `label_transitions`, `build_matrix`, `build_scenarios`, `mark_coverage`, `phrase_rules`, `phrase_use_case` | `fn_rules.py`, `fn_usecases.py`, `fn_matrix.py`, `fn_phrase.py` (+ analyses in B.3.3) |
| FA §4.7 diagrams, §4.2 mock screens | `use_case_flow`, `feature_map`, `screen_navigation`, `data_model`, `system_overview`, `render_state_diagram`; `render_mock`, `mock_table` | `fn_diagrams.py`, `fn_rules.py`, `fn_mock.py` |
| FA §5 profile functional@1 | `PageBuilder.shells`, `fix_leaks`, `check_citations`, `render_citations` | `fn_pages.py` |
| Functional engine | `generate_functional` | `engine_functional.py` |
| S9b, S11 Evaluate (§14) | none | not in the fork (B.4) |
| S10 Publish: A10 | `run_understanding_task` → `save_wiki_cache` (file cache); `merge_functional` (one tree, FA-PRF-10); citation links by upstream `post_process_wiki_content` | `run.py`, `api/services/wiki/io.py` |
| Task entry | `generate_repo_wiki` routes `engine: v2` and `wiki_type: functional` to `run_understanding_task` | `api/services/wiki/tasks.py` |

### B.3 File table

`Take`: **as is** = take the logic unchanged, rewire imports only; **adapt** = take the logic, change the named part; **skip** = do not take. Every module of `api/services/wiki/understanding/` (package below, written `und/`) appears once. "fw" in the Tests column = `tests/backend/understanding/test_und_fixwave_<name>.py`; other test names drop the `tests/backend/understanding/test_und_` prefix.

The common adaptation for every `und/` module: the `Understanding` and `Snapshot` records live in memory and in the file cache; the module MUST read and write the §19 tables instead (facts, components, summaries, wiki pages) through the builder's storage layer. This is not repeated per row.

#### B.3.1 Shared core

| File | Role | Spec sections / ids | Take | Tests |
|---|---|---|---|---|
| `und/__init__.py` | empty package marker | – | skip (empty) | – |
| `und/model.py` | Pydantic records of all stages: `Fact`, `Function`, `Edge`, `Component`, `Entry`, `Label`, `FileSummary`, `RepoSummary`, `Brief` and its items, `Understanding` | FR-FACT-01; GA §1 records; FA §3.1 Brief record | adapt: `Understanding` is one in-memory object; split it into the §19 rows (fact, component, summary, brief) and add `run_id`, `repo_id`, `pack`, `confidence` | used by almost every test |
| `und/llm.py` | the single LLM seam: step → role map, `Settings` (budgets from `context_window`, minimum 16K, prompt cap), `Meter`, `Run.call`/`call_json` (retries, schema repair, JSON salvage), `GeneratorLLM` | FR-LLM-02; FR-LLM-03 (budgets from `context_window`); FR-LLM-08 (16K minimum); FR-GEN-70 (stateless calls); §16.4 "Llm object"; GA notation `call(role, …)`, B(role), out(role) | adapt: replace `GeneratorLLM` (deepwiki-open `ChatStreamer`, one provider) with the LiteLLM client and model per role of §16.5; replace `Settings.from_env` (`DEEPWIKI_UND_*`) with the settings model; add the judge and embed roles | `llm` |
| `und/files.py` | repo reader with deepwiki-open's filters, file kinds, test paths, component id (`component_of`) and display directory (`component_dir`), scope hints for partial runs | FR-IN-03; FR-FACT-20 (components); GA §9 component display path; GA check 27 (scope hint, D-41) | adapt: read through the Source adapter (§5.1) and the redacted copy (FR-IN-01), not the local clone; keep `component_of` unchanged (the functional wiki depends on it) | `files` |
| `und/textutil.py` | words, names, stems, Jaccard, BM25, condition words, `ai_unsupported` | helpers; FA-RUL-29 (unsupported AI claim) | as is | `textutil` |
| `und/imports.py` | import tables and module resolution, regex based | FA-SIG-05 (calls through imports); GA checks 2, 17 (import backing) | adapt: the Graph adapter (§5.2) gives import edges; keep this as the fallback for a graph without them (FR-IN-11) | fw `k` |
| `und/parsers.py` | code parsers: i18n catalogues, test names, Spring/FastAPI/Angular/Next routes, doc headings; sniffers for writes, permissions, enums, state assignments, guards, message constants, navigation, form controls | §6.2–§6.4; FA §1 FA-SIG-03, -04, -07, -08, -09, -10, -11, -12, -13; FA-LBL-06 | adapt: move each parser into the skill pack that owns its framework (§7, companion SP); the fork hard-codes them | `parsers`, fw `g`, `k`, `m`, `n`, `o`, `s`, `t`, `x2`, `x4` |
| `und/extract.py` | one LLM call per file (or chunk): quote-grounded facts, functions, file summary; chunking; truncated-answer salvage; extraction cache keyed by prompt version, model, path, sha256 | A1 (FR-GEN-10..15); FR-GEN-72 (split rules, file chunking); FR-LLM-02 | adapt: the spec makes facts by code (§6, S3 has no LLM) and summaries with the summarizer (A1). Split the call: keep the summary part as A1; keep the fact part only as an optional, quote-grounded supplement for languages without a pack (author's call); move the cache to the §19 `summary` table key | `extract`, fw `a2`, `c`, `y`, `y4` |
| `und/ranges.py` | extends function ranges cut at a chunk boundary and adds the calls found in the added lines | FR-IN-11 (derived ranges) | adapt: needed only when ranges come from chunked LLM extraction; with graph ranges it becomes the fallback | fw `o` |
| `und/graph.py` | template binding, call resolution through imports, HTTP links (FE→BE), fan-in, entries, reach, components and component edges, test targets | §6.3 FR-FACT-20; §6.5 FE→BE link within one repo; FR-FACT-12 (fan-in); FA-SIG-05, -06 | adapt: import the graph of §5.2 instead of building it; keep `link_http`, `find_entries`, `build_components`, `compute_type_uses` on top of it; cross-repo links (FR-FACT-40..42) are not here | `graph`, fw `b2`, `d`, `j`, `k`, `l`, `m`, `q1`, `w`, `x1`–`x3` |
| `und/understand.py` | stage-1 orchestrator: files → parsers → extraction → ranges → sniffers → graph → components → roll-up → labels → Brief; stats | §9.1 S3, S3b, S4, S4b, S5, S5b | adapt: becomes the job chain repo.facts → run.link → repo.summarize → repo.rollup → repo.brief (§12, FA §7 Jobs); one function call today | `understand`, `fixture`, fw `a`, `g`, `x10b`, `z1`, `z2` |
| `und/fake.py` | deterministic fake LLM | §16.4 ("tests use a fake") | skip as module code; take into the test tree (B.5) | used by about 30 test files |
| `und/labels.py` | business labels moved along the graph with per-hop weights; screen names; label lookup by key | FA §2, FA-LBL-01..08; S4b | as is | `labels`, fw `g`, `l`, `o` |
| `und/brief.py` | System Brief skeleton by code: actors, capabilities (stable ids and codes), entities, external systems, key flows, deployment units, stack, glossary candidates | FA §3.2, FA-BRF-01..07 | as is (stack and deployment units SHOULD come from the preset once packs exist) | `brief` |
| `und/brief_naming.py` | Brief naming by votes and consensus, claim verification, unknowns, self-resolution, glossary, purpose, digest | FA §3.3–§3.6, §3.8: FA-BRF-10..15, -20..24, -30..33, -50; AC-71..AC-73 | adapt: unknowns and answers MUST go to `brief_question` and the exception queue API (FA §7); stability across runs by previous-run matching (FA-BRF-40, `brief_alias`) is not here | `brief_naming`, fw `a`, `a2`, `c`, `x12` |

Both engines use `labels.py`, `brief.py` and `brief_naming.py`: the Brief digest goes into every planner and writer prompt of engine v2 (§9.1 S5b).

#### B.3.2 Developer wiki engine v2

| File | Role | Spec sections / ids | Take | Tests |
|---|---|---|---|---|
| `und/rollup.py` | reduce file summaries into component and repository summaries (merge by code, pack, reduce) | A2; §9.2 FR-GEN-10..15 | as is | `rollup`, fw `c`, `q2`, `z1`, `z3` |
| `und/frame.py` | frame of page slots (core pages, one page per ranked component, grouped "other" pages), component ranking, page budget by depth | A3, A4; §9.3 FR-GEN-20..24; AC-19 | adapt: core page lists are hard-coded per depth (`CORE`); they MUST come from the profile engine (§8, FR-PROF); the Glossary slot is dropped from the frame (FR-GEN-55 missing, B.4) | `frame`, fw `a`, `a2`, `c`, `r`, `y`, `y2`–`y5`, `y12`, `y13` |
| `und/planner.py` | planner pass A (structure) and pass B (file selection) as LLM calls; post-processing; code fallback; page cap | A5 (GA §6.1–§6.3); FR-GEN-25..29; AC-13 | adapt: the page cap uses `Settings.max_pages` = 80, the spec default is 120 (§16.5); profile-required pages come from `frame.py`, not from a profile | `planner`, fw `c`, `y`, `y13` |
| `und/context.py` | deterministic context of one page: seven blocks with token caps, roll-over to block 4 (symbol bodies), body trimming, allowed citation labels | A6; §9.4 FR-GEN-30..35; FR-GEN-75 | as is | `context`, fw `c`, `r`, `y`, `y2`–`y5`, `y7`–`y10`, `y12` |
| `und/writer.py` | A7 page and section prompts, `prepare_tables`, marker placement, one continuation, `finish_answer` | GA §8 rules 1–4, AC-202 | adapt to the product model budget. Sentence limits are prompt instructions. Only a complete citation missing its last parenthesis can be closed automatically | `writer`, `code_first`, `verify` |
| `und/generated.py` | A8 `component_diagram`, `function_table`, `guard_table`, repo and scoped `endpoint_table`, `insert` | FR-GEN-50 (HTTP), FR-GEN-51, AC-14, AC-202 | adapt to pack facts, class symbols and snapshot links. Guard IDs attach to the direct handler only | `generated`, `code_first` |
| `und/engine_v2.py` | developer wiki engine: understand → frame → plan → per page (context, write, generated parts, validate, post-process); code-built index pages; v1 error placeholder on a failed page; run report (`removed_units`, `rewritten_units`, `pre_check_pages`, `truncated_tails`, meter, stats) | §9.1 S6–S9; FR-GEN-41; GA check 21; §12 (one page never stops the wiki) | adapt: one `asyncio.gather` today; it MUST become per-page jobs on the queue (§12) and write pages to `wiki_page` (FR-PUB-01) instead of returning them | `engine_v2`, fw `a`, `y2`–`y5`, `y10`, `z3` |

#### B.3.3 Functional wiki

| File | Role | Spec sections / ids | Take | Tests |
|---|---|---|---|---|
| `und/fn_usecases.py` | use cases from entries: candidates, ids, steps from a fixed grammar, exceptions, postconditions, screen graph and navigation paths, client-call variants | FA §4.1: FA-UC-01..05, -09..18, -27..32; AC-74, AC-81, AC-87..AC-90, AC-99, AC-116..AC-120 | as is | `fn_usecases`, many fw (`b2`…`x8`) |
| `und/actors.py` | actor of a use case from the handler chain (access guard, browser check, no screen, UI only) | FA-UC-20, FA-UC-23, FA-UC-39 (neutral actor); AC-97, AC-105 | as is | fw `q1`, `s`, `x12` |
| `und/branches.py` | condition of the branch a guard sits in, read by indentation; values sent at call sites | FA-UC-19 (branch qualifier); AC-96 | as is (Python and formatted TS/JS only, see its `ponytail:` note) | fw `o`, `p` |
| `und/guards.py` | direction of a guard (reject / hold / neutral) from its source lines | FA-RUL-11, FA-UC-26; AC-98 | as is | fw `p`, `x11` |
| `und/reach.py` | which guards, steps and effects a use case can reach, from the arguments on its walk; size and uniqueness bounds (`Shape`); dead facts | FA-UC-22, FA-UC-34, FA-UC-37; AC-101..AC-104, AC-121 | as is (Python only) | fw `q1`, `w`, `x1`–`x3`, `x6`–`x9` |
| `und/fresh.py` | fresh identity: an id generated in this call never equals a stored value (methods attached to `Reach`) | FA-UC-33; AC-125 | as is | fw `x3` (through `Reach`) |
| `und/provenance.py` | size bound of a stored value from all its write sites; repository classes a route builds (methods attached to `Reach`) | FA-SIG-16, FA-UC-37; FA-SIG-15 **(unverified)** | as is | fw `x3` (through `Reach`) |
| `und/catches.py` | what a rejection becomes between its guard and the entry: swallowed, or remapped to an HTTP status and message | FA-UC-15, FA-UC-25, FA-UC-30, FA-UC-35; AC-89, AC-108, AC-128 | as is (Python only) | fw `x3` |
| `und/ui_errors.py` | text a person sees for a rejection, found in client code and resolved through the catalogue; enable conditions of controls | FA-UC-24, FA-UC-36; FA-SCR-07, FA-SIG-14; AC-106, AC-107, AC-123, AC-126 | as is | fw `q1`, `s`, `x1`, `x2`, `x4`, `x5`, `x7` |
| `und/origins.py` | from-states of a state assignment by dominance in the same function; guard operands and missing parts | FA-SIG-02, FA-STM-09; FA-RUL-17, FA-RUL-28 **(unverified)** | as is | fw `x2`, `x6`–`x9` |
| `und/lifecycle.py` | states and order of a lifecycle field from the code that uses it | FA-STM-08; AC-93, AC-131 | as is (Python only) | fw `x5` |
| `und/fn_rules.py` | business rule merge, rule classes and capabilities; entity state machines, state-dependent rules, state diagram | FA §4.3: FA-RUL-01..03, -05..07, -10, -15, -16, -25; FA §4.4: FA-STM-01..07, -10; FA-DGM-07; AC-76, AC-77, AC-122, AC-127, AC-151, AC-172 | as is | `fn_rules`, many fw |
| `und/fn_calc.py` | what a calculation rule computes, read from the fact's own lines (character scanner) | FA-RUL-13; AC-115 | as is | fw `q2` |
| `und/fn_phrase.py` | phrasing of use cases and rules: templates (en, vi), step lock, slot check, statement repair and fallbacks | FA-UC-06..08, -11, -38, -39; FA-RUL-04, -08, -09, -12, -17..24, -26..28; AC-75, AC-91, AC-109, AC-130, AC-152, AC-153, AC-167..AC-171, AC-178..AC-180, AC-193, AC-194 | as is (other languages fall back to en templates; FR-SET wiki.language MAY need more template sets) | `fn_phrase`, many fw |
| `und/fn_matrix.py` | permission matrix; test scenarios per use case; coverage by existing tests | FA §4.5 FA-PRM-01, -02; FA §4.6 FA-TST-01..05, AC-78, AC-79, AC-114, AC-208 | as is | `fn_matrix`, fw `f`, `m`, `t`, `x1`, `x4` |
| `und/fn_mock.py` | low-fidelity mock screen as one line of escaped inline-style HTML, and its element table | FA §4.2 FA-SCR-02..06; FA-PRF-14; AC-110, AC-111 | as is | fw `t`, `w`, `x2`, `x4`, `x5`, `x7` |
| `und/fn_diagrams.py` | Mermaid diagrams by code: use case flow, feature map, screen navigation, data model, system overview | FA §4.7 FA-DGM-01..06, -08; AC-112 | as is | fw `t`, `w`, `x4`, `x6` |
| `und/fn_pages.py` | functional page builders (`PageBuilder`, `Shell`), evidence rule for LLM-written parts, code-leak check and repair, citation check and display | FA §5: FA-PRF-02, -04..09, -11..16; AC-80, AC-94, AC-113, AC-133 | adapt: page outlines are hard-coded; they MUST come from the profile functional@1 definition (§8, FR-PROF-01..05) | `fn_pages`, many fw |
| `und/engine_functional.py` | functional engine: understand → rules → use cases → lifecycles → matrix → scenarios → phrasing → pages → leak check → citations; page cap with folding of small use cases | FA §5, FA-PRF-03; FA §7 job repo.functional | adapt: one function today; MUST become the repo.functional job and per-page jobs (§12, FA §7 Jobs) | `engine_functional` |

#### B.3.4 Validation and checks

| File | Role | Spec sections / ids | Take | Tests |
|---|---|---|---|---|
| `und/validate.py` | A9 for one page: citation parsing (all forms), valid and grounded counts, removal, internal links, Mermaid light check, required sections, `[F:]` markers, the clean step (runs the checks of `page_checks.py` in order), one repair round per section, removal log | A9; §10 FR-VAL-01..07; FR-GEN-78; AC-11 | adapt: Mermaid is checked by light rules only (`mermaid_ok`); FR-VAL-04 asks for the Mermaid parser when available; keep generated ranges separate from the model evidence set (AC-205) | `validate`, fw `a`, `a2`, `c`, `r`, `t`, `y2`–`y4`, `y8`–`y13` |
| `und/verify.py` | Bounded JSON verdicts and quote validation | AC-203, AC-206 | use redacted snapshot excerpts, the permitted model and run budget. Never reuse these verdicts as calibrated L1 scores | `verify` |
| `und/page_checks.py` | GA checks that need the Understanding or the snapshot, by code, each returning the cleaned text and a count | GA §10 checks 1–20, 22–26, 28–40 (map below); D-41 (`whole_repo` flag) | as is | fw `r`, `x12`, `y`, `y2`–`y14`, `z3`–`z5` |
| `und/evaluate.py` | experiment runner: runs v1, v2 and functional on the fixture and on the clone, measures the experiment metrics G1–G4 and H1–H3, writes `report.json`, `report.md` and cache dumps | GA and FA Appendix A (experiment only) | skip: experiment-only; §14 evaluation (L0–L3, judge) is a different design (B.5) | `evaluate` |

Check → function map for `page_checks.py` (GA §10; the order of calls is in `validate.py`, function `_clean_page`):

| GA check | Function(s) |
|---|---|
| 1, 4, 5, 29 identifiers, names, fact-key rewrite, expression spans | `check_identifiers` (with `real_name`; rewrites go to `rewritten_units`) |
| 2 diagram edges | `check_diagrams` (with `import_pairs`, `resolved_calls`) |
| 3, 6 meta-text | `strip_meta` |
| 7 duplicates | `drop_duplicate_sentences` |
| 8, 9 tidy pass, orphan Sources lines | `tidy_after_removal` |
| 10, 32, 35 dangling text | the sentence-removal helper with `_PRONOUN_LED` **(unverified: exact function)** |
| 11 raise claims | `check_raise_claims` |
| 12 call pairs, verb checks | `check_call_pairs`, `check_verb_families` |
| 13 exclusivity | `check_exclusive` |
| 14 zero callers | `check_way_claims`, `check_unused_paths`, `has_callers` |
| 15 "not stored" | `check_stored_claims` |
| 16 endpoint counts | `check_endpoint_counts` |
| 17, 28 attribution, symbol lists, ambiguous caller | `check_caller_claims`, `check_listed_symbols` |
| 18, 24, 31, 38 guard exit and silent claims | `check_guard_exits` |
| 19, 40 Sources lines, realign | `strip_sources_prose`, `merge_sources`, `realign_sources` |
| 20, 34, 36 internal labels | `strip_raw_labels`, `strip_internal_labels` |
| 21 removal log | `validate.py` (log) and `engine_v2.py` (`removed_units_report`, `pre_check_report`) |
| 22 triggers | `check_triggers` |
| 23 wrong-file citation | `repoint_citations` |
| 25 count against a generated table | `check_table_counts` |
| 26 export list | `check_export_claims` |
| 27 scope hint (prompt only) | `files.scope_hints`, used by the context and writer prompts |
| 30 file attribution | `check_file_attribution` |
| 33 blank-line runs | `collapse_blank_runs` |
| 37 generalisation | `check_generalisations` |
| 39 soft delete | `check_soft_delete` |
| 41 verify pass | `validate._verify_page` and `verify.verify_batch` (AC-203, AC-206). The experiment implements the removal branch only |

#### B.3.5 Integration with deepwiki-open

| File | Role | Spec sections / ids | Take | Tests |
|---|---|---|---|---|
| `und/run.py` | task runner: clone or open the repo, status UNDERSTANDING → DETERMINING_STRUCTURE → GENERATING, run engine v2 or the functional engine, save the file cache (functional part merged into the default cache) | A10 order of work; FR-PUB-01, -04, -05 (file-cache stand-in); FA-PRF-10 | skip: replace by the job chain (§12) and publish to the §19 store (FR-PUB-01..05); keep the stage order as the reference | `run` |
| `api/services/wiki/tasks.py` | `generate_repo_wiki` routes `engine: v2` or `wiki_type: functional` to `run_understanding_task`; cache-hit test per variant | §12 (stand-in) | skip: deepwiki-open task registry; the module uses its own queue (§12) | `run`, `tests/backend/services/test_wiki_variant_cache.py` |
| `api/services/wiki/io.py` | cache variant (`deepwiki_v2cache_` prefix for v2), `merge_functional` / `strip_functional` (functional wiki as one extra section tree of the default wiki), `has_functional` | FA-PRF-10 (one wiki tree); AC-95; FR-PUB-06 pattern | adapt: keep the merge and strip logic of the tree for FA-PRF-10 and AC-95; the storage MUST be `wiki_page` and `publication` (§19) | `tests/backend/services/test_wiki_variant_cache.py` |
| `api/routers/wiki.py` | `wiki_type` and `engine` query parameters on GET and DELETE `/api/wiki_cache`; DELETE with `wiki_type=functional` removes only the functional part | none in §16.3 (B.4) | skip: deepwiki-open endpoints; the module exposes §16.3 | `tests/backend/services/test_wiki_variant_cache.py` |
| `api/schemas/repo.py` | `WikiTaskRequest.engine` (v1, v2), `wiki_type` (comprehensive, concise, functional), `depth`; `TaskStatus.UNDERSTANDING` | §16.1 depth, wiki.profiles (stand-in) | skip: replaced by the run request of §16.3 and the settings model | `run`, services test |
| `api/schemas/wiki.py` | `WikiCacheData` gains `engine`, `wiki_type`, `brief`, `functional_model`, `run_report` | §19 `brief`, `wiki_page`, `eval_result` (stand-in) | skip: shows what a run stores; the §19 tables replace it | services test |

#### B.3.6 Frontend

| File | Role | Spec sections / ids | Take | Tests |
|---|---|---|---|---|
| `src/utils/wikiTask.ts` | `wiki_type` and `engine` in the submit request; `wikiVariantFromParams` reads them from the URL; status `understanding` | none (deepwiki-open UI) | skip: the web app team builds the screens (D-22); §17 mock UI is separate | `tests/frontend/wikiVariant.test.mjs` |
| `src/app/[owner]/[repo]/page.tsx` | passes the variant to the cache and task calls; separate local cache key for v2; "Understanding repository..." status text | none (deepwiki-open UI) | skip: as above | – |

#### B.3.7 Tests

| File(s) | Role | Take |
|---|---|---|
| `tests/backend/understanding/test_und_<module>.py` (27 files) | unit tests per module, named after the module | adapt: keep as regression tests; replace the file cache and in-memory records with the builder's storage fakes |
| `tests/backend/understanding/test_und_fixwave_<wave>.py` (52 files) | regression tests of the fix waves; each holds the cases that one audit wave found | adapt: keep the cases; rename or regroup them by behaviour (the wave names mean nothing outside the experiment) |
| `tests/backend/understanding/fixture_llm.py` | fake LLM with canned per-file extraction for the fixture app; stage-1 helpers | adapt: test support, with `und/fake.py` |
| `tests/fixtures/order_app/`, `order_app.extraction.json`, `order_app.golden.json` | Spring + Angular order app with golden facts and canned extraction | adapt: a seed for the pack fixtures (AC-60..AC-68) and the functional tests (AC-70..AC-83) |
| `tests/backend/services/test_wiki_variant_cache.py` | cache variants, functional merge and strip, task cache hits | adapt only the merge and strip cases (FA-PRF-10, AC-95); the rest tests deepwiki-open plumbing |
| `tests/frontend/wikiVariant.test.mjs` | URL variant parsing | skip (deepwiki-open UI) |

### B.4 Remaining product work

D-42 still needs class-only symbols from product packs, translated count checks and measured live results. When a continuation still ends mid-unit, `finish_answer` records the cut and removes the unfinished tail. Q-GA-7 remains open for lost prose. A replacement sentence from check 41 needs independent evidence validation before the product may accept it (GA §10).

Generation parts of §9 with no code in the fork:

- Catalog tables other than HTTP endpoints: screens, jobs, topics, entities, config keys (FR-GEN-50).
- Service map (FR-GEN-52, AC-12), developer flow diagram (FR-GEN-53), developer ER diagram (FR-GEN-54). The functional track has its own sequence and ER diagrams (`fn_diagrams.py`); they are not the §9.6 parts.
- Glossary page (FR-GEN-55): `frame.py` drops the glossary slot; the Brief glossary feeds only context block 7.
- Wireframes (FR-GEN-56, FR-FACT-31): `fn_mock.py` is the functional mock screen, not the developer wireframe.
- Merged workspace wiki (FR-GEN-60), incremental update data (§9.9).

Platform and pipeline:

- §19 data model and its storage: PostgreSQL schema `codewiki`, OpenSearch indices `cw_chunks`, `cw_facts`, `cw_symbols`, `cw_code`, S3 exports. The fork writes JSON files under `wikicache/` (pages, Brief, functional model, run report) and an extraction cache under `wikicache/understanding/`.
- FA §7 data: `brief`, `brief_alias`, `brief_question`; Brief stability across runs (FA-BRF-40, -41).
- S0 admission, limits, estimate, job queue, workers, leases, cancel, rollback (§12, FR-JOB). The fork runs one in-process task per repo with an `asyncio` semaphore (`parallel_requests`).
- S1 graph import and the Graph adapter (§5.2, FR-IN-10..14); the Source adapter and the redacted source copy (§5.1, FR-IN-01, -02); triggers (§5.3).
- S2 detection, skill packs, presets, app units, overlays (§7, FR-PACK, companion SP). Route parsers are hard-coded in `parsers.py`.
- Build units (FR-FACT-10) and config facts (FR-FACT-13). Components in the fork are directories (`component_of`), with the first path segment as the unit, and no split by `components.max_files` or `min_files`.
- Cross-repo links and flows (FR-FACT-40..42, S4 across repos).
- Redaction of secrets and PII, the redaction glossary (NFR-01, FR-SET-04, AC-10, AC-10a).
- Profile engine with profiles as data (§8, FR-PROF-01..05); profiles are code in `frame.py` and `fn_pages.py`.
- Evaluation L0–L3, judge strategy, calibration, gates, badges (§14, FR-EVAL; FA §6 FA-EVAL-01..03). Brief metrics in the run report (FA-EVAL-04) exist in part as `brief.stats` **(unverified: not checked field by field)**.
- Publishing to the store and the search index, publication pointer, commit-pinned links, exports (FR-PUB-01..06). Citation links are built by upstream `post_process_wiki_content` as host links with branch anchors.
- Agent-readable read contract (§15, FR-READ).
- LLM catalogue, model per role, locality gate, judge and embed roles, reserved interactive slots (FR-LLM-06..10). The fork uses one provider and model per task; roles only select budgets and output limits.
- Mermaid parser validation (FR-VAL-04): light checks only.

§16 interfaces against the fork:

| §16 item | In the fork |
|---|---|
| §16.3 HTTP API | none of its routes exist. Nearest stand-ins: `POST /wiki/tasks` with `engine` and `wiki_type` (≈ POST runs), `GET /wiki/tasks/{id}` and `/stream` (≈ run status and events), `run_report` inside the cache file (≈ GET runs/{id}/report), `GET`/`DELETE /api/wiki_cache` with `wiki_type` and `engine`. No settings, schema, detection, library, estimate, cancel, rollback, feedback, events, read API, metrics or health routes of §16.3; no FA §7 Brief and exception-queue routes |
| §16.4 Python API | equivalents exist for `build_components` (`graph.build_components`), `link` (single repo: `graph.link_http`, `resolve_calls`), `summarize` (`extract.extract_all` + `rollup`), `plan` (`planner.plan_wiki`), `render_generated` (`generated.render_parts`), `assemble_context` (`context.assemble`), `write_page` (`writer.write_page`), `validate_page` / `repair_page` (`validate.validate_page`, repair inside). Missing: Source and Graph adapters, `import_graph`, `detect`, `load_pack`, `validate_pack`, `run_extractors` (`parsers.run_parsers` is a stand-in), `publish_repo`, `evaluate`, `estimate`, the queue functions, `read_*`. LLM-calling functions take a `Run` that wraps an `LLM` protocol, so a fake can be passed, as §16.4 asks |
| §16.5 deployment configuration | none of the file. Environment variables `DEEPWIKI_UND_CONTEXT_WINDOW`, `DEEPWIKI_UND_PARALLEL`, `DEEPWIKI_UND_PROMPT_MAX`, `DEEPWIKI_UND_EXTRACT_OUT`, `DEEPWIKI_UND_CACHE_DIR`, `DEEPWIKI_UND_OUT_HEADROOM` (output headroom for reasoning models, GA §11) |
| §16.5 workspace defaults and FA §7 settings | in `llm.Settings`: `file_max_tokens` 6000 (= summaries.file_max_tokens), `retries` 2 (= writer.retries), `min_chars` 800 (= validate.min_chars), `flows_max_depth` 6, `consensus_votes` 3, `max_questions` 20, `max_use_case_pages` 150, `functional_max_pages` 250, `language`; `max_pages` 80 differs from the spec default 120. Depth and profile come from the request (`wiki_type`), not from settings. `brief.review`, `merge`, `eval.*` and `components.*` are absent |

### B.5 Do not take

| File(s) | Why |
|---|---|
| `api/chat/_stream.py`, `api/clients/anthropic.py`, `api/rag/pipeline.py` | the owner's local changes to run the experiment against one provider; not module code |
| `api/config/embedder.json`, `api/config/generator.json` | the owner's local provider and model configuration; §16.5 replaces it |
| `tests/test_token_budget_embeddings.py` | tests the owner's local embedder change, not the module |
| Engine v1: `api/services/wiki/content.py`, `structure.py`, `prompts.py`, the v1 path of `tasks.py` | the upstream engine, unchanged; §22 already says what to port from it (citation regexes, Mermaid rules, error placeholder pattern). The new code imports `RepoUrlContext`, `post_process_wiki_content` and `_citation_link` from `content.py` and `language_name` from `prompts.py`: the builder ports those pieces per §22, not the files |
| `und/evaluate.py` | experiment runner for the audit metrics (G1–G4, H1–H3) on the fixture and on the clone, with a preflight call; §14 defines the module's evaluation |
| `und/fake.py`, `tests/backend/understanding/fixture_llm.py` | test doubles: keep them in the test tree only, never in the shipped module |
| `und/run.py`, `api/services/wiki/tasks.py` (v2 routing), `api/routers/wiki.py`, `api/schemas/repo.py`, `api/schemas/wiki.py`, `src/` changes | deepwiki-open plumbing for the experiment (task registry, file cache, cache variants, URL flags); the module has its own queue, store, API and the web app's screens. Exception: the tree merge and strip logic of `io.py` (B.3.5) |
| Run-report fields `pre_check_pages`, `removed_units`, `rewritten_units`, `truncated_tails` (in `engine_v2.py`) | audit aids for the experiment; GA check 21 says they are for engineers. The builder MAY keep them behind a debug setting **(author's call)** |

### B.6 Experiment tooling

| Tool | Status | Role |
|---|---|---|
| e2e driver | `experiment-tools/e2e_run.py` | posts a generation request for a repository, waits for the task, saves the pages and the run report |
| citation checker | `experiment-tools/check_citations.py` | GitHub blob links outside triple-backtick fences. Optional `--commit <sha>` reads regular Git blobs at that revision. Report per profile, with exact and ±5-line matches for any backtick token on the Markdown line. Neither measure proves semantic support |

### B.7 Transfer and verification (GA/FA v1.6)

| Phase | Reuse from the reference | Acceptance in the product |
|---|---|---|
| P1a | Fixture source and facts, graph relationships, source ranges | Resolve Q-8 against the actual Source/Graph payload. Use the product's workspace checks and redaction before extraction, caching or prompts. Preserve snapshot, graph and pack versions. Check AC-02 and AC-04. |
| P1b | `prepare_tables` → `write_page` → `insert` → `validate_page` | Use the same snapshot for facts, writers, verification and links. Verify AC-202..206 with the product model gateway and token limits. Keep generated citations out of the writer's allowed set and G2 totals. |
| P1c | Handler and guard joins, test targets | A missing pack feature is unknown. Run each supported stack's fixture and record coverage separately. Python AST results alone do not prove other languages. |
| P1d | `fn_rules.merge_rules`, `fn_phrase.rule_operands`, `fn_matrix.mark_coverage`, `fn_pages.tests_page` | Run AC-207..209 and FA-PRF-10. Reuse S1–S5c for both profiles of the same run. Regenerate each profile in turn and compare the other profile's bytes. Stage pages and indexes before switching the publication pointer. A failed write leaves the previous tree readable (FR-PUB-04). |
| P2 | Reuse the fixture and review cases as regression inputs | Evaluate the final published candidate against FR-EVAL-05 with held-out facts and a calibrated judge. Record L0 coverage, L1 claims, L2 probes and L3 review separately by profile. |

**Reference proof** (Windows, from the patched fork with its dependencies installed). Run `.venv/Scripts/python.exe -B -m pytest -p no:cacheprovider -q tests/backend/understanding tests/backend/services/test_wiki_variant_cache.py experiment-tools/test_check_citations.py` and `node --test tests/frontend/wikiVariant.test.mjs`. The 2026-12-13 run passed 1,288 Python tests (108 warnings) and 2 Node tests. This is a targeted run with scripted model replies. Its scope differs from the earlier suite in B.1.

**Live comparison still required.** For each fixed snapshot, model, language, depth, filter and budget, compare the four combinations of `--no-code-first` (absent means enabled) and `--verify-pass` (absent means disabled) in `python -m api.services.wiki.understanding.evaluate --targets fixture --engines v2 --out <distinct-directory>`. For the task runner set `DEEPWIKI_UND_CODE_FIRST=0|1` and `DEEPWIKI_UND_VERIFY_PASS=0|1` and force fresh generation in an isolated cache. Record code revision, flags, model, input snapshot, cache hits, calls, tokens, failures, false removals, coverage, C/W/V and FR-EVAL-05 results. The switches isolate the two features within this patch. To reproduce round 15 use the original revision.

**Historical citation replay.** Run `python experiment-tools/check_citations.py <wiki.json> <repo> <output.json> --commit 31d120c` against the audit checkout. Slice19 developer v2 has 796 valid ranges and 126 file-only links. Exact identifier matches are 40/64, versus 59/64 with the five-line window. Slice28 functional has 2,380 valid ranges and 248/882 versus 404/882 matches. Its merged developer v1 part contains the 27 invalid ranges. The selected commit controls local verification only. The old links still name a branch, so implement FR-PUB-02 separately.
