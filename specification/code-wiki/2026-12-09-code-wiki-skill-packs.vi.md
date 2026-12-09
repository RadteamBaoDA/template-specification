# Tài liệu đi kèm — Skill Pack và Preset của Code Wiki

| Trường | Giá trị |
|---|---|
| Mã tài liệu | SPEC-CWIKI-001-SP |
| Phiên bản | 1.5, khớp với SPEC-CWIKI-001 v1.5 (2026-12-09) |
| Ngôn ngữ | Tiếng Việt (bản gốc: `2026-12-09-code-wiki-skill-packs.en.md`; bản tiếng Anh có hiệu lực khi có mâu thuẫn) |
| Ngày | 2026-12-09 |
| Đối tượng | Các agent triển khai và tác giả pack |
| Có hiệu lực chuẩn tắc cho | SPEC-CWIKI-001 §6, §7, §14 (check và probe của pack) |

---

## 1. Mục đích

Một skill pack mang những gì một code graph thông thường không biết về một ngôn ngữ, framework hoặc platform: cách nhận diện nó, cần trích xuất những fact nào, cách nhóm các component, wiki bắt buộc phải có những page nào, LLM cần biết gì khi tóm tắt và viết, và cần kiểm tra gì để đánh giá độ đầy đủ. Pack là dữ liệu, có phiên bản, và được ghép thành preset theo từng loại ứng dụng.

---

## 2. Định dạng pack

### 2.1 Thư mục

```
<pack-id>/
  pack.yaml            # machine part (schema §2.2)
  SKILL.md             # LLM guidance (Agent Skills format, §2.4)
  templates/*.md       # page outlines (optional)
  queries/*.scm        # tree-sitter queries (optional)
  fixtures/            # repo/ + expected_facts.json + expected_preset.json (optional, required for built-in packs)
```

### 2.2 Schema của `pack.yaml` (mang tính chỉ dẫn)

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

Page template có granularity theo từng scope item (ví dụ một page cho mỗi screen) MAY đặt `group_by` (`path_prefix`, `route_prefix`, `directory`, hoặc một biểu thức thuộc tính); planner nhóm các scope item theo key này khi một doc type vượt giới hạn theo depth (spec chính FR-GEN-23, FR-GEN-29). Các section outline trong `templates/*.md` MAY khai báo `uses` (kind của fact và role của symbol `entry`, `api`, `data`, `config`, `ui`, `job`) trong danh sách front matter của heading; section mode gán các mục context theo trường này (spec chính FR-GEN-73).

### 2.3 Các loại extractor

| `impl` | Nội dung | Upload được qua UI |
|---|---|---|
| `ts-query` | file tree-sitter query + ánh xạ capture → attribute; chạy trên các file khớp glob `files` | Có |
| `graph-query` | bộ lọc trên các node/edge của graph đã import và các fact hiện có (§6) | Có |
| `builtin:<name>` | hàm Python trong bản release của module, chữ ký `extract(ctx) -> Iterable[Fact]` | Không (AR-10) |

Mọi fact được phát ra PHẢI có evidence (`path`, `start`, `end`); extractor phát ra fact không có evidence sẽ không qua được bước validation.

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

Pipeline chỉ đưa vào các section liên quan đến một lời gọi (ví dụ `Summarize` cho bản tóm tắt, `Write › <doc_type>` cho một page), trong giới hạn token budget.

### 2.5 Ghép (composition)

Thứ tự `language → framework → platform → overlay` (quy tắc chuẩn tắc: spec chính FR-PACK-02). Fact, check, probe và page là phép hợp (union); cùng `id` của page thì field của tier sau ghi đè theo từng field, các section của outline được gộp lại. Phần hướng dẫn: văn bản của tier sau được nối thêm vào sau các tier trước, overlay đứng cuối; tier sau có thể `replace: [<section của SKILL.md hoặc section của outline>]` một cách tường minh. Một pack có thể `disable` một page hoặc check của tier trước theo id.

### 2.6 Validation khi upload

1. Validate schema của `pack.yaml`; validate front matter của `SKILL.md`.
2. Mọi file `ts-query` đều compile được cho ngôn ngữ của nó; mọi bộ lọc `graph-query` đều parse được.
3. Các tên `builtin:` tồn tại trong bản release đang chạy.
4. Template render được trong engine sandbox với dữ liệu mẫu.
5. Nếu có `fixtures/`: chạy detection và extraction, so sánh với `expected_*.json`; nếu không khớp thì không cho bật pack.

---

## 3. Các fact kind cốt lõi

