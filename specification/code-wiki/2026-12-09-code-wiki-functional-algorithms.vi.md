# Tài liệu đi kèm — Code Wiki: Thuật toán System Brief và wiki functional

| Trường | Giá trị |
|---|---|
| Mã tài liệu | SPEC-CWIKI-001-FA |
| Phiên bản | 1.0, đồng bộ với SPEC-CWIKI-001 v1.6 (2026-12-09). Bản dịch tiếng Việt; bản tiếng Anh `2026-12-09-code-wiki-functional-algorithms.en.md` có hiệu lực khi mâu thuẫn |
| Đối tượng | Các agent triển khai và kỹ sư |
| Có hiệu lực cho | SPEC-CWIKI-001 §8 (profile `functional@1`), §9 các bước S3b, S4b, S5b, S5c |
| Đọc cùng | `2026-12-09-code-wiki-design.en.md` (spec chính), `2026-12-09-code-wiki-skill-packs.en.md` (pack, các kind fact) |

---

## 0. Mục đích, đầu vào, thuật ngữ

**Mục đích.** Hai bổ sung cho pipeline chính, đều chỉ làm việc từ code, không có người bảo trì:

1. **System Brief** (S5b): một mô hình có bằng chứng của hệ thống (actor, capability, entity, hệ thống bên ngoài, flow chính, câu hỏi còn mở) được dựng trước khi lên kế hoạch bất kỳ page nào. Mọi call LLM về sau đều thấy digest của nó.
2. **Wiki functional** (profile `functional@1`): các page cho PM, PO, BA và tester theo chuỗi **UI → use case → hành vi**: screen, use case, business rule, vòng đời entity, permission, test scenario.

**Quy tắc thiết kế cho cả hai.** Cấu trúc do code quyết định từ fact; LLM chỉ đặt tên và diễn đạt những gì code đã chọn, và code kiểm chứng những gì LLM trả về. Không bao giờ cần con người và con người không bao giờ chặn một run (D-34).

**Đầu vào** (tất cả đã có sau S1–S5 của spec chính): graph (`g_node`, `g_edge`), fact (tài liệu đi kèm §3), link và fact `flow` (FR-FACT-40..42), component, summary (FR-GEN-10..14), guidance trong settings.

**Thuật ngữ.**

| Thuật ngữ | Nghĩa |
|---|---|
| Entry | điểm mà một actor bắt đầu một hành vi: một `ui.action` có handler, một endpoint được cung cấp mà không UI nào của workspace gọi, một job theo lịch, một message consumer, một ISR hoặc task, một lệnh CLI |
| Reach của một entry | các hàm có thể đi tới từ handler của nó qua các cạnh `calls` có confidence ≥ `inferred`, độ sâu ≤ `flows.max_depth` (6) |
| Effect | điều một hàm làm với dữ liệu được lưu hoặc với bên ngoài: `data.effect`, `notify.send`, `messaging.producer`, contract được tiêu thụ |
| Write entry | một entry mà reach của nó có một effect với `op ∈ {create, update, delete}`, một `notify.send`, một message được sinh ra, hoặc một contract được tiêu thụ không phải GET |
| Capability | một nhóm entry phục vụ một mảng nghiệp vụ (ví dụ quản lý đơn hàng) |
| Confidence | `confirmed`, `inferred`, `unknown` (§3.6) |

Các bước pipeline mới và nơi chúng chạy:

| Bước | Job | LLM | Đầu ra |
|---|---|---|---|
| S3b Signals | bên trong `repo.facts` | – | các kind fact mới (§1) |
| S4b Labels | bên trong `run.link` | – | fact `biz.label` (§2) |
| S5b Brief | `repo.brief` (sau `repo.rollup`) | role summarizer | bản ghi `brief` (§3) |
| S5c Functional model | `repo.functional` (sau `repo.brief`, chỉ khi profile `functional` được bật) | role summarizer | fact `fn.*` (§4) |
| S6–S10 | theo từng profile được bật | như spec chính | các page của mỗi profile |

---

## 1. Signals: các kind fact mới (S3b)

Tất cả do extractor của pack tạo (`ts-query`, `graph-query`, `builtin:`), mang bằng chứng và mang tính xác định (FR-FACT-03). Chúng là các kind lõi: pack nào cũng có thể phát ra.

