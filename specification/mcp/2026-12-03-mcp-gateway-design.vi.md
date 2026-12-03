# SRS — MCP Gateway (RAG MCP Server + Kết nối MCP bên ngoài)

| Field | Value |
|---|---|
| Document ID | SPEC-MCPGW-001 |
| Version | 1.2 (bản nháp) |
| Date | 2026-12-03 |
| Audience | Agent triển khai và kỹ sư |
| Language | Tiếng Việt (bản tiếng Anh `2026-12-03-mcp-gateway-design.en.md` là bản chuẩn khi có mâu thuẫn) |
| Status | Chờ owner phê duyệt |

**Thay đổi ở 1.1:** nhắm tới MCP revision 2026-07-28 (lõi stateless); tích hợp RAG qua RAG API bằng API key; principal không phải người được gắn vào SSO integration account (ứng dụng RAG không có service account); sáu lỗi được sửa từ review (scheme của redirect, spam pending-client, leo thang quyền do gắn account, idempotency của approval, deferred call tool, thu hồi implicit grant); refresh dựa trên Entra; ghim định nghĩa tool (tool-definition pinning); thu hẹp phạm vi và tách thành hai kế hoạch triển khai.

**Thay đổi trong 1.2:** gateway gọi RAG API **với tư cách user bằng Entra access token** (on-behalf-of) cho principal là người thật; RAG API key chỉ được giữ cho thao tác hệ thống và để hành động như các integration account trong allowlist (§5.4).

---

## 0. Quy ước

- Các từ khóa **MUST**, **MUST NOT**, **SHOULD**, **SHOULD NOT**, **MAY** theo RFC 2119. Các từ khóa này giữ nguyên tiếng Anh, viết hoa, trong toàn bộ tài liệu theo RFC 2119.
- Mã yêu cầu:
  - `FR-AUTH-nn`: định danh và phân quyền
  - `FR-IN-nn`: Tính năng 1, RAG MCP server inbound
  - `FR-OUT-nn`: Tính năng 2, kết nối MCP outbound ra bên ngoài
  - `FR-MON-nn`: giám sát và audit
  - `UI-nn`: giao diện người dùng
  - `NFR-nn`: yêu cầu phi chức năng
  - `AC-nn`: kiểm thử chấp nhận
- Thẻ sở hữu thành phần:
  - **[GW]**: xây dựng trong service MCP Gateway mới.
  - **[RAG]**: xây dựng trong ứng dụng RAG hiện có (công việc tích hợp).
  - **[RAG-EXISTING]**: năng lực sẵn có của ứng dụng RAG được sử dụng và MUST NOT bị thay đổi.
- `ws` = workspace ID của ứng dụng RAG. Mọi timestamp theo UTC ISO-8601. Mọi ID là chuỗi opaque; gateway sinh UUIDv7.
- Mọi giá trị mặc định trong tài liệu này là cấu hình được, trừ khi ghi chú *(fixed)*.
- "MCP spec" nghĩa là revision **2026-07-28** của Model Context Protocol, trừ khi nêu revision khác.
- `[ref: X]` trỏ đến implementation tham chiếu trong repo này mà hành vi được rút ra. Chỉ dùng để hiểu; không được sao chép code. Các repo tham chiếu có trước MCP 2026-07-28; khi chúng mâu thuẫn với MCP spec, MCP spec có hiệu lực.

---

## 1. Mục đích và phạm vi

### 1.1 Mục đích
Cung cấp một service mới, **MCP Gateway**, để:
1. **(Tính năng 1, inbound)** expose các knowledge base (KB) hiện có của ứng dụng RAG dưới dạng MCP server cho AI agent bên ngoài và hệ thống backend. Xác thực dùng Microsoft Entra ID (SSO). Service thực thi phân quyền và cung cấp giám sát kết nối cùng audit.
2. **(Tính năng 2, outbound)** quản lý kết nối từ ứng dụng RAG đến MCP server bên ngoài và cho phép agent của ứng dụng RAG gọi tool của chúng dưới sự kiểm soát về credential, policy và approval.

### 1.2 Trong phạm vi
- Service gateway (mọi mục [GW]).
- Yêu cầu tích hợp trên ứng dụng RAG (mục [RAG]): trang admin/user UI, BFF proxy, hook của agent-runtime, chat card, và các thao tác API ở §9.4.

### 1.3 Ngoài phạm vi (v1)
- Nhiều Entra tenant (chỉ single tenant).
- Tool ghi trên inbound server (`add/update/delete_document`). Tên đã được dành riêng.
- MCP resources, prompts, sampling, elicitation, tasks, và `subscriptions/listen` trên inbound server.
- Thay đổi mô hình phân quyền của ứng dụng RAG. Loại user tài khoản dịch vụ (service-account) trong ứng dụng RAG.
- Transport `stdio` và HTTP+SSE kiểu cũ cho external server.
- Cảnh báo/thông báo, hướng dẫn sử dụng do LLM sinh ra, chế độ audit băm (hashed audit mode).
- Các chức năng API gateway đa dụng.

### 1.4 Anti-requirement (MUST NOT xảy ra)
- AR-1: Một static secret bị lộ làm lộ toàn bộ endpoint như đường truy cập *chính*.
- AR-2: Gateway tự lưu trữ hoặc đánh giá ACL của KB.
- AR-3: Secret hoặc token xuất hiện trong bất kỳ API response, dòng log, trace attribute hoặc audit record nào.
- AR-4: Agent thực thi tool ghi hoặc tool phá hủy bên ngoài mà không có quyết định policy cho phép.

### 1.5 Thuật ngữ

| Term | Definition |
|---|---|
| Endpoint | Một instance MCP server inbound đã được publish trong một workspace. Có KB scope, tool allowlist và giới hạn. URL `https://{GW_HOST}/mcp/{endpointId}`. |
| MCP client | Ứng dụng kết nối đến endpoint (Claude Desktop, VS Code, Copilot Studio, custom agent). |
| Principal | Danh tính người gọi: `user`, `service_principal`, hoặc `api_key`. |
| Integration account | Một user SSO thông thường của ứng dụng RAG (một Entra account chuyên dụng) mà org admin đã đưa vào allowlist trong gateway để dùng cho các principal không phải người. Quyền KB của account này được cấp trong ứng dụng RAG giống hệt mọi user khác. |
| Grant | Sự đồng ý của user cho một cặp (MCP client, endpoint). |
| Token family | Chuỗi refresh token xoay vòng bắt nguồn từ một lần authorization. |
| Connection | Một external MCP server đã đăng ký (Tính năng 2). |
| Credential mode | Cách một connection xác thực: `none`, `shared`, hoặc `per_user`. |
| Tool policy | Thiết lập theo từng tool trên một connection: cờ enabled, mức rủi ro, quy tắc approval. |
| Agent binding | Connection và tool nào mà agent của ứng dụng RAG được dùng, và ở mức truy cập nào. |

---

## 2. Bối cảnh hệ thống

### 2.1 Thành phần

```
                ┌──────────────────── Microsoft Entra ID (single tenant) ───────────────────┐
                │  OIDC user sign-in · client credentials · JWKS                             │
                └──────────▲─────────────────────────▲──────────────────────────────────────┘
                           │                         │
MCP clients ─HTTPS─► ┌─────┴─────────────────────────┴─────┐  HTTPS    ┌──────────────────────────┐
                     │            MCP GATEWAY [GW]         │ user Entra│ RAG APP (existing)        │
                     │ Auth facade (OAuth 2.1 AS)          │◄─token /─►│ [RAG-EXISTING] SSO users, │
                     │ Inbound MCP server  /mcp/{id}       │  API key  │  workspaces, KBs, perms,  │
                     │ Outbound connection manager         │ (private) │  retrieval, agents, API   │
External MCP ◄HTTPS─ │ Admin API /admin/v1 (via RAG BFF)   │           │ [RAG] admin/user pages,   │
servers              │ Internal API /internal/v1           │           │  BFF proxy, agent-runtime │
                     │ Rate limiter · Audit · Secret vault │           │  hook, chat cards         │
                     └───────┬───────────────┬─────────────┘           └──────────────────────────┘
                             │               │
                        Gateway DB         Redis (rate limit, OAuth state, revocation
                        (relational)        pub/sub, refresh leases, activity counters)
```

### 2.2 Ma trận sở hữu

| Capability | GW | RAG | Entra |
|---|---|---|---|
| OAuth AS facade, client registration, consent page, token issuance | ✔ | | xác thực user |
| Inbound MCP protocol, tool dispatch, rate limit, activity tracking | ✔ | | |
| KB permission evaluation, retrieval, document read, `ask` | | ✔ (existing) | |
| User directory (SSO accounts), KB grants | | ✔ (existing) | groups |
| Integration-account allowlist; SP/key → account binding | ✔ | | |
| Outbound MCP clients, credentials, OAuth to external, SSRF guard | ✔ | | |
| Tool policy evaluation, approval records | ✔ | | |
| Admin/user UI pages, chat cards | | ✔ (trang mới) | |
| Agent loop calling external tools | | ✔ (hook) | |
| Audit store and metrics | ✔ | | |

---

## 3. Ràng buộc và giả định

| ID | Constraint / assumption |
|---|---|
| C-1 | IdP là Microsoft Entra ID với single tenant (`ENTRA_TENANT_ID`). |
| C-2 | Revision của MCP protocol là **2026-07-28** (lõi stateless: không có handshake `initialize`, không có protocol session). Transport là Streamable HTTP ở cả hai chiều. Các revision cũ được xử lý theo FR-IN-04 (inbound) và FR-OUT-05 (outbound). |
| C-3 | Xác thực inbound tuân theo MCP 2026-07-28 Authorization spec: RFC 9728 protected-resource metadata, RFC 8414 AS metadata, OAuth 2.1, PKCE S256, RFC 8707 resource indicators, RFC 9207 `iss`, Client ID Metadata Documents (CIMD) được ưu tiên, DCR đã deprecated. |
| C-4 | Entra không hỗ trợ CIMD, RFC 7591 DCR, hay `resource` audience tùy ý. Do đó gateway MUST tự triển khai authorization server của mình (facade) và chỉ dùng Entra để xác thực user. |
| C-5 | Ứng dụng RAG là nguồn sự thật duy nhất cho user, workspace, KB và phân quyền. Mô hình phân quyền của nó MUST NOT bị sửa đổi. |
| C-6 | Ứng dụng RAG **chỉ có SSO user account**; không có loại service account. Các principal không phải người (SP, API key) MUST được gắn với một **integration account** SSO (xem glossary). Quyền là những gì ứng dụng RAG cấp cho account đó. |
| C-7 | Gateway gọi RAG API **với tư cách end user bằng Entra access token** bất cứ khi nào principal là một user người thật. API key chỉ dùng cho thao tác hệ thống, để hành động như integration account, và cho các lời gọi RAG → gateway (§5.4). |
| C-8 | Kiến trúc: một service gateway tách biệt (ADR-1). |
| A-1 | RAG API cung cấp các thao tác ở §9.4, **chấp nhận Entra Bearer access token** (kiểm tra chữ ký, issuer, audience, tenant và scope, và xác định user theo `oid`) *(owner đã xác nhận)*, và cho phép gateway API key hành động như user **chỉ** với các integration account trong allowlist. Xác minh chi tiết là bước 0 của triển khai (§16). Nếu thiếu thao tác nào, đội RAG thêm một adapter MUST NOT thay đổi ngữ nghĩa phân quyền. |
| A-2 | Entra admin consent có sẵn để tạo các app registration ở §5.1. |
| A-3 | Ứng dụng RAG cung cấp URL template deep-link cho KB, document và chunk. |
| A-4 | Ứng dụng RAG phản ánh việc tài khoản Entra bị vô hiệu hóa chậm nhất ở lần đăng nhập SSO tiếp theo của user. Gateway không chỉ dựa vào điều này (FR-AUTH-09). |

---

## 4. Quyết định kiến trúc

| ID | Decision | Alternatives rejected | Rationale |
|---|---|---|---|
| ADR-1 | Service MCP Gateway tách biệt *(quyết định của owner)* | A: module trong backend RAG (kiểu WeKnora/RAGFlow). C: module RAG đặt sau Azure APIM | Scale độc lập và cô lập lỗi; bề mặt MCP hướng internet được tách khỏi ứng dụng lõi. APIM không thể cung cấp facade. |
| ADR-2 | Gateway sở hữu cả MCP inbound và outbound | Outbound nằm trong ứng dụng RAG | Một MCP stack, secret vault, SSRF guard, rate limiter và audit trail. Ứng dụng RAG không bao giờ giữ credential bên ngoài. |
| ADR-3 | OAuth AS facade đặt trước Entra | Chỉ dùng token của Entra | Bị ép buộc bởi C-4. Không có CIMD/DCR thì các MCP client phổ biến không thể kết nối. |
| ADR-4 | Vẫn chấp nhận trực tiếp Entra token (aud = gateway API) | Chỉ facade | Agent nội bộ dùng MSAL và service principal đã có sẵn Entra token. |
| ADR-5 | Truy cập chính là theo từng user; SP là thứ yếu; API key là phương án dự phòng, mặc định tắt *(quyết định của owner)* | Static endpoint token làm truy cập chính (WeKnora) | Đáp ứng AR-1. |
| ADR-6 | Admin UI nằm trong ứng dụng RAG; trình duyệt gọi gateway qua RAG app BFF | Một UI do gateway host; trình duyệt gọi gateway trực tiếp | Một UI và một session; không có CORS. Gateway chỉ host trang OAuth consent và trang lỗi. |
| ADR-7 | Credential mode `shared` và `per_user` theo từng connection *(quyết định của owner)* | Chỉ một mode | Khớp với hỗn hợp principal. |
| ADR-8 | Principal không phải người được gắn vào SSO integration account nằm trong allowlist *(ràng buộc C-6 của owner)* | Danh sách KB lưu trong gateway; loại service-account mới trong RAG | Đáp ứng C-5 và AR-2 mà không thay đổi ứng dụng RAG. |
| ADR-9 | Inbound server là stateless theo MCP 2026-07-28 *(quyết định của owner: MCP mới nhất)* | Protocol session lưu trong Redis | Spec đã bỏ session. "Ai đang kết nối" được suy ra từ hoạt động request (FR-MON-01). |
| ADR-10 | Lời gọi GW → RAG cho user người thật mang Entra access token của chính user cho RAG API (on-behalf-of) *(quyết định của owner)* | (a) API key + header thuần `X-Act-As-User` cho mọi người (kiểu AnythingLLM): key có thể mạo danh bất kỳ user nào. (b) API key + JWT của user do gateway ký: ứng dụng RAG vẫn phải tin gateway. (c) Chuyển tiếp token của MCP client: bị MCP spec cấm và sai audience. | Ứng dụng RAG tự xác minh user từ token do Microsoft ký; không tồn tại credential nào đọc được dữ liệu của mọi user; chính sách Entra áp dụng xuyên suốt từ đầu đến cuối. |
| ADR-11 | Principal không phải người và thao tác hệ thống dùng RAG API key chỉ được hành động như các integration account trong allowlist | Một lần đăng nhập cho mỗi integration account | Không có Entra user nào hiện diện cho SP và inbound API key. Giới hạn act-as giúp key bị lộ chỉ ảnh hưởng tới vài integration account. |

