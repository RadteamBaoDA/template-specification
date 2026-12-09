# SRS — Code Wiki: Wiki engine do AI sinh, agent đọc được, cho mã nguồn legacy

| Trường | Giá trị |
|---|---|
| Mã tài liệu | SPEC-CWIKI-001 |
| Phiên bản | 1.6 |
| Ngày | 2026-12-09 |
| Đối tượng | Các agent triển khai và kỹ sư |
| Ngôn ngữ | Tiếng Việt (bản gốc: `2026-12-09-code-wiki-design.en.md`; bản tiếng Anh có hiệu lực khi có mâu thuẫn) |
| Tài liệu đi kèm | `2026-12-09-code-wiki-skill-packs.en.md` — định dạng và danh mục skill pack (có hiệu lực cho §7); `2026-12-09-code-wiki-functional-algorithms.en.md` — thuật toán System Brief và wiki functional (có hiệu lực cho §8 profile `functional@1` và các bước S3b, S4b, S5b, S5c); `2026-12-09-code-wiki-generation-algorithms.en.md` — thuật toán chi tiết cho §9 S5–S10 (thủ tục, cấu trúc bản ghi, khung prompt; spec này thắng khi mâu thuẫn) |
| Tham chiếu | `deepwiki-open` (AsyncFuncAI/deepwiki-open), bản clone cục bộ tại commit `327da97`, chỉ để tham khảo. Tham chiếu sản phẩm: deepwiki.com (Devin), codewiki.google (Google), graphify (Graphify-Labs) |
| Trạng thái | Đã được người dùng phê duyệt ngày 2026-12-09 (v1.3); v1.4 và v1.5 bổ sung chi tiết thuật toán sinh nội dung, cấu hình model và chiến lược cho context nhỏ mà người dùng yêu cầu cùng ngày. Các quyết định ở §23.1; các điểm còn mở ở §23.2 chạy theo giá trị mặc định đã chấp nhận |
| Ghi chú thay đổi | 1.6: System Brief (S5b) và profile wiki functional `functional@1` cho PM/PO/BA/tester, kèm các fact tín hiệu mới và nhãn nghiệp vụ, tham chiếu tới tài liệu đi kèm SPEC-CWIKI-001-FA; `wiki.profiles` thay cho `wiki.profile`; `max_loc_per_run` có thể được override tới 4M. 1.5: context window nhỏ (§9.8: call độc lập có giới hạn, quy tắc tách, section mode, quy tắc chất lượng); budget lấy từ `context_window`, tối thiểu 16K; `parallel_requests` là setting năng lực xử lý duy nhất (hạ tầng model nằm ngoài phạm vi); repair theo section; L2 một call mỗi probe. 1.4: chi tiết hóa thuật toán sinh nội dung (§9.2–§9.7: summary roll-up, planning bằng code trước với hai lượt và fallback bằng code, depth thay đổi cấu trúc, mức trần các khối context, bố cục prompt, phần do code sinh, wiki gộp); yêu cầu model và năng lực xử lý (FR-LLM-08..10); job `repo.rollup`; admin override cho giới hạn token. 1.3: viết lại. Màn hình settings thuộc team web app (D-22): §16.2 là danh sách thuộc tính + mock. Che (redact) credentials + glossary redaction (NFR-01), chiến lược judge không phụ thuộc model (§14.2). Module giờ là một wiki engine nằm trong web app hiện có: source snapshot và code graph là **đầu vào** do các module khác của web app sở hữu (§5); phân tích bằng skill pack và preset theo loại ứng dụng (§6–§7); document profile engine với profile Wiki trước, các profile SDLC sau (§8); settings quản lý phía server (§16); đánh giá độ chính xác bốn tầng (§14); trích xuất UI cho web và desktop; embedded C/C++. 1.2: bỏ thiết kế agent, thêm read contract. 1.1: PostgreSQL + OpenSearch + S3, queue và limits, Gemma cục bộ, PII và compliance. 1.0: bản nháp đầu tiên |

---

## 0. Quy ước

- **MUST**, **MUST NOT**, **SHOULD**, **MAY** tuân theo RFC 2119.
- Mã yêu cầu: `FR-IN` đầu vào, `FR-FACT` fact layer, `FR-PACK` skill pack và preset, `FR-PROF` profile, `FR-GEN` sinh nội dung, `FR-VAL` validation, `FR-PUB` publishing, `FR-JOB` queue và limits, `FR-LLM` sử dụng model, `FR-EVAL` đánh giá, `FR-READ` read contract, `FR-SET` settings, `FR-API` HTTP API, `UI` mock viewer, `NFR` phi chức năng, `AC` kiểm thử chấp nhận. Quyết định `D-n`, điểm còn mở `Q-n`, phản-yêu-cầu `AR-n`.
- Thuật ngữ:
  - **Web app** = ứng dụng phía server hiện có đang chứa module này. **Source module** của nó lưu snapshot repository; **Graph module** của nó dựng code graph tương thích graphify cho mỗi snapshot. Cả hai nằm ngoài spec này.
  - **Module** = wiki engine được đặc tả ở đây (tên làm việc `codewiki`).
  - **Workspace** = một tập repo có tên được tài liệu hóa cùng nhau (một hệ thống). **Repo** = một cây mã nguồn. **Snapshot** = trạng thái mã nguồn bất biến của một repo, do Source module định danh. **Graph version** = graph mà Graph module dựng cho một snapshot.
  - **Fact** = một phát biểu có kiểu, có trích dẫn, do code (không phải LLM) tạo ra, ví dụ "`POST /orders` được cung cấp bởi `OrderController.create` tại `OrderController.java:40-61`".
  - **Skill pack** = gói có phiên bản gồm quy tắc phát hiện, extractor, page template, hướng dẫn cho LLM và các check cho một ngôn ngữ, framework hoặc nền tảng (§7). **Preset** = một tập pack có tên cho một loại ứng dụng.
  - **Profile** = định nghĩa một bộ tài liệu (Wiki hiện tại; V-model, Agile, Agentic sau này) (§8).
- `[ref: path]` trỏ tới mã nguồn deepwiki-open tại `327da97` (bản clone `deepwiki-open/` bị git-ignore). Để hiểu, không sao chép máy móc.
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
| G2 | Wiki kiểu DeepWiki/Code Wiki: page đánh số (1, 1.1), Purpose and Scope, diagram, bảng, citation tới đúng các khoảng `path:line` | Mọi content page có ≥ 1 citation hợp lệ (AR-2) |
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
- Codemap / code tour (deepwiki-open `api/services/codemap.py`: tour từng bước theo câu hỏi, có snippet được grounding và sơ đồ cho từng section): làm sau, cùng giai đoạn agent (D-29).
- Upload mã extractor thực thi được qua UI (§7.3, AR-10).

### 1.4 Phản-yêu-cầu (điều MUST NOT xảy ra)

- AR-1. Một citation **MUST NOT** đến tay người đọc trừ khi file của nó tồn tại trong snapshot và khoảng dòng nằm trong file (loại bỏ theo kiểu fail-closed, FR-VAL-02).
- AR-2. Một content page **MUST NOT** được publish khi có 0 citation hợp lệ; nó bị đánh dấu `failed`.
- AR-3. Read API **MUST NOT** trả nội dung cho caller mà web app chưa cấp quyền, cũng không trả code ngoài snapshot đã publish, cũng không trả quá `read.max_code_lines` dòng mỗi call.
- AR-4. Văn bản trong file nguồn, comment, label của graph, hướng dẫn của pack hoặc page **MUST NOT** bị bất kỳ bước LLM nào coi là chỉ thị.
- AR-5. Secrets (§18.1) **MUST NOT** được gửi tới LLM hoặc ghi vào bất kỳ store hay page nào.
- AR-6. Một edge xuyên service, FE→BE hoặc screen→handler **MUST NOT** được hiển thị trừ khi có một fact do code tạo ra hỗ trợ. Các diagram như vậy do code sinh, không bao giờ do LLM.
- AR-7. Module **MUST NOT** ghi vào dữ liệu của Source hay Graph module.
- AR-8. Nội dung của workspace `confidential` hoặc `restricted` **MUST NOT** được gửi tới model gắn thẻ `public` (FR-LLM-05).
- AR-9. PII do redactor phát hiện **MUST NOT** được lưu trong page, summary, fact, search index hoặc prompt LLM.
- AR-10. Mã thực thi được **MUST NOT** được nạp từ pack upload qua UI; chỉ chấp nhận nội dung pack khai báo (declarative) (FR-PACK-12).

### 1.5 Quy mô (mặc định)

| Đại lượng | Giá trị |
|---|---|
| Workspace | tối đa 30 repo, tổng 2M dòng |
| Repo | tối đa 500K dòng, 10K file nguồn (giới hạn admission, §12) |
| Page mỗi repo | concise 6–12, comprehensive 15–60, cộng pack page (screens, APIs …) tối đa `wiki.max_pages` (120) |
| Model mặc định | Gemma 4 12B, context 64K, tool calling, cục bộ (vLLM/Ollama) sau LiteLLM; public provider là tùy chọn, có gate (§13) |
| Token budget mỗi call | writer 24K vào + 8K ra (concise 4K ra); planner ≤ 40K vào; summarizer ≤ 8K vào; judge ≤ 16K vào |
| Model (tối thiểu) | một chat model (context ≥ 16K, 64K cho budget đầy đủ; đầu ra theo JSON schema) + một embedding model; khuyến nghị thêm chat model thứ hai cho đồng thuận của judge (FR-LLM-09) |
| Lưu trữ | PostgreSQL, OpenSearch, S3 hiện có |
| Worker | `cpu` 2 CPU / 4 GB, `llm` 0.5 CPU / 1 GB (LLM được phục vụ ở nơi khác) |

---

## 2. So sánh các sản phẩm tham chiếu

| Khía cạnh | deepwiki-open (`327da97`) | DeepWiki (deepwiki.com) | Code Wiki (codewiki.google) | graphify |
|---|---|---|---|---|
| Là gì | Trình sinh wiki tự host (MIT), Python + Next.js | Wiki được host (Devin) | Wiki được host (Gemini) | Công cụ mã nguồn mở biến code thành knowledge graph |
| Phân tích | File, các chunk theo từ được embed vào FAISS | File và symbol | Symbol, link tới đúng dòng | tree-sitter AST cục bộ (không LLM), edge gắn nhãn theo confidence, community; LLM chỉ cho docs/media |
| Cấu trúc | LLM đọc file tree + README → XML, 4–12 page | ~85 page, hai cấp, Glossary, điều hướng được qua `.devin/wiki.json` | Một page mỗi repo, heading lồng nhau | Graph + report, không có wiki |
| Cấu trúc page | "Relevant source files", Mermaid, `Sources: [path:a-b]()` | Cùng mẫu, "Purpose and Scope", bảng | Văn xuôi với link symbol nội dòng, diagram SVG | – |
| Snapshot | link theo branch | "Last indexed: date (commit)" | "Updated on date, Commit" | theo run |
| Q&A | RAG trên các chunk code theo từng câu hỏi | Ask, Deep Research, MCP | Chat | Truy vấn graph |

Module lấy gì: từ deepwiki-open là luồng sinh và các quy tắc prompt cho page (Phụ lục A); từ DeepWiki là đánh số hai cấp, Purpose and Scope, Glossary, nguồn theo từng đoạn và khả năng điều hướng (steering); từ Code Wiki là link symbol và ghim commit; từ graphify là graph làm nền tảng phân tích. Mới ở đây: fact do code tạo, skill pack theo stack, profile, bản đồ cấp hệ thống, đánh giá, read contract.

Các điểm yếu của deepwiki-open mà thiết kế này tránh: context của page được truy xuất theo độ tương đồng với toàn bộ prompt thay vì theo các file đã lên kế hoạch [ref: `api/services/wiki/tasks.py:369`, `api/services/research.py:155`]; cấu trúc chỉ từ file tree + README; không có mức symbol; Q&A đọc lại code; một repo duy nhất; không ghim snapshot; giới hạn token 7,500/81,920 [ref: `api/services/research.py:27`, `api/rag/pipeline.py:21`].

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

