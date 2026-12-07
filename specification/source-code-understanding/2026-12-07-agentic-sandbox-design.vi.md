# SRS — Agentic Sandbox: Hiểu mã nguồn và sinh tài liệu

| Trường | Giá trị |
|---|---|
| Mã tài liệu | SPEC-AGSBX-001 |
| Phiên bản | 1.0 (bản nháp) |
| Ngày | 2026-12-07 |
| Đối tượng | Các agent triển khai và kỹ sư |
| Language | Tiếng Việt (bản gốc tiếng Anh: `2026-12-07-agentic-sandbox-design.en.md`; khi mâu thuẫn, bản tiếng Anh là chuẩn) |
| Trạng thái | Đã ghi nhận quyết định của chủ dự án (§19.1); các điểm còn mở ở §19.2 |

---

## 0. Quy ước

- Các từ khóa **MUST**, **MUST NOT**, **SHOULD**, **MAY** tuân theo RFC 2119.
- Mã yêu cầu: `FR-SRC` nguồn mã, `FR-SBX` vòng đời sandbox, `FR-IMG` image sandbox, `FR-LLM` truy cập LLM, `FR-BRG` bridge trong sandbox, `FR-EVT` luồng sự kiện, `FR-ART` artifact, `FR-SCAN` quét PII/secret, `FR-RET` lưu giữ, `FR-AUD` kiểm toán và sử dụng, `FR-API` API backend, `UI` giao diện người dùng, `NFR` phi chức năng, `AC` kiểm thử chấp nhận.
- "Ứng dụng RAG" = ứng dụng hiện có (backend Node.js "BE", frontend React "FE" mô phỏng theo RAGFlow, PostgreSQL, Redis, object store tương thích S3, SSO Entra ID).
- "Agent" = một CLI coding agent chạy trong sandbox: **opencode** hoặc **pi**.
- "Session" = một cuộc hội thoại với Agent trong giao diện chat (nhiều lượt). "Run" = một lượt của người dùng: từ prompt của người dùng cho đến khi agent trở lại trạng thái idle.
- "Sandbox" = một container cô lập (micro-VM Kata) phục vụ một session tại một thời điểm.
- Mọi giá trị mặc định đều là một setting có thể cấu hình, trừ khi được đánh dấu *(cố định)*.
- `[ref: X]` trỏ tới một bản triển khai tham chiếu trong repo này hoặc upstream. Dùng để hiểu hành vi; không sao chép mã.
- Các mục được đánh dấu **(quyết định của tác giả)** do tác giả spec quyết định, không phải chủ dự án. Chủ dự án có thể bác bỏ.
- Các phiên bản ghim ở §3.2 là phiên bản đã được xác minh vào 2026-12-07. Builder MAY chuyển sang các bản vá mới hơn sau khi xác minh lại các sự kiện mà spec này dựa vào (liệt kê theo từng thành phần).

---

## 1. Mục đích và phạm vi

### 1.1 Lý do
Ứng dụng RAG trả lời câu hỏi dựa trên tài liệu. Người dùng còn cần một agent có thể **làm việc**: đọc và giải thích một code base của công ty, và tạo ra tài liệu thật (docx, pptx, xlsx, pdf) bằng cách chạy script và template. Các tác vụ này cần shell, tệp, suy luận nhiều bước kéo dài, sub-agent và các công cụ như code graph và grep. Chạy chúng trên BE là không an toàn. Chúng cần một máy cô lập, dùng một lần cho mỗi người dùng, do nền tảng tạo ra, giới hạn tài nguyên và tự dọn dẹp.

### 1.2 Mục tiêu
- G1. Một agent đa dụng (opencode hoặc pi) chạy trong một sandbox cô lập với toàn quyền **bên trong** sandbox và không có internet.
- G2. Mã từ một git repository đã kết nối hoặc một zip tải lên có sẵn trong sandbox, đã được codegraph lập chỉ mục trước, cùng với grep/ripgrep và cơ sở tri thức RAG (qua MCP).
- G3. Các skill tài liệu mã nguồn mở của Anthropic (docx, pdf, pptx, xlsx, …) hoạt động ngay không cần cấu hình thêm.
- G4. Sandbox sử dụng các nhà cung cấp LLM đã được cấu hình trong ứng dụng RAG mà không bao giờ thấy credential thật của nhà cung cấp.
- G5. Giao diện chat stream theo thời gian thực văn bản, reasoning, tool call, sub-agent và danh sách plan/todo của agent.
- G6. Các tệp do agent tạo ra (artifact) được BE lưu trữ, quét PII và secret, xem trước và tải xuống được.
- G7. Người dùng có thể duyệt và xem các tệp mã nguồn mà agent nhắc tới, và click vào trích dẫn `path:line`.
- G8. Cùng một mã BE chạy được trên hạ tầng on-premise (một số cố định các Docker host) và trên Azure Kubernetes Service (tự động co giãn), chỉ bằng cấu hình.

### 1.3 Ngoài phạm vi (v1)
- Agent sửa mã nguồn của người dùng, tạo patch hoặc diff, hoặc push lên git *(quyết định của chủ dự án)*.
- Người dùng tải lên skill của riêng họ. Chỉ các skill đã được admin bật từ commit `anthropics/skills` đã ghim mới khả dụng.
- Truy cập internet từ sandbox, bao gồm cả package registry.
- Phê duyệt từng bước lệnh của agent bởi con người *(quyết định của chủ dự án: sandbox là ranh giới)*.
- Nhiều hơn một sandbox đang chạy cho mỗi người dùng.
- Truy cập terminal tương tác (PTY) cho người dùng.
- Chạy ứng dụng của người dùng hoặc các bài test của nó như một dịch vụ có port được mở.

### 1.4 Phản yêu cầu (MUST NOT xảy ra)
- AR-1. Một API key thật của nhà cung cấp LLM, credential git, credential S3 hoặc token Entra **MUST NOT** đi vào sandbox (qua biến môi trường, tệp, image hoặc log).
- AR-2. Một sandbox **MUST NOT** kết nối tới bất kỳ đích mạng nào ngoài allowlist ở FR-SBX-20.
- AR-3. Một sandbox **MUST NOT** chạy dưới dạng container đặc quyền, chia sẻ namespace mạng/PID của host, hoặc mount socket của container runtime.
- AR-4. Một người dùng **MUST NOT** thấy, tiếp tục, hoặc tải xuống session, sandbox hoặc artifact của người dùng khác.
- AR-5. Một artifact được đánh dấu có chứa secret **MUST NOT** được tải xuống cho đến khi admin cho phép phát hành.
- AR-6. Dữ liệu tạm và artifact **MUST NOT** được giữ lâu hơn 7 ngày *(quyết định của chủ dự án)*.
- AR-7. Agent **MUST NOT** thấy mã nguồn hoặc cơ sở tri thức mà người dùng không được phép đọc trong ứng dụng RAG.

### 1.5 Quy mô
| Đại lượng | Giá trị |
|---|---|
| Số sandbox đang chạy trên mỗi người dùng | 1 *(cố định)* |
| Số sandbox đang chạy tối đa (toàn cục) | setting `agent.maxRunningSandboxes`, mặc định 10 on-prem; trên AKS chỉ giới hạn bởi setting này và tự động co giãn node |
| Trần tài nguyên sandbox (`resourceLimits`, setting) | 2 vCPU, 4 GiB RAM, 20 GiB disk; trần cứng cho mỗi sandbox (OOM kill khi hết RAM, lỗi ghi khi hết disk). Trên AKS `resourceRequests` MAY được đặt thấp hơn để bin-packing. |
| Kích thước repository chấp nhận | ≤ 2 GiB sau khi giải nén, ≤ 200,000 tệp (settings) |
| Số người dùng | 500 đến 5,000 người đã đăng ký **(quyết định của tác giả, chưa được xác nhận)** |

---

## 2. Các phương án đã cân nhắc

Quy tắc giấy phép *(quyết định của chủ dự án)*: mọi thành phần mã nguồn mở MUST là MIT hoặc Apache-2.0. Ưu tiên mã nguồn mở có sẵn thay vì tự viết.

| | A. OpenSandbox (được chọn) | B. Orchestrator tự viết gọn trong BE | Bị loại |
|---|---|---|---|
| Là gì | Máy chủ vòng đời Apache-2.0 với runtime Docker (on-prem) và runtime Kubernetes xây trên `kubernetes-sigs/agent-sandbox` (AKS). Daemon trong sandbox `execd` cho lệnh và tệp. Chính sách egress, TTL, pool. | BE điều khiển trực tiếp Docker Engine API trên on-prem và các CRD agent-sandbox trên AKS. | E2B tự host (Firecracker, cần Nomad, không có đường đi Azure); Daytona (AGPL); microsandbox (chỉ một host); RAGFlow `agent/sandbox` (chỉ đoạn code ngắn, không có agent chạy dài hạn). |
| Lợi ích | Một API cho cả hai môi trường; chuyển đổi bằng cấu hình. Egress, TTL, pool đã được xây sẵn. | Kiểm soát đầy đủ, ít thành phần chuyển động hơn. | — |
| Chi phí | Dự án còn non trẻ; thêm một dịch vụ phải vận hành. | Phải viết và bảo trì hai backend; tự quản lý warm pool trên Docker. | — |

**Chọn: A** *(quyết định của chủ dự án)*. BE chỉ dùng một tập con nhỏ của API OpenSandbox (§6.1). Điều đó giữ cho việc chuyển sang B về sau khả thi mà không phải thay đổi bất cứ thứ gì phía trên client orchestrator.

Trong phương án A, có hai lựa chọn nhỏ hơn **(quyết định của tác giả)**:
- **Bridge kết nối ra ngoài.** Một process nhỏ trong sandbox (*bridge*) mở một WebSocket **tới** BE. BE không bao giờ kết nối vào sandbox. Cách này loại bỏ mọi khác biệt về ingress giữa Docker và Kubernetes và hoạt động với tư thế ingress deny-all.
- **LLM qua proxy của BE.** Sandbox nhận một session token ngắn hạn và một URL của BE, không bao giờ nhận API key của nhà cung cấp (AR-1). Proxy cũng đưa dữ liệu vào bộ ghi nhận sử dụng token hiện có.

---

## 3. Kiến trúc

### 3.1 Các thành phần