---

## 5. Định danh và phân quyền [GW]

### 5.1 Entra app registration (điều kiện tiên quyết khi triển khai)

| Registration | Type | Configuration |
|---|---|---|
| `mcp-gateway-api` | Web API | App ID URI `api://mcp-gateway`. Manifest `requestedAccessTokenVersion: 2` (BẮT BUỘC dùng token v2; gateway xác thực `iss` và `azp` của v2). Delegated scope `MCP.Access`. App role `MCP.Access` (Application). App role `Gateway.Admin`, `Gateway.Auditor` (User). |
| `mcp-gateway-api` (credential) | — | Cùng registration này cũng giữ một client secret hoặc certificate, vì nó thực hiện on-behalf-of exchange (§5.4). Delegated API permission trên `rag-app-api` / `RAG.Access`, đã được admin consent. |
| `mcp-gateway-signin` | Confidential web client | Redirect URI `https://{GW_HOST}/oauth/entra/callback`. Scopes `openid profile email offline_access api://rag-app/RAG.Access`. Delegated API permission trên `rag-app-api` / `RAG.Access`, đã được admin consent. Client secret hoặc certificate nằm trong secret vault. |
| `rag-app-api` [RAG] | Registration ứng dụng RAG hiện có | Expose delegated scope `RAG.Access` dưới App ID URI `api://rag-app` (tên thực tế được cố định ở bước 0). `requestedAccessTokenVersion: 2`. Hai gateway app là các pre-authorized client application. |

### 5.2 Các endpoint OAuth của gateway

| ID | Endpoint | Requirement |
|---|---|---|
| FR-AUTH-01 | `GET /.well-known/oauth-protected-resource/mcp/{endpointId}` | MUST trả về `{"resource":"https://{GW_HOST}/mcp/{endpointId}","authorization_servers":["https://{GW_HOST}"],"scopes_supported":["mcp:tools"],"bearer_methods_supported":["header"],"resource_name":"<endpoint name>"}`. `offline_access` MUST NOT xuất hiện trong `scopes_supported`. Trả về 404 nếu endpoint không tồn tại hoặc đã bị xóa. |
| FR-AUTH-02 | `GET /.well-known/oauth-authorization-server` | MUST trả về metadata RFC 8414 với `issuer` (`https://{GW_HOST}`), `authorization_endpoint`, `token_endpoint`, `revocation_endpoint`, `response_types_supported:["code"]`, `grant_types_supported:["authorization_code","refresh_token"]`, `code_challenge_methods_supported:["S256"]`, `token_endpoint_auth_methods_supported:["none","client_secret_basic","client_secret_post"]`, `client_id_metadata_document_supported:true`, `authorization_response_iss_parameter_supported:true`, và `registration_endpoint` chỉ khi DCR được bật (FR-AUTH-03). |
| FR-AUTH-03 | Đăng ký client | Ba cơ chế. **(a) CIMD (MUST hỗ trợ):** nếu `client_id` là URL `https`, gateway MUST tải metadata document (có SSRF guard, timeout 5 s, tối đa 64 KB, cache 24 h), kiểm tra `client_id` trong document bằng đúng URL của document, và coi client là `registration_type=cimd`. **(b) Pre-registration (MUST hỗ trợ):** org admin tạo bản ghi client (dùng cho Entra app và các client nội bộ cố định). **(c) DCR `POST /oauth/register` (MAY, đã bị MCP spec deprecate):** bật bằng org setting `dcr_enabled` (mặc định true, dành cho client chưa hỗ trợ CIMD). RFC 7591; `application_type` là BẮT BUỘC; rate limit 10 lần đăng ký mỗi IP mỗi giờ. Mọi cơ chế đều tạo một dòng `mcp_clients` toàn cục. |
| FR-AUTH-04 | Xác thực redirect URI | Mỗi `redirect_uri` MUST thuộc một trong các loại: URL `https`; `http://127.0.0.1` hoặc `http://localhost` với cổng bất kỳ (loopback); private-use scheme theo dạng reverse-domain (RFC 8252 §7.1, scheme MUST chứa `.`). Các scheme `javascript`, `data`, `file`, `vbscript`, `blob`, và `about` MUST bị từ chối. Tại thời điểm authorize, URI MUST khớp chính xác với URI đã đăng ký; chỉ có cổng loopback là được thay đổi. |
| FR-AUTH-05 | `GET /oauth/authorize` | Tham số bắt buộc: `response_type=code`, `client_id`, `redirect_uri` (FR-AUTH-04), `code_challenge`, `code_challenge_method=S256`, `state`, `resource` (BẮT BUỘC; MUST bằng một URL endpoint đã tồn tại ở dạng canonical). Tùy chọn: `scope` (mặc định `mcp:tools`). Thứ tự xử lý: kiểm tra tham số → xác định endpoint và workspace → chuyển hướng sang Entra (OIDC auth code + PKCE + nonce; `prompt=select_account`; scope gồm `offline_access`) với một internal state có TTL 10 phút, lưu trong Redis. Việc phê duyệt client được đánh giá **sau** khi đăng nhập Entra (FR-AUTH-07). Khi `client_id`/`redirect_uri` không hợp lệ, MUST hiển thị trang lỗi và MUST NOT chuyển hướng. Các lỗi khác MUST chuyển hướng kèm `error`, `error_description`, `state`, và `iss`. |
| FR-AUTH-06 | `GET /oauth/entra/callback` | MUST xác thực state (chỉ dùng một lần), đổi code, và kiểm tra id_token: chữ ký qua JWKS, `iss` = `https://login.microsoftonline.com/{tid}/v2.0`, `aud`, `exp`, `nonce`, `tid == ENTRA_TENANT_ID`. Sau đó gọi RAG `ResolveUser(entra_oid)` (§9.4). Nếu không tìm thấy → gọi RAG `ProvisionUser` (quy tắc JIT sẵn có của ứng dụng RAG). Nếu RAG từ chối → trang lỗi `user_not_allowed`. User chỉ được khớp **theo `oid`**; MUST NOT dùng liên kết theo email. Sau đó, theo thứ tự: user đang active và không bị block (§5.6); client được phê duyệt (FR-AUTH-07); user có ≥1 KB truy cập được trong phạm vi endpoint (RAG `ListAccessibleKBs`), nếu không thì trang lỗi `no_access`; trang consent trừ khi đã có grant còn hiệu lực. Entra refresh token được lưu mã hóa cùng token family (FR-AUTH-09); chính nó cho phép gateway lấy RAG API token cho user này (§5.4). |
| FR-AUTH-07 | Phê duyệt client (theo workspace) | `mcp_clients` là toàn cục. `client_approvals(client_id, ws, status)` lưu trạng thái theo từng workspace. Việc kiểm tra chạy sau khi đăng nhập Entra, nên một bên chưa xác thực không thể tạo yêu cầu phê duyệt. Chính sách của **workspace của endpoint** được áp dụng: `open` → tự động phê duyệt; `admin_approval` (mặc định) → nếu chưa có dòng hoặc đang `pending`, tạo hoặc giữ một dòng `pending` ghi `requested_by` (user đã đăng nhập) và hiển thị trang "Waiting for admin approval"; `allowlist_only` → từ chối trừ khi `approved`. Trạng thái `blocked` → trang lỗi `client_blocked`. Quy tắc tiền phê duyệt: org setting `client_preapproval_rules` là danh sách `{client_id_regex, redirect_uri_regex}`. Client khớp sẽ được tự động phê duyệt ở mọi workspace. Quy tắc MUST khớp trên `client_id` (URL CIMD có thể kiểm chứng); `client_name` MUST NOT được dùng cho quyết định tin cậy. |
| FR-AUTH-08 | Trang consent | Hiển thị: tên và logo của client, host của client ID (với CIMD) và host của redirect, tên endpoint, tên workspace, danh sách tên tool được expose kèm mô tả một dòng, và display name của user. Nút: Deny (chuyển hướng với `error=access_denied`) và Allow (tạo dòng `grants`). Localize EN/VI theo `Accept-Language`. BẮT BUỘC có CSRF token. Trang MUST gửi `X-Frame-Options: DENY` và CSP `frame-ancestors 'none'`. |
| FR-AUTH-09 | `POST /oauth/token` | `authorization_code`: kiểm tra code (chỉ dùng một lần, TTL 60 s), PKCE, `redirect_uri`, `client_id`, và `resource` phải khớp với request authorize. Cấp access token (JWT, khóa gateway RS256/ES256, 15 phút) và refresh token (opaque, 256-bit, lưu dạng hash, sliding 30 ngày, tuyệt đối 90 ngày, xoay vòng mỗi lần dùng). `refresh_token`: xoay vòng. Việc tái sử dụng một refresh token đã xoay vòng MUST thu hồi toàn bộ family. **Mỗi lần refresh, gateway MUST đổi refresh token Entra đã lưu của family** cho scope `api://rag-app/RAG.Access` (và lưu refresh token đã xoay cùng RAG API access token mới, §5.4). Nếu Entra trả về `invalid_grant` hoặc `interaction_required` (tài khoản bị vô hiệu hóa, reset mật khẩu, Conditional Access, hết hạn MFA) → thu hồi family và trả về `invalid_grant`, để client authorize lại. Đồng thời kiểm tra lại khi refresh: user đang active (RAG `ResolveUser`), grant chưa bị thu hồi, client đã được phê duyệt, endpoint đang bật, user không bị block. |
| FR-AUTH-10 | Claim của access token | `iss`=gateway, `sub`=RAG user ID, `aud`=URL endpoint, `client_id`, `ws`, `endpoint_id`, `entra_oid`, `scope`, `jti`, `iat`, `exp`, `sid` (ID của token family). |
| FR-AUTH-11 | `POST /oauth/revoke` | RFC 7009. Nhận access hoặc refresh token; thu hồi family. |
| FR-AUTH-12 | Entra token trực tiếp | `/mcp/*` MUST chấp nhận thêm Entra v2 access token có `aud ∈ {api://mcp-gateway, <api app client id>}`, `iss` = `https://login.microsoftonline.com/{tid}/v2.0`, và chữ ký/`exp`/`nbf` hợp lệ. Token **Delegated** (`scp` chứa `MCP.Access`): principal = user được xác định theo `oid`. `azp` MUST khớp một dòng `mcp_clients` có `registration_type=preregistered` và có `entra_app_id`, và `approved` cho workspace của endpoint; nếu không thì trả về 403 `client_not_approved`. Consent của Entra thay thế trang consent của gateway. Gateway tạo một dòng `grants` **implicit** ở lần dùng đầu tiên để có thể liệt kê và thu hồi. Nếu đã tồn tại dòng grant bị thu hồi cho (user, client, endpoint), gateway MUST NOT tạo lại nó và MUST trả về 403 `grant_revoked` cho đến khi admin khôi phục (`POST …/grants/{id}:restore`). Token **Application** (`roles` chứa `MCP.Access`, không có `scp`): principal = service principal được xác định theo `azp` (FR-IN-05). |
| FR-AUTH-13 | API key (inbound) | Định dạng `mcpk_` + base64url(32 byte ngẫu nhiên). Lưu dưới dạng SHA-256 hex cùng 12 ký tự đầu làm gợi ý. Plaintext chỉ được trả về khi tạo/xoay. MUST chỉ được chấp nhận qua `Authorization: Bearer`. Credential trong query string MUST bị từ chối với 400. Chỉ cho phép khi workspace setting `api_keys_enabled=true` (mặc định false) và `principal_types` của endpoint chứa `api_key`. Bắt buộc có thời hạn (mặc định 90 ngày, tối đa 365). Tra cứu theo hash, sau đó so sánh binding của endpoint bằng constant-time compare. [ref: WeKnora mcp_endpoint token] |
| FR-AUTH-14 | Integration account | Org setting `integration_accounts` là allowlist các RAG user ID, chỉ `Gateway.Admin` được quản lý. Khi thêm một mục, MUST xác minh qua RAG `GetUser` rằng user tồn tại, đang active, và được cấu hình trên RAG API key như một account act-as được phép (`act_as_allowed=true`). Một service principal hoặc API key MUST được gắn với đúng một integration account nằm trong allowlist và là thành viên của workspace (xác minh qua RAG `GetUser`). Workspace admin MUST NOT có thể gắn bất kỳ account nào không có trong allowlist. Khi xóa một account khỏi allowlist, MUST vô hiệu hóa mọi SP và key đang gắn với nó trong vòng 5 s. |

### 5.3 Pipeline request inbound (thứ tự bắt buộc)

| Step | Check | Failure response |
|---|---|---|
| 1 | Method là POST. Header `Origin`: nếu có, MUST nằm trong `allowed_origins`. `Host` MUST bằng `GW_HOST`. | GET/DELETE → 405; 403 `origin_not_allowed` |
| 2 | Body ≤ 1 MB *(fixed)* | 413 |
| 3 | Có `Authorization: Bearer` | 401 + `WWW-Authenticate: Bearer resource_metadata="https://{GW_HOST}/.well-known/oauth-protected-resource/mcp/{id}", scope="mcp:tools"` |
| 4 | Nhận diện loại token: prefix `mcpk_` → API key; JWT có `iss`=gateway → facade token; JWT có `iss` của Entra → Entra token. Xác thực theo FR-AUTH-09/12/13. Với facade token, `aud` MUST bằng URL endpoint này và `sid` MUST NOT nằm trong tập revoked. | 401 `invalid_token` |
| 5 | Endpoint tồn tại, `enabled`, workspace đang active (RAG `GetWorkspace`, cache 60 s) | 404 / 403 `endpoint_disabled` |
| 6 | Loại principal được phép bởi `principal_types` của endpoint | 403 `principal_type_not_allowed` |
| 7 | Block list (user, client, SP, key; ở mức workspace hoặc endpoint). Với SP/key: integration account đã gắn vẫn còn trong allowlist. | 403 `blocked` |
| 8 | Chỉ với delegated: grant active (user, client, endpoint) và client đã được approve trong ws | 403 `grant_revoked` / `client_not_approved` |
| 9 | Xác thực protocol theo FR-IN-04 (version, `_meta`, header `Mcp-Method`, `Mcp-Name`) | 400 + JSON-RPC error `-32020` / `-32022` |
| 10 | Rate limit (§5.5) | `tools/call` → tool error `RATE_LIMITED`; method khác → HTTP 429 + `Retry-After` |
| 11 | JSON-RPC dispatch; tên tool trong `tools/call` MUST nằm trong allowlist của endpoint | tool error `NOT_FOUND` |
| 12 | Xác thực argument theo JSON Schema | tool error `INVALID_ARGUMENT` |
| 13 | Lấy credential cho RAG API (§5.4: user Entra token, hoặc API key + integration account) và gọi RAG API | lỗi được ánh xạ (§11); user token không lấy được → 401 `invalid_token` (client authorize lại) |
| 14 | Định hình kết quả (citation, truncation), phát audit event, metrics và cập nhật activity | — |