| Kind | Key | Attrs | Nguồn (ví dụ) |
|---|---|---|---|
| `ui.text` | `file:key` hoặc `file:line` | `text`, `lang?`, `key?`, `role` (`label`, `title`, `menu`, `button`, `placeholder`, `tooltip`, `message`), `target?` (key fact của một screen, field hoặc action) | resource i18n (`*.resx`, `messages*.properties`, `i18n/*.json`, `*.po`, `strings.xml`, `.rc` STRINGTABLE); node và thuộc tính văn bản trong template (`placeholder`, `title`, `aria-label`, `Text=`, `Content=`, `Caption`); tham chiếu key (`'ORDER.APPROVE' \| translate`, `Resources.ApproveOrder`) gắn một key với target của nó |
| `ui.message` | node id của call hoặc throw | `text` hoặc `key`, `severity` (`error`, `warning`, `info`, `success`), `in` (node id của hàm) | message của exception được throw trong code, `MessageBox.Show`, các call toast/snackbar/alert, `message=` của validation, `ModelState.AddModelError`, `errors.rejectValue` |
| `rule.validation` | `target#constraint` | `target` (field, parameter hoặc thuộc tính entity), `constraint` (`required`, `min`, `max`, `min_length`, `max_length`, `pattern`, `range`, `email`, `unique`, `custom`), `value?`, `message?`, `layer` (`ui`, `api`, `domain`, `db`) | Bean Validation, DataAnnotations, FluentValidation, Angular `Validators`, class-validator, schema Joi/Zod/Yup, DDL và migration (`NOT NULL`, `CHECK`, `UNIQUE`, độ dài cột) |
| `rule.guard` | node id của điều kiện | `condition_text` (≤ 200 ký tự), `negated` (bool), `outcome` (`throw`, `return_error`, `redirect`, `message`), `message?`, `exception_type?`, `in`, `subjects[]` (các symbol trong điều kiện) | `if (<cond>) throw …`, `if (<cond>) return <error>`, `Assert`/`require`/`Guard.Against…`/`Objects.requireNonNull`; tối đa 20 mỗi hàm |
| `rule.state_transition` | `entity.field:to@node` | `entity`, `field`, `from[]?`, `to`, `in`, `guards[]` (key của `rule.guard`) | phép gán hoặc setter với một hằng enum hoặc literal lên field có kiểu enum hoặc có tên khớp mẫu status (`status\|state\|stage\|phase`, pack có thể cấu hình); SQL `UPDATE t SET status='X' WHERE status='Y'` |
| `rule.calculation` | node id | `target` (field của entity hoặc DTO), `expression_text` (≤ 200 ký tự), `in` | phép gán mà vế phải có phép tính số học và vế trái là field của entity/DTO; tối đa 10 mỗi hàm |
| `auth.role` | tên role | `source` (enum, constant, config, seed data) | enum và constant của role, cấu hình security, SQL seed |
| `auth.permission` | `subject→object` | `subject` (role, authority hoặc policy), `object` (key fact của screen, action, endpoint hoặc method node), `source` (`annotation`, `guard`, `config`, `template`), `layer` (`ui`, `api`) | `@PreAuthorize/@Secured/@RolesAllowed`, `[Authorize(Roles=…)]`, route guard có `data.roles`, điều kiện trong template (`*ngIf="hasRole('X')"`), matcher trong cấu hình security, `if (User.IsInRole(…)) btn.Visible = …` |
| `ui.enable_condition` | `screen#action` | `condition_text`, `kind` (`enabled`, `visible`) | `[disabled]="…"`, `*ngIf` trên một button, `btn.Enabled = …` |
| `data.effect` | `function node:entity:op` | `entity`, `op` (`create`, `read`, `update`, `delete`), `via` | các call tới method của repository/DAO/ORM theo quy tắc framework (tiền tố tên Spring Data, `Add/Update/Remove` của EF, method của TypeORM/Prisma/Sequelize/GORM), động từ SQL trong `data.query` |
| `data.column` | `table.column` | `type`, `nullable`, `default?`, `comment?` | DDL, migration, ánh xạ cột của ORM |
| `notify.send` | node id | `channel` (`email`, `sms`, `push`, `webhook`), `template?`, `in` | các call tới client mail/SMS/push |
| `test.case` | `file:name` | `name`, `suite`, `kind` (`unit`, `integration`, `e2e`), `given?`, `when?`, `then?`, `targets[]` (các function node được test gọi, hoặc các route được truy cập) | tên và display name của JUnit/xUnit/NUnit/Jest/Jasmine/Mocha/Go/pytest, scenario Gherkin, `visit`/`goto` của Cypress/Playwright |
| `doc.existing` | path | `kind` (`readme`, `docs`, `openapi`, `changelog`, `adr`), `title`, `headings[]` | `README*`, `docs/**`, `*.md`, file OpenAPI/Swagger |

Quy tắc:

- FA-SIG-01. `rule.guard`, `rule.state_transition`, `rule.calculation` và `ui.message` chỉ được trích xuất trong các hàm nằm trong reach của ít nhất một entry (giới hạn chi phí và nhiễu).
- FA-SIG-02. `from` của một transition được suy ra trong cùng hàm, theo thứ tự: (1) một nhánh `if`/`switch` bao quanh so sánh cùng field với các hằng → các hằng đó; (2) một guard đứng trước từ chối khi field **khác** các hằng (`if (s != PENDING) throw`) → các hằng đó; (3) một guard đứng trước từ chối khi field **bằng** các hằng → mọi giá trị enum trừ các hằng đó; (4) SQL `WHERE field = 'Y'` → `Y`; (5) nếu không thì `from` vắng mặt (trạng thái bất kỳ, được báo là unknown).
- FA-SIG-03. Fact `test.case` được trích xuất từ các file test dù test vẫn bị loại khỏi summary (FR-GEN-13). Tên test được tách thành các từ (camel case, snake case, `should…When…`, `given…when…then…`).
- FA-SIG-04. Văn bản `doc.existing` là bằng chứng có mức ưu tiên thấp nhất và không bao giờ được chép vào page như fact. Hai check của code so sánh nó với fact: endpoint trong file OpenAPI so với `contract.http.provides`, và tên stack trong README so với kết quả detection; khác biệt trở thành unknown `doc_conflict` (§3.5).

---

## 2. Nhãn nghiệp vụ (S4b, chỉ code)

Mục tiêu: gán cho mọi node trên một flow một tên nghiệp vụ mà không cần hỏi ai, bằng cách chuyển cách diễn đạt mà người dùng nhìn thấy dọc theo các flow.

- FA-LBL-01. Nguồn nhãn và trọng số cơ sở:

| Nguồn | Trọng số | Gắn vào |
|---|---|---|
| `ui.text` với role `button`/`menu` gắn với một action; role `title` gắn với một screen | 1.0 | action / screen |
| `ui.field.label` hoặc `ui.text` đã gắn | 1.0 | field |
| `data.column.comment`, comment của bảng | 0.9 | cột / entity |
| văn bản `ui.message` | 0.7 | guard hoặc hàm phát ra nó |
| các từ trong tên `test.case` | 0.6 | các target của nó |
| heading của `doc.existing` có các từ khớp tên node (Jaccard ≥ 0.5) | 0.4 | node |
| các từ của identifier (tách camel/snake case) | 0.3 | chính node đó (luôn có, làm fallback) |

- FA-LBL-02. Hai lớp nhãn. **Operation label** (từ action, menu item, tên test) mô tả điều được làm. **Thing label** (từ title của screen, label của field, comment của cột) mô tả một thứ là gì. Operation label gắn vào hàm, endpoint và job; thing label gắn vào entity, cột, field của DTO và screen.
- FA-LBL-03. Lan truyền dọc theo các cạnh, trọng số nhân 0.7 mỗi hop, tối đa 4 hop:
  - operation label: action → handler → link FE→BE → handler của endpoint → các hàm trên đường của flow;
  - thing label: field → (binding) → thuộc tính DTO → (cùng tên đã chuẩn hóa, hoặc phép gán của mapper) → thuộc tính entity → cột; title của screen → entity được các entry của screen dùng nhiều nhất.
