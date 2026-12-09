# Companion — Code Wiki Skill Packs and Presets

| Field | Value |
|---|---|
| Document ID | SPEC-CWIKI-001-SP |
| Version | 1.5, aligned with SPEC-CWIKI-001 v1.5 (2026-12-09). Vietnamese translation: `2026-12-09-code-wiki-skill-packs.vi.md`; English is normative on conflict |
| Date | 2026-12-09 |
| Audience | Implementation agents and pack authors |
| Normative for | SPEC-CWIKI-001 §6, §7, §14 (pack checks and probes) |

---

## 1. Purpose

A skill pack carries what a generic code graph does not know about one language, framework or platform: how to detect it, which facts to extract, how to group components, which pages a wiki must have, what an LLM should know when summarizing and writing, and what to check for completeness. Packs are data, versioned, and composed into presets per app type.

---

## 2. Pack format

### 2.1 Folder

```
<pack-id>/
  pack.yaml            # machine part (schema §2.2)
  SKILL.md             # LLM guidance (Agent Skills format, §2.4)
  templates/*.md       # page outlines (optional)
  queries/*.scm        # tree-sitter queries (optional)
  fixtures/            # repo/ + expected_facts.json + expected_preset.json (optional, required for built-in packs)
```

### 2.2 `pack.yaml` schema (indicative)

```yaml
id: java-spring-boot
version: 1.0.0
tier: framework                      # language | framework | platform | overlay
title: Spring Boot
requires: [java]                     # packs that must also be active
requires_graph: [annotations]        # optional graph features; derived by the module if missing (main spec FR-IN-10a)
test_globs: ["**/src/test/**"]      # test files, excluded from summaries when scope is non_test (main spec FR-GEN-13)
detect:
  min_score: 0.6
  signals:                           # weights sum is normalized to 1
    - {files_any: ["pom.xml", "build.gradle", "build.gradle.kts"], weight: 0.1}
    - {dependency_any: ["org.springframework.boot:*"], weight: 0.5}
    - {annotation_any: ["SpringBootApplication"], weight: 0.4}
fact_kinds:                          # kinds this pack may emit (namespaced)
  - contract.http.provides
  - data.entity
  - job.scheduled
  - messaging.consumer
extract:
  - id: http_endpoints
    kind: contract.http.provides
    impl: builtin:spring_mappings    # code shipped with the release
  - id: jpa_entities
    kind: data.entity
    impl: graph-query
    query: {node_kind: class, annotation_any: [Entity, Table]}
    attrs: {table: "annotation(Table).name ?? snake(name)"}
  - id: scheduled
    kind: job.scheduled
    impl: ts-query
    lang: java
    query: queries/scheduled.scm
    attrs: {cron: "@cron", method: "@method"}
components:
  - rule: group_by_annotation       # e.g. controllers/services/repositories per feature package
    annotations: [RestController, Service, Repository]
pages:
  - id: api-catalog
    doc_type: api_catalog
    scope: repo
    title: {en: "API Catalog", vi: "Danh mục API"}
    template: templates/api-catalog.md
    facts: [contract.http.provides]
    generated: [table:http_endpoints]   # code-generated parts
    table: {columns: [method, path, handler]}   # columns of the generated catalog table (main spec FR-GEN-50)
    required: true
  - id: data-model
    doc_type: data_model
    scope: repo
    facts: [data.entity]
    generated: [erd:entities]
    required_if: {fact_count: {data.entity: ">0"}}
checks:                               # L0 coverage
  - id: endpoints-documented
    fact: contract.http.provides
    rule: each_mentioned_in             # each fact key mentioned in at least one page of the listed doc types
    doc_types: [api_catalog, component]
  - id: entities-documented
    fact: data.entity
    rule: each_mentioned_in
    doc_types: [data_model]
probes:                               # L2 question templates
  - fact: contract.http.provides
    question: {en: "Which class and method handle {method} {path}?", vi: "Lớp và phương thức nào xử lý {method} {path}?"}
    answer: "{attrs.handler}"
  - fact: job.scheduled
    question: {en: "When does {attrs.method} run?"}
    answer: "{attrs.cron}"
```