Revocation, block và disable MUST có hiệu lực trong vòng **5 s** trên mọi instance (invalidate cache cục bộ qua Redis pub/sub; TTL cache cục bộ ≤ 5 s cho các kiểm tra này).

### 5.4 Credential giữa gateway và ứng dụng RAG

**GW → RAG (§9.4).** Credential phụ thuộc vào principal.

| Trường hợp | Credential gửi tới RAG API | Ứng dụng RAG nhận diện user bằng cách nào |
|---|---|---|
| User người thật qua facade | `Authorization: Bearer <Entra access token>` với `aud` = RAG API, `scp` chứa `RAG.Access`. Gateway lấy token này bằng cách đổi Entra refresh token của token family (FR-AUTH-09). | Từ token: `oid`. Ứng dụng RAG MUST xác thực chữ ký (Entra JWKS), `iss`, `aud`, `tid`, `exp`, và `scp`, và SHOULD yêu cầu `azp` là một trong hai gateway app. |
| User người thật qua Entra token trực tiếp (FR-AUTH-12, delegated) | Cùng loại token, lấy bằng grant **on-behalf-of** của OAuth 2.0 (`grant_type=urn:ietf:params:oauth:grant-type:jwt-bearer`, `requested_token_use=on_behalf_of`, assertion = token đến, scope `api://rag-app/RAG.Access`) dùng credential `mcp-gateway-api`. | Như trên. |
| Service principal hoặc inbound API key | `Authorization: Bearer <RAG_API_KEY>` + `X-Act-As-User: <integration account user ID>` | Từ header. Ứng dụng RAG MUST chỉ chấp nhận `X-Act-As-User` cho các user ID được cấu hình trên key đó như integration account, và MUST trả 403 với mọi user khác. |
| Thao tác hệ thống (đánh dấu *(system)* trong §9.4) | `Authorization: Bearer <RAG_API_KEY>`, không có user | Không có. Key MUST bị giới hạn trong các thao tác đó và trường hợp act-as ở trên. |

Quy tắc:
- Gateway MUST NOT chuyển tiếp token của MCP client tới ứng dụng RAG (MCP spec: server MUST NOT chuyển tiếp token).
- Access token của RAG API được cache theo token family (facade) hoặc theo hash của token đến (Entra trực tiếp) cho tới 60 s trước `exp`, được mã hóa trong Redis hoặc bộ nhớ instance. Chúng MUST NOT được ghi log hoặc trả về cho bất kỳ client nào.
- Nếu Entra từ chối cấp RAG API token (`invalid_grant`, `interaction_required`), gateway MUST thu hồi family (facade) hoặc từ chối request (trực tiếp), với 401 `invalid_token`, để client authorize lại.
- Ứng dụng RAG MUST đánh giá quyền cho user đã nhận diện theo mô hình hiện có. `kb_ids` trong request chỉ thu hẹp kết quả (§5.6).
- Mọi request mang `X-Request-Id`.
- Gateway MUST NOT cache quyết định phân quyền. Gateway MAY cache `ListAccessibleKBs` theo (user, ws) trong ≤ 60 s, chỉ cho mô tả tool.

**RAG → GW (§9.3, §9.5).** Backend RAG gửi `Authorization: Bearer <GW_SERVICE_KEY>` (do gateway cấp, lưu dạng hash) cùng header `X-Gateway-Actor`: base64url JSON `{"sub": "<RAG user ID>", "entra_oid": "…", "app_roles": ["…"], "ws_roles": {"<ws>": "admin\|member"}}`. Gateway tin các claim này vì bên gọi là backend RAG đã xác thực user trong session của chính nó.

Các kiểm soát cho cả hai API key (tất cả đều MUST):
- Cả hai API chỉ truy cập được trên mạng riêng; phía nhận bắt buộc allowlist IP nguồn.
- Key được giữ trong secret vault và xoay vòng ít nhất mỗi 90 ngày; hai key được phép hợp lệ trong thời gian xoay vòng.
- Mọi lần dùng `X-Act-As-User` được gateway ghi log kèm `request_id`, và ứng dụng RAG SHOULD ghi log tương tự.
- Gateway MUST từ chối các lời gọi có nguồn từ trình duyệt tới `/admin/v1` và `/internal/v1` (không có header CORS; request mang `Origin` bị từ chối).

### 5.5 Rate limiting

| Limit | Key | Default | Range |
|---|---|---|---|
| Per principal | endpoint + principal | 60 `tools/call` mỗi phút | 1–6000 |
| Per endpoint | endpoint | 600 `tools/call` mỗi phút | 1–60000 |
| DCR registration | IP | 10 mỗi giờ | fixed |
| Token endpoint | client_id + IP | 60 mỗi phút | fixed |

Thuật toán: sliding window (Redis sorted set hoặc GCRA). Nếu Redis không khả dụng: dự phòng bộ nhớ trong process theo từng instance với limit được chia cho số instance, và metric `ratelimit_degraded`. [ref: WeKnora ratelimit]

### 5.6 Mô hình phân quyền

```
kb_ids_requested    = endpoint.kb_scope (if non-empty) ∩ tool_args.knowledge_base_ids (if given)
effective_kbs(call) = RAG.accessible_kbs(caller, ws) ∩ kb_ids_requested   -- evaluated by the RAG app;
                      -- caller = the user in the Entra token, or the integration account
allowed_tools(call) = endpoint.tools
delegated precondition = client approved in ws ∧ grant active ∧ ¬blocked
```

Gateway gửi `kb_ids_requested` như tham số `kb_ids` của mỗi lời gọi RAG API (bỏ qua khi cả hai tập đều rỗng, nghĩa là "mọi KB mà user có thể truy cập"). Ứng dụng RAG áp dụng phân quyền sẵn có của nó cho caller đã được nhận diện theo §5.4.

RBAC của Admin API (gateway đánh giá từ `X-Gateway-Actor`):

| Role | Source | Permissions |
|---|---|---|
| `Gateway.Admin` | Entra app role | Mọi workspace; org settings; allowlist integration account; pre-registration client và quy tắc tiền phê duyệt |
| `Gateway.Auditor` | Entra app role | Chỉ đọc monitor/audit, mọi workspace |
| Workspace admin | Role workspace của RAG (sẵn có) | Endpoint, phê duyệt client, gắn SP/key (chỉ account trong allowlist), block, connection, tool policy, agent binding, monitor và audit của ws mình |
| Workspace member | Role workspace của RAG (sẵn có) | Đọc endpoint và hướng dẫn kết nối; grant của chính mình; credential connection của chính mình; sử dụng agent |

---

## 6. Tính năng 1 — RAG MCP Server

### 6.1 Yêu cầu chức năng

| ID | Requirement |
|---|---|
| FR-IN-01 | [GW] CRUD endpoint theo workspace (§9.3). Xóa là soft delete. Xóa MUST thu hồi mọi grant và token family của endpoint. |
| FR-IN-02 | [GW] Trường và validation của endpoint: `name` 1–100 ký tự, duy nhất trong ws (không phân biệt hoa thường); `description` ≤ 1000; `kb_scope` là mảng KB ID, mỗi ID được xác minh tồn tại trong ws qua RAG `GetKB` (rỗng = tất cả); `tools` là tập con không rỗng của inbound catalog; `principal_types` là tập con không rỗng của `user`,`service_principal`,`api_key` (`api_key` chỉ khi ws `api_keys_enabled`); `rate_limit_principal_pm`, `rate_limit_endpoint_pm` theo §5.5; `max_result_tokens` 1000–32000 (mặc định 8000); `ask_agent_id` là BẮT BUỘC nếu `ask` ∈ tools và được xác minh qua RAG `GetAgent`; `enabled` kiểu bool (mặc định true). |
| FR-IN-03 | [GW] `GET …/endpoints/{id}/connect-snippets` trả về URL và các đoạn cấu hình sẵn sàng sao chép: VS Code `mcp.json` (`{"servers":{"<slug>":{"type":"http","url":"<url>"}}}`), Claude Code (`claude mcp add --transport http <slug> <url>`), Claude Desktop (custom connector URL), và JSON chung (`{"mcpServers":{"<slug>":{"type":"streamable-http","url":"<url>"}}}`). [ref: WeKnora mcpServerIntegration.ts] |
| FR-IN-04 | [GW] Transport MCP, theo Streamable HTTP của MCP 2026-07-28. Chỉ có `POST /mcp/{endpointId}`; GET và DELETE trả về 405. Server là **stateless**: MUST NOT tạo, echo hay phụ thuộc vào `Mcp-Session-Id`, và MUST bỏ qua `Last-Event-ID`. Các method được hỗ trợ: `server/discover`, `tools/list`, `tools/call`; method khác → JSON-RPC `-32601`. Kiểm tra theo từng request: header `MCP-Protocol-Version` MUST có mặt và bằng `_meta["io.modelcontextprotocol/protocolVersion"]`; header `Mcp-Method` MUST bằng method trong body; header `Mcp-Name` MUST bằng `params.name` của `tools/call` (giải mã giá trị `=?base64?…?=` trước khi so sánh). Sai lệch hoặc thiếu → HTTP 400 với `HeaderMismatch` (`-32020`). Version không hỗ trợ → `UnsupportedProtocolVersion` (`-32022`) kèm danh sách version được hỗ trợ. Mọi kết quả mang `resultType:"complete"` và `_meta["io.modelcontextprotocol/serverInfo"] = {name:"<org>-rag", version}`. `server/discover` trả về các version được hỗ trợ `["2026-07-28"]`, capabilities `{tools:{}}`, định danh server, `ttlMs: 3600000`, `cacheScope:"private"`. Định danh client phục vụ giám sát được đọc từ `_meta["io.modelcontextprotocol/clientInfo"]`. Response là `application/json`, ngoại trừ `ask`, có thể trả về `text/event-stream` (FR-IN-11). Response SSE MUST gửi `X-Accel-Buffering: no`. **Client cũ:** khi org setting `legacy_protocol_compat=true` (mặc định), server MUST đồng thời phục vụ revision 2025-11-25 và 2025-06-18 bằng cách trả lời `initialize` theo kiểu stateless (không có session ID) qua chế độ tương thích của MCP SDK; các revision cũ hơn 2025-06-18 MUST bị từ chối (chúng không gửi `resource`, FR-AUTH-05). |
| FR-IN-05 | [GW] Service principal: đăng ký `{entra_app_id, display_name, integration_account_user_id, endpoint_ids[], expires_at?}`. Account MUST thỏa FR-AUTH-14. Request từ SP chưa đăng ký, bị vô hiệu hóa, hết hạn, hoặc SP không được gắn với endpoint → 403. |
| FR-IN-06 | [GW] API key: tạo `{name, endpoint_id, integration_account_user_id, expires_at}` (account theo FR-AUTH-14) → plaintext chỉ hiển thị một lần. Rotate và revoke có hiệu lực trong vòng 5 s. `last_used_at` được cập nhật tối đa một lần mỗi phút cho mỗi key. |
| FR-IN-07 | [GW] `tools/list` chỉ trả về các tool trong allowlist, theo thứ tự xác định (thứ tự catalog), với `ttlMs: 60000` và `cacheScope:"private"`. Mô tả của `search` và `list_documents` MUST nối thêm "Accessible knowledge bases: <name> (<id>), …" cho caller (tối đa 50, sau đó "…and N more"). Kết quả được tính theo từng principal và MUST NOT được chia sẻ giữa các principal. [ref: RAGFlow tools/list enrichment] |
| FR-IN-08 | [GW] Mọi `tools/call` đều đi theo §5.3 và phát đúng một audit event (FR-MON-04). |
| FR-IN-09 | [GW] Định hình kết quả: trả về `structuredContent` (object theo §6.2) cộng một content item `text` chứa cùng JSON đó (tương thích). Cắt bớt theo `max_result_tokens` (ước lượng bằng ký tự/4) bằng cách bỏ các item có điểm thấp nhất trước; đặt `truncated:true`. |
| FR-IN-10 | [GW] Disable hoặc xóa endpoint MUST có hiệu lực trong vòng 5 s. Thay đổi KB-scope và tool có hiệu lực ở request kế tiếp (không có state cần invalidate); client nhận danh sách tool mới khi `ttlMs` hết hạn. |
| FR-IN-11 | [GW] Tool `ask`: gọi RAG `RunAgent` với tư cách caller (§5.4) và `ask_agent_id`. Timeout 120 s. Nếu request có `_meta.progressToken`, gateway MUST trả lời bằng luồng response SSE và gửi `notifications/progress` trên luồng đó ít nhất mỗi 10 s, rồi đến kết quả cuối. **Hủy:** khi client đóng luồng response, gateway MUST coi đó là hủy, gọi RAG `CancelRun`, và không gửi thêm gì cho request đó. |

### 6.2 Catalog tool inbound (schema chuẩn)

Mọi tool: `annotations: {readOnlyHint: true, openWorldHint: false}`. Mọi input schema đều dùng `additionalProperties: false`. Nhóm nằm trong ngoặc vuông. Allowlist mặc định = mọi tool trừ `ask`. Tham số mà RAG API không thể đáp ứng (cần xác lập ở bước 0, §16) MUST bị loại khỏi schema, không được bỏ qua âm thầm. [ref: WeKnora mcp_endpoint_tools, RAGFlow tools.json]

**T1 `search` [retrieve]**
```json
{
  "type": "object",
  "required": ["query"],
  "properties": {
    "query": {"type": "string", "minLength": 1, "maxLength": 2000},
    "knowledge_base_ids": {"type": "array", "items": {"type": "string"}, "maxItems": 50,
      "description": "KB IDs or exact names. Empty = all accessible KBs."},
    "document_ids": {"type": "array", "items": {"type": "string"}, "maxItems": 100},
    "mode": {"type": "string", "enum": ["hybrid", "semantic", "keyword"], "default": "hybrid"},
    "top_k": {"type": "integer", "minimum": 1, "maximum": 50, "default": 10},
    "min_score": {"type": "number", "minimum": 0, "maximum": 1, "default": 0.2},
    "rerank": {"type": "boolean", "default": true},
    "filters": {"type": "object", "description": "Metadata equality filters: {key: value | [values]}",
      "additionalProperties": {"oneOf": [{"type": "string"}, {"type": "number"}, {"type": "boolean"},
        {"type": "array", "items": {"type": ["string", "number"]}}]}}
  }
}
```
Output:
```json
{
  "results": [{
    "chunk_id": "string", "document_id": "string", "document_title": "string",
    "knowledge_base_id": "string", "knowledge_base_name": "string",
    "content": "string", "score": 0.0,
    "location": {"page": 1, "section": "string|null"},
    "url": "string (deep link)", "metadata": {}
  }],
  "query_info": {"mode": "hybrid", "kb_count": 0, "total_candidates": 0},
  "truncated": false
}
```
Gateway chuyển tên KB thành ID qua RAG `ListAccessibleKBs`. Tên/ID KB không tồn tại, hoặc không được caller truy cập, MUST bị loại bỏ âm thầm (không lộ sự tồn tại). Nếu tập KB hiệu lực rỗng → `results: []`.