- FA-LBL-04. Một node được cùng một nhãn tới qua nhiều đường nhận điểm `1 − Π(1 − wᵢ)`. Một hàm được operation label của hơn 5 entry khác nhau (thuộc bất kỳ loại nào, đọc hay ghi) tới là code dùng chung: nó chỉ giữ nhãn identifier của chính nó.
- FA-LBL-05. Đầu ra: một fact `biz.label` mỗi node, `labels[]` = top 3 `{text, lang, class, score, from[]}` (hòa thì theo text). Nhãn giữ nguyên ngôn ngữ nguồn; việc dịch sang `wiki.language` xảy ra khi Brief đặt tên cho các thứ (§3.3). Thứ tự ngôn ngữ ưu tiên khi một key có nhiều bản: `wiki.language`, file locale mặc định, bất kỳ.

---

## 3. System Brief (S5b)

### 3.1 Bản ghi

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

`evidence` chứa các key fact và/hoặc các khoảng `{path, start, end}`. Một mục không có evidence thì không được lưu.

### 3.2 Bộ khung (code)

- FA-BRF-01. **Actor.** Một actor `human` cho mỗi `auth.role`; nếu có screen mà không có role, một actor "User". Một actor `system` cho mỗi repo của workspace tiêu thụ contract của repo này, cộng "External client" khi một contract được cung cấp không có consumer nào trong workspace và không có UI caller. Một actor `timer` khi có fact `job.scheduled`. Một actor `device` cho mỗi `embedded.peripheral` phát ra một ISR.
- FA-BRF-02. **Entry.** Thu thập mọi entry (§0). Với mỗi entry: reach, effect, cờ write, các entity được chạm tới kèm trọng số (write = 2, read = 1), screen (với action), nhãn.
- FA-BRF-03. **Capability** theo cách nhóm theo entity chính:
  1. Entity chính của một entry = entity được chạm tới có trọng số cao nhất; hòa → entity có các từ nhãn trùng nhiều nhất với nhãn của entry; rồi theo thứ tự chữ cái.
  2. Entry không có entity lấy entity chính của đa số entry trên cùng screen; nếu vẫn không có, chúng được nhóm theo hai đoạn đầu của route hoặc path, nếu không thì theo component.
  3. Các entity liên kết bằng composition (`relations` có cascade hoặc khóa ngoại sở hữu, ví dụ order → order item) được gộp vào nhóm của entity sở hữu.
  4. Một nhóm có một entry được gộp vào nhóm có độ tương đồng cao nhất `0.5·J(entities) + 0.3·J(label words) + 0.2·J(components of reach)` khi độ tương đồng đó ≥ 0.3; nếu không thì nó vào nhóm "Other".
  5. Một nhóm có hơn 12 write entry được tách theo screen.
  6. Từ 3 đến 25 capability mỗi repo: trên 25, các nhóm nhỏ nhất được gộp theo cùng độ tương đồng; dưới 3 thì không ép.
  7. Id của capability = hash của key entity chính của nó (hoặc tiền tố route của nó); `code` = 3–4 chữ cái in hoa lấy từ tên entity chính, được làm cho duy nhất.
- FA-BRF-04. **Entity** = các fact `data.entity` sắp theo số entry chạm tới chúng; `states` lấy từ enum của field status và các fact `rule.state_transition`.
- FA-BRF-05. **Hệ thống bên ngoài** = các contract được tiêu thụ không có provider trong workspace, nhóm theo config key của base-URL hoặc theo host; data store từ cấu hình datasource; broker từ các fact messaging; mail/SMS từ `notify.send`. Tên = host, config key hoặc tên broker.
- FA-BRF-06. **Key flow** = với mỗi capability, top 3 fact `flow` theo (write entry trước, điểm nhãn, độ dài đường đi).
- FA-BRF-07. `deployment_units` và `stack` được chép từ các build unit, entry point và preset.

### 3.3 Đặt tên (LLM, có đồng thuận)

- FA-BRF-10. Một call cho mỗi capability, mỗi vote. Đầu vào, được đánh số để model có thể tham chiếu các mục: `[E1…En]` = các entry của nó kèm nhãn, các entity của nó kèm nhãn, tối đa 20 `ui.text` của các screen của nó, tối đa 10 tên test nhắm tới nó, `purpose` của các component chính của nó, các heading `doc.existing` khớp. Đầu ra JSON: `name` (≤ 60 ký tự, theo `wiki.language`), `description` (≤ 400 ký tự; mỗi câu kết thúc bằng ít nhất một tham chiếu `[En]`), `actors[]` (id lấy từ danh sách đã cho).
- FA-BRF-11. `brief.consensus_votes` (3) vote cho mỗi capability ở temperature 0.2, mỗi vote với danh sách bằng chứng được xoay đi một phần ba và một trong ba cách diễn đạt prompt cố định.
- FA-BRF-12. Đồng thuận do code thực hiện:
  - `name`: Jaccard theo tập từ giữa từng cặp vote; vote có độ tương đồng trung bình cao nhất (medoid) thắng khi mức trung bình đó ≥ 0.4. Nếu không, tên rơi về thing label hàng đầu của entity chính, và một unknown `capability_naming` được ghi nhận.
  - `description`: description của vote medoid. Một câu chỉ được giữ nếu có tham chiếu hợp lệ. Nó là `confirmed` khi mọi mục được tham chiếu đều là fact `exact` và ít nhất một vote khác có một câu cite một trong cùng các mục đó; nếu không là `inferred`.
  - `actors`: các id được ≥ 2 vote nêu; cộng mọi actor mà code tìm thấy qua `auth.permission`.
- FA-BRF-13. Entity: 15 entity mỗi call, đầu ra `business_name` và một `description` một câu có tham chiếu; `business_name` = giá trị được ≥ 2 vote đưa ra sau khi chuẩn hóa (hoa/thường, dấu, số nhiều), nếu không thì thing label hàng đầu.
- FA-BRF-14. Purpose và domain: một call mỗi vote từ tên và description của các capability, summary repo, `guidance.notes` và các heading doc khớp; cùng quy tắc medoid; các câu phải tham chiếu tới capability hoặc fact.
- FA-BRF-15. Glossary. Ứng viên: các chữ viết tắt và token ngắn (≤ 4 chữ cái, hoặc toàn chữ hoa) xuất hiện trong ≥ 5 identifier trên ≥ 2 file, cộng các thuật ngữ glossary của người dùng và pack. Mỗi ứng viên được gửi cho LLM kèm các nhãn, comment và comment cột tìm thấy cạnh nó (20 thuật ngữ mỗi call); cách khai triển được ≥ 2 vote đưa ra thắng; nếu không, một unknown `abbreviation` được ghi nhận. Các mục glossary của người dùng được chép, không bao giờ suy ra lại.