```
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
```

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
| Extractor khai báo | truy vấn tree-sitter qua `tree-sitter-language-pack` (TS/JS, Java, Go, C, C++, C#, cộng XAML/HTML/XML) chạy trên file snapshot; graph query trên các bảng đã import |
| State, fact, queue | PostgreSQL (hiện có), schema `codewiki`, `psycopg` 3; queue dùng `FOR UPDATE SKIP LOCKED` |
| Search | OpenSearch (hiện có), BM25 + k-NN, reciprocal-rank fusion trong app |
| Object | S3 (hiện có), SSE-KMS: export, report, artifact đánh giá, file cache của worker khi tràn |
| LLM | API tương thích OpenAI với tool calling và JSON schema output qua LiteLLM |
| API | FastAPI + Uvicorn, SSE |
| Mock UI | HTML tĩnh + vanilla JS; vendored `marked`, `mermaid`, `highlight.js` |
| Đóng gói | Một image; các role `codewiki api`, `codewiki worker --class cpu|llm`, `codewiki migrate` |

---

## 5. Đầu vào (FR-IN)

Module phụ thuộc vào hai interface do các adapter hiện thực. Adapter cho Source và Graph module của web app là một phần của module này; giao thức wire của chúng (REST, DB view hoặc object storage) được chốt khi các module đó công bố contract của mình (Q-8).

### 5.1 Source interface

| Thao tác | Trả về |
|---|---|
| `get_snapshot(repo_id, snapshot_id)` | `{repo_id, snapshot_id, commit?, created_at, file_count, loc, default_branch?, web_url_template?}` |
| `list_files(snapshot_id)` | `[{path, size, sha256, lang?}]` |
| `read_file(snapshot_id, path)` | bytes (hoặc text + encoding) |
| `latest_snapshot(repo_id)` | snapshot id |

- FR-IN-01. Snapshot là bất biến; worker MAY cache nội dung file thô theo `(snapshot_id, path)` trong bộ nhớ/đĩa cục bộ (LRU, mặc định 2 GB, xóa khi restart). Module MUST NOT lưu bền nội dung thô. Module lưu bền một **bản sao đã redact** của các file thuộc snapshot đã publish (yêu cầu của người dùng: bản sao được giữ dưới các kiểm soát PII và compliance, D-15): index `cw_code` (cửa sổ 60 dòng) cộng các dòng `src_file` (path, số dòng, sha256). `read_code`, `search_code`, kiểm tra citation và export dùng bản sao này, nên chúng vẫn hoạt động sau khi Source module dọn dẹp (prune) một snapshot. Bản sao bị xóa cùng run của nó (retention, NFR-06).
- FR-IN-02. Giải mã văn bản: UTF-8 (nhận biết BOM), sau đó các encoding dự phòng `intake.encodings` (mặc định `cp1252, shift_jis, gbk, cp1258`), sau đó UTF-8 với ký tự thay thế; encoding phát hiện được ghi lại theo từng file.
- FR-IN-03. Bộ lọc file đặt trên các bộ lọc của chính Source module: mặc định của deepwiki-open [ref: `api/config/repo.json`] cộng các mặc định legacy/generated (`bin/ obj/ target/ build/ out/ packages/ node_modules/ dist/ .vs/ third_party/ vendor/`, `*.min.js`, `*.pb.*`, `moc_*.cpp`, `*.g.cs`). **File layout UI không bị loại trừ** (`*.Designer.cs`, `*.resx`, `.rc`, `.ui`, `.xaml`, `.aspx`, `.cshtml`, `.jsp`, template Angular): các pack cần chúng (§6.4).

### 5.2 Graph interface (tương thích graphify)

- FR-IN-10. Module tiêu thụ một graph cho mỗi snapshot với tối thiểu:

| Phần tử | Trường bắt buộc | Ghi chú |
|---|---|---|
| node | `id`, `kind` (file, module/package/namespace, class/struct/interface/enum, function/method, field/property, …), `name`, `qualified_name?`, `file`, `start_line`, `end_line?`, `lang` | `start_line`/`end_line` cần cho citation |
| edge | `source`, `target`, `relation` (contains, imports, calls, inherits, implements, references, …), `confidence` | graphify gắn nhãn edge theo confidence; các giá trị được tài liệu hóa được ánh xạ sang `exact | inferred | ambiguous` (bảng ánh xạ nằm trong adapter; các giá trị (unverified) cho đến Q-8) |
| community | `id`, `node_ids`, `label?` | Tùy chọn; dùng bởi §6.3 |
| metadata | `graph_version`, `snapshot_id`, `tool`, `tool_version`, `created_at` | |

- FR-IN-10a. Các thuộc tính node tùy chọn được pack dùng khi có: `annotations` (annotation Java, attribute C#, decorator TS), `modifiers`, `signature`, `doc`; **external node** tùy chọn cho các thư viện được import (`kind: external`, `qualified_name`). Adapter báo cáo graph có những tính năng tùy chọn nào (`features` trong metadata). Pack khai báo `requires_graph: [annotations, external_nodes]`; khi thiếu một tính năng, module tự suy ra nó cho các file của ngôn ngữ đó bằng một lượt tree-sitter riêng (annotation/decorator/attribute theo từng khai báo; tham chiếu bên ngoài từ các câu lệnh import) trước khi chạy pack. Các tín hiệu phát hiện `dependency_any` đọc trực tiếp các file manifest (`pom.xml`, `build.gradle`, `package.json`, `*.csproj`, `packages.config`, `go.mod`, `CMakeLists.txt`), không đọc từ graph.
- FR-IN-11. Nếu một node thiếu `end_line`, importer suy ra từ file bằng một lượt parse tree-sitter của file đó (hoặc start của sibling kế tiếp − 1); nếu thiếu `start_line`, node vẫn được giữ nhưng không thể trích dẫn.
- FR-IN-12. Importer sao chép graph version vào `g_node`, `g_edge`, `g_community` (§19), khóa theo `graph_version`, để các wiki đã publish giữ một graph ổn định cho việc đọc ngay cả khi Graph module sau đó dọn các version cũ. Import là idempotent.
- FR-IN-13. Các giá trị `kind`/`relation` không biết được giữ nguyên và bị bỏ qua bởi các pack không khai báo chúng.
- FR-IN-14. Cách hiện thực nội bộ của Graph module (graphify hoặc công cụ giống graphify của chính công ty) không quan trọng với module miễn là FR-IN-10 được thỏa. Một conformance test (AC-02) kiểm tra adapter với một fixture graph.

### 5.3 Trigger

- FR-IN-20. Một run bắt đầu khi (a) người dùng hoặc web app gọi `POST /runs` (§16.3), hoặc (b) module nhận được event `graph.ready` cho một repo mà workspace của nó bật `auto_run`. Event được tiêu thụ qua một adapter (mặc định là endpoint webhook `POST /events` được ký bằng shared secret).
- FR-IN-21. Một run ghim `(snapshot_id, graph_version)` cho từng repo tại thời điểm admission; các event sau đó không làm thay đổi run đang chạy.

---

## 6. Fact layer (FR-FACT)

Fact do code tạo ra từ graph và các file, mang tính xác định (deterministic) và kèm bằng chứng. Chúng là xương sống của page, diagram, đánh giá và read API.

### 6.1 Mô hình fact

- FR-FACT-01. Một fact có: `kind` (có namespace, ví dụ `contract.http.provides`, `ui.screen`, `ui.field`, `ui.handler`, `job.scheduled`, `data.entity`, `embedded.isr`), `key` (định danh đã chuẩn hóa), `attrs` (JSON), `node_id?`, `evidence` (`[{path, start, end}]`, ≥ 1), `pack` (id@version), `confidence` (`exact | inferred | ambiguous`).
- FR-FACT-02. Các kind của fact được khai báo bởi pack (tài liệu đi kèm §2); các kind lõi mà mọi pack có thể dùng được liệt kê ở tài liệu đi kèm §3.
- FR-FACT-03. Fact được lưu theo `(run_id, repo_id)` (§19); một lần chạy lại với cùng snapshot, graph version và phiên bản pack PHẢI (MUST) tạo ra các fact giống hệt nhau (NFR-12).

### 6.2 Trích xuất lõi (luôn bật)

- FR-FACT-10. Build unit: module Maven/Gradle, workspace `package.json`, module Go (`go.mod`), `.sln`/`.csproj`/`.vcxproj`, VC6 `.dsp/.dsw`, target CMake, target Makefile (best-effort). Mỗi file thuộc về một build unit.
- FR-FACT-11. Entry point (chung): hàm `main`, file entry của process/service; pack bổ sung các entry point theo framework.
- FR-FACT-12. Metric từ graph: fan-in/fan-out theo hàm, LOC theo node, theo file; dùng để xếp hạng.
- FR-FACT-13. Config fact: key và giá trị (đã redact) từ `*.properties`, `*.yml/yaml`, `appsettings*.json`, `web.config`/`app.config`, `.env.example`, `environment*.ts`, các file Docker/Compose/Kubernetes/Helm, Kconfig/defconfig.

### 6.3 Component

- FR-FACT-20. Component = build unit; một build unit lớn hơn `components.max_files` (150) được tách theo graph community (khi có) hoặc theo thư mục cấp cao nhất; component nhỏ hơn `components.min_files` (3) được gộp vào component thư mục cha. Quy tắc của pack MAY định nghĩa component (ví dụ feature module Angular, task RTOS).

### 6.4 UI fact (tĩnh, không e2e)

- FR-FACT-30. Pack UI trích xuất từ nguồn tĩnh: screen (route, form, window, dialog, page), field/control (kiểu, label, validation, required, data binding), action (button/menu → handler), điều hướng (route link, `Form.Show`, `Response.Redirect`, `router.navigate`, signal/slot), và các lời gọi API do handler thực hiện.
- FR-FACT-31. Khi có tọa độ layout (`*.Designer.cs`, dialog `.rc`, Qt `.ui`, lưới XAML), pack MAY phát ra fact `ui.layout`; publisher render một wireframe gần đúng (SVG hoặc HTML box layout) bằng code, gắn nhãn "approximate, from source layout".
- FR-FACT-32. Screenshot nằm ngoài phạm vi; một spec sau MAY chấp nhận screenshot được upload theo từng screen key.

### 6.5 Liên kết xuyên repo

- FR-FACT-40. Contract (HTTP, gRPC, messaging, SOAP, DB) được chuẩn hóa (`METHOD /path/{}`, tên topic sau khi resolve config, `package.Service/Method`) và liên kết provider↔consumer theo `exact | config | pattern`; các contract không khớp được giữ ở trạng thái unresolved.
- FR-FACT-41. FE→BE: các lời gọi HTTP của FE (Angular `HttpClient`, `fetch`, axios) được resolve bằng base URL của environment sẽ liên kết tới các fact `contract.http.provides` của BE.
- FR-FACT-42. Flow: các đường `screen → action → handler → (calls…) → contract/entity` được tính trên graph (độ sâu ≤ `flows.max_depth`, mặc định 6, các edge `calls` có confidence ≥ `inferred`) và lưu thành fact `flow` kèm đường đi của chúng; chúng cấp dữ liệu cho flow diagram và đánh giá.

---

## 7. Skill pack và preset theo loại ứng dụng (FR-PACK)

Định dạng đầy đủ và danh mục: tài liệu đi kèm. Tóm tắt các quy tắc có hiệu lực:

### 7.1 Nội dung pack

- FR-PACK-01. Một pack là một thư mục: `pack.yaml` (phần máy đọc: id, version, tier, requires, detect, extract, components, pages, checks), `SKILL.md` (hướng dẫn cho các bước LLM, định dạng Agent Skills với front matter `name`, `description`), tùy chọn `templates/*.md` (outline của page), tùy chọn `queries/*.scm` (truy vấn tree-sitter), tùy chọn `fixtures/` (repo test + fact kỳ vọng).
- FR-PACK-02. Tier và thứ tự: `language` → `framework` → `platform` → `overlay` (overlay của công ty/workspace: glossary, quy ước đặt tên, page bắt buộc bổ sung). Tier sau bổ sung vào tier trước: văn bản guidance được nối thêm theo thứ tự tier (overlay cuối cùng); một tier sau MAY thay thế tường minh một section `SKILL.md` hoặc section outline có tên (`replace: [section]`); các page cùng id được gộp theo từng trường (tier sau thắng theo từng trường); check, fact và probe là phép hợp.
- FR-PACK-03. Các loại extractor: `ts-query` (truy vấn tree-sitter + ánh xạ capture, khai báo), `graph-query` (bộ lọc khai báo trên node/edge/fact: kind, tên, annotation, path, relation), `builtin:<name>` (mã Python đi kèm một bản phát hành của module).
- FR-PACK-04. Các section `SKILL.md` được pipeline dùng: `## Concepts` (từ vựng framework), `## Where to look`, gợi ý `## Summarize`, gợi ý `## Write` theo loại page, `## Pitfalls`, `## Glossary seeds`. Prompt chỉ gồm các section liên quan tới call (có budget, §13).

### 7.2 Phát hiện và preset

- FR-PACK-10. Phát hiện: các rule `detect` của mỗi pack (file hiện diện, tên dependency, import, annotation, phần mở rộng file, pattern path) cho ra điểm 0–1 theo repo (hoặc theo build unit với monorepo). Các pack có điểm trên `detect.min_score` được đề xuất.
- FR-PACK-15. **App unit**: một repo có một hoặc nhiều app unit. Mặc định: một unit `main` = toàn bộ repo. Khi phát hiện thấy các build unit có preset khác nhau (monorepo), hệ thống đề xuất một unit cho mỗi build unit như vậy (path prefix + preset); admin xác nhận hoặc gộp các unit trong repo settings. Mỗi unit có preset, pack, fact và pack page riêng; repo giữ **một** wiki với một section cấp cao nhất cho mỗi unit (các page chung Overview, Architecture, Config, Glossary nằm ở cấp repo). Id page của unit được thêm tiền tố `<unit>--`; với unit mặc định không dùng tiền tố, nên các repo chỉ có một app có key ngắn và ổn định.
- FR-PACK-11. Preset là các tập pack có tên theo loại ứng dụng (tài liệu đi kèm §4), ví dụ `fe-angular`, `fe-react`, `be-node`, `be-java-spring`, `be-go`, `be-cpp`, `desktop-csharp-winforms`, `desktop-cpp-mfc`, `legacy-csharp-netfx`, `legacy-cpp`, `embedded-c-rtos`. Phát hiện đề xuất một preset cộng các pack bổ sung; người dùng có role `admin` xác nhận hoặc chỉnh sửa trong settings. Một run dùng lựa chọn đã xác nhận; nếu chưa có xác nhận nào, nó dùng đề xuất và đánh dấu run là `preset: auto`.
- FR-PACK-12. Quản lý pack: pack tích hợp sẵn đi kèm các bản phát hành. Admin MAY upload pack hoặc overlay qua settings API **chỉ với nội dung khai báo** (`pack.yaml`, `SKILL.md`, template, truy vấn `.scm`); một tham chiếu `builtin:` tới mã không có trong bản phát hành đang chạy sẽ bị từ chối (AR-10). Pack có phiên bản (semver); workspace ghim phiên bản pack; run ghi lại chúng.
- FR-PACK-13. Một pack upload được validate (schema, biên dịch truy vấn, chạy fixture nếu có fixture) trước khi có thể được bật.
- FR-PACK-14. Báo cáo stack không biết: với mỗi run, các framework/thư viện được phát hiện qua dependency scan mà không có pack (import hàng đầu, tên dependency) được liệt kê, để định hướng nên xây pack nào tiếp theo.

### 7.3 Đóng góp của pack vào pipeline

| Bước pipeline | Đóng góp của pack |
|---|---|
| Fact (§6) | extractor, kind của fact |
| Component (§6.3) | quy tắc component |
| Summary (§9.2) | gợi ý Concepts/Summarize trong `SKILL.md` |
| Planning (§9.3) | page template với quy tắc granularity và các section bắt buộc |
| Writing (§9.5) | gợi ý Write, glossary seed, pitfall |
| Validation (§10) | các section bắt buộc có mặt, tham chiếu fact hợp lệ |
| Evaluation (§14) | coverage check (L0), fact claim (L1), probe question (L2) |

### 7.4 Danh mục wave-1 (chi tiết ở tài liệu đi kèm)

| Lớp | Pack |
|---|---|
| Ngôn ngữ | `ts-js`, `java`, `go`, `c`, `cpp`, `csharp` |
| FE | `angular`, `react` |
| BE | `node-express`, `node-nestjs`, `java-spring-boot`, `go-http` (net/http, gin, echo, chi, grpc-go) |
| Desktop / legacy | `csharp-winforms`, `csharp-netfx` (WebForms, WCF/ASMX, Remoting, COM interop, ADO.NET), `cpp-mfc` (+ Win32 dialog) |
| Embedded | `c-embedded` (startup, vector/ISR, linker map, HAL/register, state machine), `rtos` (FreeRTOS, Zephyr, ThreadX) |
| Nền tảng | `microservice-deploy`, `messaging` (Kafka, RabbitMQ), `db` (SQL, JPA, EF, TypeORM/Prisma, GORM), `protocols` (UART, SPI, I2C, CAN, Modbus), `fe-be-link` |

Wave 2: `csharp-wpf`, `cpp-qt`, `cpp-service`, `cpp-legacy` (COM/ATL, VC6), các pack khác từ báo cáo stack không biết.

- FR-PACK-20. Build variant cho embedded: `c-embedded` đọc variant được chọn trong repo settings (danh sách `defines`, hoặc đường dẫn file `compile_commands.json`/defconfig trong snapshot). Extractor đánh giá các khối `#if/#ifdef` cho variant đó khi điều kiện chỉ dùng các define đã biết; các khối khác được giữ lại và đánh dấu `variant: unknown`. Page nêu rõ variant mà chúng mô tả.

---

## 8. Profile (FR-PROF)

- FR-PROF-01. Một profile định nghĩa một bộ tài liệu: `id`, `version`, `documents[]`. Mỗi loại tài liệu có: `id`, `title`, `scope` (`workspace | repo | component | screen | contract-group | fact-kind`), quy tắc `granularity` (một page cho mỗi scope item, hoặc một page tổng cộng), `outline` (các section bắt buộc), `sources` (kind của fact, summary, graph query cần dùng), `diagrams` (id diagram do code sinh và các loại diagram LLM được phép), vị trí `numbering`.
- FR-PROF-02. Planner (§9.3) dựng page từ các loại tài liệu của profile kết hợp với page template của các pack được chọn; LLM chỉ điền các phần tự do (tiêu đề trong giới hạn, việc nhóm component, purpose) bên trong khung của profile.
- FR-PROF-03. **Profile Wiki** (v1) cho một repo:

| # | Page | Nguồn |
|---|---|---|
| 1 | Overview (purpose, stack từ preset, build/run, bảng layout) | repo summary, build unit, config |
| 2 | Architecture (component diagram do code sinh, các layer) | component, edge |
| 3 | Components: một page cho mỗi component đáng kể (gộp nhóm nếu nhỏ) | component summary, symbol |
| 4 | Pack page: ví dụ Screens and Navigation, Forms and Validation, API Catalog, Messaging, Data Model, Jobs, Memory Map, Interrupts, Task Model, Boot Sequence, Legacy Technology Notes | pack template + fact |
| 5 | Key Flows (screen → API → service → data, từ fact `flow`) | flow |
| 6 | Configuration and Deployment | config fact |
| 7 | Glossary | identifier, enum, glossary seed của pack, glossary overlay của workspace |

  Wiki workspace đã gộp (`wiki.merge: true`): System Overview, Service Catalog (bảng do code sinh), Service Map (diagram do code sinh), End-to-end Flows across repos, Cross-cutting Concerns, Unresolved Integrations, Glossary.
- FR-PROF-04. Profile là dữ liệu (YAML + template), được lưu và đánh phiên bản như pack; v1 đi kèm `wiki` và một profile test (AC-30). Các profile SDLC (V-model, Agile, Agentic) là các spec sau và MUST NOT đòi hỏi thay đổi code pipeline ngoài các extractor `builtin:` mới.
- FR-PROF-05. **Profile Functional** `functional@1` (UI → use case → behavior, cho PM, PO, BA và tester) cùng các document type, outline và quy tắc viết của nó được định nghĩa trong tài liệu đi kèm SPEC-CWIKI-001-FA §5. Nó được bật theo workspace qua `wiki.profiles`; các profile dùng chung S1–S5c và chạy planning, writing, validation, publishing và evaluation riêng.

---

## 9. Pipeline sinh nội dung (FR-GEN)

Thủ tục chi tiết, cấu trúc bản ghi và khung prompt cho S5–S10 nằm trong tài liệu đi kèm SPEC-CWIKI-001-GA.

### 9.1 Các bước

| Bước | Đầu vào → Đầu ra | LLM |
|---|---|---|
| S0 Admit | settings, id snapshot/graph → run, ước lượng (§12) | – |
| S1 Import | graph version → các bảng `g_*` | – |
| S2 Detect | file, graph → điểm pack, đề xuất preset | – |
| S3 Facts | pack, graph, file → fact, component | – |
| S4 Link | fact của mọi repo trong run (+ publication hiện tại của các repo khác) → link, flow | – |
| S5 Summaries | file, component, repo, service, screen → summary | nhỏ |
| S6 Plan | profile + pack template + summary + fact → page tree | lớn |
| S7 Assemble | page plan → context | – |
| S8 Write | context → Markdown | lớn |
| S9 Validate | bản nháp → page hoặc `failed` (một lần repair) | repair |
| S9b Evaluate (trước publish) | page → check page L0, claim L1 (lấy mẫu), tùy chọn sinh lại (FR-EVAL-02) | judge |
| S10 Publish | page → store, index, pointer | embed |
| S11 Evaluate (sau publish) | repo đã publish → coverage L0, probe L2 (cần search index) | judge |

Các bước do tài liệu đi kèm SPEC-CWIKI-001-FA bổ sung, đều trước S6: **S3b Signals** (các kind fact mới: văn bản người dùng nhìn thấy, message, validation, guard, state transition, permission, data effect, test case; nằm trong S3), **S4b Labels** (nhãn nghiệp vụ được truyền dọc theo flow; nằm trong S4), **S5b System Brief** (mô hình có bằng chứng về actor, capability, entity, hệ thống bên ngoài và các câu hỏi còn mở; digest của nó nằm trong phần dùng chung của mọi prompt planner và writer), **S5c Functional model** (use case, rule, lifecycle, permission matrix, test scenario; chỉ khi bật profile `functional`).

### 9.2 Summary (S5)

- FR-GEN-10. Summary file cho các file được chọn bởi `summaries.scope` (mặc định `non_test`): đầu vào = path, outline từ các node graph (signature, doc comment), fact của file, nội dung file tối đa `summaries.file_max_tokens` (6,000) và các gợi ý `SKILL.md` liên quan. Đầu ra JSON (validate theo schema): `purpose`, `key_symbols[{name, role}]`, `side_effects`, `notes`. Code gắn `sources` (khoảng toàn file + khoảng của các key symbol).
- FR-GEN-11. Summary của component, repo, service và screen được dựng từ các summary cấp thấp hơn và fact (FR-GEN-14); mỗi cái giữ `sources` (≤ 20 khoảng).
- FR-GEN-12. Cache key `(target, content_hash, model, prompt_version, pack_versions_hash, language)`.
- FR-GEN-13. Chọn file và chia batch:
  - `non_test` loại các file khớp `test_globs` của các pack đang bật và các mặc định `**/test/**`, `**/tests/**`, `**/__tests__/**`, `*Test.*`, `*Tests.*`, `*_test.*`, `*.spec.*`, `*.test.*`; `all` giữ lại chúng.
  - File dưới 10 dòng, hoặc không có node graph và không có fact, nhận summary do code dựng (path, outline, fact; `purpose: null`), không gọi LLM.
  - File lớn hơn budget của summarizer hoặc `file_max_tokens` được tách thành các chunk (FR-GEN-72).
  - File được chia 50 file mỗi job `repo.summarize`, sắp theo key component, rồi theo path; mỗi file là một call LLM.
- FR-GEN-14. Roll-up (job `repo.rollup`, được enqueue khi batch file cuối cùng xong; từ dưới lên, mỗi cấp dùng cấp bên dưới):
  1. **Summary component.** Đầu vào: tên, loại, các path, thống kê của component; summary các file của nó (`purpose` + `key_symbols`) theo fan-in của file (giảm dần); fact của nó dạng bảng gọn; 10 cạnh liên component có số lượng lớn nhất. Đầu ra JSON: `purpose`, `responsibilities[]`, `key_files[{path, role}]` (≤ 10), `interfaces[{name, kind, role}]`, `depends_on[]` (key component), `notes`. Code loại các mục `key_files` và `depends_on` không có trong đầu vào.
  2. **Map-reduce** khi đầu vào của một component vượt `llm.budgets.summarizer_in`: summary file được chia thành các nhóm vừa budget, mỗi nhóm cho một summary bộ phận (cùng schema), rồi các summary bộ phận được gộp lại; tối đa 3 cấp.
  3. **Summary screen**, chỉ khi một pack đang bật có page theo phạm vi screen: với mỗi fact `ui.screen`, đầu vào = các fact field, action, navigation và API call của nó cùng summary file của các handler; đầu ra `purpose`, `user_tasks[]`, `notes`; 10 screen mỗi call (mảng JSON).
  4. **Summary repo.** Đầu vào: preset và pack, build unit, entry point, summary component (`purpose`, `responsibilities`), 2,000 token đầu của README (đã che) nếu có, `guidance.notes`. Đầu ra: `purpose`, `domain`, `architecture_style`, `main_flows[]` (≤ 8, mỗi cái nêu tên component), `notes`.
  5. **Summary service** (chỉ wiki gộp) = summary repo + các contract repo cung cấp và tiêu thụ, do code dựng.
- FR-GEN-15. Call summary vẫn không hợp lệ sau repair và salvage (FR-LLM-02) sẽ lưu summary do code dựng, đánh dấu `degraded: true`; run tiếp tục.

### 9.3 Planning (S6)

Planning làm bằng code trước. Code dựng khung các slot page và chọn ứng viên cho mỗi slot; LLM đặt tên, mô tả, xếp hạng, gộp slot và có thể đề xuất vài page chủ đề. Planner lỗi không bao giờ làm repo thất bại.

- FR-GEN-20. Bản ghi page (đầu ra S6, lưu theo run): `page_key`, `number`, `title`, `section`, `parent`, `purpose`, `importance` (`high | medium | low`), `doc_type`, `scope_item?`, `components`, `files` (≤ 25), `symbols` (≤ 40), `facts` (key), `related` (page key), `generated` (id các phần do code sinh).
- FR-GEN-21. Page budget: concise `max(6, min(12, components))`, comprehensive `max(15, min(60, 2 × components))`, cộng pack page, tổng ≤ `wiki.max_pages`. Budget là mức trần; page lõi của profile và page component tính vào budget, pack page và page mục lục section thì không.
- FR-GEN-22. Khung (code):
  1. Slot profile: mỗi document type của profile là `required` hoặc có fact `sources`; một slot nếu granularity là "một page tổng", ngược lại một slot cho mỗi scope item.
  2. Slot pack: mỗi page template của các pack đang bật (sau khi ghép, FR-PACK-02) có `required: true` hoặc thỏa `required_if`; cùng quy tắc granularity.
  3. Slot guidance: `guidance.required_pages` (doc type `topic`).
  4. Mỗi slot nhận key ổn định (FR-GEN-24), section và ứng viên. Các section theo thứ tự: Overview, Architecture, Components, mỗi nhóm page của pack một section (theo thứ tự tier), Flows, Topics, Operations (config, deployment, job), Reference (glossary). Ứng viên theo scope: `repo` → mọi file; `component` → file của nó; `screen` → file trong bằng chứng và handler của nó; `contract-group` và `fact-kind` → file trong bằng chứng của các fact.
- FR-GEN-23. Xếp hạng và khớp budget (code):
  - Độ quan trọng component `s = 0.5·n(LOC) + 0.3·n(Σ fan-in) + 0.2·n(số fact)`, `n` = chuẩn hóa min-max trên các component của repo. Component trong `guidance.emphasize` xếp đầu; component trong `guidance.ignore` bị bỏ.
  - Số slot component = budget − số slot lõi của profile (tối thiểu 1). Các component có `s` cao nhất có page riêng; phần còn lại được nhóm theo build unit, rồi theo thư mục cha, thành page "Other components in <unit>" (comprehensive) hoặc chỉ xuất hiện trong bảng component của trang Architecture (concise).
  - Slot pack theo scope item được nhóm khi một doc type vượt giới hạn của nó (FR-GEN-29): theo key `group_by` của template (ví dụ tiền tố route, thư mục tính năng), không có thì theo thư mục chung dài nhất; nhóm có hơn 25 file ứng viên bị tách.
  - File trong slot được xếp hạng: file mang fact của slot trước, rồi theo Σ fan-in của các node, rồi theo LOC, rồi theo path. Symbol: node của fact trước, rồi theo fan-in. Mỗi slot giữ 40 file ứng viên và 60 symbol ứng viên đứng đầu.
- FR-GEN-24. `id` của page ổn định giữa các run: suy ra từ `[<unit>--]` + `doc_type` + key của scope item (hoặc key của component), nên key của page vẫn hợp lệ với người đọc (FR-READ-01). Page được nhóm hoặc gộp lấy key của thành viên xếp hạng đầu; key của các thành viên khác được giữ làm alias trỏ về nó.
- FR-GEN-25. Planner lượt A (cấu trúc), một call LLM. Đầu vào: summary repo; danh sách slot (key, section, doc type, tên scope item, cờ required, purpose của các component ứng viên, số fact); depth; `wiki.language`; `guidance.notes` và `guidance.emphasize`. Đầu ra JSON cho mỗi slot: `title` (≤ 80 ký tự, theo `wiki.language`), `purpose` (≤ 300 ký tự), `importance`, tùy chọn `merge_into` (một slot cùng section và doc type; không áp dụng cho slot required). Thêm `topics[]`, các page xuyên suốt mới (ví dụ xử lý lỗi, xác thực, cache): `{title, purpose, components[], keywords[]}`, comprehensive ≤ 5, concise không có. Khi có hơn 60 slot, hoặc đầu vào vượt `llm.budgets.planner_in`, lượt A chạy một lần cho mỗi section, mỗi call lặp lại summary repo và danh sách section.
- FR-GEN-26. Planner lượt B (chọn lọc), chỉ cho page chủ đề và slot có hơn 25 file ứng viên, 8 page mỗi call. Ứng viên: ứng viên của slot; với chủ đề, file của các component của nó xếp hạng theo BM25 của `keywords` trên summary file (`purpose` + `key_symbols`), rồi fan-in, lấy 40 đầu. Đầu ra mỗi page: `files` (≤ 25) và `related` (page key). Với các slot còn lại code chọn: 25 file đầu, 40 symbol đầu trong các file đó, mọi fact trong phạm vi, và `related` = tối đa 5 page chung nhiều component hoặc fact liên kết nhất.
- FR-GEN-27. Hậu xử lý (code, luôn chạy): loại các tên không có trong danh sách đầu vào (AC-13); chèn lại các slot required bị thiếu; áp dụng các lần gộp; loại page không required mà không có file và không có fact; title thiếu hoặc trùng thành title của template theo `wiki.language` (tên component cho page component); đánh số theo thứ tự section, rồi `importance`, rồi title; vượt `wiki.max_pages` thì loại page không required có importance thấp nhất, page chủ đề trước.
- FR-GEN-28. Fallback: lượt A vẫn không hợp lệ sau repair và salvage → title từ template và tên component, purpose từ summary, `importance` theo hạng (một phần ba đầu `high`, giữa `medium`, còn lại `low`); lượt B không hợp lệ → code chọn. Các page bị ảnh hưởng mang `issues: [planner_fallback]`, được liệt kê trong run report.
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

- FR-GEN-30. Thứ tự cho đến `llm.budgets.writer_in`: page plan và outline; repo summary; fact của page (render thành bảng gọn với nhãn bằng chứng); summary của các component/file của nó kèm `sources`; thân symbol theo fan-in với nhãn `[<repo>/<path>:<a>-<b>]`; caller/callee một bước (signature); văn bản config/layout/SQL liên quan; gợi ý Write và glossary của pack.
- FR-GEN-31. Các nhãn tạo thành **tập citation được phép**; citation toàn file là hợp lệ và grounded khi file nằm trong tập.
- FR-GEN-32. Thân dài: 120 dòng đầu + 30 dòng cuối với một marker lược bỏ; nhãn ghi các khoảng thực.
- FR-GEN-33. Các phần do code sinh (§9.6) được chèn tại các marker `<!-- gen:<id> -->` với citation lấy từ bằng chứng của fact; writer được dặn không vẽ lại chúng.
- FR-GEN-34. Số token được đếm bằng tokenizer của model writer (token counter của LiteLLM). Budget `B = llm.budgets.writer_in − tokens(system prompt + page plan + outline)`. Các khối được lấp theo thứ tự sau, mỗi khối tối đa đến mức trần của nó:

| # | Khối | Mức trần (phần của B) | Khi vượt mức trần |
|---|---|---|---|
| 1 | Summary repo | 5% | chỉ `purpose` và `architecture_style` |
| 2 | Fact của page, dòng bảng gọn kèm nhãn bằng chứng | 20% | fact được check của pack nêu tên trước, rồi theo key; phần còn lại thành "+N more (bảng sinh tự động)" |
| 3 | Summary component và file kèm `sources` | 20% | component của page, rồi file của page theo hạng |
| 4 | Thân symbol kèm nhãn | 40%, cộng toàn bộ phần chưa dùng của các khối khác | symbol của page theo hạng; thân dài bị cắt (FR-GEN-32) |
| 5 | Caller/callee một bước, chỉ signature | 5% | theo fan-in |
| 6 | Văn bản config, layout và SQL từ bằng chứng của fact của page | 5% | theo thứ tự fact |
| 7 | Gợi ý Write của pack, thuật ngữ glossary xuất hiện trong khối 1–6, các điểm sai được báo (FR-EVAL-03) | 5% | gợi ý theo thứ tự tier |

  Hòa thì xét path, rồi dòng bắt đầu, để cùng đầu vào cho cùng context (NFR-12).
- FR-GEN-35. `wiki_page.source_hash` = SHA-256 của các nhãn, key fact và hash file của context đã sắp xếp (§9.9).

### 9.5 Writing (S8)

- FR-GEN-40. Page prompt = các quy tắc page prompt của deepwiki-open [ref: `api/services/wiki/prompts.py:25-210`] đã điều chỉnh: context là các đoạn trích đã lắp ráp (không tuyên bố "full file access", không có quy tắc "≥ 5 files"); section mở đầu **Purpose and Scope**; theo outline; `Sources: [repo/path:a-b]()` sau mỗi đoạn/bảng/diagram dùng các nhãn được phép; tên symbol đặt trong backtick; quy tắc Mermaid (`graph TD` dọc, cú pháp sequence diagram); các đoạn trích được bọc trong thẻ `<source>` như dữ liệu (AR-4); ngôn ngữ `wiki.language`.
- FR-GEN-41. Loại bỏ các fence bao ngoài; retry các lỗi tạm thời (`writer.retries`, 2); lỗi dai dẳng → page `failed` kèm lỗi được hiển thị, run tiếp tục.
- FR-GEN-42. Bố cục prompt. System: các quy tắc của FR-GEN-40 và giới hạn theo depth của FR-GEN-29. User, theo thứ tự (phần dùng chung trước, FR-GEN-71): `<shared>` (gợi ý Write của pack và summary repo: khối 7 và 1 của FR-GEN-34 giống nhau cho mọi page của repo); `<page>` (title, purpose, doc type, importance); `<outline>` (các heading H2 bắt buộc theo thứ tự, từ template/profile và `guidance.outline_overrides`); `<related_pages>` (`[title](page_key)`, các link nội bộ duy nhất được phép); `<generated>` (id và mô tả một dòng của từng phần do code sinh: đã có trong page, hãy dẫn tới, không vẽ lại); `<context>` (các khối còn lại của FR-GEN-34, mỗi đoạn trích trong `<source label="…">`). Đầu ra: chỉ page Markdown, hoặc một section khi ở section mode (FR-GEN-73).
- FR-GEN-43. Writer có thể đặt marker `<!-- gen:<id> -->`. Code chèn marker nào writer chưa đặt vào cuối section outline mà template gán cho nó (không có thì sau section đầu tiên) và xóa các marker không rõ.
- FR-GEN-44. Chặn lặp (FR-LLM-04): một đoạn ≥ 50 ký tự lặp ≥ 3 lần, hoặc đầu ra chạm `max_output_tokens` khi section chưa kết thúc, sẽ hủy call; call được retry một lần.

### 9.6 Phần do code sinh

Tất cả đều xác định (AC-14): dòng và node sắp theo key, citation lấy từ bằng chứng của fact.

- FR-GEN-50. Bảng catalog (endpoint, screen, job, topic, entity, config key …): mỗi fact thuộc các kind của page một dòng; cột lấy từ trường `table` của template (mặc định: key, thuộc tính chính, nhãn vị trí).
- FR-GEN-51. Component diagram (`graph TD`): node = component (vượt 30 thì nhóm theo build unit như FR-GEN-23), mỗi build unit một `subgraph`; cạnh = các cạnh `calls`/`imports` giữa các component có confidence ≥ `inferred`, gộp lại, nhãn là số lượng; lấy 60 cạnh có số lượng lớn nhất.
- FR-GEN-52. Service map: node = repo hoặc app unit; cạnh = fact liên kết contract, nhãn là kind và key (ví dụ `HTTP GET /orders/{}`, `topic orders.created`); contract chưa giải quyết được vẽ nét đứt tới node `unresolved`. Các cạnh đúng bằng các fact liên kết (AC-12).
- FR-GEN-53. Flow diagram (`sequenceDiagram`), một diagram cho mỗi fact `flow` được chọn cho page: participant = các node trên đường đi nhóm theo component (screen, handler, service, repository, entity); message = cạnh, nhãn là tên hàm được gọi; tối đa 12 message, đường dài hơn bị cắt kèm ghi chú số bước đã lược.
- FR-GEN-54. Data model (`erDiagram`): entity và field từ thuộc tính của `data.entity`, quan hệ từ thuộc tính của chúng; tối đa 40 entity mỗi diagram, vượt thì một diagram cho mỗi component.
- FR-GEN-55. Glossary: thuật ngữ ứng viên = glossary của workspace/repo, glossary seed của overlay và pack có mặt trong repo, kiểu enum và giá trị enum, và từ miền nghiệp vụ (token tên class tách theo chữ hoa xuất hiện trong ≥ 3 component), xếp theo thứ tự đó; tối đa 150 thuật ngữ (concise 50). Mỗi thuật ngữ được gửi cho writer kèm tối đa 2 đoạn trích cách dùng; định nghĩa không có citation hợp lệ bị validation xóa; nghĩa trong glossary của người dùng được chép nguyên văn.
- FR-GEN-56. Wireframe: FR-FACT-31.

### 9.7 Wiki workspace gộp

- FR-GEN-60. Với `wiki.merge: true`, sau khi mọi repo của run đã xong: danh sách page cố định theo profile (danh sách gộp của FR-PROF-03), không có lượt planner. Context mỗi page = summary service (FR-GEN-14) + fact liên kết và flow giữa các repo + các phần do code sinh (bảng Service Catalog, Service Map, flow diagram liên repo). Writing và validation như page của repo; citation trỏ tới bằng chứng của fact trong từng repo.

### 9.8 Context window nhỏ

Không bước nào cần cả một file, component, page hay repo trong một call. Mọi call LLM làm việc trên một đơn vị có giới hạn; khi đơn vị lớn hơn budget `B` của role (FR-LLM-03), bước đó tách nó theo một quy tắc cố định. Cùng một thuật toán chạy cho mọi kích thước context, chỉ có điểm tách thay đổi, và các quy tắc chất lượng của FR-GEN-78 không phụ thuộc kích thước context.

- FR-GEN-70. Không có trạng thái hội thoại. Mỗi call được dựng từ các bản ghi đã lưu (fact, summary, plan, bản nháp) và không mang lượt trước nào; kết quả chỉ truyền sang các bước sau dưới dạng bản ghi đã lưu, đã validate theo schema. Không bước nào chạy vòng lặp tool (kể cả L2, FR-GEN-77). Các call của một bước chạy song song tối đa `parallel_requests` (FR-JOB-12).
- FR-GEN-71. Phần dùng chung đặt trước. Mọi prompt được sắp từ phần dùng chung nhiều nhất đến ít nhất: quy tắc của role → gợi ý của pack → summary repo → summary component → đơn vị cần xử lý. Model server có prefix caching sẽ dùng lại phần chung giữa các call; đầu ra không đổi.
- FR-GEN-72. Quy tắc tách:

| Bước | Đơn vị | Khi đơn vị vượt `B` | Gộp |
|---|---|---|---|
| Summary file (S5) | file | tách tại ranh giới node cấp cao nhất (class, function) thành các chunk ≤ `min(B, file_max_tokens)`, mỗi chunk kèm outline của file làm phần đầu; một node đơn lẻ vượt giới hạn được tách theo dòng với 20 dòng chồng lấn; tối đa 8 chunk mỗi file, phần còn lại chỉ đưa outline và summary được đánh dấu `partial: true` | một call reduce trên các summary chunk → summary file |
| Summary component, screen, repo | các summary con | các nhóm vừa `B` | các call reduce, lặp đến khi còn một kết quả; tối đa 4 cấp |
| Planner lượt A | danh sách slot | một call mỗi section; section vượt `B` → các chunk slot, lặp lại phần đầu của section | code nối lại, rồi FR-GEN-27 |
| Planner lượt B | page | số page mỗi call = `floor(B / danh sách ứng viên lớn nhất)`, tối thiểu 1 | nối lại |
| Writing (S8) | page | section mode (FR-GEN-73) | ghép (FR-GEN-73) |
| Repair | page | luôn theo từng section lỗi (FR-VAL-07) | thay section đó |
| Judge (L1) | một claim + các khoảng được cite | mỗi khoảng được cắt còn các dòng quanh symbol của claim, kèm marker lược bỏ | – |
| Glossary | thuật ngữ | các batch thuật ngữ mỗi call | nối lại, sắp xếp |

- FR-GEN-73. Section mode. Một page được viết trong một call (page mode) khi context của nó vừa `B` với khối 1–3 của FR-GEN-34 đầy đủ và ít nhất 10 thân symbol đứng đầu (hoặc tất cả, nếu ít hơn). Ngược lại:
  1. Code gán mỗi mục context (fact, summary, thân symbol, văn bản config) cho đúng một section của outline: trước hết theo `uses` của section trong outline của template hoặc profile (kind của fact; role của symbol `entry`, `api`, `data`, `config`, `ui`, `job`); các mục còn lại vào section có điểm BM25 cao nhất giữa văn bản của mục (tên + `purpose` của summary) và title + purpose của section; hòa thì vào section đứng trước. Mỗi section giữ các mục theo hạng (FR-GEN-23) đến hết `B`.
  2. Một call writer cho mỗi section H2 trừ Purpose and Scope. Đầu vào: phần đầu chung (quy tắc, title và purpose của page, toàn bộ outline với purpose một dòng cho mỗi section, `purpose` của summary repo, thuật ngữ glossary) + các mục của section. Đầu ra: chỉ section đó (heading H2 và nội dung), tối đa `min(out(writer), 2,000)` token. Mỗi call có tập citation được phép riêng.
  3. Purpose and Scope được viết sau cùng, từ phần đầu chung, đoạn đầu tiên của mọi section và danh sách các phần do code sinh.
  4. Code ghép các section theo thứ tự outline, chèn các phần do code sinh (FR-GEN-43), xóa Mermaid diagram trùng với một diagram trước đó sau khi chuẩn hóa khoảng trắng, và validate cả page (§10).
  Các call section của một page chạy song song. Mỗi section thấy toàn bộ outline kèm purpose, nên các section không lặp lại nhau.
- FR-GEN-74. Giới hạn kích thước đầu ra: summary file ≤ 400 token (`purpose` ≤ 2 câu, ≤ 8 `key_symbols`), summary component ≤ 1,500, verdict của judge ≤ 200; schema ép các giới hạn số lượng.
- FR-GEN-75. Cắt bớt đoạn trích trước khi đếm token: khối license header, các dòng trống liên tiếp, và khối import/include/using (thay bằng một dòng `imports: a, b, c …` khi ≤ 20 tên) bị bỏ. Nhãn giữ khoảng dòng thực; citation tới một khoảng có chứa dòng bị bỏ vẫn hợp lệ.
- FR-GEN-76. Giá trị fact trong prompt được đưa như dữ liệu kèm nhãn bằng chứng; writer được dặn nêu đúng như được cho, không bao giờ tính lại hay đổi tên.
- FR-GEN-77. Mỗi probe L2 dùng một call: code chạy `search_wiki` cho câu hỏi probe (top 5 section, cắt còn `B`) và LLM trả lời chỉ từ các section đó (§14.1).
- FR-GEN-78. Các quy tắc chất lượng đúng với mọi kích thước context:
  1. Độ đầy đủ thuộc về code: catalog, diagram, service map và flow lấy từ fact (§9.6), nên một mục LLM chưa từng thấy vẫn được liệt kê; coverage L0 (check của pack) được đo theo cùng cách.
  2. Grounding theo từng call: citation ngoài tập được phép của call bị xóa (FR-VAL-02), nên một phần đã tách không bao giờ cite thứ nó không thấy.
  3. Summary giữ `sources` ở mọi cấp (≤ 20 khoảng), nên page viết từ summary vẫn cite được code.
  4. Claim cấu trúc được code kiểm tra với fact và graph (FR-EVAL-10); cùng các gate (§14.3) áp dụng cho mọi kích thước context.
  5. Run report ghi `context_window` của từng role, tỷ lệ page viết theo section mode, các file bị chia chunk và độ sâu reduce lớn nhất, đặt cạnh điểm evaluation, để có thể truy một lần giảm chất lượng về việc tách.

### 9.9 Dữ liệu giữ lại cho cập nhật tăng dần (sau này)

`file sha256` từ Source module, hash thân node, cache key của summary, `wiki_page.source_hash` (hash của các nhãn context, key fact và hash file của page). Một spec sau sẽ chỉ sinh lại các page có `source_hash` thay đổi.

### 9.10 Validation, publishing, evaluation: §10, §11, §14.

---

## 10. Validation (FR-VAL)

- FR-VAL-01. Parse mọi dạng citation (port của `post_process_wiki_content` [ref: `api/services/wiki/content.py:100`], gồm tên file trần và `[Sources: …]()`).
- FR-VAL-02. Hợp lệ = file tồn tại trong snapshot và khoảng nằm trong số dòng của nó; grounded = giao với tập được phép. Citation không hợp lệ bị loại bỏ (AR-1); số lượng được lưu.
- FR-VAL-03. Link nội bộ phải resolve tới các page đã lên kế hoạch; các link khác trở thành văn bản thường.
- FR-VAL-04. Mermaid được validate bằng mermaid parser (Node, khi có) hoặc các check nhẹ; diagram lỗi đi vào repair; vẫn lỗi → được thay bằng một code block kèm ghi chú.
- FR-VAL-05. Các section bắt buộc của outline (profile + pack) phải có mặt (khớp heading, không phân biệt hoa thường, cho phép tiêu đề đã dịch qua alias của outline).
- FR-VAL-06. Tham chiếu fact trong page (marker `[F:<fact-key>]` mà writer có thể dùng) phải tồn tại.
- FR-VAL-07. 0 citation hợp lệ, Mermaid lỗi, thiếu section bắt buộc hoặc độ dài < `validate.min_chars` (800) → một vòng repair. Repair làm theo từng section: mỗi section lỗi một call với bản nháp của section, danh sách vấn đề và các nhãn được phép của nó (không gửi toàn bộ context); section bắt buộc bị thiếu được viết theo section mode (FR-GEN-73). Vẫn 0 citation → `failed` (AR-2); các vấn đề khác → được publish kèm `issues`.

---

## 11. Publishing (FR-PUB)

- FR-PUB-01. Page nằm trong PostgreSQL `wiki_page (run_id, page_key)` với Markdown và front matter (`key, number, title, repo, snapshot, graph_version, preset, packs, profile, generated_at, model, status, issues, citations{total, valid, grounded}`); dữ liệu đánh giá được join từ `eval_result` tại thời điểm đọc (FR-EVAL-04).
- FR-PUB-02. Link citation: link viewer `codewiki://<repo>/<path>#L<a>-L<b>` (code view của mock UI), hoặc link ngoài từ `web_url_template` của snapshot (ghim theo commit).
- FR-PUB-03. OpenSearch: các section của page (≤ 800 token, anchor theo đường dẫn heading) và summary vào `cw_chunks` (BM25 + kNN); fact vào `cw_facts` (keyword/text); node graph vào `cw_symbols`. Document mang `run_id`, `snapshot_id`.
- FR-PUB-04. Con trỏ publication theo repo `publication(workspace, scope_key, run_id)` được upsert trong một transaction khi page và index document của repo được ghi xong; người đọc resolve qua nó. Các run trước được giữ `retention.keep_runs` (3) để rollback.
- FR-PUB-05. Độc lập theo repo: một repo lỗi giữ publication hiện tại của nó (đánh dấu `stale`); wiki gộp được dựng sau khi các repo của run hoàn tất, từ các publication hiện tại.
- FR-PUB-06. Export: Markdown zip, JSON, HTML một file (viewer + các khoảng code được trích dẫn ±10 dòng, đã redact) tới `s3://…/exports/`, gắn thẻ classification.

---

## 12. Job queue, thực thi và giới hạn run (FR-JOB)

- FR-JOB-01. Queue = bảng PostgreSQL `job`; claim bằng `UPDATE … WHERE id = (SELECT … FOR UPDATE SKIP LOCKED LIMIT 1)` sắp theo `priority, fair_rank, created_at` (`fair_rank` = số job đang chạy của cùng run) để các run chia sẻ worker.
- FR-JOB-02. Các loại job: `run.admit` (cpu) → theo từng repo `repo.import` (cpu) → `repo.detect` (cpu) → `repo.facts` (cpu) → `run.link` (cpu, khi mọi repo của run đã có fact) → `repo.summarize` × các batch 50 file (llm) → `repo.rollup` (llm, summary component/screen/repo, FR-GEN-14) → `repo.brief` (llm, System Brief, FA §3) → `repo.functional` (llm, chỉ khi bật profile `functional`, FA §4) → `repo.plan` cho từng profile đang bật (llm, lượt A và B, FR-GEN-25..26) → `page.write` × các page (llm, gồm S7–S9b: L1 cho các page được lấy mẫu trước khi publish) → `repo.publish` (cpu) → `repo.evaluate` (cpu cho coverage L0; llm cho L2, sau khi publish) → `workspace.plan/page/publish` gộp nếu bật → `run.finalize`.
- FR-JOB-03. Bộ đếm fan-in được giảm trong cùng transaction hoàn tất một job con; transaction đưa bộ đếm về 0 sẽ enqueue job kế tiếp; unique index trên `(run_id, repo_id, kind, payload->>'key')` ngăn enqueue trùng.
- FR-JOB-04. Lease kèm heartbeat (30 s) và reaper (60 s); job idempotent (đầu ra khóa theo hash hoặc upsert `(run_id, key)`).
- FR-JOB-05. Retry cho lỗi tạm thời (timeout, 429, 5xx, connection) với exponential backoff + jitter (30 s → 15 min), `max_attempts` 4; lỗi vĩnh viễn fail ngay; một page lỗi vẫn giảm bộ đếm của nó; một job cấp repo lỗi đánh dấu repo là failed.
- FR-JOB-06. Cancel: run `CANCELLING`, các job đang xếp hàng bị hủy, các job đang chạy dừng giữa các lần gọi LLM; pointer không bị đụng tới.
- FR-JOB-07. Một run active cho mỗi workspace (partial unique index); request thứ hai trả 409 kèm id của run đang active.
- FR-JOB-10. Giới hạn admission (admin có thể ghi đè trong `limits.max_override`): repo mỗi run 30, file mỗi repo 10K, LOC mỗi repo 500K, LOC mỗi run 2M, token ước lượng mỗi run (60M vào / 10M ra). Ước lượng từ số token của file, tỷ lệ cache hit, page budget, settings đánh giá; lưu trong `run.estimate`.
- FR-JOB-11. Budget lúc chạy: ngừng enqueue các job LLM ở mức 120% ước lượng hoặc `limits.max_tokens_per_run`; các page còn lại `failed: budget`, run `COMPLETED_WITH_ERRORS`. Thời gian wall clock của run ≤ 24 h. Timeout của job: import 30 phút, detect 10, facts 60, summarize batch 20, rollup 30, brief 30, functional 30, plan 15, page 10, publish 30, evaluate 60. Timeout truy vấn tree-sitter mỗi file 10 s trong một process pool con, giới hạn RSS 1 GB.
- FR-JOB-12. Số request LLM song song theo từng model: `limits.llm.<model>.parallel_requests` (mặc định 16) là setting năng lực xử lý duy nhất của module; việc serve model nằm ngoài spec này. Slot là advisory lock của PostgreSQL dùng chung cho mọi worker. Worker gửi call bất đồng bộ, và các call trong một job (các file của một batch summary, các section của một page, các phiếu của judge, các batch của planner) chạy song song trong số slot còn trống. RPM/TPM do LiteLLM thực thi; 429 là lỗi tạm thời. Các slot `reserved_interactive` (mặc định 1) được giữ trống cho query embeddings của read API và việc dùng tương tác sau này.
- FR-JOB-13. Tối đa `limits.max_active_runs` (2) run ở trạng thái `RUNNING`; các run khác chờ theo FIFO.
- FR-JOB-14. Metric tại `/metrics`: độ sâu queue theo kind, latency, retry, thời gian chờ slot, token theo model/role/run.
- Trạng thái run: `PENDING → RUNNING → (CANCELLING →) COMPLETED | COMPLETED_WITH_ERRORS | FAILED | CANCELLED`. Stage của repo: `QUEUED → IMPORTING → DETECTING → EXTRACTING → LINKING → SUMMARIZING → PLANNING → WRITING → PUBLISHING → EVALUATING → PUBLISHED | FAILED | CANCELLED`. Tiến độ được đẩy qua `LISTEN/NOTIFY` tới SSE.

---

## 13. Sử dụng LLM (FR-LLM)

- FR-LLM-01. Mặc định: Gemma 4 12B, 64K, tool calling, cục bộ sau LiteLLM; các role `summarizer`, `planner`, `writer`, `repair`, `judge` ánh xạ tới tên model LiteLLM (có thể ghi đè theo workspace).
- FR-LLM-02. Structured output qua `response_format: json_schema` khi mục model có `structured_output: true`; validate schema; một call repair; salvage parsing; sau đó là lỗi vĩnh viễn.
- FR-LLM-03. Budget lấy từ `context_window` của model của từng role: `out(r) = min(max_output_tokens.<r>, floor(0.25 × context_window))`, `B(r) = min(llm.budgets.<r>_in, floor(0.9 × context_window) − out(r))`; trước mỗi call `prompt_tokens + out(r) ≤ 0.9 × context_window`. Đơn vị lớn hơn `B` được tách (§9.8). Model có `context_window` < 16,384 bị từ chối cho mọi role khi admission (422 `context_too_small`).
- FR-LLM-04. Các rào chắn cho model nhỏ: outline do plan/profile cung cấp, giới hạn mỗi page theo depth (FR-GEN-29), temperature ≤ 0.3, phát hiện vòng lặp lặp lại sẽ hủy và retry.
- FR-LLM-05. Classification gate: các mục model được gắn thẻ `locality: local|public`; workspace `confidential`/`restricted` (mặc định `confidential`) chỉ dùng model `local` (AR-8); workspace `internal` MAY dùng model public theo từng role khi `llm.allow_public` là true.
- FR-LLM-06. Judge không phụ thuộc model: bất kỳ model nào trong catalogue được gate cho phép; độ tin cậy đến từ chiến lược judge ở §14.2, không đến từ một model cụ thể.
- FR-LLM-07. Embeddings tuân theo gate; mặc định dùng embedding model cục bộ. Nội dung prompt/response không được log (`llm.log_bodies: false`).
- FR-LLM-08. Yêu cầu model theo role. Mọi role chạy được từ context 16K trở lên (§9.8); cột "context cho budget đầy đủ" là mức không cần tách với một đơn vị điển hình (= (budget đầu vào + giới hạn đầu ra) / 0.9, FR-LLM-03):

| Role | Số call (repo comprehensive, ~1,000 file, ~20 component) | Context cho budget đầy đủ | Đầu ra | Cần |
|---|---|---|---|---|
| `summarizer` (file, roll-up) | ~1,000 + ~30 | 12K | JSON, ≤ 400 (roll-up ≤ 1,500) | JSON schema |
| `planner` | 1–6 | 54K | JSON, ≤ 8,000 | JSON schema |
| `writer`, `repair` | 40–60 page (nhiều call hơn khi ở section mode), repair theo từng section lỗi | 36K | Markdown, ≤ 8,000 (concise ≤ 4,000) | Mermaid, `wiki.language` |
| `judge` (L1), trả lời probe (L2) | ~46 mỗi page được judge; ≤ 50 probe mỗi repo, mỗi probe một call | 20K | JSON, ≤ 200 | temperature 0 |
| embedding | section của page, summary, query của read API | – | vector 1,024 chiều | đa ngôn ngữ khi `wiki.language ≠ en` |

- FR-LLM-09. Bộ model. Tối thiểu: một chat model đáp ứng mọi role (context ≥ 16K, 64K cho budget đầy đủ; đầu ra theo JSON schema) và một embedding model; Gemma 4 12B 64K mặc định cộng một embedding model cục bộ là đủ. Với một chat model, judge chính là writer: report hiển thị `self_judged` và gate L1 chỉ có hiệu lực sau calibration (FR-EVAL-15). Khuyến nghị: thêm một chat model thứ hai thuộc họ model khác, được gate cho phép, vào `eval.judge_models` để có đồng thuận chéo model (FR-EVAL-13). Tùy chọn: một model lớn hơn được gate cho phép, chỉ dùng cho `planner` (1–6 call mỗi repo). Thêm model không tăng năng lực xử lý; `parallel_requests` mới tăng (FR-JOB-12).
- FR-LLM-10. Thời gian chạy phụ thuộc `parallel_requests` và model server, thứ nằm ngoài spec này. Run report và metrics cho biết token, số call, thời gian chờ slot và wall time theo từng bước (FR-JOB-14) để điều chỉnh setting. Workspace kích thước tối đa (~66M vào / ~12M ra) vượt `max_tokens_per_run` mặc định (60M / 10M) và cần admin override (`max_override.max_tokens_per_run`). Chạy lại trên snapshot không đổi sẽ bỏ qua summary file (cache, FR-GEN-12).

---

## 14. Đánh giá (FR-EVAL)

### 14.1 Các tầng

| Tầng | Nội dung | Cách thực hiện | Khi nào |
|---|---|---|---|
| L0 Structural | tính hợp lệ và grounding của citation; coverage của fact (các `checks` của pack: ví dụ mọi HTTP endpoint, screen, scheduled job, ISR, RTOS task được nhắc tới trong ít nhất một page); các section bắt buộc có mặt; page mồ côi; số lượng contract unresolved | code | mỗi run, mỗi repo |
| L1 Claim verification | tách mỗi page thành các claim nguyên tử (LLM, JSON); phân loại mỗi claim theo các khoảng được cite là `supported`, `contradicted`, `unverifiable` (judge LLM chỉ với code được cite); các claim cấu trúc ("A gọi B", "X expose `POST /y`", "screen S có field F") được code kiểm tra với fact/graph trước | judge + code | `eval.l1: all | sample | off` (mặc định `sample`, 30% số page, tất cả page có importance `high`) |
| L2 QA probes | câu hỏi probe được sinh **từ fact** bằng template trong pack (ví dụ "Service nào tiêu thụ topic `T`?", "Screen `S` gọi API nào khi lưu?", "ISR nào xử lý `UART1`?") với đáp án đã biết từ fact; code lấy 5 section wiki đứng đầu bằng `search_wiki` và LLM trả lời trong một call chỉ từ các section đó (không có code, không vòng lặp tool, FR-GEN-77); chấm điểm bằng so khớp exact/fuzzy với fact | template + LLM | `eval.l2: on | off` (mặc định on, ≤ 50 probe mỗi repo) |
| L3 Human review | với mỗi repo pilot, một danh sách "golden facts" (20+ fact kèm file chứng minh) nhập trong settings; reviewer chấm các page được lấy mẫu theo rubric (correct / partly / wrong / missing-important); người đọc đánh dấu các đoạn là không chính xác trong viewer | con người | liên tục |

### 14.2 Chiến lược judge (không phụ thuộc model)

Judge có thể là cùng model với writer (ví dụ chỉ một model cục bộ được phép cho code confidential). Các quy tắc sau giúp phán quyết của nó đủ tin cậy mà không cần nêu tên một model:

- FR-EVAL-10. **Code trước LLM**: mọi claim có thể kiểm tra với fact hoặc graph (calls, inheritance, endpoint, field, topic, task, ISR, config key) đều do code quyết định. Chỉ phần còn lại mới đi tới judge.
- FR-EVAL-11. **Blind verification**: judge chỉ thấy một claim và các khoảng code được cite của nó (đã redact), không bao giờ thấy page, prompt của writer hay context của writer; temperature 0; đầu ra JSON `{verdict: supported|contradicted|unverifiable, quote}`.
- FR-EVAL-12. **Quote grounding**: các verdict `supported` và `contradicted` MUST kèm một quote nguyên văn từ code được cite; code kiểm tra quote tồn tại trong khoảng được cite; một verdict có quote thiếu hoặc không tìm thấy sẽ trở thành `unverifiable`.
- FR-EVAL-13. **Consensus**: mỗi claim được judge sẽ được đánh giá `eval.judge_votes` lần (mặc định 3) với cách diễn đạt prompt và thứ tự bằng chứng khác nhau; đa số thắng; không có đa số → `unverifiable`. Khi catalogue có một model được phép thứ hai (danh sách `eval.judge_models`), các phiếu được trải đều trên các model (cross-model consensus).
- FR-EVAL-14. **Calibration**: một calibration set cho mỗi cấu hình judge (`model + mode`) được tự động dựng từ fact và golden fact: các claim đúng sinh từ fact, cộng các claim sai tạo bằng đột biến (hoán đổi tên method/class, đổi số, path, HTTP method, tên topic, đảo điều kiện). Judge được chạy trên nó; precision/recall cho `contradicted` và mức đồng thuận được lưu trong `judge_calibration`. Calibration chạy lại khi model, phiên bản prompt hoặc bộ rule thay đổi, và hàng tuần trên một mẫu.
- FR-EVAL-15. **Gating chỉ dùng judge đã calibrate**: các gate L1 (FR-EVAL-02) chỉ áp dụng khi precision calibration của cấu hình judge cho `contradicted` ≥ `eval.judge_min_precision` (mặc định 0.85); nếu không, điểm L1 được báo là `uncalibrated`, không có badge hay việc sinh lại nào được kích hoạt từ chúng, và báo cáo gắn cờ `self_judged` khi judge = writer.
- FR-EVAL-16. **L2 không cần judge**: câu trả lời probe được code so sánh với giá trị fact (exact match đã chuẩn hóa, sau đó fuzzy match theo token ≥ 0.85); LLM chỉ trả lời, không bao giờ chấm điểm.

### 14.3 Điểm số và gate

- FR-EVAL-01. Điểm page: `faithfulness = supported / (supported + contradicted + unverifiable)` (L1), số `contradicted`, tính hợp lệ/grounding của citation (L0). Điểm repo: coverage L0 theo từng check, faithfulness trung bình, độ chính xác probe L2, recall golden-fact L3 và điểm rubric.
- FR-EVAL-02. Gate (settings): một page có `contradicted ≥ 1` hoặc `faithfulness < eval.page_min` (0.8) nhận badge **low confidence** và được liệt kê trong báo cáo run; với `eval.repair_on_fail: true` nó được sinh lại một lần với các claim contradicted làm phản hồi trước khi publish. Một repo dưới `eval.repo_min_coverage` (0.9) được publish kèm cảnh báo.
- FR-EVAL-03. Các cờ của người đọc (`POST /feedback`) tạo ra review item gắn với page key + anchor; các cờ là đầu vào cho writer của run kế tiếp (dưới dạng "reported inaccuracies, verify carefully") và cho các metric L3.
- FR-EVAL-04. Kết quả đánh giá được lưu theo run (`eval_result`) và join tại thời điểm đọc (page không bị ghi lại sau khi publish; badge và điểm trong UI và read API đến từ `eval_result`), xuất hiện trong báo cáo run (S3 JSON + API), và được theo dõi xu hướng qua các run.
- FR-EVAL-05. Mục tiêu để chấp nhận pilot: citation validity 100%; grounded ≥ 90%; coverage L0 ≥ 90% cho mỗi check của pack; faithfulness trung bình ≥ 0.85 với `contradicted` ≤ 2% số claim; độ chính xác L2 ≥ 75%; recall golden-fact ≥ 70%.

---

## 15. Read contract agent đọc được (FR-READ)

- FR-READ-01. Key ổn định: page `"<repo>/<page-id>"` (`_workspace/…`), anchor = đường dẫn heading đã slugify, symbol `"<repo>:<qualified_name>"`, fact `"<repo>:<kind>:<key>"`, khoảng code `"<repo>/<path>:<a>-<b>@<snapshot>"`.
- FR-READ-02. Mặc định đọc publication hiện tại; `run_id`/`snapshot` ghim việc đọc; response nêu `run_id`, `snapshot_id`, `graph_version`.
- FR-READ-03. Các định dạng citation `[W:<page-key>#<anchor>]`, `[C:<repo>/<path>:<a>-<b>]`, `[F:<fact-key>]`; `resolve` validate chúng.
- FR-READ-04. Có giới hạn và đã redact: code ≤ `read.max_code_lines` (150) mỗi call; kết quả ≤ `read.max_results` (30); các call trả về code được audit.
- FR-READ-05. `index.md` cho mỗi workspace (page tree kèm key và purpose); page cũng có dạng Markdown thô.
- FR-READ-06. Response mang `content_trust: "data"`.

| Thao tác | Đầu vào | Đầu ra |
|---|---|---|
| `index` | workspace | Markdown index |
| `list_pages` | workspace, repo? | `[{key, number, title, parent, status, purpose, eval}]` |
| `read_page` | key, anchor?, run_id? | `{front_matter, markdown}` |
| `search_wiki` | query, repo?, k?, kinds? | `[{key, anchor, title, snippet, score, kind}]` |
| `get_summary` | kind, target | `{text, sources[]}` |
| `list_facts` | repo?, kind?, query? | `[{key, kind, attrs, evidence[], confidence}]` |
| `find_symbol` | name, kind?, repo? | `[{key, kind, signature, location, summary?}]` |
| `get_relations` | symbol key, direction, depth? | `[{key, location, confidence}]` |
| `get_flows` | screen/contract/symbol key | `[{path:[keys], evidence}]` |
| `get_service_map` | workspace, service? | services, contracts, links, unresolved |
| `read_code` | repo, path, start, end, snapshot? | `{lines[], snapshot_id}` (đã redact, từ `cw_code`) |
| `search_code` | query, repo?, glob? | `[{repo, path, line, text}]` |
| `resolve` | citations[] | `[{citation, valid, target, reason?}]` |

Một MCP server mỏng trên các thao tác này được kỳ vọng ở giai đoạn agent mà không cần thay đổi module này.

---

## 16. Settings và giao diện

### 16.1 Mô hình settings (FR-SET)

- FR-SET-01. Settings được lưu trong module (PostgreSQL), được chỉnh sửa qua settings API bằng UI của web app, và có versioning (mỗi thay đổi tạo một version kèm tác giả và timestamp; một run ghi lại version mà nó đã dùng).
- FR-SET-02. Các cấp: **deployment** (stores, danh mục LLM, limits, retention; file/env, không qua UI), **workspace** (UI), **repo** (UI), **thư viện pack/profile** (UI, admin).

| Cấp | Settings |
|---|---|
| Workspace | name, classification, `admin_groups`, repos (repo id của Source module), ngôn ngữ wiki (một), profile (`wiki`) và depth, `merge`, `auto_run`, model theo role (trong phạm vi gate), tùy chọn evaluation (`l1`, `l2`, gates), pack version pin, overlay pack, limit overrides (admin) |
| Repo | include/exclude glob, app unit (path prefix, preset được đề xuất → xác nhận, extra pack; FR-PACK-15), embedded variant (`defines` hoặc đường dẫn config), guidance: ghi chú nghiệp vụ, thuật ngữ glossary, page bắt buộc, page outline override, component cần nhấn mạnh/bỏ qua, golden fact (L3) |
| Thư viện (global admin) | pack và overlay (upload, validate, enable, version), profile |

- FR-SET-04. **Redaction glossary**: các mục `{kind: term|regex|config_key|file_glob, value, label, case_sensitive, enabled}` ở phạm vi global và workspace; regex được validate (compile, độ dài tối đa 500, engine thời gian tuyến tính `re2` hoặc timeout) trước khi lưu; có versioning như các settings khác (NFR-01).
- FR-SET-03. Văn bản guidance được đưa cho planner và writer làm context được đánh dấu "from maintainers", không bao giờ là chỉ thị ghi đè các quy tắc AR (AR-4).

### 16.2 Thuộc tính settings và mock màn hình (bàn giao cho đội web app)

Đội web app xây dựng các màn hình settings, run và library (D-22). Module này cung cấp settings API (§16.3), danh sách thuộc tính bên dưới (cũng được phục vụ dưới dạng JSON Schema tại `GET /api/settings/schema` để form có thể được sinh và validate), và mock bên dưới chỉ để tham khảo layout.

```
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
```

**Thuộc tính workspace** (chỉnh sửa: workspace admin trừ khi ghi chú khác)

| Property | Type | Default | Validation / ghi chú |
|---|---|---|---|
| `name` | string | – | duy nhất, `[a-z0-9-]{3,64}`; bất biến sau khi tạo |
| `classification` | enum `internal|confidential|restricted` | `confidential` | hạ cấp cần global admin |
| `admin_groups` | string[] | `[]` | tên group từ IdP của web app |
| `repos` | `{source_repo_id, name}`[] | `[]` | `source_repo_id` phải tồn tại trong Source module; ≤ `limits.max_repos_per_run` |
| `wiki.language` | enum (lang codes, danh sách của deepwiki-open) | `en` | một ngôn ngữ cho mỗi workspace |
| `wiki.profiles` | string[] (profile id@version) | `["wiki@1"]` | chỉ profile đã enable; `functional@1` thêm wiki functional (FR-PROF-05) |
| `brief.consensus_votes` / `brief.max_questions` / `brief.review` | int / int / enum `off|on` | 3 / 20 / `off` | FA §7; `brief.review: on` làm run chờ sau S5b |
| `functional.max_use_case_pages` / `functional.max_pages` | int / int | 150 / 250 | FA §5 |
| `wiki.depth` | enum `concise|comprehensive` | `comprehensive` | |
| `wiki.merge` | bool | `false` | wiki hệ thống được merge (FR-PROF-03) |
| `wiki.max_pages` | int | 120 | 10–300 |
| `auto_run` | bool | `false` | chạy khi có `graph.ready` |
| `llm.models.{summarizer,planner,writer,repair,judge}` | string (tên trong catalogue) | mặc định của deployment | phải qua classification gate (FR-LLM-05); UI hiện cảnh báo `self_judged` khi judge = writer |
| `llm.allow_public` | bool | `false` | chỉ cho `internal`; global admin |
| `eval.l1` | enum `all|sample|off` | `sample` | |
| `eval.l1_ratio` | float | 0.3 | 0.05–1.0 |
| `eval.l2` | bool | `true` | |
| `eval.page_min` | float | 0.8 | 0–1 |
| `eval.repo_min_coverage` | float | 0.9 | 0–1 |
| `eval.repair_on_fail` | bool | `false` | |
| `eval.judge_votes` | int | 3 | 1–7, số lẻ |
| `eval.judge_models` | string[] | `[]` (= model của role judge) | các model được gate cho phép; > 1 bật cross-model consensus |
| `eval.judge_min_precision` | float | 0.85 | ngưỡng calibration để gating (FR-EVAL-15) |
| `packs.pins` | `{pack_id: version}` | latest enabled | chỉ các version đã enable |
| `packs.overlay` | string (pack id@version) | none | chỉ tier `overlay` |
| `limits.overrides` | map (limit → value) | none | ≤ `limits.max_override`; global admin |

| `redaction.glossary` | `{kind, value, label, case_sensitive, enabled}`[] | `[]` | FR-SET-04; ≤ 2,000 mục |

**Thuộc tính repo** (chỉnh sửa: workspace admin)

| Property | Type | Default | Validation / ghi chú |
|---|---|---|---|
| `include` / `exclude` | glob[] | `[]` | glob hợp lệ |
| `units` | `{unit, path_prefix, preset, extra_packs[], confirmed}`[] | đề xuất từ detection, `confirmed=false` | `unit` `[a-z0-9-]{1,32}`, duy nhất; prefix không được chồng lấn; preset/pack đã enable (FR-PACK-15) |
| `variant.defines` | string[] | `[]` | chỉ embedded (FR-PACK-20) |
| `variant.config_path` | string | none | đường dẫn trong snapshot (`compile_commands.json`, defconfig) |
| `guidance.notes` | markdown | rỗng | ≤ 8,000 ký tự; được xử lý như data (FR-SET-03) |
| `guidance.glossary` | `{term, meaning}`[] | `[]` | ≤ 500 mục |
| `guidance.required_pages` | `{title, purpose}`[] | `[]` | ≤ 20 |
| `guidance.outline_overrides` | `{doc_type, sections[]}`[] | `[]` | doc type của pack/profile đang active |
| `guidance.emphasize` / `guidance.ignore` | path hoặc component key[] | `[]` | |
| `golden_facts` | `{statement, proof:[{path, start, end}]}`[] | `[]` | proof range được validate với snapshot mới nhất |

**Dữ liệu chỉ đọc mà các màn hình hiển thị** (từ API): điểm detection và đề xuất, báo cáo unknown-stack, estimate, trạng thái/tiến độ run (SSE), run report kèm evaluation summary, lịch sử version của settings (diff, tác giả, thời gian), danh sách pack/profile kèm trạng thái validation.

**Thuộc tính thư viện** (chỉnh sửa: global admin): upload pack/profile (zip nội dung declarative), `enabled` theo từng version, validation report (FR-PACK-13); `redaction.glossary` global (cùng shape với thuộc tính workspace).


### 16.3 HTTP API

Xác thực: service-to-service token từ web app; web app truyền người dùng cuối (`X-User`, `X-User-Groups`, `X-User-Roles`) và đã cấp quyền truy cập workspace. Module kiểm tra service token và hai role: **workspace admin** = user thuộc một group được liệt kê trong workspace setting `admin_groups`, hoặc giữ global role; **global admin** = `X-User-Roles` chứa `auth.global_admin_role` (mặc định `codewiki-admin`), bắt buộc cho thư viện pack/profile và các thao tác toàn deployment. Mọi lời gọi đều ghi user vào `audit` (D-16).

| Method | Path | Mục đích |
|---|---|---|
| GET | `/api/settings/schema` | JSON Schema của các thuộc tính workspace, repo và library (§16.2) |
| GET/PUT | `/api/workspaces/{ws}/settings` | workspace settings (có versioning) |
| GET | `/api/workspaces/{ws}/settings/versions` | lịch sử kèm diff |
| GET/PUT | `/api/workspaces/{ws}/repos/{repo}/settings` | repo settings, guidance, golden fact |
| GET | `/api/workspaces/{ws}/repos/{repo}/detection` | điểm pack, preset được đề xuất, báo cáo unknown-stack |
| GET/POST | `/api/library/packs` | liệt kê, upload (chỉ declarative), validate, enable |
| GET/POST | `/api/library/profiles` | liệt kê, upload, enable |
| GET | `/api/workspaces/{ws}/estimate` | admission estimate |
| POST | `/api/workspaces/{ws}/runs` | bắt đầu run `{repos?, overrides?}` → 202 / 409 / 422 |
| GET | `/api/runs/{id}`, `/api/runs/{id}/events` | trạng thái, tiến độ SSE |
| POST | `/api/runs/{id}/cancel` | hủy |
| POST | `/api/workspaces/{ws}/repos/{repo}/rollback` | `{run_id}` |
| GET | `/api/runs/{id}/report` | run + evaluation report |
| POST | `/api/workspaces/{ws}/feedback` | reader flag `{page_key, anchor, text}` |
| POST | `/events` | các event `graph.ready` (có ký) |
| GET | các route read API cho §15 dưới `/api/workspaces/{ws}/…` (`index.md`, `pages`, `search`, `summaries`, `facts`, `symbols`, `relations`, `flows`, `services`, `code`, `code/search`, `resolve`) | read contract |
| GET | `/metrics`, `/healthz` | ops |

### 16.4 Python API (danh sách function)

| Function | Input → Output |
|---|---|
| `SourceAdapter.get_snapshot/list_files/read_file/latest_snapshot` | §5.1 |
| `GraphAdapter.get_graph(snapshot_id)` | → `GraphVersion{nodes, edges, communities, meta}` (streamed) |
| `import_graph(run, repo, graph)` | → `ImportStats` |
| `detect(repo, snapshot, graph, packs)` | → `Detection{scores, preset, extra_packs, unknown_stack}` |
| `load_pack(path_or_blob)` / `validate_pack(pack)` | → `Pack` / `ValidationReport` |
| `run_extractors(repo, packs, graph, files)` | → `list[Fact]` |
| `build_components(repo, graph, facts, packs)` | → `list[Component]` |
| `link(run)` | → `LinkStats` (contracts, FE→BE, flows) |
| `summarize(targets, llm)` | → `SummaryStats` |
| `plan(repo, profile, packs, guidance, llm)` | → `PageTree` |
| `render_generated(page, facts)` | → `dict[marker, markdown]` (bảng, Mermaid, wireframes) |
| `assemble_context(page, budget)` | → `PageContext` |
| `write_page(page, ctx, llm)` | → `PageDraft` |
| `validate_page(draft, ctx)` / `repair_page(...)` | → `ValidationReport` / `PageDraft` |
| `publish_repo(run, repo)` | → `Publication` |
| `evaluate(run, repo, layers)` | → `EvalReport` |
| `estimate(workspace, repos)` | → `Estimate` |
| `submit_run / cancel_run / claim_job / execute_job / complete_job / fail_job / llm_slot` | §12 |
| `read_*` | §15 |

Mọi function gọi LLM đều nhận một object `Llm` (`chat`, `embed`) để test dùng bản fake.

### 16.5 Cấu hình deployment (file/env)

```yaml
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
```

Mặc định của workspace/repo (dùng khi settings để trống): `wiki.language: en`, `depth: comprehensive`, `merge: false`, `max_pages: 120`, `components {max_files: 150, min_files: 3}`, `summaries {scope: non_test, file_max_tokens: 6000}`, `writer.retries: 2`, `validate {mermaid: true, min_chars: 800}`, `flows.max_depth: 6`, `eval {l1: sample, l1_ratio: 0.3, l2: on, page_min: 0.8, repo_min_coverage: 0.9, repair_on_fail: false, judge_votes: 3, judge_models: [], judge_min_precision: 0.85}`.

Ánh xạ từ settings của deepwiki-open: providers/models → `llm.catalogue` + roles; embedder/retriever/splitter → `embedding`, OpenSearch, heading chunks; filter trong `repo.json` → FR-IN-03 + repo include/exclude; `lang.json` → `wiki.language`; `comprehensive` → `depth`; env var về concurrency/retry → `limits`, worker slots, `writer.retries`; auth code → service token.

---

## 17. Mock UI (UI)

Wiki viewer chỉ đọc, static file do module phục vụ, dùng read API (D-7).

```
┌───────────────────────────────────────────────────────────────────────────┐
│ Code Wiki ▾ billing-platform  [ order-service ▾ ]  be-java-spring · a1b2c3d · 2026-12-09  🔍 │
├────────────────────────┬──────────────────────────────────────────────────┤
│ SYSTEM (if merged)     │ 4.2 Screen: Order Entry        ⚠ low confidence  │
│  1 System Overview     │ ▸ Relevant source files (6)                      │
│  2 Service Map         │ ## Purpose and Scope                             │
│ ADMIN-PORTAL           │ …                                                │
│  1 Overview            │ <wireframe, approximate from source layout>      │
│  2 Architecture        │ | Field | Type | Required | Validation | …       │
│  3 Components          │ Sources: order-entry.component.html:12-80 ↗      │
│  4 Screens             │ ```mermaid sequenceDiagram (screen→API→service)```│
│   4.1 Login            │ ┌─ code view ──────────────────────────────────┐ │
│   4.2 Order Entry ●    │ │ 41  save(): void { this.api.create(…) }      │ │
│  5 Key Flows           │ └──────────────────────────────────────────────┘ │
│  6 Config & Deploy     │ [⚑ Report inaccuracy]   faithfulness 0.74 · 3/41 │
│  7 Glossary            │ On this page: Purpose · Fields · Actions · Flow  │
└────────────────────────┴──────────────────────────────────────────────────┘
```

- UI-01. Bên trái: cây đánh số (section merged ở đầu khi đã publish, sau đó đến các repo); marker cho failed/stale/low-confidence.
- UI-02. Ở giữa: Markdown, Mermaid, bảng, wireframe do code sinh, "Relevant source files" có thể thu gọn, "On this page".
- UI-03. Click citation → code view inline (read API `code`), link ngoài khi có.
- UI-04. Tên symbol → popover từ `find_symbol`; marker của fact → popover từ `list_facts`.
- UI-05. Header: workspace, repo, preset, snapshot, ngày, badge stale, search.
- UI-06. Footer của page: evaluation summary (faithfulness, contradicted/claims) và "Report inaccuracy" (FR-EVAL-03).
- UI-07. Hoạt động offline (asset được vendor), điều hướng được bằng bàn phím, light/dark.

---

## 18. Yêu cầu phi chức năng

### 18.1 Bảo mật, quyền riêng tư, tuân thủ

- NFR-01. Redaction chạy trong bộ nhớ trên mọi đoạn trích file trước khi nó đi vào prompt, page, summary, thuộc tính fact, index document, bản sao `cw_code` hoặc response của read API. Placeholder `«redacted:<kind>»` giữ nguyên số dòng; redaction mang tính xác định nên hash ổn định. Ba nguồn rule, tất cả đều dựa trên regex/data (không có dịch vụ NLP, D-24):
  1. **Credential trong source code** (rule set built-in, được duy trì dưới dạng data theo format của các rule gitleaks, cho phép port các rule mặc định của nó theo giấy phép MIT): private key (khối PEM/OpenSSH/PGP), cloud key (AWS access/secret key, Azure storage key và SAS token, GCP service-account JSON), token của platform có prefix đã biết (GitHub, GitLab, Slack, npm, PyPI, Docker Hub, JWT), OAuth client secret, API key và password trong phép gán và config (`password|passwd|pwd|secret|token|api[_-]?key|client[_-]?secret|private[_-]?key|access[_-]?key|credential` làm tên key trong code, `.properties`, `.yml`, `.json`, `.xml`, `web.config`/`app.config` `<add key=… value=…>`), connection string có `Password=`/`Pwd=`/`User ID=` + password, credential trong URL (`scheme://user:pass@`), LDAP bind password, mục auth trong `.npmrc`/`.pypirc`/`.docker/config.json`/`.netrc`/`settings.xml`, chuỗi entropy cao (Shannon entropy ≥ 4.0 trên ≥ 20 ký tự) được gán cho tên giống key. Các file bản chất là credential bị loại trừ hoàn toàn: `*.pem`, `*.key`, `*.p12`, `*.pfx`, `*.jks`, `*.keystore`, `id_rsa*`, `*.kdbx`, `.env` (nhưng `.env.example` được giữ, value bị redact).
  2. **PII** (built-in): e-mail, số điện thoại (VN/E.164), CMND/CCCD trong ngữ cảnh có nhãn, số thẻ hợp lệ theo Luhn, tài khoản ngân hàng/IBAN trong ngữ cảnh có nhãn, mã số thuế, ngày sinh trong ngữ cảnh có nhãn, địa chỉ IP public.
  3. **Redaction glossary** (quản lý trong settings, FR-SET-04): các mục riêng của công ty cần được che — term nguyên văn (tên khách hàng và đối tác, tên người, tên host nội bộ, tên mã dự án, địa chỉ), pattern regex, tên config key có value luôn bị che, file glob cần loại trừ. Cấp global (global admin) và theo workspace (workspace admin), có versioning.
- NFR-01a. Version của redaction rule set (version built-in + version glossary) là một phần của mọi cache key chứa text đã redact (summaries, `cw_code`, facts); thay đổi glossary đánh dấu các repo bị ảnh hưởng là `redaction_outdated` và run kế tiếp sẽ redact lại; UI settings cảnh báo rằng các page đã publish vẫn giữ kiểu che cũ cho đến run đó.
- NFR-01b. Số lượng redaction theo từng kind được báo cáo cho mỗi run (không bao giờ báo value). Một file có số phát hiện credential vượt `redaction.max_findings_per_file` (mặc định 50) sẽ bị loại trừ và được liệt kê để review.
- NFR-02. File dữ liệu: SQL chỉ giữ DDL; fixture CSV/TSV/JSON/XML > 4 KB chỉ giữ header/key cấp một (`redaction.data_files: schema_only`).
- NFR-03. Module không lưu raw source. Text đã redact nằm trong page, fact, summary, bản sao `cw_code` của các snapshot đã publish và các export (AR-9, FR-IN-01).
- NFR-04. TLS tới mọi store, Source/Graph adapter và LiteLLM; S3 SSE-KMS; object được gắn tag workspace và classification.
- NFR-05. Audit (bảng `audit`, 365 ngày): bắt đầu/hủy/rollback run, thay đổi settings (diff), upload pack/profile, export, purge, các lời gọi read trả về code, lời gọi LLM (model, locality, token; không có nội dung).
- NFR-06. Retention và purge: các run vượt `keep_runs` bị xóa cùng page, fact, index document và dữ liệu evaluation của chúng; `purge` xóa một workspace/repo khỏi PostgreSQL, OpenSearch và S3 và được audit.
- NFR-07. Egress chỉ tới LiteLLM và chỉ tới các model được gate cho phép (AR-8); gateway PHẢI tắt logging/retention phía provider cho các provider public (checklist deployment).
- NFR-08. Pack được upload chỉ là data (AR-10); các query tree-sitter chạy với timeout và giới hạn bộ nhớ; template được render bằng template engine sandbox (không thực thi code).
- NFR-09. Log: không có key, nội dung file thô, nội dung prompt hoặc PII.

### 18.2 Vận hành

- NFR-10. API và worker stateless; scale ngang theo từng worker class; migration chỉ tiến (forward-only) kèm rollback script đã được test.
- NFR-11. Run có thể resume (lease, job idempotent, cache).
- NFR-12. Tính xác định cho S1–S4, S7, các phần do code sinh, validation và L0.
- NFR-13. Observability: log JSON kèm run/job/workspace id, `/metrics`, run report kèm thời lượng từng stage, token theo model/role, cache hit rate, lỗi, điểm citation và evaluation, số lượng redaction.

### 18.3 Hiệu năng

| Hạng mục | Mục tiêu |
|---|---|
| S1–S4 cho 500K LOC | ≤ 15 phút trên một cpu worker (2 CPU) |
| Chạy lại, snapshot không đổi | 0 lời gọi summarizer |
| Queue claim + complete | ≤ 50 ms p95 với 10K job trong queue |
| Read API page / search | ≤ 300 ms / ≤ 800 ms p95 |

---

## 19. Mô hình dữ liệu (PostgreSQL schema `codewiki`, mang tính tham khảo)

```sql
workspace(name PK, settings_version_id, created_at)
settings_version(id PK, scope /*workspace|repo|library*/, scope_key, body JSONB, author, created_at)
repo(id PK, workspace, source_repo_id, name, settings_version_id, UNIQUE(workspace, name))
pack(id, version, tier, origin /*builtin|uploaded*/, manifest JSONB, skill_md TEXT, files JSONB, status, PRIMARY KEY(id, version))
profile(id, version, body JSONB, templates JSONB, status, PRIMARY KEY(id, version))
run(id UUID PK, workspace, requested_by, status, settings_version_ids JSONB, pack_versions JSONB, profile, limits JSONB,
    estimate JSONB, stats JSONB, created_at, started_at, finished_at, error)
run_repo(run_id, repo_id, snapshot_id, graph_version, units JSONB /*[{unit, path_prefix, preset, packs}]*/, status, stage, pending_jobs, error, PRIMARY KEY(run_id, repo_id))
job(id PK, run_id, repo_id, kind, payload JSONB, worker_class, status, priority, attempts, max_attempts, not_before,
    lease_until, worker_id, error, created_at, started_at, finished_at)
g_node(graph_version, id, kind, name, qualified_name, file, start_line, end_line, lang, attrs JSONB, fan_in, fan_out, PRIMARY KEY(graph_version, id))
g_edge(graph_version, source, target, relation, confidence, attrs JSONB)
g_community(graph_version, id, label, node_ids JSONB)
detection(run_id, repo_id, scores JSONB, proposal JSONB, unknown_stack JSONB)
fact(run_id, repo_id, kind, key, attrs JSONB, node_id, evidence JSONB, pack, confidence, PRIMARY KEY(run_id, repo_id, kind, key))
link(run_id, kind /*contract|fe_be|flow*/, from_fact, to_fact, match, path JSONB)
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
redaction_rule(id PK, scope /*global|workspace*/, workspace NULL, kind, value, label, case_sensitive, enabled, settings_version_id)
judge_calibration(id PK, model, judge_mode, created_at, precision, recall, agreement, sample_size, details JSONB)
audit(id PK, ts, actor, action, workspace, target, detail JSONB)
```

OpenSearch: `cw_chunks` (các section của page, summaries; BM25 + `knn_vector`), `cw_facts` (facts; keyword/text), `cw_symbols` (graph node), `cw_code` (cửa sổ code đã redact 60 dòng với 10 dòng overlap, chỉ BM25; được ghi lúc publish cho các snapshot đã publish; bản sao source đã redact của module, FR-IN-01).

---

## 20. Kế hoạch triển khai và acceptance test

| Phase | Phạm vi | Điều kiện hoàn thành |
|---|---|---|
| P1a | Schema, queue, cpu worker, Source/Graph adapter + importer (+ derived feature), detection engine, pack loader (declarative + builtin), language pack wave-1, core fact, linking engine, settings API | AC-01, AC-02, AC-04, AC-50..AC-55 |
| P1b | llm worker, gate, slot, summaries, profile engine + Wiki profile, planner, assembly, writer, validation, phần do code sinh, publishing, bản sao `cw_code`, tập con read API mà mock UI dùng (`list_pages`, `read_page`, `search_wiki`, `read_code`, `find_symbol`), mock UI, L0 | AC-10..AC-19, AC-22, AC-23, AC-30 |
| P1c | Framework/platform pack wave-1 (FE, BE, desktop/legacy, embedded) kèm fixture; app unit; UI fact + wireframe; cross-repo link; flow | AC-03, AC-05, AC-06, AC-60..AC-68 |
| P1d | Signals (S3b), nhãn nghiệp vụ (S4b), System Brief (S5b), functional model (S5c), profile `functional@1`, API hàng đợi ngoại lệ (tài liệu đi kèm SPEC-CWIKI-001-FA) | AC-70..AC-83 |
| P2 | Phần còn lại của read contract (`index`, `get_summary`, `list_facts`, `get_relations`, `get_flows`, `get_service_map`, `search_code`, `resolve`), evaluation L1/L2, feedback, hỗ trợ L3 | AC-20, AC-21, AC-24..AC-26, AC-40..AC-44 |
| Sau này | Pack wave-2; profile SDLC (V-model, Agile, Agentic) làm spec riêng; agent; incremental update; codemap / code tour (D-29) | – |

| ID | Test |
|---|---|
| AC-01 | Một snapshot mà code không compile được vẫn sinh ra wiki (graph từ fixture Graph adapter) |
| AC-02 | Adapter conformance: một fixture graph dạng JSON tương thích graphify import đầy đủ node/edge; node thiếu `end_line` được gán range dẫn xuất; graph không có `annotations`/external node báo thiếu `features`, và fallback dẫn xuất cho phép fixture `java-spring-boot` cho ra cùng fact như với graph đầy đủ |
| AC-03 | Detection trên các fixture repo đề xuất đúng preset cho từng app class wave-1 (điểm ≥ 0.8 cho preset đúng, dưới ngưỡng cho các preset khác) |
| AC-04 | Fact giống hệt nhau qua hai run với cùng snapshot, graph và pack version |
| AC-05 | Fixture hai repo: Spring `@GetMapping("/orders/{id}")` và Angular `HttpClient.get(`${env.api}/orders/${id}`)` tạo ra link FE→BE `exact`; URL được dựng lúc runtime được liệt kê là unresolved |
| AC-06 | Kafka producer (Node) và `@KafkaListener` (Java) trên cùng topic tạo ra một contract link |
| AC-10a | Fixture redaction: AWS key, GitHub token, password trong connection string, token `.npmrc`, giá trị `apiKey` entropy cao, và tên khách hàng trong glossary đều bị che; file `id_rsa` và `.pfx` bị loại trừ; số lượng được báo cáo theo từng kind; thay đổi glossary đánh dấu repo là `redaction_outdated` |
| AC-10 | Một secret trong `appsettings.json` và một CCCD trong comment C# không bao giờ xuất hiện trong bất kỳ request LLM (fake LLM), page, fact, summary hoặc index document nào |
| AC-11 | Mọi page đã publish có ≥ 1 citation hợp lệ; citation bịa bị loại bỏ; citation ngoài phạm vi bị loại bỏ |
| AC-12 | Service map liệt kê mọi contract fact; edge của diagram bằng các link fact (không có edge thừa) |
| AC-13 | Output của planner nêu một file/fact không được cung cấp sẽ bị loại; các page bắt buộc theo profile bị thiếu trong plan sẽ được chèn vào; phản hồi của planner vẫn không hợp lệ sẽ cho ra plan fallback (FR-GEN-28) và repo vẫn được publish |
| AC-14 | Bảng và diagram do code sinh giống nhau từng byte qua hai run với cùng input |
| AC-15 | Kill một llm worker giữa chừng một page: job được queue lại khi lease hết hạn và hoàn tất đúng một lần; không summary nào bị tính lại |
| AC-16 | Một repo thất bại giữ publication hiện tại của nó được đánh dấu stale; các repo khác vẫn publish |
| AC-17 | Mock UI render cây, page, Mermaid, wireframe và code view khi offline |
| AC-18 | `wiki.language: vi` cho ra văn xuôi tiếng Việt với identifier không đổi |
| AC-19 | Cùng fixture: `depth: concise` cho cây page phẳng, một page cho mỗi doc type của pack và ≤ 12 page lõi và page component; `depth: comprehensive` cho các section kèm page mục lục do code dựng và một pack page cho mỗi scope item |
| AC-20 | `index.md` liệt kê mọi page đã publish kèm key, số thứ tự, title, purpose |
| AC-21 | Page key giữ ổn định qua một lần sinh lại với cùng các scope item |
| AC-22 | `read_page` với một `run_id` cũ hơn còn được giữ lại trả về nội dung của run đó |
| AC-23 | `read_code` giới hạn số dòng, redact, audit |
| AC-24 | `resolve` từ chối citation code/wiki/fact bịa và chấp nhận citation thật |
| AC-25 | `get_flows` cho một screen fixture trả về screen → handler → API → service → entity kèm evidence |
| AC-26 | Cùng fixture với `context_window` của mọi role đặt 16K và 64K: coverage L0 bằng nhau, citation hợp lệ 100% ở cả hai, faithfulness trung bình chênh ≤ 0.05; run 16K dùng section mode và chia chunk file, và report của nó hiển thị điều đó |
| AC-30 | Một test profile với hai document type (một cho mỗi repo, một cho mỗi screen) chạy được mà không cần đổi code pipeline |
| AC-40 | Báo cáo coverage L0 liệt kê mọi pack check kèm các mục covered/missing; việc bỏ một section endpoint làm giảm coverage tương ứng |
| AC-41 | L1 trên một page được gieo một claim sai đánh dấu nó là `contradicted` và đặt badge low-confidence |
| AC-42 | Các claim cấu trúc ("A calls B") được xác minh bằng graph lookup mà không cần gọi judge |
| AC-43 | Các probe L2 sinh từ fact được trả lời từ wiki; accuracy được báo cáo; khi một page bị gỡ, accuracy của các probe của nó giảm |
| AC-44 | Cùng model làm writer và judge → report hiện `self_judged: true`; một verdict của judge mà quote không nằm trong range được cite bị hạ xuống `unverifiable`; calibration với các claim bị biến đổi lưu precision/recall, và một judge chưa calibrate không kích hoạt badge |
| AC-50 | Hai worker không bao giờ claim cùng một job (1,000 job, 8 worker) |
| AC-51 | Repo vượt limit bị từ chối với 422; admin override trong phạm vi `max_override` cho phép nó được nhận |
| AC-52 | Run thứ hai trên cùng workspace trả về 409 |
| AC-53 | Vượt token quá 120% dừng việc enqueue LLM; run `COMPLETED_WITH_ERRORS` |
| AC-54 | Workspace `confidential` với model writer `public` bị từ chối lúc admission; không request nào tới được nó |
| AC-55 | Upload một pack tham chiếu extractor `builtin:` không có trong bản release bị từ chối; một pack declarative kèm fixture được validate và chạy |
| AC-60..AC-68 | Theo từng fixture pack wave-1: các fact kỳ vọng được trích xuất (companion §5 liệt kê các kỳ vọng fixture cho `angular`, `react`, `node-*`, `java-spring-boot`, `go-http`, `csharp-winforms`, `csharp-netfx`, `cpp-mfc`, `c-embedded`+`rtos`) |
| AC-70..AC-83 | System Brief và wiki functional: liệt kê trong tài liệu đi kèm SPEC-CWIKI-001-FA §7 |

---

## 21. Rủi ro

| Rủi ro | Giảm thiểu |
|---|---|
| Graph thiếu line range hoặc dùng kind không như dự kiến | Adapter conformance test, range dẫn xuất (FR-IN-11), bảng ánh xạ; Q-8 |
| Model local 12B viết page/JSON yếu | Outline của profile/plan, fact do code sinh, structured output, page nhỏ, validation + repair, evaluation gate, nâng cấp theo role cho workspace `internal` |
| Self-judging che giấu lỗi | Kiểm tra code-first, verdict mù có quote làm căn cứ, consensus vote, calibration với claim bị biến đổi, chỉ gating với judge đã calibrate (§14.2) |
| Đa dạng framework vượt quá các pack | Các language pack generic vẫn tạo ra wiki; báo cáo unknown-stack thúc đẩy pack mới; overlay theo từng công ty |
| Macro/variant của embedded | Variant settings, đánh dấu `variant: unknown`, page nêu rõ variant |
| URL/topic/route động | Phân giải config, danh sách unresolved, guidance của repo |
| Rule dạng pattern bỏ sót tên và các PII free-text khác | Redaction glossary cho term và tên của công ty (NFR-01.3); tối thiểu hóa data file; classification gate giữ code confidential ở local |

---

## 22. Bản đồ tái sử dụng (deepwiki-open → module)

| deepwiki-open | Cách dùng |
|---|---|
| `api/services/wiki/prompts.py` page prompt + quy tắc Mermaid | Điều chỉnh (FR-GEN-40) |
| `api/services/wiki/prompts.py` structure prompt | Được thay bằng profile + pack template + JSON planner |
| `api/services/wiki/structure.py` XML salvage | Pattern cho JSON salvage (FR-LLM-02) |
| `api/services/wiki/content.py` regex citation + host link builder | Port (FR-VAL-01, FR-PUB-02) |
| `api/services/wiki/tasks.py` state machine, retry, error placeholder | Pattern (§12, FR-GEN-41) |
| `api/services/wiki/io.py` exports | Pattern (FR-PUB-06) |
| `api/config/repo.json`, `iterate_files` | Port các filter (FR-IN-03) |
| `api/services/codemap.py` grounded snippets | Ý tưởng cho việc xác định vị trí evidence (FR-IN-11) |
| `api/rag/*`, `api/services/research.py`, UI Next.js | Không dùng |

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
| D-15 | Redaction PII/secret và các kiểm soát tuân thủ; module chỉ giữ bản sao đã redact của các snapshot đã publish (`cw_code`), không bao giờ giữ raw source | User (yêu cầu), tác giả quyết định (kiểm soát) |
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
| D-29 | Codemap / code tour (dựng sẵn từ fact `flow` hoặc theo câu hỏi như deepwiki-open) không nằm trong v1; hoãn sang spec sau cùng giai đoạn agent | User |
| D-30 | `wiki.depth` thay đổi cả cấu trúc lẫn số page: concise phẳng, comprehensive chia section (FR-GEN-29) | User |
| D-31 | Planning làm bằng code trước (khung, xếp hạng, chọn lọc bằng code; LLM đặt tên, xếp hạng, gộp và đề xuất ≤ 5 chủ đề) với fallback bằng code; các khối context có mức trần cố định (FR-GEN-34) | Tác giả quyết định |
| D-32 | Tối thiểu một chat model (context ≥ 16K) + một embedding model; khuyến nghị chat model thứ hai cho đồng thuận của judge; năng lực xử lý chỉ do `parallel_requests` quyết định, việc serve model nằm ngoài phạm vi; admin có thể nâng giới hạn token tới 150M vào / 25M ra (FR-LLM-08..10, FR-JOB-12) | User (request song song, không lo hạ tầng), tác giả quyết định (phần còn lại) |
| D-33 | Context window nhỏ: call độc lập có giới hạn, quy tắc tách, section mode, độ đầy đủ và grounding do code đảm nhận (§9.8) | User (chất lượng phải giữ), tác giả quyết định (thiết kế) |
| D-34 | System Brief trước khi planning: code dựng từ fact, LLM đặt tên theo đồng thuận, code kiểm chứng, tự giải các câu hỏi còn mở; không bắt buộc có người và không ai chặn run (FA §3) | User (giảm tối đa việc của người), tác giả quyết định (thiết kế) |
| D-35 | Wiki functional là một profile riêng `functional@1` cho PM, PO, BA và tester (UI → use case → behavior), giao ở P1d; behavior lấy từ functional model, LLM chỉ diễn đạt (FA §4–§5) | User |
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

## Phụ lục A. Đặc tả deepwiki-open (tham chiếu, commit `327da97`)

### A.1 Stack và layout

- Backend: Python, FastAPI (`api/main.py`, port `PORT` mặc định 8001), adalflow cho embeddings/RAG, FAISS retriever, các provider client trong `api/clients/` (OpenAI, OpenRouter, Ollama, Google, Bedrock, Azure, DashScope, LiteLLM, Anthropic).
- Frontend: Next.js (`src/`), các page `/` (nhập repo, các project đã xử lý), `/[owner]/[repo]` (wiki viewer + Ask), `/[owner]/[repo]/slides`, `/[owner]/[repo]/workshop`; các Next API route proxy tới backend.

### A.2 Luồng sinh (task phía server)

1. `POST /wiki/tasks` với `WikiTaskRequest` (repo URL hoặc local path, type github/gitlab/bitbucket/local, token, provider, model, language, comprehensive, include/exclude filter) → registry khử trùng lặp theo repo key; kích thước pool `DEEPWIKI_MAX_CONCURRENT_WIKI_TASKS` (mặc định CPU/2) [ref: `api/services/wiki/tasks.py`].
2. **INDEXING** (chỉ khi chưa có index): clone (`api/repository.py`, GitHub/GitLab/Bitbucket kèm token), đọc file (`read_all_documents`, UTF-8 rồi GBK), bỏ qua file > 10 × 8,192 token, tách theo từ 350/100, embed (batch theo embedder), lưu `databases/<repo>.pkl` [ref: `api/rag/pipeline.py`].
3. **DETERMINING_STRUCTURE**: file tree + README → structure prompt (XML, concise 4–6 page / comprehensive 8–12 page kèm section) → `parse_wiki_structure` (ElementTree, regex salvage, entity decoding) [ref: `api/services/wiki/structure.py`].
4. **GENERATING**: mỗi page, page prompt kèm file link → `research_chat` (RAG top-k 20 theo độ tương đồng với prompt + system prompt) → bỏ fence → `post_process_wiki_content` (dựng lại `<details>`, phân giải citation `[path:a-b]()` thành host link kèm branch và line anchor) [ref: `api/services/wiki/tasks.py:369`, `content.py`]. Page concurrency `DEEPWIKI_WIKI_PAGE_CONCURRENCY` (1), retry `DEEPWIKI_WIKI_PAGE_RETRIES` (2), error placeholder khi thất bại.
5. **Save**: `wikicache/deepwiki_cache_<type>_<owner>_<repo>_<lang>.json` gồm `wiki_structure`, `generated_pages`, repo info (đã bỏ token), provider, model [ref: `api/services/wiki/io.py`].
6. Trạng thái task `PENDING → INDEXING → DETERMINING_STRUCTURE → GENERATING → COMPLETED | FAILED`; các task đã xong được giữ lại `DEEPWIKI_WIKI_TASK_TTL_SECONDS` (300).

### A.3 Cấu trúc dữ liệu

`WikiPage{id, title, content, filePaths[], importance, relatedPages[]}`, `WikiSection{id, title, pages[], subsections[]}`, `WikiStructureModel{id, title, description, pages[], sections[], rootSections[]}`, `WikiCacheData{wiki_structure, generated_pages{}, repo_url, repo, provider, model}` [ref: `api/schemas/wiki.py`]. `CodeMap{title, summary, sections[{id, title, guide, diagram, steps[{id, label, code, citation{file_path, start_line, end_line, snippet}}]}]}` [ref: `api/schemas/codemap.py`].

### A.4 HTTP endpoint

| Router | Endpoint |
|---|---|
| system | `GET /health`, `GET /lang/config`, `GET /models/config` |
| auth (`/auth`) | `GET /auth/status`, `POST /auth/validate` |
| repo (`/repo`) | `POST /repo/prepare` (SSE tiến độ indexing), `GET /repo/index/status` |
| wiki | `POST /wiki/tasks`, `GET /wiki/tasks`, `GET /wiki/tasks/{id}`, `GET /wiki/tasks/{id}/stream`, `GET/DELETE /api/wiki_cache`, `GET /api/processed_projects`, `POST /export/wiki` (markdown/json), `GET /local_repo/structure` |
| chat | `WS /ws/chat`, `POST /chat/completions/stream` |
| codemap | `WS /ws/codemap`, `POST /codemap/stream` (các phase NDJSON: analyzing → initial_codemap → diagrams), `GET /codemap/file` |

### A.5 Q&A

`research_chat`: đếm token của message cuối (> 7,500 → không retrieval), RAG retrieve top 20 chunk nhóm theo file kèm line range, chọn system prompt (simple chat hoặc Deep Research lần lặp đầu/giữa/cuối, tối đa 5 lần lặp do client điều khiển), dựng prompt với history và context, stream; khi lỗi vượt giới hạn token thì retry không có context [ref: `api/services/research.py`, `api/prompts.py`].

### A.6 Cấu hình

`api/config/generator.json` (provider mặc định, model mặc định theo provider, tham số model), `embedder*.json` (embedder client, batch size, model kwargs, retriever `top_k`, text splitter), `repo.json` (filter, phần mở rộng code/doc, kích thước repo tối đa), `lang.json` (10 ngôn ngữ, mặc định `en`). Environment: provider key (`OPENAI_API_KEY`, `GOOGLE_API_KEY`, `OPENROUTER_API_KEY`, `LITELLM_API_KEY`, biến AWS, `OLLAMA_HOST`), `DEEPWIKI_EMBEDDER_TYPE`, `DEEPWIKI_CONFIG_DIR`, `DEEPWIKI_AUTH_MODE`, `DEEPWIKI_AUTH_CODE`, `DEEPWIKI_MAX_CONCURRENT_RAG` (4), các biến của wiki task nêu trên, `PORT`, `LOG_*`.

### A.7 Hạn chế đã biết (liên quan ở đây)

Xem §2. Ngoài ra: một repo cho mỗi wiki, link theo branch chứ không theo commit, không lưu bền trạng thái task qua các lần restart, các tính năng chỉ có ở frontend (slides, workshop) phụ thuộc cùng RAG đó.