**T2 `list_knowledge_bases` [retrieve]**: input `{keyword?: string ≤200, page?: int ≥1 =1, page_size?: int 1–100 =50}`. Output: `{items:[{id,name,description,document_count,updated_at}], page, page_size, total}`.

**T3 `list_documents` [retrieve]**: input `{knowledge_base_id: string (bắt buộc), keyword?: string ≤200, page?: =1, page_size?: 1–100 =50}`. Output: `{items:[{id,title,mime_type,size_bytes,updated_at,url}], page, page_size, total}`.

**T4 `read_document` [retrieve]**: input `{document_id: string (bắt buộc), offset?: int ≥0 =0, limit?: int 1–100 =20, query?: string ≤2000}`. Output: `{document:{id,title,url,knowledge_base_id,knowledge_base_name}, chunks:[{index,content,highlight?:bool}], next_offset: int|null}`.

**T5 `ask` [chat]** (mặc định tắt): input `{question: string 1–4000 (bắt buộc), knowledge_base_ids?: string[], conversation_id?: string}`. Output: `{answer: string, citations:[{document_id,document_title,knowledge_base_id,url,chunk_id}], conversation_id: string}`. `conversation_id` là handle state tường minh trả về cho client (bản thân protocol là stateless).

Tên dành riêng (MUST NOT được đăng ký trong v1): `add_document`, `update_document`, `delete_document`.

---

## 7. Tính năng 2 — Kết nối MCP bên ngoài

### 7.1 Yêu cầu chức năng

| ID | Requirement |
|---|---|
| FR-OUT-01 | [GW] CRUD connection. `scope ∈ {workspace, org}`. Connection cấp org hiển thị cho mọi ws và chỉ `Gateway.Admin` được sửa. Xóa là soft delete và MUST xóa credential của user và thu hồi token tại provider khi được hỗ trợ (RFC 7009). |
| FR-OUT-02 | [GW] Trường và validation: `name` `^[a-z0-9][a-z0-9_-]{1,31}$`, duy nhất theo scope+ws, bất biến; `display_name` 1–100; `description` ≤1000; `icon_url` tùy chọn, dạng https; `url` là http(s) và hợp lệ theo SSRF (FR-OUT-16); transport là Streamable HTTP *(fixed)*; `headers` là map, tối đa 20, key `^[A-Za-z0-9-]{1,64}$`, value ≤4096, mỗi entry có cờ `secret`; header `Authorization` và mọi header bắt đầu bằng `Mcp-` MUST bị từ chối; `credential_mode ∈ {none, shared, per_user}`; `auth` theo §7.2; `timeouts {connect_ms 1000–30000 =10000, call_ms 1000–300000 =60000}`; `retry {count 0–5 =2, delay_ms 100–10000 =1000}` (chỉ áp dụng cho tool risk=read); `usage_instructions` ≤4000 (văn bản đưa cho agent); `enabled` (mặc định true). [ref: deepseek-harness server-form, WeKnora MCPService] |
| FR-OUT-03 | [GW] Secret chỉ được ghi qua `PUT …/credentials` và xóa qua `DELETE …/credentials/{field}`. Response GET MUST chỉ trả về field secret dưới dạng `{"set": true\|false}`. Body PATCH có field secret → 400. [ref: WeKnora mcp_credentials] |
| FR-OUT-04 | [GW] Test: `POST …/connections:test` (cấu hình chưa lưu, cho phép secret inline, không lưu gì) và `POST …/{id}:test`. Thực hiện nhận diện protocol (FR-OUT-05) → `server/discover` → `tools/list` (mọi trang, tối đa 16 trang / 512 tool) trong thời gian `connect_ms + 20 s`. Trả về 200 `{success, server_name, server_version, protocol_version, latency_ms, tools:[{name,description,input_schema,annotations}], oauth_required:bool, error?:{code,message,hint}}`. Với `per_user`, dùng credential của chính admin đang gọi; nếu thiếu → `oauth_required:true`. [ref: WeKnora /test, deepseek-harness probe] |
| FR-OUT-05 | [GW] Protocol của outbound MCP client. Client MUST nói MCP 2026-07-28: mỗi request mang `_meta` `protocolVersion`, `clientCapabilities` (rỗng: không roots, sampling hay elicitation), và `clientInfo`; các header `MCP-Protocol-Version`, `Mcp-Method`, và `Mcp-Name` (với `tools/call`); `Accept: application/json, text/event-stream`. MUST coi kết quả không có `resultType` là `complete`. Kết quả có `resultType:"input_required"` (MRTR) MUST được trả lên dưới dạng `UPSTREAM_ERROR` (`input_required_unsupported`) trong v1. Hủy = đóng luồng response. **Server cũ:** client thử protocol mới trước; nếu HTTP 400 với body rỗng hoặc không nhận diện được, MUST fallback sang handshake `initialize` (revision 2025-11-25, 2025-06-18, 2025-03-26) rồi giữ `Mcp-Session-Id` của server (nếu có) trong bộ nhớ instance suốt vòng đời của kết nối pooled. Revision được phát hiện được lưu vào connection và được probe lại khi test và sau 24 h. |
| FR-OUT-06 | [GW] OAuth tới external server (`auth.type=oauth`), theo MCP 2026-07-28. Discovery: từ `WWW-Authenticate resource_metadata` của 401 → RFC 9728 → RFC 8414 hoặc OIDC discovery, hoặc `auth.metadata_url` đã ghim. Thứ tự ưu tiên đăng ký client: `client_id/secret` đã pre-register nếu có → CIMD nếu AS quảng bá `client_id_metadata_document_supported` (document của gateway tại `https://{GW_HOST}/oauth/client-metadata.json`) → DCR (RFC 7591, với `application_type: "web"`) → lỗi `oauth_client_registration_unavailable`. Credential của client MUST được lưu theo issuer của AS và MUST NOT được dùng lại với issuer khác; khi issuer thay đổi thì bắt buộc đăng ký lại. PKCE S256 là bắt buộc. `resource` (URL canonical của connection) MUST được gửi trong cả request authorization lẫn request token. Scope: `scope` từ challenge là có thẩm quyền, sau đó đến `auth.scopes`, rồi `scopes_supported`. **RFC 9207:** issuer kỳ vọng MUST được ghi lại trước khi chuyển hướng; khi callback, nếu AS quảng bá `authorization_response_iss_parameter_supported` mà `iss` vắng mặt, hoặc `iss` khác so sánh chuỗi chính xác, lần thử MUST thất bại và các tham số `error*` trả về MUST NOT được hiển thị. Khi nhận 403 `insufficient_scope`, authorize lại đúng một lần với hợp của các scope. State đang xử lý được lưu trong Redis với TTL 10 phút. Redirect URI `https://{GW_HOST}/oauth/external/callback`. [ref: WeKnora mcp_oauth] |
| FR-OUT-07 | [GW] Kết nối `per_user`: `POST /me/connections/{id}/oauth:start` → `{authorization_url, attempt_id}`. Callback lưu token đã mã hóa vào `user_credentials` và chuyển hướng tới `{RAG_UI}/integrations/callback#mcp_oauth_result=success&attempt_id=…` hoặc `#mcp_oauth_error=<code>`. Poll `GET /me/connections/{id}/oauth/attempts/{attempt_id}` → `{phase: starting\|waiting_browser\|exchanging\|authorized\|failed\|cancelled, error?}`. Hủy: `DELETE` trên attempt. Biến thể personal token: `POST /me/connections/{id}/token {token}`. [ref: deepseek-harness account phases] |
| FR-OUT-08 | [GW] OAuth `shared`: admin authorize một lần qua cùng luồng với `principal_key=shared`. Việc refresh token do gateway quản lý. |
| FR-OUT-09 | [GW] Refresh token: refresh khi `expires_at - now < 60 s`. Lease liên instance được lấy bằng compare-and-set trên `refresh_lease_until = now + 45 s`; bên thua chờ tối đa 5 s và đọc lại. Refresh lỗi `invalid_grant` → `status=reauth_required`. Lỗi tạm thời → retry 3 lần với backoff, sau đó `reauth_required`. [ref: WeKnora refresh lease] |
| FR-OUT-10 | [GW] Cache tool catalog theo `(connection_id, principal_key)`, trong đó `principal_key` là `shared` hoặc user ID đối với connection `per_user`. Cache giữ `config_fingerprint` = sha256 của URL + loại auth + tên các header. Làm mới khi: refresh thủ công, fingerprint thay đổi, và hết hạn ở lần dùng tiếp theo. Thời hạn = `ttlMs` của server từ `tools/list`, kẹp trong khoảng 1 phút–24 giờ; 24 giờ khi server không trả về. |
| FR-OUT-11 | [GW] Tool policy theo `(connection_id, tool_name)`: `enabled`, `risk ∈ {read, write, destructive}`, `approval ∈ {never, on_write, always}`. Giá trị khởi tạo khi phát hiện lần đầu: annotation `readOnlyHint=true` → risk `read`, enabled `true`; `destructiveHint=true` → risk `destructive`, enabled `false`; còn lại → risk `write`, enabled `false`. Giá trị khởi tạo của approval là `on_write`. Admin MAY nâng risk; MUST NOT hạ risk xuống dưới `destructive` khi server khai báo `destructiveHint=true`. `observed_risk` (từ annotation mới nhất) chỉ có thể tăng; risk hiệu lực = max(configured, observed). **Ghim định nghĩa:** policy lưu `reviewed_hash` = sha256 của tên, mô tả, input schema và annotation của tool tại thời điểm admin lưu policy lần cuối (hoặc tại lần phát hiện đầu tiên). Khi refresh cho ra hash khác, tool bị đánh dấu `changed`; tool `changed` có risk hiệu lực ≠ `read` MUST được coi là disabled cho đến khi admin review lại; tool `read` đã `changed` vẫn được bật và được đánh dấu trên UI. [ref: WeKnora mcp_tool_approvals] |
| FR-OUT-12 | [GW] Agent binding theo từng agent: `{connections:[{connection_id, tool_mode: all\|selected, tools?: string[]}], access_level: read_only\|confirm_writes\|auto_write}` (mặc định `confirm_writes`). Sự tồn tại của agent và quyền của caller được xác minh qua RAG `GetAgent`. Chỉ các tool đang bật mới được expose, bất kể `tool_mode`. |
| FR-OUT-13 | [GW] Tên tool công khai `mcp__{connection.name}__{tool}`. Ký tự ngoài `[A-Za-z0-9_-]` được đổi thành `_`. Nếu độ dài > 64 hoặc phép biến đổi làm mất thông tin → cắt còn 55 ký tự + `_` + 8 ký tự hex đầu của sha256(`connection\0tool`). Tên công khai trùng nhau trong cùng một agent → tool của connection được thêm sau bị loại trừ và một cảnh báo được ghi lại. [ref: deepseek-harness publicToolName] |
| FR-OUT-14 | [GW] Chế độ expose theo mỗi lần chạy agent: nếu tổng số tool được expose ≤ `direct_tool_threshold` (mặc định 20) → `direct` (đầy đủ schema). Ngược lại → `deferred`: chỉ expose đúng ba meta-tool: `mcp_discover(query?: string, connection?: string) → [{public_name, description (≤160 ký tự)}]`; `mcp_describe(public_names: string[≤10]) → [{public_name, description, input_schema}]`; `mcp_call(public_name: string, arguments: object) → tool result`. `mcp_call` chịu cùng quyết định policy (FR-OUT-15) như lời gọi trực tiếp tới `public_name`. [ref: deepseek-harness on-demand loading, WeKnora deferred exposure] |
| FR-OUT-15 | [GW] Quyết định policy cho mỗi lần gọi, theo thứ tự: (1) tool không được bind, không enabled, hoặc đã `changed` nhưng chưa review (FR-OUT-11) → `denied` `FORBIDDEN`; (2) `access_level=read_only` ∧ risk≠read → `denied`; (3) `approval=always` → `approval_required`; (4) risk=destructive → `approval_required`; (5) risk=write ∧ `access_level≠auto_write` ∧ `approval≠never` → `approval_required`, trừ khi tồn tại dòng `conversation_grants` cho (conversation, connection, tool); (6) còn lại → `allow`. TTL của approval là 10 phút → status `timeout`. "Approve for conversation" chỉ được phép với risk=write. **Lần chạy không tương tác** (request có `interactive=false`, ví dụ agent được lên lịch): `approval_required` trở thành `denied` `APPROVAL_UNAVAILABLE`, và credential `per_user` còn thiếu trở thành `denied` `AUTH_REQUIRED`. [ref: WeKnora policy.Decide] |
| FR-OUT-16 | [GW] SSRF guard trên mọi request outbound (MCP, OAuth discovery, token, CIMD fetch, redirect): scheme http/https; phân giải DNS và từ chối loopback, private (RFC 1918, RFC 4193), link-local, CGNAT 100.64/10, multicast, unspecified, và cloud metadata (169.254.169.254, fd00:ec2::254), trừ khi host hoặc CIDR nằm trong org setting `ssrf_allowlist`; kết nối tới **IP đã phân giải** (chống DNS rebinding); tối đa 3 redirect, mỗi redirect được kiểm tra lại; `http` chỉ cho host trong allowlist. Vi phạm → `SSRF_BLOCKED`. [ref: WeKnora security.go, RAGFlow mcp_ssrf] |
| FR-OUT-17 | [GW] Import/export. Định dạng `{"mcpServers":{"<name>":{"type":"streamable-http\|http","url":"…","headers":{…}}}}`. Import trả về `{name, success, action:"created\|renamed\|skipped", id?, new_name?, message?}` cho từng entry. Entry có loại transport khác sẽ bị bỏ qua kèm message. Trùng tên → đổi tên với hậu tố `-2`, `-3`… Secret không bao giờ được export; giá trị header được đánh dấu secret được export thành `"${SECRET}"`. [ref: RAGFlow import/export] |
| FR-OUT-18 | [GW] Health probe mỗi 5 phút cho các connection `none`/`shared` đang bật (`server/discover`; với server cũ, `initialize`). Trạng thái theo §7.3. Circuit breaker: mở sau 5 lần lỗi liên tiếp; half-open sau 30 s. Khi mở → lời gọi thất bại nhanh với `UPSTREAM_ERROR` (`circuit_open`). |
| FR-OUT-19 | [GW] Kết quả tool bên ngoài trả về runtime RAG MUST được bao bọc với `trust: "untrusted"` và `source: {connection, tool}` để runtime đánh dấu là nội dung không tin cậy trong prompt. Kết quả lớn hơn 100 KB được cắt với `truncated:true`. |
| FR-OUT-20 | [GW] Khi ứng dụng RAG báo `user.deleted` hoặc `user.disabled` (`POST /internal/v1/events`) → xóa `user_credentials`, `grants`, token family, `conversation_grants`, và approval đang chờ của user đó trong vòng 5 phút. `workspace.deleted` → soft-delete các endpoint và connection của workspace đó với cùng cách xóa. |

### 7.2 Schema cấu hình auth (connection)

```json
{
  "type": "none | api_key | bearer | oauth | personal_token",
  "api_key_header": "string, default X-API-Key (type=api_key)",
  "scopes": ["string"],
  "metadata_url": "https URL, optional (oauth)",
  "client_id": "string, optional (oauth pre-registered)",
  "secrets (write-only)": {"api_key": "…", "token": "…", "client_secret": "…"}
}
```
Các tổ hợp hợp lệ: `none`→{none}; `shared`→{api_key, bearer, oauth}; `per_user`→{oauth, personal_token}.