Page templates with a per-scope-item granularity (e.g. one page per screen) MAY set `group_by` (`path_prefix`, `route_prefix`, `directory`, or an attribute expression); the planner groups scope items by it when a doc type exceeds its depth limit (main spec FR-GEN-23, FR-GEN-29). Outline sections in `templates/*.md` MAY declare `uses` (fact kinds and symbol roles `entry`, `api`, `data`, `config`, `ui`, `job`) in their heading's front matter list; section mode assigns context items by it (main spec FR-GEN-73).

### 2.3 Extractor kinds

| `impl` | Content | Uploadable via UI |
|---|---|---|
| `ts-query` | tree-sitter query file + capture → attribute mapping; runs over files matching `files` globs | Yes |
| `graph-query` | filter over imported graph nodes/edges and existing facts (§6) | Yes |
| `builtin:<name>` | Python function in the module release, signature `extract(ctx) -> Iterable[Fact]` | No (AR-10) |

Every emitted fact MUST have evidence (`path`, `start`, `end`); an extractor emitting a fact without evidence fails validation.

### 2.4 `SKILL.md`

```markdown
---
name: java-spring-boot
description: Spring Boot services — controllers, services, JPA, scheduling, messaging. Use when summarizing or writing wiki pages for Spring Boot code.
---
## Concepts
- @RestController + @RequestMapping define HTTP endpoints; class-level path prefixes method paths.
- …
## Where to look
- application*.yml for ports, profiles, datasource, topics …
## Summarize
- For a controller file, list endpoints with method, path, request/response types.
## Write
### api_catalog
- Group endpoints by resource; mention auth annotations (@PreAuthorize) …
### component
- …
## Pitfalls
- Paths built from constants: resolve via the facts table, do not guess.
## Glossary seeds
- DTO, Entity, Repository, Bean, Profile
```

The pipeline includes only the sections relevant to a call (e.g. `Summarize` for summaries, `Write › <doc_type>` for a page), within the token budget.

### 2.5 Composition

