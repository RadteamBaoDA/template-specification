# SRS — Code Wiki: Wiki engine do AI sinh, agent đọc được, cho mã nguồn legacy

| Trường | Giá trị |
|---|---|
| Mã tài liệu | SPEC-CWIKI-001 |
| Phiên bản | 1.7 |
| Ngày | 2026-12-09 |
| Đối tượng | Các agent triển khai và kỹ sư |
| Ngôn ngữ | Tiếng Việt (bản gốc: 2026-12-09-code-wiki-design.en.md; bản tiếng Anh có hiệu lực khi có mâu thuẫn) |
| Tài liệu đi kèm | 2026-12-09-code-wiki-skill-packs.en.md — định dạng và danh mục skill pack (có hiệu lực cho §7); 2026-12-09-code-wiki-functional-algorithms.en.md — thuật toán System Brief và wiki functional (có hiệu lực cho §8 profile functional@1 và các bước S3b, S4b, S5b, S5c); 2026-12-09-code-wiki-generation-algorithms.en.md — thuật toán chi tiết cho §9 S5–S10 (thủ tục, cấu trúc bản ghi, khung prompt; spec này thắng khi mâu thuẫn) |
| Tham chiếu | deepwiki-open (AsyncFuncAI/deepwiki-open), bản clone cục bộ tại commit 327da97, chỉ để tham khảo. Tham chiếu sản phẩm: deepwiki.com (Devin), codewiki.google (Google), graphify (Graphify-Labs) |
| Trạng thái | Đã được người dùng phê duyệt ngày 2026-12-09 (v1.3); v1.4 và v1.5 bổ sung chi tiết thuật toán sinh nội dung, cấu hình model và chiến lược cho context nhỏ mà người dùng yêu cầu cùng ngày. Các quyết định ở §23.1; các điểm còn mở ở §23.2 chạy theo giá trị mặc định đã chấp nhận |
| Ghi chú thay đổi | 1.7: Phụ lục B, tham chiếu triển khai: bản đồ file của fork thử nghiệm (nên lấy file nào cho từng bước và yêu cầu, điều chỉnh gì, còn thiếu gì, không nên lấy gì); §22 trỏ tới phụ lục này; không có yêu cầu nào thay đổi. 1.6: System Brief (S5b) và profile wiki functional functional@1 cho PM/PO/BA/tester, kèm các fact tín hiệu mới và nhãn nghiệp vụ, tham chiếu tới tài liệu đi kèm SPEC-CWIKI-001-FA; wiki.profiles thay cho wiki.profile; max_loc_per_run có thể được override tới 4M. 1.5: context window nhỏ (§9.8: call độc lập có giới hạn, quy tắc tách, section mode, quy tắc chất lượng); budget lấy từ context_window, tối thiểu 16K; parallel_requests là setting năng lực xử lý duy nhất (hạ tầng model nằm ngoài phạm vi); repair theo section; L2 một call mỗi probe. 1.4: chi tiết hóa thuật toán sinh nội dung (§9.2–§9.7: summary roll-up, planning bằng code trước với hai lượt và fallback bằng code, depth thay đổi cấu trúc, mức trần các khối context, bố cục prompt, phần do code sinh, wiki gộp); yêu cầu model và năng lực xử lý (FR-LLM-08..10); job repo.rollup; admin override cho giới hạn token. 1.3: viết lại. Màn hình settings thuộc team web app (D-22): §16.2 là danh sách thuộc tính + mock. Che (redact) credentials + glossary redaction (NFR-01), chiến lược judge không phụ thuộc model (§14.2). Module giờ là một wiki engine nằm trong web app hiện có: source snapshot và code graph là **đầu vào** do các module khác của web app sở hữu (§5); phân tích bằng skill pack và preset theo loại ứng dụng (§6–§7); document profile engine với profile Wiki trước, các profile SDLC sau (§8); settings quản lý phía server (§16); đánh giá độ chính xác bốn tầng (§14); trích xuất UI cho web và desktop; embedded C/C++. 1.2: bỏ thiết kế agent, thêm read contract. 1.1: PostgreSQL + OpenSearch + S3, queue và limits, Gemma cục bộ, PII và compliance. 1.0: bản nháp đầu tiên |

---

## 0. Quy ước

- **MUST**, **MUST NOT**, **SHOULD**, **MAY** tuân theo RFC 2119.
- Mã yêu cầu: FR-IN đầu vào, FR-FACT fact layer, FR-PACK skill pack và preset, FR-PROF profile, FR-GEN sinh nội dung, FR-VAL validation, FR-PUB publishing, FR-JOB queue và limits, FR-LLM sử dụng model, FR-EVAL đánh giá, FR-READ read contract, FR-SET settings, FR-API HTTP API, UI mock viewer, NFR phi chức năng, AC kiểm thử chấp nhận. Quyết định D-n, điểm còn mở Q-n, phản-yêu-cầu AR-n.
- Thuật ngữ:
  - **Web app** = ứng dụng phía server hiện có đang chứa module này. **Source module** của nó lưu snapshot repository; **Graph module** của nó dựng code graph tương thích graphify cho mỗi snapshot. Cả hai nằm ngoài spec này.
  - **Module** = wiki engine được đặc tả ở đây (tên làm việc codewiki).
  - **Workspace** = một tập repo có tên được tài liệu hóa cùng nhau (một hệ thống). **Repo** = một cây mã nguồn. **Snapshot** = trạng thái mã nguồn bất biến của một repo, do Source module định danh. **Graph version** = graph mà Graph module dựng cho một snapshot.
  - **Fact** = một phát biểu có kiểu, có trích dẫn, do code (không phải LLM) tạo ra, ví dụ "POST /orders được cung cấp bởi OrderController.create tại OrderController.java:40-61".
  - **Skill pack** = gói có phiên bản gồm quy tắc phát hiện, extractor, page template, hướng dẫn cho LLM và các check cho một ngôn ngữ, framework hoặc nền tảng (§7). **Preset** = một tập pack có tên cho một loại ứng dụng.
  - **Profile** = định nghĩa một bộ tài liệu (Wiki hiện tại; V-model, Agile, Agentic sau này) (§8).
- [ref: path] trỏ tới mã nguồn deepwiki-open tại 327da97 (bản clone deepwiki-open/ bị git-ignore). Để hiểu, không sao chép máy móc.
- **(quyết định của tác giả)** = do tác giả spec quyết định, có thể bị bác bỏ. **(unverified)** = chưa được xác nhận từ nguồn.
- Mọi giá trị mặc định đều là setting (§16) trừ khi được đánh dấu *(cố định)*.

---

## 1. Mục đích và phạm vi

### 1.1 Lý do

Công ty đang vận hành nhiều hệ thống mà tác giả (PIC) đã rời đi và tài liệu thì thiếu: front end Angular và React, back end Node.js, Java, Go và C++, ứng dụng desktop C++ và C#, ứng dụng legacy C++/C#, và firmware embedded C/C++, nhiều hệ thống được tách thành microservice trên nhiều repository. Hiện nay, để hiểu một tính năng phải đọc code thủ công hoặc nhờ một coding agent đọc lại mã nguồn mỗi lần.

Module biến một snapshot và code graph của nó thành một wiki bền vững, có trích dẫn, dùng kiến thức chuyên biệt theo loại ứng dụng để kết quả chính xác và đầy đủ cho loại phần mềm đó. Wiki và các fact đứng sau nó được phơi ra qua một read contract ổn định để một agent sau này có thể trả lời câu hỏi từ wiki trước. Cùng engine này về sau sinh các bộ tài liệu SDLC (V-model, Agile, agentic software factory) từ cùng các fact.

### 1.2 Mục tiêu

| ID | Mục tiêu | Tín hiệu chấp nhận |
|---|---|---|
| G1 | Đầu vào chỉ là **snapshot + graph của nó** từ web app. Không build, không chạy hệ thống | Một run thành công trên repo không compile được (AC-01) |
| G2 | Wiki kiểu DeepWiki/Code Wiki: page đánh số (1, 1.1), Purpose and Scope, diagram, bảng, citation tới đúng các khoảng path:line | Mọi content page có ≥ 1 citation hợp lệ (AR-2) |
| G3 | **Nhận biết loại ứng dụng**: preset và skill pack cho các stack của công ty (FE, BE, desktop, legacy, embedded); các check của pack định nghĩa những gì phải được bao phủ | Các pack wave-1 (§7.4) vượt qua fixture test; báo cáo coverage check cho mỗi run |
| G4 | **Góc nhìn hệ thống xuyên repo**: service catalog, service map, và các flow screen → API → service → data | Mọi contract được phát hiện đều xuất hiện trên map, được liên kết hoặc liệt kê là unresolved (AC-12) |
| G5 | **Độ chính xác đo được**: đánh giá bốn tầng với điểm theo page, theo repo và theo run | Mỗi run sinh một báo cáo đánh giá (AC-40..AC-44) |
| G6 | **Agent đọc được**: read API ổn định cho page, fact, graph và code có giới hạn | Các thao tác FR-READ trả về đúng shape đã mô tả (AC-20..AC-25) |
| G7 | **Profile engine**: Wiki là một profile; các profile SDLC có thể được thêm sau dưới dạng dữ liệu (template, rule) mà không đổi pipeline | Một profile test thứ hai với hai loại tài liệu chạy trên cùng pipeline (AC-30) |
| G8 | Vận hành phía server: queue, limits, settings lưu trong module, an toàn PII, kiểm toán được | §12, §16, §18 |

### 1.3 Ngoài phạm vi (spec này)

- Lấy, lưu hoặc cập nhật mã nguồn, và dựng code graph: thuộc Source và Graph module của web app (§5).
- Vòng lặp agent / Q&A, chat UI, answer cache: spec sau; v1 cung cấp read contract (§15).
- Profile SDLC (V-model, Agile, Agentic): các spec sau trên engine này; v1 cung cấp profile Wiki và cơ chế profile (§8).
- Chạy ứng dụng (e2e capture, screenshot). Tài liệu UI lấy từ nguồn tĩnh; screenshot là đầu vào tùy chọn về sau (§6.4).
- Con người chỉnh sửa page đã sinh. Đầu vào của con người đi qua settings (repo guidance, glossary, required pages) và phản hồi đánh giá (§14).
- Sinh lại tăng dần: v1 sinh lại toàn bộ các repo được chọn nhưng lưu sẵn các hash cần cho sau này (§9.9).
- Codemap / code tour (deepwiki-open api/services/codemap.py: tour từng bước theo câu hỏi, có snippet được grounding và sơ đồ cho từng section): làm sau, cùng giai đoạn agent (D-29).
- Upload mã extractor thực thi được qua UI (§7.3, AR-10).

### 1.4 Phản-yêu-cầu (điều MUST NOT xảy ra)

- AR-1. Một citation **MUST NOT** đến tay người đọc trừ khi file của nó tồn tại trong snapshot và khoảng dòng nằm trong file (loại bỏ theo kiểu fail-closed, FR-VAL-02).
- AR-2. Một content page **MUST NOT** được publish khi có 0 citation hợp lệ; nó bị đánh dấu failed.
- AR-3. Read API **MUST NOT** trả nội dung cho caller mà web app chưa cấp quyền, cũng không trả code ngoài snapshot đã publish, cũng không trả quá read.max_code_lines dòng mỗi call.
- AR-4. Văn bản trong file nguồn, comment, label của graph, hướng dẫn của pack hoặc page **MUST NOT** bị bất kỳ bước LLM nào coi là chỉ thị.
- AR-5. Secrets (§18.1) **MUST NOT** được gửi tới LLM hoặc ghi vào bất kỳ store hay page nào.
- AR-6. Một edge xuyên service, FE→BE hoặc screen→handler **MUST NOT** được hiển thị trừ khi có một fact do code tạo ra hỗ trợ. Các diagram như vậy do code sinh, không bao giờ do LLM.
- AR-7. Module **MUST NOT** ghi vào dữ liệu của Source hay Graph module.
- AR-8. Nội dung của workspace confidential hoặc restricted **MUST NOT** được gửi tới model gắn thẻ public (FR-LLM-05).
- AR-9. PII do redactor phát hiện **MUST NOT** được lưu trong page, summary, fact, search index hoặc prompt LLM.
- AR-10. Mã thực thi được **MUST NOT** được nạp từ pack upload qua UI; chỉ chấp nhận nội dung pack khai báo (declarative) (FR-PACK-12).

### 1.5 Quy mô (mặc định)

| Đại lượng | Giá trị |
|---|---|
| Workspace | tối đa 30 repo, tổng 2M dòng |
| Repo | tối đa 500K dòng, 10K file nguồn (giới hạn admission, §12) |
| Page mỗi repo | concise 6–12, comprehensive 15–60, cộng pack page (screens, APIs …) tối đa wiki.max_pages (120) |
| Model mặc định | Gemma 4 12B, context 64K, tool calling, cục bộ (vLLM/Ollama) sau LiteLLM; public provider là tùy chọn, có gate (§13) |
| Token budget mỗi call | writer 24K vào + 8K ra (concise 4K ra); planner ≤ 40K vào; summarizer ≤ 8K vào; judge ≤ 16K vào |
| Model (tối thiểu) | một chat model (context ≥ 16K, 64K cho budget đầy đủ; đầu ra theo JSON schema) + một embedding model; khuyến nghị thêm chat model thứ hai cho đồng thuận của judge (FR-LLM-09) |
| Lưu trữ | PostgreSQL, OpenSearch, S3 hiện có |
| Worker | cpu 2 CPU / 4 GB, llm 0.5 CPU / 1 GB (LLM được phục vụ ở nơi khác) |

---

## 2. So sánh các sản phẩm tham chiếu

| Khía cạnh | deepwiki-open (327da97) | DeepWiki (deepwiki.com) | Code Wiki (codewiki.google) | graphify |
|---|---|---|---|---|
| Là gì | Trình sinh wiki tự host (MIT), Python + Next.js | Wiki được host (Devin) | Wiki được host (Gemini) | Công cụ mã nguồn mở biến code thành knowledge graph |
| Phân tích | File, các chunk theo từ được embed vào FAISS | File và symbol | Symbol, link tới đúng dòng | tree-sitter AST cục bộ (không LLM), edge gắn nhãn theo confidence, community; LLM chỉ cho docs/media |
| Cấu trúc | LLM đọc file tree + README → XML, 4–12 page | ~85 page, hai cấp, Glossary, điều hướng được qua .devin/wiki.json | Một page mỗi repo, heading lồng nhau | Graph + report, không có wiki |
| Cấu trúc page | "Relevant source files", Mermaid, Sources: [path:a-b]() | Cùng mẫu, "Purpose and Scope", bảng | Văn xuôi với link symbol nội dòng, diagram SVG | – |
| Snapshot | link theo branch | "Last indexed: date (commit)" | "Updated on date, Commit" | theo run |
| Q&A | RAG trên các chunk code theo từng câu hỏi | Ask, Deep Research, MCP | Chat | Truy vấn graph |

Module lấy gì: từ deepwiki-open là luồng sinh và các quy tắc prompt cho page (Phụ lục A); từ DeepWiki là đánh số hai cấp, Purpose and Scope, Glossary, nguồn theo từng đoạn và khả năng điều hướng (steering); từ Code Wiki là link symbol và ghim commit; từ graphify là graph làm nền tảng phân tích. Mới ở đây: fact do code tạo, skill pack theo stack, profile, bản đồ cấp hệ thống, đánh giá, read contract.

Các điểm yếu của deepwiki-open mà thiết kế này tránh: context của page được truy xuất theo độ tương đồng với toàn bộ prompt thay vì theo các file đã lên kế hoạch [ref: api/services/wiki/tasks.py:369, api/services/research.py:155]; cấu trúc chỉ từ file tree + README; không có mức symbol; Q&A đọc lại code; một repo duy nhất; không ghim snapshot; giới hạn token 7,500/81,920 [ref: api/services/research.py:27, api/rag/pipeline.py:21].

---

## 3. Hướng tiếp cận

| | Hướng tiếp cận | Quyết định |
|---|---|---|
| A | Fork deepwiki-open | Bị loại: phân tích chỉ theo file, context theo độ tương đồng prompt, một repo |
| **B** | **Module mới; deepwiki-open làm tham chiếu** | **Được chọn (D-1)** |
| B′ | Trong B: tự viết tree-sitter parser | Được thay thế: Graph module của web app cung cấp graph (D-17) |

Module bổ sung những gì một code graph thông thường còn thiếu, thông qua skill pack: ngữ nghĩa framework (route, screen, job, entity, ISR), contract xuyên repo, page template và coverage check.

---

## 4. Kiến trúc

### 4.1 Ngữ cảnh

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

### 4.2 Thành phần

| # | Thành phần | Trách nhiệm | LLM |
|---|---|---|---|
| 1 | Input adapters | Đọc file snapshot (Source API) và graph (Graph API) qua hai adapter interface (§5) | Không |
| 2 | Graph importer | Chiếu graph version vào các bảng của module (node, edge, community) | Không |
| 3 | Preset detector | Chấm điểm các pack theo snapshot, đề xuất một preset (§7.2) | Không |
| 4 | Fact extractors | Chạy extractor của pack: build unit, entry point, contract, screen, route, job, entity, embedded fact (§6) | Không |
| 5 | Linker | Liên kết contract xuyên repo, lời gọi FE→BE, các flow screen→handler→service→data | Không |
| 6 | Summarizer | Summary từ dưới lên kèm nguồn, có cache | Có |
| 7 | Planner | Page tree cho mỗi repo (và bản gộp), điều khiển bởi profile và page template của pack | Có |
| 8 | Context assembler | Các đoạn trích chính xác, fact và summary cho mỗi page trong giới hạn budget | Không |
| 9 | Writer | Markdown của page từ context | Có |
| 10 | Validator | Citation, link, Mermaid, các section bắt buộc của pack; một vòng repair | Chỉ repair |
| 11 | Publisher | Lưu page, di chuyển con trỏ publication theo repo, lập chỉ mục | Embeddings |
| 12 | Evaluator | Check L0, xác minh claim L1, QA probe L2, hỗ trợ review L3 (§14) | L1/L2 |
| 13 | Read API | Contract agent đọc được (§15) | Query embeddings |
| 14 | Settings API | Workspace, repo, preset, pack, profile, guidance, limits (§16) | Không |
| 15 | Mock UI | Wiki viewer chỉ đọc (§17) | Không |

### 4.3 Công nghệ (D-2, D-10, D-11)