```
 Browser (FE)
   │  REST + SSE (/api/agent/...)
   ▼
 RAG BE (Node) ──────────────────────────────────────────────────────────────┐
   ├─ Agent Session Service   sessions, runs, queue, quota, lifecycle         │
   ├─ Sandbox Orchestrator client ──► OpenSandbox server ──► Docker+Kata       │
   │                                    (lifecycle API)    or AKS+Kata pods    │
   ├─ Bridge Hub  (WSS /agent/bridge) ◄──────── bridge (in sandbox) ───────────┤
   ├─ LLM Proxy   (/agent/llm/v1, OpenAI-compatible) ◄── opencode / pi ────────┤
   ├─ Source Service  git pull / zip upload → S3 snapshot → index job          │
   ├─ Artifact Service  S3, scan queue, preview, download                      │
   └─ Scanner client ──► scanner service (Presidio analyzer + gitleaks)        │
   └─ Agent RAG MCP endpoint (/agent/mcp, read-only KB tools) ◄── agent MCP ────┘
 S3-compatible object store  ◄── presigned GET/PUT from bridge
 PostgreSQL, Redis (existing)
```

Bên trong một sandbox:

```
 /opt/bridge      bridge (Node)  ── supervises ──► opencode serve (127.0.0.1)  or  pi --mode rpc (stdio)
 /workspace/src   source snapshot (read-only by convention), contains .codegraph/
 /workspace/out   artifacts the agent writes (watched by the bridge)
 /workspace/tmp   scratch
 ~/.agents/skills enabled Anthropic skills (baked into image)
 MCP servers: codegraph (local stdio), rag (remote → BE `/agent/mcp`)
```

### 3.2 Phiên bản và giấy phép của thành phần

| Thành phần | Giấy phép | Phiên bản ghim (đã xác minh 2026-12-07) | Sự kiện mà spec này dựa vào |
|---|---|---|---|
| OpenSandbox server + SDK | Apache-2.0 | `release-1.3.0` | API vòng đời §6.1, `networkPolicy`, `[secure_runtime]`, CRD Pool |
| kubernetes-sigs/agent-sandbox | Apache-2.0 | controller ≥ v0.5.0 | OpenSandbox `workload_provider = "agent-sandbox"` |
| Kata Containers | Apache-2.0 | theo từng nền tảng | Docker `kata-runtime`; AKS Pod Sandboxing `kata-vm-isolation` |
| opencode | MIT | **v2.4.5** *(quyết định của chủ dự án D-16)* | HttpApi v2 (`/api/session`, `/api/session/{id}/prompt`, `/interrupt`, `GET /api/event`), config native v2, tool `subagent`, tool `todowrite` nằm sau `experimental.todo` |
| pi coding agent (`@earendil-works/pi-coding-agent`) | MIT | 1.8.0 | `--mode rpc` JSONL, `models.json`, MCP gốc (`mcp.json`), các extension ví dụ `todo`, `plan-mode`, `subagent` |
| codegraph (`@colbymchenry/codegraph`) | MIT | 1.6.7 | `codegraph init`, `.codegraph/codegraph.db`, `codegraph serve --mcp` |
| anthropics/skills | Apache-2.0 theo từng skill được bật (§7.2) | commit SHA đã ghim | định dạng `SKILL.md` |
| Microsoft Presidio | MIT | 2.2.x | analyzer chạy offline với model NER đã được đóng gói sẵn |
| gitleaks | MIT | v8.30.x | `gitleaks dir` / `stdin`, offline |
| ripgrep | MIT / Unlicense (kép; dùng theo MIT) | gói của distro | — |

**Vì sao dùng opencode v2 (quyết định của chủ dự án D-16):** v2 là dòng đang được duy trì; v1 không còn nhận bản sửa lỗi. v2 đáp ứng mọi thứ spec này cần (đã xác minh vào 2026-12-07 với `anomalyco/opencode` v2.4.5: session, prompt bất đồng bộ, interrupt, SSE, sub-agent, MCP, skills, permissions, tiếp tục sau khi khởi động lại). OpenAPI của nó gọi HttpApi là "experimental" và các bản phát hành ra mắt vài ngày một lần, nên phiên bản MUST được ghim chính xác trong image và chỉ nâng cấp sau khi contract test của adapter đạt (AC-21). v2 không có sự kiện hay endpoint todo: plan lấy từ kết quả của tool `todowrite` (§8.3).

### 3.3 Quyền sở hữu
| Mối quan tâm | Chủ sở hữu |
|---|---|
| Ai được chạy, quota, hàng đợi, chính sách vòng đời (idle, TTL, resume) | BE Agent Session Service |
| Tạo/xóa container, cô lập, thực thi egress, pool | OpenSandbox |
| Giám sát process agent, chuẩn hóa sự kiện, đồng bộ tệp | Bridge |
| Credential nhà cung cấp, định tuyến model, ghi nhận sử dụng | BE LLM Proxy (+ bộ ghi nhận token-usage hiện có) |
| Kiểm soát truy cập KB RAG cho agent | BE Agent RAG MCP endpoint, dùng các kiểm tra quyền KB hiện có của ứng dụng RAG |

---

## 4. Nguồn mã

### 4.1 Mô hình
- Một **source** là một kết nối git hoặc một lần tải lên zip. Nó thuộc về một **knowledge base (KB)** của RAG và kế thừa quyền của KB **(quyết định của tác giả)**: người dùng có quyền đọc KB có thể chạy agent trên các source của KB đó; người dùng có quyền sửa KB có thể tạo, sửa và xóa source của KB đó (trong cài đặt KB, FR-API-11). Admin thấy và quản lý tất cả source.
- Một **snapshot** là một bản sao bất biến của một source tại một thời điểm: `snapshot_key = commit SHA` (git) hoặc `SHA-256 của zip` (upload). Được lưu trên S3 thành ba object dưới `sources/{sourceId}/{snapshotKey}/`: `code.tar.zst` (chỉ do pull worker của BE ghi, không bao giờ do sandbox ghi), `files.json` (chỉ mục tệp, do BE ghi), `index.tar.zst` (chỉ thư mục `.codegraph/`, do index job tạo ra).

### 4.2 Yêu cầu
| ID | Yêu cầu |
|---|---|
| FR-SRC-01 | Các trường kết nối git: `url` (https hoặc ssh), `branch` (mặc định: HEAD của remote), credential (`none`, `https_token`, `ssh_deploy_key`), `schedule` (cron, tùy chọn), `kbId`. Credential MUST được lưu mã hóa bằng cơ chế bí mật hiện có của ứng dụng và MUST NOT được trả về bởi bất kỳ API đọc nào. |
| FR-SRC-02 | Git pull chạy trong một worker của BE (không phải trong sandbox): shallow clone (`--depth 1 --single-branch`) của `branch`, bỏ `.git/`, tar+zstd, upload. Worker MUST từ chối các repo vượt giới hạn kích thước (§1.5) và MUST NOT theo dõi submodule **(quyết định của tác giả)**. |
| FR-SRC-03 | Upload zip: tối đa 500 MiB nén (setting). Worker MUST từ chối các entry có đường dẫn tuyệt đối, segment `..`, symlink trỏ ra ngoài gốc, và các archive có kích thước sau giải nén hoặc số lượng tệp vượt §1.5 (chống zip-bomb). Sau đó tar+zstd và upload như với git. |
| FR-SRC-04 | Các trigger pull: (a) `schedule`, (b) "Pull latest" bởi người sửa KB trong giao diện admin, (c) người dùng tick "Pull latest" khi bắt đầu một session Agent. Nếu một pull của cùng source đang chạy, yêu cầu MUST tham gia vào pull đó (khóa Redis theo source). Nếu HEAD SHA của remote bằng với snapshot mới nhất, không tạo snapshot mới. |
| FR-SRC-05 | Sau khi một snapshot mới được lưu, BE MUST khởi động một **index job**: một sandbox ngắn hạn (cùng image, cùng chính sách egress) tải snapshot, chạy `codegraph init /workspace/src`, và bridge chỉ upload `.codegraph/` dưới dạng `index.tar.zst` qua một presigned PUT cho đúng key đó. BE MUST kiểm tra rằng archive đã upload chỉ chứa các tệp thường `.codegraph/**` và có dung lượng dưới 1 GiB; nếu không, snapshot chuyển thành `ready_no_index`. Archive mã nguồn không bao giờ được upload lại, nên một repo độc hại không thể thay đổi mã mà người dùng duyệt **(quyết định của tác giả)**. Index job không được tính vào `maxRunningSandboxes` nhưng bị giới hạn bởi `agent.maxIndexJobs` (mặc định 2). Việc lập chỉ mục chạy trong sandbox vì các parser xử lý mã không đáng tin. |
| FR-SRC-06 | Trạng thái snapshot: `pulling → indexing → ready` hoặc `failed` (kèm error). Chỉ các snapshot `ready` mới được session sử dụng. Nếu lập chỉ mục thất bại, snapshot MAY được đánh dấu `ready_no_index`; khi đó agent chỉ làm việc với grep và UI hiển thị "code graph unavailable". |
| FR-SRC-07 | Giữ 3 snapshot gần nhất cho mỗi source (setting) cộng với mọi snapshot được một session tham chiếu chưa bị purge (§12). Các snapshot cũ hơn bị xóa. Snapshot source không phải dữ liệu "tạm" và không chịu quy tắc 7 ngày **(quyết định của tác giả)**. |
| FR-SRC-08 | Khi bắt đầu session với "Pull latest", phải chờ pull + index xong (UI hiển thị tiến trình). Nếu không, session dùng snapshot `ready` mới nhất. |
| FR-SRC-09 | Một session giải nén `code.tar.zst` rồi `index.tar.zst` vào `/workspace/src`. Builder MUST xác minh rằng một index codegraph được xây tại `/workspace/src` vẫn hoạt động khi được khôi phục vào cùng đường dẫn trong một sandbox khác. Các đường dẫn được giữ giống hệt nhau có chủ đích. Nếu không, bridge chạy `codegraph sync` sau khi khôi phục (FR-BRG-04). |

---

## 5. Session, run và quota