### 7.3 Mô hình trạng thái

| Scope | Values | Transition rules |
|---|---|---|
| Connection `health_status` | `disabled`, `unconfigured`, `healthy`, `failing` | `disabled` khi và chỉ khi `enabled=false`. `unconfigured`: thiếu shared credential. `healthy`: probe/lời gọi gần nhất thành công. `failing`: 3 lần probe liên tiếp thất bại hoặc circuit đang mở. |
| User credential `status` (per_user) | `not_connected`, `connecting`, `connected`, `reauth_required` | Theo FR-OUT-07/09. |

### 7.4 Tích hợp agent-runtime [RAG] + contract [GW]

| ID | Requirement |
|---|---|
| FR-OUT-21 | [RAG] Trước mỗi lượt agent, runtime MUST gọi `GET /internal/v1/agents/{agentId}/tools?conversation_id` và thêm các tool trả về (direct hoặc ba meta-tool) vào danh sách tool của model. |
| FR-OUT-22 | [RAG] Với một lời gọi tool của model có tên bắt đầu bằng `mcp__` hoặc là meta-tool, runtime MUST gọi `POST /internal/v1/tool-calls` và xử lý từng `status`: `ok` → đưa kết quả cho model; `approval_required` → hiển thị approval card, chờ quyết định, rồi lặp lại đúng lời gọi đó (cùng `call_id`) kèm `approval_token` và arguments do quyết định trả về; `auth_required` → hiển thị connect card, chờ tối đa 5 phút để nhận `connected` (poll), rồi lặp lại lời gọi, nếu không thì đưa `AUTH_REQUIRED` cho model; `denied` → đưa lỗi cho model. |
| FR-OUT-23 | [RAG] Nếu gateway không truy cập được, runtime MUST tiếp tục mà không có tool bên ngoài và hiển thị thông báo không chặn "External tools unavailable". |

---

## 8. Giám sát và audit [GW]

| ID | Requirement |
|---|---|
| FR-MON-01 | Hoạt động kết nối (thay thế protocol session, vốn đã bị MCP 2026-07-28 loại bỏ). Một bản ghi `activity` cho mỗi `(endpoint, principal, client)`: `first_seen_at`, `last_activity_at`, `request_count`, IP gần nhất, user agent gần nhất, tên/version client từ `clientInfo`, protocol version. Bộ đếm nằm trong Redis và được flush xuống DB mỗi 60 s. Một bản ghi được coi là **active** khi `last_activity_at` nằm trong vòng 15 phút. |
| FR-MON-02 | Metrics trực tiếp theo ws/endpoint/connection: số request mỗi phút, latency p50/p95/p99, tỷ lệ lỗi, số lần bị rate-limit, số connection active. Tính cho cửa sổ 1 giờ với độ phân giải 10 s và 30 ngày với độ phân giải 1 giờ. |
| FR-MON-03 | Truy vấn analytics (§9.3 `GET …/metrics`) nhóm theo `tool \| principal \| client \| outcome \| error_code` trong `[from,to]` với `interval ∈ {1m,1h,1d}`. Tỷ lệ kết quả rỗng của `search` theo endpoint. |
| FR-MON-04 | Audit event cho mỗi request MCP inbound, mỗi lời gọi tool outbound, mỗi sự kiện OAuth (authorize, token, refresh, revoke, consent), và mỗi thay đổi của admin. Schema ở §10 `audit_events`. Chỉ ghi thêm (append-only): không có API update/delete; chỉ purge theo retention. |
| FR-MON-05 | Chế độ ghi argument của audit được đặt theo ws: `full` (mặc định) hoặc `omitted`. Kết quả: chỉ `result_meta` (số lượng, document/chunk ID, cờ truncated). Nội dung MUST NOT được lưu. Secret/token MUST được che (redact) theo mẫu tên key (`authorization`, `token`, `secret`, `password`, `api_key`, `cookie`) và theo các giá trị secret đã biết. |
| FR-MON-06 | Hành động của admin, mỗi hành động có hiệu lực trong vòng 5 s và được audit: **Disconnect** (thu hồi token family của user + client + endpoint; client phải authorize lại); block/unblock (user, client, SP, key; ở mức workspace hoặc endpoint; hết hạn tùy chọn); approve/reject/block client; revoke/restore grant; disable SP; revoke key. Disconnect áp dụng cho facade token. Với Entra token trực tiếp, SP và key, gateway không thể tự thu hồi credential, nên UI cung cấp Block / Revoke grant / Disable thay thế. |
| FR-MON-07 | Export: `POST …/audit:export {filters, format: csv\|jsonl}` → job bất đồng bộ → `GET …/exports/{id}` → `{status, download_url (signed, 15 phút)}`. Tối đa 1 triệu dòng mỗi lần export. |
| FR-MON-08 | Retention: `audit_retention_days_calls` mặc định 180, `audit_retention_days_admin` mặc định 730. Được purge bởi job hằng ngày. |

---

## 9. Giao diện

### 9.1 Quy ước (Admin và Internal API)
- JSON UTF-8. Phân trang `?page=1&page_size=50` (tối đa 100) → `{items, page, page_size, total}`.
- Envelope lỗi: `{"error": {"code": "<CODE>", "message": "…", "details": {…}, "request_id": "…"}}`. Ánh xạ HTTP status ở §11.
- Kiểm soát đồng thời lạc quan: tài nguyên mang `version` (int). PATCH/PUT MUST gửi `If-Match: <version>` → 412 nếu không khớp.
- Mọi response đều mang header `X-Request-Id`.

### 9.2 Inbound MCP và OAuth
Theo FR-AUTH-01…13 và FR-IN-04. Đường dẫn public: `/.well-known/*`, `/oauth/*`, `/mcp/{endpointId}`, `/oauth/external/callback`, `/oauth/client-metadata.json`, `/healthz`, `/readyz`.

### 9.3 Admin API `/admin/v1` [GW], chỉ được gọi bởi RAG BFF [RAG]

Auth và actor context theo §5.4 (RAG → GW).

| Method | Path | Body / query | Response | Role |
|---|---|---|---|---|
| GET | `/tool-catalog` | — | `{groups[], tools[{name,group,description,input_schema}], default_tools[]}` | member |
| GET | `/ws/{ws}/endpoints` | page | danh sách Endpoint | member |
| POST | `/ws/{ws}/endpoints` | EndpointCreate | 201 Endpoint | ws admin |
| GET | `/ws/{ws}/endpoints/{id}` | — | Endpoint | member |
| PATCH | `/ws/{ws}/endpoints/{id}` | EndpointCreate một phần | Endpoint | ws admin |
| DELETE | `/ws/{ws}/endpoints/{id}` | — | 204 | ws admin |
| GET | `/ws/{ws}/endpoints/{id}/connect-snippets` | — | `{url, snippets:{vscode,claude_code,claude_desktop,generic}}` | member |
| GET | `/ws/{ws}/activity` | `endpoint_id, active, principal_id, client_id, page` | danh sách Activity | ws admin |
| POST | `/ws/{ws}/activity/{id}:disconnect` | — | 204 (thu hồi token family) | ws admin |
| GET | `/ws/{ws}/metrics` | `scope=endpoint\|connection, id?, from, to, interval, group_by` | `{series:[{key, points:[{t, calls, errors, rate_limited, p50, p95}]}]}` | ws admin |
| GET | `/ws/{ws}/audit` | `from,to,direction,actor_id,client_id,endpoint_id,connection_id,tool,outcome,error_code,page` | danh sách AuditEvent | ws admin, auditor |
| POST | `/ws/{ws}/audit:export` | `{filters, format}` | 202 `{export_id}` | ws admin, auditor |
| GET | `/ws/{ws}/exports/{id}` | — | `{status, download_url?}` | ws admin, auditor |
| GET | `/ws/{ws}/clients` | `status, page` | danh sách `{client, approval_status, requested_by, users_count, first_seen_at}` | ws admin |
| POST | `/ws/{ws}/clients/{clientId}:approve` \| `:reject` \| `:block` | `{reason?}` | ClientApproval | ws admin |
| GET/POST | `/org/clients` | client pre-registered `{client_name, redirect_uris[], entra_app_id?}` | Client | Gateway.Admin |
| GET | `/ws/{ws}/grants` | `user_id, client_id, endpoint_id, page` | danh sách Grant | ws admin |
| DELETE | `/ws/{ws}/grants/{id}` | — | 204 | ws admin |
| POST | `/ws/{ws}/grants/{id}:restore` | — | Grant | ws admin |
| GET | `/ws/{ws}/integration-accounts` | — | các account trong allowlist là thành viên của ws | ws admin |
| GET/POST/DELETE | `/org/integration-accounts[/{userId}]` | `{user_id}` | account | Gateway.Admin |
| GET/POST | `/ws/{ws}/service-principals` | `{entra_app_id, display_name, integration_account_user_id, endpoint_ids[], expires_at?}` | SP | ws admin |
| PATCH/DELETE | `/ws/{ws}/service-principals/{id}` | một phần | SP / 204 | ws admin |
| GET/POST | `/ws/{ws}/api-keys` | `{name, endpoint_id, integration_account_user_id, expires_at}` | ApiKey (+`key` một lần khi POST) | ws admin |
| POST | `/ws/{ws}/api-keys/{id}:rotate` | — | ApiKey + `key` | ws admin |
| DELETE | `/ws/{ws}/api-keys/{id}` | — | 204 | ws admin |
| GET/POST/DELETE | `/ws/{ws}/blocks[/{id}]` | `{subject_type, subject_id, endpoint_id?, reason, expires_at?}` | Block | ws admin |
| GET/POST | `/ws/{ws}/connections` | ConnectionCreate | Connection | member (GET), ws admin |
| GET/POST | `/org/connections` | ConnectionCreate | Connection | member (GET), Gateway.Admin |
| GET/PATCH/DELETE | `/{scope}/connections/{id}` | một phần | Connection / 204 | ws admin / Gateway.Admin |
| PUT | `/{scope}/connections/{id}/credentials` | `{api_key?, token?, client_secret?, headers?:{key:value}}` | `{set:{field:bool}}` | như trên |
| DELETE | `/{scope}/connections/{id}/credentials/{field}` | — | 204 | như trên |
| POST | `/ws/{ws}/connections:test` | ConnectionCreate + secret inline | TestResult | ws admin |
| POST | `/{scope}/connections/{id}:test` | — | TestResult | ws admin |
| POST | `/{scope}/connections/{id}/tools:refresh` | — | `{tools_count, changed_count}` | ws admin |
| GET | `/{scope}/connections/{id}/tools` | — | `[{name, description, input_schema, annotations, policy:{enabled,risk,observed_risk,approval,changed}}]` | member |
| PATCH | `/{scope}/connections/{id}/tools/{tool}` | `{enabled?, risk?, approval?}` (khi lưu sẽ ghim lại `reviewed_hash`) | ToolPolicy | ws admin |
| POST | `/ws/{ws}/connections:import` | `{mcpServers:{…}}` | `{results:[…]}` | ws admin |
| GET | `/ws/{ws}/connections:export` | `ids?` | `{mcpServers:{…}}` | ws admin |
| GET/PUT | `/ws/{ws}/agents/{agentId}/mcp-binding` | AgentBinding | AgentBinding | ws admin hoặc chủ agent |
| GET | `/me/grants` | — | danh sách Grant | bất kỳ |
| DELETE | `/me/grants/{id}` | — | 204 | bất kỳ |
| GET | `/me/connections` | `ws` | `[{connection, mode, status, account_label?}]` | bất kỳ |
| POST | `/me/connections/{id}/oauth:start` | `{return_url}` | `{authorization_url, attempt_id}` | bất kỳ |
| GET/DELETE | `/me/connections/{id}/oauth/attempts/{attemptId}` | — | `{phase, error?}` / 204 | bất kỳ |
| POST | `/me/connections/{id}/token` | `{token}` | `{status}` | bất kỳ |
| DELETE | `/me/connections/{id}/credential` | — | 204 | bất kỳ |
| GET/PATCH | `/org/settings`, `/ws/{ws}/settings` | object settings | settings | Gateway.Admin / ws admin |

Các key settings: org: `client_preapproval_rules`, `dcr_enabled`, `legacy_protocol_compat`, `integration_accounts`, `ssrf_allowlist`, `allowed_origins`, `direct_tool_threshold`, `audit_retention_days_calls`, `audit_retention_days_admin`. ws: `client_registration_policy`, `api_keys_enabled`, `audit_args_mode`.

### 9.4 Thao tác RAG API bắt buộc [RAG-EXISTING hoặc adapter], do gateway gọi

Credential theo §5.4 (GW → RAG): user Entra token cho principal là người thật, API key + `X-Act-As-User` cho integration account, và chỉ API key cho các thao tác *(system)*. Tên thao tác là tên logic: ánh xạ từng thao tác tới route API thực tế của ứng dụng RAG trong bước 0 (§16). Ứng dụng RAG MUST áp dụng phân quyền sẵn có của nó cho caller đã được nhận diện.

| Operation | Request | Response | Used by |
|---|---|---|---|
| `ResolveUser` *(system)* | `{entra_oid}` | `{user_id, display_name, email, active} \| 404` | FR-AUTH-06/09/12 |
| `ProvisionUser` *(system)* | `{entra_oid, email, display_name}` | `{user_id} \| 403` (quy tắc JIT sẵn có) | FR-AUTH-06 |
| `GetUser` *(system)* | `{user_id}` | `{user_id, display_name, email, active, workspaces[], act_as_allowed}` | FR-AUTH-14 |
| `GetWorkspace` *(system)* | `{ws}` | `{id, name, active}` | §5.3 |
| `GetKB` *(system)* | `{ws, kb_id}` | `{id, name} \| 404` | FR-IN-02 |
| `ListAccessibleKBs` | `{ws, kb_ids?, keyword?, page, page_size}` | `{items[{id,name,description,document_count,updated_at}], total}` | T2, FR-IN-07, FR-AUTH-06 |
| `Search` | input T1 với `kb_ids` (chỉ ID) | output T1 (không cắt bớt) | T1 |
| `ListDocuments` | input T3 | output T3 | T3 |
| `ReadDocument` | input T4 | output T4 | T4 |
| `RunAgent` | `{agent_id, question, kb_ids?, conversation_id?}` streaming | sự kiện tiến độ + `{answer, citations, conversation_id, run_id}` cuối cùng | T5 |
| `CancelRun` | `{run_id}` | `{}` | T5 |
| `GetAgent` | `{ws, agent_id}` | `{id, name, owner_id} \| 404` | FR-IN-02, FR-OUT-12 |
| Event → GW | RAG gọi `POST /internal/v1/events {type: user.deleted\|user.disabled\|workspace.deleted, id}` | 204 | FR-OUT-20 |

### 9.5 API nội bộ của gateway cho runtime RAG `/internal/v1` [GW]