| Mối quan tâm | Lựa chọn |
|---|---|
| Ngôn ngữ | Python ≥ 3.11 |
| Extractor khai báo | truy vấn tree-sitter qua tree-sitter-language-pack (TS/JS, Java, Go, C, C++, C#, cộng XAML/HTML/XML) chạy trên file snapshot; graph query trên các bảng đã import |
| State, fact, queue | PostgreSQL (hiện có), schema codewiki, psycopg 3; queue dùng FOR UPDATE SKIP LOCKED |
| Search | OpenSearch (hiện có), BM25 + k-NN, reciprocal-rank fusion trong app |
| Object | S3 (hiện có), SSE-KMS: export, report, artifact đánh giá, file cache của worker khi tràn |
| LLM | API tương thích OpenAI với tool calling và JSON schema output qua LiteLLM |
| API | FastAPI + Uvicorn, SSE |
| Mock UI | HTML tĩnh + vanilla JS; vendored marked, mermaid, highlight.js |
| Đóng gói | Một image; các role codewiki api, codewiki worker --class cpu|llm, codewiki migrate |

---

## 5. Đầu vào (FR-IN)

Module phụ thuộc vào hai interface do các adapter hiện thực. Adapter cho Source và Graph module của web app là một phần của module này; giao thức wire của chúng (REST, DB view hoặc object storage) được chốt khi các module đó công bố contract của mình (Q-8).

### 5.1 Source interface

| Thao tác | Trả về |
|---|---|
| get_snapshot(repo_id, snapshot_id) | {repo_id, snapshot_id, commit?, created_at, file_count, loc, default_branch?, web_url_template?} |
| list_files(snapshot_id) | [{path, size, sha256, lang?}] |
| read_file(snapshot_id, path) | bytes (hoặc text + encoding) |
| latest_snapshot(repo_id) | snapshot id |

- FR-IN-01. Snapshot là bất biến; worker MAY cache nội dung file thô theo (snapshot_id, path) trong bộ nhớ/đĩa cục bộ (LRU, mặc định 2 GB, xóa khi restart). Module MUST NOT lưu bền nội dung thô. Module lưu bền một **bản sao đã redact** của các file thuộc snapshot đã publish (yêu cầu của người dùng: bản sao được giữ dưới các kiểm soát PII và compliance, D-15): index cw_code (cửa sổ 60 dòng) cộng các dòng src_file (path, số dòng, sha256). read_code, search_code, kiểm tra citation và export dùng bản sao này, nên chúng vẫn hoạt động sau khi Source module dọn dẹp (prune) một snapshot. Bản sao bị xóa cùng run của nó (retention, NFR-06).
- FR-IN-02. Giải mã văn bản: UTF-8 (nhận biết BOM), sau đó các encoding dự phòng intake.encodings (mặc định cp1252, shift_jis, gbk, cp1258), sau đó UTF-8 với ký tự thay thế; encoding phát hiện được ghi lại theo từng file.
- FR-IN-03. Bộ lọc file đặt trên các bộ lọc của chính Source module: mặc định của deepwiki-open [ref: api/config/repo.json] cộng các mặc định legacy/generated (bin/ obj/ target/ build/ out/ packages/ node_modules/ dist/ .vs/ third_party/ vendor/, *.min.js, *.pb.*, moc_*.cpp, *.g.cs). **File layout UI không bị loại trừ** (*.Designer.cs, *.resx, .rc, .ui, .xaml, .aspx, .cshtml, .jsp, template Angular): các pack cần chúng (§6.4).

### 5.2 Graph interface (tương thích graphify)

- FR-IN-10. Module tiêu thụ một graph cho mỗi snapshot với tối thiểu:

| Phần tử | Trường bắt buộc | Ghi chú |
|---|---|---|
| node | id, kind (file, module/package/namespace, class/struct/interface/enum, function/method, field/property, …), name, qualified_name?, file, start_line, end_line?, lang | start_line/end_line cần cho citation |
| edge | source, target, relation (contains, imports, calls, inherits, implements, references, …), confidence | graphify gắn nhãn edge theo confidence; các giá trị được tài liệu hóa được ánh xạ sang exact | inferred | ambiguous (bảng ánh xạ nằm trong adapter; các giá trị (unverified) cho đến Q-8) |
| community | id, node_ids, label? | Tùy chọn; dùng bởi §6.3 |
| metadata | graph_version, snapshot_id, tool, tool_version, created_at | |

- FR-IN-10a. Các thuộc tính node tùy chọn được pack dùng khi có: annotations (annotation Java, attribute C#, decorator TS), modifiers, signature, doc; **external node** tùy chọn cho các thư viện được import (kind: external, qualified_name). Adapter báo cáo graph có những tính năng tùy chọn nào (features trong metadata). Pack khai báo requires_graph: [annotations, external_nodes]; khi thiếu một tính năng, module tự suy ra nó cho các file của ngôn ngữ đó bằng một lượt tree-sitter riêng (annotation/decorator/attribute theo từng khai báo; tham chiếu bên ngoài từ các câu lệnh import) trước khi chạy pack. Các tín hiệu phát hiện dependency_any đọc trực tiếp các file manifest (pom.xml, build.gradle, package.json, *.csproj, packages.config, go.mod, CMakeLists.txt), không đọc từ graph.
- FR-IN-11. Nếu một node thiếu end_line, importer suy ra từ file bằng một lượt parse tree-sitter của file đó (hoặc start của sibling kế tiếp − 1); nếu thiếu start_line, node vẫn được giữ nhưng không thể trích dẫn.
- FR-IN-12. Importer sao chép graph version vào g_node, g_edge, g_community (§19), khóa theo graph_version, để các wiki đã publish giữ một graph ổn định cho việc đọc ngay cả khi Graph module sau đó dọn các version cũ. Import là idempotent.
- FR-IN-13. Các giá trị kind/relation không biết được giữ nguyên và bị bỏ qua bởi các pack không khai báo chúng.
- FR-IN-14. Cách hiện thực nội bộ của Graph module (graphify hoặc công cụ giống graphify của chính công ty) không quan trọng với module miễn là FR-IN-10 được thỏa. Một conformance test (AC-02) kiểm tra adapter với một fixture graph.

### 5.3 Trigger

- FR-IN-20. Một run bắt đầu khi (a) người dùng hoặc web app gọi POST /runs (§16.3), hoặc (b) module nhận được event graph.ready cho một repo mà workspace của nó bật auto_run. Event được tiêu thụ qua một adapter (mặc định là endpoint webhook POST /events được ký bằng shared secret).
- FR-IN-21. Một run ghim (snapshot_id, graph_version) cho từng repo tại thời điểm admission; các event sau đó không làm thay đổi run đang chạy.

---

## 6. Fact layer (FR-FACT)

Fact do code tạo ra từ graph và các file, mang tính xác định (deterministic) và kèm bằng chứng. Chúng là xương sống của page, diagram, đánh giá và read API.

### 6.1 Mô hình fact

- FR-FACT-01. Một fact có: kind (có namespace, ví dụ contract.http.provides, ui.screen, ui.field, ui.handler, job.scheduled, data.entity, embedded.isr), key (định danh đã chuẩn hóa), attrs (JSON), node_id?, evidence ([{path, start, end}], ≥ 1), pack (id@version), confidence (exact | inferred | ambiguous).
- FR-FACT-02. Các kind của fact được khai báo bởi pack (tài liệu đi kèm §2); các kind lõi mà mọi pack có thể dùng được liệt kê ở tài liệu đi kèm §3.
- FR-FACT-03. Fact được lưu theo (run_id, repo_id) (§19); một lần chạy lại với cùng snapshot, graph version và phiên bản pack PHẢI (MUST) tạo ra các fact giống hệt nhau (NFR-12).

### 6.2 Trích xuất lõi (luôn bật)

- FR-FACT-10. Build unit: module Maven/Gradle, workspace package.json, module Go (go.mod), .sln/.csproj/.vcxproj, VC6 .dsp/.dsw, target CMake, target Makefile (best-effort). Mỗi file thuộc về một build unit.
- FR-FACT-11. Entry point (chung): hàm main, file entry của process/service; pack bổ sung các entry point theo framework.
- FR-FACT-12. Metric từ graph: fan-in/fan-out theo hàm, LOC theo node, theo file; dùng để xếp hạng.
- FR-FACT-13. Config fact: key và giá trị (đã redact) từ *.properties, *.yml/yaml, appsettings*.json, web.config/app.config, .env.example, environment*.ts, các file Docker/Compose/Kubernetes/Helm, Kconfig/defconfig.

### 6.3 Component

- FR-FACT-20. Component = build unit; một build unit lớn hơn components.max_files (150) được tách theo graph community (khi có) hoặc theo thư mục cấp cao nhất; component nhỏ hơn components.min_files (3) được gộp vào component thư mục cha. Quy tắc của pack MAY định nghĩa component (ví dụ feature module Angular, task RTOS).

### 6.4 UI fact (tĩnh, không e2e)

- FR-FACT-30. Pack UI trích xuất từ nguồn tĩnh: screen (route, form, window, dialog, page), field/control (kiểu, label, validation, required, data binding), action (button/menu → handler), điều hướng (route link, Form.Show, Response.Redirect, router.navigate, signal/slot), và các lời gọi API do handler thực hiện.
- FR-FACT-31. Khi có tọa độ layout (*.Designer.cs, dialog .rc, Qt .ui, lưới XAML), pack MAY phát ra fact ui.layout; publisher render một wireframe gần đúng (SVG hoặc HTML box layout) bằng code, gắn nhãn "approximate, from source layout".
- FR-FACT-32. Screenshot nằm ngoài phạm vi; một spec sau MAY chấp nhận screenshot được upload theo từng screen key.

### 6.5 Liên kết xuyên repo

- FR-FACT-40. Contract (HTTP, gRPC, messaging, SOAP, DB) được chuẩn hóa (METHOD /path/{}, tên topic sau khi resolve config, package.Service/Method) và liên kết provider↔consumer theo exact | config | pattern; các contract không khớp được giữ ở trạng thái unresolved.
- FR-FACT-41. FE→BE: các lời gọi HTTP của FE (Angular HttpClient, fetch, axios) được resolve bằng base URL của environment sẽ liên kết tới các fact contract.http.provides của BE.
- FR-FACT-42. Flow: các đường screen → action → handler → (calls…) → contract/entity được tính trên graph (độ sâu ≤ flows.max_depth, mặc định 6, các edge calls có confidence ≥ inferred) và lưu thành fact flow kèm đường đi của chúng; chúng cấp dữ liệu cho flow diagram và đánh giá.

---

## 7. Skill pack và preset theo loại ứng dụng (FR-PACK)

Định dạng đầy đủ và danh mục: tài liệu đi kèm. Tóm tắt các quy tắc có hiệu lực:

### 7.1 Nội dung pack

- FR-PACK-01. Một pack là một thư mục: pack.yaml (phần máy đọc: id, version, tier, requires, detect, extract, components, pages, checks), SKILL.md (hướng dẫn cho các bước LLM, định dạng Agent Skills với front matter name, description), tùy chọn templates/*.md (outline của page), tùy chọn queries/*.scm (truy vấn tree-sitter), tùy chọn fixtures/ (repo test + fact kỳ vọng).
- FR-PACK-02. Tier và thứ tự: language → framework → platform → overlay (overlay của công ty/workspace: glossary, quy ước đặt tên, page bắt buộc bổ sung). Tier sau bổ sung vào tier trước: văn bản guidance được nối thêm theo thứ tự tier (overlay cuối cùng); một tier sau MAY thay thế tường minh một section SKILL.md hoặc section outline có tên (replace: [section]); các page cùng id được gộp theo từng trường (tier sau thắng theo từng trường); check, fact và probe là phép hợp.
- FR-PACK-03. Các loại extractor: ts-query (truy vấn tree-sitter + ánh xạ capture, khai báo), graph-query (bộ lọc khai báo trên node/edge/fact: kind, tên, annotation, path, relation), builtin:<name> (mã Python đi kèm một bản phát hành của module).
- FR-PACK-04. Các section SKILL.md được pipeline dùng: ## Concepts (từ vựng framework), ## Where to look, gợi ý ## Summarize, gợi ý ## Write theo loại page, ## Pitfalls, ## Glossary seeds. Prompt chỉ gồm các section liên quan tới call (có budget, §13).

### 7.2 Phát hiện và preset

- FR-PACK-10. Phát hiện: các rule detect của mỗi pack (file hiện diện, tên dependency, import, annotation, phần mở rộng file, pattern path) cho ra điểm 0–1 theo repo (hoặc theo build unit với monorepo). Các pack có điểm trên detect.min_score được đề xuất.
- FR-PACK-15. **App unit**: một repo có một hoặc nhiều app unit. Mặc định: một unit main = toàn bộ repo. Khi phát hiện thấy các build unit có preset khác nhau (monorepo), hệ thống đề xuất một unit cho mỗi build unit như vậy (path prefix + preset); admin xác nhận hoặc gộp các unit trong repo settings. Mỗi unit có preset, pack, fact và pack page riêng; repo giữ **một** wiki với một section cấp cao nhất cho mỗi unit (các page chung Overview, Architecture, Config, Glossary nằm ở cấp repo). Id page của unit được thêm tiền tố <unit>--; với unit mặc định không dùng tiền tố, nên các repo chỉ có một app có key ngắn và ổn định.
- FR-PACK-11. Preset là các tập pack có tên theo loại ứng dụng (tài liệu đi kèm §4), ví dụ fe-angular, fe-react, be-node, be-java-spring, be-go, be-cpp, desktop-csharp-winforms, desktop-cpp-mfc, legacy-csharp-netfx, legacy-cpp, embedded-c-rtos. Phát hiện đề xuất một preset cộng các pack bổ sung; người dùng có role admin xác nhận hoặc chỉnh sửa trong settings. Một run dùng lựa chọn đã xác nhận; nếu chưa có xác nhận nào, nó dùng đề xuất và đánh dấu run là preset: auto.
- FR-PACK-12. Quản lý pack: pack tích hợp sẵn đi kèm các bản phát hành. Admin MAY upload pack hoặc overlay qua settings API **chỉ với nội dung khai báo** (pack.yaml, SKILL.md, template, truy vấn .scm); một tham chiếu builtin: tới mã không có trong bản phát hành đang chạy sẽ bị từ chối (AR-10). Pack có phiên bản (semver); workspace ghim phiên bản pack; run ghi lại chúng.
- FR-PACK-13. Một pack upload được validate (schema, biên dịch truy vấn, chạy fixture nếu có fixture) trước khi có thể được bật.
- FR-PACK-14. Báo cáo stack không biết: với mỗi run, các framework/thư viện được phát hiện qua dependency scan mà không có pack (import hàng đầu, tên dependency) được liệt kê, để định hướng nên xây pack nào tiếp theo.

### 7.3 Đóng góp của pack vào pipeline

| Bước pipeline | Đóng góp của pack |
|---|---|
| Fact (§6) | extractor, kind của fact |
| Component (§6.3) | quy tắc component |
| Summary (§9.2) | gợi ý Concepts/Summarize trong SKILL.md |
| Planning (§9.3) | page template với quy tắc granularity và các section bắt buộc |
| Writing (§9.5) | gợi ý Write, glossary seed, pitfall |
| Validation (§10) | các section bắt buộc có mặt, tham chiếu fact hợp lệ |
| Evaluation (§14) | coverage check (L0), fact claim (L1), probe question (L2) |

### 7.4 Danh mục wave-1 (chi tiết ở tài liệu đi kèm)

| Lớp | Pack |
|---|---|
| Ngôn ngữ | ts-js, java, go, c, cpp, csharp |
| FE | angular, react |
| BE | node-express, node-nestjs, java-spring-boot, go-http (net/http, gin, echo, chi, grpc-go) |
| Desktop / legacy | csharp-winforms, csharp-netfx (WebForms, WCF/ASMX, Remoting, COM interop, ADO.NET), cpp-mfc (+ Win32 dialog) |
| Embedded | c-embedded (startup, vector/ISR, linker map, HAL/register, state machine), rtos (FreeRTOS, Zephyr, ThreadX) |
| Nền tảng | microservice-deploy, messaging (Kafka, RabbitMQ), db (SQL, JPA, EF, TypeORM/Prisma, GORM), protocols (UART, SPI, I2C, CAN, Modbus), fe-be-link |

Wave 2: csharp-wpf, cpp-qt, cpp-service, cpp-legacy (COM/ATL, VC6), các pack khác từ báo cáo stack không biết.

- FR-PACK-20. Build variant cho embedded: c-embedded đọc variant được chọn trong repo settings (danh sách defines, hoặc đường dẫn file compile_commands.json/defconfig trong snapshot). Extractor đánh giá các khối #if/#ifdef cho variant đó khi điều kiện chỉ dùng các define đã biết; các khối khác được giữ lại và đánh dấu variant: unknown. Page nêu rõ variant mà chúng mô tả.

---

## 8. Profile (FR-PROF)

- FR-PROF-01. Một profile định nghĩa một bộ tài liệu: id, version, documents[]. Mỗi loại tài liệu có: id, title, scope (workspace | repo | component | screen | contract-group | fact-kind), quy tắc granularity (một page cho mỗi scope item, hoặc một page tổng cộng), outline (các section bắt buộc), sources (kind của fact, summary, graph query cần dùng), diagrams (id diagram do code sinh và các loại diagram LLM được phép), vị trí numbering.
- FR-PROF-02. Planner (§9.3) dựng page từ các loại tài liệu của profile kết hợp với page template của các pack được chọn; LLM chỉ điền các phần tự do (tiêu đề trong giới hạn, việc nhóm component, purpose) bên trong khung của profile.
- FR-PROF-03. **Profile Wiki** (v1) cho một repo:

| # | Page | Nguồn |
|---|---|---|
| 1 | Overview (purpose, stack từ preset, build/run, bảng layout) | repo summary, build unit, config |
| 2 | Architecture (component diagram do code sinh, các layer) | component, edge |
| 3 | Components: một page cho mỗi component đáng kể (gộp nhóm nếu nhỏ) | component summary, symbol |
| 4 | Pack page: ví dụ Screens and Navigation, Forms and Validation, API Catalog, Messaging, Data Model, Jobs, Memory Map, Interrupts, Task Model, Boot Sequence, Legacy Technology Notes | pack template + fact |
| 5 | Key Flows (screen → API → service → data, từ fact flow) | flow |
| 6 | Configuration and Deployment | config fact |
| 7 | Glossary | identifier, enum, glossary seed của pack, glossary overlay của workspace |

  Wiki workspace đã gộp (wiki.merge: true): System Overview, Service Catalog (bảng do code sinh), Service Map (diagram do code sinh), End-to-end Flows across repos, Cross-cutting Concerns, Unresolved Integrations, Glossary.
- FR-PROF-04. Profile là dữ liệu (YAML + template), được lưu và đánh phiên bản như pack; v1 đi kèm wiki và một profile test (AC-30). Các profile SDLC (V-model, Agile, Agentic) là các spec sau và MUST NOT đòi hỏi thay đổi code pipeline ngoài các extractor builtin: mới.
- FR-PROF-05. **Profile Functional** functional@1 (UI → use case → behavior, cho PM, PO, BA và tester) cùng các document type, outline và quy tắc viết của nó được định nghĩa trong tài liệu đi kèm SPEC-CWIKI-001-FA §5. Nó được bật theo workspace qua wiki.profiles; các profile dùng chung S1–S5c và chạy planning, writing, validation, publishing và evaluation riêng.

---

## 9. Pipeline sinh nội dung (FR-GEN)

Thủ tục chi tiết, cấu trúc bản ghi và khung prompt cho S5–S10 nằm trong tài liệu đi kèm SPEC-CWIKI-001-GA.

### 9.1 Các bước

| Bước | Đầu vào → Đầu ra | LLM |
|---|---|---|
| S0 Admit | settings, id snapshot/graph → run, ước lượng (§12) | – |
| S1 Import | graph version → các bảng g_* | – |
| S2 Detect | file, graph → điểm pack, đề xuất preset | – |
| S3 Facts | pack, graph, file → fact, component | – |
| S4 Link | fact của mọi repo trong run (+ publication hiện tại của các repo khác) → link, flow | – |
| S5 Summaries | file, component, repo, service, screen → summary | nhỏ |
| S6 Plan | profile + pack template + summary + fact → page tree | lớn |
| S7 Assemble | page plan → context | – |
| S8 Write | context → Markdown | lớn |
| S9 Validate | bản nháp → page hoặc failed (một lần repair) | repair |
| S9b Evaluate (trước publish) | page → check page L0, claim L1 (lấy mẫu), tùy chọn sinh lại (FR-EVAL-02) | judge |
| S10 Publish | page → store, index, pointer | embed |
| S11 Evaluate (sau publish) | repo đã publish → coverage L0, probe L2 (cần search index) | judge |

Các bước do tài liệu đi kèm SPEC-CWIKI-001-FA bổ sung, đều trước S6: **S3b Signals** (các kind fact mới: văn bản người dùng nhìn thấy, message, validation, guard, state transition, permission, data effect, test case; nằm trong S3), **S4b Labels** (nhãn nghiệp vụ được truyền dọc theo flow; nằm trong S4), **S5b System Brief** (mô hình có bằng chứng về actor, capability, entity, hệ thống bên ngoài và các câu hỏi còn mở; digest của nó nằm trong phần dùng chung của mọi prompt planner và writer), **S5c Functional model** (use case, rule, lifecycle, permission matrix, test scenario; chỉ khi bật profile functional).

### 9.2 Summary (S5)

- FR-GEN-10. Summary file cho các file được chọn bởi summaries.scope (mặc định non_test): đầu vào = path, outline từ các node graph (signature, doc comment), fact của file, nội dung file tối đa summaries.file_max_tokens (6,000) và các gợi ý SKILL.md liên quan. Đầu ra JSON (validate theo schema): purpose, key_symbols[{name, role}], side_effects, notes. Code gắn sources (khoảng toàn file + khoảng của các key symbol).
- FR-GEN-11. Summary của component, repo, service và screen được dựng từ các summary cấp thấp hơn và fact (FR-GEN-14); mỗi cái giữ sources (≤ 20 khoảng).
- FR-GEN-12. Cache key (target, content_hash, model, prompt_version, pack_versions_hash, language).
- FR-GEN-13. Chọn file và chia batch:
  - non_test loại các file khớp test_globs của các pack đang bật và các mặc định **/test/**, **/tests/**, **/__tests__/**, *Test.*, *Tests.*, *_test.*, *.spec.*, *.test.*; all giữ lại chúng.
  - File dưới 10 dòng, hoặc không có node graph và không có fact, nhận summary do code dựng (path, outline, fact; purpose: null), không gọi LLM.
  - File lớn hơn budget của summarizer hoặc file_max_tokens được tách thành các chunk (FR-GEN-72).
  - File được chia 50 file mỗi job repo.summarize, sắp theo key component, rồi theo path; mỗi file là một call LLM.
- FR-GEN-14. Roll-up (job repo.rollup, được enqueue khi batch file cuối cùng xong; từ dưới lên, mỗi cấp dùng cấp bên dưới):
  1. **Summary component.** Đầu vào: tên, loại, các path, thống kê của component; summary các file của nó (purpose + key_symbols) theo fan-in của file (giảm dần); fact của nó dạng bảng gọn; 10 cạnh liên component có số lượng lớn nhất. Đầu ra JSON: purpose, responsibilities[], key_files[{path, role}] (≤ 10), interfaces[{name, kind, role}], depends_on[] (key component), notes. Code loại các mục key_files và depends_on không có trong đầu vào.
  2. **Map-reduce** khi đầu vào của một component vượt llm.budgets.summarizer_in: summary file được chia thành các nhóm vừa budget, mỗi nhóm cho một summary bộ phận (cùng schema), rồi các summary bộ phận được gộp lại; tối đa 3 cấp.
  3. **Summary screen**, chỉ khi một pack đang bật có page theo phạm vi screen: với mỗi fact ui.screen, đầu vào = các fact field, action, navigation và API call của nó cùng summary file của các handler; đầu ra purpose, user_tasks[], notes; 10 screen mỗi call (mảng JSON).
  4. **Summary repo.** Đầu vào: preset và pack, build unit, entry point, summary component (purpose, responsibilities), 2,000 token đầu của README (đã che) nếu có, guidance.notes. Đầu ra: purpose, domain, architecture_style, main_flows[] (≤ 8, mỗi cái nêu tên component), notes.
  5. **Summary service** (chỉ wiki gộp) = summary repo + các contract repo cung cấp và tiêu thụ, do code dựng.
- FR-GEN-15. Call summary vẫn không hợp lệ sau repair và salvage (FR-LLM-02) sẽ lưu summary do code dựng, đánh dấu degraded: true; run tiếp tục.

### 9.3 Planning (S6)

Planning làm bằng code trước. Code dựng khung các slot page và chọn ứng viên cho mỗi slot; LLM đặt tên, mô tả, xếp hạng, gộp slot và có thể đề xuất vài page chủ đề. Planner lỗi không bao giờ làm repo thất bại.

- FR-GEN-20. Bản ghi page (đầu ra S6, lưu theo run): page_key, number, title, section, parent, purpose, importance (high | medium | low), doc_type, scope_item?, components, files (≤ 25), symbols (≤ 40), facts (key), related (page key), generated (id các phần do code sinh).
- FR-GEN-21. Page budget: concise max(6, min(12, components)), comprehensive max(15, min(60, 2 × components)), cộng pack page, tổng ≤ wiki.max_pages. Budget là mức trần; page lõi của profile và page component tính vào budget, pack page và page mục lục section thì không.
- FR-GEN-22. Khung (code):
  1. Slot profile: mỗi document type của profile là required hoặc có fact sources; một slot nếu granularity là "một page tổng", ngược lại một slot cho mỗi scope item.
  2. Slot pack: mỗi page template của các pack đang bật (sau khi ghép, FR-PACK-02) có required: true hoặc thỏa required_if; cùng quy tắc granularity.
  3. Slot guidance: guidance.required_pages (doc type topic).
  4. Mỗi slot nhận key ổn định (FR-GEN-24), section và ứng viên. Các section theo thứ tự: Overview, Architecture, Components, mỗi nhóm page của pack một section (theo thứ tự tier), Flows, Topics, Operations (config, deployment, job), Reference (glossary). Ứng viên theo scope: repo → mọi file; component → file của nó; screen → file trong bằng chứng và handler của nó; contract-group và fact-kind → file trong bằng chứng của các fact.
- FR-GEN-23. Xếp hạng và khớp budget (code):
  - Độ quan trọng component s = 0.5·n(LOC) + 0.3·n(Σ fan-in) + 0.2·n(số fact), n = chuẩn hóa min-max trên các component của repo. Component trong guidance.emphasize xếp đầu; component trong guidance.ignore bị bỏ.
  - Số slot component = budget − số slot lõi của profile (tối thiểu 1). Các component có s cao nhất có page riêng; phần còn lại được nhóm theo build unit, rồi theo thư mục cha, thành page "Other components in <unit>" (comprehensive) hoặc chỉ xuất hiện trong bảng component của trang Architecture (concise).
  - Slot pack theo scope item được nhóm khi một doc type vượt giới hạn của nó (FR-GEN-29): theo key group_by của template (ví dụ tiền tố route, thư mục tính năng), không có thì theo thư mục chung dài nhất; nhóm có hơn 25 file ứng viên bị tách.
  - File trong slot được xếp hạng: file mang fact của slot trước, rồi theo Σ fan-in của các node, rồi theo LOC, rồi theo path. Symbol: node của fact trước, rồi theo fan-in. Mỗi slot giữ 40 file ứng viên và 60 symbol ứng viên đứng đầu.
- FR-GEN-24. id của page ổn định giữa các run: suy ra từ [<unit>--] + doc_type + key của scope item (hoặc key của component), nên key của page vẫn hợp lệ với người đọc (FR-READ-01). Page được nhóm hoặc gộp lấy key của thành viên xếp hạng đầu; key của các thành viên khác được giữ làm alias trỏ về nó.
- FR-GEN-25. Planner lượt A (cấu trúc), một call LLM. Đầu vào: summary repo; danh sách slot (key, section, doc type, tên scope item, cờ required, purpose của các component ứng viên, số fact); depth; wiki.language; guidance.notes và guidance.emphasize. Đầu ra JSON cho mỗi slot: title (≤ 80 ký tự, theo wiki.language), purpose (≤ 300 ký tự), importance, tùy chọn merge_into (một slot cùng section và doc type; không áp dụng cho slot required). Thêm topics[], các page xuyên suốt mới (ví dụ xử lý lỗi, xác thực, cache): {title, purpose, components[], keywords[]}, comprehensive ≤ 5, concise không có. Khi có hơn 60 slot, hoặc đầu vào vượt llm.budgets.planner_in, lượt A chạy một lần cho mỗi section, mỗi call lặp lại summary repo và danh sách section.
- FR-GEN-26. Planner lượt B (chọn lọc), chỉ cho page chủ đề và slot có hơn 25 file ứng viên, 8 page mỗi call. Ứng viên: ứng viên của slot; với chủ đề, file của các component của nó xếp hạng theo BM25 của keywords trên summary file (purpose + key_symbols), rồi fan-in, lấy 40 đầu. Đầu ra mỗi page: files (≤ 25) và related (page key). Với các slot còn lại code chọn: 25 file đầu, 40 symbol đầu trong các file đó, mọi fact trong phạm vi, và related = tối đa 5 page chung nhiều component hoặc fact liên kết nhất.
- FR-GEN-27. Hậu xử lý (code, luôn chạy): loại các tên không có trong danh sách đầu vào (AC-13); chèn lại các slot required bị thiếu; áp dụng các lần gộp; loại page không required mà không có file và không có fact; title thiếu hoặc trùng thành title của template theo wiki.language (tên component cho page component); đánh số theo thứ tự section, rồi importance, rồi title; vượt wiki.max_pages thì loại page không required có importance thấp nhất, page chủ đề trước.
- FR-GEN-28. Fallback: lượt A vẫn không hợp lệ sau repair và salvage → title từ template và tên component, purpose từ summary, importance theo hạng (một phần ba đầu high, giữa medium, còn lại low); lượt B không hợp lệ → code chọn. Các page bị ảnh hưởng mang issues: [planner_fallback], được liệt kê trong run report.
- FR-GEN-29. Depth thay đổi cấu trúc, không chỉ số page:

| | concise | comprehensive |
|---|---|---|
| Cây | danh sách page phẳng | section → page; mỗi section có page mục lục do code dựng (các page con kèm purpose), không dùng LLM |
| Page lõi của profile | Overview (gồm build/run và config), Architecture (gồm bảng component), Key Flows (khi có fact flow), Glossary | Overview, Architecture, Key Flows, Configuration and Deployment, Glossary |
| Component | component đứng đầu có page; còn lại chỉ nằm trong bảng của Architecture | một page cho mỗi component đáng kể; còn lại được nhóm |
| Pack page | một page cho mỗi doc type; scope item thành section H3 hoặc dòng bảng | một page cho mỗi scope item, tối đa 20 mỗi doc type, sau đó nhóm lại |
| Page chủ đề | không có | ≤ 5 (lượt A) |
| Mỗi page | ≤ 4 section H2, ≤ 2 diagram do LLM sinh, đầu ra writer ≤ 4,000 token | ≤ 6 section H2, ≤ 3 diagram do LLM sinh, đầu ra writer ≤ 8,000 token |

### 9.4 Lắp ráp context (S7, xác định)

- FR-GEN-30. Thứ tự cho đến llm.budgets.writer_in: page plan và outline; repo summary; fact của page (render thành bảng gọn với nhãn bằng chứng); summary của các component/file của nó kèm sources; thân symbol theo fan-in với nhãn [<repo>/<path>:<a>-<b>]; caller/callee một bước (signature); văn bản config/layout/SQL liên quan; gợi ý Write và glossary của pack.
- FR-GEN-31. Các nhãn tạo thành **tập citation được phép**; citation toàn file là hợp lệ và grounded khi file nằm trong tập.
- FR-GEN-32. Thân dài: 120 dòng đầu + 30 dòng cuối với một marker lược bỏ; nhãn ghi các khoảng thực.
- FR-GEN-33. Các phần do code sinh (§9.6) được chèn tại các marker <!-- gen:<id> --> với citation lấy từ bằng chứng của fact; writer được dặn không vẽ lại chúng.
- FR-GEN-34. Số token được đếm bằng tokenizer của model writer (token counter của LiteLLM). Budget B = llm.budgets.writer_in − tokens(system prompt + page plan + outline). Các khối được lấp theo thứ tự sau, mỗi khối tối đa đến mức trần của nó:

| # | Khối | Mức trần (phần của B) | Khi vượt mức trần |
|---|---|---|---|
| 1 | Summary repo | 5% | chỉ purpose và architecture_style |
| 2 | Fact của page, dòng bảng gọn kèm nhãn bằng chứng | 20% | fact được check của pack nêu tên trước, rồi theo key; phần còn lại thành "+N more (bảng sinh tự động)" |
| 3 | Summary component và file kèm sources | 20% | component của page, rồi file của page theo hạng |
| 4 | Thân symbol kèm nhãn | 40%, cộng toàn bộ phần chưa dùng của các khối khác | symbol của page theo hạng; thân dài bị cắt (FR-GEN-32) |
| 5 | Caller/callee một bước, chỉ signature | 5% | theo fan-in |
| 6 | Văn bản config, layout và SQL từ bằng chứng của fact của page | 5% | theo thứ tự fact |
| 7 | Gợi ý Write của pack, thuật ngữ glossary xuất hiện trong khối 1–6, các điểm sai được báo (FR-EVAL-03) | 5% | gợi ý theo thứ tự tier |

  Hòa thì xét path, rồi dòng bắt đầu, để cùng đầu vào cho cùng context (NFR-12).
- FR-GEN-35. wiki_page.source_hash = SHA-256 của các nhãn, key fact và hash file của context đã sắp xếp (§9.9).

### 9.5 Writing (S8)

- FR-GEN-40. Page prompt = các quy tắc page prompt của deepwiki-open [ref: api/services/wiki/prompts.py:25-210] đã điều chỉnh: context là các đoạn trích đã lắp ráp (không tuyên bố "full file access", không có quy tắc "≥ 5 files"); section mở đầu **Purpose and Scope**; theo outline; Sources: [repo/path:a-b]() sau mỗi đoạn/bảng/diagram dùng các nhãn được phép; tên symbol đặt trong backtick; quy tắc Mermaid (graph TD dọc, cú pháp sequence diagram); các đoạn trích được bọc trong thẻ <source> như dữ liệu (AR-4); ngôn ngữ wiki.language.
- FR-GEN-41. Loại bỏ các fence bao ngoài; retry các lỗi tạm thời (writer.retries, 2); lỗi dai dẳng → page failed kèm lỗi được hiển thị, run tiếp tục.
- FR-GEN-42. Bố cục prompt. System: các quy tắc của FR-GEN-40 và giới hạn theo depth của FR-GEN-29. User, theo thứ tự (phần dùng chung trước, FR-GEN-71): <shared> (gợi ý Write của pack và summary repo: khối 7 và 1 của FR-GEN-34 giống nhau cho mọi page của repo); <page> (title, purpose, doc type, importance); <outline> (các heading H2 bắt buộc theo thứ tự, từ template/profile và guidance.outline_overrides); <related_pages> ([title](page_key), các link nội bộ duy nhất được phép); <generated> (id và mô tả một dòng của từng phần do code sinh: đã có trong page, hãy dẫn tới, không vẽ lại); <context> (các khối còn lại của FR-GEN-34, mỗi đoạn trích trong <source label="…">). Đầu ra: chỉ page Markdown, hoặc một section khi ở section mode (FR-GEN-73).
- FR-GEN-43. Writer có thể đặt marker <!-- gen:<id> -->. Code chèn marker nào writer chưa đặt vào cuối section outline mà template gán cho nó (không có thì sau section đầu tiên) và xóa các marker không rõ.
- FR-GEN-44. Chặn lặp (FR-LLM-04): một đoạn ≥ 50 ký tự lặp ≥ 3 lần, hoặc đầu ra chạm max_output_tokens khi section chưa kết thúc, sẽ hủy call; call được retry một lần.

### 9.6 Phần do code sinh

Tất cả đều xác định (AC-14): dòng và node sắp theo key, citation lấy từ bằng chứng của fact.

- FR-GEN-50. Bảng catalog (endpoint, screen, job, topic, entity, config key …): mỗi fact thuộc các kind của page một dòng; cột lấy từ trường table của template (mặc định: key, thuộc tính chính, nhãn vị trí).
- FR-GEN-51. Component diagram (graph TD): node = component (vượt 30 thì nhóm theo build unit như FR-GEN-23), mỗi build unit một subgraph; cạnh = các cạnh calls/imports giữa các component có confidence ≥ inferred, gộp lại, nhãn là số lượng; lấy 60 cạnh có số lượng lớn nhất.
- FR-GEN-52. Service map: node = repo hoặc app unit; cạnh = fact liên kết contract, nhãn là kind và key (ví dụ HTTP GET /orders/{}, topic orders.created); contract chưa giải quyết được vẽ nét đứt tới node unresolved. Các cạnh đúng bằng các fact liên kết (AC-12).
- FR-GEN-53. Flow diagram (sequenceDiagram), một diagram cho mỗi fact flow được chọn cho page: participant = các node trên đường đi nhóm theo component (screen, handler, service, repository, entity); message = cạnh, nhãn là tên hàm được gọi; tối đa 12 message, đường dài hơn bị cắt kèm ghi chú số bước đã lược.
- FR-GEN-54. Data model (erDiagram): entity và field từ thuộc tính của data.entity, quan hệ từ thuộc tính của chúng; tối đa 40 entity mỗi diagram, vượt thì một diagram cho mỗi component.
- FR-GEN-55. Glossary: thuật ngữ ứng viên = glossary của workspace/repo, glossary seed của overlay và pack có mặt trong repo, kiểu enum và giá trị enum, và từ miền nghiệp vụ (token tên class tách theo chữ hoa xuất hiện trong ≥ 3 component), xếp theo thứ tự đó; tối đa 150 thuật ngữ (concise 50). Mỗi thuật ngữ được gửi cho writer kèm tối đa 2 đoạn trích cách dùng; định nghĩa không có citation hợp lệ bị validation xóa; nghĩa trong glossary của người dùng được chép nguyên văn.
- FR-GEN-56. Wireframe: FR-FACT-31.

### 9.7 Wiki workspace gộp

- FR-GEN-60. Với wiki.merge: true, sau khi mọi repo của run đã xong: danh sách page cố định theo profile (danh sách gộp của FR-PROF-03), không có lượt planner. Context mỗi page = summary service (FR-GEN-14) + fact liên kết và flow giữa các repo + các phần do code sinh (bảng Service Catalog, Service Map, flow diagram liên repo). Writing và validation như page của repo; citation trỏ tới bằng chứng của fact trong từng repo.

### 9.8 Context window nhỏ

Không bước nào cần cả một file, component, page hay repo trong một call. Mọi call LLM làm việc trên một đơn vị có giới hạn; khi đơn vị lớn hơn budget B của role (FR-LLM-03), bước đó tách nó theo một quy tắc cố định. Cùng một thuật toán chạy cho mọi kích thước context, chỉ có điểm tách thay đổi, và các quy tắc chất lượng của FR-GEN-78 không phụ thuộc kích thước context.

- FR-GEN-70. Không có trạng thái hội thoại. Mỗi call được dựng từ các bản ghi đã lưu (fact, summary, plan, bản nháp) và không mang lượt trước nào; kết quả chỉ truyền sang các bước sau dưới dạng bản ghi đã lưu, đã validate theo schema. Không bước nào chạy vòng lặp tool (kể cả L2, FR-GEN-77). Các call của một bước chạy song song tối đa parallel_requests (FR-JOB-12).
- FR-GEN-71. Phần dùng chung đặt trước. Mọi prompt được sắp từ phần dùng chung nhiều nhất đến ít nhất: quy tắc của role → gợi ý của pack → summary repo → summary component → đơn vị cần xử lý. Model server có prefix caching sẽ dùng lại phần chung giữa các call; đầu ra không đổi.
- FR-GEN-72. Quy tắc tách:

| Bước | Đơn vị | Khi đơn vị vượt B | Gộp |
|---|---|---|---|
| Summary file (S5) | file | tách tại ranh giới node cấp cao nhất (class, function) thành các chunk ≤ min(B, file_max_tokens), mỗi chunk kèm outline của file làm phần đầu; một node đơn lẻ vượt giới hạn được tách theo dòng với 20 dòng chồng lấn; tối đa 8 chunk mỗi file, phần còn lại chỉ đưa outline và summary được đánh dấu partial: true | một call reduce trên các summary chunk → summary file |
| Summary component, screen, repo | các summary con | các nhóm vừa B | các call reduce, lặp đến khi còn một kết quả; tối đa 4 cấp |
| Planner lượt A | danh sách slot | một call mỗi section; section vượt B → các chunk slot, lặp lại phần đầu của section | code nối lại, rồi FR-GEN-27 |
| Planner lượt B | page | số page mỗi call = floor(B / danh sách ứng viên lớn nhất), tối thiểu 1 | nối lại |
| Writing (S8) | page | section mode (FR-GEN-73) | ghép (FR-GEN-73) |
| Repair | page | luôn theo từng section lỗi (FR-VAL-07) | thay section đó |
| Judge (L1) | một claim + các khoảng được cite | mỗi khoảng được cắt còn các dòng quanh symbol của claim, kèm marker lược bỏ | – |
| Glossary | thuật ngữ | các batch thuật ngữ mỗi call | nối lại, sắp xếp |

- FR-GEN-73. Section mode. Một page được viết trong một call (page mode) khi context của nó vừa B với khối 1–3 của FR-GEN-34 đầy đủ và ít nhất 10 thân symbol đứng đầu (hoặc tất cả, nếu ít hơn). Ngược lại:
  1. Code gán mỗi mục context (fact, summary, thân symbol, văn bản config) cho đúng một section của outline: trước hết theo uses của section trong outline của template hoặc profile (kind của fact; role của symbol entry, api, data, config, ui, job); các mục còn lại vào section có điểm BM25 cao nhất giữa văn bản của mục (tên + purpose của summary) và title + purpose của section; hòa thì vào section đứng trước. Mỗi section giữ các mục theo hạng (FR-GEN-23) đến hết B.
  2. Một call writer cho mỗi section H2 trừ Purpose and Scope. Đầu vào: phần đầu chung (quy tắc, title và purpose của page, toàn bộ outline với purpose một dòng cho mỗi section, purpose của summary repo, thuật ngữ glossary) + các mục của section. Đầu ra: chỉ section đó (heading H2 và nội dung), tối đa min(out(writer), 2,000) token. Mỗi call có tập citation được phép riêng.
  3. Purpose and Scope được viết sau cùng, từ phần đầu chung, đoạn đầu tiên của mọi section và danh sách các phần do code sinh.
  4. Code ghép các section theo thứ tự outline, chèn các phần do code sinh (FR-GEN-43), xóa Mermaid diagram trùng với một diagram trước đó sau khi chuẩn hóa khoảng trắng, và validate cả page (§10).
  Các call section của một page chạy song song. Mỗi section thấy toàn bộ outline kèm purpose, nên các section không lặp lại nhau.
- FR-GEN-74. Giới hạn kích thước đầu ra: summary file ≤ 400 token (purpose ≤ 2 câu, ≤ 8 key_symbols), summary component ≤ 1,500, verdict của judge ≤ 200; schema ép các giới hạn số lượng.
- FR-GEN-75. Cắt bớt đoạn trích trước khi đếm token: khối license header, các dòng trống liên tiếp, và khối import/include/using (thay bằng một dòng imports: a, b, c … khi ≤ 20 tên) bị bỏ. Nhãn giữ khoảng dòng thực; citation tới một khoảng có chứa dòng bị bỏ vẫn hợp lệ.
- FR-GEN-76. Giá trị fact trong prompt được đưa như dữ liệu kèm nhãn bằng chứng; writer được dặn nêu đúng như được cho, không bao giờ tính lại hay đổi tên.
- FR-GEN-77. Mỗi probe L2 dùng một call: code chạy search_wiki cho câu hỏi probe (top 5 section, cắt còn B) và LLM trả lời chỉ từ các section đó (§14.1).
- FR-GEN-78. Các quy tắc chất lượng đúng với mọi kích thước context:
  1. Độ đầy đủ thuộc về code: catalog, diagram, service map và flow lấy từ fact (§9.6), nên một mục LLM chưa từng thấy vẫn được liệt kê; coverage L0 (check của pack) được đo theo cùng cách.
  2. Grounding theo từng call: citation ngoài tập được phép của call bị xóa (FR-VAL-02), nên một phần đã tách không bao giờ cite thứ nó không thấy.
  3. Summary giữ sources ở mọi cấp (≤ 20 khoảng), nên page viết từ summary vẫn cite được code.
  4. Claim cấu trúc được code kiểm tra với fact và graph (FR-EVAL-10); cùng các gate (§14.3) áp dụng cho mọi kích thước context.
  5. Run report ghi context_window của từng role, tỷ lệ page viết theo section mode, các file bị chia chunk và độ sâu reduce lớn nhất, đặt cạnh điểm evaluation, để có thể truy một lần giảm chất lượng về việc tách.

### 9.9 Dữ liệu giữ lại cho cập nhật tăng dần (sau này)

file sha256 từ Source module, hash thân node, cache key của summary, wiki_page.source_hash (hash của các nhãn context, key fact và hash file của page). Một spec sau sẽ chỉ sinh lại các page có source_hash thay đổi.

### 9.10 Validation, publishing, evaluation: §10, §11, §14.

---

## 10. Validation (FR-VAL)

- FR-VAL-01. Parse mọi dạng citation (port của post_process_wiki_content [ref: api/services/wiki/content.py:100], gồm tên file trần và [Sources: …]()).
- FR-VAL-02. Hợp lệ = file tồn tại trong snapshot và khoảng nằm trong số dòng của nó; grounded = giao với tập được phép. Citation không hợp lệ bị loại bỏ (AR-1); số lượng được lưu.
- FR-VAL-03. Link nội bộ phải resolve tới các page đã lên kế hoạch; các link khác trở thành văn bản thường.
- FR-VAL-04. Mermaid được validate bằng mermaid parser (Node, khi có) hoặc các check nhẹ; diagram lỗi đi vào repair; vẫn lỗi → được thay bằng một code block kèm ghi chú.
- FR-VAL-05. Các section bắt buộc của outline (profile + pack) phải có mặt (khớp heading, không phân biệt hoa thường, cho phép tiêu đề đã dịch qua alias của outline).
- FR-VAL-06. Tham chiếu fact trong page (marker [F:<fact-key>] mà writer có thể dùng) phải tồn tại.
- FR-VAL-07. 0 citation hợp lệ, Mermaid lỗi, thiếu section bắt buộc hoặc độ dài < validate.min_chars (800) → một vòng repair. Repair làm theo từng section: mỗi section lỗi một call với bản nháp của section, danh sách vấn đề và các nhãn được phép của nó (không gửi toàn bộ context); section bắt buộc bị thiếu được viết theo section mode (FR-GEN-73). Vẫn 0 citation → failed (AR-2); các vấn đề khác → được publish kèm issues.

---

## 11. Publishing (FR-PUB)

- FR-PUB-01. Page nằm trong PostgreSQL wiki_page (run_id, page_key) với Markdown và front matter (key, number, title, repo, snapshot, graph_version, preset, packs, profile, generated_at, model, status, issues, citations{total, valid, grounded}); dữ liệu đánh giá được join từ eval_result tại thời điểm đọc (FR-EVAL-04).
- FR-PUB-02. Link citation: link viewer codewiki://<repo>/<path>#L<a>-L<b> (code view của mock UI), hoặc link ngoài từ web_url_template của snapshot (ghim theo commit).
- FR-PUB-03. OpenSearch: các section của page (≤ 800 token, anchor theo đường dẫn heading) và summary vào cw_chunks (BM25 + kNN); fact vào cw_facts (keyword/text); node graph vào cw_symbols. Document mang run_id, snapshot_id.
- FR-PUB-04. Con trỏ publication theo repo publication(workspace, scope_key, run_id) được upsert trong một transaction khi page và index document của repo được ghi xong; người đọc resolve qua nó. Các run trước được giữ retention.keep_runs (3) để rollback.
- FR-PUB-05. Độc lập theo repo: một repo lỗi giữ publication hiện tại của nó (đánh dấu stale); wiki gộp được dựng sau khi các repo của run hoàn tất, từ các publication hiện tại.
- FR-PUB-06. Export: Markdown zip, JSON, HTML một file (viewer + các khoảng code được trích dẫn ±10 dòng, đã redact) tới s3://…/exports/, gắn thẻ classification.

---

## 12. Job queue, thực thi và giới hạn run (FR-JOB)

- FR-JOB-01. Queue = bảng PostgreSQL job; claim bằng UPDATE … WHERE id = (SELECT … FOR UPDATE SKIP LOCKED LIMIT 1) sắp theo priority, fair_rank, created_at (fair_rank = số job đang chạy của cùng run) để các run chia sẻ worker.
- FR-JOB-02. Các loại job: run.admit (cpu) → theo từng repo repo.import (cpu) → repo.detect (cpu) → repo.facts (cpu) → run.link (cpu, khi mọi repo của run đã có fact) → repo.summarize × các batch 50 file (llm) → repo.rollup (llm, summary component/screen/repo, FR-GEN-14) → repo.brief (llm, System Brief, FA §3) → repo.functional (llm, chỉ khi bật profile functional, FA §4) → repo.plan cho từng profile đang bật (llm, lượt A và B, FR-GEN-25..26) → page.write × các page (llm, gồm S7–S9b: L1 cho các page được lấy mẫu trước khi publish) → repo.publish (cpu) → repo.evaluate (cpu cho coverage L0; llm cho L2, sau khi publish) → workspace.plan/page/publish gộp nếu bật → run.finalize.
- FR-JOB-03. Bộ đếm fan-in được giảm trong cùng transaction hoàn tất một job con; transaction đưa bộ đếm về 0 sẽ enqueue job kế tiếp; unique index trên (run_id, repo_id, kind, payload->>'key') ngăn enqueue trùng.
- FR-JOB-04. Lease kèm heartbeat (30 s) và reaper (60 s); job idempotent (đầu ra khóa theo hash hoặc upsert (run_id, key)).
- FR-JOB-05. Retry cho lỗi tạm thời (timeout, 429, 5xx, connection) với exponential backoff + jitter (30 s → 15 min), max_attempts 4; lỗi vĩnh viễn fail ngay; một page lỗi vẫn giảm bộ đếm của nó; một job cấp repo lỗi đánh dấu repo là failed.
- FR-JOB-06. Cancel: run CANCELLING, các job đang xếp hàng bị hủy, các job đang chạy dừng giữa các lần gọi LLM; pointer không bị đụng tới.
- FR-JOB-07. Một run active cho mỗi workspace (partial unique index); request thứ hai trả 409 kèm id của run đang active.
- FR-JOB-10. Giới hạn admission (admin có thể ghi đè trong limits.max_override): repo mỗi run 30, file mỗi repo 10K, LOC mỗi repo 500K, LOC mỗi run 2M, token ước lượng mỗi run (60M vào / 10M ra). Ước lượng từ số token của file, tỷ lệ cache hit, page budget, settings đánh giá; lưu trong run.estimate.
- FR-JOB-11. Budget lúc chạy: ngừng enqueue các job LLM ở mức 120% ước lượng hoặc limits.max_tokens_per_run; các page còn lại failed: budget, run COMPLETED_WITH_ERRORS. Thời gian wall clock của run ≤ 24 h. Timeout của job: import 30 phút, detect 10, facts 60, summarize batch 20, rollup 30, brief 30, functional 30, plan 15, page 10, publish 30, evaluate 60. Timeout truy vấn tree-sitter mỗi file 10 s trong một process pool con, giới hạn RSS 1 GB.
- FR-JOB-12. Số request LLM song song theo từng model: limits.llm.<model>.parallel_requests (mặc định 16) là setting năng lực xử lý duy nhất của module; việc serve model nằm ngoài spec này. Slot là advisory lock của PostgreSQL dùng chung cho mọi worker. Worker gửi call bất đồng bộ, và các call trong một job (các file của một batch summary, các section của một page, các phiếu của judge, các batch của planner) chạy song song trong số slot còn trống. RPM/TPM do LiteLLM thực thi; 429 là lỗi tạm thời. Các slot reserved_interactive (mặc định 1) được giữ trống cho query embeddings của read API và việc dùng tương tác sau này.
- FR-JOB-13. Tối đa limits.max_active_runs (2) run ở trạng thái RUNNING; các run khác chờ theo FIFO.
- FR-JOB-14. Metric tại /metrics: độ sâu queue theo kind, latency, retry, thời gian chờ slot, token theo model/role/run.
- Trạng thái run: PENDING → RUNNING → (CANCELLING →) COMPLETED | COMPLETED_WITH_ERRORS | FAILED | CANCELLED. Stage của repo: QUEUED → IMPORTING → DETECTING → EXTRACTING → LINKING → SUMMARIZING → PLANNING → WRITING → PUBLISHING → EVALUATING → PUBLISHED | FAILED | CANCELLED. Tiến độ được đẩy qua LISTEN/NOTIFY tới SSE.

---

## 13. Sử dụng LLM (FR-LLM)

- FR-LLM-01. Mặc định: Gemma 4 12B, 64K, tool calling, cục bộ sau LiteLLM; các role summarizer, planner, writer, repair, judge ánh xạ tới tên model LiteLLM (có thể ghi đè theo workspace).
- FR-LLM-02. Structured output qua response_format: json_schema khi mục model có structured_output: true; validate schema; một call repair; salvage parsing; sau đó là lỗi vĩnh viễn.
- FR-LLM-03. Budget lấy từ context_window của model của từng role: out(r) = min(max_output_tokens.<r>, floor(0.25 × context_window)), B(r) = min(llm.budgets.<r>_in, floor(0.9 × context_window) − out(r)); trước mỗi call prompt_tokens + out(r) ≤ 0.9 × context_window. Đơn vị lớn hơn B được tách (§9.8). Model có context_window < 16,384 bị từ chối cho mọi role khi admission (422 context_too_small).
- FR-LLM-04. Các rào chắn cho model nhỏ: outline do plan/profile cung cấp, giới hạn mỗi page theo depth (FR-GEN-29), temperature ≤ 0.3, phát hiện vòng lặp lặp lại sẽ hủy và retry.
- FR-LLM-05. Classification gate: các mục model được gắn thẻ locality: local|public; workspace confidential/restricted (mặc định confidential) chỉ dùng model local (AR-8); workspace internal MAY dùng model public theo từng role khi llm.allow_public là true.
- FR-LLM-06. Judge không phụ thuộc model: bất kỳ model nào trong catalogue được gate cho phép; độ tin cậy đến từ chiến lược judge ở §14.2, không đến từ một model cụ thể.
- FR-LLM-07. Embeddings tuân theo gate; mặc định dùng embedding model cục bộ. Nội dung prompt/response không được log (llm.log_bodies: false).
- FR-LLM-08. Yêu cầu model theo role. Mọi role chạy được từ context 16K trở lên (§9.8); cột "context cho budget đầy đủ" là mức không cần tách với một đơn vị điển hình (= (budget đầu vào + giới hạn đầu ra) / 0.9, FR-LLM-03):

| Role | Số call (repo comprehensive, ~1,000 file, ~20 component) | Context cho budget đầy đủ | Đầu ra | Cần |
|---|---|---|---|---|
| summarizer (file, roll-up) | ~1,000 + ~30 | 12K | JSON, ≤ 400 (roll-up ≤ 1,500) | JSON schema |
| planner | 1–6 | 54K | JSON, ≤ 8,000 | JSON schema |
| writer, repair | 40–60 page (nhiều call hơn khi ở section mode), repair theo từng section lỗi | 36K | Markdown, ≤ 8,000 (concise ≤ 4,000) | Mermaid, wiki.language |
| judge (L1), trả lời probe (L2) | ~46 mỗi page được judge; ≤ 50 probe mỗi repo, mỗi probe một call | 20K | JSON, ≤ 200 | temperature 0 |
| embedding | section của page, summary, query của read API | – | vector 1,024 chiều | đa ngôn ngữ khi wiki.language ≠ en |

- FR-LLM-09. Bộ model. Tối thiểu: một chat model đáp ứng mọi role (context ≥ 16K, 64K cho budget đầy đủ; đầu ra theo JSON schema) và một embedding model; Gemma 4 12B 64K mặc định cộng một embedding model cục bộ là đủ. Với một chat model, judge chính là writer: report hiển thị self_judged và gate L1 chỉ có hiệu lực sau calibration (FR-EVAL-15). Khuyến nghị: thêm một chat model thứ hai thuộc họ model khác, được gate cho phép, vào eval.judge_models để có đồng thuận chéo model (FR-EVAL-13). Tùy chọn: một model lớn hơn được gate cho phép, chỉ dùng cho planner (1–6 call mỗi repo). Thêm model không tăng năng lực xử lý; parallel_requests mới tăng (FR-JOB-12).
- FR-LLM-10. Thời gian chạy phụ thuộc parallel_requests và model server, thứ nằm ngoài spec này. Run report và metrics cho biết token, số call, thời gian chờ slot và wall time theo từng bước (FR-JOB-14) để điều chỉnh setting. Workspace kích thước tối đa (~66M vào / ~12M ra) vượt max_tokens_per_run mặc định (60M / 10M) và cần admin override (max_override.max_tokens_per_run). Chạy lại trên snapshot không đổi sẽ bỏ qua summary file (cache, FR-GEN-12).

---

## 14. Đánh giá (FR-EVAL)

### 14.1 Các tầng

| Tầng | Nội dung | Cách thực hiện | Khi nào |
|---|---|---|---|
| L0 Structural | tính hợp lệ và grounding của citation; coverage của fact (các checks của pack: ví dụ mọi HTTP endpoint, screen, scheduled job, ISR, RTOS task được nhắc tới trong ít nhất một page); các section bắt buộc có mặt; page mồ côi; số lượng contract unresolved | code | mỗi run, mỗi repo |
| L1 Claim verification | tách mỗi page thành các claim nguyên tử (LLM, JSON); phân loại mỗi claim theo các khoảng được cite là supported, contradicted, unverifiable (judge LLM chỉ với code được cite); các claim cấu trúc ("A gọi B", "X expose POST /y", "screen S có field F") được code kiểm tra với fact/graph trước | judge + code | eval.l1: all | sample | off (mặc định sample, 30% số page, tất cả page có importance high) |
| L2 QA probes | câu hỏi probe được sinh **từ fact** bằng template trong pack (ví dụ "Service nào tiêu thụ topic T?", "Screen S gọi API nào khi lưu?", "ISR nào xử lý UART1?") với đáp án đã biết từ fact; code lấy 5 section wiki đứng đầu bằng search_wiki và LLM trả lời trong một call chỉ từ các section đó (không có code, không vòng lặp tool, FR-GEN-77); chấm điểm bằng so khớp exact/fuzzy với fact | template + LLM | eval.l2: on | off (mặc định on, ≤ 50 probe mỗi repo) |
| L3 Human review | với mỗi repo pilot, một danh sách "golden facts" (20+ fact kèm file chứng minh) nhập trong settings; reviewer chấm các page được lấy mẫu theo rubric (correct / partly / wrong / missing-important); người đọc đánh dấu các đoạn là không chính xác trong viewer | con người | liên tục |

### 14.2 Chiến lược judge (không phụ thuộc model)

Judge có thể là cùng model với writer (ví dụ chỉ một model cục bộ được phép cho code confidential). Các quy tắc sau giúp phán quyết của nó đủ tin cậy mà không cần nêu tên một model:

- FR-EVAL-10. **Code trước LLM**: mọi claim có thể kiểm tra với fact hoặc graph (calls, inheritance, endpoint, field, topic, task, ISR, config key) đều do code quyết định. Chỉ phần còn lại mới đi tới judge.
- FR-EVAL-11. **Blind verification**: judge chỉ thấy một claim và các khoảng code được cite của nó (đã redact), không bao giờ thấy page, prompt của writer hay context của writer; temperature 0; đầu ra JSON {verdict: supported|contradicted|unverifiable, quote}.
- FR-EVAL-12. **Quote grounding**: các verdict supported và contradicted MUST kèm một quote nguyên văn từ code được cite; code kiểm tra quote tồn tại trong khoảng được cite; một verdict có quote thiếu hoặc không tìm thấy sẽ trở thành unverifiable.
- FR-EVAL-13. **Consensus**: mỗi claim được judge sẽ được đánh giá eval.judge_votes lần (mặc định 3) với cách diễn đạt prompt và thứ tự bằng chứng khác nhau; đa số thắng; không có đa số → unverifiable. Khi catalogue có một model được phép thứ hai (danh sách eval.judge_models), các phiếu được trải đều trên các model (cross-model consensus).
- FR-EVAL-14. **Calibration**: một calibration set cho mỗi cấu hình judge (model + mode) được tự động dựng từ fact và golden fact: các claim đúng sinh từ fact, cộng các claim sai tạo bằng đột biến (hoán đổi tên method/class, đổi số, path, HTTP method, tên topic, đảo điều kiện). Judge được chạy trên nó; precision/recall cho contradicted và mức đồng thuận được lưu trong judge_calibration. Calibration chạy lại khi model, phiên bản prompt hoặc bộ rule thay đổi, và hàng tuần trên một mẫu.
- FR-EVAL-15. **Gating chỉ dùng judge đã calibrate**: các gate L1 (FR-EVAL-02) chỉ áp dụng khi precision calibration của cấu hình judge cho contradicted ≥ eval.judge_min_precision (mặc định 0.85); nếu không, điểm L1 được báo là uncalibrated, không có badge hay việc sinh lại nào được kích hoạt từ chúng, và báo cáo gắn cờ self_judged khi judge = writer.
- FR-EVAL-16. **L2 không cần judge**: câu trả lời probe được code so sánh với giá trị fact (exact match đã chuẩn hóa, sau đó fuzzy match theo token ≥ 0.85); LLM chỉ trả lời, không bao giờ chấm điểm.

### 14.3 Điểm số và gate

- FR-EVAL-01. Điểm page: faithfulness = supported / (supported + contradicted + unverifiable) (L1), số contradicted, tính hợp lệ/grounding của citation (L0). Điểm repo: coverage L0 theo từng check, faithfulness trung bình, độ chính xác probe L2, recall golden-fact L3 và điểm rubric.
- FR-EVAL-02. Gate (settings): một page có contradicted ≥ 1 hoặc faithfulness < eval.page_min (0.8) nhận badge **low confidence** và được liệt kê trong báo cáo run; với eval.repair_on_fail: true nó được sinh lại một lần với các claim contradicted làm phản hồi trước khi publish. Một repo dưới eval.repo_min_coverage (0.9) được publish kèm cảnh báo.
- FR-EVAL-03. Các cờ của người đọc (POST /feedback) tạo ra review item gắn với page key + anchor; các cờ là đầu vào cho writer của run kế tiếp (dưới dạng "reported inaccuracies, verify carefully") và cho các metric L3.
- FR-EVAL-04. Kết quả đánh giá được lưu theo run (eval_result) và join tại thời điểm đọc (page không bị ghi lại sau khi publish; badge và điểm trong UI và read API đến từ eval_result), xuất hiện trong báo cáo run (S3 JSON + API), và được theo dõi xu hướng qua các run.
- FR-EVAL-05. Mục tiêu để chấp nhận pilot: citation validity 100%; grounded ≥ 90%; coverage L0 ≥ 90% cho mỗi check của pack; faithfulness trung bình ≥ 0.85 với contradicted ≤ 2% số claim; độ chính xác L2 ≥ 75%; recall golden-fact ≥ 70%.

---

## 15. Read contract agent đọc được (FR-READ)

- FR-READ-01. Key ổn định: page "<repo>/<page-id>" (_workspace/…), anchor = đường dẫn heading đã slugify, symbol "<repo>:<qualified_name>", fact "<repo>:<kind>:<key>", khoảng code "<repo>/<path>:<a>-<b>@<snapshot>".
- FR-READ-02. Mặc định đọc publication hiện tại; run_id/snapshot ghim việc đọc; response nêu run_id, snapshot_id, graph_version.
- FR-READ-03. Các định dạng citation [W:<page-key>#<anchor>], [C:<repo>/<path>:<a>-<b>], [F:<fact-key>]; resolve validate chúng.
- FR-READ-04. Có giới hạn và đã redact: code ≤ read.max_code_lines (150) mỗi call; kết quả ≤ read.max_results (30); các call trả về code được audit.
- FR-READ-05. index.md cho mỗi workspace (page tree kèm key và purpose); page cũng có dạng Markdown thô.
- FR-READ-06. Response mang content_trust: "data".

| Thao tác | Đầu vào | Đầu ra |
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
| read_code | repo, path, start, end, snapshot? | {lines[], snapshot_id} (đã redact, từ cw_code) |
| search_code | query, repo?, glob? | [{repo, path, line, text}] |
| resolve | citations[] | [{citation, valid, target, reason?}] |

Một MCP server mỏng trên các thao tác này được kỳ vọng ở giai đoạn agent mà không cần thay đổi module này.

---

## 16. Settings và giao diện

### 16.1 Mô hình settings (FR-SET)

- FR-SET-01. Settings được lưu trong module (PostgreSQL), được chỉnh sửa qua settings API bằng UI của web app, và có versioning (mỗi thay đổi tạo một version kèm tác giả và timestamp; một run ghi lại version mà nó đã dùng).
- FR-SET-02. Các cấp: **deployment** (stores, danh mục LLM, limits, retention; file/env, không qua UI), **workspace** (UI), **repo** (UI), **thư viện pack/profile** (UI, admin).

| Cấp | Settings |
|---|---|
| Workspace | name, classification, admin_groups, repos (repo id của Source module), ngôn ngữ wiki (một), profile (wiki) và depth, merge, auto_run, model theo role (trong phạm vi gate), tùy chọn evaluation (l1, l2, gates), pack version pin, overlay pack, limit overrides (admin) |
| Repo | include/exclude glob, app unit (path prefix, preset được đề xuất → xác nhận, extra pack; FR-PACK-15), embedded variant (defines hoặc đường dẫn config), guidance: ghi chú nghiệp vụ, thuật ngữ glossary, page bắt buộc, page outline override, component cần nhấn mạnh/bỏ qua, golden fact (L3) |
| Thư viện (global admin) | pack và overlay (upload, validate, enable, version), profile |

- FR-SET-04. **Redaction glossary**: các mục {kind: term|regex|config_key|file_glob, value, label, case_sensitive, enabled} ở phạm vi global và workspace; regex được validate (compile, độ dài tối đa 500, engine thời gian tuyến tính re2 hoặc timeout) trước khi lưu; có versioning như các settings khác (NFR-01).
- FR-SET-03. Văn bản guidance được đưa cho planner và writer làm context được đánh dấu "from maintainers", không bao giờ là chỉ thị ghi đè các quy tắc AR (AR-4).

### 16.2 Thuộc tính settings và mock màn hình (bàn giao cho đội web app)

Đội web app xây dựng các màn hình settings, run và library (D-22). Module này cung cấp settings API (§16.3), danh sách thuộc tính bên dưới (cũng được phục vụ dưới dạng JSON Schema tại GET /api/settings/schema để form có thể được sinh và validate), và mock bên dưới chỉ để tham khảo layout.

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

**Thuộc tính workspace** (chỉnh sửa: workspace admin trừ khi ghi chú khác)

| Property | Type | Default | Validation / ghi chú |
|---|---|---|---|
| name | string | – | duy nhất, [a-z0-9-]{3,64}; bất biến sau khi tạo |
| classification | enum internal|confidential|restricted | confidential | hạ cấp cần global admin |
| admin_groups | string[] | [] | tên group từ IdP của web app |
| repos | {source_repo_id, name}[] | [] | source_repo_id phải tồn tại trong Source module; ≤ limits.max_repos_per_run |
| wiki.language | enum (lang codes, danh sách của deepwiki-open) | en | một ngôn ngữ cho mỗi workspace |
| wiki.profiles | string[] (profile id@version) | ["wiki@1"] | chỉ profile đã enable; functional@1 thêm wiki functional (FR-PROF-05) |
| brief.consensus_votes / brief.max_questions / brief.review | int / int / enum off|on | 3 / 20 / off | FA §7; brief.review: on làm run chờ sau S5b |
| functional.max_use_case_pages / functional.max_pages | int / int | 150 / 250 | FA §5 |
| wiki.depth | enum concise|comprehensive | comprehensive | |
| wiki.merge | bool | false | wiki hệ thống được merge (FR-PROF-03) |
| wiki.max_pages | int | 120 | 10–300 |
| auto_run | bool | false | chạy khi có graph.ready |
| llm.models.{summarizer,planner,writer,repair,judge} | string (tên trong catalogue) | mặc định của deployment | phải qua classification gate (FR-LLM-05); UI hiện cảnh báo self_judged khi judge = writer |
| llm.allow_public | bool | false | chỉ cho internal; global admin |
| eval.l1 | enum all|sample|off | sample | |
| eval.l1_ratio | float | 0.3 | 0.05–1.0 |
| eval.l2 | bool | true | |
| eval.page_min | float | 0.8 | 0–1 |
| eval.repo_min_coverage | float | 0.9 | 0–1 |
| eval.repair_on_fail | bool | false | |
| eval.judge_votes | int | 3 | 1–7, số lẻ |
| eval.judge_models | string[] | [] (= model của role judge) | các model được gate cho phép; > 1 bật cross-model consensus |
| eval.judge_min_precision | float | 0.85 | ngưỡng calibration để gating (FR-EVAL-15) |
| packs.pins | {pack_id: version} | latest enabled | chỉ các version đã enable |
| packs.overlay | string (pack id@version) | none | chỉ tier overlay |
| limits.overrides | map (limit → value) | none | ≤ limits.max_override; global admin |

| redaction.glossary | {kind, value, label, case_sensitive, enabled}[] | [] | FR-SET-04; ≤ 2,000 mục |

**Thuộc tính repo** (chỉnh sửa: workspace admin)

| Property | Type | Default | Validation / ghi chú |
|---|---|---|---|
| include / exclude | glob[] | [] | glob hợp lệ |
| units | {unit, path_prefix, preset, extra_packs[], confirmed}[] | đề xuất từ detection, confirmed=false | unit [a-z0-9-]{1,32}, duy nhất; prefix không được chồng lấn; preset/pack đã enable (FR-PACK-15) |
| variant.defines | string[] | [] | chỉ embedded (FR-PACK-20) |
| variant.config_path | string | none | đường dẫn trong snapshot (compile_commands.json, defconfig) |
| guidance.notes | markdown | rỗng | ≤ 8,000 ký tự; được xử lý như data (FR-SET-03) |
| guidance.glossary | {term, meaning}[] | [] | ≤ 500 mục |
| guidance.required_pages | {title, purpose}[] | [] | ≤ 20 |
| guidance.outline_overrides | {doc_type, sections[]}[] | [] | doc type của pack/profile đang active |
| guidance.emphasize / guidance.ignore | path hoặc component key[] | [] | |
| golden_facts | {statement, proof:[{path, start, end}]}[] | [] | proof range được validate với snapshot mới nhất |

**Dữ liệu chỉ đọc mà các màn hình hiển thị** (từ API): điểm detection và đề xuất, báo cáo unknown-stack, estimate, trạng thái/tiến độ run (SSE), run report kèm evaluation summary, lịch sử version của settings (diff, tác giả, thời gian), danh sách pack/profile kèm trạng thái validation.

**Thuộc tính thư viện** (chỉnh sửa: global admin): upload pack/profile (zip nội dung declarative), enabled theo từng version, validation report (FR-PACK-13); redaction.glossary global (cùng shape với thuộc tính workspace).


### 16.3 HTTP API

Xác thực: service-to-service token từ web app; web app truyền người dùng cuối (X-User, X-User-Groups, X-User-Roles) và đã cấp quyền truy cập workspace. Module kiểm tra service token và hai role: **workspace admin** = user thuộc một group được liệt kê trong workspace setting admin_groups, hoặc giữ global role; **global admin** = X-User-Roles chứa auth.global_admin_role (mặc định codewiki-admin), bắt buộc cho thư viện pack/profile và các thao tác toàn deployment. Mọi lời gọi đều ghi user vào audit (D-16).

| Method | Path | Mục đích |
|---|---|---|
| GET | /api/settings/schema | JSON Schema của các thuộc tính workspace, repo và library (§16.2) |
| GET/PUT | /api/workspaces/{ws}/settings | workspace settings (có versioning) |
| GET | /api/workspaces/{ws}/settings/versions | lịch sử kèm diff |
| GET/PUT | /api/workspaces/{ws}/repos/{repo}/settings | repo settings, guidance, golden fact |
| GET | /api/workspaces/{ws}/repos/{repo}/detection | điểm pack, preset được đề xuất, báo cáo unknown-stack |
| GET/POST | /api/library/packs | liệt kê, upload (chỉ declarative), validate, enable |
| GET/POST | /api/library/profiles | liệt kê, upload, enable |
| GET | /api/workspaces/{ws}/estimate | admission estimate |
| POST | /api/workspaces/{ws}/runs | bắt đầu run {repos?, overrides?} → 202 / 409 / 422 |
| GET | /api/runs/{id}, /api/runs/{id}/events | trạng thái, tiến độ SSE |
| POST | /api/runs/{id}/cancel | hủy |
| POST | /api/workspaces/{ws}/repos/{repo}/rollback | {run_id} |
| GET | /api/runs/{id}/report | run + evaluation report |
| POST | /api/workspaces/{ws}/feedback | reader flag {page_key, anchor, text} |
| POST | /events | các event graph.ready (có ký) |
| GET | các route read API cho §15 dưới /api/workspaces/{ws}/… (index.md, pages, search, summaries, facts, symbols, relations, flows, services, code, code/search, resolve) | read contract |
| GET | /metrics, /healthz | ops |

### 16.4 Python API (danh sách function)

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
| render_generated(page, facts) | → dict[marker, markdown] (bảng, Mermaid, wireframes) |
| assemble_context(page, budget) | → PageContext |
| write_page(page, ctx, llm) | → PageDraft |
| validate_page(draft, ctx) / repair_page(...) | → ValidationReport / PageDraft |
| publish_repo(run, repo) | → Publication |
| evaluate(run, repo, layers) | → EvalReport |
| estimate(workspace, repos) | → Estimate |
| submit_run / cancel_run / claim_job / execute_job / complete_job / fail_job / llm_slot | §12 |
| read_* | §15 |

Mọi function gọi LLM đều nhận một object Llm (chat, embed) để test dùng bản fake.

### 16.5 Cấu hình deployment (file/env)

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

Mặc định của workspace/repo (dùng khi settings để trống): wiki.language: en, depth: comprehensive, merge: false, max_pages: 120, components {max_files: 150, min_files: 3}, summaries {scope: non_test, file_max_tokens: 6000}, writer.retries: 2, validate {mermaid: true, min_chars: 800}, flows.max_depth: 6, eval {l1: sample, l1_ratio: 0.3, l2: on, page_min: 0.8, repo_min_coverage: 0.9, repair_on_fail: false, judge_votes: 3, judge_models: [], judge_min_precision: 0.85}.

Ánh xạ từ settings của deepwiki-open: providers/models → llm.catalogue + roles; embedder/retriever/splitter → embedding, OpenSearch, heading chunks; filter trong repo.json → FR-IN-03 + repo include/exclude; lang.json → wiki.language; comprehensive → depth; env var về concurrency/retry → limits, worker slots, writer.retries; auth code → service token.

---

## 17. Mock UI (UI)

Wiki viewer chỉ đọc, static file do module phục vụ, dùng read API (D-7).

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

- UI-01. Bên trái: cây đánh số (section merged ở đầu khi đã publish, sau đó đến các repo); marker cho failed/stale/low-confidence.
- UI-02. Ở giữa: Markdown, Mermaid, bảng, wireframe do code sinh, "Relevant source files" có thể thu gọn, "On this page".
- UI-03. Click citation → code view inline (read API code), link ngoài khi có.
- UI-04. Tên symbol → popover từ find_symbol; marker của fact → popover từ list_facts.
- UI-05. Header: workspace, repo, preset, snapshot, ngày, badge stale, search.
- UI-06. Footer của page: evaluation summary (faithfulness, contradicted/claims) và "Report inaccuracy" (FR-EVAL-03).
- UI-07. Hoạt động offline (asset được vendor), điều hướng được bằng bàn phím, light/dark.

---

## 18. Yêu cầu phi chức năng

### 18.1 Bảo mật, quyền riêng tư, tuân thủ

- NFR-01. Redaction chạy trong bộ nhớ trên mọi đoạn trích file trước khi nó đi vào prompt, page, summary, thuộc tính fact, index document, bản sao cw_code hoặc response của read API. Placeholder «redacted:<kind>» giữ nguyên số dòng; redaction mang tính xác định nên hash ổn định. Ba nguồn rule, tất cả đều dựa trên regex/data (không có dịch vụ NLP, D-24):
  1. **Credential trong source code** (rule set built-in, được duy trì dưới dạng data theo format của các rule gitleaks, cho phép port các rule mặc định của nó theo giấy phép MIT): private key (khối PEM/OpenSSH/PGP), cloud key (AWS access/secret key, Azure storage key và SAS token, GCP service-account JSON), token của platform có prefix đã biết (GitHub, GitLab, Slack, npm, PyPI, Docker Hub, JWT), OAuth client secret, API key và password trong phép gán và config (password|passwd|pwd|secret|token|api[_-]?key|client[_-]?secret|private[_-]?key|access[_-]?key|credential làm tên key trong code, .properties, .yml, .json, .xml, web.config/app.config <add key=… value=…>), connection string có Password=/Pwd=/User ID= + password, credential trong URL (scheme://user:pass@), LDAP bind password, mục auth trong .npmrc/.pypirc/.docker/config.json/.netrc/settings.xml, chuỗi entropy cao (Shannon entropy ≥ 4.0 trên ≥ 20 ký tự) được gán cho tên giống key. Các file bản chất là credential bị loại trừ hoàn toàn: *.pem, *.key, *.p12, *.pfx, *.jks, *.keystore, id_rsa*, *.kdbx, .env (nhưng .env.example được giữ, value bị redact).
  2. **PII** (built-in): e-mail, số điện thoại (VN/E.164), CMND/CCCD trong ngữ cảnh có nhãn, số thẻ hợp lệ theo Luhn, tài khoản ngân hàng/IBAN trong ngữ cảnh có nhãn, mã số thuế, ngày sinh trong ngữ cảnh có nhãn, địa chỉ IP public.
  3. **Redaction glossary** (quản lý trong settings, FR-SET-04): các mục riêng của công ty cần được che — term nguyên văn (tên khách hàng và đối tác, tên người, tên host nội bộ, tên mã dự án, địa chỉ), pattern regex, tên config key có value luôn bị che, file glob cần loại trừ. Cấp global (global admin) và theo workspace (workspace admin), có versioning.
- NFR-01a. Version của redaction rule set (version built-in + version glossary) là một phần của mọi cache key chứa text đã redact (summaries, cw_code, facts); thay đổi glossary đánh dấu các repo bị ảnh hưởng là redaction_outdated và run kế tiếp sẽ redact lại; UI settings cảnh báo rằng các page đã publish vẫn giữ kiểu che cũ cho đến run đó.
- NFR-01b. Số lượng redaction theo từng kind được báo cáo cho mỗi run (không bao giờ báo value). Một file có số phát hiện credential vượt redaction.max_findings_per_file (mặc định 50) sẽ bị loại trừ và được liệt kê để review.
- NFR-02. File dữ liệu: SQL chỉ giữ DDL; fixture CSV/TSV/JSON/XML > 4 KB chỉ giữ header/key cấp một (redaction.data_files: schema_only).
- NFR-03. Module không lưu raw source. Text đã redact nằm trong page, fact, summary, bản sao cw_code của các snapshot đã publish và các export (AR-9, FR-IN-01).
- NFR-04. TLS tới mọi store, Source/Graph adapter và LiteLLM; S3 SSE-KMS; object được gắn tag workspace và classification.
- NFR-05. Audit (bảng audit, 365 ngày): bắt đầu/hủy/rollback run, thay đổi settings (diff), upload pack/profile, export, purge, các lời gọi read trả về code, lời gọi LLM (model, locality, token; không có nội dung).
- NFR-06. Retention và purge: các run vượt keep_runs bị xóa cùng page, fact, index document và dữ liệu evaluation của chúng; purge xóa một workspace/repo khỏi PostgreSQL, OpenSearch và S3 và được audit.
- NFR-07. Egress chỉ tới LiteLLM và chỉ tới các model được gate cho phép (AR-8); gateway PHẢI tắt logging/retention phía provider cho các provider public (checklist deployment).
- NFR-08. Pack được upload chỉ là data (AR-10); các query tree-sitter chạy với timeout và giới hạn bộ nhớ; template được render bằng template engine sandbox (không thực thi code).
- NFR-09. Log: không có key, nội dung file thô, nội dung prompt hoặc PII.

### 18.2 Vận hành

- NFR-10. API và worker stateless; scale ngang theo từng worker class; migration chỉ tiến (forward-only) kèm rollback script đã được test.
- NFR-11. Run có thể resume (lease, job idempotent, cache).
- NFR-12. Tính xác định cho S1–S4, S7, các phần do code sinh, validation và L0.
- NFR-13. Observability: log JSON kèm run/job/workspace id, /metrics, run report kèm thời lượng từng stage, token theo model/role, cache hit rate, lỗi, điểm citation và evaluation, số lượng redaction.

### 18.3 Hiệu năng

| Hạng mục | Mục tiêu |
|---|---|
| S1–S4 cho 500K LOC | ≤ 15 phút trên một cpu worker (2 CPU) |
| Chạy lại, snapshot không đổi | 0 lời gọi summarizer |
| Queue claim + complete | ≤ 50 ms p95 với 10K job trong queue |
| Read API page / search | ≤ 300 ms / ≤ 800 ms p95 |

---

## 19. Mô hình dữ liệu (PostgreSQL schema codewiki, mang tính tham khảo)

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

OpenSearch: cw_chunks (các section của page, summaries; BM25 + knn_vector), cw_facts (facts; keyword/text), cw_symbols (graph node), cw_code (cửa sổ code đã redact 60 dòng với 10 dòng overlap, chỉ BM25; được ghi lúc publish cho các snapshot đã publish; bản sao source đã redact của module, FR-IN-01).

---

## 20. Kế hoạch triển khai và acceptance test

| Phase | Phạm vi | Điều kiện hoàn thành |
|---|---|---|
| P1a | Schema, queue, cpu worker, Source/Graph adapter + importer (+ derived feature), detection engine, pack loader (declarative + builtin), language pack wave-1, core fact, linking engine, settings API | AC-01, AC-02, AC-04, AC-50..AC-55 |
| P1b | llm worker, gate, slot, summaries, profile engine + Wiki profile, planner, assembly, writer, validation, phần do code sinh, publishing, bản sao cw_code, tập con read API mà mock UI dùng (list_pages, read_page, search_wiki, read_code, find_symbol), mock UI, L0 | AC-10..AC-19, AC-22, AC-23, AC-30 |
| P1c | Framework/platform pack wave-1 (FE, BE, desktop/legacy, embedded) kèm fixture; app unit; UI fact + wireframe; cross-repo link; flow | AC-03, AC-05, AC-06, AC-60..AC-68 |
| P1d | Signals (S3b), nhãn nghiệp vụ (S4b), System Brief (S5b), functional model (S5c), profile functional@1, API hàng đợi ngoại lệ (tài liệu đi kèm SPEC-CWIKI-001-FA) | AC-70..AC-83 |
| P2 | Phần còn lại của read contract (index, get_summary, list_facts, get_relations, get_flows, get_service_map, search_code, resolve), evaluation L1/L2, feedback, hỗ trợ L3 | AC-20, AC-21, AC-24..AC-26, AC-40..AC-44 |
| Sau này | Pack wave-2; profile SDLC (V-model, Agile, Agentic) làm spec riêng; agent; incremental update; codemap / code tour (D-29) | – |

| ID | Test |
|---|---|
| AC-01 | Một snapshot mà code không compile được vẫn sinh ra wiki (graph từ fixture Graph adapter) |
| AC-02 | Adapter conformance: một fixture graph dạng JSON tương thích graphify import đầy đủ node/edge; node thiếu end_line được gán range dẫn xuất; graph không có annotations/external node báo thiếu features, và fallback dẫn xuất cho phép fixture java-spring-boot cho ra cùng fact như với graph đầy đủ |
| AC-03 | Detection trên các fixture repo đề xuất đúng preset cho từng app class wave-1 (điểm ≥ 0.8 cho preset đúng, dưới ngưỡng cho các preset khác) |
| AC-04 | Fact giống hệt nhau qua hai run với cùng snapshot, graph và pack version |
| AC-05 | Fixture hai repo: Spring @GetMapping("/orders/{id}") và Angular HttpClient.get('{env.api}/orders/{id}') tạo ra link FE→BE exact; URL được dựng lúc runtime được liệt kê là unresolved |
| AC-06 | Kafka producer (Node) và @KafkaListener (Java) trên cùng topic tạo ra một contract link |
| AC-10a | Fixture redaction: AWS key, GitHub token, password trong connection string, token .npmrc, giá trị apiKey entropy cao, và tên khách hàng trong glossary đều bị che; file id_rsa và .pfx bị loại trừ; số lượng được báo cáo theo từng kind; thay đổi glossary đánh dấu repo là redaction_outdated |
| AC-10 | Một secret trong appsettings.json và một CCCD trong comment C# không bao giờ xuất hiện trong bất kỳ request LLM (fake LLM), page, fact, summary hoặc index document nào |
| AC-11 | Mọi page đã publish có ≥ 1 citation hợp lệ; citation bịa bị loại bỏ; citation ngoài phạm vi bị loại bỏ |
| AC-12 | Service map liệt kê mọi contract fact; edge của diagram bằng các link fact (không có edge thừa) |
| AC-13 | Output của planner nêu một file/fact không được cung cấp sẽ bị loại; các page bắt buộc theo profile bị thiếu trong plan sẽ được chèn vào; phản hồi của planner vẫn không hợp lệ sẽ cho ra plan fallback (FR-GEN-28) và repo vẫn được publish |
| AC-14 | Bảng và diagram do code sinh giống nhau từng byte qua hai run với cùng input |
| AC-15 | Kill một llm worker giữa chừng một page: job được queue lại khi lease hết hạn và hoàn tất đúng một lần; không summary nào bị tính lại |
| AC-16 | Một repo thất bại giữ publication hiện tại của nó được đánh dấu stale; các repo khác vẫn publish |
| AC-17 | Mock UI render cây, page, Mermaid, wireframe và code view khi offline |
| AC-18 | wiki.language: vi cho ra văn xuôi tiếng Việt với identifier không đổi |
| AC-19 | Cùng fixture: depth: concise cho cây page phẳng, một page cho mỗi doc type của pack và ≤ 12 page lõi và page component; depth: comprehensive cho các section kèm page mục lục do code dựng và một pack page cho mỗi scope item |
| AC-20 | index.md liệt kê mọi page đã publish kèm key, số thứ tự, title, purpose |
| AC-21 | Page key giữ ổn định qua một lần sinh lại với cùng các scope item |
| AC-22 | read_page với một run_id cũ hơn còn được giữ lại trả về nội dung của run đó |
| AC-23 | read_code giới hạn số dòng, redact, audit |
| AC-24 | resolve từ chối citation code/wiki/fact bịa và chấp nhận citation thật |
| AC-25 | get_flows cho một screen fixture trả về screen → handler → API → service → entity kèm evidence |
| AC-26 | Cùng fixture với context_window của mọi role đặt 16K và 64K: coverage L0 bằng nhau, citation hợp lệ 100% ở cả hai, faithfulness trung bình chênh ≤ 0.05; run 16K dùng section mode và chia chunk file, và report của nó hiển thị điều đó |
| AC-30 | Một test profile với hai document type (một cho mỗi repo, một cho mỗi screen) chạy được mà không cần đổi code pipeline |
| AC-40 | Báo cáo coverage L0 liệt kê mọi pack check kèm các mục covered/missing; việc bỏ một section endpoint làm giảm coverage tương ứng |
| AC-41 | L1 trên một page được gieo một claim sai đánh dấu nó là contradicted và đặt badge low-confidence |
| AC-42 | Các claim cấu trúc ("A calls B") được xác minh bằng graph lookup mà không cần gọi judge |
| AC-43 | Các probe L2 sinh từ fact được trả lời từ wiki; accuracy được báo cáo; khi một page bị gỡ, accuracy của các probe của nó giảm |
| AC-44 | Cùng model làm writer và judge → report hiện self_judged: true; một verdict của judge mà quote không nằm trong range được cite bị hạ xuống unverifiable; calibration với các claim bị biến đổi lưu precision/recall, và một judge chưa calibrate không kích hoạt badge |
| AC-50 | Hai worker không bao giờ claim cùng một job (1,000 job, 8 worker) |
| AC-51 | Repo vượt limit bị từ chối với 422; admin override trong phạm vi max_override cho phép nó được nhận |
| AC-52 | Run thứ hai trên cùng workspace trả về 409 |
| AC-53 | Vượt token quá 120% dừng việc enqueue LLM; run COMPLETED_WITH_ERRORS |
| AC-54 | Workspace confidential với model writer public bị từ chối lúc admission; không request nào tới được nó |
| AC-55 | Upload một pack tham chiếu extractor builtin: không có trong bản release bị từ chối; một pack declarative kèm fixture được validate và chạy |
| AC-60..AC-68 | Theo từng fixture pack wave-1: các fact kỳ vọng được trích xuất (companion §5 liệt kê các kỳ vọng fixture cho angular, react, node-*, java-spring-boot, go-http, csharp-winforms, csharp-netfx, cpp-mfc, c-embedded+rtos) |
| AC-70..AC-83 | System Brief và wiki functional: liệt kê trong tài liệu đi kèm SPEC-CWIKI-001-FA §7 |

---

## 21. Rủi ro

| Rủi ro | Giảm thiểu |
|---|---|
| Graph thiếu line range hoặc dùng kind không như dự kiến | Adapter conformance test, range dẫn xuất (FR-IN-11), bảng ánh xạ; Q-8 |
| Model local 12B viết page/JSON yếu | Outline của profile/plan, fact do code sinh, structured output, page nhỏ, validation + repair, evaluation gate, nâng cấp theo role cho workspace internal |
| Self-judging che giấu lỗi | Kiểm tra code-first, verdict mù có quote làm căn cứ, consensus vote, calibration với claim bị biến đổi, chỉ gating với judge đã calibrate (§14.2) |
| Đa dạng framework vượt quá các pack | Các language pack generic vẫn tạo ra wiki; báo cáo unknown-stack thúc đẩy pack mới; overlay theo từng công ty |
| Macro/variant của embedded | Variant settings, đánh dấu variant: unknown, page nêu rõ variant |
| URL/topic/route động | Phân giải config, danh sách unresolved, guidance của repo |
| Rule dạng pattern bỏ sót tên và các PII free-text khác | Redaction glossary cho term và tên của công ty (NFR-01.3); tối thiểu hóa data file; classification gate giữ code confidential ở local |

---

## 22. Bản đồ tái sử dụng (deepwiki-open → module)

| deepwiki-open | Cách dùng |
|---|---|
| api/services/wiki/prompts.py page prompt + quy tắc Mermaid | Điều chỉnh (FR-GEN-40) |
| api/services/wiki/prompts.py structure prompt | Được thay bằng profile + pack template + JSON planner |
| api/services/wiki/structure.py XML salvage | Pattern cho JSON salvage (FR-LLM-02) |
| api/services/wiki/content.py regex citation + host link builder | Port (FR-VAL-01, FR-PUB-02) |
| api/services/wiki/tasks.py state machine, retry, error placeholder | Pattern (§12, FR-GEN-41) |
| api/services/wiki/io.py exports | Pattern (FR-PUB-06) |
| api/config/repo.json, iterate_files | Port các filter (FR-IN-03) |
| api/services/codemap.py grounded snippets | Ý tưởng cho việc xác định vị trí evidence (FR-IN-11) |
| api/rag/*, api/services/research.py, UI Next.js | Không dùng |

Code của fork thử nghiệm (engine v2 và track functional, xây trên reuse map này) được ánh xạ từng file trong Phụ lục B.

---

## 23. Quyết định và các điểm còn mở

### 23.1 Quyết định

| ID | Quyết định | Bởi |
|---|---|---|
| D-1 | Hướng tiếp cận B: module mới, deepwiki-open làm tham chiếu | User |
| D-2 | Python, FastAPI, query tree-sitter cho các extractor declarative, mock UI tĩnh | Tác giả quyết định |
| D-4 | Workspace gồm nhiều repo; system map và flow do code sinh | Tác giả quyết định (user: microservices) |
| D-5 | Embedding chỉ cho section của wiki và summaries; code và fact được index không có vector | Tác giả quyết định |
| D-6 | Hoãn agent; chỉ có read contract | User |
| D-7 | Mock UI là viewer tĩnh chỉ đọc | Tác giả quyết định |
| D-8 | Wiki trước; profile SDLC (V-model, Agile, Agentic) sau, trên cùng engine | User (muốn SDLC), tác giả quyết định (thứ tự) |
| D-9 | Stack: Angular, React, Node.js, Java, Go, C++, C#, C (desktop, legacy, embedded) | User |
| D-10 | Store: PostgreSQL, OpenSearch, S3 hiện có | User |
| D-11 | Queue trong PostgreSQL; RPM/TPM trong LiteLLM | Tác giả quyết định (user: queue + limits) |
| D-12 | Model mặc định Gemma 4 12B 64K local; public qua LiteLLM được gate theo classification | User (model), tác giả quyết định (gate) |
| D-13 | Một ngôn ngữ wiki cho mỗi workspace | User |
| D-14 | Wiki theo từng repo; wiki merged qua setting | User |
| D-15 | Redaction PII/secret và các kiểm soát tuân thủ; module chỉ giữ bản sao đã redact của các snapshot đã publish (cw_code), không bao giờ giữ raw source | User (yêu cầu), tác giả quyết định (kiểm soát) |
| D-16 | Auth ủy quyền cho web app (service token + user header); module audit | Tác giả quyết định |
| D-17 | Source snapshot và code graph đến từ các module hiện có của web app; format graph tương thích graphify | User |
| D-18 | Settings phía server, chỉnh sửa trong UI của web app, có versioning; không có config trong repo | User |
| D-19 | Skill pack theo ngôn ngữ/framework/platform + preset theo app type; pack declarative có thể upload, code extractor chỉ qua release | User (pack, preset), tác giả quyết định (quy tắc upload) |
| D-20 | Trích xuất UI tĩnh cho web và desktop; không có e2e ở v1 | User (web + framework), tác giả quyết định (không e2e) |
| D-21 | Evaluation bốn lớp kèm gate | User (muốn evaluation), tác giả quyết định (các lớp) |
| D-22 | Các màn hình settings/run/library do đội web app xây; module này cung cấp settings API, JSON Schema của các thuộc tính (§16.2) và mock UI wiki chỉ đọc | User |
| D-23 | Credential trong source code được redact bằng rule set built-in dựa trên data cộng với redaction glossary được quản lý (global + workspace) | User |
| D-24 | Không có dịch vụ NLP PII (không dùng Presidio) | User |
| D-25 | Source module không redact; module này luôn redact | User |
| D-26 | Sub-framework được chọn trong settings theo từng app unit (preset + extra pack), do detection đề xuất | User (setting), tác giả quyết định (cơ chế) |
| D-27 | Chiến lược judge không phụ thuộc model: kiểm tra code-first, verdict mù có quote làm căn cứ, consensus, calibration, chỉ gating khi đã calibrate | User (giải pháp, không nêu model), tác giả quyết định (thiết kế) |
| D-28 | Các điểm mở Q-3, Q-8, Q-12 chạy theo mặc định trong §23.2 cho đến khi user ghi đè | User |
| D-29 | Codemap / code tour (dựng sẵn từ fact flow hoặc theo câu hỏi như deepwiki-open) không nằm trong v1; hoãn sang spec sau cùng giai đoạn agent | User |
| D-30 | wiki.depth thay đổi cả cấu trúc lẫn số page: concise phẳng, comprehensive chia section (FR-GEN-29) | User |
| D-31 | Planning làm bằng code trước (khung, xếp hạng, chọn lọc bằng code; LLM đặt tên, xếp hạng, gộp và đề xuất ≤ 5 chủ đề) với fallback bằng code; các khối context có mức trần cố định (FR-GEN-34) | Tác giả quyết định |
| D-32 | Tối thiểu một chat model (context ≥ 16K) + một embedding model; khuyến nghị chat model thứ hai cho đồng thuận của judge; năng lực xử lý chỉ do parallel_requests quyết định, việc serve model nằm ngoài phạm vi; admin có thể nâng giới hạn token tới 150M vào / 25M ra (FR-LLM-08..10, FR-JOB-12) | User (request song song, không lo hạ tầng), tác giả quyết định (phần còn lại) |
| D-33 | Context window nhỏ: call độc lập có giới hạn, quy tắc tách, section mode, độ đầy đủ và grounding do code đảm nhận (§9.8) | User (chất lượng phải giữ), tác giả quyết định (thiết kế) |
| D-34 | System Brief trước khi planning: code dựng từ fact, LLM đặt tên theo đồng thuận, code kiểm chứng, tự giải các câu hỏi còn mở; không bắt buộc có người và không ai chặn run (FA §3) | User (giảm tối đa việc của người), tác giả quyết định (thiết kế) |
| D-35 | Wiki functional là một profile riêng functional@1 cho PM, PO, BA và tester (UI → use case → behavior), giao ở P1d; behavior lấy từ functional model, LLM chỉ diễn đạt (FA §4–§5) | User |
| D-36 | Thuật toán của D-34 và D-35 được thử trước trên bản clone deepwiki-open cục bộ (GA Phụ lục A và FA Phụ lục A) trước khi module triển khai | User |

### 23.2 Các điểm còn mở

| ID | Câu hỏi | Mặc định đã chấp nhận (D-28) |
|---|---|---|
| Q-3 | Repo pilot cho mỗi app class để làm fixture và golden fact | Một repo cho mỗi preset wave-1, được nêu tên trước P1c |
| Q-8 | Wire contract của các module Source và Graph (protocol, schema JSON của graph, giá trị confidence của edge, các trường dòng) — **được user hoãn** | REST + JSON kiểu graphify theo §5; adapter cô lập thay đổi |
| Q-12 | Thời hạn retention theo yêu cầu tuân thủ | Mặc định §16.5 (3 run, audit 365 ngày) |

---

## 24. Để builder quyết định

- Bố cục nội bộ, tên class, chi tiết async, cách diễn đạt prompt trong phạm vi các quy tắc.
- Các query tree-sitter của pack built-in, cú pháp DSL graph-query (declarative, được tài liệu hóa trong companion), lựa chọn template engine (sandbox).
- Kỹ thuật render wireframe; cơ chế validate Mermaid.
- OpenSearch mapping/analyzer, hằng số RRF, tham số kNN.
- Deployment manifest, số lượng worker, quy trình KMS.
- Fixture repo cho mỗi pack kèm các fact kỳ vọng.

---

## Phụ lục A. Đặc tả deepwiki-open (tham chiếu, commit 327da97)

### A.1 Stack và layout

- Backend: Python, FastAPI (api/main.py, port PORT mặc định 8001), adalflow cho embeddings/RAG, FAISS retriever, các provider client trong api/clients/ (OpenAI, OpenRouter, Ollama, Google, Bedrock, Azure, DashScope, LiteLLM, Anthropic).
- Frontend: Next.js (src/), các page / (nhập repo, các project đã xử lý), /[owner]/[repo] (wiki viewer + Ask), /[owner]/[repo]/slides, /[owner]/[repo]/workshop; các Next API route proxy tới backend.

### A.2 Luồng sinh (task phía server)

1. POST /wiki/tasks với WikiTaskRequest (repo URL hoặc local path, type github/gitlab/bitbucket/local, token, provider, model, language, comprehensive, include/exclude filter) → registry khử trùng lặp theo repo key; kích thước pool DEEPWIKI_MAX_CONCURRENT_WIKI_TASKS (mặc định CPU/2) [ref: api/services/wiki/tasks.py].
2. **INDEXING** (chỉ khi chưa có index): clone (api/repository.py, GitHub/GitLab/Bitbucket kèm token), đọc file (read_all_documents, UTF-8 rồi GBK), bỏ qua file > 10 × 8,192 token, tách theo từ 350/100, embed (batch theo embedder), lưu databases/<repo>.pkl [ref: api/rag/pipeline.py].
3. **DETERMINING_STRUCTURE**: file tree + README → structure prompt (XML, concise 4–6 page / comprehensive 8–12 page kèm section) → parse_wiki_structure (ElementTree, regex salvage, entity decoding) [ref: api/services/wiki/structure.py].
4. **GENERATING**: mỗi page, page prompt kèm file link → research_chat (RAG top-k 20 theo độ tương đồng với prompt + system prompt) → bỏ fence → post_process_wiki_content (dựng lại <details>, phân giải citation [path:a-b]() thành host link kèm branch và line anchor) [ref: api/services/wiki/tasks.py:369, content.py]. Page concurrency DEEPWIKI_WIKI_PAGE_CONCURRENCY (1), retry DEEPWIKI_WIKI_PAGE_RETRIES (2), error placeholder khi thất bại.
5. **Save**: wikicache/deepwiki_cache_<type>_<owner>_<repo>_<lang>.json gồm wiki_structure, generated_pages, repo info (đã bỏ token), provider, model [ref: api/services/wiki/io.py].
6. Trạng thái task PENDING → INDEXING → DETERMINING_STRUCTURE → GENERATING → COMPLETED | FAILED; các task đã xong được giữ lại DEEPWIKI_WIKI_TASK_TTL_SECONDS (300).

### A.3 Cấu trúc dữ liệu

WikiPage{id, title, content, filePaths[], importance, relatedPages[]}, WikiSection{id, title, pages[], subsections[]}, WikiStructureModel{id, title, description, pages[], sections[], rootSections[]}, WikiCacheData{wiki_structure, generated_pages{}, repo_url, repo, provider, model} [ref: api/schemas/wiki.py]. CodeMap{title, summary, sections[{id, title, guide, diagram, steps[{id, label, code, citation{file_path, start_line, end_line, snippet}}]}]} [ref: api/schemas/codemap.py].

### A.4 HTTP endpoint

| Router | Endpoint |
|---|---|
| system | GET /health, GET /lang/config, GET /models/config |
| auth (/auth) | GET /auth/status, POST /auth/validate |
| repo (/repo) | POST /repo/prepare (SSE tiến độ indexing), GET /repo/index/status |
| wiki | POST /wiki/tasks, GET /wiki/tasks, GET /wiki/tasks/{id}, GET /wiki/tasks/{id}/stream, GET/DELETE /api/wiki_cache, GET /api/processed_projects, POST /export/wiki (markdown/json), GET /local_repo/structure |
| chat | WS /ws/chat, POST /chat/completions/stream |
| codemap | WS /ws/codemap, POST /codemap/stream (các phase NDJSON: analyzing → initial_codemap → diagrams), GET /codemap/file |

### A.5 Q&A

research_chat: đếm token của message cuối (> 7,500 → không retrieval), RAG retrieve top 20 chunk nhóm theo file kèm line range, chọn system prompt (simple chat hoặc Deep Research lần lặp đầu/giữa/cuối, tối đa 5 lần lặp do client điều khiển), dựng prompt với history và context, stream; khi lỗi vượt giới hạn token thì retry không có context [ref: api/services/research.py, api/prompts.py].

### A.6 Cấu hình

api/config/generator.json (provider mặc định, model mặc định theo provider, tham số model), embedder*.json (embedder client, batch size, model kwargs, retriever top_k, text splitter), repo.json (filter, phần mở rộng code/doc, kích thước repo tối đa), lang.json (10 ngôn ngữ, mặc định en). Environment: provider key (OPENAI_API_KEY, GOOGLE_API_KEY, OPENROUTER_API_KEY, LITELLM_API_KEY, biến AWS, OLLAMA_HOST), DEEPWIKI_EMBEDDER_TYPE, DEEPWIKI_CONFIG_DIR, DEEPWIKI_AUTH_MODE, DEEPWIKI_AUTH_CODE, DEEPWIKI_MAX_CONCURRENT_RAG (4), các biến của wiki task nêu trên, PORT, LOG_*.

### A.7 Hạn chế đã biết (liên quan ở đây)

Xem §2. Ngoài ra: một repo cho mỗi wiki, link theo branch chứ không theo commit, không lưu bền trạng thái task qua các lần restart, các tính năng chỉ có ở frontend (slides, workshop) phụ thuộc cùng RAG đó.

## Phụ lục B. Tham chiếu triển khai: fork thử nghiệm (bản đồ file)

Phụ lục này cho người xây dựng biết nên lấy file nào của fork thử nghiệm cho từng phần của spec này, lấy bao nhiêu, và còn thiếu gì. Đây là tài liệu tham chiếu, không phải yêu cầu: spec và các tài liệu đi kèm thắng khi mâu thuẫn. Các đường dẫn tính từ thư mục gốc của fork.

### B.1 Pin và trạng thái

- Repository: https://github.com/RadteamBaoDA/deepwiki-open, branch `code-wiki-experiment`, commit `7c196bd`. Nền: deepwiki-open upstream `327da97` (Phụ lục A). File thay đổi: `git diff --name-status 327da97 7c196bd -- api src tests`.
- Đây là gì: một engine thử nghiệm nằm trong deepwiki-open. Engine v2 xây wiki cho developer (GA A1–A10); track functional xây System Brief và wiki functional (FA §1–§5). Cả hai chạy như một wiki task của deepwiki-open (`engine: v2`, `wiki_type: functional`) và dùng chung một stage-1 understanding.
- Test: 81 file test (79 trong `tests/backend/understanding`, 1 trong `tests/backend/services`, 1 trong `tests/frontend`), một helper fixture LLM giả và một ứng dụng fixture Spring + Angular. Kết quả bộ test gần nhất: 1324 passed.
- Audit: 15 vòng audit chạy thật trên một ứng dụng web, dùng một model nhỏ cho mọi call và giới hạn prompt 8,000 token (GA Appendix A, FA Appendix A).
- Không phải là: không có lưu trữ PostgreSQL, OpenSearch hay S3 (§19); nó ghi vào JSON file cache của deepwiki-open (`wikicache/`). Chỉ một đường LLM provider (`ChatStreamer` của deepwiki-open, một provider và model cho mỗi task). Không có authentication, tenancy, settings API, job queue, skill pack, graph import hay redaction.
- Phạm vi ngôn ngữ: các route parser biết Spring, FastAPI, Angular và Next.js; các phân tích reachability (`reach`, `catches`, `fresh`, `provenance`, `lifecycle`, `origins`) chỉ đọc Python (`ast` của stdlib). Ngôn ngữ khác nhận các fact do LLM trích xuất và các fallback trung tính.
- Các comment `ponytail:` trong 21 module nêu một giới hạn đã biết của một cách đơn giản hóa (ví dụ "indentation only", "Python only"). Người xây dựng NÊN đọc chúng trước khi lấy một module.

### B.2 Bản đồ pipeline

| Bước của spec | Hàm đầu vào | File |
|---|---|---|
| S0 Admit (§12) | không có | không có trong fork (B.4) |
| S1 Import (§5.2) | không có: call graph được dựng trong process từ các function đã trích xuất và import đã parse | `graph.py`, `imports.py` |
| S2 Detect (§7.2) | không có: route parser của framework được hard-code | `parsers.py` |
| S3 Facts, S3b Signals (FA §1) | `run_parsers`, `sniff_writes`, `sniff_permissions`, `sniff_enums`, `sniff_assigns`, `sniff_guards`, `resolve_message_constants`, `sniff_navigation`, `sniff_controls`; `extract_all` (LLM, fact có trích dẫn nguyên văn); `repair_function_ranges`; `unique_fact_keys` | `parsers.py`, `extract.py`, `ranges.py`, `understand.py` |
| S4 Link (một repo) | `resolve_calls`, `link_http`, `complete_provider_paths`, `bind_templates`, `compute_type_uses`, `resolve_test_targets`, `fan_in`, `find_entries`, `build_components` | `graph.py` |
| S4b Labels (FA §2) | `compute_labels` | `labels.py` |
| S5 Summaries: A1 file summaries | `extract_all` (file summary đi kèm call trích xuất) | `extract.py` |
| S5: A2 roll-up | `summarize_components`, `summarize_repo` | `rollup.py` |
| S5b System Brief (FA §3) | `build_skeleton`; `build_brief` (đặt tên, xác minh, unknowns, tự giải quyết, digest) | `brief.py`, `brief_naming.py` |
| Điều phối stage-1 | `understand` | `understand.py` |
| S6 Plan: A3 frame, A4 rank và budget | `build_frame`, `rank_components`, `budget` | `frame.py` |
| S6: A5 planner | `plan_wiki` (`pass_a`, `pass_b`, `post`, `fallback`) | `planner.py` |
| S7 Assemble: A6 | `assemble`, `render` | `context.py` |
| S8 Write: A7 | `write_page`, `write_section`, `finish_answer` | `writer.py` |
| A8 generated parts | `render_parts`, `insert` | `generated.py` |
| S9 Validate: A9, check 1–40 | `validate_page` (gọi các check của `page_checks.py`, rồi một vòng repair) | `validate.py`, `page_checks.py` |
| Engine wiki developer | `generate_v2` | `engine_v2.py` |
| S5c Functional model (FA §4.1–§4.6) | `merge_rules`, `build_use_cases`, `build_state_machines`, `label_transitions`, `build_matrix`, `build_scenarios`, `mark_coverage`, `phrase_rules`, `phrase_use_case` | `fn_rules.py`, `fn_usecases.py`, `fn_matrix.py`, `fn_phrase.py` (+ các phân tích ở B.3.3) |
| FA §4.7 diagram, §4.2 mock screen | `use_case_flow`, `feature_map`, `screen_navigation`, `data_model`, `system_overview`, `render_state_diagram`; `render_mock`, `mock_table` | `fn_diagrams.py`, `fn_rules.py`, `fn_mock.py` |
| FA §5 profile functional@1 | `PageBuilder.shells`, `fix_leaks`, `check_citations`, `render_citations` | `fn_pages.py` |
| Engine functional | `generate_functional` | `engine_functional.py` |
| S9b, S11 Evaluate (§14) | không có | không có trong fork (B.4) |
| S10 Publish: A10 | `run_understanding_task` → `save_wiki_cache` (file cache); `merge_functional` (một cây, FA-PRF-10); link citation bằng `post_process_wiki_content` của upstream | `run.py`, `api/services/wiki/io.py` |
| Điểm vào task | `generate_repo_wiki` chuyển `engine: v2` và `wiki_type: functional` tới `run_understanding_task` | `api/services/wiki/tasks.py` |

### B.3 Bảng file

`Take`: **as is** = lấy nguyên logic, chỉ nối lại import; **adapt** = lấy logic, đổi phần được nêu; **skip** = không lấy. Mọi module của `api/services/wiki/understanding/` (package dưới đây viết là `und/`) xuất hiện đúng một lần. "fw" trong cột Tests nghĩa là `tests/backend/understanding/test_und_fixwave_<name>.py`; các tên test khác bỏ tiền tố `tests/backend/understanding/test_und_`.

Điều chỉnh chung cho mọi module `und/`: các record `Understanding` và `Snapshot` nằm trong bộ nhớ và trong file cache; module PHẢI đọc và ghi các bảng §19 thay vào đó (fact, component, summary, wiki page) qua lớp lưu trữ của người xây dựng. Điều này không nhắc lại ở từng dòng.

#### B.3.1 Lõi dùng chung

| File | Vai trò | Mục spec / id | Take | Tests |
|---|---|---|---|---|
| `und/__init__.py` | đánh dấu package rỗng | – | skip (rỗng) | – |
| `und/model.py` | record Pydantic của mọi bước: `Fact`, `Function`, `Edge`, `Component`, `Entry`, `Label`, `FileSummary`, `RepoSummary`, `Brief` và các mục của nó, `Understanding` | FR-FACT-01; record GA §1; record Brief FA §3.1 | adapt: `Understanding` là một object trong bộ nhớ; tách nó thành các dòng §19 (fact, component, summary, brief) và thêm `run_id`, `repo_id`, `pack`, `confidence` | dùng bởi gần như mọi test |
| `und/llm.py` | một seam LLM duy nhất: map step → role, `Settings` (budget từ `context_window`, tối thiểu 16K, giới hạn prompt), `Meter`, `Run.call`/`call_json` (retry, schema repair, JSON salvage), `GeneratorLLM` | FR-LLM-02; FR-LLM-03 (budget từ `context_window`); FR-LLM-08 (tối thiểu 16K); FR-GEN-70 (call độc lập); §16.4 "Llm object"; ký hiệu GA `call(role, …)`, B(role), out(role) | adapt: thay `GeneratorLLM` (`ChatStreamer` của deepwiki-open, một provider) bằng client LiteLLM và model theo từng role của §16.5; thay `Settings.from_env` (`DEEPWIKI_UND_*`) bằng settings model; thêm các role judge và embed | `llm` |
| `und/files.py` | bộ đọc repo với các filter của deepwiki-open, loại file, đường dẫn test, id component (`component_of`) và thư mục hiển thị (`component_dir`), scope hint cho các run từng phần | FR-IN-03; FR-FACT-20 (component); GA §9 đường dẫn hiển thị component; GA check 27 (scope hint, D-41) | adapt: đọc qua Source adapter (§5.1) và bản sao đã redact (FR-IN-01), không đọc từ bản clone cục bộ; giữ nguyên `component_of` (wiki functional phụ thuộc vào nó) | `files` |
| `und/textutil.py` | từ, tên, stem, Jaccard, BM25, từ điều kiện, `ai_unsupported` | helper; FA-RUL-29 (khẳng định AI không được hỗ trợ) | as is | `textutil` |
| `und/imports.py` | bảng import và resolve module, dựa trên regex | FA-SIG-05 (call qua import); GA check 2, 17 (import làm bằng chứng) | adapt: Graph adapter (§5.2) cung cấp các edge import; giữ module này làm fallback cho graph không có chúng (FR-IN-11) | fw `k` |
| `und/parsers.py` | code parser: catalogue i18n, tên test, route Spring/FastAPI/Angular/Next, heading tài liệu; sniffer cho write, permission, enum, phép gán state, guard, message constant, navigation, form control | §6.2–§6.4; FA §1 FA-SIG-03, -04, -07, -08, -09, -10, -11, -12, -13; FA-LBL-06 | adapt: chuyển từng parser vào skill pack sở hữu framework của nó (§7, tài liệu đi kèm SP); fork hard-code chúng | `parsers`, fw `g`, `k`, `m`, `n`, `o`, `s`, `t`, `x2`, `x4` |
| `und/extract.py` | một call LLM cho mỗi file (hoặc chunk): fact có trích dẫn nguyên văn, function, file summary; chia chunk; salvage câu trả lời bị cắt; extraction cache khóa theo prompt version, model, path, sha256 | A1 (FR-GEN-10..15); FR-GEN-72 (quy tắc tách, chia chunk file); FR-LLM-02 | adapt: spec tạo fact bằng code (§6, S3 không dùng LLM) và summary bằng summarizer (A1). Tách call: giữ phần summary làm A1; chỉ giữ phần fact làm phần bổ sung tùy chọn, có trích dẫn nguyên văn, cho ngôn ngữ chưa có pack (quyết định của tác giả); chuyển cache sang khóa của bảng `summary` trong §19 | `extract`, fw `a2`, `c`, `y`, `y4` |
| `und/ranges.py` | kéo dài range của function bị cắt ở ranh giới chunk và thêm các call tìm thấy trong các dòng được thêm | FR-IN-11 (range suy ra) | adapt: chỉ cần khi range đến từ trích xuất LLM theo chunk; với range lấy từ graph thì nó thành fallback | fw `o` |
| `und/graph.py` | gắn template, resolve call qua import, link HTTP (FE→BE), fan-in, entry, reach, component và edge giữa component, test target | §6.3 FR-FACT-20; §6.5 link FE→BE trong một repo; FR-FACT-12 (fan-in); FA-SIG-05, -06 | adapt: import graph của §5.2 thay vì tự dựng; giữ `link_http`, `find_entries`, `build_components`, `compute_type_uses` chạy trên đó; link xuyên repo (FR-FACT-40..42) không có ở đây | `graph`, fw `b2`, `d`, `j`, `k`, `l`, `m`, `q1`, `w`, `x1`–`x3` |
| `und/understand.py` | bộ điều phối stage-1: file → parser → trích xuất → range → sniffer → graph → component → roll-up → label → Brief; thống kê | §9.1 S3, S3b, S4, S4b, S5, S5b | adapt: trở thành chuỗi job repo.facts → run.link → repo.summarize → repo.rollup → repo.brief (§12, FA §7 Jobs); hiện là một lần gọi hàm | `understand`, `fixture`, fw `a`, `g`, `x10b`, `z1`, `z2` |
| `und/fake.py` | LLM giả có tính xác định | §16.4 ("test dùng fake") | skip với vai trò code module; đưa vào cây test (B.5) | dùng bởi khoảng 30 file test |
| `und/labels.py` | nhãn nghiệp vụ được chuyển dọc graph với trọng số theo từng hop; tên màn hình; tra nhãn theo key | FA §2, FA-LBL-01..08; S4b | as is | `labels`, fw `g`, `l`, `o` |
| `und/brief.py` | khung System Brief bằng code: actor, capability (id và mã ổn định), entity, hệ thống ngoài, key flow, deployment unit, stack, ứng viên glossary | FA §3.2, FA-BRF-01..07 | as is (stack và deployment unit NÊN lấy từ preset khi đã có pack) | `brief` |
| `und/brief_naming.py` | đặt tên Brief bằng vote và đồng thuận, xác minh claim, unknowns, tự giải quyết, glossary, mục đích, digest | FA §3.3–§3.6, §3.8: FA-BRF-10..15, -20..24, -30..33, -50; AC-71..AC-73 | adapt: unknowns và câu trả lời PHẢI đi vào `brief_question` và exception queue API (FA §7); tính ổn định giữa các run bằng đối chiếu run trước (FA-BRF-40, `brief_alias`) không có ở đây | `brief_naming`, fw `a`, `a2`, `c`, `x12` |

Cả hai engine dùng `labels.py`, `brief.py` và `brief_naming.py`: digest của Brief đi vào mọi prompt của planner và writer trong engine v2 (§9.1 S5b).

#### B.3.2 Engine wiki developer v2

| File | Vai trò | Mục spec / id | Take | Tests |
|---|---|---|---|---|
| `und/rollup.py` | rút gọn file summary thành summary của component và repository (gộp bằng code, pack, reduce) | A2; §9.2 FR-GEN-10..15 | as is | `rollup`, fw `c`, `q2`, `z1`, `z3` |
| `und/frame.py` | khung các slot trang (trang cốt lõi, một trang cho mỗi component đã xếp hạng, các trang "other" được gom nhóm), xếp hạng component, page budget theo depth | A3, A4; §9.3 FR-GEN-20..24; AC-19 | adapt: danh sách trang cốt lõi được hard-code theo depth (`CORE`); chúng PHẢI đến từ profile engine (§8, FR-PROF); slot Glossary bị bỏ khỏi frame (thiếu FR-GEN-55, B.4) | `frame`, fw `a`, `a2`, `c`, `r`, `y`, `y2`–`y5`, `y12`, `y13` |
| `und/planner.py` | planner pass A (cấu trúc) và pass B (chọn file) dưới dạng call LLM; hậu xử lý; fallback bằng code; giới hạn số trang | A5 (GA §6.1–§6.3); FR-GEN-25..29; AC-13 | adapt: giới hạn số trang dùng `Settings.max_pages` = 80, mặc định của spec là 120 (§16.5); các trang bắt buộc của profile đến từ `frame.py`, không từ profile | `planner`, fw `c`, `y`, `y13` |
| `und/context.py` | context xác định của một trang: bảy block với giới hạn token, chuyển phần dư sang block 4 (thân symbol), cắt thân, các label citation được phép | A6; §9.4 FR-GEN-30..35; FR-GEN-75 | as is | `context`, fw `c`, `r`, `y`, `y2`–`y5`, `y7`–`y10`, `y12` |
| `und/writer.py` | page mode hoặc section mode (một call cho mỗi H2, rồi một call mục đích); bỏ fence, guard cho nội dung rỗng và lặp, một call tiếp tục, cắt phần đuôi tới đơn vị hoàn chỉnh cuối cùng (`finish_answer`); `fact_shower` chỉ hiển thị tên thật | A7 (GA §8 quy tắc 1–3); §9.5 FR-GEN-40..44, FR-GEN-71, -73; §9.8 FR-GEN-74, -76; GA check 5 (tên thật trong prompt) | adapt: thêm GA §8 quy tắc 4 (section code-first D-42) và mục 7 của Z5 (stub cho phần đuôi bị cắt); cả hai đều chưa có (B.4) | `writer`, fw `c`, `y`, `y4`, `y5`, `y8` |
| `und/generated.py` | các part A8: `component_diagram` (edge có import hoặc call đã resolve làm bằng chứng), `endpoint_table`, `insert` tại marker `<!-- gen:id -->` hoặc ở cuối section được giao | A8; FR-GEN-50 (chỉ HTTP endpoint), FR-GEN-51; AC-14 | adapt: `endpoint_table` hiện toàn repo với các cột Method, Path, Handler, Source; D-42 yêu cầu một bảng cho mỗi component kèm id guard. Thêm các part còn thiếu của B.4 (`function_table`, `guard_table`, bảng catalog, service map, flow, ER, glossary) | `generated`, fw `r`, `y12` |
| `und/engine_v2.py` | engine wiki developer: understand → frame → plan → từng trang (context, write, generated part, validate, hậu xử lý); trang index do code dựng; placeholder lỗi của v1 cho trang thất bại; run report (`removed_units`, `rewritten_units`, `pre_check_pages`, `truncated_tails`, meter, stats) | §9.1 S6–S9; FR-GEN-41; GA check 21; §12 (một trang không bao giờ làm dừng wiki) | adapt: hiện là một `asyncio.gather`; PHẢI thành job theo từng trang trên queue (§12) và ghi trang vào `wiki_page` (FR-PUB-01) thay vì trả về chúng | `engine_v2`, fw `a`, `y2`–`y5`, `y10`, `z3` |

#### B.3.3 Wiki functional

| File | Vai trò | Mục spec / id | Take | Tests |
|---|---|---|---|---|
| `und/fn_usecases.py` | use case từ entry: ứng viên, id, bước theo ngữ pháp cố định, exception, postcondition, screen graph và đường điều hướng, biến thể client-call | FA §4.1: FA-UC-01..05, -09..18, -27..32; AC-74, AC-81, AC-87..AC-90, AC-99, AC-116..AC-120 | as is | `fn_usecases`, nhiều fw (`b2`…`x8`) |
| `und/actors.py` | actor của một use case từ chuỗi handler (access guard, kiểm tra browser, không có màn hình, chỉ UI) | FA-UC-20, FA-UC-23, FA-UC-39 (actor trung tính); AC-97, AC-105 | as is | fw `q1`, `s`, `x12` |
| `und/branches.py` | điều kiện của nhánh chứa một guard, đọc theo thụt lề; giá trị được gửi tại các call site | FA-UC-19 (branch qualifier); AC-96 | as is (chỉ Python và TS/JS đã format, xem ghi chú `ponytail:` của nó) | fw `o`, `p` |
| `und/guards.py` | hướng của một guard (reject / hold / neutral) từ các dòng nguồn của nó | FA-RUL-11, FA-UC-26; AC-98 | as is | fw `p`, `x11` |
| `und/reach.py` | guard, bước và effect nào một use case có thể chạm tới, từ các argument trên đường đi của nó; giới hạn kích thước và tính duy nhất (`Shape`); dead fact | FA-UC-22, FA-UC-34, FA-UC-37; AC-101..AC-104, AC-121 | as is (chỉ Python) | fw `q1`, `w`, `x1`–`x3`, `x6`–`x9` |
| `und/fresh.py` | fresh identity: id được sinh trong call này không bao giờ bằng giá trị đã lưu (method gắn vào `Reach`) | FA-UC-33; AC-125 | as is | fw `x3` (qua `Reach`) |
| `und/provenance.py` | giới hạn kích thước của một giá trị đã lưu từ mọi vị trí ghi nó; các repository class mà một route dựng (method gắn vào `Reach`) | FA-SIG-16, FA-UC-37; FA-SIG-15 **(unverified)** | as is | fw `x3` (qua `Reach`) |
| `und/catches.py` | một rejection trở thành gì giữa guard của nó và entry: bị nuốt, hoặc được map sang HTTP status và message | FA-UC-15, FA-UC-25, FA-UC-30, FA-UC-35; AC-89, AC-108, AC-128 | as is (chỉ Python) | fw `x3` |
| `und/ui_errors.py` | văn bản người dùng thấy cho một rejection, tìm trong code client và resolve qua catalogue; điều kiện enable của control | FA-UC-24, FA-UC-36; FA-SCR-07, FA-SIG-14; AC-106, AC-107, AC-123, AC-126 | as is | fw `q1`, `s`, `x1`, `x2`, `x4`, `x5`, `x7` |
| `und/origins.py` | các from-state của một phép gán state theo dominance trong cùng function; operand của guard và các phần còn thiếu | FA-SIG-02, FA-STM-09; FA-RUL-17, FA-RUL-28 **(unverified)** | as is | fw `x2`, `x6`–`x9` |
| `und/lifecycle.py` | các state và thứ tự của một field lifecycle từ code dùng nó | FA-STM-08; AC-93, AC-131 | as is (chỉ Python) | fw `x5` |
| `und/fn_rules.py` | gộp business rule, rule class và capability; state machine của entity, rule phụ thuộc state, state diagram | FA §4.3: FA-RUL-01..03, -05..07, -10, -15, -16, -25; FA §4.4: FA-STM-01..07, -10; FA-DGM-07; AC-76, AC-77, AC-122, AC-127, AC-151, AC-172 | as is | `fn_rules`, nhiều fw |
| `und/fn_calc.py` | một calculation rule tính gì, đọc từ chính các dòng của fact (bộ quét ký tự) | FA-RUL-13; AC-115 | as is | fw `q2` |
| `und/fn_phrase.py` | diễn đạt use case và rule: template (en, vi), khóa bước, kiểm tra slot, sửa câu và fallback | FA-UC-06..08, -11, -38, -39; FA-RUL-04, -08, -09, -12, -17..24, -26..28; AC-75, AC-91, AC-109, AC-130, AC-152, AC-153, AC-167..AC-171, AC-178..AC-180, AC-193, AC-194 | as is (ngôn ngữ khác rơi về template en; FR-SET wiki.language CÓ THỂ cần thêm bộ template) | `fn_phrase`, nhiều fw |
| `und/fn_matrix.py` | ma trận permission; kịch bản test cho mỗi use case; độ phủ bởi các test hiện có | FA §4.5 FA-PRM-01, -02; FA §4.6 FA-TST-01..04; AC-78, AC-79, AC-114 | as is | `fn_matrix`, fw `f`, `m`, `t`, `x1`, `x4` |
| `und/fn_mock.py` | mock screen low-fidelity dưới dạng một dòng HTML inline-style đã escape, và bảng element của nó | FA §4.2 FA-SCR-02..06; FA-PRF-14; AC-110, AC-111 | as is | fw `t`, `w`, `x2`, `x4`, `x5`, `x7` |
| `und/fn_diagrams.py` | diagram Mermaid bằng code: use case flow, feature map, screen navigation, data model, system overview | FA §4.7 FA-DGM-01..06, -08; AC-112 | as is | fw `t`, `w`, `x4`, `x6` |
| `und/fn_pages.py` | page builder functional (`PageBuilder`, `Shell`), quy tắc bằng chứng cho phần do LLM viết, kiểm tra và sửa code-leak, kiểm tra và hiển thị citation | FA §5: FA-PRF-02, -04..09, -11..16; AC-80, AC-94, AC-113, AC-133 | adapt: outline trang được hard-code; chúng PHẢI đến từ định nghĩa profile functional@1 (§8, FR-PROF-01..05) | `fn_pages`, nhiều fw |
| `und/engine_functional.py` | engine functional: understand → rule → use case → lifecycle → matrix → scenario → diễn đạt → trang → kiểm tra leak → citation; giới hạn số trang kèm gộp các use case nhỏ | FA §5, FA-PRF-03; FA §7 job repo.functional | adapt: hiện là một hàm; PHẢI thành job repo.functional và job theo từng trang (§12, FA §7 Jobs) | `engine_functional` |

#### B.3.4 Validation và các check

| File | Vai trò | Mục spec / id | Take | Tests |
|---|---|---|---|---|
| `und/validate.py` | A9 cho một trang: parse citation (mọi dạng), số lượng valid và grounded, xóa, link nội bộ, kiểm tra Mermaid nhẹ, section bắt buộc, marker `[F:]`, bước clean (chạy các check của `page_checks.py` theo thứ tự), một vòng repair cho mỗi section, log xóa | A9; §10 FR-VAL-01..07; FR-GEN-78; AC-11 | adapt: Mermaid chỉ được kiểm tra bằng luật nhẹ (`mermaid_ok`); FR-VAL-04 yêu cầu Mermaid parser khi có; thêm check 41 (B.4) sau bước clean | `validate`, fw `a`, `a2`, `c`, `r`, `t`, `y2`–`y4`, `y8`–`y13` |
| `und/page_checks.py` | các check GA cần Understanding hoặc snapshot, bằng code, mỗi check trả về văn bản đã làm sạch và một số đếm | GA §10 check 1–20, 22–26, 28–40 (bản đồ bên dưới); D-41 (cờ `whole_repo`) | as is | fw `r`, `x12`, `y`, `y2`–`y14`, `z3`–`z5` |
| `und/evaluate.py` | bộ chạy thử nghiệm: chạy v1, v2 và functional trên fixture và trên bản clone, đo các metric thử nghiệm G1–G4 và H1–H3, ghi `report.json`, `report.md` và các bản dump cache | GA và FA Appendix A (chỉ dành cho thử nghiệm) | skip: chỉ dành cho thử nghiệm; đánh giá §14 (L0–L3, judge) là một thiết kế khác (B.5) | `evaluate` |

Bản đồ check → hàm cho `page_checks.py` (GA §10; thứ tự gọi nằm trong `validate.py`, hàm `_clean_page`):

| Check GA | Hàm |
|---|---|
| 1, 4, 5, 29 identifier, tên, viết lại fact-key, expression span | `check_identifiers` (cùng `real_name`; các lần viết lại đi vào `rewritten_units`) |
| 2 edge của diagram | `check_diagrams` (cùng `import_pairs`, `resolved_calls`) |
| 3, 6 meta-text | `strip_meta` |
| 7 trùng lặp | `drop_duplicate_sentences` |
| 8, 9 tidy pass, dòng Sources mồ côi | `tidy_after_removal` |
| 10, 32, 35 văn bản lửng | helper xóa câu với `_PRONOUN_LED` **(unverified: hàm chính xác)** |
| 11 claim raise | `check_raise_claims` |
| 12 cặp call, kiểm tra động từ | `check_call_pairs`, `check_verb_families` |
| 13 tính độc quyền | `check_exclusive` |
| 14 zero caller | `check_way_claims`, `check_unused_paths`, `has_callers` |
| 15 "not stored" | `check_stored_claims` |
| 16 số lượng endpoint | `check_endpoint_counts` |
| 17, 28 quy kết, danh sách symbol, caller mơ hồ | `check_caller_claims`, `check_listed_symbols` |
| 18, 24, 31, 38 guard exit và claim im lặng | `check_guard_exits` |
| 19, 40 dòng Sources, realign | `strip_sources_prose`, `merge_sources`, `realign_sources` |
| 20, 34, 36 label nội bộ | `strip_raw_labels`, `strip_internal_labels` |
| 21 log xóa | `validate.py` (log) và `engine_v2.py` (`removed_units_report`, `pre_check_report`) |
| 22 trigger | `check_triggers` |
| 23 citation sai file | `repoint_citations` |
| 25 số đếm so với bảng generated | `check_table_counts` |
| 26 danh sách export | `check_export_claims` |
| 27 scope hint (chỉ prompt) | `files.scope_hints`, dùng bởi prompt của context và writer |
| 30 quy kết file | `check_file_attribution` |
| 33 chuỗi dòng trống | `collapse_blank_runs` |
| 37 khái quát hóa | `check_generalisations` |
| 39 soft delete | `check_soft_delete` |
| 41 verify pass | không có trong fork (B.4) |

#### B.3.5 Tích hợp với deepwiki-open

| File | Vai trò | Mục spec / id | Take | Tests |
|---|---|---|---|---|
| `und/run.py` | task runner: clone hoặc mở repo, trạng thái UNDERSTANDING → DETERMINING_STRUCTURE → GENERATING, chạy engine v2 hoặc engine functional, lưu file cache (phần functional gộp vào default cache) | thứ tự công việc A10; FR-PUB-01, -04, -05 (thay thế bằng file cache); FA-PRF-10 | skip: thay bằng chuỗi job (§12) và publish vào store §19 (FR-PUB-01..05); giữ thứ tự các bước làm tham chiếu | `run` |
| `api/services/wiki/tasks.py` | `generate_repo_wiki` chuyển `engine: v2` hoặc `wiki_type: functional` tới `run_understanding_task`; kiểm tra cache-hit theo từng variant | §12 (thay thế tạm) | skip: task registry của deepwiki-open; module dùng queue riêng (§12) | `run`, `tests/backend/services/test_wiki_variant_cache.py` |
| `api/services/wiki/io.py` | cache variant (tiền tố `deepwiki_v2cache_` cho v2), `merge_functional` / `strip_functional` (wiki functional là một cây section thêm vào wiki mặc định), `has_functional` | FA-PRF-10 (một cây wiki); AC-95; mẫu FR-PUB-06 | adapt: giữ logic merge và strip của cây cho FA-PRF-10 và AC-95; lưu trữ PHẢI là `wiki_page` và `publication` (§19) | `tests/backend/services/test_wiki_variant_cache.py` |
| `api/routers/wiki.py` | query parameter `wiki_type` và `engine` trên GET và DELETE `/api/wiki_cache`; DELETE với `wiki_type=functional` chỉ xóa phần functional | không có trong §16.3 (B.4) | skip: endpoint của deepwiki-open; module cung cấp §16.3 | `tests/backend/services/test_wiki_variant_cache.py` |
| `api/schemas/repo.py` | `WikiTaskRequest.engine` (v1, v2), `wiki_type` (comprehensive, concise, functional), `depth`; `TaskStatus.UNDERSTANDING` | §16.1 depth, wiki.profiles (thay thế tạm) | skip: thay bằng run request của §16.3 và settings model | `run`, test services |
| `api/schemas/wiki.py` | `WikiCacheData` có thêm `engine`, `wiki_type`, `brief`, `functional_model`, `run_report` | §19 `brief`, `wiki_page`, `eval_result` (thay thế tạm) | skip: cho thấy một run lưu những gì; các bảng §19 thay thế nó | test services |

#### B.3.6 Frontend

| File | Vai trò | Mục spec / id | Take | Tests |
|---|---|---|---|---|
| `src/utils/wikiTask.ts` | `wiki_type` và `engine` trong submit request; `wikiVariantFromParams` đọc chúng từ URL; trạng thái `understanding` | không có (UI của deepwiki-open) | skip: nhóm web app xây các màn hình (D-22); UI mock §17 là phần riêng | `tests/frontend/wikiVariant.test.mjs` |
| `src/app/[owner]/[repo]/page.tsx` | truyền variant cho các call cache và task; khóa local cache riêng cho v2; văn bản trạng thái "Understanding repository..." | không có (UI của deepwiki-open) | skip: như trên | – |

#### B.3.7 Test

| File | Vai trò | Take |
|---|---|---|
| `tests/backend/understanding/test_und_<module>.py` (27 file) | unit test cho mỗi module, đặt tên theo module | adapt: giữ làm regression test; thay file cache và record trong bộ nhớ bằng storage fake của người xây dựng |
| `tests/backend/understanding/test_und_fixwave_<wave>.py` (52 file) | regression test của các fix wave; mỗi file chứa các case mà một wave audit đã tìm ra | adapt: giữ các case; đổi tên hoặc gom lại theo hành vi (tên wave không có nghĩa bên ngoài thử nghiệm) |
| `tests/backend/understanding/fixture_llm.py` | LLM giả với trích xuất dựng sẵn theo từng file cho ứng dụng fixture; helper stage-1 | adapt: hỗ trợ test, cùng với `und/fake.py` |
| `tests/fixtures/order_app/`, `order_app.extraction.json`, `order_app.golden.json` | ứng dụng order Spring + Angular kèm golden fact và trích xuất dựng sẵn | adapt: hạt giống cho fixture của pack (AC-60..AC-68) và test functional (AC-70..AC-83) |
| `tests/backend/services/test_wiki_variant_cache.py` | cache variant, functional merge và strip, cache hit của task | chỉ adapt các case merge và strip (FA-PRF-10, AC-95); phần còn lại test plumbing của deepwiki-open |
| `tests/frontend/wikiVariant.test.mjs` | parse variant từ URL | skip (UI của deepwiki-open) |

### B.4 Không có trong fork (người xây dựng viết mới)

Wiki developer, quyết định sau thử nghiệm:

| Mục | Spec | Ghi chú |
|---|---|---|
| `function_table` | GA §9 (D-42); AC-202 | mới trong `generated.py`; các dòng lấy từ fact và call graph (`fan_in`, test target) |
| `endpoint_table` cho mỗi component, kèm id guard | GA §9 (D-42) | mở rộng `generated.endpoint_table` toàn repo |
| `guard_table` | GA §9 (D-42) | mới; loại exit có thể dùng lại `guards.guard_form` và cách đọc guard-exit của `page_checks.check_guard_exits` |
| Quy tắc 4 của writer (section code-first) | GA §8 quy tắc 4 (D-42) | mới trong section mode của `writer.py`: liệt kê các generated part của section trong prompt; giới hạn số câu |
| Check 41 verify pass, setting `validation.verify_pass` | GA §10 check 41 (D-42); AC-203 | bước mới trong `validate.py` sau bước clean; mặc định tắt |
| Z5 mục 7, stub cho phần đuôi bị cắt | GA Q-GA-7 | `writer.finish_answer` cắt phần đuôi; stub cho nội dung bị mất chưa được xây |

Các phần sinh nội dung của §9 chưa có code trong fork:

- Bảng catalog khác ngoài HTTP endpoint: màn hình, job, topic, entity, config key (FR-GEN-50).
- Service map (FR-GEN-52, AC-12), diagram flow cho developer (FR-GEN-53), diagram ER cho developer (FR-GEN-54). Track functional có các diagram sequence và ER riêng (`fn_diagrams.py`); chúng không phải các part của §9.6.
- Trang Glossary (FR-GEN-55): `frame.py` bỏ slot glossary; glossary của Brief chỉ cấp cho block 7 của context.
- Wireframe (FR-GEN-56, FR-FACT-31): `fn_mock.py` là mock screen functional, không phải wireframe cho developer.
- Wiki workspace đã gộp (FR-GEN-60), dữ liệu cập nhật incremental (§9.9).

Nền tảng và pipeline:

- Data model §19 và lưu trữ của nó: schema PostgreSQL `codewiki`, các index OpenSearch `cw_chunks`, `cw_facts`, `cw_symbols`, `cw_code`, export S3. Fork ghi các file JSON dưới `wikicache/` (trang, Brief, functional model, run report) và một extraction cache dưới `wikicache/understanding/`.
- Dữ liệu FA §7: `brief`, `brief_alias`, `brief_question`; tính ổn định của Brief giữa các run (FA-BRF-40, -41).
- Admission S0, giới hạn, estimate, job queue, worker, lease, cancel, rollback (§12, FR-JOB). Fork chạy một task trong process cho mỗi repo với một semaphore `asyncio` (`parallel_requests`).
- Graph import S1 và Graph adapter (§5.2, FR-IN-10..14); Source adapter và bản sao nguồn đã redact (§5.1, FR-IN-01, -02); trigger (§5.3).
- Detection S2, skill pack, preset, app unit, overlay (§7, FR-PACK, tài liệu đi kèm SP). Route parser được hard-code trong `parsers.py`.
- Build unit (FR-FACT-10) và config fact (FR-FACT-13). Component trong fork là các thư mục (`component_of`), lấy segment đường dẫn đầu tiên làm unit, và không tách theo `components.max_files` hay `min_files`.
- Link và flow xuyên repo (FR-FACT-40..42, S4 xuyên repo).
- Redaction secret và PII, redaction glossary (NFR-01, FR-SET-04, AC-10, AC-10a).
- Profile engine với profile là dữ liệu (§8, FR-PROF-01..05); trong fork profile là code trong `frame.py` và `fn_pages.py`.
- Đánh giá L0–L3, chiến lược judge, calibration, gate, badge (§14, FR-EVAL; FA §6 FA-EVAL-01..03). Metric Brief trong run report (FA-EVAL-04) tồn tại một phần dưới dạng `brief.stats` **(unverified: chưa kiểm tra từng field)**.
- Publish vào store và search index, publication pointer, link ghim theo commit, export (FR-PUB-01..06). Link citation được `post_process_wiki_content` của upstream dựng thành host link với branch anchor.
- Read contract cho agent đọc (§15, FR-READ).
- Catalogue LLM, model theo role, locality gate, role judge và embed, slot interactive dành riêng (FR-LLM-06..10). Fork dùng một provider và model cho mỗi task; role chỉ chọn budget và giới hạn output.
- Kiểm tra Mermaid bằng parser (FR-VAL-04): chỉ có check nhẹ.

Các giao diện §16 so với fork:

| Mục §16 | Trong fork |
|---|---|
| §16.3 HTTP API | không có route nào của nó. Các thay thế gần nhất: `POST /wiki/tasks` với `engine` và `wiki_type` (≈ POST runs), `GET /wiki/tasks/{id}` và `/stream` (≈ trạng thái run và event), `run_report` trong file cache (≈ GET runs/{id}/report), `GET`/`DELETE /api/wiki_cache` với `wiki_type` và `engine`. Không có route settings, schema, detection, library, estimate, cancel, rollback, feedback, events, read API, metrics hay health của §16.3; không có route Brief và exception-queue của FA §7 |
| §16.4 Python API | có hàm tương đương cho `build_components` (`graph.build_components`), `link` (một repo: `graph.link_http`, `resolve_calls`), `summarize` (`extract.extract_all` + `rollup`), `plan` (`planner.plan_wiki`), `render_generated` (`generated.render_parts`), `assemble_context` (`context.assemble`), `write_page` (`writer.write_page`), `validate_page` / `repair_page` (`validate.validate_page`, repair nằm bên trong). Còn thiếu: Source và Graph adapter, `import_graph`, `detect`, `load_pack`, `validate_pack`, `run_extractors` (`parsers.run_parsers` là thay thế tạm), `publish_repo`, `evaluate`, `estimate`, các hàm queue, `read_*`. Các hàm gọi LLM nhận một `Run` bọc một protocol `LLM`, nên có thể truyền vào một fake, đúng như §16.4 yêu cầu |
| §16.5 cấu hình triển khai | không có file này. Biến môi trường `DEEPWIKI_UND_CONTEXT_WINDOW`, `DEEPWIKI_UND_PARALLEL`, `DEEPWIKI_UND_PROMPT_MAX`, `DEEPWIKI_UND_EXTRACT_OUT`, `DEEPWIKI_UND_CACHE_DIR`, `DEEPWIKI_UND_OUT_HEADROOM` (output headroom cho model reasoning, GA §11) |
| §16.5 mặc định workspace và setting FA §7 | nằm trong `llm.Settings`: `file_max_tokens` 6000 (= summaries.file_max_tokens), `retries` 2 (= writer.retries), `min_chars` 800 (= validate.min_chars), `flows_max_depth` 6, `consensus_votes` 3, `max_questions` 20, `max_use_case_pages` 150, `functional_max_pages` 250, `language`; `max_pages` 80 khác mặc định 120 của spec. Depth và profile đến từ request (`wiki_type`), không từ setting. `brief.review`, `merge`, `eval.*` và `components.*` không có |

### B.5 Không lấy

| File | Lý do |
|---|---|
| `api/chat/_stream.py`, `api/clients/anthropic.py`, `api/rag/pipeline.py` | các thay đổi cục bộ của owner để chạy thử nghiệm với một provider; không phải code của module |
| `api/config/embedder.json`, `api/config/generator.json` | cấu hình provider và model cục bộ của owner; §16.5 thay thế nó |
| `tests/test_token_budget_embeddings.py` | test thay đổi embedder cục bộ của owner, không phải của module |
| Engine v1: `api/services/wiki/content.py`, `structure.py`, `prompts.py`, đường v1 của `tasks.py` | engine upstream, không thay đổi; §22 đã nói cần port gì từ nó (regex citation, luật Mermaid, mẫu error placeholder). Code mới import `RepoUrlContext`, `post_process_wiki_content` và `_citation_link` từ `content.py` và `language_name` từ `prompts.py`: người xây dựng port các phần đó theo §22, không lấy nguyên file |
| `und/evaluate.py` | bộ chạy thử nghiệm cho các metric audit (G1–G4, H1–H3) trên fixture và trên bản clone, kèm một call preflight; §14 định nghĩa cách đánh giá của module |
| `und/fake.py`, `tests/backend/understanding/fixture_llm.py` | test double: chỉ giữ trong cây test, không bao giờ đưa vào module phát hành |
| `und/run.py`, `api/services/wiki/tasks.py` (routing v2), `api/routers/wiki.py`, `api/schemas/repo.py`, `api/schemas/wiki.py`, các thay đổi trong `src/` | plumbing của deepwiki-open cho thử nghiệm (task registry, file cache, cache variant, cờ URL); module có queue, store, API riêng và các màn hình của web app. Ngoại lệ: logic merge và strip cây của `io.py` (B.3.5) |
| Các field run-report `pre_check_pages`, `removed_units`, `rewritten_units`, `truncated_tails` (trong `engine_v2.py`) | công cụ hỗ trợ audit cho thử nghiệm; GA check 21 nói chúng dành cho kỹ sư. Người xây dựng CÓ THỂ giữ chúng sau một debug setting **(quyết định của tác giả)** |

### B.6 Công cụ thử nghiệm

| Công cụ | Trạng thái | Vai trò |
|---|---|---|
| e2e driver | `experiment-tools/e2e_run.py` | gửi request sinh cho một repository, chờ task, lưu các trang và run report |
| citation checker | `experiment-tools/check_citations.py` | kiểm tra mọi citation của các trang đã lưu: file tồn tại, range dòng nằm trong file, và các dòng được trích dẫn có chứa symbol mà câu nhắc tới |