| ID | Yêu cầu |
|---|---|
| FR-SBX-01 | Các trường của session: chủ sở hữu `userId`, `agentKind ∈ {opencode, pi}` (mặc định opencode, chọn khi tạo, không thay đổi được), `sourceId` + `snapshotKey` tùy chọn (cố định trong suốt vòng đời session), `kbIds[]` tùy chọn cho RAG MCP, `modelId` (từ danh sách model của LLM proxy), tiêu đề, trạng thái. |
| FR-SBX-02 | Trạng thái session: `queued → starting → running ⇄ idle → stopped → expired`, cộng thêm `failed`. `running` = một run đang diễn ra; `idle` = sandbox đang chạy, không có run. Không có trạng thái paused **(quyết định của tác giả)**: một VM Kata đang pause vẫn giữ bộ nhớ của nó, và hỗ trợ pause trên runtime Kubernetes chưa được xác nhận; stop + restore (FR-SBX-12/13) cho trải nghiệm người dùng tương đương với mô hình chi phí cố định. |
| FR-SBX-03 | **Một sandbox cho mỗi người dùng** *(cố định)*. Khi bắt đầu hoặc tiếp tục một session trong lúc người dùng có session khác đang có sandbox sống (`starting`, `running`, `idle`), BE MUST trước tiên dừng sandbox đó (lưu trạng thái, FR-SBX-12) sau khi người dùng xác nhận trên UI. Người dùng MAY có nhiều session đã dừng. |
| FR-SBX-04 | **Giới hạn toàn cục.** Các sandbox sống được đếm là `starting + running + idle`, cộng với các sandbox trong warm pool (§6.3) và các sandbox vẫn đang lưu trạng thái, MUST NOT vượt quá `agent.maxRunningSandboxes`. Bộ đếm và khóa theo người dùng MUST là atomic giữa các pod BE (Redis Lua script hoặc PostgreSQL advisory lock + đếm số dòng; tùy builder lựa chọn). |
| FR-SBX-05 | **Hàng đợi.** Khi đạt giới hạn, session vào trạng thái `queued`, FIFO. FE hiển thị vị trí, cập nhật khi thay đổi. Một mục trong hàng đợi bị loại sau 10 phút (setting) với trạng thái `failed: queue_timeout`, hoặc khi người dùng hủy. |
| FR-SBX-06 | **Dừng khi nhàn rỗi.** Một sandbox `idle` trong 30 phút (setting `agent.idleStopMinutes`) sẽ bị dừng: trạng thái được lưu (FR-SBX-12), sandbox bị xóa, slot được giải phóng. Một prompt mới sẽ tiếp tục session (FR-SBX-13). |
| FR-SBX-07 | *(đã bỏ — gộp vào FR-SBX-06)* |
| FR-SBX-08 | **Giới hạn** *(quyết định của chủ dự án D-10)*: không có giới hạn token hay ngân sách hằng ngày. Một giới hạn an toàn cho mỗi run: thời gian chạy tối đa 4 giờ (setting `agent.maxRunHours`); khi vi phạm, BE hủy run (FR-SBX-10) và run kết thúc với `limit_exceeded` kèm thông báo rõ ràng, để một agent bị treo không thể giữ sandbox mãi mãi. Các giới hạn tài nguyên khác là dừng khi nhàn rỗi (FR-SBX-06) và trần CPU/RAM/disk cho mỗi sandbox (§1.5). Việc sử dụng token vẫn được ghi nhận và hiển thị (FR-LLM-07, UI-02). |
| FR-SBX-09 | **Expiry dự phòng:** mỗi sandbox được tạo với `timeout` của OpenSandbox = thời gian dừng khi nhàn rỗi + 10 phút, và BE gia hạn nó (`renew-expiration`) ở mỗi heartbeat của bridge khi session ở trạng thái `starting`, `running` hoặc `idle`. Nếu BE chết hoặc mất session, OpenSandbox tự xóa sandbox. Một run bị treo sẽ được FR-SBX-08 kết thúc; người dùng cũng có thể dừng run (FR-SBX-10) hoặc dừng sandbox (FR-API-05) từ UI, và admin có thể kill (UI-A2). |
| FR-SBX-10 | **Hủy.** Khi người dùng bấm "Stop" trong lúc run, MUST hủy run của agent trong vòng 5 giây (opencode `POST /api/session/{id}/interrupt?resume=false`; pi `abort`) và giữ nguyên sandbox. |
| FR-SBX-11 | **Kill.** Admin bấm "Kill" sẽ xóa sandbox ngay lập tức mà không lưu trạng thái; session chuyển sang `stopped` với lý do `killed_by_admin`. |
| FR-SBX-12 | **Lưu khi dừng.** Trước khi xóa sandbox, bridge (1) chạy lần quét artifact cuối cùng (FR-ART-02), sau đó (2) upload `state.tar.zst` = **chỉ** kho session của agent (opencode: `$XDG_DATA_HOME/opencode/` kèm `opencode.db`, với `XDG_DATA_HOME=/workspace/.agent-data`; pi: `~/.pi/agent/sessions`), tối đa 200 MiB (setting), lên `agent-state/{sessionId}/{stopSeq}.tar.zst`. `/workspace/out` không nằm trong state (artifact đã có trên S3) và `/workspace/tmp` bị bỏ. Timeout 2 phút; nếu thất bại, session vẫn được dừng và đánh dấu `state_lost` (khi tiếp tục sẽ bắt đầu một cuộc hội thoại agent mới; lịch sử chat trong DB RAG vẫn còn). |
| FR-SBX-13 | **Tiếp tục.** Tiếp tục một session `stopped` sẽ tạo một sandbox mới, khôi phục snapshot mã nguồn, archive state mới nhất, và phiên bản mới nhất của mọi artifact **chưa hết hạn** vào `/workspace/out`, sau đó mở lại đúng cuộc hội thoại agent đó (opencode: cùng session id; pi: `switch_session`). Các tệp artifact được khôi phục sẽ được bridge ghi nhận với sha256 của chúng và **không** được upload lại trừ khi nội dung thay đổi (FR-RET-01). Một session có archive state mới nhất đã bị purge (§12) sẽ là `expired`: UI giữ lịch sử chat ở chế độ chỉ đọc và đưa ra nút "Start new session with same settings". |
| FR-SBX-14 | Metadata sandbox trong OpenSandbox (`metadata`): `app=rag-agent`, `sessionId`, `userId`, `env`. Một reconciler trong BE (mỗi 60 giây, chỉ một pod nhờ khóa Redis) MUST so sánh danh sách của OpenSandbox với DB và xóa các sandbox mồ côi (sandbox không có session sống), đồng thời đánh dấu các session có sandbox đã biến mất là `stopped` (`state_lost`). |

### 5.1 Tóm tắt vòng đời

```
create session ─► quota ok? ──no──► queued ──(slot frees)──┐
                     │yes                                   │
                     ▼                                      ▼
                  starting (create sandbox, bridge connects, agent ready ≤ 60 s)
                     ▼
     prompt ──► running ──run ends──► idle ──30 min──► stopped (state in S3, slot freed)
                  ▲   │abort              │prompt               │prompt = resume
                  └───┴───────────────────┘                     ▼
                                                     starting (restore) …
                                  latest state archive older than 7 days ─► expired
```

---

## 6. Điều phối sandbox

### 6.1 Cách dùng OpenSandbox (chỉ những lệnh gọi mà BE thực hiện)
| Lệnh gọi | Mục đích |
|---|---|
| `POST /sandboxes` | Tạo: `image`, `entrypoint` = bridge, `env` (FR-SBX-16), `resourceLimits`, `timeout`, `metadata`, `networkPolicy` (trừ khi dùng pool, §6.3), `extensions.poolRef` (khi dùng pool). |
| `GET /sandboxes/{id}`, `GET /sandboxes?metadata=app=rag-agent` | Trạng thái; reconciler. |
| `POST /sandboxes/{id}/renew-expiration` | Gia hạn expiry dự phòng (FR-SBX-09). |
| `DELETE /sandboxes/{id}` | Dừng / kill. |

BE MUST gọi OpenSandbox bằng API key của nó (`OPEN-SANDBOX-API-KEY`) qua mạng riêng; máy chủ OpenSandbox MUST NOT truy cập được từ sandbox hoặc internet. BE **không** dùng `execd` hay endpoint proxy; mọi tương tác bên trong sandbox đều đi qua bridge.

| ID | Yêu cầu |
|---|---|
| FR-SBX-15 | Runtime cô lập MUST là **Kata** trong cả hai môi trường: on-prem `[secure_runtime] type="kata"`, `docker_runtime="kata-runtime"`; AKS `k8s_runtime_class="kata-vm-isolation"` (node pool AKS Pod Sandboxing). gVisor MUST NOT được dùng vì chính sách egress của OpenSandbox không hỗ trợ nó, và AR-2 phụ thuộc vào việc thực thi egress. |
| FR-SBX-16 | Môi trường của sandbox chỉ chứa: `BRIDGE_URL`, `SESSION_TOKEN`, `SESSION_ID`, `AGENT_KIND`, `LLM_BASE_URL`, `MCP_RAG_URL`, và các cờ không bí mật. `SESSION_TOKEN` là credential duy nhất (FR-LLM-02). |
| FR-SBX-17 | Container chạy với quyền root bên trong Kata VM *(quyết định của chủ dự án: toàn quyền bên trong sandbox)*. AR-3 vẫn được áp dụng: không `--privileged`, không namespace của host, không mount đường dẫn host, không socket runtime. Root filesystem ghi được; `/workspace` nằm trên đĩa riêng của sandbox (`resourceLimits.disk`). |
| FR-SBX-18 | On-prem: OpenSandbox `[runtime] type="docker"`. Các host MUST hỗ trợ KVM (bare metal, hoặc VM với nested virtualisation) để chạy Kata. Image MUST được pre-pull trên mọi host. |
| FR-SBX-19 | AKS: OpenSandbox `[runtime] type="kubernetes"`, `workload_provider="agent-sandbox"`, một node pool Kata riêng với cluster autoscaler (hoặc node auto-provisioning). Pod sandbox MUST NOT được lên lịch trên các node pool hệ thống hoặc node pool của BE. |
| FR-SBX-20 | **Allowlist egress** (`networkPolicy`): `defaultAction: deny`; chỉ cho phép TCP 443 tới: host BE công khai/nội bộ (bridge hub + LLM proxy + `/agent/mcp`), host object store (presigned URL). Chế độ thực thi MUST là `dns+nft` để các kết nối tới IP thô cũng bị chặn. Nếu egress sidecar không cài được rule, sandbox MUST không khởi động được (mặc định của OpenSandbox), và BE đánh dấu session là `failed: sandbox_network`. |
| FR-SBX-21 | Ingress: không có. Không có gì trong sandbox lắng nghe trên interface không phải loopback ngoại trừ những gì chính OpenSandbox yêu cầu. opencode serve MUST bind `127.0.0.1` và yêu cầu `OPENCODE_PASSWORD` (ngẫu nhiên cho mỗi sandbox). |

### 6.2 Trình tự khởi động
1. BE: kiểm tra quota (FR-SBX-04), tạo các dòng DB, cấp `SESSION_TOKEN` (FR-LLM-02).
2. BE → OpenSandbox `POST /sandboxes` (hoặc lấy từ pool, §6.3).
3. Bridge khởi động, kết nối tới `BRIDGE_URL` với `SESSION_TOKEN`, gửi `hello{bridgeVersion, imageVersion}`.
4. BE → bridge `init{snapshotUrl, stateUrl?, agentConfig, mcp, skillsEnabled[], limits}` (URL GET đã ký trước, hiệu lực 15 phút).
5. Bridge tải và giải nén snapshot vào `/workspace/src` (và state nếu đang tiếp tục), ghi cấu hình agent (§7.3), khởi động agent, đợi health check, trả lời `ready`.
6. Session → `idle` (hoặc `running` nếu có prompt đang chờ). Mục tiêu: ≤ 60 s p95 từ bước 2 khi có warm pool và repo 500 MiB; ≤ 20 s cho trường hợp không có source.