### 3.4 Kiểm chứng (code)

- FA-BRF-20. Mọi mục được tham chiếu phải tồn tại; một câu có tham chiếu không hợp lệ bị xóa.
- FA-BRF-21. Claim về công nghệ: một câu nêu tên một công nghệ trong danh mục của pack (ví dụ Kafka, Redis, Oracle) chỉ được giữ nếu tồn tại một fact thuộc các kind mà pack ánh xạ tới công nghệ đó (bảng `claims:` trong pack); nếu không thì bị xóa.
- FA-BRF-22. Một con số trong câu phải bằng một số đếm mà code có thể tính từ các mục được tham chiếu; nếu không thì câu bị xóa.
- FA-BRF-23. "Capability C dùng component/entity X" phải đúng trong reach hoặc effect của các entry của C; nếu không thì bị xóa.
- FA-BRF-24. Các câu bị xóa được đếm trong run report (`brief.removed_sentences`).

### 3.5 Câu hỏi còn mở và tự giải quyết

- FA-BRF-30. Code liệt kê các unknown:

| Kind | Được nêu khi | Bằng chứng do code lấy | Chế độ |
|---|---|---|---|
| `unresolved_contract` | một contract được tiêu thụ không có provider và URL hoặc topic của nó đến từ một config key hoặc biến | fact config cho key đó, file env/compose/Kubernetes/Helm, BM25 trên code đã che cho tên biến | LLM |
| `component_purpose` | summary của component bị degraded, hoặc component có tên chung chung (`util`, `common`, `helper`, `misc`, `core`, `base`, `shared`) và ≥ 10 file | top 10 caller theo fan-in của nó, các test nhắm tới nó, nhãn trên các node của nó | LLM |
| `entity_meaning` | một entity không có nhãn nào điểm ≥ 0.5 | các cột và comment của nó, các field gắn với nó, các message nhắc tới nó | LLM |
| `abbreviation` | không có đa số trong FA-BRF-15 | nhãn và comment cạnh các chỗ dùng của nó | LLM |
| `capability_naming` | không có đồng thuận trong FA-BRF-12 | mọi nhãn của capability | LLM (một vote kèm quote) |
| `orphan_entry` | một write entry không có nhãn nào trên 0.3 và không có entity | thân handler của nó và các caller | LLM |
| `state_gap` | một giá trị enum của field status không có transition nào đi vào nó, hoặc một transition không có `from` | – | chỉ báo cáo |
| `ui_only_permission` | một action bị giới hạn theo role trong UI nhưng endpoint của nó không có `auth.permission` | – | chỉ báo cáo |
| `rule_inconsistency` | cùng một target có các giá trị constraint khác nhau ở các layer khác nhau (§4.3) | – | chỉ báo cáo |
| `doc_conflict` | FA-SIG-04 | – | chỉ báo cáo |
| `truncated_flow` | một flow dừng ở `flows.max_depth` hoặc ở một call động chưa giải quyết bên trong một write entry | – | chỉ báo cáo |

- FA-BRF-31. `impact` = số capability, use case và page tham chiếu tới subject. Các unknown ở chế độ LLM được xử lý theo `impact` giảm dần, tối đa `brief.max_questions` (20) mỗi repo; phần còn lại giữ `open`.
- FA-BRF-32. Một call mỗi câu hỏi: câu hỏi, các đoạn trích (mỗi đoạn có nhãn) và chỉ thị chỉ trả lời từ chúng. Đầu ra `{answer, quote, label}`. Code kiểm tra `quote` xuất hiện nguyên văn (đã chuẩn hóa khoảng trắng) trong đoạn trích có nhãn đó. Tìm thấy → `resolved`, câu trả lời được lưu với confidence `inferred` và bằng chứng của nó; không tìm thấy, hoặc câu trả lời là "not in the excerpts" → vẫn `open`.
- FA-BRF-33. Các unknown `open` và chỉ báo cáo được ghi vào wiki (các section "Open questions", §5) và được phơi ra làm **exception queue**: 10 unknown `open` có impact cao nhất (`GET …/brief/questions`). Câu trả lời do một người đăng được lưu làm guidance, áp dụng ở run kế tiếp với confidence `confirmed` và nguồn `human`. `brief.review` (mặc định `off`) khiến một run chờ sau S5b chỉ khi admin bật nó.

### 3.6 Confidence

| Mức | Được gán khi | Cách diễn đạt trong page |
|---|---|---|
| `confirmed` | mục được tính chỉ từ các fact `exact`; hoặc điểm nhãn của nó ≥ 0.8 từ `ui.text` hoặc comment cột; hoặc một người đã trả lời | phát biểu thẳng |
| `inferred` | được đặt tên bằng đồng thuận LLM; điểm nhãn 0.5–0.8; một unknown đã được giải quyết; có bất kỳ fact hoặc cạnh `inferred` nào liên quan | "appears to", "based on naming" (bảng cách diễn đạt của profile theo ngôn ngữ) |
| `unknown` | mọi trường hợp còn lại | nêu là không xác định được từ code, liệt kê dưới Open questions |

### 3.7 Tính ổn định giữa các run

- FA-BRF-40. Id của các mục ổn định (FA-BRF-03, bước 7); một capability của run mới khớp với một capability trước đó khi Jaccard của các key entry của chúng ≥ 0.6, và khi đó giữ id, code và tên trước đó trừ khi tên đồng thuận mới thắng với độ tương đồng trung bình ≥ 0.7 (tránh đổi tên ở mỗi run).
- FA-BRF-41. Phản hồi hạ confidence ở run kế tiếp: một capability có các probe L2 thất bại (accuracy < 0.5), hoặc có cờ của người đọc trên các page của nó, trở thành `inferred` và nhận một unknown thuộc kind của nó.

### 3.8 Digest

- FA-BRF-50. Digest (≤ 1,500 token) = purpose, domain, actor, capability (tên + câu đầu tiên), business name của entity, hệ thống bên ngoài, số unknown `open`. Nó được đặt trong phần `<shared>` của mọi prompt planner và writer của mọi profile (FR-GEN-42, FR-GEN-71). Khi digest vượt giới hạn, các capability bị cắt theo số entry tăng dần.

---

## 4. Functional model (S5c)

Được code suy ra từ fact và Brief; lưu dưới dạng fact của pack `core`: `fn.use_case`, `fn.rule`, `fn.state_machine`, `fn.permission_matrix`, `fn.screen_spec`, `fn.test_scenario`.