Auth và actor context theo §5.4 (RAG → GW); `sub` là end user của cuộc hội thoại. Mọi `user_id` trong path, query hoặc body MUST bằng actor `sub`; nếu không thì 400 `INVALID_ARGUMENT`.

| Method | Path | Request | Response |
|---|---|---|---|
| GET | `/agents/{agentId}/tools` | `conversation_id` | `{mode: direct\|deferred, tools:[{public_name, description, input_schema, risk}], auth_needed:[{connection_id, display_name}]}` |
| POST | `/tool-calls` | `{call_id, agent_id, conversation_id, public_name, arguments, interactive: bool (mặc định true), approval_token?}` | một trong: `{status:"ok", content:[…], structured_content?, is_error:bool, trust:"untrusted", source:{connection,tool}, truncated}` · `{status:"approval_required", approval_id, risk, tool, connection, arguments, expires_at}` · `{status:"auth_required", connection_id, display_name}` · `{status:"denied", error:{code,message}}` |
| POST | `/approvals/{approvalId}/decision` | `{decision: approve\|reject, scope: once\|conversation, modified_arguments?, reason?}` | `{approval_token?, arguments}` (token dùng một lần, gắn với `call_id` + hash của arguments cuối cùng, 5 phút) |
| GET | `/approvals?conversation_id=` | — | các approval đang chờ |
| POST | `/tool-calls/{callId}:cancel` | — | `{cancelled:bool}` |
| POST | `/events` | theo §9.4 | 204 |

**Tính idempotent của `POST /tool-calls`:** `call_id` xác định một lời gọi tool của model. Chỉ lưu các kết quả **terminal** (`ok`, và `denied` sau khi bị reject hoặc timeout), trong 24 giờ; lặp lại một lời gọi đã có kết quả terminal được lưu sẽ trả về kết quả đó mà không thực thi lại. `approval_required` và `auth_required` **không** phải terminal: runtime lặp lại cùng `call_id` sau khi user thực hiện hành động. Một request đồng thời thứ hai với cùng `call_id` trong khi request đầu đang thực thi → 409 `CONFLICT`.

---

## 10. Mô hình dữ liệu [GW]

DB quan hệ. Cột chung: `id uuid pk`, `created_at timestamptz`, `updated_at timestamptz`, `version int`. `enc` = text được mã hóa envelope (AES-256-GCM, data key được bọc bởi KMS key, định dạng `enc:v1:<kid>:<b64>`; khi xoay key thì bọc lại theo lazy). Soft delete = `deleted_at timestamptz null`.

| Table | Columns (type) | Constraints / indexes |
|---|---|---|
| `endpoints` | ws text, name text, description text, enabled bool, kb_scope jsonb, tools jsonb, principal_types jsonb, rate_limit_principal_pm int, rate_limit_endpoint_pm int, max_result_tokens int, ask_agent_id text null, created_by text, deleted_at | unique(ws, lower(name)) where deleted_at null |
| `mcp_clients` | client_id text, registration_type text(cimd\|preregistered\|dcr), client_name text, redirect_uris jsonb, metadata_url text null, logo_uri text null, secret_hash text null, entra_app_id text null, application_type text null, first_seen_at | unique(client_id); unique(entra_app_id) where not null |
| `client_approvals` | client_id text, ws text, status text(pending\|approved\|rejected\|blocked), requested_by text null, decided_by text null, decided_at, reason text null | unique(client_id, ws) |
| `grants` | user_id text, entra_oid text, client_id text, endpoint_id uuid, ws text, scopes jsonb, implicit bool, granted_at, revoked_at null, last_used_at null | unique(user_id, client_id, endpoint_id) (một dòng; revoke đặt `revoked_at`, restore xóa nó) |
| `token_families` | grant_id uuid, entra_refresh_token enc, revoked_at null, revoke_reason text null | idx(grant_id) |
| `refresh_tokens` | family_id uuid, token_hash text, expires_at, absolute_expires_at, rotated_at null | unique(token_hash); idx(family_id) |
| `auth_codes` (Redis) | code_hash, client_id, redirect_uri, code_challenge, resource, user_id, scopes, entra_refresh_token enc | TTL 60 s |
| `integration_accounts` | user_id text, display_name text, added_by text | unique(user_id) |
| `service_principals` | ws text, entra_app_id text, display_name text, integration_account_user_id text, endpoint_ids jsonb, enabled bool, expires_at null, last_used_at null | unique(ws, entra_app_id) |
| `api_keys` | ws text, endpoint_id uuid, integration_account_user_id text, name text, key_hash text, key_hint text, expires_at, last_used_at null, revoked_at null, created_by text | unique(key_hash) |
| `service_keys` | name text, key_hash text, expires_at null, revoked_at null (các giá trị `GW_SERVICE_KEY` mà backend RAG dùng) | unique(key_hash) |
| `blocks` | ws text, endpoint_id uuid null, subject_type text(user\|client\|sp\|key), subject_id text, reason text, created_by text, expires_at null, deleted_at | idx(ws, subject_type, subject_id) |
| `activity` | endpoint_id uuid, ws text, principal_type text, principal_id text, user_id text null, client_id text null, client_name text null, client_version text null, protocol_version text, last_ip inet, last_user_agent text, first_seen_at, last_activity_at, request_count bigint | unique(endpoint_id, principal_type, principal_id, coalesce(client_id,'')); idx(ws, last_activity_at) |
| `connections` | scope text(workspace\|org), ws text null, name text, display_name text, description text, icon_url text null, url text, headers jsonb (giá trị secret được enc), credential_mode text, auth jsonb (không chứa secret), secrets jsonb (giá trị enc), timeouts jsonb, retry jsonb, usage_instructions text, enabled bool, protocol_version text null, health_status text, last_probe_at null, last_error jsonb null, created_by text, deleted_at | unique(scope, coalesce(ws,''), name) where deleted_at null |
| `connection_oauth_clients` | connection_id uuid, issuer text, registration_type text, client_id text, client_secret enc null, as_metadata jsonb, registered_at | unique(connection_id, issuer) |
| `user_credentials` | connection_id uuid, principal_key text (`shared` \| user_id), kind text(oauth\|token\|static), issuer text null, access_token enc, refresh_token enc null, token_type text, scopes jsonb, expires_at null, account_label text null, status text, refresh_lease_id text null, refresh_lease_until null | unique(connection_id, principal_key) |
| `oauth_attempts` (Redis) | attempt_id, connection_id, principal_key, state, code_verifier, expected_issuer, phase, error | TTL 10 phút |
| `tool_catalog` | connection_id uuid, principal_key text, config_fingerprint text, server_name text, server_version text, protocol_version text, instructions text, tools jsonb (kèm hash định nghĩa từng tool), synced_at, expires_at | unique(connection_id, principal_key) |
| `tool_policies` | connection_id uuid, tool_name text, enabled bool, risk text, observed_risk text, approval text, reviewed_hash text, changed bool, updated_by text | unique(connection_id, tool_name) |
| `agent_bindings` | ws text, agent_id text, connections jsonb, access_level text, updated_by text | unique(agent_id) |
| `approvals` | call_id text, agent_id text, conversation_id text, user_id text, connection_id uuid, tool_name text, arguments jsonb (theo audit mode), arguments_hash text, risk text, status text(pending\|approved\|rejected\|timeout\|cancelled), scope text null, decided_by text null, decided_at null, reason text null, expires_at | unique(call_id) |
| `conversation_grants` | conversation_id text, user_id text, connection_id uuid, tool_name text, granted_at | unique(conversation_id, connection_id, tool_name) |
| `tool_call_results` | call_id text, status text(ok\|denied), response jsonb, expires_at (24 giờ) | unique(call_id) |
| `audit_events` | ts timestamptz, request_id text, direction text(inbound\|outbound\|oauth\|admin), ws text null, actor_type text, actor_id text, entra_oid text null, client_id text null, endpoint_id uuid null, connection_id uuid null, tool text null, action text, outcome text(ok\|error\|denied\|rate_limited), error_code text null, latency_ms int null, args jsonb null, result_meta jsonb null, ip inet null, user_agent text null | phân vùng theo tháng trên ts; idx(ws, ts), idx(actor_id, ts) |
| `settings` | scope text(org\|ws), ws text null, key text, value jsonb, updated_by text | unique(scope, coalesce(ws,''), key) |
| `exports` | ws text, requested_by text, filters jsonb, format text, status text, file_ref text null, expires_at | — |

Metrics được đẩy sang backend time-series (OpenTelemetry metrics), không lưu vào DB.

---

## 11. Mã lỗi

| Code | HTTP (admin/internal) | MCP surface | Meaning |
|---|---|---|---|
| `UNAUTHENTICATED` | 401 | 401 + WWW-Authenticate | Credential thiếu hoặc không hợp lệ |
| `AUTH_REQUIRED` | 200 (status=auth_required) | tool error | Credential per_user thiếu/hết hạn |
| `FORBIDDEN` | 403 | 403 hoặc tool error | Thiếu quyền, bị block, loại principal, hoặc client chưa được phê duyệt |
| `NOT_FOUND` | 404 | tool error | Tài nguyên không tồn tại **hoặc không được thấy** (không bao giờ phân biệt hai trường hợp) |
| `INVALID_ARGUMENT` | 400 | tool error (+`details.path`) | Lỗi validation |
| `CONFLICT` | 409 | — | Tên đã tồn tại; `call_id` đồng thời |
| `PRECONDITION_FAILED` | 412 | — | Version không khớp |
| `RATE_LIMITED` | 429 + Retry-After | tool error (+`retry_after_s`) | Đã chạm giới hạn |
| `UPSTREAM_TIMEOUT` | 504 | tool error | Ứng dụng RAG hoặc external server timeout |
| `UPSTREAM_ERROR` | 502 | tool error | Lỗi từ external/RAG (secret đã được che); bao gồm `circuit_open`, `input_required_unsupported` |
| `APPROVAL_REJECTED` / `APPROVAL_TIMEOUT` / `APPROVAL_UNAVAILABLE` | 200 (status=denied) | — | Kết quả HITL |
| `SSRF_BLOCKED` | 400 | — | Địa chỉ đích không được phép |
| `INTERNAL` | 500 | tool error | Lỗi không mong đợi; kèm `request_id` |

Lỗi protocol cấp MCP dùng mã JSON-RPC của MCP 2026-07-28: `-32020` HeaderMismatch, `-32022` UnsupportedProtocolVersion, `-32601` method not found, `-32602` invalid params.

Lỗi tool MCP MUST được trả về dưới dạng `{"resultType":"complete","isError": true, "content":[{"type":"text","text":"<CODE>: <message>"}], "structuredContent":{"error":{"code","message","details"}}}`.

---

## 12. Đặc tả giao diện [RAG]

Chung: mọi trang theo design system của ứng dụng RAG. Mỗi danh sách có trạng thái loading (skeleton), empty, error (kèm Retry), và no-permission. Mỗi hành động phá hủy có hộp thoại xác nhận nêu tên đối tượng. Mỗi URL, snippet và key có nút Copy với toast "Copied". Chuỗi hiển thị được localize EN/VI. Phải đạt WCAG 2.1 AA và thao tác hoàn toàn được bằng bàn phím. Timestamp hiển thị tương đối ("2 min ago") kèm thời gian tuyệt đối trong tooltip.

### 12.1 Điều hướng

| Location | Page | Visible to |
|---|---|---|
| Workspace Settings → Integrations → MCP Server | UI-01, UI-02, UI-03 | ws admin (member: chỉ xem danh sách và hướng dẫn kết nối) |
| Workspace Settings → Integrations → External MCP | UI-04, UI-05, UI-06 | ws admin |
| Org Admin → MCP Gateway | UI-10 | Gateway.Admin |
| My Account → Connected apps | UI-07 | mọi người |
| My Account → My connections | UI-08 | mọi người |
| Agent editor → Tools tab | UI-09 | agent editor |
| Chat | UI-11 cards | mọi người |

### 12.2 Màn hình

**UI-01 Danh sách endpoint**
```
MCP Server                                             [+ New endpoint]
┌──────────────────────────────────────────────────────────────────────┐
│ ● Engineering Docs                     [Enabled ◉]       ⋯           │
│   12 KBs · 4 tools · Users, Service principals                       │
│   https://mcp.co/mcp/7f3a…  [Copy]    Last used 2 min ago · 38 users │
├──────────────────────────────────────────────────────────────────────┤
│ ○ HR Policies                          [Disabled ○]      ⋯           │
│   All KBs · 3 tools · Users           Last used 3 days ago           │
└──────────────────────────────────────────────────────────────────────┘
⋯ : Connect instructions · Edit · Monitor · Delete
```
- Dữ liệu: `GET /ws/{ws}/endpoints`; số user = số grant active phân biệt.
- Toggle gọi PATCH `enabled` ngay (optimistic; hoàn tác nếu lỗi).
- Trạng thái empty: "Publish knowledge to Claude, VS Code and other AI tools" + [Create endpoint].

**UI-02 Tạo/Sửa endpoint (side drawer, 2 bước)** [ref: WeKnora drawer]
- Bước 1 "Configure":

| Field | Control | Validation / behavior |
|---|---|---|
| Name* | text | 1–100, duy nhất (server 409 → hiển thị inline "Name already used") |
| Description | textarea | ≤1000, có bộ đếm |
| Knowledge bases | toggle "All knowledge bases" + multi-select có tìm kiếm | nếu toggle tắt, cần ≥1 |
| Tools | checkbox theo nhóm kèm mô tả; chọn/bỏ chọn theo nhóm | ≥1; chọn `ask` sẽ hiện select *Answering agent* (bắt buộc) |
| Who can connect | checkbox: Users (Microsoft sign-in) ✓, Service principals, API keys | API keys bị disable kèm tooltip "Enable API keys in workspace settings" khi setting ws tắt; ≥1 |
| Limits | ô số: per user/min, per endpoint/min, max result tokens | giới hạn theo FR-IN-02 |
| Enabled | switch | mặc định bật |

- [Save] bị disable cho đến khi hợp lệ. Khi nhận 201, chuyển sang Bước 2.
- Bước 2 "Connect": URL + Copy; tab VS Code · Claude Code · Claude Desktop · Generic, mỗi tab là một code block + Copy; dòng thông tin "People sign in with their Microsoft account the first time they connect. No key needed."

**UI-03 Monitor của endpoint (tab)**