Order `language → framework → platform → overlay` (normative rule: main spec FR-PACK-02). Facts, checks, probes and pages are unions (same page `id` → later tier's fields override per field, outline sections merged). Guidance: later tier text is appended after earlier tiers, overlay last; a later tier may `replace: [<SKILL.md section or outline section>]` explicitly. A pack may `disable` a page or check of an earlier tier by id.

### 2.6 Upload validation

1. Schema validation of `pack.yaml`; front matter of `SKILL.md`.
2. All `ts-query` files compile for their language; all `graph-query` filters parse.
3. `builtin:` names exist in the running release.
4. Templates render in the sandboxed engine with sample data.
5. If `fixtures/` exist: run detection and extraction, compare with `expected_*.json`; mismatches block enabling.

---

## 3. Core fact kinds

| Kind | Key | Main attrs |
|---|---|---|
| `build.unit` | path | `kind`, `name`, `deps` |
| `entry.point` | node id | `kind` (main, service, web, job, isr, task) |
| `config.key` | `file:key` | `value` (redacted), `env` |
| `contract.http.provides` / `.consumes` | `METHOD /path/{}` | `handler`, `auth`, `request`, `response`, `base_url?` |
| `contract.grpc.provides` / `.consumes` | `pkg.Service/Method` | `handler` |
| `contract.soap.provides` / `.consumes` | `Service/Operation` | `binding` |
| `messaging.producer` / `.consumer` | `broker:topic` | `handler`, `payload_type` |
| `data.entity` | `table` or class | `fields[]`, `relations[]`, `store` |
| `data.query` | node id | `sql` (redacted literal), `tables[]` |
| `job.scheduled` | node id | `cron`/`interval`, `method` |
| `ui.screen` | route or form/dialog id | `title`, `kind` (route, form, window, dialog, page), `file` |
| `ui.field` | `screen#field` | `type`, `label`, `required`, `validation`, `binding` |
| `ui.action` | `screen#action` | `label`, `handler`, `calls[]` |
| `ui.navigation` | `from→to` | `trigger` |
| `ui.layout` | `screen#control` | `x, y, w, h`, `parent`, `anchor` |
| `embedded.isr` | vector name | `handler`, `priority?` |
| `embedded.task` | task name | `entry`, `priority`, `stack`, `period?` |
| `embedded.ipc` | object name | `kind` (queue, semaphore, mutex, event), `users[]` |
| `embedded.memory_region` | region | `origin`, `length`, `attrs` (from linker script) |
| `embedded.peripheral` | name | `base_address?`, `driver`, `bus` |
| `embedded.state_machine` | node id | `states[]`, `transitions[]` |
| `embedded.protocol` | `bus:message` | `id`, `fields[]` |
| `legacy.tech` | tech name | `where[]`, `note` (deprecated/unsupported) |
| `flow` | start key | `path[]` (computed by the linker) |

---

## 4. Presets

| Preset | Packs | Default extra pages |
|---|---|---|
| `fe-angular` | `ts-js`, `angular`, `fe-be-link` | Screens and Navigation, Forms and Validation, State, API Usage |
| `fe-react` | `ts-js`, `react`, `fe-be-link` | same |
| `be-node` | `ts-js`, `node-express` or `node-nestjs`, `db`, `messaging`, `microservice-deploy` | API Catalog, Middleware, Data Model, Messaging |
| `be-java-spring` | `java`, `java-spring-boot`, `db`, `messaging`, `microservice-deploy` | API Catalog, Data Model, Messaging, Jobs |
| `be-go` | `go`, `go-http`, `db`, `messaging`, `microservice-deploy` | API Catalog, Concurrency Model, Data Model |
| `be-cpp` | `cpp`, `cpp-service` (wave 2; until then `cpp` only), `messaging` | Process Model, Protocols |
| `desktop-csharp-winforms` | `csharp`, `csharp-winforms`, `db` | Screens, Forms and Validation, Key Flows |
| `desktop-cpp-mfc` | `cpp`, `cpp-mfc` | Screens (dialogs), Message Handling, Key Flows |
| `legacy-csharp-netfx` | `csharp`, `csharp-netfx`, `db` (+ `csharp-winforms` if forms found) | Screens (WebForms), Services (WCF/ASMX), Legacy Technology Notes |
| `legacy-cpp` | `cpp`, `cpp-mfc`, `cpp-legacy` (wave 2) | Legacy Technology Notes, Build System |
| `embedded-c-rtos` | `c` (+ `cpp`), `c-embedded`, `rtos`, `protocols` | Boot Sequence, Memory Map, Interrupts, Task Model, Peripherals, Protocols, State Machines, Build Variants |

A repo may hold several app units (monorepo): detection runs per build unit and proposes one unit per build unit with a distinct preset (main spec FR-PACK-15).

---

## 5. Wave-1 pack catalogue

Each built-in pack ships fixtures; AC-60..AC-68 run them.

### 5.1 Language packs

| Pack | Detect | Extracts | Notes |
|---|---|---|---|
| `ts-js` | `package.json`, `.ts/.tsx/.js` | imports, exports, classes/functions (from graph), `environment*.ts`, `.env.example` config keys | base for Angular, React, Node |
| `java` | `.java`, `pom.xml`, Gradle | packages, annotations, Maven/Gradle build units and deps | |
| `go` | `go.mod`, `.go` | packages, `main`, goroutine starts (`go f()`), channels | |
| `c` | `.c/.h`, Makefile, CMake | functions, macros list, `#include` graph, build targets | |
| `cpp` | `.cpp/.hpp/.h`, `.vcxproj`, `.dsp`, CMake | classes, header/source pairing, build units | |
| `csharp` | `.cs`, `.csproj`, `.sln` | namespaces, attributes, project refs, `partial` merge | |

### 5.2 Framework and platform packs

| Pack | Detect signals | Fact kinds (main extractors) | Pages | Checks | Probe examples |
|---|---|---|---|---|---|
| `angular` | `@angular/core` dep, `angular.json` | `ui.screen` (routes in `RouterModule.forRoot/forChild`, standalone `provideRouter`), `ui.field` (reactive `FormGroup/FormControl` + `Validators`, template `ngModel` + validators), `ui.action` (`(click)` → component method), `contract.http.consumes` (`HttpClient.get/post…` with resolved env base URL), guards, NgRx actions/effects | Screens and Navigation, Forms and Validation, State, API Usage | every route screen documented; every HTTP call listed | "Which API does `{screen}` call on save?" |
| `react` | `react` dep | `ui.screen` (react-router `<Route>`/`createBrowserRouter`), `ui.field` (controlled inputs, react-hook-form/Formik + yup/zod), `ui.action` (onClick/onSubmit handlers), `contract.http.consumes` (fetch, axios, RTK Query), state stores (Redux slices, Zustand, Context) | same | same | same |
| `node-express` | `express` dep | `contract.http.provides` (`app/router.get/post…`, mounted prefixes), middleware chain | API Catalog, Middleware | endpoints documented | "Which middleware runs before `{path}`?" |
| `node-nestjs` | `@nestjs/core` dep | controllers (`@Controller` + `@Get…`), modules, providers, guards/pipes, `@MessagePattern`/`@EventPattern` | API Catalog, Modules, Messaging | endpoints, modules documented | |
| `java-spring-boot` | Spring Boot deps, `@SpringBootApplication` | HTTP mappings, `@FeignClient`, `RestTemplate/WebClient` literal URLs, JPA entities, `@Scheduled`, `@KafkaListener/@RabbitListener`, `@PreAuthorize` | API Catalog, Data Model, Messaging, Jobs | endpoints, entities, listeners, jobs documented | "Which method handles `{method} {path}`?" |
| `go-http` | `net/http`, `gin`, `echo`, `chi`, `google.golang.org/grpc` imports | handlers (`HandleFunc`, `r.GET`, `e.POST`, chi routes), gRPC service registration, middleware, goroutine workers | API Catalog, Concurrency Model | endpoints documented | |
| `csharp-winforms` | `System.Windows.Forms` refs, `*.Designer.cs` | `ui.screen` (Form classes), `ui.field`/`ui.layout` (Designer `InitializeComponent`: control type, name, `Text`, `Location`, `Size`, `Anchor`, `TabIndex`), `ui.action` (`+= new EventHandler(...)` → method), `ui.navigation` (`new XForm().Show/ShowDialog`), validation (`Validating` handlers, `ErrorProvider`) | Screens (with wireframes), Forms and Validation, Key Flows | every Form documented; every button handler appears in a flow | "Which form opens when `{action}` is clicked?" |
| `csharp-netfx` | `.NET Framework` target (`v2.0–v4.8`), `.aspx`, `.asmx`, `.svc`, `web.config` | WebForms pages (`.aspx` controls, `runat=server`, code-behind `Page_Load`, postback handlers, `Response.Redirect`), WCF `[ServiceContract]`/`[OperationContract]`, ASMX `[WebMethod]`, Remoting, COM interop (`[ComImport]`, `DllImport`), ADO.NET queries (`SqlCommand` text) | Screens (WebForms), Services, Data Access, Legacy Technology Notes | pages and service operations documented; `legacy.tech` listed | "Which stored procedure does `{page}` call?" |
| `cpp-mfc` | MFC headers (`afxwin.h`), `.rc`, `BEGIN_MESSAGE_MAP` | `ui.screen` (dialogs from `.rc` `DIALOG/DIALOGEX`), `ui.field`/`ui.layout` (controls with ids and rects), `ui.action` (message map `ON_BN_CLICKED(ID, Handler)`), `ui.navigation` (`DoModal`), Win32 dialogs (`DialogBox`) | Screens (dialogs, wireframes), Message Handling, Key Flows | every dialog documented | "Which handler runs when `{control}` is clicked?" |
| `c-embedded` | startup files (`startup_*.s`), linker scripts (`*.ld`, `*.icf`, `*.sct`), vendor HAL headers, `__attribute__((interrupt))`, vector tables | `embedded.isr` (vector table entries → handlers), `embedded.memory_region` (linker MEMORY/SECTIONS), `embedded.peripheral` (HAL init calls, register base macros), `embedded.state_machine` (switch-on-state patterns, state enums), boot sequence (reset handler → `SystemInit` → `main`), build variants | Boot Sequence, Memory Map, Interrupts, Peripherals, State Machines, Build Variants | every ISR and memory region documented | "Which function handles `{vector}`?", "Where is section `{s}` placed?" |
| `rtos` | FreeRTOS (`xTaskCreate`), Zephyr (`K_THREAD_DEFINE`, `k_thread_create`), ThreadX (`tx_thread_create`) | `embedded.task` (entry, priority, stack, period from `vTaskDelayUntil`), `embedded.ipc` (queues, semaphores, mutexes, events with producers/consumers) | Task Model (diagram by code), Inter-task Communication | every task and IPC object documented | "Which tasks write to `{queue}`?" |
| `microservice-deploy` | Dockerfile, compose, k8s/Helm | services, ports, env keys, dependencies between containers | Deployment Topology | every container documented | |
| `messaging` | Kafka/RabbitMQ client libs | `messaging.producer/consumer` across languages (Spring, NestJS, kafkajs, sarama, Confluent .NET, librdkafka) | Messaging | every topic documented | "Which service consumes `{topic}`?" |
| `db` | ORM/driver deps, `.sql` | `data.entity` (JPA, EF, TypeORM, Prisma, GORM, DDL), `data.query` | Data Model (ERD by code) | every entity documented | "Which table stores `{entity}`?" |
| `protocols` | CAN/Modbus/UART/SPI/I2C driver usage, message id tables | `embedded.protocol` (message ids, fields, handlers) | Protocols | every message id documented | "Which handler processes CAN id `{id}`?" |
| `fe-be-link` | active FE pack + BE pack in the workspace | links `contract.http.consumes` (FE) ↔ `.provides` (BE) | End-to-end Flows (merged wiki) | every FE call resolved or listed | "Which backend handler serves `{screen}`'s `{action}`?" |

---

## 6. Graph-query filter (declarative)

```yaml
query:
  node_kind: [class, method]          # any of
  name_regex: "Controller$"
  annotation_any: [RestController]
  path_glob: ["src/main/java/**"]
  has_edge: {relation: calls, to: {qualified_name_regex: "^org\\.springframework\\.kafka"}}
  facts_any: [contract.http.provides]  # nodes referenced by existing facts
select: [id, qualified_name, file, start_line, end_line, annotations]
```

Supported operators: `node_kind`, `name`/`name_regex`, `qualified_name_regex`, `annotation_any`, `path_glob`, `lang`, `has_edge {relation, to|from}`, `facts_any`, boolean `all/any/not`. Evaluated in SQL over `g_node`/`g_edge`/`fact` (bounded result size `limits.query_max_rows`, default 50,000).

---

## 7. Overlay pack (company/workspace)

```yaml
id: acme-overlay
version: 1.0.0
tier: overlay
glossary:
  - {term: "PO", vi: "Đơn mua hàng", en: "Purchase order"}
naming:
  - {pattern: "^Frm", meaning: "WinForms form"}
pages:
  - {id: security-notes, doc_type: free, scope: repo, title: {vi: "Ghi chú bảo mật"}, required: true,
     template: templates/security-notes.md}
skill_append: |
  ## Write
  - Mention the owning business unit when the repo guidance names one.
```

---

## 8. Fixture expectations (AC-60..AC-68)

| AC | Pack(s) | Fixture must yield |
|---|---|---|
| AC-60 | `angular` | 3 route screens, reactive form with 4 fields and 2 validators, 2 HTTP calls with resolved base URL |
| AC-61 | `react` | 3 routes, react-hook-form with zod schema fields, axios calls, 1 Redux slice |
| AC-62 | `node-express` + `node-nestjs` | endpoints with mounted prefixes; Nest controller routes and one `@EventPattern` |
| AC-63 | `java-spring-boot` | class+method path join, Feign client, 2 JPA entities with relation, 1 `@Scheduled`, 1 `@KafkaListener` |
| AC-64 | `go-http` | gin and chi routes, one gRPC service registration, goroutine worker |
| AC-65 | `csharp-winforms` | 2 forms with control layouts, button → handler → service call flow, `ShowDialog` navigation |
| AC-66 | `csharp-netfx` | `.aspx` page with controls and postback handler, WCF operation, ADO.NET query, `legacy.tech` entries |
| AC-67 | `cpp-mfc` | `.rc` dialog with controls and rects, message map handlers, `DoModal` navigation |
| AC-68 | `c-embedded` + `rtos` | vector table → 3 ISRs, linker memory regions, 2 FreeRTOS tasks sharing a queue, variant-specific block marked by defines |