### 4.1 Use case

- FA-UC-01. Ứng viên từ các entry:

| Entry | Use case |
|---|---|
| write entry từ một UI action | một use case **command** cho mỗi handler (nhiều action gọi cùng một handler trở thành các trigger của một use case) |
| các action chỉ đọc của một screen (tìm kiếm, lọc, sắp xếp, phân trang, mở chi tiết) | một use case **query** cho mỗi screen ("View/Search <entity>") |
| create và update qua cùng một form | hai use case (rule khác nhau) |
| endpoint không có UI caller | một use case, actor = system client |
| job theo lịch / message consumer / ISR hoặc task | một use case, actor = timer / hệ thống sinh message / device |

- FA-UC-02. Id `UC-<capability code>-<nn>`, được đánh số theo qualified name của handler trong capability; một bảng alias giữ id của một handler qua các run.
- FA-UC-03. Các trường do code tính:

| Trường | Quy tắc |
|---|---|
| `actors` | các subject của `auth.permission` trên action, screen, endpoint hoặc handler của nó (permission cấp class áp dụng cho các method); không có → "Any authenticated user" khi tồn tại fact về authentication filter toàn cục, nếu không thì "User (not determined)" |
| `trigger` | screen + nhãn action (hoặc endpoint, biểu thức cron, topic, interrupt) |
| `inputs` | các fact `ui.field` của form mà action submit; với endpoint là các field của request DTO |
| `preconditions` | (1) permission; (2) screen đi tới được: đường điều hướng ngắn nhất từ một menu hoặc root route (BFS trên `ui.navigation`); (3) trạng thái: các giá trị `from` của các transition trong reach, và các guard có subject gồm một field status; (4) `ui.enable_condition` của action |
| `main_flow` | FA-UC-04 |
| `exceptions` | FA-UC-05 |
| `postconditions` | write effect, state transition, `notify.send`, message được sinh ra, call tới hệ thống bên ngoài với method không phải GET |
| `rules` | id của các fact `fn.rule` có fact nguồn nằm trong reach |
| `confidence` | `confirmed` khi mọi bước đến từ các fact và cạnh `exact`; `inferred` khi có bất kỳ cái nào là `inferred`; một unknown `truncated_flow` thêm ghi chú "flow may be incomplete" |

- FA-UC-04. Main flow theo một ngữ pháp bước cố định. Code duyệt reach từ handler theo thứ tự depth-first, thăm các call theo thứ tự dòng nguồn, và phát ra một bước cho mỗi sự kiện đáng kể; mọi call khác bị bỏ qua:

| # | Loại bước | Được phát ra cho | Slot |
|---|---|---|---|
| 1 | `actor_action` | trigger | actor, nhãn action, screen, inputs |
| 2 | `validate_input` | `rule.validation` ở layer `ui` hoặc `api` trên các input | id rule |
| 3 | `check` | một `rule.guard` trên đường thành công (flow tiếp tục khi nó không kích hoạt) | key guard, subjects |
| 4 | `read` | `data.effect` read của một entity không phải entity chính | entity |
| 5 | `calculate` | `rule.calculation` | target, id rule |
| 6 | `write` | `data.effect` create/update/delete | entity, op |
| 7 | `transition` | `rule.state_transition` | entity, from, to |
| 8 | `notify` / `publish` / `call_external` | `notify.send` / `messaging.producer` / contract được tiêu thụ | channel hoặc topic hoặc system |
| 9 | `result` | điều hướng sau khi thành công và một `ui.message` có severity `success` hoặc `info` | screen đích, message |

  Các bước liền kề cùng loại được gộp (một bước `write` cho order và order item). Tối đa 12 bước; vượt quá thì các bước `check` được gộp thành một bước "System checks N conditions (see rules)". Mỗi bước giữ các khoảng bằng chứng và key fact nguồn của nó.
- FA-UC-05. Exception: một cho mỗi `rule.guard` và mỗi `rule.validation` có message trong reach; một cho việc bị từ chối permission khi tồn tại `auth.permission`; một cho mỗi khối `catch` hoặc client error handler hiển thị một `ui.message` có severity `error`. Mỗi exception có `condition` (guard hoặc rule), `outcome` (văn bản message, redirect, mã lỗi) và "no data is changed" khi guard đứng trước mọi bước write. Các validation trên cùng một field được gộp. Tối đa 15 mỗi use case; phần còn lại là một số đếm kèm link tới catalogue rule.
- FA-UC-06. Diễn đạt (LLM, một call mỗi use case, đầu vào ≤ 4,000 token, đầu ra ≤ 1,000). Đầu vào: digest của Brief, JSON của use case với các bước và exception được đánh số, nhãn của mọi slot, và với mỗi `check`/exception là văn bản điều kiện kèm ±5 dòng nguồn. Đầu ra JSON: `title` (động từ + đối tượng), `goal` (một câu), và một câu cho mỗi id bước và id exception, theo `wiki.language`, bằng ngôn từ nghiệp vụ, không có identifier.
- FA-UC-07. Khóa bước (code): đầu ra phải chứa đúng các id bước và exception đã cho, mỗi id một lần, theo đúng thứ tự đã cho. Một id thiếu, thừa hoặc sai thứ tự làm cả đầu ra bị từ chối; sau một lần retry, page dùng các câu template do code dựng từ các slot (template theo ngôn ngữ cho mỗi loại bước). LLM không bao giờ thêm, bớt hay đổi thứ tự hành vi.
- FA-UC-08. Kiểm tra slot (code): số, văn bản message được trích dẫn, tên trạng thái và tên role trong một câu phải là của các slot của bước đó; một câu không đạt được thay bằng câu template của nó.

### 4.2 Screen specification

- FA-SCR-01. Một `fn.screen_spec` cho mỗi `ui.screen`, do code dựng: purpose (LLM, một câu từ title, nhãn, entry); bảng field (nhãn, loại control, required, id rule, default, thuộc tính entity gắn kèm với business name của nó); bảng action (nhãn, id use case, điều kiện enable); điều hướng vào và ra; các message mà screen có thể hiển thị; wireframe (FR-FACT-31) khi có fact layout.

### 4.3 Business rule