### 6.3 Warm pool
- Trên AKS, CRD Pool của OpenSandbox (hoặc `SandboxWarmPool` của agent-sandbox) giữ `agent.warmPoolSize` (mặc định 2) sandbox đã khởi động với bridge đang chờ `init`. Sandbox trong pool không thể nhận `networkPolicy` riêng cho từng request, nên template của pool MUST mang chính sách FR-SBX-20. Điều này hoạt động được vì chính sách giống nhau cho mọi session.
- Vì sandbox trong pool khởi động trước khi có session và template pool không thể mang env riêng cho từng sandbox, bridge trong sandbox pool kết nối bằng một **shared pool secret** (lấy từ env của template pool) cộng với sandbox id của nó (hostname) **(quyết định của tác giả)**. BE chỉ chấp nhận kết nối như vậy nếu OpenSandbox báo rằng sandbox id đó là thành viên tồn tại, chưa được claim của pool đã cấu hình; kết nối đó không làm được gì ngoài việc chờ `init`, và mỗi sandbox id chỉ được chấp nhận một lần. Sau đó `init` mang `SESSION_TOKEN` của session. Pool secret không cấp quyền truy cập LLM, MCP hay upload, nên nếu bị lộ thì chỉ cho phép một bridge giả nằm chờ trên hub. Các lệnh gọi LLM và MCP là không thể trước `init`.
- On-prem, warm pool là tùy chọn (mặc định 0); image đã được pre-pull giúp thời gian khởi động lạnh vẫn chấp nhận được. Sandbox đang warm được tính vào `maxRunningSandboxes` **(quyết định của tác giả)**, nên chúng không bao giờ vượt quá năng lực của host.

---

## 7. Image sandbox

### 7.1 Nội dung
| ID | Yêu cầu |
|---|---|
| FR-IMG-01 | Một image `rag-agent-sandbox:{version}`, nền Debian/Ubuntu LTS, được build trong CI, gắn tag và được tham chiếu theo digest trong setting `agent.image` của BE. |
| FR-IMG-02 | Agent: opencode v2.4.5 (đúng phiên bản này), pi 1.8.0 (+ các extension ví dụ `todo`, `plan-mode`, `subagent` sao chép từ cùng bản phát hành pi vào thư mục extension của pi). Tự động cập nhật MUST được tắt (`"update": "disable"` cho opencode; không kiểm tra cập nhật với pi). |
| FR-IMG-03 | Công cụ: codegraph 1.6.7, ripgrep, git (chỉ để kiểm tra cục bộ không dùng lịch sử), jq, curl, zstd, unzip, Node LTS, Python 3.12. |
| FR-IMG-04 | Runtime cho skill tài liệu (từ `SKILL.md` của các skill): Python `pypdf pdfplumber reportlab pandas openpyxl markitdown python-pptx Pillow lxml defusedxml pytesseract pdf2image`; Node `docx pptxgenjs react react-dom react-icons sharp` (global); CLI `libreoffice pandoc poppler-utils qpdf tesseract-ocr` (+ language pack `eng`, `vie`); font bao gồm các font hỗ trợ tiếng Việt (Noto). |
| FR-IMG-05 | Bridge (`/opt/bridge`). |
| FR-IMG-06 | Skill từ `anthropics/skills` ở một commit đã ghim, được sao chép vào `~/.agents/skills/<name>/` (thư mục mà cả opencode và pi đều nạp). Khi bắt đầu session, bridge xóa các skill không có trong `skillsEnabled[]`. |
| FR-IMG-07 | CI MUST: kiểm tra `LICENSE.txt` của mỗi skill đi kèm là Apache-2.0 hoặc MIT (nếu không thì thất bại); tạo SBOM; quét CVE (thất bại nếu có mức critical đã có bản vá); ghi tệp thông báo bên thứ ba vào trong image. |
| FR-IMG-08 | Kích thước dự kiến 2–3 GiB. Chấp nhận được; giảm thiểu bằng pre-pull (on-prem) và cache/streaming image trên các node AKS. |

### 7.2 Skill được bật mặc định
`docx`, `pdf`, `pptx`, `xlsx`, `doc-coauthoring`, `canvas-design`, `theme-factory`, `brand-guidelines`, `internal-comms` **(quyết định của tác giả)**. Admin có thể bật/tắt bất kỳ skill nào có trong image (UI-A3). `docx/pdf/pptx/xlsx` và `skill-creator` đã được xác minh là Apache-2.0 vào 2026-12-07; các skill còn lại được kiểm tra bởi FR-IMG-07.

### 7.3 Cấu hình agent do bridge ghi
**opencode** (`~/.config/opencode/opencode.json`, định dạng native v2; `OPENCODE_CONFIG_DIR` MAY trỏ đến nơi khác):
```json
{
  "$schema": "https://opencode.ai/config.json",
  "update": "disable",
  "share": "disabled",
  "experimental": { "todo": true },
  "permissions": [
    { "action": "*",     "resource": "*",                 "effect": "allow" },
    { "action": "read",  "resource": "**/.env*",          "effect": "allow" },
    { "action": "edit",  "resource": "/workspace/src/**", "effect": "deny" },
    { "action": "write", "resource": "/workspace/src/**", "effect": "deny" }
  ],
  "model": "rag/<modelId>",
  "small_model": "rag/<smallModelId>",
  "providers": {
    "rag": {
      "name": "RAG",
      "package": "aisdk:@ai-sdk/openai-compatible",
      "settings": { "baseURL": "{env:LLM_BASE_URL}", "apiKey": "{env:SESSION_TOKEN}" },
      "models": { "<modelId>": {} }
    }
  },
  "mcp": { "servers": {
    "codegraph": { "type": "local", "command": ["codegraph", "serve", "--mcp"] },
    "rag": { "type": "remote", "url": "{env:MCP_RAG_URL}", "headers": { "Authorization": "Bearer {env:SESSION_TOKEN}" }, "oauth": false }
  } }
}
```
- Cho phép mọi thứ *(quyết định của chủ dự án D-14)*. Thứ tự rule quan trọng (rule khớp cuối cùng thắng): rule allow `.env` tường minh ghi đè `ask` tích hợp sẵn của opencode khi đọc `.env`; hai rule deny là chốt chặn tai nạn của FR-IMG-10. Bridge MUST vẫn tự động trả lời mọi `permission.asked` bằng allow-once và mọi `form.created` (tool `question`) bằng cancel kèm phản hồi "No interactive user. Decide yourself and continue.", đồng thời ghi log cả hai, để một run không bao giờ bị chặn chờ con người.
- `codegraph` chỉ được thêm khi session có snapshot đã có index; `rag` chỉ khi `kbIds[]` không rỗng.
- Package provider MUST có sẵn offline trong image. Builder MUST xác minh với v2.4.5: các key `model`/`small_model`, dạng giá trị `package`, và `settings.apiKey` với `{env:…}` (chưa được xác minh end to end vào 2026-12-07); config MUST nạp được mà không có diagnostics.

**pi** (`~/.pi/agent/models.json` và `~/.pi/agent/mcp.json`):
```json
{ "providers": { "rag": { "baseUrl": "${LLM_BASE_URL}", "api": "openai-completions", "apiKey": "${SESSION_TOKEN}", "models": [ { "id": "<modelId>" } ] } } }
```
```json
{ "mcpServers": {
  "codegraph": { "command": "codegraph", "args": ["serve", "--mcp"] },
  "rag": { "url": "${MCP_RAG_URL}", "headers": { "Authorization": "Bearer ${SESSION_TOKEN}" } } } }
```

**Phần bổ sung system prompt** (cho cả hai agent, do bridge nối thêm vào): bố cục workspace (§3.1); `/workspace/src` là tài liệu tham khảo chỉ đọc và không được sửa; sản phẩm đầu ra đi vào `/workspace/out`; trích dẫn mã theo `path:line` tương đối với `/workspace/src`; ưu tiên công cụ `codegraph` cho các câu hỏi về cấu trúc và `rg` để tìm kiếm văn bản; không có internet.

| ID | Yêu cầu |
|---|---|
| FR-IMG-10 | Bridge MUST chạy `chmod -R a-w /workspace/src` sau khi giải nén, và cấu hình các rule `edit`/`write` của opencode để từ chối `/workspace/src/**` (§7.3) **(quyết định của tác giả)**. Root có thể vượt qua điều này; đây là chốt chặn ngăn tai nạn, không phải ranh giới bảo mật. Không có gì dưới `/workspace/src` được xuất ra ngoài. |

---

## 8. Bridge

### 8.1 Vai trò
Một process Node, là process con của PID 1 (entrypoint qua một init nhỏ như `tini`), có nhiệm vụ: kết nối tới BE; chuẩn bị workspace; ghi cấu hình agent; giám sát agent; chuyển đổi các sự kiện gốc của agent thành các sự kiện chuẩn hóa ở §9; upload artifact; lưu trạng thái khi dừng.

### 8.2 Yêu cầu
| ID | Yêu cầu |
|---|---|
| FR-BRG-01 | Kết nối: WSS tới `BRIDGE_URL`, `Authorization: Bearer SESSION_TOKEN` (hoặc pool token, §6.3). Heartbeat mỗi 15 giây. Kết nối lại với exponential backoff (1 s → 30 s) và tiếp tục từ số thứ tự sự kiện đã được xác nhận gần nhất. |
| FR-BRG-02 | Mỗi sự kiện đi ra đều mang `seq` (đơn điệu tăng theo session). Bridge giữ các sự kiện chưa được xác nhận trong bộ nhớ (giới hạn 10,000 sự kiện / 50 MiB) và gửi lại sau khi kết nối lại. BE xác nhận theo lô. |
| FR-BRG-03 | Lệnh từ BE: `init`, `prompt{runId, text, attachments[]}`, `abort{runId}`, `persist{stateUrl}`, `shutdown`, `upload_grant{artifactId, putUrl}`. |
| FR-BRG-04 | Sau khi khôi phục, nếu `codegraph status /workspace/src` báo lỗi, chạy `codegraph sync /workspace/src` trước khi trả về `ready` (FR-SRC-09). |
| FR-BRG-05 | Agent crash: khởi động lại một lần và báo `agent.restarted`; nếu crash lần thứ hai trong cùng một run thì run kết thúc với `failed: agent_crashed`. |
| FR-BRG-06 | Bridge MUST NOT ghi log `SESSION_TOKEN` hoặc các URL đã ký trước. |

