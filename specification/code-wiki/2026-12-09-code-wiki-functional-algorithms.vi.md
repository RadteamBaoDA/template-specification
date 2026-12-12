# Tài liệu đi kèm — Code Wiki: Thuật toán System Brief và wiki functional

| Trường | Giá trị |
|---|---|
| Mã tài liệu | SPEC-CWIKI-001-FA |
| Phiên bản | 1.4, đồng bộ với SPEC-CWIKI-001 v1.6 (2026-12-11). Ghi chú thay đổi 1.4, vòng cuối (kiểm định vòng 14 và đợt X11: FA-RUL-26 giữ qualifier, FA-RUL-27 dạng try/except-raises, bước kiểm tra điều kiện của FA-UC-38 nêu tên rule; Q-FA-11 được giải quyết một phần, BR-GOA-91 đã giải quyết, thêm Q-FA-16, cập nhật Q-FA-10 và FA-RUL-23; AC-178..AC-180; dòng vòng 14 trong Phụ lục A.4). Ghi chú thay đổi 1.4, kết thúc (kiểm định vòng 13 và các đợt X9, X10, X10b, Z1, Z2: FA-RUL-17 thu hẹp về tra cứu entity và đóng Q-FA-14; FA-RUL-21 điều kiện error code trên guard không bị remap đóng Q-FA-15; FA-RUL-22 "given"/"supplied" theo từng operand; FA-RUL-23 điều kiện từng phần; FA-RUL-24 code span và escape; FA-RUL-25 id fact riêng cho các rule có cùng một key và nội dung khác nhau; AC-167..AC-172; dòng vòng 13 và slice 23 đến 26 trong Phụ lục A.4, nêu rằng nhánh functional đã đóng). Ghi chú thay đổi 1.4 (kiểm định vòng bảy đến mười hai, Phụ lục A.4; các đợt X1 đến X8; các bổ sung cuối là nguồn của điều kiện của một dòng (FA-RUL-19), rule phụ thuộc state chỉ khớp theo văn bản code (FA-STM-10), cắt lead-in (FA-RUL-20), AC-151..AC-153, Q-FA-14 và Q-FA-15, và các dòng cho vòng 11 và 12; các dấu `(unverified)` của FA-SCR-07, FA-RUL-17 và FA-RUL-19 được bỏ vì vòng 11 và 12 đã đọc đầu ra của chúng): kiểm tra trên dữ liệu được lưu và dòng bị pre-empt (FA-UC-28, FA-UC-29); status của dòng exception, dòng redirect, template write (FA-UC-30..32); fresh identity, dominance và dead guard (FA-UC-33, FA-UC-34, D-39); remap theo từng use case và văn bản hiển thị gắn qua trigger component (FA-UC-35, FA-UC-36); cận kích thước schema (FA-UC-37); navigation sniffer, control wrapper, cực của enable condition, nguồn gốc operand, provenance được lưu (FA-SIG-12..16); gộp rule, owner key của Field Limits, nguồn gốc operand trong phát biểu, mệnh đề restated và dedupe, dòng nhiều rule (FA-RUL-15..19); ô Enabled/Disabled (FA-SCR-07); state của lifecycle, thứ tự và from-state (FA-STM-08, FA-STM-09); bổ sung test scenario (FA-TST-04); trình bày và escape của dòng biên (FA-PRF-15, FA-PRF-16); AC-116..AC-133; D-39 và D-40; Q-FA-1 được cập nhật, thêm Q-FA-10..13. Ghi chú thay đổi 1.3 (kiểm định vòng sáu và yêu cầu về mock screen, Phụ lục A.3): guard do code tìm thấy và loại control của form field (FA-SIG-10, FA-SIG-11); reachability theo từng entry thay cho internal check (FA-UC-21 bị rút, FA-UC-22); actor của use case, văn bản hiển thị cho người dùng, kết quả do route trả về, chiều của bước check, giới hạn exception (FA-UC-23..27); phát biểu calculation do code dựng và batch tính theo token (FA-RUL-13, FA-RUL-14); mock screen (FA-SCR-02..06); diagram do code dựng (§4.7, FA-DGM-01..08); độ phủ không có phát biểu về sự vắng mặt (FA-TST-02); outline page có diagram, bớt văn xuôi, escape văn bản của repository (FA-PRF-04, FA-PRF-12..14); AC-100..AC-115; Q-FA-1 và Q-FA-6 được cập nhật, thêm Q-FA-7..9. Ghi chú thay đổi 1.2 (kết quả các lần chạy trên repo thật, Phụ lục A.2): giải quyết call theo import và type use (§0, FA-SIG-05..09); nhãn từ catalogue có namespace (FA-LBL-06..08); use case từ client call, trigger tương thích động từ, capability và goal của use case, effect có điều kiện, bước check, error handler dùng chung, không có phát biểu về sự vắng mặt (FA-UC-09..21); quyền sở hữu rule và cách diễn đạt do code dựng (FA-RUL-06..12); lifecycle từ enumeration và phép gán tự do (FA-STM-03..07); hiển thị citation và một cây wiki (FA-PRF-09..11); đồng thuận tên lỏng hơn và route prefix (FA-BRF-03, FA-BRF-12); AC-84..AC-99; quyết định đề xuất cho spec chính nằm ở §8. Ghi chú thay đổi 1.1: xếp hạng nhãn theo tier và score (FA-LBL-05); đánh số use case, guard trạng thái, thứ tự sự kiện trên cùng một dòng, phạm vi exception (FA-UC-02, 04, 05); đánh số và lớp của rule (FA-RUL-03, 05); thước đo độ phủ test (FA-TST-02); các quy tắc chỉ dùng cho thử nghiệm (Phụ lục A). Bản dịch tiếng Việt; bản tiếng Anh 2026-12-09-code-wiki-functional-algorithms.en.md có hiệu lực khi mâu thuẫn |
| Đối tượng | Các agent triển khai và kỹ sư |
| Có hiệu lực cho | SPEC-CWIKI-001 §8 (profile functional@1), §9 các bước S3b, S4b, S5b, S5c |
| Đọc cùng | 2026-12-09-code-wiki-design.en.md (spec chính), 2026-12-09-code-wiki-skill-packs.en.md (pack, các kind fact) |

---

## 0. Mục đích, đầu vào, thuật ngữ

**Mục đích.** Hai bổ sung cho pipeline chính, đều chỉ làm việc từ code, không có người bảo trì:

1. **System Brief** (S5b): một mô hình có bằng chứng của hệ thống — actor, capability, entity, hệ thống bên ngoài, flow chính, câu hỏi còn mở — được dựng trước khi lên kế hoạch bất kỳ page nào. Mọi call LLM về sau đều thấy digest của nó.
2. **Wiki functional** (profile functional@1): các page cho PM, PO, BA và tester theo chuỗi **UI → use case → hành vi**: screen, use case, business rule, vòng đời entity, permission, test scenario.

**Quy tắc thiết kế cho cả hai.** Cấu trúc do code quyết định từ fact; LLM chỉ đặt tên và diễn đạt những gì code đã chọn, và code kiểm chứng những gì LLM trả về. Không bao giờ cần con người và con người không bao giờ chặn một run (D-34).

**Đầu vào** (tất cả đã có sau S1–S5 của spec chính): graph (g_node, g_edge), fact (tài liệu đi kèm §3), link và fact flow (FR-FACT-40..42), component, summary (FR-GEN-10..14), guidance trong settings.

**Thuật ngữ.**

| Thuật ngữ | Nghĩa |
|---|---|
| Entry | điểm mà một actor bắt đầu một hành vi: một ui.action có handler, một endpoint được cung cấp mà không UI nào của workspace gọi, một job theo lịch, một message consumer, một ISR hoặc task, một lệnh CLI |
| Reach của một entry | các hàm có thể đi tới từ handler của nó qua các cạnh calls có confidence ≥ inferred, độ sâu ≤ flows.max_depth (6) |
| Effect | điều một hàm làm với dữ liệu được lưu hoặc với bên ngoài: data.effect, notify.send, messaging.producer, contract được tiêu thụ |
| Write entry | một entry mà reach của nó có một effect với op ∈ {create, update, delete}, một notify.send, một message được sinh ra, hoặc một contract được tiêu thụ không phải GET |
| Capability | một nhóm entry phục vụ một mảng nghiệp vụ (ví dụ quản lý đơn hàng) |
| Client call entry | một hàm UI gửi request tới một contract được cung cấp (một hàm HTTP client như createTask() gọi POST /tasks) và không được gắn với một ui.action bằng một fact (FA-UC-09) |
| Type use | một hàm nêu tên một class trong signature hoặc thân hàm (kiểu tham số, lời gọi constructor, annotation); các fact validation của class đó khi đó thuộc về hàm này (FA-SIG-06) |
| Walk | việc thăm có thứ tự reach của một entry, dùng để dựng main flow của nó (FA-UC-04) |
| Confidence | confirmed, inferred, unknown (§3.6) |

Các bước pipeline mới và nơi chúng chạy:

| Bước | Job | LLM | Đầu ra |
|---|---|---|---|
| S3b Signals | bên trong repo.facts | – | các kind fact mới (§1) |
| S4b Labels | bên trong run.link | – | fact biz.label (§2) |
| S5b Brief | repo.brief (sau repo.rollup) | role summarizer | bản ghi brief (§3) |
| S5c Functional model | repo.functional (sau repo.brief, chỉ khi profile functional được bật) | role summarizer | fact fn.* (§4) |
| S6–S10 | theo từng profile được bật | như spec chính | các page của mỗi profile |

---

## 1. Signals: các kind fact mới (S3b)

Tất cả do extractor của pack tạo (ts-query, graph-query, builtin:), mang bằng chứng và mang tính xác định (FR-FACT-03). Chúng là các kind lõi: pack nào cũng có thể phát ra.