- FA-RUL-01. `fn.rule` = `rule.validation`, `rule.guard`, `rule.state_transition`, `rule.calculation` đã gộp. Key gộp: validation theo `(target, constraint)` đã chuẩn hóa xuyên các layer, trong đó một field UI, thuộc tính DTO của nó, thuộc tính entity và cột là một target (chuỗi binding của FA-LBL-03); guard theo văn bản điều kiện đã chuẩn hóa + message; transition theo `(entity, field, from, to)`.
- FA-RUL-02. Một validation đã gộp ghi `enforced_at[]` (các layer). Các giá trị khác nhau cho cùng một constraint ở các layer khác nhau (độ dài tối đa ở UI là 50, độ dài cột là 30), hoặc một rule có ở UI mà không có ở layer server nào, tạo một unknown `rule_inconsistency` và một cờ "Inconsistency" trong catalogue.
- FA-RUL-03. Id `BR-<capability code>-<nn>`; capability là của entity của target, hoặc `GEN` khi rule thuộc về nhiều capability.
- FA-RUL-04. Phát biểu. Các constraint chuẩn dùng template theo ngôn ngữ do code điền ("<label> is required", "<label> must be at most {value} characters"). Guard và calculation được LLM diễn đạt theo batch 20, mỗi cái kèm văn bản điều kiện, ±5 dòng nguồn, nhãn của subject và message; đầu ra một câu cho mỗi id rule; kiểm tra slot của FA-UC-08 được áp dụng; một câu bị từ chối rơi về "Condition: `<condition_text>`" hiển thị ở cột truy vết.
- FA-RUL-05. Lớp của rule: `validation`, `authorization` (guard có subject là role hoặc người dùng hiện tại), `state`, `calculation`, `integrity` (chỉ layer `db`).

### 4.4 Vòng đời entity

- FA-STM-01. Một `fn.state_machine` cho mỗi (entity, field status): state = mọi giá trị của enum (hoặc mọi literal đã thấy); transition từ `rule.state_transition`, mỗi cái được gắn nhãn bằng các title use case thực hiện nó; state khởi đầu = default của field, phép gán trong constructor hoặc default của cột; state cuối = các state không có transition đi ra.
- FA-STM-02. Được code render thành `stateDiagram-v2`; một transition không có `from` được vẽ từ một pseudo-state `[any]`; các giá trị không có transition đi vào được liệt kê dưới "No transition found in code".

### 4.5 Permission matrix

- FA-PRM-01. `fn.permission_matrix`: hàng = role, cột = use case nhóm theo capability; một ô là "allowed" khi một `auth.permission` cấp role đó trên action, screen, endpoint hoặc handler của use case. Permission cấp screen và cấp class được kế thừa xuống dưới. Một ô được đánh dấu "UI only" khi việc cấp hoặc giới hạn chỉ tồn tại ở layer `ui` (`ui_only_permission`).
- FA-PRM-02. Khi không có fact `auth.*` nào, ma trận được thay bằng câu "No role restriction found in code".

### 4.6 Test scenario

- FA-TST-01. `fn.test_scenario` cho mỗi use case, do code sinh:

| Id | Scenario | Kết quả mong đợi |
|---|---|---|
| `TS-<UC>-01` | main flow | postcondition và message thành công |
| một cho mỗi exception | điều kiện xảy ra | outcome; không có thay đổi dữ liệu khi guard đứng trước các write |
| bộ biên cho mỗi validation số hoặc độ dài | các giá trị `min−1`, `min`, `max`, `max+1` (một bảng) | bị từ chối / được chấp nhận |
| một cho mỗi role không có permission | actor thiếu permission | bị từ chối hoặc action không hiển thị |
| một cho mỗi state nằm ngoài `from` | entity ở state khác | bị từ chối với message của guard |

  Tối đa 30 mỗi use case (một bộ biên tính là một).
- FA-TST-02. Độ phủ hiện có: các fact `test.case` có target giao với handler hoặc reach của use case được liệt kê. Một scenario là "likely covered" khi các từ trong tên của một test được liệt kê trùng với các từ điều kiện hoặc message của scenario với Jaccard ≥ 0.5, nếu không là "no matching test found". Page nêu rằng độ phủ được ước lượng từ tên.
- FA-TST-03. Title và các bước của scenario dùng cùng các template theo ngôn ngữ như FA-UC-07; không cần call LLM.

---

## 5. Profile `functional@1`

- FA-PRF-01. Được bật cho mỗi workspace bằng `wiki.profiles: [wiki, functional]` (mặc định `[wiki]`). Các profile dùng chung kết quả S1–S5c; planning, writing, validation, publishing và evaluation chạy theo từng profile; page được lưu cùng profile của nó và mỗi profile có cây và phạm vi publication pointer riêng.
- FA-PRF-02. Các loại document:

| # | Document | Phạm vi | Page key | Dựng từ | LLM viết |
|---|---|---|---|---|---|
| 1 | System Overview | repo | `fn-overview` | Brief | phần tường thuật từ digest |
| 2 | Actors and Permissions | repo | `fn-actors` | actor, permission matrix | một đoạn cho mỗi actor |
| 3 | Feature | capability | `fn-feature--<cap id>` | capability, các use case, screen, entity của nó | mô tả, cách các phần khớp nhau |
| 4 | Use Case | use case command | `fn-uc--<uc id>` | `fn.use_case` | đầu ra của FA-UC-06, không gì khác |
| 5 | Screen Specification | screen | `fn-screen--<screen key>` | `fn.screen_spec` | purpose và ghi chú sử dụng |
| 6 | Business Rules Catalogue | capability | `fn-rules--<cap id>` | `fn.rule` | không có (các phát biểu đã được diễn đạt) |
| 7 | Entity Lifecycle | entity có state machine | `fn-lifecycle--<entity>` | `fn.state_machine` | một đoạn cho mỗi state |
| 8 | Jobs, Notifications and Integrations | repo | `fn-background` | job, consumer, `notify.send`, hệ thống bên ngoài | mô tả nghiệp vụ của từng cái |
| 9 | Test Scenarios | capability | `fn-tests--<cap id>` | `fn.test_scenario` | không có |
| 10 | Business Glossary | repo | `fn-glossary` | glossary của Brief, thing label | không gì ngoài FA-BRF-15 |
| 11 | Open Questions | repo | `fn-open-questions` | unknown | không có |