### 8.3 Adapter
| | opencode (v2.4.5) | pi (1.8.0) |
|---|---|---|
| Khởi động | `opencode serve --hostname 127.0.0.1 --port 4096`, env `OPENCODE_PASSWORD` (ngẫu nhiên cho mỗi sandbox), `XDG_DATA_HOME=/workspace/.agent-data`; Basic auth `opencode:<pw>` ở mọi lệnh gọi; sẵn sàng khi `GET /api/info` trả về 200 (503 = đang khởi động) | `pi --mode rpc` (stdio) với `PI_CODING_AGENT_DIR` |
| Session | `POST /api/session` với `id` = session id của chúng ta (idempotent) | `new_session` / `switch_session` |
| Prompt | `POST /api/session/{id}/prompt` với `id` = runId (được khử trùng lặp) | `{"type":"prompt","message":…}` |
| Hủy | `POST /api/session/{id}/interrupt?resume=false` | `{"type":"abort"}` |
| Sự kiện | `GET /api/event` (SSE). Văn bản/reasoning: `session.text.*`, `session.reasoning.*`. Tool: tên lấy từ `session.tool.input.started`, rồi `session.tool.called` / `.progress` / `.success` / `.failed`, được liên kết theo `id` | JSONL trên stdout (`message_update`, `tool_execution_*`) |
| Kết thúc run | `session.execution.succeeded` / `.failed` / `.interrupted` của root session **và** không còn child session nào đang hoạt động (`GET /api/session/active`) | `agent_settled` |
| Todo / plan | `experimental.todo: true`; khi `session.tool.success` của tool tên `todowrite`, đọc `metadata.todos` (`[{content, status}]`) → `todo.updated` | các entry của extension `todo` (builder xác minh sự kiện nó phát ra; nếu không quan sát được sự kiện nào, panel plan hiển thị "not available for pi") |
| Sub-agent | tool `subagent` (async, input `{agent, description, prompt}`); child session xuất hiện dưới dạng `session.created` với `parentID`; sự kiện của child mang `sessionID` của child → `subagent.started/finished` (kết thúc khi `session.execution.*` của child) và các sự kiện tool lồng nhau | extension `subagent` (best effort, cùng quy tắc với todo) |
| Permission / forms | tự động trả lời `permission.asked` (`POST /api/session/{id}/permission/{requestID}/reply`) và cancel `form.created` (§7.3) | n/a |
| Tiếp tục | `opencode.db` đã khôi phục; cùng session id | `switch_session` tới file session đã khôi phục |

pi là agent **phụ**: văn bản, reasoning, tool call và artifact MUST hoạt động; hiển thị plan và sub-agent ở mức best effort **(quyết định của tác giả)**.

---

## 9. Luồng sự kiện

### 9.1 Sự kiện chuẩn hóa (bridge → BE → FE)
Envelope: `{ seq, sessionId, runId, ts, type, data }`.

| type | data |
|---|---|
| `run.started` / `run.finished` | `{status: completed|aborted|failed, error?}` |
| `message.text.delta` | `{messageId, delta}` |
| `message.reasoning.delta` | `{messageId, delta}` |
| `message.completed` | `{messageId, text}` (văn bản cuối cùng, dùng để lưu trữ) |
| `tool.started` / `tool.updated` / `tool.finished` | `{toolCallId, parentAgentId?, name, title, input (cắt còn 4 KiB), output (cắt còn 16 KiB), status, durationMs}` |
| `subagent.started` / `subagent.finished` | `{agentId, parentAgentId?, name, description}` |
| `todo.updated` | `{items:[{id, content, status: pending|in_progress|completed|cancelled, priority?}]}` (toàn bộ danh sách mỗi lần) |
| `artifact.created` / `artifact.updated` | `{artifactId, path, size, mime, scanStatus}` |
| `sandbox.status` | `{status, queuePosition?, message?}` |
| `usage.updated` | `{runTokensIn, runTokensOut, sessionTokensTotal}` (do BE phát, từ proxy) |
| `agent.restarted`, `error` | `{message, code}` |

### 9.2 Yêu cầu
| ID | Yêu cầu |
|---|---|
| FR-EVT-01 | Transport từ BE → FE là **SSE** trên `GET /api/agent/sessions/{id}/events?after={seq}`, giống cách chat của RAGFlow đang stream. FE kết nối lại với `seq` cuối cùng và nhận các sự kiện bị lỡ. |
| FR-EVT-02 | BE fan out sự kiện tới mọi kết nối FE của chủ sở hữu (nhiều tab, nhiều pod BE) qua Redis pub/sub trên `agent:session:{id}`. |
| FR-EVT-03 | Replay buffer: 2,000 sự kiện gần nhất cho mỗi session đang sống trong một Redis stream (`XADD … MAXLEN ~ 2000`), để bất kỳ pod BE nào cũng có thể phục vụ `after=seq`. |
| FR-EVT-04 | Lưu trữ: khi gặp `message.completed`, `tool.finished`, `todo.updated`, `subagent.*`, `artifact.*`, `run.*`, BE ghi sự kiện vào `agent_event` (§13) để trang được tải lại và session được tiếp tục có đầy đủ lịch sử. Các delta văn bản/reasoning không được lưu từng cái. |
| FR-EVT-05 | Thứ tự: FE áp dụng sự kiện theo thứ tự `seq` và bỏ qua các sự kiện trùng lặp. |
| FR-EVT-06 | Backpressure: nếu một kết nối FE bị tụt hơn 1,000 sự kiện, BE bỏ các delta cho kết nối đó và gửi một sự kiện `resync`; FE tải lại trạng thái (`GET /api/agent/sessions/{id}`). |

---

## 10. Truy cập LLM

| ID | Yêu cầu |
|---|---|
| FR-LLM-01 | BE cung cấp endpoint tương thích OpenAI tại `/agent/llm/v1` với `chat/completions` (streaming và non-streaming, tools/function calling, các trường reasoning được truyền nguyên) và `models`. |
| FR-LLM-02 | `SESSION_TOKEN`: chuỗi ngẫu nhiên 256-bit không có cấu trúc; BE chỉ lưu hash của nó cùng với `{sessionId, userId, sandboxId, expiresAt}`. Chỉ hợp lệ khi sandbox của session còn sống; bị thu hồi khi stop/kill; được xoay vòng khi tạo sandbox mới cho session. Dùng cho LLM proxy, bridge hub và endpoint agent RAG MCP (FR-LLM-05). |
| FR-LLM-03 | Danh sách model: các model khả dụng cho người dùng của session trong cấu hình provider của ứng dụng RAG, được lọc thành các model chat hỗ trợ tool calling (cờ admin `agentEnabled` trên model, **quyết định của tác giả**). Các model id được lộ cho sandbox là model id nội bộ của ứng dụng RAG, không bao giờ là tên tài khoản của nhà cung cấp. |
| FR-LLM-04 | Định tuyến: proxy phân giải model id → cấu hình provider (base URL, credential, header riêng của provider), chuyển tiếp request, và stream phản hồi trở lại không thay đổi ngoại trừ việc loại bỏ các header nhận diện nhà cung cấp. Nếu một provider không tương thích OpenAI, proxy dùng adapter mà ứng dụng RAG đang dùng cho provider đó; builder MUST liệt kê các loại provider trong ứng dụng RAG và xác nhận từng loại đều được hỗ trợ (§20). |
| FR-LLM-05 | Truy cập KB RAG *(quyết định của chủ dự án D-15)*: BE host một MCP server tại `MCP_RAG_URL` = `{BE}/agent/mcp` (transport Streamable HTTP, stateless; pi từ chối SSE kiểu cũ), được xác thực bằng `SESSION_TOKEN`. Endpoint này **không** đi qua MCP Gateway, vì gateway chỉ đọc dữ liệu RAG với tư cách người dùng khi có Entra token của người dùng đó (SPEC MCP gateway §5.4, ADR-10), còn sandbox không có token nào như vậy. Các tool, tất cả đều chỉ đọc: `rag_search{query, kbIds?, topK≤20}` (chức năng truy hồi hiện có của ứng dụng, kể cả rerank; trả về các chunk với `documentId`, `documentName`, `kbId`, `score`, nội dung), `rag_list_documents{kbId, cursor?}`, `rag_get_document{documentId, chunkRange?}` (nội dung các chunk, tối đa 50 mỗi lần gọi). Mọi lần gọi chạy với tư cách người dùng của session qua cùng các kiểm tra quyền như truy hồi chat thông thường **và** bị giới hạn trong `kbIds[]` của session (AR-7). Các triển khai tool MUST gọi các service truy hồi/tài liệu hiện có của ứng dụng RAG, không được viết lại; nếu RAG MCP server của MCP Gateway và endpoint này có thể dùng chung một module tool, thì NÊN dùng chung. Giới hạn tần suất 60 lần gọi/phút mỗi session (setting). |
| FR-LLM-06 | Giới hạn tần suất: mỗi session tối đa 4 request LLM đồng thời và 60 request/phút (settings); vượt quá sẽ trả về 429 kèm `Retry-After`. |
| FR-LLM-07 | Sử dụng: mọi lệnh gọi qua proxy được ghi nhận qua bộ ghi nhận token-usage hiện có (SPEC-TOKDASH-001) với `userId` và `ragRequestId = runId`. Một run được tính là **một** RAG request: proxy đặt `requestCounted` cho một lệnh gọi chỉ khi nó thắng `SET agent:run:{runId}:counted NX` trong Redis, nên chỉ lệnh gọi đầu tiên của một run là `firstInRequest`; proxy cũng giữ tổng cộng dồn theo run trong Redis cho `usage.updated`. |
| FR-LLM-08 | Proxy MUST NOT ghi log nội dung prompt hoặc completion (AR-3 của SPEC-TOKDASH-001 được áp dụng). |

---

## 11. Artifact và quét

### 11.1 Artifact
| ID | Yêu cầu |
|---|---|
| FR-ART-01 | Artifact là bất kỳ tệp thường nào trong `/workspace/out` (đệ quy), tối đa 200 MiB mỗi tệp và 1 GiB mỗi session (settings). |
| FR-ART-02 | Bridge theo dõi `/workspace/out`. Một tệp được upload khi nó không thay đổi trong 3 giây **và** vào cuối mỗi run (lần quét cuối). Tệp được ghi lại sẽ tạo một phiên bản mới của cùng artifact (`path` là định danh trong một session). |
| FR-ART-03 | Upload: bridge gửi `upload_request{path, size, sha256}` → BE kiểm tra giới hạn và trả lời `upload_grant{artifactId, putUrl}` (PUT đã ký trước, 15 phút) → bridge PUT vào `artifacts/{sessionId}/{artifactId}/{version}` → bridge báo `uploaded` → BE xác minh size/sha256 qua HEAD và đưa vào hàng đợi quét. |
| FR-ART-04 | Tải xuống và xem trước đi qua BE (`GET /api/agent/artifacts/{id}/content`, xác thực + kiểm tra chủ sở hữu), được phục vụ từ S3 bằng cách redirect tới một GET đã ký trước có hiệu lực ngắn (60 giây) hoặc được stream **(tùy builder lựa chọn)**. "Download all" trả về một file zip gồm mọi artifact `clean`/`pii_warn`. |
| FR-ART-05 | Xem trước tái sử dụng các component `document-preview` của RAGFlow (pdf, docx, xlsx/csv, pptx, md, txt, ảnh). Mã nguồn và các tệp văn bản khác mở trong trình xem Monaco (§14). Các loại không hỗ trợ chỉ cho tải xuống. |
| FR-ART-06 | Artifact của một session được liệt kê trong tab Artifacts và dưới dạng chip bên dưới tin nhắn của assistant của run đã tạo ra chúng. |