| Tab | Content | Actions |
|---|---|---|
| Overview | KPI tile: Calls (24 h), Active users, Error rate, p95 latency; biểu đồ đường calls/errors theo thời gian (khoảng 1 h/24 h/7 d/30 d); biểu đồ cột top tool và top user; tỷ lệ kết quả rỗng | range picker; tự làm mới 10 s ở khoảng 1 h |
| Connections | bảng: Principal (avatar+tên, hoặc tên SP/key) · Client (tên + version) · First seen · Last activity · Calls · IP; lọc Active/All | Disconnect (xác nhận; chỉ user facade) · Block |
| Clients | bảng: Client (logo+tên) · chip Status (Pending vàng / Approved xanh lá / Rejected xám / Blocked đỏ) · Registration type · host của Client ID · Requested by · Users · First seen; lọc theo status | Approve · Reject · Block (xác nhận, nhập lý do) |
| Access | bảng Grants: User · Client · Granted · Last used · tag Implicit / Revoked; bảng Blocks: Subject · Scope · Reason · Expires | Revoke grant · Restore grant; Block user (dialog: chọn user, phạm vi ws/endpoint, lý do, hết hạn); Unblock |
| Service principals & keys | bảng SP: Name · Entra app ID · Integration account · Endpoints · Expires · Last used · Enabled; bảng Keys: Name · Hint `mcpk_ab12…` · Integration account · Expires · Last used | Add SP (dialog: Entra app ID*, display name*, integration account* (picker chỉ hiển thị account trong allowlist của ws này; trạng thái empty "Ask an org admin to add an integration account"), endpoints*, expiry); Create key (dialog → modal kết quả "Copy this key now. You won't see it again." + Copy + nút "I've copied it" bắt buộc để đóng); Rotate (xác nhận → cùng modal); Revoke |
| Audit | bảng: Time · Actor · Client · Action/Tool · chip Outcome · Latency · Error code; bộ lọc theo §9.3; mở rộng dòng → chi tiết JSON (args, result_meta) | Export (CSV/JSONL) → toast kèm tiến trình → link Download |

**UI-04 Danh sách external connection**
```
External MCP connections                 [Import] [Export] [+ Add connection]
┌───────────────────────────────────────────────────────────────────────────┐
│ [GH] GitHub        github    ● Healthy · 31 tools · Per user (24 connected) ⋯ │
│ [J]  Jira Cloud    jira      ▲ Failing · 18 tools · Shared                  ⋯ │
│ [S]  Sales DB      salesdb   ○ Off                                          ⋯ │
│ [N]  Notion  Org   notion    ▲ Needs setup                                  ⋯ │
└───────────────────────────────────────────────────────────────────────────┘
⋯ : Edit · Test · Tools & policies · Enable/Disable · Usage · Delete
```
- Chip trạng thái theo §7.3; hover hiển thị `last_error` và `last_probe_at`. Huy hiệu "Review needed" xuất hiện khi có bất kỳ tool nào bị đánh dấu `changed`.
- Connection cấp org được gắn tag "Org", và các action sửa bị ẩn với user không phải Gateway.Admin.
- Import: file picker (.json) hoặc dán nội dung → bảng xem trước các entry, kèm kết quả từng entry sau khi submit.

**UI-05 Thêm/Sửa connection (side drawer, theo section)**

| Section | Fields |
|---|---|
| Server | Display name*; Name* (slug, tự điền từ display name, sửa được cho đến khi lưu, sau đó chỉ đọc kèm icon khóa); URL*; Description; Icon URL |
| Authentication | Radio Mode: None · Shared credential · Each user connects own account. Shared → select Type: API key (Header name, mặc định `X-API-Key`; Key*) · Bearer token (Token*) · OAuth (Client ID, Client secret, chip Scopes, Metadata URL, [Discover] hiển thị AS issuer + phương thức đăng ký sẽ dùng (pre-registered / CIMD / DCR / unavailable), nút [Authorize as workspace] sau khi lưu). Per user → Type: OAuth (cùng field, trừ authorize) · Personal token (dòng thông tin). Custom headers: các dòng (Key, Value, Secret ☐), thêm/xóa |
| Agent guidance | Textarea Usage instructions (≤4000) |
| Advanced (thu gọn) | Connect timeout, Call timeout, Retry count, Retry delay |

- Field secret hiển thị "•••••• Set" kèm [Replace] [Clear]. Không chạm vào thì giữ nguyên.
- [Test connection] luôn hiển thị ở cuối. Panel kết quả: thành công → tên/version server, MCP revision (kèm tag "legacy" khi không phải 2026-07-28), latency, số tool kèm danh sách mở rộng được; thất bại → mã lỗi, message và hint (ví dụ `SSRF_BLOCKED` → "10.0.0.5 is a private address. Ask an org admin to allowlist it."; `oauth_required` → [Authorize to test]).
- Thông báo validation field hiện sau lần Save đầu tiên; sau đó hiện theo thời gian thực. [ref: deepseek-harness problem codes]
- Save → khi thành công, mở UI-06 với banner "Review tool policies" nếu có tool nào bị disable mặc định.

**UI-06 Tools & policies**
- Bảng: Tool name · Description (mở rộng → danh sách property của input schema, field bắt buộc đánh dấu `*`) · Server hints (chip: read-only / destructive) · Risk (select read/write/destructive; các mức dưới sàn bị disable) · Approval (select Never / On write / Always) · Enabled (switch).
- Tool bị đánh dấu `changed` hiển thị chip "Changed since review" và action [Review] mở diff trước/sau của mô tả và schema; lưu dòng đó sẽ ghim lại tool.
- Thanh thao tác hàng loạt: "Enable all read-only", "Disable all".
- Banner khi số tool được bật > `direct_tool_threshold`: "Agents will discover these tools on demand." [ref: AnythingLLM >10 tools warning]
- [Refresh tools] kèm thời điểm sync gần nhất.

**UI-07 Connected apps (user)**
```
Connected apps
Claude Desktop   → Engineering Docs   Connected 30 Nov 2026 · Last used 2 h ago  [Disconnect]
VS Code          → HR Policies        Connected 1 Dec 2026  · Last used 5 min ago [Disconnect]
```
Disconnect = `DELETE /me/grants/{id}` (xác nhận).

**UI-08 My connections (user)**
```
My connections
GitHub       ● Connected as @alice       [Reconnect] [Disconnect]
Notion       ○ Not connected             [Connect]
Jira Cloud   Shared by workspace — nothing to do
Confluence   ▲ Sign-in expired           [Reconnect]
```
- Connect → mở popup `authorization_url`. Dòng hiển thị "Waiting for sign-in… [Open again] [Cancel]". Poll attempt mỗi 2 s (tối đa 10 phút). Thành công → toast + cập nhật dòng. Popup bị chặn → link dự phòng.
- Chế độ personal token → dialog có ô nhập token.

**UI-09 Agent editor → tab Tools (mục External MCP)**
- Danh sách connection khả dụng (ws + org; chỉ enabled): checkbox, icon, tên, chip status, mode. Mở rộng → radio "All enabled tools" / "Selected tools" + checklist tool (chỉ tool enabled).
- Connection per-user hiển thị trạng thái của chính editor và ghi chú "Each user will be asked to connect when the agent needs it. Scheduled runs cannot use per-user connections that need sign-in."
- Radio Access level: Read only · Ask before changes (mặc định) · Act automatically. Chọn "Act automatically" sẽ hiện cảnh báo.
- Dòng tóm tắt: "N tools · exposed directly | discovered on demand".

**UI-10 Org admin (Gateway.Admin)**
- Integration accounts: bảng (User · Email · Workspaces · Số SP/key đã gắn) + [Add] (chọn user) + Remove (xác nhận, nêu rõ số SP và key sẽ bị disable).
- Pre-registered clients: bảng + [Add] (name, redirect URIs, Entra app ID tùy chọn).
- Form settings: quy tắc tiền phê duyệt client (dòng: regex client ID, regex redirect URI), DCR enabled, legacy protocol compatibility, SSRF allowlist (host/CIDR), allowed origins, direct tool threshold, audit retention days.
- Connection cấp org: giống UI-04/05 với scope = org.

**UI-11 Chat cards**
- *Approval card*: header "Approval needed", "**{agent}** wants to run **{connection} › {tool}**", chip risk (Write vàng / Destructive đỏ); argument là form sinh từ input schema (dự phòng: JSON editor); đếm ngược (10 phút). Nút: [Reject] (lý do tùy chọn) · [Approve once] · [Approve for this conversation] (ẩn với destructive). Sau khi quyết định, card thu gọn thành "✓ Approved by you · 14:02" / "✗ Rejected".
- *Connect card*: "This step needs **{connection}**. [Connect {connection}]". Sau khi thành công, card hiển thị "Connected ✓" và run tiếp tục tự động. Khi hết 5 phút timeout: "Continued without {connection}."
- *Tool trace row*: icon · `connection › tool` · status (spinner đang chạy / ✓ / ✗) · latency. Mở rộng → arguments và kết quả đã cắt (2000 ký tự đầu) + nhãn "untrusted external content".

### 12.3 Trang do gateway host [GW]
Consent, Waiting for admin approval, và Error (`client_blocked`, `user_not_allowed`, `no_access`, `endpoint_disabled`, `invalid_request`). HTML tĩnh tối giản với logo của org, EN/VI, không có script bên ngoài, CSP `default-src 'self'`.

---

## 13. Chuỗi xử lý chính

**S1 Delegated connect (facade)**
1. Client → `POST /mcp/{id}` không có token → 401 + `resource_metadata`.
2. Client → GET protected-resource metadata → GET AS metadata. Client tự nhận diện bằng URL CIMD (hoặc pre-registration, hoặc DCR).
3. Trình duyệt → `/oauth/authorize?…&resource=<endpoint URL>` → 302 sang Entra.
4. Đăng nhập Entra (MFA/Conditional Access do Entra xử lý) → `/oauth/entra/callback` → ResolveUser/ProvisionUser → active/block → phê duyệt client (FR-AUTH-07) → kiểm tra KB → consent.
5. Allow → 302 `redirect_uri?code&state&iss` → `POST /oauth/token` (kèm `resource`) → access (15 phút) + refresh.
6. Client → `server/discover` (tùy chọn) → `tools/list` → `tools/call`, mỗi lời gọi là một POST độc lập với bearer token, `_meta`, và header `Mcp-*` → pipeline §5.3 → RAG API với user Entra token (§5.4) → kết quả; audit; cập nhật activity.
7. Refresh mỗi ≤15 phút: gateway đổi refresh token Entra (đồng thời lấy RAG API token mới) và kiểm tra lại theo FR-AUTH-09.

**S2 Service principal**
SP lấy Entra token cho `api://mcp-gateway/.default` → `POST /mcp/{id}` → nhánh application của FR-AUTH-12 → tra cứu SP theo `azp` → RAG API key + `X-Act-As-User` = integration account đã gắn → pipeline.

**S2b Direct Entra user token**
Agent nội bộ lấy delegated Entra token cho `api://mcp-gateway/MCP.Access` → `POST /mcp/{id}` → nhánh delegated của FR-AUTH-12 → on-behalf-of exchange lấy RAG API token → RAG API với tư cách user.

**S3 Agent dùng tool per-user cần approval**
1. Runtime → `GET /internal/v1/agents/{a}/tools` → danh sách tool có `mcp__jira__create_issue`; `auth_needed:[jira]`.
2. Model gọi tool → `POST /tool-calls` (call_id C) → `auth_required` → connect card → user kết nối (FR-OUT-07) → runtime lặp lại C.
3. → `approval_required` (write, confirm_writes) → approval card → user approve once → `/approvals/{id}/decision` → `approval_token` + arguments cuối cùng.
4. → `POST /tool-calls` (C, token, arguments cuối cùng) → gateway gọi Jira MCP bằng token của user → `ok` (untrusted, lưu là terminal) → model; audit event cho từng bước.

**S4 Refresh lease race**: theo FR-OUT-09.

**S5 Disconnect**: admin disconnect một user → thu hồi family trong DB + Redis publish `revoke:{family}` → mọi instance thêm `sid` vào tập revoked (TTL = thời gian sống của access token) → request kế tiếp với access token đó → 401; refresh → `invalid_grant`.

**S6 Tài khoản Entra bị vô hiệu hóa**: ở lần refresh kế tiếp (≤15 phút) việc đổi refresh token Entra thất bại → family bị thu hồi → client phải authorize lại → Entra từ chối đăng nhập.

---

## 14. Yêu cầu phi chức năng

| ID | Category | Requirement |
|---|---|---|
| NFR-01 | Latency | Độ trễ gateway thêm vào p95 ≤ 50 ms (không tính thời gian RAG/external). `tools/list` p95 ≤ 300 ms. `search` end-to-end p95 ≤ 2 s với 10 KB (phụ thuộc RAG). Admin API p95 ≤ 300 ms. |
| NFR-02 | Capacity | 2.000 user; 500 connection active đồng thời; 50 req/s duy trì, 200 req/s burst inbound; 100 external connection; 500 lời gọi outbound đồng thời. Được xác nhận bằng load test. |
| NFR-03 | Scalability | Instance stateless; mọi state bền vững nằm trong DB/Redis; bất kỳ instance nào cũng phục vụ được bất kỳ request nào; scale-out ngang không cần đổi cấu hình. |
| NFR-04 | Availability | 99.9 % mỗi tháng cho `/mcp/*` và `/oauth/*`; ≥ 2 instance trên nhiều zone; rolling deploy không downtime; graceful shutdown hoàn tất các request đang xử lý trong ≤ 30 s (các luồng `ask` đang mở bị đóng; client gửi lại). |
| NFR-05 | Degradation | Redis down → dùng rate-limit dự phòng (§5.5), bộ đếm activity được buffer trong bộ nhớ, OAuth attempt thất bại với lỗi rõ ràng, kiểm tra revocation chuyển sang DB. RAG down → tool inbound trả về `UPSTREAM_ERROR`. Gateway down → ứng dụng RAG vẫn hoạt động không có external tool (FR-OUT-23). |
| NFR-06 | Security | TLS 1.2+ với HSTS; credential và kiểm soát GW ↔ RAG theo §5.4 (user Entra token; không có credential nào hành động được như user tùy ý); signing key và API key nằm trong KMS/Key Vault có xoay vòng; PKCE ở mọi nơi; token bị ràng buộc với audience; không có credential trong URL; secret được mã hóa envelope (AR-3); SSRF guard (FR-OUT-16); kiểm tra Origin (§5.3); CSRF trên trang consent; denylist scheme của redirect URI (FR-AUTH-04); OWASP ASVS L2 cho admin API và các endpoint OAuth; quét lỗ hổng dependency trong CI. |
| NFR-07 | Privacy | Tối thiểu hóa dữ liệu theo FR-MON-05; purge dữ liệu user theo FR-OUT-20; truy cập export audit được audit lại. |
| NFR-08 | Observability | OpenTelemetry traces: nhận và truyền `traceparent`/`tracestate` từ `_meta` của MCP và header HTTP, GW→RAG và GW→external; log JSON có cấu trúc với `request_id`, `ws`, `principal_id` (không có secret); metrics: `mcp_requests_total{endpoint,tool,outcome}`, `mcp_request_duration_seconds`, `mcp_active_connections`, `outbound_calls_total{connection,tool,outcome}`, `outbound_call_duration_seconds`, `oauth_refresh_failures_total`, `ratelimit_hits_total`, `circuit_state{connection}`. |
| NFR-09 | Reliability | Chỉ tool risk=read mới được auto-retry outbound. `tool-calls` idempotent theo §9.5. Circuit breaker theo FR-OUT-18. |
| NFR-10 | Operability | `/healthz` (process), `/readyz` (DB, Redis, KMS, RAG reachable). Cấu hình qua biến môi trường + bảng `settings`. Migration DB có version và có thể đảo ngược. |
| NFR-11 | Compatibility | Inbound được kiểm chứng với: bộ conformance MCP 2026-07-28, MCP Inspector, Claude Desktop, Claude Code, VS Code, và một agent dùng MSAL (Entra token trực tiếp). Copilot Studio chỉ được xác minh **nếu** MCP connector của nó hỗ trợ một trong: CIMD, DCR, hoặc Entra app đã pre-register; cơ chế của nó cần xác nhận ở bước 0. Outbound được kiểm chứng với: một server 2026-07-28 dùng OAuth + CIMD hoặc DCR, một server dùng API key, và một server cũ (2025-06-18 hoặc 2025-11-25). |
| NFR-12 | Usability | EN/VI; WCAG 2.1 AA; mọi luồng thao tác được bằng bàn phím; hành động phá hủy có xác nhận. |
| NFR-13 | Testability | Contract test cho các thao tác RAG API ở §9.4; RAG mock cho CI của gateway; MCP conformance test cho inbound server. |
| NFR-14 | Standards currency | Dùng MCP SDK triển khai revision 2026-07-28 (Tier 1 SDK). Hành vi protocol không được đặc tả ở đây sẽ theo MCP spec. |