- FA-PRF-03. Depth. `comprehensive`: một page cho mỗi use case command (tối đa `functional.max_use_case_pages`, 150; vượt quá thì các use case có ít bước nhất giữ làm section của page Feature của chúng), một page cho mỗi screen (tối đa 80, sau đó nhóm theo capability). `concise`: use case và screen là các section của page Feature; không có page riêng. Use case query luôn là một bảng trên page Feature. `functional.max_pages` (250) giới hạn trên của profile.
- FA-PRF-04. Outline (H2 bắt buộc):
  - Use Case: Summary (id, goal, actors, trigger, confidence) · Preconditions · Main Flow · Alternative and Exception Flows · Postconditions · Business Rules · Screens · Test Scenarios (link) · Open Questions (khi có) · Traceability.
  - Screen Specification: Purpose · Layout (wireframe khi có) · Fields · Actions · Navigation · Messages · Traceability.
  - Feature: What it is for · Who uses it · Use Cases (bảng) · Screens (bảng) · Data · Rules (link) · Open Questions.
- FA-PRF-05. Quy tắc viết, bổ sung cho FR-GEN-40:
  1. Ngôn từ nghiệp vụ; phần thân không có identifier của code, đường dẫn file hay tên framework. Chúng chỉ xuất hiện trong section **Traceability**, dưới dạng bảng `item → code location` có citation.
  2. Mỗi đoạn, dòng bảng và bước vẫn có bằng chứng; publisher render citation của profile này thành các link "Evidence" thu gọn.
  3. Cách diễn đạt theo confidence (§3.6); mọi page có nội dung `inferred` hoặc `unknown` hiển thị một ghi chú confidence ở đầu.
  4. Hành vi chỉ đến từ functional model: writer không thêm bước, rule, role hay state (FA-UC-07 cho use case; với các page khác, validation xóa các câu nêu role, state, id rule hay id use case không có trong context của page).
- FA-PRF-06. Check rò rỉ code (validation): ngoài Traceability, một token bằng tên symbol của graph ở dạng camel case, snake case hoặc dạng dấu chấm (≥ 2 phần), hoặc một path của snapshot, là rò rỉ; câu đó đi vào repair theo section một lần, rồi token bị thay bằng nhãn nghiệp vụ hàng đầu của nó.
- FA-PRF-07. Repo không có UI (service, embedded): document 5 (Screen Specification) bị bỏ qua; use case đến từ endpoint, job, consumer, ISR và task với actor là system, timer hoặc device; "screen" trong outline được thay bằng "interface".
- FA-PRF-08. Context cho các page này chủ yếu là các bản ghi có cấu trúc, không phải code. Đoạn trích code chỉ được đưa vào cho các điều kiện cần diễn đạt (±5 dòng). Chi phí điển hình cho mỗi repo có 40 screen và 120 use case: ~120 call use case (≤ 4K vào, ≤ 1K ra), ~10 batch rule, ~60 call page; khoảng 40–80% số token của wiki developer cho cùng repo.

---

## 6. Bổ sung cho evaluation

- FA-EVAL-01. Các check coverage L0 của profile (như check của pack, `each_mentioned_in`): mọi `ui.screen` nằm trong một page Screen Specification hoặc Feature; mọi write entry nằm trong một use case; mọi `fn.rule` nằm trong một catalogue; mọi `auth.role` nằm trên page Actors; mọi `rule.state_transition` nằm trong một lifecycle; mọi unknown `open` nằm trên page Open Questions.
- FA-EVAL-02. L1 bằng code (FR-EVAL-10): "role R can do U" đối chiếu với ma trận; "status goes from A to B" đối chiếu với các transition; "field F is required / at most N" đối chiếu với `fn.rule`; "message M is shown" đối chiếu với văn bản `ui.message`.
- FA-EVAL-03. Template probe L2 (trả lời từ fact): "Which roles can {use case}?" · "What happens when {exception condition}?" → văn bản message · "Which states can {entity} move to from {state}?" · "Which screen is used to {use case}?" · "Is {field} required on {screen}?" · "What does {abbreviation} mean?".
- FA-EVAL-04. Các chỉ số Brief trong run report: số mục theo confidence, `removed_sentences`, unknown được nêu / đã giải quyết / còn mở theo kind, tỷ lệ đồng thuận khi đặt tên, tỷ lệ use case có ghi chú `truncated_flow`, tỷ lệ câu bị thay bằng template (FA-UC-07/08).

---

## 7. Settings, dữ liệu, job, kiểm thử chấp nhận

**Settings** (workspace): `wiki.profiles` (string[], mặc định `["wiki"]`), `brief.consensus_votes` (3; 1–5, lẻ), `brief.max_questions` (20; 0–50), `brief.review` (`off | on`, mặc định `off`), `functional.max_use_case_pages` (150), `functional.max_pages` (250).

**Dữ liệu.** `brief(run_id, repo_id, body JSONB, digest TEXT, stats JSONB, PRIMARY KEY(run_id, repo_id))`; `brief_alias(repo_id, item_kind, item_id, member_keys JSONB, name, last_run_id)`; `brief_question(id, repo_id, kind, subject, question, impact, status, answer, evidence JSONB, answered_by, run_id)`. Functional model dùng bảng `fact` (các kind `fn.*`, `biz.label`). `wiki_page` có thêm `profile` trong key.

**Job.** `repo.facts` (+S3b) → `run.link` (+S4b) → `repo.summarize` → `repo.rollup` → `repo.brief` (llm, timeout 30 phút) → `repo.functional` (llm, 30 phút; chỉ với profile `functional`) → `repo.plan` theo từng profile → các page. Mọi call của một bước chạy song song trong `parallel_requests`.

**API.** `GET /api/workspaces/{ws}/repos/{repo}/brief` (bản ghi), `GET …/brief/questions` (exception queue), `POST …/brief/questions/{id}/answer` (admin workspace; được lưu làm guidance).

**Kiểm thử chấp nhận** (giai đoạn P1d):