| Kind | Key | Attr chính |
|---|---|---|
| `build.unit` | path | `kind`, `name`, `deps` |
| `entry.point` | node id | `kind` (main, service, web, job, isr, task) |
| `config.key` | `file:key` | `value` (đã redact), `env` |
| `contract.http.provides` / `.consumes` | `METHOD /path/{}` | `handler`, `auth`, `request`, `response`, `base_url?` |
| `contract.grpc.provides` / `.consumes` | `pkg.Service/Method` | `handler` |
| `contract.soap.provides` / `.consumes` | `Service/Operation` | `binding` |
| `messaging.producer` / `.consumer` | `broker:topic` | `handler`, `payload_type` |
| `data.entity` | `table` hoặc class | `fields[]`, `relations[]`, `store` |
| `data.query` | node id | `sql` (literal đã redact), `tables[]` |
| `job.scheduled` | node id | `cron`/`interval`, `method` |
| `ui.screen` | route hoặc form/dialog id | `title`, `kind` (route, form, window, dialog, page), `file` |
| `ui.field` | `screen#field` | `type`, `label`, `required`, `validation`, `binding` |
| `ui.action` | `screen#action` | `label`, `handler`, `calls[]` |
| `ui.navigation` | `from→to` | `trigger` |
| `ui.layout` | `screen#control` | `x, y, w, h`, `parent`, `anchor` |
| `embedded.isr` | tên vector | `handler`, `priority?` |
| `embedded.task` | tên task | `entry`, `priority`, `stack`, `period?` |
| `embedded.ipc` | tên object | `kind` (queue, semaphore, mutex, event), `users[]` |
| `embedded.memory_region` | region | `origin`, `length`, `attrs` (từ linker script) |
| `embedded.peripheral` | tên | `base_address?`, `driver`, `bus` |
| `embedded.state_machine` | node id | `states[]`, `transitions[]` |
| `embedded.protocol` | `bus:message` | `id`, `fields[]` |
| `legacy.tech` | tên công nghệ | `where[]`, `note` (deprecated/unsupported) |
| `flow` | start key | `path[]` (do linker tính) |

---

## 4. Preset

| Preset | Pack | Page bổ sung mặc định |
|---|---|---|
| `fe-angular` | `ts-js`, `angular`, `fe-be-link` | Screens and Navigation, Forms and Validation, State, API Usage |
| `fe-react` | `ts-js`, `react`, `fe-be-link` | tương tự |
| `be-node` | `ts-js`, `node-express` hoặc `node-nestjs`, `db`, `messaging`, `microservice-deploy` | API Catalog, Middleware, Data Model, Messaging |
| `be-java-spring` | `java`, `java-spring-boot`, `db`, `messaging`, `microservice-deploy` | API Catalog, Data Model, Messaging, Jobs |
| `be-go` | `go`, `go-http`, `db`, `messaging`, `microservice-deploy` | API Catalog, Concurrency Model, Data Model |
| `be-cpp` | `cpp`, `cpp-service` (wave 2; trước đó chỉ dùng `cpp`), `messaging` | Process Model, Protocols |
| `desktop-csharp-winforms` | `csharp`, `csharp-winforms`, `db` | Screens, Forms and Validation, Key Flows |
| `desktop-cpp-mfc` | `cpp`, `cpp-mfc` | Screens (dialogs), Message Handling, Key Flows |
| `legacy-csharp-netfx` | `csharp`, `csharp-netfx`, `db` (+ `csharp-winforms` nếu tìm thấy form) | Screens (WebForms), Services (WCF/ASMX), Legacy Technology Notes |
| `legacy-cpp` | `cpp`, `cpp-mfc`, `cpp-legacy` (wave 2) | Legacy Technology Notes, Build System |
| `embedded-c-rtos` | `c` (+ `cpp`), `c-embedded`, `rtos`, `protocols` | Boot Sequence, Memory Map, Interrupts, Task Model, Peripherals, Protocols, State Machines, Build Variants |

Một repo có thể chứa nhiều app unit (monorepo): detection chạy theo từng build unit và đề xuất một unit cho mỗi build unit với preset riêng biệt (spec chính FR-PACK-15).

---

## 5. Danh mục pack wave-1

Mỗi pack built-in đều đi kèm fixture; AC-60..AC-68 chạy các fixture này.

### 5.1 Language pack

| Pack | Detect | Trích xuất | Ghi chú |
|---|---|---|---|
| `ts-js` | `package.json`, `.ts/.tsx/.js` | import, export, class/function (từ graph), `environment*.ts`, các config key trong `.env.example` | nền tảng cho Angular, React, Node |
| `java` | `.java`, `pom.xml`, Gradle | package, annotation, các build unit và dependency của Maven/Gradle | |
| `go` | `go.mod`, `.go` | package, `main`, các lần khởi chạy goroutine (`go f()`), channel | |
| `c` | `.c/.h`, Makefile, CMake | function, danh sách macro, graph `#include`, build target | |
| `cpp` | `.cpp/.hpp/.h`, `.vcxproj`, `.dsp`, CMake | class, ghép cặp header/source, build unit | |
| `csharp` | `.cs`, `.csproj`, `.sln` | namespace, attribute, project reference, gộp `partial` | |