---

## 15. Kiểm thử chấp nhận (Given / When / Then)

| ID | Scenario |
|---|---|
| AC-01 | **Given** endpoint E phạm vi KB1, KB2 và user U chỉ có quyền RAG với KB1, **when** U kết nối Claude Desktop bằng Microsoft sign-in và gọi `search`, **then** kết quả chỉ chứa chunk của KB1 và `list_knowledge_bases` chỉ trả về KB1. |
| AC-02 | **Given** U đang kết nối, **when** admin disconnect U, **then** lời gọi kế tiếp của U thất bại với 401 trong vòng 5 s và client phải authorize lại. |
| AC-03 | **Given** chính sách ws `admin_approval` và một client mới C, **when** U đăng nhập, **then** trang "Waiting for admin approval" được hiển thị, C xuất hiện là Pending với "Requested by U", và sau khi Approve, U có thể hoàn tất authorization. **And** một request authorize không hoàn tất đăng nhập Entra sẽ không tạo dòng approval nào. |
| AC-04 | **Given** một Entra delegated token trực tiếp có `azp` không phải pre-registered client đã được phê duyệt, **when** nó gọi `/mcp/E`, **then** 403 `client_not_approved`. **Given** một implicit grant mà admin đã thu hồi, **when** cùng token gọi lại, **then** 403 `grant_revoked` và không có dòng grant mới nào được tạo. |
| AC-05 | **Given** SP S gắn với integration account IA (có quyền RAG tới KB2), **when** S gọi `search` trên E, **then** chỉ trả về kết quả của KB2. SP chưa đăng ký nhận 403. **Given** một ws admin cố gắn account không có trong allowlist, **then** 400 `FORBIDDEN`. |
| AC-06 | **Given** `api_keys_enabled=false`, **when** admin cố tạo key, **then** 400 `FORBIDDEN`. Khi đã bật, giá trị key cũ sau khi xoay nhận 401 trong vòng 5 s. |
| AC-07 | **Given** bất kỳ lời gọi inbound hoặc outbound nào, **then** tồn tại đúng một audit event với outcome chính xác, và không có field nào chứa token, secret hoặc nội dung kết quả. |
| AC-08 | **Given** URL connection `http://169.254.169.254/` hoặc một host phân giải tới 10.0.0.0/8 (không nằm trong allowlist), **when** được lưu, test, hoặc đạt tới qua redirect, **then** `SSRF_BLOCKED`. |
| AC-09 | **Given** một connection OAuth per_user, **when** U nhấn Connect trong UI-08, **then** trạng thái chuyển thành Connected và agent chỉ liệt kê tool của connection đó cho U. **And** một callback có `iss` khác với issuer đã ghi nhận sẽ làm attempt thất bại. |
| AC-10 | **Given** một agent có `confirm_writes` và một write tool, **when** model gọi nó, **then** approval card được hiển thị; Reject → model nhận `APPROVAL_REJECTED`; Approve once → lặp lại cùng `call_id` kèm token sẽ thực thi tool đúng một lần; lời gọi sau với `call_id` mới sẽ hỏi lại. |
| AC-11 | **Given** một destructive tool, **then** "Approve for this conversation" không được đưa ra, và tool bị disable mặc định sau khi discovery. |
| AC-12 | **Given** một agent được gắn 35 tool (> ngưỡng 20), **then** chế độ tools response là `deferred`, chỉ expose đúng `mcp_discover`, `mcp_describe`, `mcp_call`, và một write tool được gọi qua `mcp_call` vẫn kích hoạt approval. |
| AC-13 | **Given** hai instance gateway và một per_user token sắp hết hạn, **when** cả hai cùng nhận lời gọi đồng thời, **then** chỉ có đúng một request refresh được gửi tới provider. |
| AC-14 | **Given** RAG phát `user.deleted` cho U, **then** trong vòng 5 phút grant, credential và token family của U bị xóa và token của U bị từ chối. |
| AC-15 | **Given** gateway đang down, **when** user chat với một agent được gắn external tool, **then** chat vẫn hoạt động không có chúng và thông báo được hiển thị. |
| AC-16 | Mọi màn hình UI-xx hiển thị được ở EN và VI, vượt qua kiểm tra axe tự động không có lỗi nghiêm trọng, và thao tác được bằng bàn phím. |
| AC-17 | Load test đáp ứng NFR-01/02 với tỷ lệ lỗi 0 % (không tính rate limiting có chủ đích). |
| AC-18 | **Given** một `redirect_uri` là `javascript:alert(1)` hoặc `data:text/html,…`, **when** được đăng ký bằng bất kỳ cơ chế nào hoặc dùng tại authorize, **then** bị từ chối. |
| AC-19 | **Given** tài khoản Entra của U bị vô hiệu hóa, **then** trong vòng 15 phút quyền MCP của U dừng lại (refresh thất bại) và việc authorize lại bị từ chối. |
| AC-20 | **Given** một client MCP 2026-07-28, **when** nó gửi `tools/call` với header `Mcp-Name` khác `params.name`, **then** HTTP 400 với `-32020`; GET tới `/mcp/E` trả về 405; không có response nào mang `Mcp-Session-Id`. |
| AC-21 | **Given** một external server thay đổi mô tả của một write tool đã review, **when** catalog được làm mới, **then** tool bị đánh dấu changed, các lời gọi bị từ chối `FORBIDDEN`, và tool hoạt động trở lại sau khi admin review lại. |
| AC-22 | **Given** một facade user U, **when** U gọi `search`, **then** RAG API nhận Bearer token có `oid` là U và `aud` là RAG API, và không có header `X-Act-As-User`. **Given** RAG API key được dùng với `X-Act-As-User` chỉ định một user không phải integration account, **then** ứng dụng RAG trả về 403. |

---

## 16. Triển khai

Công việc được chia thành **bước 0 cộng hai kế hoạch độc lập**. Plan B chỉ phụ thuộc vào phần Foundation của Plan A.

| Stage | Content |
|---|---|
| **Bước 0 — Phân tích khoảng trống RAG API** (trước mọi kế hoạch) | Ánh xạ mọi thao tác §9.4 tới một route RAG API thực tế. Xác nhận: (a) RAG API chấp nhận Entra Bearer token và nhận diện user theo `oid`; sửa App ID URI và tên scope của `rag-app-api`; xác nhận các gateway app có thể được pre-authorize và admin consent; xác nhận RAG API key có thể bị giới hạn cho thao tác hệ thống và cho act-as các integration account đã liệt kê (A-1); (b) tra cứu user theo Entra `oid` và JIT provisioning; (c) những tham số `search` nào RAG API thực sự hỗ trợ (`mode`, `rerank`, `filters`, `min_score`, `document_ids`) và loại bỏ phần còn lại khỏi T1; (d) deep link tới document/chunk (A-3); (e) API chạy agent có streaming và cancel (chỉ cần cho `ask`); (f) sự kiện vòng đời user/workspace; (g) cách Copilot Studio xác thực với MCP server (NFR-11). Kết quả: một danh sách khoảng trống ngắn và các adapter mà đội RAG cần bổ sung. **Nếu (a) không khả thi, dừng lại và xem xét lại §5.4 cùng owner** (phương án dự phòng: API key + user assertion ngắn hạn do gateway ký). |
| **Plan A — Foundation + Tính năng 1** | *Foundation:* khung service, DB + migration, secret vault, credential GW ↔ RAG (§5.4: Entra user token, on-behalf-of, API key), pipeline audit, settings, BFF proxy [RAG]. *A1:* facade (FR-AUTH-01…11), MCP endpoint stateless (FR-IN-01…04, 07…10), tool T1–T4, rate limit, activity + audit + monitor (FR-MON-01…06, 08), UI-01…03, UI-07, trang của gateway. *A2:* Entra token trực tiếp (FR-AUTH-12), integration account + service principal (FR-AUTH-14, FR-IN-05), export audit (FR-MON-07), UI-10. *A3:* API key (FR-AUTH-13, FR-IN-06), `ask` (T5, FR-IN-11). |
| **Plan B — Tính năng 2** | *B1:* connection với credential API key và bearer kiểu `none`/`shared` (FR-OUT-01…05, 10…16, 18, 19), agent binding, policy + approval, runtime hook (FR-OUT-21…23), UI-04…06, UI-09, approval card và trace của UI-11. *B2:* OAuth tới external server, shared và per-user (FR-OUT-06…09), UI-08, connect card của UI-11, purge theo vòng đời (FR-OUT-20). *B3:* import/export (FR-OUT-17), connection cấp org. |

---

## 17. Nhật ký quyết định

| # | Decision | Made by |
|---|---|---|
| D-1 | Truy cập chính là theo từng user; SP là thứ yếu; API key là fallback | Owner |
| D-2 | Credential mode shared + per_user | Owner |
| D-3 | Service gateway tách biệt (ADR-1) | Owner |
| D-4 | Ứng dụng RAG đã tồn tại; spec định nghĩa các thao tác API cần thiết (§9.4) cùng các hạng mục tích hợp [RAG] | Owner |
| D-5 | Ứng dụng RAG chỉ có SSO account; principal không phải người gắn vào SSO integration account; mô hình phân quyền RAG không đổi | Owner |
| D-6 | Gateway gọi RAG API bằng Entra token của chính user (on-behalf-of) cho user là người thật; API key chỉ dùng cho thao tác hệ thống, integration account và các lời gọi RAG → GW | Owner |
| D-7 | Dùng revision MCP mới nhất (2026-07-28) | Owner |
| D-8 | Các sửa lỗi từ review và cắt giảm phạm vi của v1.1 (refresh dựa trên Entra, bắt buộc `resource`, hai kế hoạch, stateless, cắt giảm ở §1.3) | Owner (review đã được phê duyệt) |
| D-9 | Gateway sở hữu cả inbound và outbound (ADR-2) | Designer — review |
| D-10 | Facade hỗ trợ CIMD + pre-registration, DCR giữ sau `dcr_enabled` (mặc định bật); chính sách client mặc định `admin_approval`; phê duyệt theo từng workspace trên client toàn cục; phê duyệt được đánh giá sau khi đăng nhập | Designer — review |
| D-11 | Entra delegated token trực tiếp yêu cầu pre-registered client được phê duyệt theo từng ws; consent của Entra thay thế consent của gateway | Designer — review |
| D-12 | Khớp user chỉ theo Entra `oid`; JIT provisioning theo quy tắc RAG sẵn có; không liên kết theo email | Designer — review |
| D-13 | Admin UI nằm trong ứng dụng RAG qua BFF; gateway chỉ host trang consent/lỗi | Designer — review |
| D-14 | Token: access 15 phút; refresh 30 ngày sliding / 90 ngày tuyệt đối, xoay vòng | Designer — review |
| D-15 | Tool external không phải read-only bị disable cho đến khi được review; tool đã changed cần review lại; tool destructive không bao giờ được "approve for conversation" | Designer — review |
| D-16 | Ngưỡng 20 tool để phân biệt direct và deferred | Designer — review |
| D-17 | Integration account chỉ được đưa vào allowlist bởi `Gateway.Admin` | Designer — review |
| D-18 | Client inbound cũ (2025-06-18, 2025-11-25) được phục vụ theo kiểu stateless sau `legacy_protocol_compat` (mặc định bật); outbound fallback sang `initialize` cho server cũ; transport HTTP+SSE cũ không được hỗ trợ | Designer — review |
| D-19 | `X-Act-As-User` chỉ giới hạn cho integration account trong allowlist (ứng dụng RAG thực thi); header thuần `X-Gateway-Actor` được tin cậy trên lời gọi RAG → GW, kèm các kiểm soát của §5.4 | Designer — review |
| D-20 | Audit mặc định lưu query arguments (có thể cấu hình), không bao giờ lưu nội dung kết quả | Designer — review |
| D-21 | Tool inbound là read-only trong v1 | Designer — review |

## 18. Để lại cho người triển khai

Ngôn ngữ lập trình và framework; MCP SDK (phải thỏa NFR-14); DB engine (quan hệ); Redis hoặc tương đương; nhà cung cấp KMS; thư viện JWT; thư viện component chart/UI (trong design system của RAG); nền tảng container/orchestration; buffer nạp audit (queue hoặc ghi trực tiếp); công cụ load test; OpenTelemetry exporter cụ thể.

## 19. Bản đồ tham chiếu (chỉ để hiểu)

| Topic | Reference |
|---|---|
| MCP 2026-07-28: changelog, Streamable HTTP, authorization | https://modelcontextprotocol.io/specification/2026-07-28/changelog · https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http · https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization |
| Mô hình endpoint, băm token, tool catalog, drawer 2 bước, connect snippet | WeKnora `internal/types/mcp_endpoint*.go`, `internal/mcpserver/`, `frontend/src/views/integrations/McpServerIntegrationSettings.vue` |
| Mô hình external service, OAuth (discovery, DCR, PKCE, refresh lease), endpoint credential, tool approval, SSRF | WeKnora `internal/mcp/oauth_*.go`, `internal/handler/mcp_credentials.go`, `internal/agent/approval/`, `internal/utils/security.go` |
| OIDC login (state HMAC, nonce, PKCE) | WeKnora `internal/handler/auth.go`, `internal/utils/oidc_state.go` |
| Schema tool retrieval, enrichment tools/list theo từng caller, import/export, che secret, SSRF | RAGFlow `internal/mcp/tools.json`, `internal/mcp/server.go`, `internal/service/mcp_export.go`, `internal/mcp/client/mcp_ssrf.go` |
| Vòng đời server UX, toggle từng tool, cảnh báo khi > N tool | AnythingLLM `server/utils/MCP/`, `frontend/src/pages/Admin/Agents/MCPServers/` |
| Trạng thái status, giai đoạn tài khoản OAuth, mã validation form, đặt tên tool, nạp tool theo nhu cầu | deepseek-harness `packages/mcp/mcp-client/`, `packages/mcp/mcp-account/`, `packages/experimental/client-ui-connectors/src/server-form.ts`, `.agents/notes/implemented/feature/2026-10-08-mcp-on-demand-tool-loading.md` |