| ID | Kiểm thử |
|---|---|
| AC-70 | Labels: button "Duyệt đơn" trong fixture gắn với một action gán operation label đó cho handler của endpoint và method của service trên flow của nó; một helper được 6 action tới chỉ giữ nhãn identifier của nó |
| AC-71 | Kiểm chứng Brief: một câu của vote "uses Kafka [E2]" mà không có fact messaging nào bị xóa và được đếm |
| AC-72 | Đồng thuận: ba tên không liên quan từ LLM giả cho tên fallback và một unknown `capability_naming`; hai vote khớp nhau cho tên của chúng |
| AC-73 | Tự giải quyết: một `unresolved_contract` trên `${payment.url}` được giải quyết từ file compose với một quote đã kiểm chứng; một câu trả lời có quote không nằm trong các đoạn trích vẫn `open` |
| AC-74 | Use case: fixture "approve order" cho ra actor `MANAGER`, precondition status `PENDING`, các bước check stock → update order → transition `PENDING→APPROVED` → notify, exception "insufficient stock" kèm message của nó, postcondition |
| AC-75 | Khóa bước: một đầu ra LLM có thêm một bước bị từ chối; sau retry page dùng các câu template; các bước và thứ tự bằng với model |
| AC-76 | Rule: một rule `required` ở UI, API và DB gộp thành một rule có ba layer; độ dài tối đa UI 50 so với độ dài cột 30 được gắn cờ là inconsistency |
| AC-77 | Lifecycle: các cạnh của diagram bằng các fact transition; một giá trị enum không có transition đi vào được liệt kê |
| AC-78 | Permission: ma trận bằng các fact `auth.permission`; một button bị ẩn theo role mà endpoint của nó không có permission được đánh dấu "UI only" |
| AC-79 | Test scenario: các scenario main, theo từng exception, biên, role và state được sinh ra; một test hiện có tên `shouldRejectWhenStockEmpty` đánh dấu scenario khớp là "likely covered" |
| AC-80 | Rò rỉ code: một câu ở phần thân chứa `OrderService.approve` được repair hoặc thay bằng nhãn nghiệp vụ; Traceability giữ nguyên identifier |
| AC-81 | Một fixture chỉ có backend cho ra use case từ endpoint và một job theo lịch với actor system và timer và không có page Screen |
| AC-82 | Bật `functional` trên một repo đã xử lý cho `wiki` thêm 0 call summarizer cho file và dùng lại Brief |
| AC-83 | Hai run với cùng đầu vào và một LLM xác định cho id Brief, id use case và id rule giống hệt nhau; đổi tên một entry vẫn giữ id capability |

---

## Phụ lục A. Thử nghiệm trên deepwiki-open

**Mục tiêu.** Kiểm tra các phần rủi ro nhất của §2–§5 trên một code base thật với chi phí thấp, trước khi module tồn tại:

| # | Giả thuyết | Đo bằng |
|---|---|---|
| H1 | Evidence gating + đồng thuận cho một Brief đúng mà không cần người | precision/recall của capability so với danh sách golden; số câu không có grounding bị xóa |
| H2 | Ngữ pháp use case cùng khóa bước cho các page use case mà BA đọc được và khớp với code | độ chính xác của bước và exception so với các use case golden; tỷ lệ fallback sang template |
| H3 | Các bước vừa với một context nhỏ | prompt và đầu ra lớn nhất theo token mỗi bước; số call mỗi file và mỗi use case |

**Những gì deepwiki-open thiếu và phần thay thế chỉ dùng cho thử nghiệm.**

| Module cần | deepwiki-open có | Thay thế |
|---|---|---|
| Code graph (calls) | không có | trích xuất theo từng file: một call LLM cho mỗi file nguồn trả về các hàm kèm khoảng dòng và tên chúng gọi; call được giải quyết theo tên duy nhất trong repo (tên mơ hồ bị bỏ) |
| Extractor của pack cho fact §1 | không có | cùng call theo từng file cũng trả về các fact §1 dưới dạng JSON kèm `{start, end, quote}`; code chỉ giữ một fact khi quote của nó xuất hiện (đã chuẩn hóa khoảng trắng) trong file nằm trong `start−3 … end+3` (quote grounding). File i18n, tên test và bảng route được parse bằng code thuần khi đơn giản |
| Linker, flow | không có | BFS trên các call đã giải quyết từ mỗi entry, độ sâu ≤ 6 |
| Summary | không có | call theo từng file cũng trả về `purpose` (dạng của FR-GEN-10); component = thư mục |
| Queue, PostgreSQL | task registry trong bộ nhớ | kết quả được giữ trong JSON cache wiki hiện có cạnh các page (`brief`, `functional_model`) |

**Phạm vi.** Loại wiki mới `functional` cạnh `comprehensive` / `concise` trong request wiki task. Package mới `api/services/wiki/understanding/` gồm: trích xuất signal (call theo từng file + quote grounding), lan truyền nhãn (§2), Brief (§3.2–3.6, giải quyết unknown giới hạn ở `unresolved_contract`, `component_purpose`, `capability_naming`), functional model (§4.1, 4.3, 4.4, 4.5, 4.6), sinh page functional (§5 các document 1, 3, 4, 6, 7, 9, 11) dựng từ model không dùng RAG, có khóa bước và kiểm tra slot. Các trạng thái task thêm `UNDERSTANDING` trước `DETERMINING_STRUCTURE`; với loại `functional`, cấu trúc được code dựng từ model. Các loại hiện có vẫn hoạt động không đổi.

**Ngoài phạm vi của thử nghiệm:** PostgreSQL, OpenSearch, pack, redaction, queue, judging L1, tính ổn định giữa các run, wireframe của Screen Specification.

**Repo test.** (1) Một ứng dụng fixture viết cho bài test (khoảng 20 file: UI kiểu Angular có file i18n, backend kiểu Spring, một SQL migration, unit test) hiện thực "create order" và "approve order" với role, một stock guard, các status transition và một notification, cùng một file golden liệt kê các capability, use case, bước, exception, rule và transition mong đợi. (2) Chính deepwiki-open (UI Next.js + FastAPI), làm repo thật không có file golden, do một người đọc.

**Kiểm tra.** Unit test với LLM giả xác định cho AC-70, 71, 72, 73, 74, 75, 76, 77, 78, 79, 80, 83 ở quy mô thử nghiệm. Một lần chạy end-to-end trên fixture với model generator đã cấu hình, báo cáo các số đo H1–H3 và đầu ra page. Kỳ vọng: recall và precision của capability ≥ 0.8 trên fixture; mọi bước và exception golden đều có mặt; không có câu nào trên page thiếu bằng chứng; prompt lớn nhất ≤ 8K token.

**Ràng buộc.** Bản clone cục bộ có các thay đổi chưa commit của người dùng (`api/chat/_stream.py`, `api/clients/anthropic.py`, `api/config/embedder.json`, `api/config/generator.json`, `api/rag/pipeline.py`, `tests/test_token_budget_embeddings.py`): chúng không được hoàn tác hay ghi đè, và không commit gì trong bản clone đó.