| Kind | Key | Attrs | Nguồn (ví dụ) |
|---|---|---|---|
| ui.text | file:key hoặc file:line | text, lang?, key?, role (label, title, menu, button, placeholder, tooltip, message), target? (key fact của một screen, field hoặc action) | resource i18n (*.resx, messages*.properties, i18n/*.json, *.po, strings.xml, .rc STRINGTABLE); node và thuộc tính văn bản trong template (placeholder, title, aria-label, Text=, Content=, Caption); tham chiếu key ('ORDER.APPROVE' \| translate, Resources.ApproveOrder) gắn một key với target của nó |
| ui.message | node id của call hoặc throw | text hoặc key, severity (error, warning, info, success), in (node id của hàm) | message của exception được throw trong code, MessageBox.Show, các call toast/snackbar/alert, message= của validation, ModelState.AddModelError, errors.rejectValue |
| rule.validation | target#constraint | target (field, parameter hoặc thuộc tính entity), constraint (required, min, max, min_length, max_length, pattern, range, email, unique, custom), value?, message?, layer (ui, api, domain, db) | Bean Validation, DataAnnotations, FluentValidation, Angular Validators, class-validator, schema Joi/Zod/Yup, DDL và migration (NOT NULL, CHECK, UNIQUE, độ dài cột) |
| rule.guard | node id của điều kiện | condition_text (≤ 200 ký tự), negated (bool), outcome (throw, return_error, redirect, message), message?, exception_type?, in, subjects[] (các symbol trong điều kiện) | if (<cond>) throw …, if (<cond>) return <error>, Assert/require/Guard.Against…/Objects.requireNonNull; tối đa 20 mỗi hàm |
| rule.state_transition | entity.field:to@node | entity, field, from[]?, to, in, guards[] (key của rule.guard) | phép gán hoặc setter với một hằng enum hoặc literal lên field có kiểu enum hoặc có tên khớp mẫu status (status\|state\|stage\|phase, pack có thể cấu hình); cập nhật dòng SQL trên t đặt status='X' với điều kiện status='Y' |
| rule.calculation | node id | target (field của entity hoặc DTO), expression_text (≤ 200 ký tự), in | phép gán mà vế phải có phép tính số học và vế trái là field của entity/DTO; tối đa 10 mỗi hàm |
| auth.role | tên role | source (enum, constant, config, seed data) | enum và constant của role, cấu hình security, SQL seed |
| auth.permission | subject→object | subject (role, authority hoặc policy), object (key fact của screen, action, endpoint hoặc method node), source (annotation, guard, config, template), layer (ui, api) | @PreAuthorize/@Secured/@RolesAllowed, [Authorize(Roles=…)], route guard có data.roles, điều kiện trong template (*ngIf="hasRole('X')"), matcher trong cấu hình security, if (User.IsInRole(…)) btn.Visible = … |
| ui.enable_condition | screen#action | condition_text, kind (enabled, visible) | [disabled]="…", *ngIf trên một button, btn.Enabled = … |
| data.effect | function node:entity:op | entity, op (create, read, update, delete), via | các call tới method của repository/DAO/ORM theo quy tắc framework (tiền tố tên Spring Data, Add/Update/Remove của EF, method của TypeORM/Prisma/Sequelize/GORM), động từ SQL trong data.query |
| data.column | table.column | type, nullable, default?, comment? | DDL, migration, ánh xạ cột của ORM |
| notify.send | node id | channel (email, sms, push, webhook), template?, in | các call tới client mail/SMS/push |
| test.case | file:name | name, suite, kind (unit, integration, e2e), given?, when?, then?, targets[] (các function node được test gọi, hoặc các route được truy cập) | tên và display name của JUnit/xUnit/NUnit/Jest/Jasmine/Mocha/Go/pytest, scenario Gherkin, visit/goto của Cypress/Playwright |
| doc.existing | path | kind (readme, docs, openapi, changelog, adr), title, headings[] | README*, docs/**, *.md, file OpenAPI/Swagger |

Quy tắc:

- FA-SIG-01. rule.guard, rule.state_transition, rule.calculation và ui.message chỉ được trích xuất trong các hàm nằm trong reach của ít nhất một entry (giới hạn chi phí và nhiễu).
- FA-SIG-02. from của một transition được suy ra trong cùng hàm, theo thứ tự: (1) một nhánh if/switch bao quanh so sánh cùng field với các hằng → các hằng đó; (2) một guard đứng trước từ chối khi field **khác** các hằng (if (s != PENDING) throw) → các hằng đó; (3) một guard đứng trước từ chối khi field **bằng** các hằng → mọi giá trị enum trừ các hằng đó; (4) SQL WHERE field = 'Y' → Y; (5) nếu không thì from vắng mặt (trạng thái bất kỳ, được báo là unknown).
- FA-SIG-03. Fact test.case được trích xuất từ các file test dù test vẫn bị loại khỏi summary (FR-GEN-13). Tên test được tách thành các từ (camel case, snake case, should…When…, given…when…then…).
- FA-SIG-04. Văn bản doc.existing là bằng chứng có mức ưu tiên thấp nhất và không bao giờ được chép vào page như fact. Hai check của code so sánh nó với fact: endpoint trong file OpenAPI so với contract.http.provides, và tên stack trong README so với kết quả detection; khác biệt trở thành unknown doc_conflict (§3.5).
- FA-SIG-05. Call được giải quyết qua import trước mọi quy tắc theo tên. Với mỗi file, code đọc bảng import của nó (module → file của snapshot, symbol được import → file). Một call module.f() hoặc f() trên một symbol được import giải quyết thành f trong file đó với confidence exact. Khi import trỏ tới một file của snapshot không có hàm như vậy, call là unknown; nó MUST NOT rơi về một hàm cùng tên trong file đang gọi (một route handler create_task gọi public.create_task không phải là gọi chính nó). Các quy tắc theo tên chỉ áp dụng cho những call mà không import nào giải thích được, và cho tối đa inferred.
- FA-SIG-06. Type use. Với mỗi hàm, code ghi lại các class mà nó nêu tên (FA §0). Các fact rule.validation khai báo trên một class (request schema, DTO, form model) được gắn vào mọi hàm dùng class đó và thuộc sở hữu của class đó (target = Class.field). Các guard bên trong method của class được gắn theo cách tương tự chỉ với các validator method (method mà framework chạy khi khởi tạo).
- FA-SIG-07. auth.permission cũng đến từ các guard được inject vào một handler, với source: guard: một tham số dependency hoặc decorator mà callee của nó thực thi việc kiểm soát truy cập (FastAPI Depends(...) / Security(...), NestJS @UseGuards, middleware của Express hoặc Koa được liệt kê trong phần đăng ký route, method interceptor của Spring). subject = các từ trong tên của guard (require_workspace_write → "workspace write"); một guard áp dụng cho một router hoặc controller áp dụng cho các handler của nó.
- FA-SIG-08. Enumeration. data.enum được tạo cho các class enum, cho các type alias literal-union (Python Name = Literal["a", "b"], TypeScript type Name = 'a' | 'b') và cho các constraint CHECK (col IN (...)), với values[] theo thứ tự nguồn.
- FA-SIG-09. state.assign (key function node:entity.field, attrs entity, field, on_create): một phép gán vào một field trạng thái (mẫu của rule.state_transition) mà vế phải không phải hằng, ví dụ task.status = next_status hoặc status=payload.status trong một constructor (on_create: true). Nó ghi lại rằng hàm đặt trạng thái thành một giá trị mà nó nhận được; đó không phải là một transition.
- FA-SIG-10. Guard do code tìm thấy. Sau khi trích xuất, một lần quét theo dòng các file handler, service và schema thêm một fact rule.guard cho mọi `raise` (hoặc `throw`) đứng trực tiếp dưới một `if` và nằm ngoài khoảng của mọi fact rule.guard và rule.validation đã trích xuất. Thuộc tính: condition = văn bản của phép thử `if`; exception_type; message = string literal của raise, hoặc `message` (nếu không thì string đầu tiên) của hằng module mà raise nêu tên; status khi raise mang theo một status. Một raise trong validator của một schema class cho ra một fact rule.validation. Fact như vậy được dùng như fact đã trích xuất: nó chỉ đến một use case thông qua một hàm trên walk của use case đó (FA-UC-22). Giới hạn: một raise trong nhánh `else` và một raise không có `if` phía trên không được tìm thấy (Q-FA-8).
- FA-SIG-11. Loại control của một form field. Khi ui.field không có thuộc tính control, một lần quét element mang tên của field sẽ cho nó: tên tag hoặc component (input kèm type, textarea, select, checkbox, switch, radio, date picker) được ánh xạ bằng bảng control của pack. Một field không khớp giữ control "text (assumed)", và các page hiển thị từ "assumed". **(unverified: lần quét không tìm thấy field nào không có control trong slice của thử nghiệm.)**
- FA-SIG-12. Navigation sniffer. Một lần quét các file UI thêm một fact ui.navigation cho mỗi `<Link href=…>` hoặc `to=…`, `router.push(…)`, `navigate(…)` và `redirect(…)` mà đối số là một string hoặc một template literal. Một template literal cho ra path với `{param}` cho mỗi phần được thay vào. Một path đích không khớp screen nào của snapshot trở thành một node external-path, để cạnh được giữ lại. Các fact này nuôi FA-DGM-04 và reachability của FA-UC-03. **(unverified: trên slice thử nghiệm sniffer tìm thấy 3 cạnh và không cạnh nào bắt đầu từ một screen của một feature, nên diagram điều hướng không được vẽ ở đó.)**
- FA-SIG-13. Control wrapper. Loại control của FA-SIG-11 cũng được đọc từ hậu tố tên tag của một wrapper component (…Input, …Select, …Checkbox) và qua một hop import: một component cục bộ có root element được trả về là một control đã biết nhận loại của control đó. Một wrapper không giải quyết được thành control nào giữ "text (assumed)".
- FA-SIG-14. Enable condition và cực của nó. ui.enable_condition lưu prop mà biểu thức đến từ đó (`disabled` hoặc `enabled`) cạnh condition_text. Prop `disabled` được đọc cho mọi loại control, kể cả control được vẽ trong một list item (`.map(…)`), không chỉ cho button.
- FA-SIG-15. Nguồn gốc operand. Với mỗi operand của điều kiện rule.guard, code giải quyết một hop tới biểu thức đối số của caller và gắn tag nguồn gốc của nó: `payload` (một giá trị request body, query, path, header, cookie hoặc form, hoặc một model dựng từ một giá trị như vậy), `db` (kết quả của một call read, query, load hoặc get, hoặc của một lần load dòng có khóa), `other`. Tag được lưu cùng guard và được FA-UC-28 và FA-RUL-17 dùng.
- FA-SIG-16. Provenance được lưu theo các write site. Một thuộc tính hoặc key JSON được lưu có cận kích thước N khi mọi write site của nó trong snapshot (một phép gán, một key của dict literal được gán cho nó, một `append` vào nó) lấy giá trị từ một giá trị request có cận kích thước N đã được chứng minh (FA-UC-37), hoặc từ một collection có tối đa N phần tử được dựng mỗi phần tử từ một giá trị như vậy. Một write site không có chứng minh thì không cho cận. Một guard cần nhiều hơn N phần tử khi đó không thể chạm tới với mọi reader (FA-UC-22).

---

## 2. Nhãn nghiệp vụ (S4b, chỉ code)

Mục tiêu: gán cho mọi node trên một flow một tên nghiệp vụ mà không cần hỏi ai, bằng cách chuyển cách diễn đạt mà người dùng nhìn thấy dọc theo các flow.

- FA-LBL-01. Nguồn nhãn và trọng số cơ sở:

| Nguồn | Trọng số | Gắn vào |
|---|---|---|
| ui.text với role button/menu gắn với một action; role title gắn với một screen | 1.0 | action / screen |
| ui.field.label hoặc ui.text đã gắn | 1.0 | field |
| data.column.comment, comment của bảng | 0.9 | cột / entity |
| văn bản ui.message | 0.7 | guard hoặc hàm phát ra nó |
| các từ trong tên test.case | 0.6 | các target của nó |
| heading của doc.existing có các từ khớp tên node (Jaccard ≥ 0.5) | 0.4 | node |
| các từ của identifier (tách camel/snake case) | 0.3 | chính node đó (luôn có, làm fallback) |

- FA-LBL-02. Hai lớp nhãn. **Operation label** (từ action, menu item, tên test) mô tả điều được làm. **Thing label** (từ title của screen, label của field, comment của cột) mô tả một thứ là gì. Operation label gắn vào hàm, endpoint và job; thing label gắn vào entity, cột, field của DTO và screen.
- FA-LBL-03. Lan truyền dọc theo các cạnh, trọng số nhân 0.7 mỗi hop, tối đa 4 hop:
  - operation label: action → handler → link FE→BE → handler của endpoint → các hàm trên đường của flow;
  - thing label: field → (binding) → thuộc tính DTO → (cùng tên đã chuẩn hóa, hoặc phép gán của mapper) → thuộc tính entity → cột; title của screen → entity được các entry của screen dùng nhiều nhất.
- FA-LBL-04. Một node được cùng một nhãn tới qua nhiều đường nhận điểm 1 − Π(1 − wᵢ). Một hàm được operation label của hơn 5 entry khác nhau (thuộc bất kỳ loại nào, đọc hay ghi) tới là code dùng chung: nó chỉ giữ nhãn identifier của chính nó.
- FA-LBL-05. Đầu ra: một fact biz.label mỗi node, labels[] = top 3 {text, lang, class, score, origin, from[]} xếp theo tier, rồi score giảm dần, rồi text, trong đó origin là trọng số gốc của nguồn nhãn (FA-LBL-01), tier 1 là câu chữ người dùng nhìn thấy (origin ≥ 0.9: UI text, nhãn field, comment của column và table), tier 2 là phần còn lại (message, tên test, heading của doc). Nhãn đầu tiên theo thứ tự này là top business label của node. Nhãn identifier được lưu bên cạnh làm fallback và không chiếm chỗ trong 3 nhãn này. Nhờ đó một nhãn đi từ một nút bấm tới không bị tên test hay message trên cùng node đẩy ra, và trong tier 1 một nhãn đặt ngay trên node (comment của table, 0.9) vẫn đứng trước các nhãn đi tới nó (tiêu đề screen sau một hop, 0.7). Nhãn giữ nguyên ngôn ngữ nguồn; việc dịch sang wiki.language xảy ra khi Brief đặt tên cho các thứ (§3.3). Thứ tự ngôn ngữ ưu tiên khi một key có nhiều bản: wiki.language, file locale mặc định, bất kỳ.
- FA-LBL-06. Text key của catalogue có namespace. Một file catalogue nằm dưới một thư mục ngôn ngữ (locales/en-us/tasks.json) cho các key <namespace>.<flattened key>, namespace = tên file. Ngôn ngữ của một file được khớp theo primary subtag (en-us phục vụ en). Một key dùng trong code được tra theo thứ tự: (1) đúng key đó; (2) các namespace mà file dùng khai báo (useTranslations('tasks'), getTranslations, t = i18n.getFixedT(...), do code đọc) ghép với key; (3) một key duy nhất của namespace bất kỳ kết thúc bằng key được dùng. Không khớp, hoặc có nhiều hơn một khớp ở bước 3, thì giữ nhãn identifier.
- FA-LBL-07. Văn bản ui.message không bao giờ trở thành nhãn của một screen, field hay action. Một screen được gắn nhãn, theo thứ tự, bằng văn bản title của nó, route của nó, tên component của nó; một action bằng văn bản được gắn của nó, nếu không thì bằng các từ trong tên handler của nó.
- FA-LBL-08. Một thing label chỉ đến một thuộc tính DTO hoặc một thuộc tính entity thông qua một binding tới class hay entity đó (FA-LBL-03) hoặc từ chính khai báo của nó. Hai class không bao giờ dùng chung một nhãn chỉ vì tên field bằng nhau. Một field không có nhãn được đặt tên từ owner của nó và các từ của nó ("Task title").

---

## 3. System Brief (S5b)

### 3.1 Bản ghi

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

evidence chứa các key fact và/hoặc các khoảng {path, start, end}. Một mục không có evidence thì không được lưu.

### 3.2 Bộ khung (code)

- FA-BRF-01. **Actor.** Một actor human cho mỗi auth.role; nếu có screen mà không có role, một actor "User". Một actor system cho mỗi repo của workspace tiêu thụ contract của repo này, cộng "External client" khi một contract được cung cấp không có consumer nào trong workspace và không có UI caller. Một actor timer khi có fact job.scheduled. Một actor device cho mỗi embedded.peripheral phát ra một ISR.
- FA-BRF-02. **Entry.** Thu thập mọi entry (§0). Với mỗi entry: reach, effect, cờ write, các entity được chạm tới kèm trọng số (write = 2, read = 1), screen (với action), nhãn.
- FA-BRF-03. **Capability** theo cách nhóm theo entity chính:
  1. Entity chính của một entry = entity được chạm tới có trọng số cao nhất; hòa → entity có các từ nhãn trùng nhiều nhất với nhãn của entry; rồi theo thứ tự chữ cái.
  2. Entry không có entity lấy entity chính của đa số entry trên cùng screen; nếu vẫn không có, chúng được nhóm theo route prefix của chúng, nếu không thì theo component. Route prefix là các đoạn kỹ thuật đứng đầu (api, rest, v<N>) cộng thêm một đoạn nữa, và tối thiểu hai đoạn (/api/v1/tasks/{id} → /api/v1/tasks), để một API có phiên bản không rơi vào một nhóm duy nhất.
  3. Các entity liên kết bằng composition (relations có cascade hoặc khóa ngoại sở hữu, ví dụ order → order item) được gộp vào nhóm của entity sở hữu.
  4. Một nhóm có một entry được gộp vào nhóm có độ tương đồng cao nhất 0.5·J(entities) + 0.3·J(label words) + 0.2·J(components of reach) khi độ tương đồng đó ≥ 0.3; nếu không thì nó vào nhóm "Other".
  5. Một nhóm có hơn 12 write entry được tách theo screen.
  6. Từ 3 đến 25 capability mỗi repo: trên 25, các nhóm nhỏ nhất được gộp theo cùng độ tương đồng; dưới 3 thì không ép.
  7. Id của capability = hash của key entity chính của nó (hoặc tiền tố route của nó); code = 3–4 chữ cái in hoa lấy từ tên entity chính, được làm cho duy nhất.
- FA-BRF-04. **Entity** = các fact data.entity sắp theo số entry chạm tới chúng; states lấy từ enum của field status và các fact rule.state_transition.
- FA-BRF-05. **Hệ thống bên ngoài** = các contract được tiêu thụ không có provider trong workspace, nhóm theo config key của base-URL hoặc theo host; data store từ cấu hình datasource; broker từ các fact messaging; mail/SMS từ notify.send. Tên = host, config key hoặc tên broker.
- FA-BRF-06. **Key flow** = với mỗi capability, top 3 fact flow theo (write entry trước, điểm nhãn, độ dài đường đi).
- FA-BRF-07. deployment_units và stack được chép từ các build unit, entry point và preset.

### 3.3 Đặt tên (LLM, có đồng thuận)

- FA-BRF-10. Một call cho mỗi capability, mỗi vote. Đầu vào, được đánh số để model có thể tham chiếu các mục: [E1…En] = các entry của nó kèm nhãn, các entity của nó kèm nhãn, tối đa 20 ui.text của các screen của nó, tối đa 10 tên test nhắm tới nó, purpose của các component chính của nó, các heading doc.existing khớp. Đầu ra JSON: name (≤ 60 ký tự, theo wiki.language), description (≤ 400 ký tự; mỗi câu kết thúc bằng ít nhất một tham chiếu [En]), actors[] (id lấy từ danh sách đã cho).
- FA-BRF-11. brief.consensus_votes (3) vote cho mỗi capability ở temperature 0.2, mỗi vote với danh sách bằng chứng được xoay đi một phần ba và một trong ba cách diễn đạt prompt cố định.
- FA-BRF-12. Đồng thuận do code thực hiện:
  - name: Jaccard theo tập từ giữa từng cặp vote; vote có độ tương đồng trung bình cao nhất (medoid) thắng khi mức trung bình đó ≥ 0.4. Dưới 0.4, khi medoid có chung ít nhất một content word với một vote khác, tên của nó được giữ với confidence inferred và một unknown capability_naming được ghi nhận; khi không có hai vote nào chung một từ, tên rơi về thing label hàng đầu của entity chính, cùng với unknown đó.
  - description: description của vote medoid. Một câu chỉ được giữ nếu có tham chiếu hợp lệ. Nó là confirmed khi mọi mục được tham chiếu đều là fact exact và ít nhất một vote khác có một câu cite một trong cùng các mục đó; nếu không là inferred.
  - actors: các id được ≥ 2 vote nêu; cộng mọi actor mà code tìm thấy qua auth.permission.
- FA-BRF-13. Entity: 15 entity mỗi call, đầu ra business_name và một description một câu có tham chiếu; business_name = giá trị được ≥ 2 vote đưa ra sau khi chuẩn hóa (hoa/thường, dấu, số nhiều), nếu không thì thing label hàng đầu.
- FA-BRF-14. Purpose và domain: một call mỗi vote từ tên và description của các capability, summary repo, guidance.notes và các heading doc khớp; cùng quy tắc medoid; các câu phải tham chiếu tới capability hoặc fact.
- FA-BRF-15. Glossary. Ứng viên: các chữ viết tắt và token ngắn (≤ 4 chữ cái, hoặc toàn chữ hoa) xuất hiện trong ≥ 5 identifier trên ≥ 2 file, cộng các thuật ngữ glossary của người dùng và pack. Mỗi ứng viên được gửi cho LLM kèm các nhãn, comment và comment cột tìm thấy cạnh nó (20 thuật ngữ mỗi call); cách khai triển được ≥ 2 vote đưa ra thắng; nếu không, một unknown abbreviation được ghi nhận. Các mục glossary của người dùng được chép, không bao giờ suy ra lại.

### 3.4 Kiểm chứng (code)

- FA-BRF-20. Mọi mục được tham chiếu phải tồn tại; một câu có tham chiếu không hợp lệ bị xóa.
- FA-BRF-21. Claim về công nghệ: một câu nêu tên một công nghệ trong danh mục của pack (ví dụ Kafka, Redis, Oracle) chỉ được giữ nếu tồn tại một fact thuộc các kind mà pack ánh xạ tới công nghệ đó (bảng claims: trong pack); nếu không thì bị xóa.
- FA-BRF-22. Một con số trong câu phải bằng một số đếm mà code có thể tính từ các mục được tham chiếu; nếu không thì câu bị xóa.
- FA-BRF-23. "Capability C dùng component/entity X" phải đúng trong reach hoặc effect của các entry của C; nếu không thì bị xóa.
- FA-BRF-24. Các câu bị xóa được đếm trong run report (brief.removed_sentences).

### 3.5 Câu hỏi còn mở và tự giải quyết

- FA-BRF-30. Code liệt kê các unknown:

| Kind | Được nêu khi | Bằng chứng do code lấy | Chế độ |
|---|---|---|---|
| unresolved_contract | một contract được tiêu thụ không có provider và URL hoặc topic của nó đến từ một config key hoặc biến | fact config cho key đó, file env/compose/Kubernetes/Helm, BM25 trên code đã che cho tên biến | LLM |
| component_purpose | summary của component bị degraded, hoặc component có tên chung chung (util, common, helper, misc, core, base, shared) và ≥ 10 file | top 10 caller theo fan-in của nó, các test nhắm tới nó, nhãn trên các node của nó | LLM |
| entity_meaning | một entity không có nhãn nào điểm ≥ 0.5 | các cột và comment của nó, các field gắn với nó, các message nhắc tới nó | LLM |
| abbreviation | không có đa số trong FA-BRF-15 | nhãn và comment cạnh các chỗ dùng của nó | LLM |
| capability_naming | không có đồng thuận trong FA-BRF-12 | mọi nhãn của capability | LLM (một vote kèm quote) |
| orphan_entry | một write entry không có nhãn nào trên 0.3 và không có entity | thân handler của nó và các caller | LLM |
| state_gap | một giá trị enum của field status không có transition nào đi vào nó, hoặc một transition không có from | – | chỉ báo cáo |
| ui_only_permission | một action bị giới hạn theo role trong UI nhưng endpoint của nó không có auth.permission | – | chỉ báo cáo |
| rule_inconsistency | cùng một target có các giá trị constraint khác nhau ở các layer khác nhau (§4.3) | – | chỉ báo cáo |
| doc_conflict | FA-SIG-04 | – | chỉ báo cáo |
| truncated_flow | một flow dừng ở flows.max_depth hoặc ở một call động chưa giải quyết bên trong một write entry | – | chỉ báo cáo |

- FA-BRF-31. impact = số capability, use case và page tham chiếu tới subject. Các unknown ở chế độ LLM được xử lý theo impact giảm dần, tối đa brief.max_questions (20) mỗi repo; phần còn lại giữ open.
- FA-BRF-32. Một call mỗi câu hỏi: câu hỏi, các đoạn trích (mỗi đoạn có nhãn) và chỉ thị chỉ trả lời từ chúng. Đầu ra {answer, quote, label}. Code kiểm tra quote xuất hiện nguyên văn (đã chuẩn hóa khoảng trắng) trong đoạn trích có nhãn đó. Tìm thấy → resolved, câu trả lời được lưu với confidence inferred và bằng chứng của nó; không tìm thấy, hoặc câu trả lời là "not in the excerpts" → vẫn open.
- FA-BRF-33. Các unknown open và chỉ báo cáo được ghi vào wiki (các section "Open questions", §5) và được phơi ra làm **exception queue**: 10 unknown open có impact cao nhất (GET …/brief/questions). Câu trả lời do một người đăng được lưu làm guidance, áp dụng ở run kế tiếp với confidence confirmed và nguồn human. brief.review (mặc định off) khiến một run chờ sau S5b chỉ khi admin bật nó.

### 3.6 Confidence

| Mức | Được gán khi | Cách diễn đạt trong page |
|---|---|---|
| confirmed | mục được tính chỉ từ các fact exact; hoặc điểm nhãn của nó ≥ 0.8 từ ui.text hoặc comment cột; hoặc một người đã trả lời | phát biểu thẳng |
| inferred | được đặt tên bằng đồng thuận LLM; điểm nhãn 0.5–0.8; một unknown đã được giải quyết; có bất kỳ fact hoặc cạnh inferred nào liên quan | "appears to", "based on naming" (bảng cách diễn đạt của profile theo ngôn ngữ) |
| unknown | mọi trường hợp còn lại | nêu là không xác định được từ code, liệt kê dưới Open questions |

### 3.7 Tính ổn định giữa các run

- FA-BRF-40. Id của các mục ổn định (FA-BRF-03, bước 7); một capability của run mới khớp với một capability trước đó khi Jaccard của các key entry của chúng ≥ 0.6, và khi đó giữ id, code và tên trước đó trừ khi tên đồng thuận mới thắng với độ tương đồng trung bình ≥ 0.7 (tránh đổi tên ở mỗi run).
- FA-BRF-41. Phản hồi hạ confidence ở run kế tiếp: một capability có các probe L2 thất bại (accuracy < 0.5), hoặc có cờ của người đọc trên các page của nó, trở thành inferred và nhận một unknown thuộc kind của nó.

### 3.8 Digest

- FA-BRF-50. Digest (≤ 1,500 token) = purpose, domain, actor, capability (tên + câu đầu tiên), business name của entity, hệ thống bên ngoài, số unknown open. Nó được đặt trong phần <shared> của mọi prompt planner và writer của mọi profile (FR-GEN-42, FR-GEN-71). Khi digest vượt giới hạn, các capability bị cắt theo số entry tăng dần.

---

## 4. Functional model (S5c)

Được code suy ra từ fact và Brief; lưu dưới dạng fact của pack core: fn.use_case, fn.rule, fn.state_machine, fn.permission_matrix, fn.screen_spec, fn.test_scenario.

### 4.1 Use case

- FA-UC-01. Ứng viên từ các entry:

| Entry | Use case |
|---|---|
| write entry từ một UI action | một use case **command** cho mỗi handler (nhiều action gọi cùng một handler trở thành các trigger của một use case) |
| các action chỉ đọc của một screen (tìm kiếm, lọc, sắp xếp, phân trang, mở chi tiết) | một use case **query** cho mỗi screen ("View/Search <entity>") |
| create và update qua cùng một form | hai use case (rule khác nhau) |
| endpoint không có UI caller | một use case, actor = system client |
| job theo lịch / message consumer / ISR hoặc task | một use case, actor = timer / hệ thống sinh message / device |

- FA-UC-02. Id UC-<capability code>-<nn>. Trong một capability, use case command được đánh số trước, theo qualified name của handler; use case query đánh số sau, theo key của screen. Một bảng alias giữ id của một handler (của một screen, với use case query) qua các run.
- FA-UC-03. Các trường do code tính:

| Trường | Quy tắc |
|---|---|
| actors | các subject của auth.permission trên action, screen, endpoint hoặc handler của nó (permission cấp class áp dụng cho các method); không có → "Any authenticated user" khi tồn tại fact về authentication filter toàn cục, nếu không thì "User (not determined)" |
| trigger | screen + nhãn action (hoặc endpoint, biểu thức cron, topic, interrupt) |
| inputs | các fact ui.field của form mà action submit; với endpoint là các field của request DTO |
| preconditions | (1) permission; (2) screen đi tới được: đường điều hướng ngắn nhất từ một menu hoặc root route (BFS trên ui.navigation); (3) trạng thái: các giá trị from của các transition trong reach, và các guard có subject gồm một field status; (4) ui.enable_condition của action |
| main_flow | FA-UC-04 |
| exceptions | FA-UC-05 |
| postconditions | write effect, state transition, notify.send, message được sinh ra, call tới hệ thống bên ngoài với method không phải GET |
| rules | id của các fact fn.rule có fact nguồn nằm trong reach |
| confidence | confirmed khi mọi bước đến từ các fact và cạnh exact; inferred khi có bất kỳ cái nào là inferred; một unknown truncated_flow thêm ghi chú "flow may be incomplete" |

- FA-UC-04. Main flow theo một ngữ pháp bước cố định. Code duyệt reach từ handler theo thứ tự depth-first, thăm các call theo thứ tự dòng nguồn, và phát ra một bước cho mỗi sự kiện đáng kể; mọi call khác bị bỏ qua:

| # | Loại bước | Được phát ra cho | Slot |
|---|---|---|---|
| 1 | actor_action | trigger | actor, nhãn action, screen, inputs |
| 2 | validate_input | rule.validation ở layer ui hoặc api trên các input | id rule |
| 3 | check | một rule.guard trên đường thành công (flow tiếp tục khi nó không kích hoạt). Guard có subject chứa một field trạng thái thì không sinh bước: nó là precondition về trạng thái (FA-UC-03) và là một exception (FA-UC-05) | key guard, subjects |
| 4 | read | data.effect read của một entity không phải entity chính | entity |
| 5 | calculate | rule.calculation | target, id rule |
| 6 | write | data.effect create/update/delete | entity, op |
| 7 | transition | rule.state_transition | entity, from, to |
| 8 | notify / publish / call_external | notify.send / messaging.producer / contract được tiêu thụ | channel hoặc topic hoặc system |
| 9 | result | điều hướng sau khi thành công và một ui.message có severity success hoặc info | screen đích, message |

  Các bước liền kề cùng loại được gộp (một bước write cho order và order item). Tối đa 12 bước; các bước check và validate_input bị giới hạn bởi FA-UC-14. Các sự kiện trên cùng một dòng nguồn được xếp theo số thứ tự loại bước (một câu lệnh vừa cập nhật một dòng vừa đổi trạng thái của nó cho ra write, rồi transition); fact của một dòng đứng trước các call của dòng đó. Mỗi bước giữ các khoảng bằng chứng và key fact nguồn của nó.
- FA-UC-05. Exception: một cho mỗi rule.guard trong reach; một cho mỗi rule.validation có message mà target là một input của use case (validation được khai báo trên field và DTO, không được gọi, nên reach không chứa chúng); một cho việc bị từ chối permission khi tồn tại auth.permission; một cho mỗi khối catch hoặc client error handler hiển thị một ui.message có severity error. Mỗi exception có condition (guard hoặc rule), outcome (văn bản message, redirect, mã lỗi) và "no data is changed" khi guard đứng trước mọi bước write. Các validation trên cùng một field được gộp. Tối đa 25 mỗi use case (FA-UC-27; 15 trước 1.3); phần còn lại là một số đếm kèm link tới catalogue rule.
- FA-UC-06. Diễn đạt (LLM, một call mỗi use case, đầu vào ≤ 4,000 token, đầu ra ≤ 1,000). Đầu vào: digest của Brief, JSON của use case với các bước và exception được đánh số, nhãn của mọi slot, và với mỗi check/exception là văn bản điều kiện kèm ±5 dòng nguồn. Đầu ra JSON: title (động từ + đối tượng), goal (một câu), và một câu cho mỗi id bước và id exception, theo wiki.language, bằng ngôn từ nghiệp vụ, không có identifier.
- FA-UC-07. Khóa bước (code): đầu ra phải chứa đúng các id bước và exception đã cho, mỗi id một lần, theo đúng thứ tự đã cho. Một id thiếu, thừa hoặc sai thứ tự làm cả đầu ra bị từ chối; sau một lần retry, page dùng các câu template do code dựng từ các slot (template theo ngôn ngữ cho mỗi loại bước). LLM không bao giờ thêm, bớt hay đổi thứ tự hành vi.
- FA-UC-08. Kiểm tra slot (code): số, văn bản message được trích dẫn, tên trạng thái và tên role trong một câu phải là của các slot của bước đó; một câu không đạt được thay bằng câu template của nó.
- FA-UC-09. Client call entry. Một client call entry (§0) cho ra use case như sau. Code tìm các call site của hàm client trong các file UI; mỗi call site thuộc về một screen (screen của file đó hoặc của component gần nhất mà một screen render) và một trigger: ui.action có handler chứa call site hoặc chạm tới nó trong vòng 2 call. Các call site được nhóm theo (screen, trigger); mỗi nhóm là một use case (một checkbox patch một task và một form patch cùng task đó là hai use case), tối đa 4 nhóm mỗi hàm client, phần còn lại gộp vào nhóm có nhiều call site nhất. Reach của entry tiếp tục ở phía provider qua link FE→BE. Một hàm client không có call site nào trong file UI cho ra một use case với trigger "not determined".
- FA-UC-10. Tương thích động từ của một trigger. Một ui.action chỉ được chấp nhận làm trigger của một client call entry khi nó chung một lớp động từ với call: lớp của HTTP method (POST create/submit/add/new, PUT/PATCH update/edit/save/set/toggle/mark/rename/move, DELETE delete/remove/archive/cancel, GET load/list/open/search/view), hoặc từ đầu tiên của tên hàm client, hoặc một từ của path sau tham số cuối cùng của nó (/goals/{id}/accept → accept). Các từ của action là các từ trong nhãn của nó và trong tên handler của nó. Không có action tương thích → trigger được diễn đạt từ screen ("User submits <screen label>" cho một form, nếu không thì "User uses <screen label>") và không nêu unknown orphan_entry.
- FA-UC-11. Title của một use case. Với một client call entry, động từ và đối tượng của title đến từ tên hàm client (deleteTask → "Delete task"), chỉ bị thay bằng văn bản được gắn của trigger khi văn bản đó đạt FA-UC-10. Với các entry khác: nhãn action, nếu không thì các từ trong tên handler. Call diễn đạt (FA-UC-06) có thể diễn đạt lại title nhưng các content word của nó MUST đến từ title này, nhãn của trigger hoặc nhãn của entity chính.
- FA-UC-12. Capability và entity chính của một use case. Capability là capability sở hữu entry đầu tiên của use case (với một client call entry: handler phía provider). Entity chính là entity của lần write đầu tiên ở độ sâu ≤ 1 từ handler (chính handler hoặc một hàm mà nó gọi trực tiếp); khi không có, là lần write đầu tiên của walk; khi use case không write gì, là entity được đọc nhiều nhất. Goal, title và postcondition chỉ nêu entity chính.
- FA-UC-13. Effect có điều kiện. Một write là **conditional** khi nó nằm ở một component khác với component của handler, hoặc nằm sau một nhánh hay một guard không throw trên walk. Các write có điều kiện được liệt kê dưới postcondition là "Side effects (conditional)" và được diễn đạt bằng "may" ("may update the Goal record"); chúng không bao giờ xuất hiện trong title hay goal.
- FA-UC-14. Check trong main flow. Các fact rule.validation đến một use case qua type use (FA-SIG-06) của các hàm trên walk của nó, ngoài FA-UC-05. Main flow hiển thị tối đa 3 bước check (ba guard đầu tiên theo thứ tự walk) và một bước validate_input được diễn đạt "The system validates the request."; mọi validation và mọi guard còn lại được liệt kê một lần, dưới exception và trong catalogue rule. Điều này thay cho việc gộp các bước check quá 12 bước (FA-UC-04).
- FA-UC-15. Error handler dùng chung. Một guard ánh xạ các exception type sang error response trong một hàm dùng chung bởi nhiều handler (một wrapper, một decorator, một chuỗi catch) chỉ cho một exception vào use case đối với các exception type được raise trên walk của use case đó. Một khối catch/except không bao giờ tự nó là một mục.
- FA-UC-16. Không có phát biểu về sự vắng mặt. Một page MUST NOT nêu rằng một thứ không tồn tại chỉ vì không tìm thấy fact ("no data is changed", "no exception", "no state changes", "no role restriction found in code", "no transition found in code"). Một subsection rỗng không được in. "No data is changed" trong FA-UC-05 chỉ được in khi use case có ít nhất một bước write và guard đứng trước tất cả chúng. Một use case có ít hơn 2 bước main-flow sau trigger, hoặc có unknown truncated_flow, kết thúc bằng dòng "Coverage: the analysed code path for this use case is incomplete." FA-STM-02 và FA-PRM-02 thay đổi tương ứng: các state không có transition đi vào được liệt kê mà không kèm khẳng định, và khi thiếu nguồn permission thì ra "Permissions were not determined from code".
- FA-UC-17. Precondition từ permission được diễn đạt từ subject ("Requires workspace write."); precondition về state như trong FA-UC-03.
- FA-UC-18. Các use case tách ra từ một client call (FA-UC-09) dùng chung walk phía provider: bước, exception, rule và effect giống nhau; chỉ trigger, screen, title và các bước phía client khác nhau.
- FA-UC-19. Branch qualifier. Một guard, check hoặc effect nằm trong một nhánh của walk mang điều kiện của nhánh làm qualifier ("only when a plan is accepted") trong exception, phát biểu rule và test scenario của nó. Các exception có qualifier được liệt kê sau các exception không có qualifier. Một use case mà trigger không thể làm điều kiện đúng vẫn liệt kê chúng, kèm qualifier; khả năng chạm tới từ trigger không được quyết định.
- FA-UC-20. Actor của một endpoint có UI caller trong workspace: actor human của screen gọi nó (subject của permission, nếu không thì actor human mặc định của FA-BRF-01). "External client" chỉ dùng cho một contract được cung cấp không có UI caller. Một dependency được inject là một permission (FA-SIG-07) chỉ khi tên của nó mang một access word (require, auth, permission, role, scope, owner, admin, access, login, current user, verify) hoặc walk của chính nó từ chối với outcome unauthenticated hoặc forbidden; các dependency khác (một cache handle, một database session) không cho precondition. Một precondition permission cite phần khai báo của guard tại handler hoặc router.
- FA-UC-21. Bị rút ở 1.3. Quy tắc của 1.2 (một guard nằm sâu hơn một call dưới chuỗi handler, trong một hàm được ba entry trở lên chạm tới, là một internal check) đã che các lần từ chối mà người dùng có thể kích hoạt (một goal link không tồn tại, thiếu session ở change password). FA-UC-22 thay thế nó. Id không được dùng lại.
- FA-UC-22. Reachability theo từng entry. Một guard, bước hoặc effect trên walk chỉ bị loại khỏi một use case khi nguồn chứng minh rằng nó không thể chạy cho entry đó. Chứng minh là một trong các điều sau, và nó MUST đúng trên mọi đường call từ entry tới fact:
  1. fact nằm trong nhánh `if p` / `if p is not None`, hoặc là một guard mà phép thử của chính nó cần p, và mọi call site trên đường đều bỏ p (default None, False, 0 hoặc rỗng) hoặc truyền một literal như vậy; `f(p=p)` chuyển câu hỏi cho binding của chính caller;
  2. guard kiểm tra một kích thước (`len(x) > n`, hơn n giá trị phân biệt) và đối số được viết tại call site là một collection k phần tử với k ≤ n (`[task_id]`, `{old_goal_id, new_goal_id}`, cũng qua một tên cục bộ chỉ được gán một lần);
  3. guard từ chối các giá trị trùng và đối số đã qua một bước khử trùng mà nguồn cho thấy (`set(...)`, `sorted(set(...))`, `dict.fromkeys(...)`).
  4. một hàm trên đường bắt exception type của guard và không raise lại cũng không trả về lỗi (việc từ chối không bao giờ rời khỏi server).
  Mọi thứ khác (giá trị suy ra, `*args`, handler do một framework gọi, một ngôn ngữ mà analyser không parse) là "not decided", và fact vẫn ở lại. Một fact bị loại không cho exception, không cho nhánh trong sequence diagram và không cho test scenario cho use case đó; nó được ghi vào unreachable[] của use case kèm lý do, và rule của nó vẫn nằm trong catalogue. Không có quy tắc nào về độ sâu call hay về số entry chạm tới một hàm.
- FA-UC-23. Actor của một use case, do code xác định, khớp đầu tiên thắng: (1) một role của một auth.permission trên walk; (2) một access guard trong chuỗi handler (một dependency `require_*`, một lần từ chối "authentication required"): "Signed-in user", hoặc "User with <words> access" khi dependency nêu nhiều hơn việc đăng nhập (require_workspace_write cho "User with workspace write access"); (3) một kiểm tra kiểu trình duyệt (cookie, session token, CSRF, Origin) trên một endpoint mà một screen gọi, không có access guard: "Visitor"; (4) một endpoint không screen nào gọi: "External client"; (5) một UI entry mà phía handler không có gì: "User (not determined)". Actor là một trường của use case. Các từ actor chung chung (User, Client, Visitor) không được đưa vào prompt title và goal, và một title hay goal nêu một từ như vậy sẽ rơi về văn bản do code dựng (FA-UC-11).
- FA-UC-24. Văn bản hiển thị cho người dùng. Với mỗi exception, văn bản của client được tìm trong các file UI của use case (các screen của nó, các file của các hàm UI của nó, các file gọi hàm client của nó, và các module chúng import, một mức): trước hết là error code literal, rồi message literal, rồi một phép thử HTTP status (`status === 409`, `case 409:`, `[401, 403].includes(status)`). Một translation key trong vòng 6 dòng sau chỗ khớp mà catalogue giải quyết được cho ra văn bản; khi phép thử lưu một cờ hoặc một giá trị, cờ được lần theo trong file và vào component nhận nó như một prop (một hop). Một chỗ khớp chỉ có status bị từ chối khi (a) cùng điều kiện nêu một error code mà exception không mang, hoặc (b) chỗ khớp nằm ngoài các hàm UI trên walk, các UI caller trực tiếp của chúng và screen component riêng của use case. Hai exception cùng status đều nhận văn bản khi client chỉ thử status: đó là điều người dùng thấy. Không có gì được khớp theo độ giống từ; một key mà catalogue không biết thì không được dùng; một ô không có chỗ khớp để trống.
- FA-UC-25. Kết quả của một exception. Khi một hàm trên walk giữa entry và guard bắt exception type của guard (cả trong một tuple, hoặc một base class mà nguồn cho thấy) và raise hoặc trả về một status hay message khác, exception hiển thị status và message của hàm bắt đó. Điều này chỉ được quyết định khi mọi đường call tới guard cho cùng một hàm bắt; với các đường hỗn hợp, dòng giữ kết quả của chính guard. Thứ tự của các validator không được đoán.
- FA-UC-26. Chiều của một bước check. Rule được diễn đạt trước use case. Một exception của guard dùng phát biểu của rule. Một bước check trong main flow chỉ giữ câu của LLM khi guard ở dạng reject (phép thử dẫn tới raise) và câu nói rằng hệ thống từ chối; nếu không bước được code dựng: "The system verifies <subject>."
- FA-UC-27. Một use case liệt kê tối đa 25 exception, các exception không có qualifier trước (FA-UC-19); khi còn nhiều hơn, danh sách kết thúc bằng "+N more in the rule catalogue".
- FA-UC-28. Kiểm tra trên dữ liệu được lưu. Code phân loại nguồn gốc trước (FA-SIG-15). Một guard trên một giá trị đến từ một route parameter (path, query, body, header, cookie, form), trực tiếp hoặc qua một model dựng từ nó, là dữ liệu request: nó là một dòng exception thường (E), không bao giờ là dòng stored-data, và giữ nhánh của nó trong sequence diagram. Một guard là một **stored-data check** chỉ khi mọi giá trị mà điều kiện của nó kiểm tra đều đến từ storage trên walk này: một thuộc tính của một dòng được load từ storage, một phần tử của một collection được load từ storage hoặc một thuộc tính của phần tử đó, hoặc một biến vòng lặp trên collection như vậy, và không giá trị nào được suy ra từ request, đồng hồ hay nguồn ngẫu nhiên. Một validator của một type không chạm tới được từ các parameter type của handler (một response model hay model nội bộ) cũng là một stored-data check. Các stored-data check được giữ, trong một bảng "Consistency checks on stored data" (When · Result · Rule; id C<n>) trên page use case. Chúng bị bỏ khỏi các nhánh break của sequence diagram, khỏi các bản tóm tắt exception của page Feature và khỏi các test scenario. Khi nguồn gốc của một giá trị được kiểm tra chưa được chứng minh, dòng đó vẫn là exception thường. Phát biểu vẫn đúng (check tồn tại); nó không còn nói rằng người dùng có thể kích hoạt nó. **(author's call: một stored-data guard mà người dùng thực tế có thể kích hoạt qua một request trước đó đã ghi dữ liệu chưa được validate được hiển thị như một consistency check.)**
- FA-UC-29. Dòng bị pre-empt. Khi một guard đứng sau trên cùng một path thường bị pre-empt bởi một guard đứng trước (guard trước từ chối cùng trường hợp, và guard sau chỉ chạm tới qua một query predicate hoặc một row lock mà code không chứng minh được), ô When của dòng sau bắt đầu bằng "Normally pre-empted by E<n>" và dòng đó bị bỏ khỏi các test scenario. Dòng không bị xóa: không có chứng minh tĩnh nào chắc chắn. Một guard của hàm bên trong lặp lại rule của một validator bên ngoài (một twin) được gộp vào dòng bên ngoài, và bằng chứng của nó được giữ dưới dạng "also checked later at <cite>". Một twin bên trong bị pre-empt không được liệt kê trong Business Rules của một use case hay trong catalogue rule (FA-RUL-15).
- FA-UC-30. Status của một dòng exception.
  1. Một guard trong một validator method, hoặc một field constraint, của một class là kiểu body, query hoặc path parameter của handler entry (hoặc được lồng trong một class như vậy) có status validation của framework: 422 cho một handler FastAPI hoặc pydantic, trừ khi một handler cấp app cho validation error remap nó. Khi handler đó trả về một message literal và đặt văn bản validator vào một danh sách details, Result là `422: "<envelope message>" (detail: "<validator text>")`. Một validator guard thuộc về class của nó (fact_classes); nó là một request guard chỉ thông qua FA-SIG-06.
  2. Các exception handler cấp app được giải quyết theo decorator và theo `add_exception_handler`, theo thứ tự base class, với một `JSONResponse` literal làm kết quả. Khi nhiều app trong snapshot không thống nhất, không đưa ra kết luận.
  3. Một exception class được raise trên path mà không handler nào ánh xạ (route, router, app) cho status 500 với mặc định của framework (đánh dấu "framework default"), hoặc message của handler catch-all của app khi có. Văn bản "Shown to the user" của nó là fallback của client; test scenario kỳ vọng điều đó, không phải message bên trong.
  4. Một status không biết hiển thị "—". Một dòng không bao giờ được in với status 0.
- FA-UC-31. Dòng redirect. Một handler không raise lại cũng không đọc biến exception là nuốt exception. Khi handler bắt, hoặc một nhánh thoát sớm, trả về một response với status 3xx literal và một location literal (header hoặc đối số của redirect helper), các dòng bị nuốt được thay bằng một dòng: When "any of the <n> checks of this step fails", Result "Redirect to <location>". Kết quả nhìn thấy được vẫn giữ; chi phí là một dòng tóm tắt thay vì một dòng cho mỗi check. Một handler nuốt exception mà không có kết quả nhìn thấy được thì không cho dòng.
- FA-UC-32. Template write. Một bước write có điều kiện (FA-UC-13), dòng postcondition của nó và mục "Side effects (conditional)" của nó chỉ được viết bằng template, không bao giờ bằng model: "The system may update <entity> (<fields>) when <gate>". Gate bị bỏ khi nó không được tạo từ các tên thuần. Không có mệnh đề mục đích. Một transition không phải enumeration được render như một write. Một action trên failure path không phải là một bước của main flow (early-return dominance và kết luận của handler trên cạnh đó). Khi một action như vậy được ghi vào unreachable[] với một handler đã biết, nó được render trong ô Result của dòng hoặc các dòng mà handler đó phục vụ ("<result>; the system then <action label>"); khi không xác định được dòng thì nó không được render. Goal fallback của FA-UC-11 bỏ qua các bước chỉ có check và các hằng thô.
- FA-UC-33. Fresh identity. Một giá trị được tạo trong call này bởi một identifier generator (`uuid1/4/7()`, `uuid.uuid*`, `ULID()`, `nanoid()`, `cuid()`, một `default=` hoặc `default_factory=` của cột là một call như vậy, `secrets.token_*`) và được mang qua phép gán, keyword của constructor, truy cập thuộc tính và return tới một phép so sánh về sau không thể bằng, hoặc nằm trong, một giá trị được load từ storage trước khi nó được tạo. Một write có điều kiện hoặc guard mà gate chỉ gồm các phép thử membership hoặc equality như vậy (`x.id in stored`, `x.id == row.f`, một cờ `changed` chỉ được đặt trong một nhánh như vậy) là không chạm tới được cho use case đó. Effect, bước của nó, dòng postcondition của nó, mục "Side effects (conditional)" của nó và các guard bên trong nhánh đó bị bỏ chỉ cho use case đó, và được ghi vào unreachable[] (FA-UC-22). Một phép mang chưa được chứng minh thì giữ nguyên văn bản. Quyết định D-39.
- FA-UC-34. Dominance và dead guard. Một guard là dead cho một path khi một lối thoát đứng trước trên cùng path đã xử lý cùng điều kiện: phép thử trước nằm trên cùng biến hoặc thuộc tính với cùng hoặc phủ định của truthiness (`if token: … if token is None: raise`; `x is None` được tính là falsy). Dòng của một dead guard bị bỏ. Các bất biến khác không được chứng minh (Q-FA-13). Một fact chỉ tham gia một use case theo tên khi hàm của nó nằm trên walk của use case đó. From-state của một transition dùng dominance như trong FA-STM-09.
- FA-UC-35. Remap theo từng use case. Khi một hàm trên path của một use case bắt exception type của guard và raise một status hoặc message khác (`except T [as e]: … raise <error>(status=<literal>, detail=<literal or dict with a literal message>)`, hoặc một framework error type mà một app handler ánh xạ), use case liệt kê phát biểu và status đã remap. Phát biểu đã remap giữ mệnh đề "when" của raise site trên path đó. Id rule thô bị bỏ khỏi danh sách rule của use case chỉ khi cả hai điều sau đúng: (a) mọi dòng của rule đó trên use case này đều bị remap, và (b) rule nêu một message được raise khác với message đã remap. Một domain exception không có message (một "not found" hay "conflict" chỉ có code) giữ id rule của nó. Ô Rule của một dòng và danh sách rule của use case của nó MUST khớp nhau: một id bị bỏ khỏi danh sách thì bị bỏ khỏi ô. Catalogue giữ văn bản được raise. Một phép thử `hasattr(x, "m")` được coi là đúng dưới điều kiện đã nêu, để remap áp dụng được. Remap cũng chạm tới các bước, việc giải quyết văn bản hiển thị và, khi mọi dòng use case của rule thống nhất, catalogue và danh sách rule của feature.
- FA-UC-36. Văn bản hiển thị, binding. Ô "Shown to the user" và văn bản "expected" của một dòng test được gắn với UI component mà trigger control của chính use case chạm tới (screen hoặc form có control khởi động use case). Binding theo giá trị lỗi, không theo file: từ mutation hoặc hook mà trigger gọi, code thu thập các component render giá trị lỗi đó hoặc một giá trị suy ra từ nó (`conflict = mutation.error … status === 409`) qua props và các biến mà nó được gán vào, trong cùng file hoặc qua một helper cách một hop import. Một văn bản đọc giá trị lỗi của mutation của use case này thì được gắn. Một văn bản của handler đọc một mutation khác, hoặc nằm trên một screen khác, không bao giờ được gắn, kể cả khi cả hai gọi cùng một hàm client. Một handler hiển thị một văn bản cho mọi lỗi mà không có phép thử status thì cho văn bản đó cho mọi dòng của use case của nó. Một screen không có fact ui.screen vẫn có một trigger component. Một ghi chú "(shown as …)" không bao giờ được viết vào ô When, phát biểu rule hay use case khác: cột Shown là nơi duy nhất của nó. Khi không có gì để gắn, ô render "—". Quy tắc này nói một chỗ khớp của FA-UC-24 có thể gắn vào đâu. **(unverified: ô Shown của use case create-task đọc "—" vì module chứa văn bản nằm ngoài slice; không có lần chạy toàn repository nào ở các vòng bảy đến mười.)**
- FA-UC-37. Cận kích thước schema. Một cận kích thước lấy từ request schema (`Field(max_length=…)`, `max_items`, `conlist`) tại ranh giới framework chảy qua truy cập thuộc tính, đối số call, comprehension (tối đa một phần tử cho mỗi phần tử nguồn), loop-append, và khử trùng bằng `dict.fromkeys` hoặc `set`. Một BoolOp nối các chứng minh: `len(x) > N or len(set(x)) != len(x)` là không chạm tới được khi cả hai vế đều vậy. Các chứng minh này mở rộng các mục 2 và 3 của FA-UC-22.
- FA-UC-38. Bước kiểm tra điều kiện rơi về template. Một bước kiểm tra điều kiện của một use case có một phát biểu rule và không có message `shown` của catcher, và câu model của nó không được giữ (nhánh template), nêu rule và phát biểu của nó: "does not break this rule: BR-xxx: Rejected with "<message>" when <condition>". Một câu model qua được các check thì để nguyên. Đợt X11. Thực tế ở vòng 14: 46 bước như vậy, 36 đúng, 0 sai, 10 mơ hồ (10 bước chỉ nêu một message, nên mơ hồ chứ không sai). Quy tắc áp dụng cho mọi bước condition template, không chỉ một use case.

### 4.2 Screen specification

- FA-SCR-01. Một fn.screen_spec cho mỗi ui.screen, do code dựng: purpose (LLM, một câu từ title, nhãn, entry); bảng field (nhãn, loại control, required, id rule, default, thuộc tính entity gắn kèm với business name của nó); bảng action (nhãn, id use case, điều kiện enable); điều hướng vào và ra; các message mà screen có thể hiển thị; wireframe (FR-FACT-31) khi có fact layout.
- FA-SCR-02. Mock screen. Với một ui.screen có ít nhất một field hoặc action, code dựng một wireframe độ trung thực thấp dưới dạng HTML inline: một thanh title (title của screen; route khi biết), các văn bản gợi ý, các field theo thứ tự nguồn (nhãn, một ô cho loại control, dấu `*` khi required), rồi một hàng action. Không có call LLM. Control là các block element thuần với style inline (ô có viền); các form element (`input`, `select`, `textarea`, `button`) MUST NOT được dùng, vì style sheet của site restyle chúng và chúng biến mất trong một số theme. Chỉ dùng màu trung tính và `currentColor`; không script, không ảnh, không tên class. Mọi văn bản lấy từ repository đều được HTML-escape (FA-PRF-14).
- FA-SCR-03. Required = fact của field nói vậy, hoặc một rule required hay minimum-length ≥ 1 của các use case của chính screen nêu tên field. Tối đa một action được vẽ là primary: action đầu tiên theo thứ tự nguồn có handler là command. Khi một field và một action mang cùng một nhãn (một button làm từ accessible label của một checkbox), chỉ field được vẽ.
- FA-SCR-04. Rule dưới một field. Ứng viên chỉ là các rule của các use case mà screen này kích hoạt; một rule của use case khác không bao giờ được lấy chỉ vì tên field khớp. Mỗi field tối đa một rule cho mỗi loại constraint (độ dài hoặc khoảng, required, định dạng, tính duy nhất, khác): rule có subject bằng tên field, nếu không thì rule đầu tiên theo id rule. Một dòng chỉ là identifier trần hoặc một error code bị bỏ. Mock hiển thị tối đa 2 dòng rule mỗi field.
- FA-SCR-05. Bảng element dưới mỗi mock: Element · Type · Rule or condition · Use case. Điều kiện của một action là ui.enable_condition của nó, hiển thị dưới dạng code. Bảng và mock dùng cùng một cách chọn (FA-SCR-04).
- FA-SCR-06. Vị trí và giới hạn. Mock nằm trong section Screens của page Feature (tối đa 4 mỗi feature, các screen có nhiều field nhất trước) và trong section Layout của page Screen Specification. Page nêu một lần: "Mock built from code: the order of fields follows the source, not the layout." Một loại control được đánh dấu "assumed" (FA-SIG-11) được hiển thị như vậy.
- FA-SCR-07. Ô Enabled/Disabled. Ô lấy cực của nó từ prop nguồn (FA-SIG-14). `disabled={e}` render "Disabled when <e in words>". "Enabled when" chỉ được viết cho một prop mà chính code đặt tên `enabled`, hoặc sau khi phủ định `e` khi phép phủ định đọc gọn; nếu không dùng dạng Disabled. Từ ngữ: `!x` → "x is not set"; `x` hoặc `!!x` → "x is set"; `a || b` → "a or b"; `a && b` → "a and b"; `x.isPending` → "x is in progress"; identifier được tách thành từ. Một biểu thức không khớp các dạng này giữ trong một code span. Biểu thức không bao giờ bị cắt ở một số operand cố định: nó được hiển thị nguyên khi dài tối đa 160 ký tự, nếu không bị cắt ở ranh giới operand và kết thúc bằng "…". Kiểm định vòng 11 đã đọc đầu ra: ô "Delete goal" hiển thị cả năm operand.

### 4.3 Business rule

- FA-RUL-01. fn.rule = rule.validation, rule.guard, rule.state_transition, rule.calculation đã gộp. Key gộp: validation theo (target, constraint) đã chuẩn hóa xuyên các layer, trong đó một field UI, thuộc tính DTO của nó, thuộc tính entity và cột là một target (chuỗi binding của FA-LBL-03); guard theo văn bản điều kiện đã chuẩn hóa + message; transition theo (entity, field, from, to).
- FA-RUL-02. Một validation đã gộp ghi enforced_at[] (các layer). Các giá trị khác nhau cho cùng một constraint ở các layer khác nhau của cùng một chuỗi owner (độ dài tối đa ở UI là 50, độ dài cột là 30) tạo một unknown rule_inconsistency và một cờ "Inconsistency" trong catalogue. Một rule chỉ có ở một layer không phải là inconsistency; khi layer đó là UI, catalogue đánh dấu nó "UI only".
- FA-RUL-03. Id BR-<capability code>-<nn>; capability là của entity của target, hoặc GEN khi rule thuộc về nhiều capability. Thứ tự đánh số trong một capability: lớp của rule theo thứ tự của FA-RUL-05, rồi loại nguồn (validation, guard, transition, calculation), rồi merge key.
- FA-RUL-04. Phát biểu. Các constraint chuẩn dùng template theo ngôn ngữ do code điền ("<label> is required", "<label> must be at most {value} characters"). Guard và calculation được LLM diễn đạt theo batch 20, mỗi cái kèm văn bản điều kiện, ±5 dòng nguồn, nhãn của subject và message; đầu ra một câu cho mỗi id rule; kiểm tra slot của FA-UC-08 được áp dụng; một câu bị từ chối rơi về "Condition: <condition_text>" hiển thị ở cột truy vết.
- FA-RUL-05. Lớp của rule: validation (các validation, và các guard không thuộc lớp nào khác), authorization (guard có subject là role hoặc người dùng hiện tại), state (các transition, và các guard có subject chứa một field trạng thái), calculation, integrity (chỉ layer db).
- FA-RUL-06. Quyền sở hữu trong merge key. Target của một validation gồm owner class của nó (LoginRequest.password); validation của hai class chỉ gộp khi chuỗi binding của FA-LBL-03 liên kết cả hai tới cùng một thuộc tính entity. Một use case chỉ hiển thị những fact của một rule đã gộp nằm trên walk hoặc type use của nó (một giới hạn 12–128 của class khác trong cùng file không được hiển thị ở login, nơi giới hạn của chính nó là 1–128).
- FA-RUL-07. Collection. Một constraint độ dài trên một field list, set hoặc map đếm số phần tử và được diễn đạt như vậy ("Milestones may contain at most 100 items"), không bao giờ theo ký tự.
- FA-RUL-08. Phát biểu của các constraint chuẩn do code dựng từ loại constraint, gồm cả cận kết hợp ("Title must be between 1 and 500 characters long", "<label> is required", "<label> must match the required format"). Không có call LLM.
- FA-RUL-09. Phát biểu guard dùng khung Rejected with "<message>" when <condition>. Message được chép nguyên văn từ fact; LLM chỉ diễn đạt mệnh đề điều kiện (batch của FA-RUL-04), và code nêu điều kiện theo nghĩa từ chối (một guard được ghi là "must hold" bị khung phủ định, không phải model). Một error code (stale_revision) được hiển thị như một code trong cột Traceability, không như một message.
- FA-RUL-10. Capability của một rule, khớp đầu tiên thắng: (1) capability của các use case có walk chứa fact của rule, khi tất cả đều thống nhất; (2) capability của các hàm dùng owner class của rule; (3) capability có các entry nằm trong cùng component với file của rule; (4) capability của entity của target; nếu không thì GEN. Cột "applies to" liệt kê đúng các use case của (1) và (2); một phát biểu MUST NOT nêu một thao tác khác.
- FA-RUL-11. Chiều của một guard do code quyết định, không bao giờ do LLM. Code đọc dạng nguồn của guard: if <cond> theo sau là throw, raise hoặc return lỗi trong khối của nó cho ra điều kiện từ chối <cond> nguyên văn; một dạng assertion (assert <cond>, require(<cond>), Guard.Against…) cho ra điều kiện phải đúng, được khung phủ định. Đầu vào của phần diễn đạt nêu chiều ("rejected when this is true") kèm các dòng nguồn; LLM chỉ diễn đạt điều kiện. Khi không nhận ra dạng đó, phát biểu là Rejected with "<message>" (condition: <condition_text>) không có mệnh đề "when". Điều này thay thuộc tính negated làm nguồn của chiều.
- FA-RUL-12. Với một guard, kiểm tra slot của FA-UC-08 cũng chấp nhận các số, literal được trích dẫn, tên state và tên role xuất hiện trong các dòng nguồn được hiển thị cho LLM cho guard đó. Tên các state của entity không bao giờ được liệt kê trong đầu vào diễn đạt (một tên được liệt kê sẽ bị lặp lại vào câu); một tên state chỉ được xuất hiện trong một phát biểu khi nó là giá trị của enumeration của entity hoặc literal của các dòng của guard.
- FA-RUL-13. Phát biểu calculation do code dựng. Với một fact rule.calculation, code đọc vế phải từ các dòng nguồn của chính fact: một phép gán thuần, một keyword argument, một return, một biểu thức điều kiện, hoặc một cặp if/else gán cùng target. Khi nó đọc được và dài tối đa 160 ký tự, phát biểu được dựng bằng template: "<Target> is calculated as `<expression>`", hoặc "<Target> is `<a>` when `<condition>`, otherwise `<b>`"; biểu thức nằm trong một code span. Chỉ calculation không đọc được mới đi tới LLM.
- FA-RUL-14. Batch rule được định cỡ theo token, không theo số lượng: một batch đóng lại khi rule kế tiếp (kèm dòng nguồn của nó) làm prompt vượt functional.rule_batch_tokens (mặc định 5,000). Một batch có tối đa một call repair, chỉ mang các rule đã trượt kiểm tra slot.
- FA-RUL-15. Gộp rule. Hai raise site chỉ gộp thành một rule hoặc một dòng khi message, status và điều kiện đã chuẩn hóa đều bằng nhau; nếu không chúng giữ là các dòng riêng. Mỗi dòng lấy điều kiện của nó từ raise site trên path của chính nó; một qualifier "only when <param>" mà parameter không nằm trên path đó thì bị bỏ. Một validator của response model không bao giờ là twin của một request guard: khi các twin chung message, guard chạm tới được từ request là dòng exception và twin chiếu response bị bỏ, không bao giờ ngược lại. Hai rule có cùng phát biểu đã chuẩn hóa và cùng target là một rule (id thấp hơn giữ lại, các tham chiếu tới cái kia được chuyển hướng). Một twin bên trong bị pre-empt không được liệt kê (FA-UC-29). Nhiều raise site chung message nhưng khác điều kiện đọc như trùng lặp; điều đó được chấp nhận. **(author's call)**
- FA-RUL-16. Bảng Field Limits. Một bảng "Field Limits" (Field · Limit · Rule id) được code dựng trên page Feature, sau các mock screen, từ các rule validation của các use case của feature; tối đa 20 dòng, phần còn lại link tới catalogue rule. Key gộp của một limit gồm entity sở hữu nó, để "Task title at least 1 character" và "Goal title at least 1 character" là hai dòng. Các dòng là duy nhất theo (entity, field, limit).
- FA-RUL-17. Nguồn gốc operand trong phát biểu. Tag nguồn gốc của FA-SIG-15 đi tới bước diễn đạt, gắn với dạng đã được diễn đạt của operand chứ không phải tên thô của nó. Một phát biểu do model diễn đạt nói "supplied", "given", "provided", "in the request" hoặc "with the request" về một operand không có tag `payload` bị từ chối, và phát biểu do code dựng được dùng (kiểm tra theo từng operand, FA-RUL-22). Với hai operand `db` được đọc ở các thời điểm khác nhau (một lần đọc không khóa, rồi một lần đọc có khóa), phát biểu do code dựng nói "changed between the first read and the locked read". Khi một guard kiểm tra `x is None` hoặc `not x` và `x` được gán trên cùng path từ một call read, get, load hoặc query, phát biểu là "the <entity> is not found" (cách nói này chỉ áp dụng cho một tra cứu entity: `get`, `one`, `first`, `scalar_one` hoặc `scalar_one_or_none`, một `select(Model)` của cả model, hoặc một select của cột khóa chính `id`; một select của cột khác như `select(Task.goal_id)` là một giá trị nullable, không phải một tra cứu, và nhận điều kiện do code dựng), với entity lấy từ model hoặc bảng của call (`select(Goal)`, `session.get(Goal, …)`), nếu không thì từ tên callee bỏ động từ và hậu tố `_for_*`, `_row` hoặc `_by_id` của nó; khi không tìm thấy phép gán, hoặc không đặt được tên entity, code span được giữ. Một **read** là một call thực hiện trên, hoặc được truyền, session hoặc store; một cái tên đơn thuần không phải là read (`settings.token.get_secret_value()` không phải). Mỗi phần "or"/"and" của một điều kiện ghép được xử lý riêng: một phần là một local read trần cho "the <entity> is not found", mọi phần khác giữ là code span, và các phần được nối bằng "or"/"and". Một câu của model nói "is None", "is not None" hoặc "is null" cho một rule như vậy bị từ chối. Kiểm định vòng 12 đã đọc đầu ra: 24 phát biểu "is not found", tất cả đúng với nguồn. Việc thu hẹp về tra cứu entity (Q-FA-14) được dựng ở đợt X9; vòng 13 xác nhận nó (BR-GOA-66 chuyển từ mơ hồ sang đúng).
- FA-RUL-18. Các mệnh đề của một phát biểu. Một mệnh đề "when" bị bỏ khi các content word của nó là tập con của các content word của message ("Invalid token … when the token is invalid"); khi đó điều kiện của raise site được dùng nếu có, nếu không mệnh đề bị bỏ. Khi chứng minh khử trùng đúng trên mọi caller (FA-UC-22 mục 3), một phát biểu do model diễn đạt mang "repeat", "duplicate", "unique" hoặc "more than once" về collection đó mất mệnh đề đó; khi không còn mệnh đề nào, phát biểu do code dựng được dùng. Một guard có validator envelope theo FA-UC-30.
- FA-RUL-19. Điều kiện của một dòng guard, cho dòng của một rule và của nhiều rule như nhau. Khi câu của model cho dòng không được giữ, dòng đọc "If <condition>, the system shows "<outcome>"." (vi: "hoặc" nối). Điều kiện của một rule đến từ các nguồn sau, theo thứ tự:
  1. (a) mệnh đề "when" đã được diễn đạt của chính rule;
  2. (b) điều kiện của raise site dưới dạng code span; nó được ưu tiên hơn (a) khi mệnh đề của rule bỏ sót một check mà raise site có;
  3. (c) "the <entity> is not found" cho `x is None` sau một read trên cùng path (FA-RUL-17).
  Một dòng của hai rule trở lên nối các điều kiện của các rule của nó bằng "or"; mỗi phần "or"/"and" của một điều kiện ghép được xử lý riêng bởi cùng ba nguồn. Một rule không có mệnh đề "when" cho (b), rồi (c), không bao giờ là phát biểu guard của nó ("Rejected with … (HTTP n)" đọc vô nghĩa bên trong "If …"). Câu "If the condition is not met" chỉ được dùng khi (a) đến (c) đều không cho gì cho một rule (một điều kiện có dạng không biết, hoặc một span dài hơn 160 ký tự). Một rule không có message cho người dùng (một "not found" hay "conflict" chỉ có code) mà câu của model và repair đều bị từ chối thì thử (c), rồi (b), trước "could not be worded in business terms". Kiểm định vòng 11 và 12 đã đọc đầu ra: 4 dòng nhiều rule và 7 trong 8 dòng một rule trước đó không có điều kiện nay mang một điều kiện đúng; dòng thứ tám (BR-GOA-91, dạng không biết) giữ câu cũ.
- FA-RUL-20. Lead-in của một mệnh đề repair. Prompt repair yêu cầu một mệnh đề hoàn thành "The request is rejected when …", và model có thể trả về cả lead-in. Một "The request is rejected when" hoặc "Rejected when" ở đầu (mọi kiểu chữ, và dạng vi) bị bỏ khỏi một mệnh đề repair trước khi nó được đặt sau "when"; một mệnh đề chỉ là lead-in trở thành rỗng. Một phát biểu không bao giờ đọc "when The request is rejected when …". Kiểm định vòng 12: 21 lần gặp ở vòng 11, 0 sau đó.
- FA-RUL-21. Điều kiện error code trên một guard không bị remap. Một guard không bị remap giữ `Rejected with "<message>"` (X4 M5 giữ nguyên). Một ngoại lệ hẹp: khi điều kiện của guard là phép so sánh error code, tức là một thuộc tính hoặc kết quả call tên `sqlstate`, `pgcode`, `errno` hoặc `code` được so với một literal, điều kiện được thêm vào dưới dạng code span (ví dụ `getattr(cause, "sqlstate", None) == "55P03"`). Mọi điều kiện khác trên một guard như vậy không được thêm. Quyết định theo ủy quyền của owner, đóng Q-FA-15 **(author's call)**. Xác nhận trực tiếp ở slice 23 (BR-GEN-50 hiển thị điều kiện 55P03).
- FA-RUL-22. "Given" và "supplied" theo từng operand. Việc từ chối của FA-RUL-17 được quyết định theo từng operand. Các operand được đọc từ điều kiện nguồn của chính rule (dạng được chọn bởi FA-RUL-23), và từ điều kiện đã ghi của fact chỉ khi dạng nguồn không cho gì. Một operand được khớp trong một câu theo tên đã diễn đạt của nó và theo gốc của nó không có `_id` ở cuối (`goal_id` khớp "goal", "goal id"). Gốc có một hoặc hai chữ cái bị bỏ qua (`Task.id` sẽ cho "id", `.is_` sẽ cho "is"). Chỉ mệnh đề chứa từ "given", "supplied", "provided" hoặc "in the request" được tìm; các mệnh đề kết thúc ở dấu phẩy, dấu chấm phẩy, "and", "or", "when", "if", "unless", "while", "because" hoặc "but". Câu bị từ chối khi mệnh đề đó nêu một operand không có tag `payload`. Nó được giữ khi nó chỉ nói "given" về một operand `payload`, kể cả khi rule cũng có một operand `db`. Giới hạn đã biết: một mệnh đề nêu một operand payload và cả các từ của một operand `db` vẫn bị từ chối.
- FA-RUL-23. Điều kiện nguồn và điều kiện từng phần. Văn bản điều kiện của một rule là dạng nguồn (dạng dài nhất của raise site). Một dạng từng phần chỉ thay điều kiện đã ghi khi nó có ít nhất bằng số phép so sánh của điều kiện đã ghi; một điều kiện đã ghi có nhiều phép so sánh hơn hẳn được giữ (BR-GEN-65 mất bốn trong tám phần của nó trước quy tắc này). Một điều kiện đã ghi chỉ là một placeholder không có phép so sánh nào thì được thay. Tác động thực tế không ổn định: vòng 14 lại cho thấy BR-GEN-65 với 4 trong 8 check, dù slice 26 đã cho thấy cả 8 (Q-FA-16). **(unverified: chưa truy vết nguyên nhân)**
- FA-RUL-24. Code span và escape trong ô. Một ô bảng được tách thành các code span (một chuỗi dấu backtick được đóng bằng một chuỗi cùng độ dài, trên một dòng) và văn bản. Bên trong một span, văn bản được dựng từ nguồn thô và không bị HTML-escape; chỉ `|` được escape (một lần, không bao giờ gấp đôi) và span được bao bằng dấu backtick. Bên ngoài một span `<`, `>` và `|` được escape như trước (FA-PRF-16, AC-133). Một span vắt qua một dấu xuống dòng không được khớp, nên `<` của nó bị escape (an toàn, nhưng hiển thị `&lt;`). Điều này loại bỏ `&lt;=` xuất hiện trong 8 code span ở vòng 13.
- FA-RUL-25. Id fact riêng cho các rule cùng một key. Các fact rule chung một fact key nhưng khác điều kiện hoặc message nhận id riêng: một chỉ số trùng được thêm vào id và không bao giờ vào key, nên không page nào hiển thị nó. Điều này áp dụng cho các fact `rule.validation` và `rule.guard` (hai check export có key `export_page.owner_kind_limit` và message khác nhau là hai rule, mỗi rule cite file của chính nó: BR-GEN-68 và BR-GEN-70). Các rule có điều kiện và message bằng nhau vẫn là một rule với một id. Mọi kind fact khác vẫn gộp theo key (một entity được khai báo trong một web type và trong một backend model vẫn là một entity). Citation của rule và các dòng Traceability được giải quyết theo id fact, và các fact validation của constraint `custom` cũng nhóm theo message của chúng. Đợt X10b ban đầu thêm hậu tố vào key của mọi fact va chạm; điều đó tách entity Task thành hai lifecycle và hiển thị `#n` trong Traceability (slice 24), và đợt Z1 hoàn nguyên về id của chỉ các fact rule (slice 25). Đợt Z2 mở rộng id sang các fact guard (slice 26).
- FA-RUL-26. Qualifier được giữ. Một câu của model cho một rule bị từ chối (rồi được sửa, và nếu bản sửa cũng bị từ chối, phát biểu do code dựng thêm điều kiện của raise site dưới dạng code span) khi một operand trong điều kiện của rule có segment cuối phân biệt mà câu không nêu trong khi câu nêu phần gốc. Các segment của một operand thuộc tính được tách theo `_`; các đuôi chung `id`, `at`, `on`, `value` và `data` bị bỏ trước; phải còn ít nhất hai từ. Nếu từ cuối còn lại (`hash` trong `token_hash`) không có từ nào trong câu và một từ trước đó (`token`) có, câu bị từ chối. Một từ được coi là có mặt khi khớp tiền tố 5 chữ cái, nên một từ gần nghĩa được tính là đã nêu. Giới hạn đã biết: `expires_at` còn một từ sau khi bỏ đuôi chung, nên không được phủ. Đây là câu trả lời một phần cho Q-FA-11, chỉ với qualifier của chuỗi thuộc tính. Đợt X11. Thực tế ở vòng 14: BR-AUT-13 và BR-AUT-10 giữ qualifier của chúng.
- FA-RUL-27. Dạng guard try/except-raises. Một `try` có body là một statement chứa một call, và có mệnh đề `except` raise một exception khác, là một guard. Điều kiện của nó được dựng bằng code, không có call model, dưới dạng code span "`<call> raises <E1> or <E2>`" (các type bị bắt, nối bằng "or"), ví dụ `ZoneInfo(filter.timezone) raises ZoneInfoNotFoundError or ValueError`. Một `raise` trần hoặc `raise e` trong mệnh đề `except` vẫn không được nhận ra và không cho guard. Một `try` body nhiều hơn một statement vẫn là form unknown. Đợt X11; điều này giải quyết BR-GOA-91. Thực tế ở vòng 14: BR-GOA-91 hiển thị dạng này và "If the condition is not met" xuất hiện 0 lần.

### 4.4 Vòng đời entity

- FA-STM-01. Một fn.state_machine cho mỗi (entity, field status): state = mọi giá trị của enum (hoặc mọi literal đã thấy); transition từ rule.state_transition, mỗi cái được gắn nhãn bằng các title use case thực hiện nó; state khởi đầu = default của field, phép gán trong constructor hoặc default của cột; state cuối = các state không có transition đi ra.
- FA-STM-02. Được code render thành stateDiagram-v2; một transition không có from được vẽ từ một pseudo-state [any]; các giá trị không có transition đi vào được liệt kê dưới "States without a recorded transition" (không khẳng định rằng không có, FA-UC-16).
- FA-STM-03. Một machine cho mỗi (entity, field status) trên mọi khai báo của entity (ORM model, schema, client type): state là hợp của chúng, theo thứ tự của lần liệt kê đầu tiên; state khởi đầu là default của cột, nếu không thì default được khai báo đầu tiên.
- FA-STM-04. State đến từ enumeration của field (FA-SIG-08): kiểu được khai báo của field, nếu không thì một enumeration tên <Entity><Field> sau chuẩn hóa (TaskStatus cho Task.status).
- FA-STM-05. Một giá trị không phải hằng thuần (một call như now(), null, một biểu thức) không phải một state. Một field chỉ có các "transition" như vậy, và không có tên theo mẫu status, thì không có lifecycle (một timestamp soft-delete là một effect, không phải một state).
- FA-STM-06. Phép gán tự do. Khi một fact state.assign (không phải on_create) nằm trên walk của một use case, machine ghi use case đó vào free_in[] và page nêu, do code: "The server accepts any of the states above when the <field> is changed in: <use case titles>. A screen may offer fewer values." Khi call site client của một use case truyền literal cho field (một checkbox gửi done hoặc todo), page thêm "<use case title> sends: <values>." kèm call site làm bằng chứng. Khi các guard trên các walk đó nhắc tới field, một con trỏ tới danh sách rule của page theo sau.
- FA-STM-07. Các phần của page: States (danh sách, state khởi đầu được đánh dấu) · Changes of State (các transition và câu của FA-STM-06) · Rules That Depend on the State (các rule có điều kiện nêu field hoặc một giá trị của nó; tối đa 12) · Diagram (chỉ khi có ít nhất một transition) · Traceability (chỉ khi có dòng). Một machine không có state, không có transition và không có giá trị khởi đầu thì không cho page.
- FA-STM-08. State và thứ tự. Các state của một field là mọi literal được gán cho nó, mọi literal được so sánh với nó, và mọi literal được truyền làm đối số mà parameter của nó về sau được gán cho field (một hop). Một cạnh thứ tự a → b được vẽ khi, trong một hàm, một nhánh được bảo vệ bởi `<o>.f == "a"` (hoặc một ánh xạ dict hay match từ "a" tới một call hoặc giá trị) dẫn tới một phép gán "b" cho cùng field, hoặc tới một call truyền "b" vào một parameter được gán cho field (một hop vào một helper). Một chuỗi được vẽ khi code đặt các state theo thứ tự trên cùng một path. Khi không tìm thấy cạnh nào, các state được liệt kê không có cạnh dưới câu "The order of these states is not determined from the code." (một câu về sự vắng mặt được phép: nó định tính một diagram). Một field mà các giá trị được gán không phải literal (kết quả call như `datetime.now(...)`, biểu thức) không phải là state field (FA-STM-05): không có lifecycle, và không có rule "can change from any state to <expression>". Tập state khi không có enumeration là tập các state mà code nêu tên.
- FA-STM-09. From-state theo dominance. From-state của một transition được lấy từ một phép so sánh dominating trong cùng hàm, cộng một hop tới các caller: các tập from của caller được nối bằng hợp, vì caller nào cũng có thể là nguồn gốc. Khi không tìm thấy nguồn gốc, không cạnh `ANY` nào được vẽ và không câu nào về nguồn gốc được viết; bản ghi là "The state is set to <to> in: <use case titles>". Văn xuôi của "Changes of State" chỉ do template dựng.
- FA-STM-10. Rule phụ thuộc state, khớp chỉ theo văn bản code. Một rule chỉ được liệt kê dưới "Rules That Depend on the State" (FA-STM-07) khi tên field hoặc một trong các giá trị của nó (một tên state được trích dẫn) xuất hiện trong văn bản code của rule: điều kiện guard của nó, điều kiện raise site của nó, hoặc các biểu thức của các field mà nó đọc (văn bản điều kiện hoặc biểu thức của các fact nguồn của nó). Phát biểu của rule không bao giờ được tìm, vì nó là văn bản của model và có thể trích một state mà code không kiểm tra. Vòng 11 liệt kê một rule goal-progress dưới lifecycle Goal vì lý do đó; vòng 12 thì không.

### 4.5 Permission matrix

- FA-PRM-01. fn.permission_matrix: hàng = role, cột = use case nhóm theo capability; một ô là "allowed" khi một auth.permission cấp role đó trên action, screen, endpoint hoặc handler của use case. Permission cấp screen và cấp class được kế thừa xuống dưới. Một ô được đánh dấu "UI only" khi việc cấp hoặc giới hạn chỉ tồn tại ở layer ui (ui_only_permission).
- FA-PRM-02. Khi không có fact auth.* nào, ma trận được thay bằng câu "Permissions were not determined from code" (FA-UC-16).

### 4.6 Test scenario

- FA-TST-01. fn.test_scenario cho mỗi use case, do code sinh:

| Id | Scenario | Kết quả mong đợi |
|---|---|---|
| TS-<UC>-01 | main flow | postcondition và message thành công |
| một cho mỗi exception | điều kiện xảy ra | outcome; không có thay đổi dữ liệu khi guard đứng trước các write |
| bộ biên cho mỗi validation số hoặc độ dài | các giá trị min−1, min, max, max+1 (một bảng) | bị từ chối / được chấp nhận |
| một cho mỗi role không có permission | actor thiếu permission | bị từ chối hoặc action không hiển thị |
| một cho mỗi state nằm ngoài from | entity ở state khác | bị từ chối với message của guard |

  Tối đa 30 mỗi use case (một bộ biên tính là một).
- FA-TST-02. Độ phủ hiện có: các fact test.case có target giao với handler hoặc reach của use case được liệt kê. Các từ được so sánh sau khi bỏ stop word và stem phần còn lại. Một test được liệt kê đánh dấu tối đa một scenario của use case là "likely covered": scenario có overlap coefficient |A∩B| / min(|A|, |B|) cao nhất giữa các từ trong tên test và các từ điều kiện hoặc message của scenario, khi giá trị đó ≥ 0.5 (hòa thì theo Jaccard, rồi id của scenario). Một test có tên chứa từ phủ định (reject, fail, throw, invalid, deny, error, not, cannot, without, forbidden, unauthorized) không bao giờ đánh dấu scenario luồng chính. Một scenario không được test nào đánh dấu có ô coverage để trống; page không nói rằng thiếu một test (FA-UC-16; thay đổi ở 1.3: có các unit test của schema mà việc khớp tên không tìm ra). Page nêu rằng độ phủ được ước lượng từ tên.
- FA-TST-03. Title và các bước của scenario dùng cùng các template theo ngôn ngữ như FA-UC-07; không cần call LLM.
- FA-TST-04. Bổ sung ở 1.4. Một stored-data check (FA-UC-28), một dòng bị pre-empt (FA-UC-29) và một guard bị loại bởi FA-UC-22 hoặc FA-UC-33 không cho scenario. Kết quả mong đợi của một scenario là văn bản "Shown to the user" đã gắn (FA-UC-36) khi có, nếu không là message của server. Một dòng chỉ được viết khi nó có nội dung. Trong bảng biên của FA-TST-01, giá trị và kết quả của mọi dòng được escape như trong FA-PRF-14 (FA-PRF-16).

### 4.7 Diagram do code dựng

- FA-DGM-01. Mọi diagram của profile này đều do code dựng từ functional model, dưới dạng văn bản Mermaid. Không LLM nào viết văn bản diagram. Nhãn của một node là business name của mục (tên entity, title use case, tên actor), không bao giờ là một câu mô tả, cắt ở 40 ký tự. Nhãn được escape để diagram parse được với mọi văn bản của repository (dấu nháy, ngoặc, pipe, `#`, `<`, `>`); một diagram không qua kiểm tra cú pháp của FR-GEN thì không được in.
- FA-DGM-02. Luồng use case (sequenceDiagram) trên mọi page Use Case. Participant: actor, UI (chỉ khi có screen), System, Data (chỉ khi có read hoặc write), mỗi hệ thống bên ngoài một participant. Một message cho mỗi bước main-flow, theo thứ tự; write và read đi System → Data kèm tên entity; tối đa 4 exception làm nhánh `break` sau bước mà chúng theo sau, gắn nhãn bằng phát biểu rule ngắn. Các exception bị FA-UC-22 loại không cho nhánh.
- FA-DGM-03. Feature map (flowchart LR) trên mọi page Feature: actor → use case → entity, cạnh tới entity được gắn nhãn C, R, U, D từ các bước write và read của use case; cạnh chỉ đọc là nét đứt. Tối đa 12 use case, sau đó map được tách theo entity.
- FA-DGM-04. Screen navigation (flowchart) trên page Feature khi các screen của capability có ít nhất một ui.navigation giữa chúng. **(unverified: không có cạnh nào như vậy bên trong một capability trong slice của thử nghiệm.)**
- FA-DGM-05. Data (erDiagram) trong section Data của page Feature: các entity của capability với tối đa 12 thuộc tính mỗi entity (tên, kiểu, dấu "state" trên field status), và các relation từ khóa ngoại. Một relation qua một key nullable được vẽ là optional.
- FA-DGM-06. Context map (flowchart) trên System Overview: actor → capability → hệ thống bên ngoài, cạnh lấy từ các use case.
- FA-DGM-07. Lifecycle (stateDiagram-v2): FA-STM-02.
- FA-DGM-08. Một diagram thay thế văn bản. Một section đã có diagram hoặc bảng không mang thêm một đoạn lặp lại nó (FA-PRF-12).

---

## 5. Profile functional@1

- FA-PRF-01. Được bật cho mỗi workspace bằng wiki.profiles: [wiki, functional] (mặc định [wiki]). Các profile dùng chung kết quả S1–S5c; planning, writing, validation, publishing và evaluation chạy theo từng profile; page được lưu cùng profile của nó; các profile publish vào một cây wiki cho mỗi repository (FA-PRF-10), và một run của một profile chỉ di chuyển phần của profile đó.
- FA-PRF-02. Các loại document:

| # | Document | Phạm vi | Page key | Dựng từ | LLM viết |
|---|---|---|---|---|---|
| 1 | System Overview | repo | fn-overview | Brief | phần tường thuật từ digest |
| 2 | Actors and Permissions | repo | fn-actors | actor, permission matrix | một đoạn cho mỗi actor |
| 3 | Feature | capability | fn-feature--<cap id> | capability, các use case, screen, entity của nó | mô tả, cách các phần khớp nhau |
| 4 | Use Case | use case command | fn-uc--<uc id> | fn.use_case | đầu ra của FA-UC-06, không gì khác |
| 5 | Screen Specification | screen | fn-screen--<screen key> | fn.screen_spec | purpose và ghi chú sử dụng |
| 6 | Business Rules Catalogue | capability | fn-rules--<cap id> | fn.rule | không có (các phát biểu đã được diễn đạt) |
| 7 | Entity Lifecycle | entity có state machine | fn-lifecycle--<entity> (fn-lifecycle--<entity>-<field> khi entity có nhiều machine) | fn.state_machine | một câu cho mỗi transition (FA-STM-07) |
| 8 | Jobs, Notifications and Integrations | repo | fn-background | job, consumer, notify.send, hệ thống bên ngoài | mô tả nghiệp vụ của từng cái |
| 9 | Test Scenarios | capability | fn-tests--<cap id> | fn.test_scenario | không có |
| 10 | Business Glossary | repo | fn-glossary | glossary của Brief, thing label | không gì ngoài FA-BRF-15 |
| 11 | Open Questions | repo | fn-open-questions | unknown | không có |

- FA-PRF-03. Depth. comprehensive: một page cho mỗi use case command (tối đa functional.max_use_case_pages, 150; vượt quá thì các use case có ít bước nhất giữ làm section của page Feature của chúng), một page cho mỗi screen (tối đa 80, sau đó nhóm theo capability). concise: use case và screen là các section của page Feature; không có page riêng. Use case query luôn là một bảng trên page Feature. functional.max_pages (250) giới hạn trên của profile.
- FA-PRF-04. Outline (H2 bắt buộc):
  - Use Case: Summary (bảng: id, goal, actors, trigger, confidence) · Flow (diagram, FA-DGM-02) · Preconditions · Main Flow · Alternative and Exception Flows (bảng: When · Result · Shown to the user · Rule) · Postconditions · Business Rules · Screens · Test Scenarios (link) · Open Questions (khi có) · Traceability.
  - Screen Specification: Purpose · Layout (wireframe khi có) · Fields · Actions · Navigation · Messages · Traceability.
  - Feature: What it is for (tối đa 2 câu, rồi feature map, FA-DGM-03) · Who uses it · Use Cases (bảng) · Screens (bảng, navigation diagram, mock screen kèm bảng element của chúng, FA-SCR-02..06) · Data (FA-DGM-05) · Rules (link) · Open Questions · Traceability.
  - System Overview: Purpose and Scope (tối đa 3 câu) · Context map (FA-DGM-06) · Capabilities (bảng: capability, what it does, actors, use cases) · Actors · Roles and Permissions (ma trận của §4.5; chỉ khi tìm thấy role; chỉ cho thử nghiệm, Appendix A quy tắc 3) · External systems · Open Questions.
- FA-PRF-05. Quy tắc viết, bổ sung cho FR-GEN-40:
  1. Ngôn từ nghiệp vụ; phần thân không có identifier của code, đường dẫn file hay tên framework. Chúng chỉ xuất hiện trong section **Traceability**, dưới dạng bảng item → code location có citation.
  2. Mỗi đoạn, dòng bảng và bước vẫn có bằng chứng; publisher render citation của profile này thành các link "Evidence" thu gọn.
  3. Cách diễn đạt theo confidence (§3.6); mọi page có nội dung inferred hoặc unknown hiển thị một ghi chú confidence ở đầu.
  4. Hành vi chỉ đến từ functional model: writer không thêm bước, rule, role hay state (FA-UC-07 cho use case; với các page khác, validation xóa các câu nêu role, state, id rule hay id use case không có trong context của page).
- FA-PRF-06. Check rò rỉ code (validation): ngoài Traceability, một token bằng tên symbol của graph ở dạng camel case, snake case hoặc dạng dấu chấm (≥ 2 phần), hoặc một path của snapshot, là rò rỉ; câu đó đi vào repair theo section một lần, rồi token bị thay bằng nhãn nghiệp vụ hàng đầu của nó.
- FA-PRF-07. Repo không có UI (service, embedded): document 5 (Screen Specification) bị bỏ qua; use case đến từ endpoint, job, consumer, ISR và task với actor là system, timer hoặc device; "screen" trong outline được thay bằng "interface".
- FA-PRF-08. Context cho các page này chủ yếu là các bản ghi có cấu trúc, không phải code. Đoạn trích code chỉ được đưa vào cho các điều kiện cần diễn đạt (±5 dòng). Chi phí điển hình cho mỗi repo có 40 screen và 120 use case: ~120 call use case (≤ 4K vào, ≤ 1K ra), ~10 batch rule, ~60 call page; khoảng 40–80% số token của wiki developer cho cùng repo.
- FA-PRF-09. Hiển thị citation. Một câu hoặc ô bảng hiển thị tối đa 2 citation; một citation được hiển thị bằng hai đoạn path cuối và khoảng dòng; các câu liên tiếp có cùng citation hiển thị chúng một lần, sau câu cuối. Section Traceability liệt kê mọi khoảng bằng chứng không giới hạn. Các mục danh sách chỉ nêu một actor hoặc một role không mang citation.
- FA-PRF-10. Một cây wiki. Các page của profile này được publish vào cây wiki của repository như một section cấp cao nhất "Functional Specification", đặt sau các section của profile Wiki, với các subsection System · Features · Use Cases · Business Rules · Lifecycles · Test Scenarios · Open Questions. Một run của một profile chỉ thay các page và section của profile đó; page của profile kia giữ nguyên từng byte. Gỡ phần functional để lại cây của profile Wiki như cũ. FA-PRF-01 nêu cùng điều này từ 1.2 (quyết định D-37, §8).
- FA-PRF-11. Các page Feature và System Overview nhận, ngoài Brief, các title và goal của các use case của capability và các phát biểu của rule của nó (chỉ các rule đã được diễn đạt), để văn bản của chúng mô tả hành vi và không phải một danh sách nguồn.
- FA-PRF-12. Bớt văn xuôi. Code cắt văn bản purpose của LLM theo các giới hạn của FA-PRF-04 (một câu kết thúc ở dấu chấm theo sau là một khoảng trắng; một citation sau dấu chấm ở lại với câu của nó; một dấu chấm trong citation hoặc trong một số không kết thúc câu). Exception là một bảng, không phải các đoạn văn. Một đoạn chỉ lặp lại một bảng hoặc diagram của cùng section thì không được viết. "Who uses it" liệt kê các actor của các use case của capability khi Brief không cho capability actor nào.
- FA-PRF-13. Tên. Title page, ô bảng và văn bản bước dùng business name của entity chỉ khi nó có tối đa 4 từ và không kết thúc bằng dấu chấm; nếu không chúng dùng tên entity (một câu mô tả không phải là một cái tên).
- FA-PRF-14. Escape. Các page của module này được render với raw HTML được bật. Mọi văn bản đến từ repository hoặc từ LLM và được đặt vào một page (nhãn, message, title, nhãn thay thế của FA-PRF-06, văn bản mock, nhãn diagram) MUST được escape để không tag HTML nào có thể bắt đầu; raw HTML duy nhất trên một page là markup mock do code dựng (FA-SCR-02).
- FA-PRF-15. Trình bày do code (1.4). (1) Một route path giữ dạng `{param}` của nó trong một code span ("DELETE /api/v1/auth/sessions/{session_id}"); nó không bị chuyển thành lời. (2) Một placeholder `{name}` trong một nhãn UI trở thành "(name)", một kiểu ở mọi nơi; một placeholder đếm cho "Proposed milestones (count)", không bao giờ ngoặc kép đôi. (3) Identifier được tách thành từ và viết thường; các từ không bao giờ bị dính ("expectedrevision" là lỗi); một hằng CamelCase hoặc UPPER_SNAKE không bao giờ là entity trên một page và không bao giờ là phát biểu rule. (4) Nhãn entity kết hợp là một node cho mỗi entity trong map và "A and B" trong văn bản. (5) Một nhãn không bao giờ bị cắt giữa một từ: ở ranh giới từ với "…", hoặc không cắt khi nó dài tối đa 60 ký tự. (6) Một bước check trên nhiều subject đọc "The system checks <subject 1> and <subject 2>."; subject trùng trong một bước bị bỏ. (7) Ô Goal của một bảng use case không bao giờ rỗng (goal template điền vào). (8) Một ".;" thô được viết ";".
- FA-PRF-16. Escape, các dòng biên. FA-PRF-14 đúng cho mọi ô bảng không ngoại lệ. Các cột giá trị và kết quả của các dòng giá trị biên của FA-TST-01, mang văn bản của repository, đã không được escape trước 1.4; một lần review bảo mật tự động đã tìm ra điều này. Cả hai cột được escape như mọi ô khác.

---

## 6. Bổ sung cho evaluation

- FA-EVAL-01. Các check coverage L0 của profile (như check của pack, each_mentioned_in): mọi ui.screen nằm trong một page Screen Specification hoặc Feature; mọi write entry nằm trong một use case; mọi fn.rule nằm trong một catalogue; mọi auth.role nằm trên page Actors; mọi rule.state_transition nằm trong một lifecycle; mọi unknown open nằm trên page Open Questions.
- FA-EVAL-02. L1 bằng code (FR-EVAL-10): "role R can do U" đối chiếu với ma trận; "status goes from A to B" đối chiếu với các transition; "field F is required / at most N" đối chiếu với fn.rule; "message M is shown" đối chiếu với văn bản ui.message.
- FA-EVAL-03. Template probe L2 (trả lời từ fact): "Which roles can {use case}?" · "What happens when {exception condition}?" → văn bản message · "Which states can {entity} move to from {state}?" · "Which screen is used to {use case}?" · "Is {field} required on {screen}?" · "What does {abbreviation} mean?".
- FA-EVAL-04. Các chỉ số Brief trong run report: số mục theo confidence, removed_sentences, unknown được nêu / đã giải quyết / còn mở theo kind, tỷ lệ đồng thuận khi đặt tên, tỷ lệ use case có ghi chú truncated_flow, tỷ lệ câu bị thay bằng template (FA-UC-07/08).

---

## 7. Settings, dữ liệu, job, kiểm thử chấp nhận

**Settings** (workspace): wiki.profiles (string[], mặc định ["wiki"]), brief.consensus_votes (3; 1–5, lẻ), brief.max_questions (20; 0–50), brief.review (off | on, mặc định off), functional.max_use_case_pages (150), functional.max_pages (250).

**Dữ liệu.** brief(run_id, repo_id, body JSONB, digest TEXT, stats JSONB, PRIMARY KEY(run_id, repo_id)); brief_alias(repo_id, item_kind, item_id, member_keys JSONB, name, last_run_id); brief_question(id, repo_id, kind, subject, question, impact, status, answer, evidence JSONB, answered_by, run_id). Functional model dùng bảng fact (các kind fn.*, biz.label). wiki_page có thêm profile trong key.

**Job.** repo.facts (+S3b) → run.link (+S4b) → repo.summarize → repo.rollup → repo.brief (llm, timeout 30 phút) → repo.functional (llm, 30 phút; chỉ với profile functional) → repo.plan theo từng profile → các page. Mọi call của một bước chạy song song trong parallel_requests.

**API.** GET /api/workspaces/{ws}/repos/{repo}/brief (bản ghi), GET …/brief/questions (exception queue), POST …/brief/questions/{id}/answer (admin workspace; được lưu làm guidance).

**Kiểm thử chấp nhận** (giai đoạn P1d):

| ID | Kiểm thử |
|---|---|
| AC-70 | Labels: button "Duyệt đơn" trong fixture gắn với một action gán operation label đó cho handler của endpoint và method của service trên flow của nó; một helper được 6 action tới chỉ giữ nhãn identifier của nó |
| AC-71 | Kiểm chứng Brief: một câu của vote "uses Kafka [E2]" mà không có fact messaging nào bị xóa và được đếm |
| AC-72 | Đồng thuận: ba tên không liên quan từ LLM giả cho tên fallback và một unknown capability_naming; hai vote khớp nhau cho tên của chúng |
| AC-73 | Tự giải quyết: một unresolved_contract trên dollar-brace {payment.url} được giải quyết từ file compose với một quote đã kiểm chứng; một câu trả lời có quote không nằm trong các đoạn trích vẫn open |
| AC-74 | Use case: fixture "approve order" cho ra actor MANAGER, precondition status PENDING, các bước check stock → update order → transition PENDING→APPROVED → notify, exception "insufficient stock" kèm message của nó, postcondition |
| AC-75 | Khóa bước: một đầu ra LLM có thêm một bước bị từ chối; sau retry page dùng các câu template; các bước và thứ tự bằng với model |
| AC-76 | Rule: một rule required ở UI, API và DB gộp thành một rule có ba layer; độ dài tối đa UI 50 so với độ dài cột 30 được gắn cờ là inconsistency |
| AC-77 | Lifecycle: các cạnh của diagram bằng các fact transition; một giá trị enum không có transition đi vào được liệt kê |
| AC-78 | Permission: ma trận bằng các fact auth.permission; một button bị ẩn theo role mà endpoint của nó không có permission được đánh dấu "UI only" |
| AC-79 | Test scenario: các scenario main, theo từng exception, biên, role và state được sinh ra; một test hiện có tên shouldRejectWhenStockEmpty đánh dấu scenario khớp là "likely covered" |
| AC-80 | Rò rỉ code: một câu ở phần thân chứa OrderService.approve được repair hoặc thay bằng nhãn nghiệp vụ; Traceability giữ nguyên identifier |
| AC-81 | Một fixture chỉ có backend cho ra use case từ endpoint và một job theo lịch với actor system và timer và không có page Screen |
| AC-82 | Bật functional trên một repo đã xử lý cho wiki thêm 0 call summarizer cho file và dùng lại Brief |
| AC-83 | Hai run với cùng đầu vào và một LLM xác định cho id Brief, id use case và id rule giống hệt nhau; đổi tên một entry vẫn giữ id capability |
| AC-84 | Giải quyết call: một handler create_task trong routes gọi public.create_task qua một import có một cạnh exact tới hàm trong public; khi import trỏ tới một file không có hàm đó thì call là unknown và không có cạnh nào tới file của chính caller |
| AC-85 | Type use: một handler có tham số kiểu class TaskCreate nhận các validation của class đó trong use case của nó; một class thứ hai trong cùng file có giới hạn khác trên một field cùng tên không xuất hiện |
| AC-86 | Nhãn: key title được dùng trong một file khai báo namespace tasks được giải quyết thành văn bản của locales/en-us/tasks.json cho ngôn ngữ en; một văn bản message không bao giờ là nhãn của screen |
| AC-87 | Client call: createTask() được gọi từ một submit handler của form và fetchTasks() được gọi khi load cho ra hai use case; action "Load current task" bị từ chối làm trigger của createTask (không có động từ chung); một call PATCH được dùng bởi một checkbox và bởi một form cho ra hai use case |
| AC-88 | Capability và goal: một handler create-task cũng tính lại một goal ở component khác được xếp vào capability task, goal của nó nêu task, và việc cập nhật goal là một side effect có điều kiện được diễn đạt bằng "may" |
| AC-89 | Error handler dùng chung: một wrapper ánh xạ NotFound và Conflict cho "not found" với delete-task (được raise trên walk của nó) và không cho exception như vậy với create-task |
| AC-90 | Không có sự vắng mặt: một use case có walk không có write không in "no data is changed"; một use case có một bước kết thúc bằng dòng coverage; không page nào chứa "found in code" |
| AC-91 | Cách diễn đạt rule: min_length=1, max_length=500 trên một text cho "… must be between 1 and 500 characters long"; max_length=100 trên một list cho "… may contain at most 100 items"; một guard có message M cho Rejected with "M" when … với M nguyên văn |
| AC-92 | Permission: một handler có guard được inject require_workspace_write nhận một fact auth.permission và precondition "Requires workspace write." |
| AC-93 | Lifecycle: một entity khai báo trong ba file với status có kiểu là một literal alias sáu giá trị cho ra một machine sáu state theo thứ tự nguồn và default của nó làm state khởi đầu; một phép gán deleted_at = now() không cho machine; task.status = next_status trên walk của "Edit task" cho ra câu phép gán tự do nêu use case đó |
| AC-94 | Citation: không câu nào hiển thị quá 2 citation ngoài Traceability; hai câu liên tiếp có cùng citation hiển thị chúng một lần |
| AC-95 | Một cây: sau một run functional trên một repo có profile Wiki đã publish, các page Wiki giữ nguyên từng byte, cây có thêm một section cấp cao nhất "Functional Specification", và gỡ phần functional khôi phục cây trước đó |
| AC-96 | Branch qualifier: một guard bên trong if payload.plan: xuất hiện trên use case create như một exception kết thúc bằng "only when a plan is given", sau các exception không có qualifier |
| AC-97 | Actor và nhãn: một endpoint được gọi từ một screen có actor human của screen đó, không phải "External client"; một dependency get_redis không cho precondition; TaskCreate.title và GoalCreate.title được gắn nhãn "Task title" và "Goal title" khi chỉ có một form milestone gắn một field title |
| AC-98 | Chiều của guard: if not set(a).issubset(b): raise E("M") cho một phát biểu từ chối khi tập không phải tập con, cả khi LLM trả lời với cách diễn đạt ngược lại với một cờ negated đã ghi; một dạng không nhận ra cho khung trung tính |
| AC-99 | Internal check: một guard nằm hai call dưới handler trong một helper được ba entry chạm tới được liệt kê dưới "Internal checks" và không có test scenario; guard của cùng helper đó với message "CSRF token is invalid" vẫn là một exception |
| AC-100 | Guard do code tìm thấy: `if not ok: raise HTTPException(403, detail=_PASSWORD_INCORRECT)` nằm ngoài mọi khoảng đã trích xuất cho ra một rule.guard với message của hằng, và use case có walk chứa hàm đó liệt kê nó như một exception; use case có walk không chứa hàm đó thì không |
| AC-101 | Reachability, literal: một helper từ chối nhiều hơn 100 id; một use case gọi nó với `[task_id]` không có exception, nhánh hay test scenario như vậy, và unreachable[] nêu guard cùng lý do |
| AC-102 | Reachability, đối số bị bỏ: một guard dưới `if idempotency_key is not None` vắng mặt khỏi use case create có call bỏ đối số đó, và có mặt trong use case truyền một giá trị |
| AC-103 | Reachability, hai đường: một helper được hai đường call của một use case chạm tới và chỉ một đường truyền một list một phần tử; guard vẫn ở lại |
| AC-104 | Reachability, khử trùng: một guard từ chối các id trùng vắng mặt khỏi một use case truyền `sorted(set(ids))` |
| AC-105 | Actor: một endpoint có `require_workspace_write` cho "User with workspace write access"; một endpoint login chỉ có kiểm tra CSRF cho "Visitor"; cả hai từ đều không xuất hiện trong title |
| AC-106 | Shown to the user: client thử `status === 409` và hiển thị `t('task.conflict')` ở 3 dòng dưới; cả hai exception 409 của use case đều hiển thị văn bản đó; một exception có status 403 không hiển thị gì |
| AC-107 | Shown to the user, các từ chối: phép thử là `status === 409 && code === 'stale_revision'`: một exception có code khác không nhận văn bản; một phép thử status trong một hàm thuộc call khác không cho văn bản |
| AC-108 | Kết quả của route: service raise TaskConflict("revision is stale") và route bắt TaskConflict rồi raise 409 "Task changed elsewhere": dòng exception hiển thị 409 và message của route |
| AC-109 | Bước check: guard là `if not allowed: raise` và LLM viết "The system allows the owner": bước bị thay bằng "The system verifies <subject>." |
| AC-110 | Mock screen: một screen có 3 field và 2 action cho ra markup với các nhãn theo thứ tự nguồn, một action primary, không có element `input`, `select`, `textarea` hay `button`; một nhãn `<img src=x onerror=alert(1)>` xuất hiện đã được escape |
| AC-111 | Rule trên mock: Title của form Task chỉ hiển thị rule title của task, dù một rule của goal nêu một field "title"; hai rule độ dài trên một field hiển thị một dòng; một dòng "DueInstantOffsetRequired" không được hiển thị |
| AC-112 | Diagram: một use case có một screen, 4 bước, một write và 6 exception cho ra một sequenceDiagram với participant actor, UI, System, Data và tối đa 4 nhánh `break`; một entity có business name là một câu được gắn nhãn bằng tên entity; văn bản qua kiểm tra cú pháp |
| AC-113 | Page Feature: "What it is for" có tối đa 2 câu; các exception trên một page Use Case là một bảng với cột "Shown to the user" |
| AC-114 | Độ phủ: một scenario không có test khớp có ô coverage để trống; page không có câu nào nói rằng thiếu một test |
| AC-115 | Calculation: `progress = done * 100 // total if total else 0` cho "Progress is `done * 100 // total` when `total`, otherwise `0`" không có call LLM |
| AC-116 | Stored-data check. Given một guard mà mọi giá trị được kiểm tra đều là thuộc tính của các dòng được load từ storage, hoặc một biến vòng lặp trên các dòng đó, When page được dựng, Then dòng nằm trong bảng "Consistency checks on stored data", không nằm trong các exception, các nhánh break hay các test scenario. Given một guard kiểm tra một query parameter của route, Then nó là một dòng exception thường kèm nhánh của nó. Given một giá trị được kiểm tra có nguồn gốc chưa được chứng minh, Then dòng vẫn là exception thường |
| AC-117 | Dòng bị pre-empt. Given hai guard trên một path mà guard trước từ chối cùng trường hợp, When page được dựng, Then dòng sau bắt đầu bằng "Normally pre-empted by E<n>", không bị xóa, và không có test scenario. Given một guard bên trong lặp lại rule của một validator bên ngoài, Then một dòng mang "also checked later at <cite>" và rule bên trong không nằm trong danh sách rule |
| AC-118 | Status. Given một validator của class request-body và một app handler trả về một envelope message literal, Then Result đọc `422: "<envelope>" (detail: "<validator text>")`. Given một domain exception mà không route, router hay app handler nào ánh xạ, Then dòng nói 500 với "framework default", văn bản Shown của nó là fallback của client, và không dòng nào hiển thị status 0 (một status không biết hiển thị "—") |
| AC-119 | Dòng redirect. Given một callback handler mà sáu check đều kết thúc bằng một response với 303 literal và một error location literal, Then một dòng "any of the 6 checks of this step fails" với Result "Redirect to <location>" thay thế sáu dòng |
| AC-120 | Template write. Given một write nằm sau một nhánh ở component khác, Then bước, postcondition và mục side-effect đọc "The system may update <entity> (<fields>) when <gate>" và không mệnh đề nào nói lý do. Given một action trên failure path có handler đã biết, Then nó chỉ xuất hiện trong ô Result của dòng của handler đó |
| AC-121 | Dead guard. Given `if token: return …` theo sau trên cùng path bởi `if token is None: raise`, Then raise không cho dòng. Given một bất biến cần dữ liệu của module khác mới chứng minh được, Then dòng vẫn ở lại. Given một fact có hàm không nằm trên walk, Then nó không tham gia use case theo tên |
| AC-122 | Field Limits. Given `title` với min 1 trên một task model và `title` với min 1 trên một goal model, Then bảng có hai dòng, "Task title" và "Goal title", và không dòng nào xuất hiện hai lần; bảng có tối đa 20 dòng |
| AC-123 | Enabled/Disabled. Given `disabled={refreshing}`, Then ô đọc "Disabled when refreshing is set", không bao giờ "Enabled when". Given một điều kiện sáu operand dài tối đa 160 ký tự, Then nó được hiển thị nguyên; given một điều kiện dài hơn, Then nó bị cắt ở ranh giới operand và kết thúc bằng "…". Given một checkbox có `disabled` được vẽ trong một list item, Then ô tồn tại |
| AC-124 | Navigation và control. Given `router.push(\`/goals/${id}\`)`, Then tồn tại một fact ui.navigation với path `/goals/{id}`, và một path không có screen là một node external-path. Given một component cục bộ `TitleField` có root element là một `input` kiểu text, Then field của nó có control "text" chứ không phải "text (assumed)" |
| AC-125 | Fresh identity. Given một helper reconcile chỉ ghi một goal khi `new_task.id in stored_ids` và `new_task.id` đến từ `uuid4()` trong call này, Then use case create không có write, bước, postcondition hay dòng side-effect như vậy, và unreachable[] nêu lý do. Given một id được load từ storage trong cùng phép so sánh, Then write vẫn ở lại |
| AC-126 | Văn bản hiển thị. Given hai use case gọi cùng một hàm client từ hai screen, mỗi cái có văn bản lỗi riêng, Then mỗi dòng chỉ hiển thị văn bản đọc từ giá trị lỗi của mutation của chính nó, kể cả khi panel là một component anh em nhận lỗi qua prop. Given một văn bản trên một screen đọc một mutation khác, Then nó không được hiển thị trên use case này. Given không có binding, Then ô là "—" |
| AC-127 | Gộp rule. Given hai raise site có cùng message và điều kiện khác nhau, Then có hai dòng, mỗi dòng với điều kiện của site của chính nó. Given một request guard và một validator của response model có cùng message, Then request guard là dòng và validator không phải twin của nó. Given một login handler có một dòng throttle theo từng địa chỉ và một dòng lock cùng message, Then cả hai dòng vẫn còn |
| AC-128 | Remap theo từng use case. Given một route bắt một lỗi lock và raise 503, Then use case hiển thị 503 với điều kiện của raise site ("when the owner row lock is not available"), và id rule thô cùng văn bản 409 của nó không nằm trong danh sách rule của use case trong khi ô Rule của dòng khớp với danh sách. Given một exception "not found" không có message được raise mà route ánh xạ thành 404, Then id rule của nó vẫn ở trong danh sách |
| AC-129 | Nguồn gốc operand. Given một guard `task.goal_id != locator` trong đó `locator` là kết quả của một lần đọc không khóa ở caller, Then không phát biểu nào nói "supplied with the request"; given hai lần đọc (không khóa, rồi có khóa), Then phát biểu do code dựng nói "changed between the first read and the locked read" |
| AC-130 | Phát biểu. Given message "CSRF token is invalid" và mệnh đề của model "when the CSRF token is invalid", Then mệnh đề bị bỏ. Given một đối số đã được khử trùng và một phát biểu của model có "or repeat …", Then mệnh đề bị xóa. Given một dòng của hai rule mà mệnh đề của model bị thiếu, Then dòng đọc "<clause 1> or <clause 2>" và không bao giờ "If the condition is not met". Given `goal is None` sau một call `get` cho một goal, Then phát biểu đọc "the goal is not found" |
| AC-131 | Lifecycle. Given `phase` được đặt thành mười literal bởi các helper cách nhau một hop, Then cả mười là state và các cạnh theo thứ tự mà code đặt; given không có thứ tự, Then các state được liệt kê không có cạnh dưới "The order of these states is not determined from the code."; given `deleted_at = now()`, Then không có lifecycle. Given một state được đặt trong một hàm mà các caller có from-state khác nhau, Then tập from là hợp của chúng, và không cạnh `ANY` nào được vẽ |
| AC-132 | Placeholder. Given route `DELETE /api/v1/auth/sessions/{session_id}`, Then code span giữ `{session_id}`. Given một nhãn "Proposed milestones {count}", Then nó đọc "Proposed milestones (count)" không có ngoặc kép đôi. Given key `SESSION_COOKIE`, Then nó không phải là entity trên page nào |
| AC-133 | Escape. Given một message validation `<img src=x onerror=alert(1)>` đến một dòng giá trị biên (giá trị hoặc kết quả), Then ô hiển thị nó đã được escape và không tag HTML nào bắt đầu trong bất kỳ ô bảng nào của page |
| AC-151 | Rule phụ thuộc state (FA-STM-10). Given một rule có phát biểu của model trích state "completed" trong khi guard của nó đọc một cờ `completed` của milestone thuộc entity khác, When page lifecycle Goal được dựng, Then rule không được liệt kê dưới "Rules That Depend on the State". Given một guard có điều kiện kiểm tra `status == "active"`, Then nó được liệt kê. Given một calculation có biểu thức nguồn đọc status field, Then nó được liệt kê |
| AC-152 | Lead-in (FA-RUL-20). Given một câu trả lời repair "The request is rejected when the goal is not found" cho một guard, When phát biểu được dựng, Then nó đọc "… when the goal is not found" và không bao giờ "when The request is rejected when". Given một câu trả lời chỉ là lead-in, Then mệnh đề rỗng và điều kiện do code dựng được dùng |
| AC-153 | Nguồn của điều kiện của một dòng (FA-RUL-19). Given một dòng của một rule không có câu của model và mệnh đề của rule đã được diễn đạt, Then dòng đọc "If <clause>, the system shows …". Given một rule có mệnh đề bỏ sót một check mà raise site của nó có, Then code span của raise site được dùng. Given `goal is None` sau một call `get` thực hiện trên session, Then điều kiện là "the goal is not found". Given `row is None or row.expires_at <= now`, Then mỗi phần được xử lý riêng ("the <entity> is not found or `row.expires_at <= now`"). Given không có nguồn nào trong ba nguồn cho gì, Then "If the condition is not met" là trường hợp duy nhất mà câu đó xuất hiện |
| AC-167 | Cách nói not-found (FA-RUL-17). Given một guard `goal is None` sau `session.get(Goal, id)`, Then phát biểu nói "the goal is not found". Must not fire: given guard `locator is None and not await session.scalar(select(Task.id)…)` trong đó `locator` là `select(Task.goal_id)` (một select cột), Then các từ "not found" không được dùng cho `locator` và điều kiện được dựng từ code (BR-GOA-66). Một select của cột khóa chính `id` vẫn được tính là một tra cứu |
| AC-168 | Điều kiện error code (FA-RUL-21). Given một guard không bị remap, có một message và điều kiện `getattr(cause, "sqlstate", None) == "55P03"`, Then dòng đọc `Rejected with "<message>"` và điều kiện dưới dạng code span. Must not fire: given một guard không bị remap có điều kiện `x is None`, Then không điều kiện nào được thêm và dòng chỉ giữ message |
| AC-169 | "Given" theo từng operand (FA-RUL-22). Given guard của BR-GOA-46 (`goal_id` đọc từ database, `task_id` từ payload) và câu "Rejected when no goal is given and no task …", Then câu bị từ chối và điều kiện do code dựng được dùng. Must not fire: "Rejected when no task ID is given and the goal is absent" (chỉ một operand payload) được giữ; một rule có operand mà gốc của nó có hai chữ cái trở xuống không bị khớp theo gốc đó |
| AC-170 | Điều kiện từng phần (FA-RUL-23). Given một điều kiện đã ghi gồm 8 phép so sánh và một dạng từng phần gồm 4, Then cả 8 ở lại. Must not fire: given một dạng nguồn đầy đủ hơn điều kiện đã ghi, Then dạng nguồn được dùng; given một placeholder đã ghi không có phép so sánh, Then dạng nguồn thay nó |
| AC-171 | Code span (FA-RUL-24). Given điều kiện `auth_session.expires_at <= datetime.now(UTC)` trong một ô, Then span hiển thị `<=` và không có `&lt;` bên trong. Must not fire (bảo mật): given `<script>alert(1)</script>` bên ngoài một span, Then ô hiển thị nó đã escape và không tag HTML nào bắt đầu trong bất kỳ ô nào; một `|` bên trong span được escape một lần |
| AC-172 | Id fact riêng (FA-RUL-25). Given hai guard export có key `export_page.owner_kind_limit`, mỗi guard ở một module và có message khác nhau, Then có hai rule, và mỗi dòng rule cùng mỗi dòng Traceability chỉ cite file của chính nó (BR-GEN-68, BR-GEN-70). Must not fire: một entity `Task` được khai báo trong một type `.ts` và một model `.py` vẫn là một entity và một page lifecycle, và không văn bản page nào chứa `#1` hay `#2`; hai guard có điều kiện và message bằng nhau vẫn là một rule |
| AC-178 | Qualifier được giữ (FA-RUL-26). Given rule `auth_session.token_hash == x` và câu của model "Rejected when the session token matches", Then câu bị từ chối và được sửa; nếu bản sửa cũng bị từ chối, phát biểu được dựng bằng code với điều kiện là một code span. Must not fire: "Rejected when the session token hash does not match" được giữ; các operand `goal_id`, `created_at`, `x.value` và `x.data` (đuôi chung, còn một từ) không bao giờ kích hoạt; một câu nêu `expires` cho `expires_at` không được kiểm tra (giới hạn đã biết) |
| AC-179 | Try/except-raises (FA-RUL-27). Given `try: tz = ZoneInfo(filter.timezone)` theo sau là `except (ZoneInfoNotFoundError, ValueError): raise HTTPException(400, "Invalid timezone")`, Then rule đọc "when `ZoneInfo(filter.timezone) raises ZoneInfoNotFoundError or ValueError`" không có call model, và "If the condition is not met" không xuất hiện. Must not fire: một `except` chỉ là `raise` hoặc `raise e` không cho guard; một `try` body có hai statement vẫn là form unknown |
| AC-180 | Bước kiểm tra điều kiện (FA-UC-38). Given một bước kiểm tra điều kiện có rule BR-AUT-18 và không có message của catcher, mà câu của model không được giữ, Then bước đọc "does not break this rule: BR-AUT-18: Rejected with "<message>" when <condition>". Must not fire: một bước có câu của model qua được các check được để nguyên; một bước có message `shown` của catcher giữ message đó |

---

## 8. Các thay đổi mà phiên bản này đề nghị với spec chính

Đây là các đề xuất cho tới khi owner chấp nhận; spec chính (v1.6) không bị tài liệu đi kèm này sửa.

| # | Thay đổi đề xuất | Nguồn |
|---|---|---|
| 1 | Quyết định mới D-37: mọi profile được bật publish vào một cây wiki cho mỗi repository; profile functional là một section cấp cao nhất; một run của một profile không bao giờ ghi lại page của profile khác (FA-PRF-10). FR-PROF-05 "publishing … separately" được đọc là "separately per profile part of the same tree" | Owner (2026-12-09: một wiki, không phải các wiki riêng) |
| 2 | Quyết định mới D-38: page không bao giờ nêu sự vắng mặt từ việc thiếu fact (FA-UC-16); áp dụng cho cả hai profile | Ý kiến của tác giả (author's call), từ lần kiểm tra độ chính xác đầu tiên (21 % phát biểu sai, phần lớn là các câu "no …") |
| 3 | FR-FACT: đầu vào graph SHOULD cho import đã giải quyết theo từng file; khi không có, fact layer giải quyết call theo FA-SIG-05 | Ý kiến của tác giả (author's call) |
| 4 | Các kind fact state.assign (FA-SIG-09) và data.enum literal-union (FA-SIG-08) được thêm vào các kind lõi của tài liệu đi kèm pack | Ý kiến của tác giả (author's call) |
| 5 | Quyết định mới D-39: fresh identity. Một id được tạo trong call này không thể nằm trong dữ liệu được load trước nó; một gate chỉ gồm các phép thử như vậy là sai cho use case đó (FA-UC-33). Điều này đảo ngược phán quyết của chẩn đoán vòng bảy rằng không có quy tắc chắc chắn nào. Chi phí: một write mà một request đồng thời về sau có thể kích hoạt không được hiển thị trên page create; nó được hiển thị trên page của request kia | Mục tiêu của owner (không để sót vấn đề nào), kiểm định vòng bảy; được xác nhận bởi các vòng tám đến mười (không có W nào từ quy tắc này) |
| 6 | Quyết định mới D-40: rule phục vụ độ chính xác. Một rule được thêm khi nó loại bỏ hoặc sửa một phát biểu mà nguồn mâu thuẫn. Phần mất tính đầy đủ do một rule gây ra chỉ được khôi phục bằng cách thu hẹp rule đó, không bao giờ bằng cách tắt nó hay thêm một rule thứ hai chồng lên. Vòng mười đã áp dụng: mục 3 của X6 làm rơi 13 mục đúng trong danh sách rule, và FA-UC-35 thu hẹp nó | Ý kiến của tác giả (author's call), từ chi phí quan sát được ở các vòng tám và mười |

Các điểm còn mở do các lần chạy nêu ra (sẽ được đánh số trong danh sách của spec chính khi được chấp nhận):

| # | Điểm còn mở | Các lần chạy cho thấy gì |
|---|---|---|
| Q-FA-1 | Reachability của một guard theo từng entry point. FA-UC-22 (1.3) quyết định nó cho đối số bị bỏ hoặc là literal, collection có kích thước biết trước và giá trị đã khử trùng, trong ngôn ngữ mà analyser parse (Python trong thử nghiệm); 1.4 thêm cận kích thước schema (FA-UC-37), provenance được lưu (FA-SIG-16), một hàm bắt không raise lại, fresh identity (FA-UC-33) và dead guard cùng tên (FA-UC-34). Vẫn còn mở: đối số suy ra bằng tính toán, thứ tự validator, và các ngôn ngữ phía client | phân tích tĩnh thuần trên graph của sản phẩm (constant propagation trên call graph); đã làm một phần |
| Q-FA-2 | Thứ tự các check và message mà người dùng thấy: schema validator chạy trước code service; một lớp ánh xạ lỗi biến exception thành status code; UI ánh xạ error key thành văn bản locale. Page trích message của API ở chỗ người dùng thấy một văn bản UI | cần phép ánh xạ lỗi phía client dưới dạng fact (ui.message gắn với một error key) |
| Q-FA-3 | Đóng ở 1.3 bởi FA-RUL-13: 12 trong 13 rule calculation của slice nhận một phát biểu do code dựng; một công thức trải trên nhiều câu lệnh vẫn đi tới LLM | — |
| Q-FA-4 | Actor và ý định không có trong code: "User (not determined)" và "External client" vẫn còn ở nơi không có permission subject | ghi chú guidance hoặc một câu hỏi mở đã được trả lời (FA-BRF-33) |
| Q-FA-5 | Các bất biến trải qua nhiều module (xóa một goal tách các task của nó ra trước, nên goal của một task luôn tồn tại) làm một số guard không thể kích hoạt; model không thể biết | data flow toàn chương trình; ngoài phạm vi của v1 |
| Q-FA-6 | Đóng ở 1.3 cho các prompt đã đo: roll-up theo các mức và batch rule theo token (FA-RUL-14; tài liệu đi kèm sinh nội dung §3) đưa prompt lớn nhất của một lần chạy slice xuống 4.5K token (batch rule); số liệu toàn repo nằm ở Phụ lục A.3 | — |
| Q-FA-7 | Lifecycle của các entity có state là chuỗi thuần được đặt ở nhiều module (các phase xóa tài khoản, state của owner) được dựng từ khớp chuỗi, không phải từ state machine; kiểm định vòng sáu tìm thấy 7 phát biểu sai trên hai page như vậy | một lifecycle chỉ từ một enumeration hoặc một bảng transition; nếu không thì là một danh sách các giá trị quan sát được không có cạnh |
| Q-FA-8 | Lần quét guard của FA-SIG-10 dựa trên dòng: nó bỏ sót một raise trong nhánh `else` và một raise không nằm dưới một `if`; lỗi validator của schema class đến mà không có subject | cùng lần quét đó trên cây cú pháp của analyser của sản phẩm |
| Q-FA-9 | Mock screen hiển thị thứ tự nguồn, không phải layout, và loại control là assumed khi một thư viện component che nó đi | fact layout (FR-FACT-31) nơi pack đọc được; một bảng control theo từng thư viện |
| Q-FA-10 | Các câu goal của use case rơi về dạng template ("<Actor> accept plan (Goal)") khi model trả về template. Không có quy tắc chắc chắn: đó là đầu ra của model. Một check chỉ có thể đánh dấu dạng đó và hỏi lại. Chín goal của use case ở vòng mười. Vòng 14 thấy mọi goal use case được lấy mẫu đều là câu template, tệ hơn vòng 10 | **không có quy tắc chắc chắn** |
| Q-FA-11 | Một lần model diễn đạt lại làm rơi một qualifier ("no active account" thành "no account"; "the task reference is missing" cho một lookup key). Ba phát biểu ở vòng mười. Thay đổi này không phải một fact bị mất khỏi index, nên không fact code nào phát hiện được trong trường hợp chung. **Được giải quyết một phần** ở đợt X11 bởi FA-RUL-26 cho các qualifier của chuỗi thuộc tính (`token_hash`, AC-178): BR-AUT-13 và BR-AUT-10 giữ qualifier của chúng ở vòng 14. Chưa được phủ: `expires_at`, và một qualifier không phải là segment cuối của một operand thuộc tính | **được giải quyết một phần** (author's call, theo ủy quyền của owner) |
| Q-FA-12 | Các guard có reachability phụ thuộc dữ liệu: một guard chỉ kích hoạt với các giá trị mà request không thể tạo ra, hoặc phụ thuộc vào các dòng do module khác ghi. FA-UC-22, FA-UC-33 và FA-UC-37 quyết định các dạng chứng minh được; phần còn lại là "not decided" và dòng ở lại | **không có quy tắc chắc chắn** ngoài các dạng đó (data flow toàn chương trình) |
| Q-FA-13 | Các raise bất biến khác với truthiness cùng tên (FA-UC-34): một raise mà bất biến của module khác làm chết, như một check trên một giá trị đã băm hoặc suy ra. Hai dòng được nêu ở vòng tám vẫn ở lại | **không có quy tắc chắc chắn** |
| Q-FA-14 | **Đã giải quyết** ở đợt X9, được xác nhận ở vòng 13 (BR-GOA-66 chuyển từ mơ hồ sang đúng). Cách nói not-found (FA-RUL-17) đọc một cột nullable là "not found": trong BR-GOA-66 guard là `locator is None and not await session.scalar(select(Task.id)…)`, trong đó `locator` là `select(Task.goal_id)`. FA-RUL-17 nay chỉ áp dụng cách nói đó cho các tra cứu entity; một select cột nhận điều kiện do code dựng (AC-167) | **đã giải quyết** (author's call, theo ủy quyền của owner) |
| Q-FA-15 | **Đã giải quyết** bằng một ngoại lệ hẹp, X4 M5 giữ nguyên. Một guard không bị remap giữ `Rejected with "<message>"`; khi điều kiện của nó là phép so sánh error code (`sqlstate`, `pgcode`, `errno`, `code` với một literal), điều kiện được thêm dưới dạng code span (FA-RUL-21, AC-168). Xác nhận trực tiếp ở slice 23: BR-GEN-50 hiển thị `getattr(cause, "sqlstate", None) == "55P03"`. Vòng 13 đọc 9 dòng có điều kiện 55P03 là đúng (cách diễn đạt của model); bản thân đường code lần đầu được thấy trực tiếp ở slice 23 | **đã giải quyết** (author's call, theo ủy quyền của owner) |
| Q-FA-16 | Điều kiện đầy đủ hơn của FA-RUL-23 không ổn định giữa các lần chạy. Vòng 14 (slice 27) lại cho thấy BR-GEN-65 với 4 trong 8 check; slice 26 đã cho thấy cả 8. Nguyên nhân chưa rõ **(unverified: chưa truy vết)**. Lần chạy tiếp theo cho thấy điều này nên so sánh dạng đã ghi và dạng nguồn của rule này trước khi chọn theo FA-RUL-23 | **mở** |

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
| Extractor của pack cho fact §1 | không có | cùng call theo từng file cũng trả về các fact §1 dưới dạng JSON kèm {start, end, quote}; code chỉ giữ một fact khi quote của nó xuất hiện (đã chuẩn hóa khoảng trắng) trong file nằm trong start−3 … end+3 (quote grounding). File i18n, tên test và bảng route được parse bằng code thuần khi đơn giản |
| Linker, flow | không có | BFS trên các call đã giải quyết từ mỗi entry, độ sâu ≤ 6 |
| Summary | không có | call theo từng file cũng trả về purpose (dạng của FR-GEN-10); component = thư mục |
| Queue, PostgreSQL | task registry trong bộ nhớ | kết quả được giữ trong JSON cache wiki hiện có cạnh các page (brief, functional_model) |

**Các quy tắc chỉ dùng cho thử nghiệm.** (1) Một fact qua được quote grounding được tính là exact cho §3.6, nên "confirmed" trong thử nghiệm nghĩa là "được trích từ file", yếu hơn một fact từ parser; kết quả H1 được đọc với lưu ý đó. (2) File nhỏ không bị bỏ qua: mọi file code có ít nhất 3 dòng không trống đều đi vào call theo từng file, vì không có parser nào cung cấp fact cho nó. (3) Ma trận permission (§4.5) được hiển thị như một section của System Overview, vì document 2 không nằm trong danh sách page. (4) Một wiki cho mỗi repository và ngôn ngữ: các page functional được gộp vào file wiki cache của repository dưới một section cấp cao nhất (FA-PRF-10) và các page do engine gốc viết không bị chạm tới; gỡ phần functional khôi phục cây trước đó của file. Sinh lại code wiki bằng engine gốc thay thế file, nên phần functional được sinh lại sau đó. Phần evaluation ghi kết quả vào thư mục riêng của nó. (5) Khoảng dòng của hàm do call trích xuất trả về có thể kết thúc sớm (16 trên 226 hàm Python trên slice thử nghiệm, phần lớn là các hàm vắt qua ranh giới chunk), làm mất mọi call sau điểm kết thúc đã ghi; sau khi trích xuất, code kéo dài mỗi khoảng tới điểm kết thúc thật của hàm (thụt lề với Python, ghép cặp ngoặc nhọn với TypeScript và JavaScript; một khoảng chỉ được kéo dài) và quét các dòng được thêm để tìm call. Graph đầu vào của sản phẩm có khoảng dòng đúng và không cần bước này. (6) Write effect, enumeration, guard được inject và phép gán trạng thái mà call trích xuất bỏ sót được thêm bằng các bảng idiom nhỏ bằng code thuần (FA-SIG-07..09); trong sản phẩm đây là các extractor của pack.

**Phạm vi.** Loại wiki mới functional cạnh comprehensive / concise trong request wiki task. Package mới api/services/wiki/understanding/ gồm: trích xuất signal (call theo từng file + quote grounding), lan truyền nhãn (§2), Brief (§3.2–3.6, giải quyết unknown giới hạn ở unresolved_contract, component_purpose, capability_naming), functional model (§4.1, 4.3, 4.4, 4.5, 4.6), sinh page functional (§5 các document 1, 3, 4, 6, 7, 9, 11) dựng từ model không dùng RAG, có khóa bước và kiểm tra slot. Các trạng thái task thêm UNDERSTANDING trước DETERMINING_STRUCTURE; với loại functional, cấu trúc được code dựng từ model. Các loại hiện có vẫn hoạt động không đổi.

**Ngoài phạm vi của thử nghiệm:** PostgreSQL, OpenSearch, pack, redaction, queue, judging L1, tính ổn định giữa các run, wireframe của Screen Specification.

**Repo test.** (1) Một ứng dụng fixture viết cho bài test (khoảng 20 file: UI kiểu Angular có file i18n, backend kiểu Spring, một SQL migration, unit test) hiện thực "create order" và "approve order" với role, một stock guard, các status transition và một notification, cùng một file golden liệt kê các capability, use case, bước, exception, rule và transition mong đợi. (2) Chính deepwiki-open (UI Next.js + FastAPI), làm repo thật không có file golden, do một người đọc.

**Kiểm tra.** Unit test với LLM giả xác định cho AC-70, 71, 72, 73, 74, 75, 76, 77, 78, 79, 80, 83 ở quy mô thử nghiệm. Một lần chạy end-to-end trên fixture với model generator đã cấu hình, báo cáo các số đo H1–H3 và đầu ra page. Kỳ vọng: recall và precision của capability ≥ 0.8 trên fixture; mọi bước và exception golden đều có mặt; không có câu nào trên page thiếu bằng chứng; prompt lớn nhất ≤ 8K token.

**Ràng buộc.** Bản clone cục bộ có các thay đổi chưa commit của người dùng (api/chat/_stream.py, api/clients/anthropic.py, api/config/embedder.json, api/config/generator.json, api/rag/pipeline.py, tests/test_token_budget_embeddings.py): chúng không được hoàn tác hay ghi đè, và không commit gì trong bản clone đó.

### A.2 Kết quả trên một repository thật

Repository: một ứng dụng web riêng tư, 3,047 file, 1,491 file được gửi tới model (3.5 M token nguồn), backend Python (FastAPI) và front end TypeScript (Next.js) với các catalogue locale. Một model nhỏ được dùng cho mọi call. Một slice gồm năm thư mục (tasks, goals, sign-in, account, một locale; 64 file) được sinh lại sau mỗi đợt sửa trong khoảng 2 phút, và các page của nó được một model reviewer ở tầng cao hơn đọc đối chiếu với nguồn, từng phát biểu một (18 page mỗi vòng; mỗi phát biểu là đúng, sai, không có căn cứ hoặc mơ hồ; mỗi citation là đúng, gần, sai hoặc thiếu).

| Vòng | Trạng thái thuật toán | Phát biểu | Đúng | Sai | Mơ hồ | Citation đúng / sai |
|---|---|---|---|---|---|---|
| 1 | v1.1 của tài liệu này | 299 | 55.9 % | 20.7 % | 22.7 % | 56.2 % / 21.1 % |
| 2 | + FA-SIG-05, 06, FA-UC-09..16, FA-RUL-08 | 633 | 61.6 % | 13.7 % | 24.6 % | 68.2 % / 8.5 % |
| 3 | + FA-RUL-06, 07, 09, FA-UC-13, 15, FA-SIG-07 | 592 | 65.4 % | 14.0 % | 20.4 % | 66.9 % / 10.1 % |
| 4 | + FA-STM-03..07, sửa khoảng dòng (quy tắc 5), FA-RUL-10, FA-UC-18..20, FA-LBL-08 | 798 | 63.8 % | 15.4 % | 20.4 % | 68.2 % / 5.0 % |
| 5 | + FA-RUL-11, FA-UC-21, cách diễn đạt của FA-STM-06 | 747 | 65.5 % | 6.3 % | 28.0 % | 65.6 % / 5.6 % |

Cách đọc:

1. Các page mang nhiều phát biểu gấp 2.5 lần so với lúc đầu, và tỷ lệ phát biểu sai giảm từ 20.7 % xuống 6.3 %. Tỷ lệ phát biểu đúng vẫn ở gần 65 %: từ vòng 4 sang vòng 5 phần lớn phát biểu sai bị xóa hoặc bị thay bằng một dòng trung tính, không được sửa, nên tỷ lệ mơ hồ tăng. Vòng 5 được đọc trước FA-RUL-12; 20 phát biểu mơ hồ của nó ("could not be worded") đã biến mất trong lần chạy sau đó.
2. Các cải thiện lớn nhất đến từ fact, không phải từ cách diễn đạt: giải quyết call theo import (cạnh call exact trên slice 0 → 122), type use, và sửa khoảng dòng của hàm (157 call được thêm trên slice) đưa các check thật, bước write và các side effect vào các use case update và delete.
3. Phát biểu về sự vắng mặt là lớp lỗi lớn nhất của vòng 1 và đã biến mất (FA-UC-16).
4. Page lifecycle: với FA-STM-03..07 hai entity chính không có phát biểu sai; các lỗi còn lại nằm ở một entity job nền có chuỗi phase được viết dưới dạng các phép gán chuỗi trong một vòng lặp.
5. Các lớp lỗi còn lại được liệt kê thành Q-FA-1..6 ở §8. Nhận định của reviewer: reachability theo từng entry point, thứ tự các check, điều client gửi, công thức và phép ánh xạ lỗi sang văn bản UI có thể được quyết định bằng phân tích tĩnh; actor và ý định, và các bất biến trải qua nhiều module, không thể đọc từ code.

Toàn repository, lần chạy cuối (thuật toán cuối cùng):

| Đại lượng | Giá trị |
|---|---|
| Thời gian chạy | 24 phút cho phần functional (trích xuất lấy từ cache: 1,435 file, không có call trích xuất mới); bản thân việc trích xuất mất khoảng 3 giờ một lần với 8 request song song |
| Call model | 895 call, 2.67 M token vào, 0.44 M ra; một model id trong mọi call |
| Model | 25 capability, 462 use case (2,481 bước), 201 entity, 10 actor, 482 entry |
| Cạnh call | 8,429 exact, 10,488 inferred, 3,261 ambiguous, 28,979 unknown (phần lớn là call thư viện) |
| Page | 250 page functional (mức trần): System 1, Features 26, Use Cases 121, Business Rules 26, Lifecycles 50, Test Scenarios 25, Open Questions 1; các use case còn lại là section của page Feature của chúng |
| Một wiki | 15 page của engine gốc giữ nguyên từng byte trước và sau; cây có thêm một section cấp cao nhất |
| Citation (bằng script) | file tồn tại 100 %, khoảng dòng hợp lệ 99.94 %, có khoảng dòng 99.75 % |
| Thất bại | 0 page thất bại, 0 lỗi diễn đạt; 2,706 câu từ template (các bước và exception mà kiểm tra slot từ chối hoặc không cần model); 139 trên khoảng 5,700 rule chưa được diễn đạt |
| Các prompt lớn nhất | roll-up repo 22.0K token, batch rule 11.9K, roll-up component 8.9K; tất cả các prompt khác dưới 8K (Q-FA-6) |

### A.3 Kết quả sau 1.3 (kiểm định vòng sáu, mock screen, diagram)

Vòng sáu đọc cùng mẫu với vòng năm, cộng các phần tử page mới. Reviewer đọc 1,090 phát biểu của lần chạy slice thực hiện trước các bản sửa cuối (các mục 2–4 của FA-UC-22, FA-UC-25, FA-TST-02 như đã thay đổi).

| Góc nhìn | Phát biểu | Đúng | Sai | Mơ hồ |
|---|---|---|---|---|
| Vòng 5 | 747 | 65.5 % | 6.3 % | 28.0 % |
| Vòng 6, các loại phần tử của vòng 5 | 791 | 69.8 % | 7.2 % | 22.6 % |
| Vòng 6, mọi phần tử | 1,090 | 71.5 % | 6.6 % | 21.6 % |

Các phần tử mới, vòng sáu (đúng / sai / không có căn cứ / mơ hồ):

| Phần tử | Phát biểu | C / W / U / V |
|---|---|---|
| Dòng exception (When và Result) | 106 | 71 / 20 / 0 / 15 |
| Các ô "Shown to the user" (được điền ở 8 trên 106 dòng) | 8 | 7 / 1 / 0 / 0 |
| Mũi tên sequence diagram | 129 | 89 / 9 / 1 / 30 |
| Cạnh feature map | 53 | 43 / 1 / 0 / 9 |
| Thuộc tính ER; relation | 39; 2 | 39 / 0 / 0 / 0; 1 / 1 / 0 / 0 |
| Phần tử mock screen | 45 | 41 / 2 / 0 / 2 |
| Rule hiển thị trên mock screen | 23 | 7 / 1 / 0 / 15 |
| Cạnh context map | 15 | 9 / 0 / 0 / 6 |
| Rule từ guard do code tìm thấy (FA-SIG-10) | 27 | 23 / 0 / 0 / 4 |
| Ô actor của use case | 12 | 12 / 0 / 0 / 0 |

Cách đọc:

1. Phần tử mock, thuộc tính ER, cạnh feature map và ô actor do code dựng từ fact và phần lớn là đúng. Phần tử mới yếu là dòng exception: 20 trên 106 sai.
2. Tỷ lệ sai không giảm ở vòng sáu. Nguyên nhân là một quy tắc: FA-UC-21 (internal check) đã che các guard dùng chung, và việc bỏ nó đưa chúng trở lại trên mọi use case gọi helper (28 phát biểu sai). Các mục 2–4 của FA-UC-22 được thêm sau lần đọc này; trên slice chúng loại thêm 26 guard mà nguồn chứng minh là không chạm tới được (dòng exception 223 → 193).
3. Mười phát biểu sai hiển thị message của check bên trong ở nơi route trả về message khác (FA-UC-25); mười một là các dòng "no matching test found" cho các scenario mà unit test có phủ (FA-TST-02 như đã thay đổi).
4. Tỷ lệ mơ hồ giảm vì các đoạn exception trở thành dòng bảng và các đoạn lặp bị xóa (FA-PRF-12); số từ ngoài bảng, code và diagram trên một page use case giảm khoảng 45 %.
5. Các rule hiển thị dưới field của mock phần lớn là mơ hồ (các điều kiện thô như `disabled`); FA-SCR-04 được siết lại sau lần đọc này.
6. Code chưa quyết định được và vẫn sai: các guard có reachability phụ thuộc dữ liệu (Q-FA-1), thứ tự validator (Q-FA-2), lifecycle từ khớp chuỗi (Q-FA-7).

Toàn repository, lần chạy sau mọi quy tắc của 1.3:

| Đại lượng | Giá trị |
|---|---|
| Thời gian chạy | 36 phút cho phần functional, trích xuất lấy từ cache |
| Call model | 1,127 call, 3.24 M token vào, 0.60 M ra; một model id trong mọi call |
| Model | 25 capability, 462 use case, 201 entity, 482 entry; 1,138 guard được thêm bởi FA-SIG-10 |
| Page | 250 page functional; 15 page của engine gốc giữ nguyên từng byte trước và sau |
| Diagram và mock | 415 sequence diagram, 26 flowchart (feature map, context map), 16 ER diagram, 35 state diagram; 72 mock screen; không có element form hay script trên page nào |
| Citation (bằng script) | file tồn tại 100 %, khoảng dòng hợp lệ 99.94 %, có khoảng dòng 99.72 % |
| Thất bại | 0 page thất bại, 0 lỗi diễn đạt; 293 call repair rule, 235 được chấp nhận |
| Các prompt lớn nhất | component part 7.9K token, nhóm roll-up 7.9K, component 7.6K, đặt tên capability 7.5K, batch rule 5.9K; tất cả dưới 8K |
| Render (trình duyệt, một page feature của slice) | 4 diagram được vẽ không có lỗi cú pháp; 4 mock screen được vẽ, control hiển thị rõ trong theme tối |

Kiểm tra lại sau các sửa đổi cuối (người review đọc lại mọi phát biểu đã thay đổi, mới và bị bỏ của cùng mẫu trên lần chạy slice kế tiếp; phát biểu không đổi giữ nguyên phân loại):

| Góc nhìn | Số phát biểu | Đúng | Sai | Mơ hồ |
|---|---|---|---|---|
| Mọi phần tử | 1,011 | 70.5 % | 2.9 % | 26.6 % |
| Các loại phần tử của vòng 5 | 719 | 66.1 % | 3.2 % | 30.7 % |
| Mọi phần tử, không tính trang test scenario | — | 74.6 % | 2.9 % | 22.5 % |
| Các dòng exception | 91 | 69 đúng, 9 sai, 13 mơ hồ | | |
| Phần tử của mock screen; rule trên mock | 43; 13 | 42 đúng, 0 sai, 1 mơ hồ; 4 đúng, 0 sai, 9 mơ hồ | | |

1. Trong 72 phát biểu sai của vòng sáu: 6 nay đúng, 30 đã bị bỏ (cả 24 dòng guard bị bỏ đều được kiểm tra với source, và mỗi lần bỏ đều đúng), 11 nay mơ hồ, 25 vẫn sai. Xuất hiện bốn phát biểu sai mới.
2. 29 phát biểu sai còn lại: reachability của guard phụ thuộc dữ liệu hoặc một path mà bộ phân tích không quyết định (11), message bên trong ở nơi thứ tự validator quyết định user nhận gì (8), text mang từ LLM mà code được trích không nói (4), effect mà path create không bao giờ chạy (3), text UI lấy từ một action khác của cùng component (2: text delete-conflict trên trang update, một giới hạn của FA-UC-24 quy tắc (b)), một chữ read/write trên feature map (1).
3. Tỷ lệ mơ hồ tăng vì ô coverage trống trên trang test được tính là mơ hồ, trong khi vòng sáu tính "no matching test found" là sai.
4. Các fact bị mất do sửa, cần khôi phục trong sản phẩm: rule "confirmation must equal the password" không còn hiện ở field xác nhận (nó không thuộc một field đơn lẻ nào, FA-SCR-04); enable condition của một action đã gộp vào field của nó (FA-SCR-03) bị bỏ cùng action; các giới hạn số từng nằm trong đoạn purpose dài nay chỉ còn trong rule catalogue.
5. Các trang lifecycle dựng từ so khớp chuỗi vẫn sai trên hai entity (Q-FA-7).

### A.4 Kết quả sau 1.4 (kiểm định vòng 7–12)

Slice là 5 thư mục của cùng ứng dụng web như trong A.2 và A.3. Một model nhỏ được dùng cho mọi call, và prompt lớn nhất của mỗi lần chạy vẫn dưới 8K token. Sau mỗi đợt sửa (X1 đến X8) slice được sinh lại và một model reviewer ở tầng cao hơn đọc nó đối chiếu với nguồn, từng phát biểu một, như trong A.2. Số đếm làm bằng tay, sai số khoảng ±5 %. Các phát biểu không đổi giữ phân loại của vòng trước. Dòng bắt đầu là lần kiểm tra lại của A.3.

| Vòng | Lần chạy | Đợt sửa được đọc | Mọi phần tử | C | W | V | Các loại phần tử cũ | C | W | V |
|---|---|---|---|---|---|---|---|---|---|---|
| bắt đầu (kiểm tra lại của A.3) | slice 15 | – | 1,011 | 70.5 % | 2.9 % (29) | 26.6 % | 719 | 66.1 % | 3.2 % (23) | 30.7 % |
| 7 | slice 16 | X1, X2 | 1,064 | 72.8 % | 1.9 % (20) | 25.3 % | 785 | 70.6 % | 2.5 % (20) | 26.9 % |
| 8 | slice 17 | X3, X4 | 1,021 | 72.4 % | 3.5 % (36) | 24.1 % | 723 | 69.6 % | 2.6 % (19) | 27.8 % |
| 9 | slice 18 | X5 | 1,035 | 74.9 % | 0.4 % (4) | 24.7 % | 758 | 72.0 % | 0.5 % (4) | 27.4 % |
| 10 | slice 19 | X6 | 1,040 | 74.7 % | 0.0 % (0) | 25.3 % | 746 | 71.2 % | 0.0 % (0) | 28.8 % |
| 11 | slice 20 | X7 | 1,055 | 75.5 % | 0.1 % (1) | 24.5 % | 761 | 72.1 % | 0.1 % | 27.7 % |
| 12 | slice 21 | X8 | 1,054 | 76.9 % | 0.0 % (0) | 23.1 % | 760 | 74.1 % | 0.0 % | 25.9 % |
| 13 (có phạm vi, ước lượng) | slice 22 | X9 | 1,054 | 76.9 % | 0.0 % (0) | 23.1 % | – | 74.2 % | 0.0 % | 25.8 % |
| 14 (kiểm định đầy đủ) | slice 27 | X11 | 1,053 | 78.5 % | 0.1 % | 21.4 % | 760 | 76.6 % | 0.0 % | 23.4 % |

"Các loại phần tử cũ" là mọi phần tử trừ mũi tên sequence và nhánh break, ô Shown, cạnh feature map, phần tử mock và ô rule của mock, mục ER, dòng Field Limits và dòng stored-data. Đó là các loại của vòng năm, để các vòng so sánh được với nhau.

Hai nhóm thay đổi nhiều nhất:

| Nhóm | Vòng 7 | Vòng 8 | Vòng 9 | Vòng 10 |
|---|---|---|---|---|
| Dòng exception (n: C / W / V) | 99: 86 / 7 / 6 | 92: 79 / 4 / 9 | 98: 87 / 2 / 9 | 98: 84 / 0 / 14 |
| Ô Shown (n: C / W / V) | 13: 13 / 0 / 0 | 40: 29 / 11 / 0 | 17: 17 / 0 / 0 | 29: 29 / 0 / 0 |

Cách đọc:

1. W giảm từ 2.9 % xuống 0 qua bốn vòng, và C tăng từ 70.5 % lên 74.7 %. Các quy tắc FA-UC-28..37, FA-RUL-15..19 và FA-STM-08..09 là những quy tắc sống sót qua các lần kiểm định này.
2. Các đợt X3 và X4 gây ra một hồi quy: W tăng từ 1.9 % lên 3.5 % ở vòng 8. Trong 36 W, 34 là mới. Ba nguyên nhân tạo ra 34 W đó: văn bản hiển thị được gắn theo hàm client, nên văn bản của một danh sách task được hiển thị trên một form task (23 W, kèm một nhánh break và 11 dòng test); rule được gộp theo message xuyên các raise site có điều kiện khác nhau (6 W); và một biểu thức `disabled` được diễn đạt "Enabled when" (5 W). Đợt X5 đã sửa cả ba (FA-UC-36, FA-RUL-15, FA-SCR-07). Ở vòng 9, 35 trong 36 đã hết: 20 được sửa, 11 bị xóa cùng văn bản sai, 4 nay mơ hồ.
3. Vòng 9 tìm thấy 3 W mới, cùng một nguyên nhân: một operand của guard được diễn đạt từ tên parameter của nó mà không có nguồn gốc ("supplied with the request" cho một lần đọc database). Đợt X6 đóng nó bằng các tag nguồn gốc (FA-SIG-15, FA-RUL-17). W còn lại của vòng 9 (một id rule thô trên một use case đã remap) được đóng bởi FA-UC-35.
4. W đạt 0 trên 1,040 phần tử ở vòng 10. Nhận định của reviewer là không còn quy tắc chính xác chắc chắn nào có hơn một trường hợp. Vòng 10 cũng không tìm thấy W mới nào ngoài mẫu.
5. Tính đầy đủ bị mất rồi được khôi phục ba lần. Vòng 8: 7 fact thật bị mất do gộp rule (ví dụ một dòng "at most 100 references" trên các use case edit-goal và accept-plan, dòng throttle theo từng địa chỉ của login, các trường hợp 401 của change-password). Đợt X5 khôi phục chúng (FA-RUL-15). Vòng 9: 12 ô Shown đúng bị mất vì phạm vi trigger quá hẹp, và các dòng đã remap mất điều kiện raise-site của chúng. Đợt X6 khôi phục các ô (FA-UC-36) và điều kiện (FA-UC-35). Vòng 10: 13 mục đúng trong danh sách rule bị quy tắc remap làm rơi (nó kích hoạt trên các domain exception không có message), 3 dòng nhiều rule không có điều kiện, và 7 điều kiện là một tên local trần. Đợt X7 thu hẹp quy tắc remap (FA-UC-35) và dựng các điều kiện còn thiếu (FA-RUL-19, FA-RUL-17); vòng 11 đã đọc đầu ra: cả 13 mục đã trở lại, và danh sách cùng các ô Rule khớp nhau trên cả 71 page.
6. C đứng yên từ vòng 9 sang vòng 10 (74.9 % thành 74.7 %) và giảm 0.8 điểm trên các loại cũ, vì các mất mát về tính đầy đủ đó. D-40 nêu chính sách: mất mát được sửa bằng cách thu hẹp quy tắc.
7. Dấu "—" trong 153 ô Shown của vòng 10 là có chủ ý (FA-UC-36). Nó đọc là "không có gì được hiển thị" ở nơi screen hiển thị một văn bản mà slice không nhìn thấy; lần chạy toàn repository được kỳ vọng sẽ điền nó. **(unverified: không có lần chạy toàn repository nào ở các vòng 7–10.)**

Các nguyên nhân còn lại sau vòng 10. Không cái nào là phát biểu sai (W); chúng chuyển phát biểu giữa đúng và mơ hồ:

| Nguyên nhân | Số trường hợp trong mẫu | Trạng thái |
|---|---|---|
| Các câu goal dạng template do model trả về (Q-FA-10) | 9 goal của use case | **không có quy tắc chắc chắn** |
| Model diễn đạt lại làm rơi một qualifier (Q-FA-11) | 3 phát biểu | **không có quy tắc chắc chắn** |
| Các guard có reachability phụ thuộc dữ liệu (Q-FA-12) | dòng ở lại | **không có quy tắc chắc chắn** |
| Các raise bất biến khác với truthiness cùng tên (Q-FA-13) | 2 dòng | **không có quy tắc chắc chắn** |
| Dòng có điều kiện code thô, rule trông như trùng lặp, tên use case có một từ code | nhiều, tất cả đúng | chỉ là trình bày |

Vòng 11 và 12 (mẫu là cùng 18 page; vòng 12 là kiểm tra lại có phạm vi các page mà đợt X8 đã đổi,; dòng cuối của bảng bỏ page test scenario):

| Góc nhìn | Vòng 11 | Vòng 12 |
|---|---|---|
| Mọi phần tử | 1,055: C 75.5 % / W 0.1 % / V 24.5 % | 1,054: C 76.9 % / W 0 % / V 23.1 % |
| Các loại phần tử cũ | 761: C 72.1 % / W 0.1 % / V 27.7 % | 760: C 74.1 % / W 0 % / V 25.9 % |
| Không tính page test scenario | – | C 80.6 % / W 0 % / V 19.4 % |

Cách đọc vòng 11 và 12:

8. W đạt 0 ở vòng 10 và lần nữa ở vòng 12. W duy nhất của vòng 11 đến từ việc khớp văn bản của model: danh sách rule phụ thuộc state của lifecycle khớp một tên state được trích dẫn trong phát biểu của model (FA-STM-10 nay chỉ khớp văn bản code).
9. Tính đầy đủ tăng nhờ các điều kiện do code dựng: 13 mục bị rơi khỏi danh sách rule và các dòng nhiều rule của vòng 10 đã trở lại (vòng 11), và 7 trong 8 dòng một rule vẫn giữ "If the condition is not met" nhận một điều kiện đúng, với mọi "could not be worded" và mọi tiếng vọng lead-in đã hết (vòng 12; FA-RUL-17, FA-RUL-19, FA-RUL-20). C là tốt nhất của chuỗi trên mọi góc nhìn.
10. Cái vẫn phụ thuộc model: các goal dạng template (Q-FA-10), qualifier bị mất trong rule được diễn đạt lại (Q-FA-11, được giải quyết một phần bởi FA-RUL-26 ở đợt X11), BR-GOA-91 (một dạng mà code không nhận ra, nên câu cũ ở lại; được giải quyết ở đợt X11 bởi FA-RUL-27), và điều kiện 55P03 trên các rule không bị remap. Cái cuối là một quyết định của owner, vì sửa nó đảo ngược một quy tắc trước đó (X4 M5); đó là Q-FA-15, được đóng bằng một ngoại lệ hẹp (FA-RUL-21).
11. Vòng 12 chuyển 3 phát biểu từ đúng sang mơ hồ: cách nói not-found đọc một cột nullable là "not found" (BR-GOA-66, Q-FA-14), và hai lần model viết lại làm mất một điều kiện hoặc nêu một message thay vì một rule (UC-GOA-08 E7, UC-OWN-03 bước 5). Không cái nào là W.

12. Vòng 13 (đợt X9, slice 22) là một lần chấm lại có phạm vi các dòng mà đợt đó đã đổi, không phải một cuộc kiểm định đầy đủ; các con số là ước lượng (C 811 trên 1,054, W 0, V 243 trên mọi phần tử; 74.2 / 0 / 25.8 trên các loại cũ). Kết quả: điều kiện 55P03 có trên cả 9 dòng (đúng, cách diễn đạt của model); BR-GOA-66 chuyển từ mơ hồ sang đúng (Q-FA-14); BR-GEN-65 chuyển từ đúng sang mơ hồ (mất 4 trong 8 phần của nó); các dòng not-found là 20 đúng và 2 mơ hồ. Vòng 13 tìm thấy một W ngoài mẫu, BR-GEN-70, nói "not goals" trong khi code kiểm tra `!= "tasks"`, với một citation tới guard export goal. Kiểm định đọc nó như cách diễn đạt của model trên một rule có citation sai: hai guard export có cùng một key bị gộp thành một rule, nên file goal được cite. Các đợt X10, X10b, Z1 và Z2 (FA-RUL-25) tách các rule và sửa citation (slice 26). BR-GOA-46 ("no goal is given", sai về nguồn gốc của operand) được sửa bởi FA-RUL-22.
13. Sau các đợt kết thúc (kiểm tra trực tiếp bằng grep các dòng đích, không có kiểm định đầy đủ). Slice 23 (X9, X10): BR-GEN-65 có đủ 8 phần; BR-GEN-50 hiển thị code span 55P03; `&lt;` bên trong các code span đã hết; các dòng not-found giảm từ 22 xuống 5 vì các dòng được model diễn đạt (4 dòng được lấy mẫu, tất cả đúng). Slice 24 (X10b): BR-GEN-70 cite `tasks/public.py:154-155`; nhưng entity Task bị tách thành hai lifecycle và `#n` hiển thị trong Traceability. Slice 25 (Z1) hoàn nguyên điều đó: lại một page lifecycle Task, không có `#n` trong văn bản page. Slice 26 (Z2): BR-GEN-68 và BR-GEN-70 cite file của chính chúng trong các dòng và trong Traceability; BR-GOA-46 dùng phát biểu do code dựng (`goal_id is None` và truy vấn không trả dòng nào), điều này đúng; các "given" và "supplied" còn lại là các operand payload; 71 page, không có `#n`, các bộ đếm không đổi ("If the condition is not met" 1, "could not be worded" 0, dòng bị từ chối 174). Các kiểm tra này chỉ đọc các dòng đích; không loại trừ một hồi quy ở các dòng khác **(unverified: không có kiểm định đầy đủ nào sau X9, X10, X10b, Z1 và Z2)**.
14. Nhánh functional đã đóng. W là 0 ở các vòng 10, 12 và 13 trên mẫu đã kiểm định, và các điểm còn mở Q-FA-14 và Q-FA-15 đã được giải quyết. BR-GOA-91 đã được giải quyết (vòng 14, FA-RUL-27). Cái vẫn phụ thuộc model là Q-FA-10, Q-FA-12 và Q-FA-13, với Q-FA-11 được giải quyết một phần; Q-FA-16 còn mở (chưa rõ nguyên nhân).

15. Vòng 14 (đợt X11, slice 27) là một cuộc kiểm định đầy đủ mẫu 18 page. Mọi phần tử 1,053: C 78.5 % / W 0.1 % / V 21.4 %. Các loại phần tử cũ 760: 76.6 % / 0 / 23.4 %. Không tính page test scenario, 927 phần tử: 82.5 % / 0.1 % / 17.4 %. Kiểm định chuyển 25 phát biểu từ mơ hồ sang đúng và 6 từ đúng sang mơ hồ. Hai W mới, đều là cách diễn đạt của model: NW3 "AI-proposed plans" (trên page feature goal/task, phần overview và một tiêu đề use case), và NW4, bước 2 của UC-ACC-04 (ngoài mẫu). BR-GOA-79 và UC-GOA-06 E11, ở ranh giới, được chấm V. Các check của đợt X11: 15 được kiểm tra, 14 đúng, 1 mơ hồ (BR-GEN-65, Q-FA-16); 46 bước condition template của FA-UC-38 gồm 36 đúng, 10 mơ hồ. Các goal template tệ hơn vòng 10 (Q-FA-10). Nhánh functional vẫn đóng: W duy nhất là cách diễn đạt của model, và V thấp hơn vòng 12 (23.1 %).

Các lần chạy slice cuối mất khoảng 3 phút (177 s và 172 s), 71 page, một model nhỏ cho mọi call, prompt lớn nhất dưới 8K token, và không có element form hay script trên page nào.