### 11.2 Quét PII và secret
| ID | Yêu cầu |
|---|---|
| FR-SCAN-01 | Mọi phiên bản artifact đều được quét trước khi có thể tải xuống: trạng thái `pending → clean | pii_warn | secret_blocked | scan_failed`. Khi `pending`, xem trước và tải xuống bị vô hiệu hóa. |
| FR-SCAN-02 | Trích xuất văn bản: văn bản thuần và mã nguồn đọc trực tiếp; docx/pptx/xlsx/pdf qua trích xuất văn bản (builder chọn thư viện trong scanner, ví dụ `markitdown`); ảnh không được OCR-scan trong v1 **(quyết định của tác giả)**. |
| FR-SCAN-03 | Secret: gitleaks (`stdin` / `dir`) với rule mặc định. Bất kỳ phát hiện nào → `secret_blocked`. Chủ sở hữu có thể xem trước artifact với các phát hiện đã được che, nhưng không tải xuống được cho đến khi admin cho phép phát hành (UI-A4) hoặc người dùng xóa nó. AR-5. |
| FR-SCAN-04 | PII: Presidio analyzer, các thực thể: email, số điện thoại, thẻ tín dụng, IBAN, tên người, địa điểm, số định danh quốc gia (kể cả CCCD Việt Nam qua một recognizer regex tùy chỉnh), ngưỡng điểm 0.6 (setting). Phát hiện → `pii_warn`: cho phép tải xuống sau khi người dùng xác nhận một hộp thoại cảnh báo liệt kê loại thực thể và số lượng **(quyết định của tác giả; setting `agent.scan.piiAction = warn|block`, mặc định warn)**. |
| FR-SCAN-05 | Scanner chạy như một dịch vụ nội bộ riêng (Presidio analyzer + gitleaks + extractor, offline, model NER được đóng gói sẵn trong image), được gọi bởi một queue worker của BE. Tối đa 50 MiB văn bản đã trích xuất cho mỗi artifact; vượt quá thì `scan_failed` (chặn tải xuống, admin có thể cho phát hành). |
| FR-SCAN-06 | Kết quả quét (loại thực thể, số lượng, khoảng vị trí; không bao giờ là giá trị đã khớp) được lưu cùng phiên bản artifact và hiển thị trên UI. |

---

## 12. Lưu giữ

| ID | Yêu cầu |
|---|---|
| FR-RET-01 | Mọi phiên bản artifact, mọi archive `agent-state/` và mọi object upload tạm MUST bị xóa sau 7 ngày kể từ thời điểm **object đó** được tạo *(quyết định của chủ dự án; đồng hồ tính theo từng object, quyết định của tác giả)*. Việc khôi phục một object vào sandbox không đặt lại đồng hồ của nó: các artifact được khôi phục không được upload lại trừ khi có thay đổi (FR-SBX-13), và archive state chỉ chứa cuộc hội thoại của agent, vốn đã được lịch sử chat trong DB giữ lại. Triển khai bằng một lifecycle rule của object store trên các prefix **và** một job hằng ngày của BE xóa các dòng DB và xác minh các object đã biến mất. |
| FR-RET-02 | Một session có state đã mất sẽ chuyển thành `expired` (FR-SBX-13). Lịch sử chat (tin nhắn và sự kiện đã lưu) vẫn nằm trong DB như các chat RAG khác. |
| FR-RET-03 | Đĩa của sandbox là tạm thời: bị xóa cùng sandbox. Không có gì trên đĩa sandbox tồn tại lâu hơn FR-SBX-07. |
| FR-RET-04 | Snapshot nguồn tuân theo FR-SRC-07. Một session tham chiếu một snapshot đã bị xóa có thể được xem nhưng không thể tiếp tục. |
| FR-RET-05 | Bản ghi kiểm toán (§13) được giữ 90 ngày **(quyết định của tác giả; không phải dữ liệu tạm)**. |

---

## 13. Mô hình dữ liệu (PostgreSQL)

| Bảng | Cột khóa |
|---|---|
| `code_source` | id, kb_id, kind (git/zip), name, git_url, git_branch, credential_ref (đã mã hóa), schedule, created_by, created_at, deleted_at |
| `code_snapshot` | id, source_id, snapshot_key, status, error, size_bytes, file_count, indexed (bool), s3_key, created_at |
| `agent_session` | id, user_id, title, agent_kind, source_id, snapshot_id, kb_ids[], model_id, status, status_reason, sandbox_id, state_s3_key, state_expires_at, last_active_at, created_at |
| `agent_run` | id, session_id, prompt_message_id, status, started_at, ended_at, tokens_in, tokens_out, error |
| `agent_event` | session_id, seq, run_id, type, data (jsonb), ts — PK (session_id, seq) |
| `agent_artifact` | id, session_id, run_id, path, latest_version |
| `agent_artifact_version` | artifact_id, version, s3_key, size, sha256, mime, scan_status, scan_summary (jsonb), released_by, expires_at |
| `agent_session_token` | token_hash, session_id, user_id, sandbox_id, kind (session/pool), expires_at, revoked_at |
| `agent_audit` | id, ts, user_id, session_id, run_id, action, detail (jsonb) |

- Tin nhắn chat (prompt của người dùng và văn bản cuối cùng của assistant) được lưu trong các bảng conversation/message hiện có của ứng dụng RAG với `conversation.kind = 'agent'` và `agent_session_id`, nên danh sách session tái sử dụng danh sách chat hiện có **(quyết định của tác giả)**.
- Cài đặt nằm trong cơ chế settings hiện có của ứng dụng dưới `agent.*`.

---

## 14. API backend (dành cho FE, dưới xác thực hiện có)

| ID | Method và path | Mục đích |
|---|---|---|
| FR-API-01 | `POST /api/agent/sessions` | Tạo: `{agentKind, sourceId?, pullLatest?, kbIds?, modelId, prompt?}` → session (có thể ở trạng thái `queued`). |
| FR-API-02 | `GET /api/agent/sessions/{id}` | Trạng thái session gồm danh sách todo, artifact, trạng thái run, vị trí trong hàng đợi. |
| FR-API-03 | `POST /api/agent/sessions/{id}/messages` | Gửi prompt `{text, attachments[]}` → `runId`. 409 nếu đang có run. Tự động tiếp tục một session đã dừng (FR-SBX-13). |
| FR-API-04 | `POST /api/agent/sessions/{id}/abort` | Hủy run hiện tại. |
| FR-API-05 | `POST /api/agent/sessions/{id}/stop` | Lưu và dừng sandbox. |
| FR-API-06 | `GET /api/agent/sessions/{id}/events?after=` | SSE (§9). |
| FR-API-07 | `GET /api/agent/sessions/{id}/files?path=` | Liệt kê thư mục của snapshot session (từ chỉ mục archive trên S3, không phải từ sandbox, nên hoạt động khi session đã dừng). |
| FR-API-08 | `GET /api/agent/sessions/{id}/files/content?path=` | Nội dung tệp từ snapshot; tối đa 2 MiB; tệp nhị phân → 415. |
| FR-API-09 | `GET /api/agent/artifacts/{id}`, `/content`, `/versions` ; `POST /api/agent/sessions/{id}/artifacts/zip` | Metadata artifact, tải xuống, nén zip. |
| FR-API-10 | `DELETE /api/agent/artifacts/{id}` | Chủ sở hữu xóa. |
| FR-API-11 | CRUD `/api/kbs/{kbId}/code-sources`, `POST …/{id}/pull`, `GET …/{id}/snapshots` (người sửa của KB đó, hoặc admin); `GET /api/admin/agent/sources` (admin, mọi KB) | Quản lý source. |
| FR-API-12 | Admin: `GET /api/admin/agent/sandboxes`, `POST …/{sessionId}/kill` | Giám sát và kill. |
| FR-API-13 | Admin: `GET/PUT /api/admin/agent/settings` | Cài đặt (UI-A3). |
| FR-API-14 | Admin: `POST /api/admin/agent/artifacts/{id}/release` | Cho phép phát hành artifact `secret_blocked`/`scan_failed` (có kiểm toán). |
| FR-API-15 | Admin: `GET /api/admin/agent/audit?…` | Tìm kiếm kiểm toán. |
| FR-API-20 | `POST /agent/mcp` (MCP Streamable HTTP, `SESSION_TOKEN`) | Endpoint RAG MCP của agent (FR-LLM-05). Không phải route của FE. |

Duyệt snapshot (FR-API-07/08): worker của source pipeline ghi, bên cạnh mỗi archive, một chỉ mục `files.json` (path, size, is_binary) để việc liệt kê không cần giải nén archive; nội dung được đọc theo range từ bố cục từng tệp không nén **hoặc** bằng cách giải nén vào cache phía BE ở lần truy cập đầu tiên **(tùy builder lựa chọn)**.

Mọi endpoint đều kiểm tra: chủ session == người gọi (hoặc admin với các route admin); truy cập source qua quyền KB (AR-4, AR-7).

---

## 15. Giao diện người dùng

Khu vực chat theo layout next-chats của RAGFlow cho khoảng 80% trải nghiệm *(quyết định của chủ dự án)*: danh sách hội thoại bên trái, hộp chat ở giữa, cùng cách hiển thị tin nhắn, markdown và ô nhập liệu. Các phần mới nằm bên dưới **(thiết kế của tác giả)**. Tái sử dụng: `components/next-message-item`, `components/document-preview`, `@monaco-editor/react`, `react-resizable-panels` [ref: ragflow/web].

### 15.1 Màn hình chat của Agent