### 5.2 Framework pack và platform pack

| Pack | Tín hiệu detect | Fact kind (extractor chính) | Page | Check | Ví dụ probe |
|---|---|---|---|---|---|
| `angular` | dependency `@angular/core`, `angular.json` | `ui.screen` (route trong `RouterModule.forRoot/forChild`, `provideRouter` của standalone), `ui.field` (`FormGroup/FormControl` reactive + `Validators`, `ngModel` trong template + validator), `ui.action` (`(click)` → method của component), `contract.http.consumes` (`HttpClient.get/post…` với base URL của environment đã được resolve), guard, action/effect của NgRx | Screens and Navigation, Forms and Validation, State, API Usage | mọi route screen đều được tài liệu hóa; mọi lời gọi HTTP đều được liệt kê | "Which API does `{screen}` call on save?" |
| `react` | dependency `react` | `ui.screen` (`<Route>`/`createBrowserRouter` của react-router), `ui.field` (controlled input, react-hook-form/Formik + yup/zod), `ui.action` (handler onClick/onSubmit), `contract.http.consumes` (fetch, axios, RTK Query), state store (Redux slice, Zustand, Context) | tương tự | tương tự | tương tự |
| `node-express` | dependency `express` | `contract.http.provides` (`app/router.get/post…`, prefix được mount), middleware chain | API Catalog, Middleware | endpoint được tài liệu hóa | "Which middleware runs before `{path}`?" |
| `node-nestjs` | dependency `@nestjs/core` | controller (`@Controller` + `@Get…`), module, provider, guard/pipe, `@MessagePattern`/`@EventPattern` | API Catalog, Modules, Messaging | endpoint, module được tài liệu hóa | |
| `java-spring-boot` | dependency Spring Boot, `@SpringBootApplication` | HTTP mapping, `@FeignClient`, URL literal của `RestTemplate/WebClient`, JPA entity, `@Scheduled`, `@KafkaListener/@RabbitListener`, `@PreAuthorize` | API Catalog, Data Model, Messaging, Jobs | endpoint, entity, listener, job được tài liệu hóa | "Which method handles `{method} {path}`?" |
| `go-http` | import `net/http`, `gin`, `echo`, `chi`, `google.golang.org/grpc` | handler (`HandleFunc`, `r.GET`, `e.POST`, route của chi), đăng ký gRPC service, middleware, goroutine worker | API Catalog, Concurrency Model | endpoint được tài liệu hóa | |
| `csharp-winforms` | tham chiếu `System.Windows.Forms`, `*.Designer.cs` | `ui.screen` (class Form), `ui.field`/`ui.layout` (`InitializeComponent` của Designer: loại control, tên, `Text`, `Location`, `Size`, `Anchor`, `TabIndex`), `ui.action` (`+= new EventHandler(...)` → method), `ui.navigation` (`new XForm().Show/ShowDialog`), validation (handler `Validating`, `ErrorProvider`) | Screens (kèm wireframe), Forms and Validation, Key Flows | mọi Form được tài liệu hóa; mọi handler của button xuất hiện trong một flow | "Which form opens when `{action}` is clicked?" |
| `csharp-netfx` | target `.NET Framework` (`v2.0–v4.8`), `.aspx`, `.asmx`, `.svc`, `web.config` | trang WebForms (control `.aspx`, `runat=server`, `Page_Load` trong code-behind, handler postback, `Response.Redirect`), WCF `[ServiceContract]`/`[OperationContract]`, ASMX `[WebMethod]`, Remoting, COM interop (`[ComImport]`, `DllImport`), truy vấn ADO.NET (text của `SqlCommand`) | Screens (WebForms), Services, Data Access, Legacy Technology Notes | page và service operation được tài liệu hóa; `legacy.tech` được liệt kê | "Which stored procedure does `{page}` call?" |
| `cpp-mfc` | header MFC (`afxwin.h`), `.rc`, `BEGIN_MESSAGE_MAP` | `ui.screen` (dialog từ `DIALOG/DIALOGEX` trong `.rc`), `ui.field`/`ui.layout` (control với id và rect), `ui.action` (message map `ON_BN_CLICKED(ID, Handler)`), `ui.navigation` (`DoModal`), dialog Win32 (`DialogBox`) | Screens (dialog, wireframe), Message Handling, Key Flows | mọi dialog được tài liệu hóa | "Which handler runs when `{control}` is clicked?" |
| `c-embedded` | startup file (`startup_*.s`), linker script (`*.ld`, `*.icf`, `*.sct`), header HAL của vendor, `__attribute__((interrupt))`, vector table | `embedded.isr` (mục trong vector table → handler), `embedded.memory_region` (MEMORY/SECTIONS của linker), `embedded.peripheral` (lời gọi init của HAL, macro địa chỉ cơ sở của register), `embedded.state_machine` (mẫu switch-on-state, enum state), boot sequence (reset handler → `SystemInit` → `main`), build variant | Boot Sequence, Memory Map, Interrupts, Peripherals, State Machines, Build Variants | mọi ISR và memory region được tài liệu hóa | "Which function handles `{vector}`?", "Where is section `{s}` placed?" |
| `rtos` | FreeRTOS (`xTaskCreate`), Zephyr (`K_THREAD_DEFINE`, `k_thread_create`), ThreadX (`tx_thread_create`) | `embedded.task` (entry, priority, stack, period từ `vTaskDelayUntil`), `embedded.ipc` (queue, semaphore, mutex, event cùng producer/consumer) | Task Model (sơ đồ do code sinh), Inter-task Communication | mọi task và IPC object được tài liệu hóa | "Which tasks write to `{queue}`?" |
| `microservice-deploy` | Dockerfile, compose, k8s/Helm | service, port, env key, dependency giữa các container | Deployment Topology | mọi container được tài liệu hóa | |
| `messaging` | thư viện client Kafka/RabbitMQ | `messaging.producer/consumer` xuyên nhiều ngôn ngữ (Spring, NestJS, kafkajs, sarama, Confluent .NET, librdkafka) | Messaging | mọi topic được tài liệu hóa | "Which service consumes `{topic}`?" |
| `db` | dependency ORM/driver, `.sql` | `data.entity` (JPA, EF, TypeORM, Prisma, GORM, DDL), `data.query` | Data Model (ERD do code sinh) | mọi entity được tài liệu hóa | "Which table stores `{entity}`?" |
| `protocols` | việc dùng driver CAN/Modbus/UART/SPI/I2C, bảng message id | `embedded.protocol` (message id, field, handler) | Protocols | mọi message id được tài liệu hóa | "Which handler processes CAN id `{id}`?" |
| `fe-be-link` | FE pack và BE pack cùng đang active trong workspace | liên kết `contract.http.consumes` (FE) ↔ `.provides` (BE) | End-to-end Flows (wiki đã gộp) | mọi lời gọi FE đều được resolve hoặc được liệt kê | "Which backend handler serves `{screen}`'s `{action}`?" |

---

## 6. Graph-query filter (khai báo)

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

Các toán tử được hỗ trợ: `node_kind`, `name`/`name_regex`, `qualified_name_regex`, `annotation_any`, `path_glob`, `lang`, `has_edge {relation, to|from}`, `facts_any`, boolean `all/any/not`. Được đánh giá bằng SQL trên `g_node`/`g_edge`/`fact` (kích thước kết quả bị chặn bởi `limits.query_max_rows`, mặc định 50,000).

---

## 7. Overlay pack (công ty/workspace)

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

## 8. Kỳ vọng của fixture (AC-60..AC-68)

| AC | Pack | Fixture phải cho ra |
|---|---|---|
| AC-60 | `angular` | 3 route screen, reactive form với 4 field và 2 validator, 2 lời gọi HTTP với base URL đã được resolve |
| AC-61 | `react` | 3 route, react-hook-form với các field theo schema zod, các lời gọi axios, 1 Redux slice |
| AC-62 | `node-express` + `node-nestjs` | endpoint với prefix được mount; route của Nest controller và một `@EventPattern` |
| AC-63 | `java-spring-boot` | ghép path class+method, Feign client, 2 JPA entity có relation, 1 `@Scheduled`, 1 `@KafkaListener` |
| AC-64 | `go-http` | route gin và chi, một lần đăng ký gRPC service, goroutine worker |
| AC-65 | `csharp-winforms` | 2 form với control layout, flow button → handler → lời gọi service, navigation `ShowDialog` |
| AC-66 | `csharp-netfx` | trang `.aspx` với control và handler postback, một WCF operation, một truy vấn ADO.NET, các mục `legacy.tech` |
| AC-67 | `cpp-mfc` | dialog `.rc` với control và rect, các handler trong message map, navigation `DoModal` |
| AC-68 | `c-embedded` + `rtos` | vector table → 3 ISR, các linker memory region, 2 task FreeRTOS dùng chung một queue, khối riêng theo variant được đánh dấu bằng define |