```
┌──────────────┬──────────────────────────────────┬──────────────────────────────┐
│ Conversations│ [opencode ▾] api-service @a1b2c3d │ [Plan] [Files] [Artifacts]   │
│ (RAGFlow     │ KB: Eng Wiki ×   model: gpt-x ▾   │                              │
│  list; Agent │ ● Running · 4m12s · 182k tok [■ Stop]                           │
│  sessions    ├──────────────────────────────────┤ Plan                         │
│  have a      │ You: explain the auth flow and   │ ✔ Map repo structure         │
│  badge)      │      write it up as a docx       │ ◐ Trace login → token issue  │
│              │                                  │ ○ Draft auth-flow.docx       │
│ + New agent  │ ▸ Thinking (12s)                 │                              │
│   session    │ ▸ codegraph_explore login     ✔  │ Files                        │
│              │ ▸ rg "refreshToken"  14 hits  ✔  │ ▾ src/auth/                  │
│              │ ▾ Sub-agent: explore             │     login.ts                 │
│              │    ▸ read src/auth/jwt.ts     ✔  │     jwt.ts   ◀ selected      │
│              │ The flow starts in               │ ┌──────────────────────────┐ │
│              │ [src/auth/login.ts:42] where …   │ │40 │                      │ │
│              │                                  │ │41 │ export async function│ │
│              │ 📎 auth-flow.docx  ✓ clean [👁][⬇] │ │42▶│   login(req, res) {  │ │
│              ├──────────────────────────────────┤ └──────────────────────────┘ │
│              │ [Ask the agent…]        [Send ➤] │                              │
└──────────────┴──────────────────────────────────┴──────────────────────────────┘
```

| ID | Yêu cầu |
|---|---|
| UI-01 | **Hộp thoại tạo session Agent mới:** agent (mặc định opencode / pi), source (danh sách có tìm kiếm các source người dùng có thể đọc, kèm thời điểm snapshot mới nhất và trạng thái index; cho phép "none"), checkbox "Pull latest", KB (chọn nhiều, tùy chọn), model (từ FR-LLM-03). Nếu người dùng đang có sandbox sống, hiển thị "Your other session X will be saved and stopped" và yêu cầu xác nhận (FR-SBX-03). |
| UI-02 | **Thanh tiêu đề:** agent, tên source + snapshot key rút gọn (tooltip: key đầy đủ, thời điểm pull), các chip KB, bộ chọn model (vô hiệu hóa khi đang chạy run), nhãn trạng thái (`Queued #3`, `Starting…`, `Running`, `Idle`, `Stopped`, `Expired`, `Failed` kèm lý do), bộ đếm thời gian run, số token của run, nút **Stop run** khi đang chạy run (FR-SBX-10) và nút **Stop sandbox** bất cứ khi nào có sandbox đang sống (FR-API-05, hộp thoại xác nhận: "Save and shut down this sandbox?"). |
| UI-03 | **Hiển thị tin nhắn:** một lượt trả lời của assistant là danh sách dọc các khối theo thứ tự sự kiện: reasoning (mặc định thu gọn, hiển thị thời lượng), thẻ tool (icon theo loại tool: codegraph, grep/search, đọc tệp, bash, MCP rag, skill; tiêu đề một dòng; spinner/✔/✖ theo trạng thái; mở rộng để xem input và output, monospace, cắt bớt kèm "show more"), nhóm sub-agent (thu gọn được, thẻ tool lồng nhau, thụt lề tối đa 2 cấp rồi phẳng ra), và văn bản (markdown, dùng renderer hiện có). Văn bản đang stream được nối thêm tại chỗ. |
| UI-04 | **Trích dẫn mã:** trong văn bản của assistant, các token khớp `path:line` hoặc `path:line-line` mà `path` tồn tại trong `files.json` của snapshot session sẽ trở thành liên kết; click sẽ mở tab Files tại tệp đó, cuộn tới và tô sáng (các) dòng. Token không khớp vẫn là văn bản thường. Khối code inline có tiêu đề là đường dẫn hoạt động tương tự. |
| UI-05 | **Panel bên phải:** có thể kéo đổi kích thước (react-resizable-panels), thu gọn được, nhớ độ rộng theo người dùng; các tab Plan / Files / Artifacts; tab có badge khi nội dung thay đổi trong lúc đang ẩn. Trên màn hình < 1024 px, panel trở thành drawer. |
| UI-06 | **Tab Plan:** danh sách `todo.updated` mới nhất: icon theo trạng thái, mục đang in_progress được tô sáng, mục đã completed bị gạch ngang, bộ đếm "3/7". Trạng thái rỗng: "The agent has not made a plan for this run." Với pi khi không có tín hiệu từ extension todo: "Plan not available for pi." |
| UI-07 | **Tab Files:** cây snapshot tải lười (FR-API-07), ô lọc (chuỗi con của tên tệp), trình xem Monaco **chỉ đọc** với ngôn ngữ theo phần mở rộng, số dòng, tô sáng dòng từ UI-04, "Copy path", "Copy permalink" (`…?file=path#L42`). Tệp > 2 MiB hoặc nhị phân hiển thị "Not previewable". Tối đa 5 tệp mở dưới dạng tab. |
| UI-08 | **Tab Artifacts:** danh sách với tên, kích thước, thời gian, phiên bản, badge quét (`Scanning…`, `Clean`, `PII warning`, `Blocked – secret`, `Scan failed`), các hành động Preview / Download / Delete; "Download all (zip)". Preview mở một modal dùng `document-preview`; văn bản/code mở trong Monaco. Tải xuống với `PII warning` hiển thị hộp thoại xác nhận kèm loại thực thể và số lượng. `Blocked` hiển thị các phát hiện đã che và "Ask an admin to release". |
| UI-09 | **Chip artifact** bên dưới tin nhắn của assistant (tên, badge quét, preview, download). |
| UI-10 | **Trạng thái hàng đợi:** ô nhập chat bị vô hiệu hóa; banner "All agent sandboxes are busy. You are #3 in the queue." kèm nút Cancel. |
| UI-11 | **Session đã hết hạn:** lịch sử chỉ đọc; banner "This session's workspace was deleted after 7 days." kèm nút "Start new session with same settings". |
| UI-12 | **Lỗi:** vượt giới hạn, agent crash, lỗi mạng sandbox, mất state: thông báo hệ thống nội tuyến trong chat, có giải thích đơn giản và hành động tiếp theo. |
| UI-13 | Khả năng truy cập: thẻ tool và tab điều hướng được bằng bàn phím; thay đổi trạng thái được thông báo qua vùng `aria-live="polite"`; màu sắc không phải là dấu hiệu trạng thái duy nhất (icon + chữ). |
| UI-14 | i18n: mọi chuỗi mới đi qua cơ chế i18n hiện có (vi, en). |

### 15.2 Màn hình admin
| ID | Màn hình |
|---|---|
| UI-A1 | **Code sources** (tab "Code sources" trong cài đặt KB dành cho người sửa KB; trang admin liệt kê source của mọi KB với cùng các hành động): danh sách (tên, loại, branch, schedule, snapshot mới nhất, trạng thái, trạng thái index, kích thước), tạo/sửa kết nối git (kèm "Test connection"), upload zip (có tiến trình), Pull now, lịch sử snapshot với trạng thái/lỗi, xóa. |
| UI-A2 | **Sandbox đang chạy:** bảng (người dùng, session, agent, trạng thái, thời điểm bắt đầu, thời gian nhàn rỗi, CPU/mem nếu có, số token của run này, env), lọc theo trạng thái, Kill (có xác nhận). Đầu trang: số lượng đang sống / `maxRunningSandboxes`, độ dài hàng đợi. |
| UI-A3 | **Cài đặt Agent:** số sandbox đang chạy tối đa, kích thước warm pool, tài nguyên (trần CPU/RAM/disk cho mỗi sandbox), bộ hẹn dừng khi nhàn rỗi (mặc định 30 phút), thời gian chạy tối đa mỗi run (mặc định 4 giờ), phiên bản image (chỉ hiển thị + setting), các agent được bật, các skill được bật (danh sách checkbox từ danh mục skill của image), các model được bật cho agent, hành động PII (warn/block), lưu giữ (hiển thị: 7 ngày, cố định). |
| UI-A4 | **Artifact bị chặn:** danh sách `secret_blocked`/`scan_failed`, các phát hiện đã che, Release (kèm lý do) / Delete. |
| UI-A5 | **Nhật ký kiểm toán:** tìm kiếm theo người dùng, session, hành động, ngày; xuất CSV. |

---

## 16. Kiểm toán, sử dụng và khả năng quan sát

| ID | Yêu cầu |
|---|---|
| FR-AUD-01 | Các hành động kiểm toán: tạo/tiếp tục/dừng/kill session, bắt đầu/kết thúc run (kèm token), mọi `tool.finished` (tên tool, tiêu đề, input đã cắt ≤ 1 KiB, trạng thái — không ghi output), tạo/tải xuống/xóa/cho phát hành artifact, tạo/pull/xóa source, thay đổi settings. |
| FR-AUD-02 | Token usage theo run, session, người dùng và model có thể xem trên dashboard token-usage (SPEC-TOKDASH-001) bằng cách lọc theo `ragRequestId = runId` và thuộc tính sự kiện mới `feature = 'agent'` **(quyết định của tác giả; cần thêm `feature` vào sự kiện usage — phối hợp với spec đó)**. |
| FR-AUD-03 | Số liệu: sandbox đang sống, độ dài và thời gian chờ hàng đợi, độ trễ khởi động sandbox (p50/p95, lạnh và từ pool), thời lượng run, số lượng kết quả run, độ trễ và lỗi của LLM proxy, độ trễ và kết quả quét, số lần bridge kết nối lại, số lần dọn dẹp mồ côi. |
| FR-AUD-04 | Log: có cấu trúc, kèm `sessionId`, `runId`, `sandboxId`; không bao giờ ghi token, URL đã ký trước, nội dung prompt hoặc completion. |

---

## 17. Yêu cầu phi chức năng

| ID | Yêu cầu |
|---|---|
| NFR-01 | Độ trễ khởi động và tiếp tục: theo mục tiêu ở §6.2. |
| NFR-02 | Sự kiện stream đầu tiên hiển thị được trên FE ≤ 1 s sau khi agent phát ra (p95). |
| NFR-03 | Các pod BE không giữ trạng thái: toàn bộ trạng thái session nằm trong PostgreSQL/Redis/S3; bất kỳ pod nào cũng có thể phục vụ bất kỳ kết nối FE hoặc bridge nào. Bridge kết nối lại tới một pod khác MUST hoạt động (FR-BRG-01). |
| NFR-04 | Cô lập lỗi: OpenSandbox bị sập → session mới chuyển thành `failed: sandbox_unavailable`, các chat hiện có vẫn đọc được; chat RAG thông thường không bị ảnh hưởng. |
| NFR-05 | Rà soát bảo mật trước khi đưa lên production, bao gồm: kiểm thử thực thi egress (AC-05), xử lý token, giải nén zip, kiểm tra truy cập đa người thuê, cấu hình Kata. |
| NFR-06 | Cùng một build BE cho on-prem và AKS; chỉ khác nhau ở cấu hình OpenSandbox và settings. |
| NFR-07 | Mọi thành phần mã nguồn mở đều là MIT hoặc Apache-2.0 (FR-IMG-07 kiểm soát cho image; builder kiểm tra các dependency BE/FE được thêm bởi tính năng này). |

---

## 18. Kiểm thử chấp nhận

| ID | Given / When / Then |
|---|---|
| AC-01 | Given max running = 1 và người dùng A đang chạy, when người dùng B tạo session, then B là `queued #1` và tự động bắt đầu khi sandbox của A dừng (dừng khi nhàn rỗi hoặc dừng thủ công). |
| AC-02 | Given người dùng A có session đang chạy S1, when A bắt đầu S2, then UI hỏi xác nhận, S1 được lưu và dừng, S2 khởi động; A không bao giờ có hai sandbox sống. |
| AC-03 | Given một git source có schedule, when remote branch có commit mới, then sau lần pull theo lịch tiếp theo, một snapshot mới đạt `ready` với `indexed = true`, và một session mới dùng nó. |
| AC-04 | Given một zip chứa `../evil` và một zip-bomb 10 GB, when được upload, then cả hai đều bị từ chối với lỗi rõ ràng và không có gì được ghi ra ngoài thư mục làm việc. |
| AC-05 | Given một sandbox đang chạy, when agent chạy `curl https://example.com`, `curl https://1.1.1.1`, `pip install requests`, then tất cả đều thất bại; các lệnh gọi tới LLM proxy, bridge hub, `/agent/mcp` và object store thành công. |
| AC-06 | Given một sandbox đang chạy, when agent chạy `env`, đọc mọi tệp dưới `/` và `~`, then không tìm thấy API key nhà cung cấp, credential git, khóa S3 hay token Entra nào. |
| AC-07 | Given một session opencode trên một repo, when người dùng hỏi "who calls `login`?", then stream hiển thị một thẻ tool codegraph, câu trả lời có trích dẫn `path:line`, và click vào đó mở tệp tại dòng đó. |
| AC-08 | Given một run opencode tạo danh sách todo, then tab Plan hiển thị các mục và cập nhật trạng thái của chúng theo thời gian thực. |
| AC-09 | Given người dùng yêu cầu bản tóm tắt pptx của KB, when run kết thúc, then `/workspace/out/*.pptx` xuất hiện như một artifact, được quét, xem trước được trên UI và tải xuống được. |
| AC-10 | Given một artifact chứa khóa kiểu AWS, then nó là `secret_blocked`, người dùng không tải xuống được, và khi admin cho phát hành thì nó tải xuống được và được kiểm toán. |
| AC-11 | Given một artifact chứa email và số điện thoại, then nó là `pii_warn` và việc tải xuống yêu cầu xác nhận hộp thoại. |
| AC-12 | Given một session đã dừng 3 ngày trước, when người dùng gửi tin nhắn, then một sandbox mới khôi phục state, agent nhớ cuộc hội thoại trước đó, các artifact trước đó được liệt kê và có mặt trong `/workspace/out`, và không artifact nào có phiên bản mới trừ khi agent đã thay đổi nó. |
| AC-13 | Given một session đã dừng 8 ngày trước, then nó là `expired`, artifact và state của nó không còn trên S3, và lịch sử chat vẫn đọc được. |
| AC-14 | Given một session nhàn rỗi 30 phút, then state của nó được lưu, sandbox bị xóa và slot được giải phóng; given BE ngừng hoạt động 45 phút, then OpenSandbox đã tự xóa sandbox; given một run vẫn đang hoạt động sau 4 giờ, then nó bị hủy và kết thúc với `limit_exceeded`; given người dùng bấm Stop sandbox, then state được lưu và slot được giải phóng. |
| AC-15 | Given một tab trình duyệt mất kết nối 30 giây trong lúc run, when nó kết nối lại, then không sự kiện nào bị mất hoặc bị lặp trong cuộc hội thoại được hiển thị. |
| AC-16 | Given pod BE đang giữ kết nối bridge bị kill, then bridge kết nối lại tới một pod khác và run tiếp tục mà không mất sự kiện. |
| AC-17 | Given người dùng B, when B yêu cầu session, sự kiện, tệp hoặc artifact của người dùng A theo id, then mọi endpoint đều trả về 404. |
| AC-18 | Given cùng cấu hình ngoại trừ phần runtime của OpenSandbox, then AC-01..AC-17 đều pass trên cả on-prem Docker+Kata và AKS+Kata. |
| AC-19 | Given một session pi, then văn bản, reasoning, tool call và artifact được stream và hoạt động; tab Plan hoặc hiển thị danh sách của extension todo, hoặc "Plan not available for pi". |
| AC-20 | Given một sandbox mồ côi (dòng session đã bị xóa), then reconciler xóa nó trong vòng 2 phút. |
| AC-21 | Given phiên bản opencode và pi đã ghim, một CI contract test khởi động từng agent trong image với một LLM giả và kiểm tra: config nạp không có diagnostics, một prompt stream được văn bản và sự kiện tool, `todowrite` tạo ra `todo.updated`, một lệnh gọi `subagent` tạo ra `subagent.started/finished`, interrupt hoạt động, không có `permission.asked`/`form.created` nào chặn run, và một session được tiếp tục sẽ chạy tiếp. Nâng cấp bất kỳ agent nào đều yêu cầu test này pass. |

---

## 19. Quyết định và điểm còn mở

### 19.1 Quyết định của chủ dự án
| ID | Quyết định |
|---|---|
| D-1 | Agent đa dụng với sandbox; hiểu mã nguồn và sinh tài liệu là hai cách sử dụng của nó. |
| D-2 | Mã nguồn đưa vào qua kết nối git hoặc upload zip, được lưu trên S3; được pull theo lịch hoặc theo yêu cầu; sandbox đọc từ S3. |
| D-3 | Mỗi người dùng chỉ có một sandbox tại một thời điểm; số sandbox đang chạy tối đa toàn cục là một setting. |
| D-4 | Hai mô hình triển khai: on-prem với số máy hạn chế, và AKS với tự động co giãn. |
| D-5 | Chỉ mã nguồn mở theo MIT hoặc Apache-2.0; ưu tiên mã nguồn mở có sẵn → OpenSandbox. |
| D-6 | Skill: `anthropics/skills` của Anthropic. |
| D-7 | Giao diện chat ~80% giống RAGFlow; phần còn lại do tác giả thiết kế. |
| D-8 | Tiếp tục các session đã dừng: có. |
| D-9 | Agent không sửa mã nguồn; không có patch/diff/PR. |
| D-10 | Chỉ dừng khi nhàn rỗi sau 30 phút để tiết kiệm tài nguyên; một giới hạn an toàn 4 giờ cho mỗi run; không có giới hạn token; người dùng có thể dừng run hoặc sandbox từ UI. Trần sandbox 2 vCPU / 4 GiB RAM / 20 GiB disk (setting). |
| D-11 | Nhật ký kiểm toán: có, bao gồm sử dụng token. |
| D-12 | Mọi dữ liệu tạm và artifact được giữ ≤ 7 ngày để tiết kiệm lưu trữ. |
| D-13 | Quét PII trên artifact: có. |
| D-14 | Toàn quyền bên trong sandbox vì internet bị tắt; không phê duyệt từng bước. |
| D-15 | Agent đọc KB RAG qua một endpoint MCP chỉ đọc do BE host (`/agent/mcp`), không qua MCP Gateway. |
| D-16 | opencode v2 (ghim phiên bản v2.4.5). |

### 19.2 Điểm còn mở (của chủ dự án)
| ID | Câu hỏi | Mặc định nếu chưa có trả lời |
|---|---|---|
| O-1 | Các host on-prem phải hỗ trợ KVM cho Kata (bare metal hoặc nested virtualisation). Điều đó có sẵn không? Nếu không, phương án dự phòng là gVisor + tường lửa egress ở cấp host bên ngoài OpenSandbox, điều mà spec này chưa mô tả. | Giả định KVM có sẵn. |
| O-2 | Quy mô (số người dùng, số session đồng thời điển hình) | Các giá trị ở §1.5. |
| O-3 | Hành động mặc định của `pii_warn`: warn hay block | warn. |

---

## 20. Để builder quyết định

- Redis hay PostgreSQL cho khóa quota (FR-SBX-04); presigned redirect hay streaming cho tải xuống (FR-ART-04); chiến lược phục vụ nội dung tệp snapshot (§14).
- Thư viện trích xuất văn bản trong scanner; các custom recognizer của Presidio ngoài các thực thể đã liệt kê.
- Hình dạng chính xác của sự kiện và payload của opencode v2.4.5 (xác minh với `packages/protocol/openapi.json` ở tag đó), đặc biệt là chỗ `sessionID` của child xuất hiện trong kết quả tool `subagent`; hình dạng chính xác của sự kiện extension `todo`/`subagent` của pi.
- Việc index codegraph có thể di dời được hay không (FR-SRC-09).
- Các tool RAG MCP của agent có thể dùng chung một module với RAG MCP server của MCP Gateway hay không (FR-LLM-05), và schema output chính xác của tool.
- Danh sách các loại provider trong ứng dụng RAG và adapter của proxy cho từng loại (FR-LLM-04).
- Manifest Kubernetes, Helm values, TOML của OpenSandbox cho từng môi trường; pipeline CI cho image.
- Cấu trúc component UI và quản lý state trong FE kiểu RAGFlow.

---

## 21. Bản đồ tham chiếu (chỉ để hiểu)

| Chủ đề | Ở đâu |
|---|---|
| Layout chat RAGFlow, message item, document preview | `ragflow/web/src/pages/next-chats/`, `ragflow/web/src/components/next-message-item/`, `ragflow/web/src/components/document-preview/` |
| Sandbox thực thi code của RAGFlow (đoạn ngắn; để đối chiếu, không tái sử dụng) | `ragflow/agent/sandbox/` |
| Vòng đời OpenSandbox và API execd | github.com/opensandbox-group/OpenSandbox `specs/sandbox-lifecycle.yml`, `specs/execd-api.yaml`, `docs/architecture/network/egress.md`, `docs/guides/secure-container.md` |
| agent-sandbox trên AKS với Kata | agent-sandbox.sigs.k8s.io/docs/use-cases/examples/kata-aks/ |
| opencode v2 HttpApi, sự kiện, config, permissions, skills, sub-agent | github.com/anomalyco/opencode tại tag `v2.4.5`: `packages/protocol/openapi.json`, `packages/core/src/config/`, `packages/core/src/tool/plugin/{subagent,todo}.ts`, `packages/core/src/permission.ts`, `packages/server/src/` |
| pi RPC, sự kiện, models, MCP, skills, extensions | github.com/earendil-works/pi `packages/coding-agent/docs/{rpc,json,models,mcp,skills}.md`, `examples/extensions/` |
| codegraph | github.com/colbymchenry/codegraph |
| Bộ ghi nhận token usage | `specification/token-dashboard/2026-12-03-token-dashboard-design.en.md` |
| MCP Gateway (vì sao agent không dùng nó: §5.4, ADR-10; danh mục tool RAG để đối chiếu: §6.2) | `specification/mcp/2026-12-03-mcp-gateway-design.en.md` |
