# SRS — MCP Gateway (RAG MCP Server + External MCP Connections)

| Field | Value |
|---|---|
| Document ID | SPEC-MCPGW-001 |
| Version | 1.3 (draft) |
| Date | 2026-12-03 |
| Audience | Implementation agents and engineers |
| Language | English (Vietnamese: `2026-12-03-mcp-gateway-design.vi.md`; this English file is normative on conflict) |
| Status | Awaiting owner approval |

**Changes in 1.1:** target MCP revision 2026-07-28 (stateless core); RAG integration through the RAG API with an API key; non-human principals bound to SSO integration accounts (the RAG app has no service accounts); six defects fixed from review (redirect schemes, pending-client spam, account-binding escalation, approval idempotency, deferred call tool, implicit-grant revocation); Entra-backed refresh; tool-definition pinning; scope reduced and split into two delivery plans.

**Changes in 1.2:** the gateway calls the RAG API **as the user with an Entra access token** (on-behalf-of) for human principals; the RAG API key is kept only for system operations and for acting as allowlisted integration accounts (§5.4).

**Changes in 1.3:** the gateway also hosts the **agent sandbox MCP endpoint** `/mcp/agent` (§6.3) used by the coding agents of SPEC-AGSBX-001. The sandbox authenticates with its `SESSION_TOKEN`; the gateway exchanges it at the RAG app for a short-lived, KB-limited RAG API token (§5.4). This replaces the BE-hosted `/agent/mcp` of SPEC-AGSBX-001 D-15 (owner decision D-22). Sandboxes get no external MCP connections in v1 (D-23).

---

## 0. Conventions

- Keywords **MUST**, **MUST NOT**, **SHOULD**, **SHOULD NOT**, **MAY** follow RFC 2119.
- Requirement IDs:
  - `FR-AUTH-nn`: identity and authorization
  - `FR-IN-nn`: Feature 1, the inbound RAG MCP server
  - `FR-OUT-nn`: Feature 2, outbound external MCP connections
  - `FR-AGT-nn`: Feature 3, the agent sandbox MCP endpoint
  - `FR-MON-nn`: monitoring and audit
  - `UI-nn`: user interface
  - `NFR-nn`: non-functional
  - `AC-nn`: acceptance test
- Component ownership tags:
  - **[GW]**: built in the new MCP Gateway service.
  - **[RAG]**: built in the existing RAG application (integration work).
  - **[RAG-EXISTING]**: an existing RAG app capability that is consumed and MUST NOT be changed.
- `ws` = RAG app workspace ID. All timestamps are UTC ISO-8601. All IDs are opaque strings; the gateway generates UUIDv7.
- Every default value in this document is a configurable setting unless marked *(fixed)*.
- "MCP spec" means the Model Context Protocol specification revision **2026-07-28** unless another revision is named.
- `[ref: X]` points to the reference implementation in this repo that the behavior was derived from. Use it for understanding only; do not copy code. The reference repos predate MCP 2026-07-28; where they conflict with the MCP spec, the MCP spec wins.

---

## 1. Purpose and scope

### 1.1 Purpose
Provide one new service, the **MCP Gateway**, that:
1. **(Feature 1, inbound)** exposes the existing RAG application's knowledge bases (KBs) as MCP servers to external AI agents and backend systems. Authentication uses Microsoft Entra ID (SSO). The service enforces permissions and provides connection monitoring and audit.
2. **(Feature 2, outbound)** manages connections from the RAG application to external MCP servers and lets RAG app agents call their tools under credential, policy, and approval control.
3. **(Feature 3, agent sandbox)** gives the opencode coding agent that runs in isolated sandboxes (SPEC-AGSBX-001) read-only access to the session user's knowledge bases over MCP, on a private network path, without any Entra token in the sandbox.

### 1.2 In scope
- Gateway service (all [GW] items).
- Integration requirements on the RAG app ([RAG] items): admin/user UI pages, BFF proxy, agent-runtime hook, chat cards, and the API operations in §9.4.

### 1.3 Out of scope (v1)
- Multiple Entra tenants (single tenant only).
- Write tools on the inbound server (`add/update/delete_document`). Names are reserved.
- MCP resources, prompts, sampling, elicitation, tasks, and `subscriptions/listen` on the inbound server.
- Changes to the RAG app permission model. Service-account user types in the RAG app.
- `stdio` and legacy HTTP+SSE transports for external servers.
- Alerts/notifications, LLM-generated usage instructions, hashed audit mode.
- General-purpose API gateway functions.
- External MCP connections (Feature 2) for sandbox agents; write tools and `ask` on the agent endpoint (§6.3).

### 1.4 Anti-requirements (MUST NOT happen)
- AR-1: A single leaked static secret exposes a whole endpoint as the *primary* access path.
- AR-2: The gateway stores or evaluates KB ACLs itself.
- AR-3: A secret or token appears in any API response, log line, trace attribute, or audit record.
- AR-4: An agent executes a write or destructive external tool without a policy decision that allows it.

### 1.5 Glossary

| Term | Definition |
|---|---|
| Endpoint | A published inbound MCP server instance in a workspace. Has a KB scope, a tool allowlist, and limits. URL `https://{GW_HOST}/mcp/{endpointId}`. |
| MCP client | An application that connects to an endpoint (Claude Desktop, VS Code, Copilot Studio, custom agent). |
| Principal | Caller identity: `user`, `service_principal`, or `api_key`. |
| Integration account | An ordinary RAG app SSO user (a dedicated Entra account) that an org admin has allowlisted in the gateway for use by non-human principals. Its KB rights are granted in the RAG app exactly like any other user's. |
| Grant | A user's consent for an (MCP client, endpoint) pair. |
| Token family | The chain of rotating refresh tokens that started from one authorization. |
| Connection | A registered external MCP server (Feature 2). |
| Credential mode | How a connection authenticates: `none`, `shared`, or `per_user`. |
| Tool policy | Per-tool settings on a connection: enabled flag, risk level, approval rule. |
| Agent binding | Which connections and tools a RAG app agent may use, and at which access level. |
| Agent session | One coding-agent conversation in a sandbox (SPEC-AGSBX-001). Owned by one RAG user; carries a fixed list of KB IDs (`kbIds`). |
| `SESSION_TOKEN` | Opaque 256-bit credential the RAG BE issues to one live sandbox (SPEC-AGSBX-001 FR-LLM-02). The RAG BE stores only its hash and revokes it when the sandbox stops. |
| Session RAG token | Short-lived RAG API credential the RAG BE issues in exchange for a `SESSION_TOKEN` (§5.4). It acts as the session's user and is limited to the session's KBs. |

---

## 2. System context

### 2.1 Components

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
servers              │ Internal API /internal/v1           │ session   │  BFF proxy, agent-runtime │
                     │ Rate limiter · Audit · Secret vault │ token     │  hook, chat cards,        │
Agent sandboxes ─────► Agent MCP /mcp/agent (private port) │ exchange─►│  agent sessions           │
 (SESSION_TOKEN,     └───────┬───────────────┬─────────────┘           └──────────────────────────┘
  private network)
                             │               │
                        Gateway DB         Redis (rate limit, OAuth state, revocation
                        (relational)        pub/sub, refresh leases, activity counters)
```

### 2.2 Ownership matrix

| Capability | GW | RAG | Entra |
|---|---|---|---|
| OAuth AS facade, client registration, consent page, token issuance | ✔ | | user authentication |
| Inbound MCP protocol, tool dispatch, rate limit, activity tracking | ✔ | | |
| KB permission evaluation, retrieval, document read, `ask` | | ✔ (existing) | |
| User directory (SSO accounts), KB grants | | ✔ (existing) | groups |
| Integration-account allowlist; SP/key → account binding | ✔ | | |
| Outbound MCP clients, credentials, OAuth to external, SSRF guard | ✔ | | |
| Tool policy evaluation, approval records | ✔ | | |
| Admin/user UI pages, chat cards | | ✔ (new pages) | |
| Agent loop calling external tools | | ✔ (hook) | |
| Audit store and metrics | ✔ | | |
| Agent MCP endpoint `/mcp/agent`: protocol, tool dispatch, rate limit, audit | ✔ | | |
| Agent sessions, `SESSION_TOKEN` issue/revoke, session-token exchange | | ✔ (new, SPEC-AGSBX-001) | |

---

## 3. Constraints and assumptions

| ID | Constraint / assumption |
|---|---|
| C-1 | The IdP is Microsoft Entra ID with a single tenant (`ENTRA_TENANT_ID`). |
| C-2 | The MCP protocol revision is **2026-07-28** (stateless core: no `initialize` handshake, no protocol sessions). Transport is Streamable HTTP in both directions. Legacy revisions are handled per FR-IN-04 (inbound) and FR-OUT-05 (outbound). |
| C-3 | Inbound auth follows the MCP 2026-07-28 Authorization spec: RFC 9728 protected-resource metadata, RFC 8414 AS metadata, OAuth 2.1, PKCE S256, RFC 8707 resource indicators, RFC 9207 `iss`, Client ID Metadata Documents (CIMD) preferred, DCR deprecated. |
| C-4 | Entra does not support CIMD, RFC 7591 DCR, or arbitrary `resource` audiences. Therefore the gateway MUST implement its own authorization server (facade) and use Entra only to authenticate users. |
| C-5 | The RAG app is the single source of truth for users, workspaces, KBs, and permissions. Its permission model MUST NOT be modified. |
| C-6 | The RAG app has **only SSO user accounts**; there is no service-account type. Non-human principals (SP, API key) MUST be bound to an SSO **integration account** (glossary). Permissions are whatever the RAG app grants that account. |
| C-7 | The gateway calls the RAG API **as the end user with an Entra access token** whenever a human user is the principal. API keys are used only for system operations, for acting as integration accounts, and for RAG → gateway calls (§5.4). For agent sessions, where no Entra token exists, the gateway uses a session RAG token issued by the RAG app (§5.4). |
| C-8 | Architecture: a separate gateway service (ADR-1). |
| A-1 | The RAG API offers the operations in §9.4, **accepts Entra Bearer access tokens** (validating signature, issuer, audience, tenant, and scope, and identifying the user by `oid`) *(owner confirmed)*, and lets the gateway API key act as a user **only** for allowlisted integration accounts. Verifying the details is step 0 of delivery (§16). If an operation is missing, the RAG team adds an adapter that MUST NOT change permission semantics. |
| A-1b | The RAG app (the BE of SPEC-AGSBX-001) implements `ExchangeSessionToken` (§9.4) and accepts the session RAG tokens it issues on the §9.4 read operations, enforcing the session's KB limit and the session's live state on every call. |
| A-2 | Entra admin consent is available to create the app registrations in §5.1. |
| A-3 | The RAG app provides deep-link URL templates for KBs, documents, and chunks. |
| A-4 | The RAG app reflects Entra account disablement no later than the user's next SSO sign-in. The gateway does not rely on this alone (FR-AUTH-09). |

---

## 4. Architecture decisions

| ID | Decision | Alternatives rejected | Rationale |
|---|---|---|---|
| ADR-1 | Separate MCP Gateway service *(owner decision)* | A: module in the RAG backend (WeKnora/RAGFlow style). C: RAG module behind Azure APIM | Independent scaling and fault isolation; the internet-facing MCP surface is separated from the core app. APIM cannot provide the facade. |
| ADR-2 | The gateway owns both inbound and outbound MCP | Outbound inside the RAG app | One MCP stack, secret vault, SSRF guard, rate limiter, and audit trail. The RAG app never holds external credentials. |
| ADR-3 | OAuth AS facade in front of Entra | Entra-only tokens | Forced by C-4. Without CIMD/DCR, mainstream MCP clients cannot connect. |
| ADR-4 | Direct Entra tokens also accepted (aud = gateway API) | Facade only | MSAL-based in-house agents and service principals already obtain Entra tokens. |
| ADR-5 | Primary access is delegated per user; SP is secondary; API key is a fallback that is off by default *(owner decision)* | Static endpoint tokens as primary (WeKnora) | Satisfies AR-1. |
| ADR-6 | Admin UI lives in the RAG app; the browser calls the gateway through the RAG app BFF | A gateway-hosted UI; the browser calling the gateway directly | One UI and one session; no CORS. The gateway hosts only the OAuth consent and error pages. |
| ADR-7 | Credential modes `shared` and `per_user` per connection *(owner decision)* | Only one mode | Matches the principal mix. |
| ADR-8 | Non-human principals bind to allowlisted SSO integration accounts *(owner constraint C-6)* | KB lists stored in the gateway; new service-account type in RAG | Satisfies C-5 and AR-2 without changing the RAG app. |
| ADR-9 | Inbound server is stateless per MCP 2026-07-28 *(owner decision: latest MCP)* | Redis-backed protocol sessions | The spec removed sessions. "Who is connected" is derived from request activity (FR-MON-01). |
| ADR-10 | GW → RAG calls for human users carry the user's own Entra access token for the RAG API (on-behalf-of) *(owner decision)* | (a) API key + plain `X-Act-As-User` header for everyone (AnythingLLM style): the key can impersonate any user. (b) API key + gateway-signed user JWT: the RAG app must still trust the gateway. (c) Forwarding the MCP client's token: forbidden by the MCP spec and wrong audience. | The RAG app verifies the user itself from a Microsoft-signed token; no credential exists that can read every user's data; Entra policies apply end to end. |
| ADR-11 | Non-human principals and system operations use a RAG API key that may act only as allowlisted integration accounts | A sign-in per integration account | No Entra user is present for SPs and inbound API keys. Restricting act-as limits a leaked key to a few integration accounts. |
| ADR-12 | Agent sandboxes reach the KB through the gateway (`/mcp/agent`); the gateway exchanges the sandbox's `SESSION_TOKEN` at the RAG app for a session RAG token *(owner decision D-22)* | (a) BE-hosted `/agent/mcp` (SPEC-AGSBX-001 D-15 before this revision): a second MCP stack, rate limiter, and audit trail. (b) API key + `X-Act-As-User` = session user: the key could impersonate any user. (c) Forwarding `SESSION_TOKEN` to the RAG API: token passthrough, forbidden by the MCP spec. | One MCP stack and one tool module for all RAG MCP access. The RAG app, which issued the session token, stays the only party that decides who the user is and which KBs are allowed; the gateway holds no credential that can read an arbitrary user's data. |

---

## 5. Identity and authorization [GW]

### 5.1 Entra app registrations (deployment prerequisites)

| Registration | Type | Configuration |
|---|---|---|
| `mcp-gateway-api` | Web API | App ID URI `api://mcp-gateway`. Manifest `requestedAccessTokenVersion: 2` (v2 tokens are REQUIRED; the gateway validates v2 `iss` and `azp`). Delegated scope `MCP.Access`. App role `MCP.Access` (Application). App roles `Gateway.Admin`, `Gateway.Auditor` (User). |
| `mcp-gateway-api` (credential) | — | The same registration also holds a client secret or certificate, because it performs the on-behalf-of exchange (§5.4). Delegated API permission on `rag-app-api` / `RAG.Access`, admin-consented. |
| `mcp-gateway-signin` | Confidential web client | Redirect URI `https://{GW_HOST}/oauth/entra/callback`. Scopes `openid profile email offline_access api://rag-app/RAG.Access`. Delegated API permission on `rag-app-api` / `RAG.Access`, admin-consented. Client secret or certificate in the secret vault. |
| `rag-app-api` [RAG] | Existing RAG app registration | Exposes delegated scope `RAG.Access` under App ID URI `api://rag-app` (actual names fixed in step 0). `requestedAccessTokenVersion: 2`. The two gateway apps are pre-authorized client applications. |

### 5.2 Gateway OAuth endpoints

| ID | Endpoint | Requirement |
|---|---|---|
| FR-AUTH-01 | `GET /.well-known/oauth-protected-resource/mcp/{endpointId}` | MUST return `{"resource":"https://{GW_HOST}/mcp/{endpointId}","authorization_servers":["https://{GW_HOST}"],"scopes_supported":["mcp:tools"],"bearer_methods_supported":["header"],"resource_name":"<endpoint name>"}`. `offline_access` MUST NOT appear in `scopes_supported`. Returns 404 if the endpoint does not exist or is deleted. |
| FR-AUTH-02 | `GET /.well-known/oauth-authorization-server` | MUST return RFC 8414 metadata with `issuer` (`https://{GW_HOST}`), `authorization_endpoint`, `token_endpoint`, `revocation_endpoint`, `response_types_supported:["code"]`, `grant_types_supported:["authorization_code","refresh_token"]`, `code_challenge_methods_supported:["S256"]`, `token_endpoint_auth_methods_supported:["none","client_secret_basic","client_secret_post"]`, `client_id_metadata_document_supported:true`, `authorization_response_iss_parameter_supported:true`, and `registration_endpoint` only when DCR is enabled (FR-AUTH-03). |
| FR-AUTH-03 | Client registration | Three mechanisms. **(a) CIMD (MUST support):** if `client_id` is an `https` URL, the gateway MUST fetch the metadata document (SSRF-guarded, 5 s timeout, max 64 KB, cached 24 h), validate that its `client_id` equals the document URL, and treat the client as `registration_type=cimd`. **(b) Pre-registration (MUST support):** an org admin creates the client record (used for Entra apps and fixed internal clients). **(c) DCR `POST /oauth/register` (MAY, deprecated by the MCP spec):** enabled by org setting `dcr_enabled` (default true, for clients that do not yet support CIMD). RFC 7591; `application_type` is REQUIRED; rate limit 10 registrations per IP per hour. All mechanisms create a global `mcp_clients` row. |
| FR-AUTH-04 | Redirect URI validation | Each `redirect_uri` MUST be one of: `https` URL; `http://127.0.0.1` or `http://localhost` with any port (loopback); a private-use scheme in reverse-domain form (RFC 8252 §7.1, the scheme MUST contain a `.`). The schemes `javascript`, `data`, `file`, `vbscript`, `blob`, and `about` MUST be rejected. At authorize time the URI MUST match a registered URI exactly; only the loopback port may vary. |
| FR-AUTH-05 | `GET /oauth/authorize` | Required params: `response_type=code`, `client_id`, `redirect_uri` (FR-AUTH-04), `code_challenge`, `code_challenge_method=S256`, `state`, `resource` (REQUIRED; MUST equal an existing endpoint URL in canonical form). Optional: `scope` (default `mcp:tools`). Processing order: validate params → resolve endpoint and workspace → redirect to Entra (OIDC auth code + PKCE + nonce; `prompt=select_account`; scope includes `offline_access`) with an internal state that has a 10 min TTL and is stored in Redis. Client approval is evaluated **after** Entra sign-in (FR-AUTH-07). On invalid `client_id`/`redirect_uri`, MUST render an error page and MUST NOT redirect. Other errors MUST redirect with `error`, `error_description`, `state`, and `iss`. |
| FR-AUTH-06 | `GET /oauth/entra/callback` | MUST validate the state (single use), exchange the code, and validate the id_token: signature via JWKS, `iss` = `https://login.microsoftonline.com/{tid}/v2.0`, `aud`, `exp`, `nonce`, `tid == ENTRA_TENANT_ID`. Then call RAG `ResolveUser(entra_oid)` (§9.4). If not found → call RAG `ProvisionUser` (the RAG app's existing JIT rules). If RAG refuses → error page `user_not_allowed`. Users are matched **only by `oid`**; email linking MUST NOT be used. Then, in order: user active and not blocked (§5.6); client approval (FR-AUTH-07); user has ≥1 accessible KB in the endpoint scope (RAG `ListAccessibleKBs`), otherwise error page `no_access`; consent page unless an active grant exists. The Entra refresh token is stored encrypted with the token family (FR-AUTH-09); it is what lets the gateway obtain RAG API tokens for this user (§5.4). |
| FR-AUTH-07 | Client approval (per workspace) | `mcp_clients` is global. `client_approvals(client_id, ws, status)` holds the per-workspace status. The check runs after Entra sign-in, so an unauthenticated party cannot create approval requests. The policy of the **endpoint's workspace** applies: `open` → auto-approve; `admin_approval` (default) → if no row or `pending`, create or keep a `pending` row recording `requested_by` (the signed-in user) and render the "Waiting for admin approval" page; `allowlist_only` → reject unless `approved`. Status `blocked` → error page `client_blocked`. Pre-approval rules: the org setting `client_preapproval_rules` is a list of `{client_id_regex, redirect_uri_regex}`. A matching client is auto-approved in every workspace. Rules MUST match on `client_id` (a CIMD URL is verifiable); `client_name` MUST NOT be used for trust decisions. |
| FR-AUTH-08 | Consent page | Shows: client name and logo, the client ID host (for CIMD) and redirect host, endpoint name, workspace name, exposed tool names with a one-line description, and the user's display name. Buttons: Deny (redirects `error=access_denied`) and Allow (creates the `grants` row). Localized EN/VI by `Accept-Language`. CSRF token required. The page MUST send `X-Frame-Options: DENY` and a CSP `frame-ancestors 'none'`. |
| FR-AUTH-09 | `POST /oauth/token` | `authorization_code`: verify the code (single use, 60 s TTL), PKCE, `redirect_uri`, `client_id`, and `resource` equal to the authorize request. Issue an access token (JWT, RS256/ES256 gateway key, 15 min) and a refresh token (opaque, 256-bit, stored hashed, sliding 30 days, absolute 90 days, rotated on each use). `refresh_token`: rotate. Reuse of a rotated token MUST revoke the whole family. **On every refresh the gateway MUST redeem the family's stored Entra refresh token** for scope `api://rag-app/RAG.Access` (and store the rotated refresh token and the new RAG API access token, §5.4). If Entra answers `invalid_grant` or `interaction_required` (account disabled, password reset, Conditional Access, MFA expiry) → revoke the family and return `invalid_grant`, so the client re-authorizes. Also re-check on refresh: user active (RAG `ResolveUser`), grant not revoked, client approved, endpoint enabled, user not blocked. |
| FR-AUTH-10 | Access token claims | `iss`=gateway, `sub`=RAG user ID, `aud`=endpoint URL, `client_id`, `ws`, `endpoint_id`, `entra_oid`, `scope`, `jti`, `iat`, `exp`, `sid` (token family ID). |
| FR-AUTH-11 | `POST /oauth/revoke` | RFC 7009. Accepts access or refresh tokens; revokes the family. |
| FR-AUTH-12 | Direct Entra tokens | `/mcp/*` MUST also accept Entra v2 access tokens with `aud ∈ {api://mcp-gateway, <api app client id>}`, `iss` = `https://login.microsoftonline.com/{tid}/v2.0`, and valid signature/`exp`/`nbf`. **Delegated** tokens (`scp` contains `MCP.Access`): principal = user resolved by `oid`. `azp` MUST match an `mcp_clients` row with `registration_type=preregistered` and `entra_app_id` set, `approved` for the endpoint's workspace; otherwise 403 `client_not_approved`. Entra consent replaces the gateway consent page. The gateway creates an **implicit** `grants` row on first use so it can be listed and revoked. If a revoked grant row exists for (user, client, endpoint), the gateway MUST NOT recreate it and MUST return 403 `grant_revoked` until an admin restores it (`POST …/grants/{id}:restore`). **Application** tokens (`roles` contains `MCP.Access`, no `scp`): principal = the service principal resolved by `azp` (FR-IN-05). |
| FR-AUTH-13 | API keys (inbound) | Format `mcpk_` + base64url(32 random bytes). Stored as SHA-256 hex plus the first 12 characters as a hint. Plaintext is returned only on create/rotate. MUST be accepted only via `Authorization: Bearer`. Query-string credentials MUST be rejected with 400. Allowed only when the workspace setting `api_keys_enabled=true` (default false) and the endpoint `principal_types` contains `api_key`. Expiry is mandatory (default 90 days, max 365). Lookup by hash, then constant-time compare of the endpoint binding. [ref: WeKnora mcp_endpoint token] |
| FR-AUTH-14 | Integration accounts | The org setting `integration_accounts` is an allowlist of RAG user IDs, managed only by `Gateway.Admin`. Adding an entry MUST verify via RAG `GetUser` that the user exists, is active, and is configured on the RAG API key as an allowed act-as account (`act_as_allowed=true`). A service principal or API key MUST be bound to exactly one allowlisted account that is a member of the workspace (verified via RAG `GetUser`). A workspace admin MUST NOT be able to bind any account that is not on the allowlist. Removing an account from the allowlist MUST disable every SP and key bound to it within 5 s. |

### 5.3 Inbound request pipeline (normative order)

This pipeline applies to `/mcp/{endpointId}`. The agent endpoint `/mcp/agent` has its own pipeline (FR-AGT-03).

| Step | Check | Failure response |
|---|---|---|
| 1 | Method is POST. `Origin` header: if present, MUST be in `allowed_origins`. `Host` MUST equal `GW_HOST`. | GET/DELETE → 405; 403 `origin_not_allowed` |
| 2 | Body ≤ 1 MB *(fixed)* | 413 |
| 3 | `Authorization: Bearer` present | 401 + `WWW-Authenticate: Bearer resource_metadata="https://{GW_HOST}/.well-known/oauth-protected-resource/mcp/{id}", scope="mcp:tools"` |
| 4 | Token type detection: `mcpk_` prefix → API key; JWT with `iss`=gateway → facade token; JWT with Entra `iss` → Entra token. Validate per FR-AUTH-09/12/13. For facade tokens, `aud` MUST equal this endpoint URL and `sid` MUST NOT be in the revoked set. | 401 `invalid_token` |
| 5 | Endpoint exists, `enabled`, workspace active (RAG `GetWorkspace`, cached 60 s) | 404 / 403 `endpoint_disabled` |
| 6 | The principal type is allowed by the endpoint `principal_types` | 403 `principal_type_not_allowed` |
| 7 | Block list (user, client, SP, key; workspace- or endpoint-level). For SP/key: bound integration account still allowlisted. | 403 `blocked` |
| 8 | Delegated only: active grant (user, client, endpoint) and client approved in ws | 403 `grant_revoked` / `client_not_approved` |
| 9 | Protocol validation per FR-IN-04 (version, `_meta`, `Mcp-Method`, `Mcp-Name` headers) | 400 + JSON-RPC error `-32020` / `-32022` |
| 10 | Rate limits (§5.5) | `tools/call` → tool error `RATE_LIMITED`; other methods → HTTP 429 + `Retry-After` |
| 11 | JSON-RPC dispatch; `tools/call` tool name MUST be in the endpoint allowlist | tool error `NOT_FOUND` |
| 12 | Argument JSON Schema validation | tool error `INVALID_ARGUMENT` |
| 13 | Obtain the credential for the RAG API (§5.4: user Entra token, or API key + integration account) and call the RAG API | mapped errors (§11); a user token that cannot be obtained → 401 `invalid_token` (the client re-authorizes) |
| 14 | Shape the result (citations, truncation), emit the audit event, metrics, and activity update | — |

Revocations, blocks, and disables MUST take effect within **5 s** across all instances (Redis pub/sub invalidation of local caches; local cache TTL ≤ 5 s for these checks).

### 5.4 Credentials between the gateway and the RAG app

**GW → RAG (§9.4).** The credential depends on the principal.

| Case | Credential sent to the RAG API | How the RAG app identifies the user |
|---|---|---|
| Human user via the facade | `Authorization: Bearer <Entra access token>` with `aud` = RAG API, `scp` contains `RAG.Access`. The gateway obtains it by redeeming the token family's Entra refresh token (FR-AUTH-09). | From the token: `oid`. The RAG app MUST validate signature (Entra JWKS), `iss`, `aud`, `tid`, `exp`, and `scp`, and SHOULD require `azp` to be one of the two gateway apps. |
| Human user via a direct Entra token (FR-AUTH-12, delegated) | Same kind of token, obtained with the OAuth 2.0 **on-behalf-of** grant (`grant_type=urn:ietf:params:oauth:grant-type:jwt-bearer`, `requested_token_use=on_behalf_of`, assertion = the incoming token, scope `api://rag-app/RAG.Access`) using the `mcp-gateway-api` credential. | Same as above. |
| Service principal or inbound API key | `Authorization: Bearer <RAG_API_KEY>` + `X-Act-As-User: <integration account user ID>` | From the header. The RAG app MUST accept `X-Act-As-User` **only** for user IDs configured on that key as integration accounts, and MUST reject any other user with 403. |
| Agent session (sandbox, `/mcp/agent`) | `Authorization: Bearer <session RAG token>`, obtained from RAG `ExchangeSessionToken` (§9.4) with the API key and the sandbox's `SESSION_TOKEN` in the body. Opaque to the gateway; lifetime ≤ 5 min and never beyond the session token's expiry. | From the token, which the RAG app issued: the session's user. The RAG app MUST, on every call, reject the token if the session's `SESSION_TOKEN` has been revoked, and MUST limit results to the session's `kbIds`. |
| System operations (marked *(system)* in §9.4) | `Authorization: Bearer <RAG_API_KEY>`, no user | None. The key MUST be limited to those operations and to the act-as case above. |

Rules:
- The gateway MUST NOT forward the MCP client's token to the RAG app (MCP spec: servers MUST NOT transit tokens).
- The gateway MUST NOT forward a `SESSION_TOKEN` to any RAG API operation other than `ExchangeSessionToken`.
- RAG API access tokens are cached per token family (facade), per incoming-token hash (direct Entra), or per `SESSION_TOKEN` hash (agent session) until 60 s before `exp` (30 s for session RAG tokens), encrypted in Redis or in instance memory. They MUST NOT be logged or returned to any client.
- If Entra refuses to issue the RAG API token (`invalid_grant`, `interaction_required`), the gateway MUST revoke the family (facade) or reject the request (direct), with 401 `invalid_token`, so the client re-authorizes.
- The RAG app MUST evaluate permissions for the identified user with its existing model. `kb_ids` in the request only narrows the result (§5.6).
- Every request carries `X-Request-Id`.
- The gateway MUST NOT cache permission decisions. It MAY cache `ListAccessibleKBs` per (user, ws) for ≤ 60 s, for tool descriptions only.

**RAG → GW (§9.3, §9.5).** The RAG backend sends `Authorization: Bearer <GW_SERVICE_KEY>` (issued by the gateway, stored hashed) plus header `X-Gateway-Actor`: base64url JSON `{"sub": "<RAG user ID>", "entra_oid": "…", "app_roles": ["…"], "ws_roles": {"<ws>": "admin\|member"}}`. The gateway trusts these claims because the caller is the authenticated RAG backend, which has already authenticated the user in its own session.

Controls for both API keys (all MUST):
- Both APIs are reachable only on a private network; the receiving side enforces a source IP allowlist.
- Keys are held in the secret vault and rotated at least every 90 days; two keys are valid during rotation.
- Every use of `X-Act-As-User` is logged by the gateway with `request_id`, and the RAG app SHOULD log it as well.
- The gateway MUST reject browser-originated calls to `/admin/v1` and `/internal/v1` (no CORS headers; requests carrying `Origin` are refused).

### 5.5 Rate limiting

| Limit | Key | Default | Range |
|---|---|---|---|
| Per principal | endpoint + principal | 60 `tools/call` per min | 1–6000 |
| Per endpoint | endpoint | 600 `tools/call` per min | 1–60000 |
| DCR registration | IP | 10 per hour | fixed |
| Token endpoint | client_id + IP | 60 per min | fixed |

Algorithm: sliding window (Redis sorted set or GCRA). If Redis is unavailable: per-instance in-memory fallback with limits divided by the instance count, and a metric `ratelimit_degraded`. [ref: WeKnora ratelimit]

### 5.6 Permission model

```
kb_ids_requested    = endpoint.kb_scope (if non-empty) ∩ tool_args.knowledge_base_ids (if given)
effective_kbs(call) = RAG.accessible_kbs(caller, ws) ∩ kb_ids_requested   -- evaluated by the RAG app;
                      -- caller = the user in the Entra token, or the integration account
allowed_tools(call) = endpoint.tools
delegated precondition = client approved in ws ∧ grant active ∧ ¬blocked
```

The gateway sends `kb_ids_requested` as the `kb_ids` parameter of each RAG API call (omitted when both sets are empty, meaning "all KBs the user can access"). The RAG app applies its existing permissions for the caller it identified per §5.4.

Admin API RBAC (evaluated by the gateway from `X-Gateway-Actor`):

| Role | Source | Permissions |
|---|---|---|
| `Gateway.Admin` | Entra app role | All workspaces; org settings; integration-account allowlist; client pre-registration and pre-approval rules |
| `Gateway.Auditor` | Entra app role | Read-only on monitor/audit, all workspaces |
| Workspace admin | RAG workspace role (existing) | Endpoints, client approvals, SP/key bindings (allowlisted accounts only), blocks, connections, tool policies, agent bindings, monitor, and audit of own ws |
| Workspace member | RAG workspace role (existing) | Read endpoints and connect instructions; own grants; own connection credentials; agent usage |

---

## 6. Feature 1 — RAG MCP Server

### 6.1 Functional requirements

| ID | Requirement |
|---|---|
| FR-IN-01 | [GW] CRUD for endpoints per workspace (§9.3). Delete is soft. Delete MUST revoke all grants and token families of the endpoint. |
| FR-IN-02 | [GW] Endpoint fields and validation: `name` 1–100 chars, unique per ws (case-insensitive); `description` ≤ 1000; `kb_scope` array of KB IDs, each verified to exist in ws via RAG `GetKB` (empty = all); `tools` non-empty subset of the inbound catalog; `principal_types` non-empty subset of `user`,`service_principal`,`api_key` (`api_key` only if ws `api_keys_enabled`); `rate_limit_principal_pm`, `rate_limit_endpoint_pm` per §5.5; `max_result_tokens` 1000–32000 (default 8000); `ask_agent_id` required if `ask` ∈ tools and verified via RAG `GetAgent`; `enabled` bool (default true). |
| FR-IN-03 | [GW] `GET …/endpoints/{id}/connect-snippets` returns the URL and ready-to-copy snippets: VS Code `mcp.json` (`{"servers":{"<slug>":{"type":"http","url":"<url>"}}}`), Claude Code (`claude mcp add --transport http <slug> <url>`), Claude Desktop (custom connector URL), and generic JSON (`{"mcpServers":{"<slug>":{"type":"streamable-http","url":"<url>"}}}`). [ref: WeKnora mcpServerIntegration.ts] |
| FR-IN-04 | [GW] MCP transport, per MCP 2026-07-28 Streamable HTTP. Only `POST /mcp/{endpointId}`; GET and DELETE return 405. The server is **stateless**: it MUST NOT mint, echo, or depend on `Mcp-Session-Id`, and MUST ignore `Last-Event-ID`. Supported methods: `server/discover`, `tools/list`, `tools/call`; any other method → JSON-RPC `-32601`. Per-request validation: header `MCP-Protocol-Version` MUST be present and equal `_meta["io.modelcontextprotocol/protocolVersion"]`; header `Mcp-Method` MUST equal the body method; header `Mcp-Name` MUST equal `params.name` on `tools/call` (decode `=?base64?…?=` values before comparing). Mismatch or missing → HTTP 400 with `HeaderMismatch` (`-32020`). Unsupported version → `UnsupportedProtocolVersion` (`-32022`) listing supported versions. Every result carries `resultType:"complete"` and `_meta["io.modelcontextprotocol/serverInfo"] = {name:"<org>-rag", version}`. `server/discover` returns supported versions `["2026-07-28"]`, capabilities `{tools:{}}`, server identity, `ttlMs: 3600000`, `cacheScope:"private"`. Client identity for monitoring is read from `_meta["io.modelcontextprotocol/clientInfo"]`. Responses are `application/json`, except `ask`, which MAY answer with `text/event-stream` (FR-IN-11). SSE responses MUST send `X-Accel-Buffering: no`. **Legacy clients:** when org setting `legacy_protocol_compat=true` (default), the server MUST also serve revisions 2025-11-25 and 2025-06-18 by answering `initialize` statelessly (no session ID) through the MCP SDK's compatibility mode; revisions older than 2025-06-18 MUST be rejected (they do not send `resource`, FR-AUTH-05). |
| FR-IN-05 | [GW] Service principals: register `{entra_app_id, display_name, integration_account_user_id, endpoint_ids[], expires_at?}`. The account MUST satisfy FR-AUTH-14. Requests from an unregistered, disabled, or expired SP, or from an SP not bound to the endpoint → 403. |
| FR-IN-06 | [GW] API keys: create `{name, endpoint_id, integration_account_user_id, expires_at}` (account per FR-AUTH-14) → plaintext once. Rotate and revoke are effective within 5 s. `last_used_at` is updated at most once per minute per key. |
| FR-IN-07 | [GW] `tools/list` returns only allowlisted tools, in a deterministic order (catalog order), with `ttlMs: 60000` and `cacheScope:"private"`. Descriptions of `search` and `list_documents` MUST append "Accessible knowledge bases: <name> (<id>), …" for the caller (max 50, then "…and N more"). Results are computed per principal and MUST NOT be shared across principals. [ref: RAGFlow tools/list enrichment] |
| FR-IN-08 | [GW] Every `tools/call` follows §5.3 and emits exactly one audit event (FR-MON-04). |
| FR-IN-09 | [GW] Result shaping: return `structuredContent` (object per §6.2) plus one `text` content item containing the same JSON (compatibility). Truncate to `max_result_tokens` (estimated as chars/4) by dropping the lowest-score items first; set `truncated:true`. |
| FR-IN-10 | [GW] Endpoint disable or delete MUST take effect within 5 s. KB-scope and tool changes take effect on the next request (no state to invalidate); clients pick up the new tool list when `ttlMs` expires. |
| FR-IN-11 | [GW] `ask` tool: calls RAG `RunAgent` as the caller (§5.4) with `ask_agent_id`. Timeout 120 s. If the request has `_meta.progressToken`, the gateway MUST answer with an SSE response stream and send `notifications/progress` on that stream at least every 10 s, then the final result. **Cancellation:** when the client closes the response stream, the gateway MUST treat it as cancellation, call RAG `CancelRun`, and send nothing further for that request. |

### 6.2 Inbound tool catalog (normative schemas)

All tools: `annotations: {readOnlyHint: true, openWorldHint: false}`. All input schemas use `additionalProperties: false`. Group in brackets. Default allowlist = all tools except `ask`. A parameter the RAG API cannot honor (to be established in step 0, §16) MUST be removed from the schema, not silently ignored. [ref: WeKnora mcp_endpoint_tools, RAGFlow tools.json]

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
The gateway resolves KB names to IDs through RAG `ListAccessibleKBs`. Unknown KB names/IDs, or ones not accessible to the caller, MUST be silently excluded (no existence leak). If the effective KB set is empty → `results: []`.

**T2 `list_knowledge_bases` [retrieve]**: input `{keyword?: string ≤200, page?: int ≥1 =1, page_size?: int 1–100 =50}`. Output: `{items:[{id,name,description,document_count,updated_at}], page, page_size, total}`.

**T3 `list_documents` [retrieve]**: input `{knowledge_base_id: string (required), keyword?: string ≤200, page?: =1, page_size?: 1–100 =50}`. Output: `{items:[{id,title,mime_type,size_bytes,updated_at,url}], page, page_size, total}`.

**T4 `read_document` [retrieve]**: input `{document_id: string (required), offset?: int ≥0 =0, limit?: int 1–100 =20, query?: string ≤2000}`. Output: `{document:{id,title,url,knowledge_base_id,knowledge_base_name}, chunks:[{index,content,highlight?:bool}], next_offset: int|null}`.

**T5 `ask` [chat]** (disabled by default): input `{question: string 1–4000 (required), knowledge_base_ids?: string[], conversation_id?: string}`. Output: `{answer: string, citations:[{document_id,document_title,knowledge_base_id,url,chunk_id}], conversation_id: string}`. `conversation_id` is an explicit state handle returned to the client (the protocol itself is stateless).

Reserved names (MUST NOT be registered in v1): `add_document`, `update_document`, `delete_document`.

### 6.3 Feature 3 — Agent sandbox MCP endpoint

Consumer: the opencode coding agent inside SPEC-AGSBX-001 sandboxes. A sandbox has no internet, no DNS, and no Entra token; its only credential is `SESSION_TOKEN`. The sandbox configures this endpoint as MCP server `rag` with URL `MCP_RAG_URL` (SPEC-AGSBX-001 §8). It is one fixed endpoint per gateway deployment, not an `endpoints` row, and is not managed in the admin UI.

| ID | Requirement |
|---|---|
| FR-AGT-01 | [GW] **Listener.** `POST /mcp/agent` is served on a separate private listener (`AGENT_MCP_PORT`, TLS, certificate valid for `AGENT_MCP_HOST`) that is not routed through the public ingress. The public listener MUST return 404 for `/mcp/agent`. The agent listener MUST serve only `/mcp/agent`, `/healthz`, and `/readyz`. Source IP MUST be in the org setting `agent_source_cidrs` (the sandbox networks, e.g. `rag-agent-net` on each on-prem host and the AKS sandbox pod CIDR); otherwise the connection is dropped. `MCP_RAG_URL` = `https://{AGENT_MCP_HOST}:{AGENT_MCP_PORT}/mcp/agent`; the sandbox resolves the name through `/etc/hosts` (SPEC-AGSBX-001 §6.2). |
| FR-AGT-02 | [GW] **Authentication.** `Authorization: Bearer <SESSION_TOKEN>` only; no OAuth discovery, no API keys, no Entra tokens on this path. The gateway calls RAG `ExchangeSessionToken` (§9.4) and caches the result per sha256(`SESSION_TOKEN`) until 30 s before the returned `expires_at`. Exchange `401` → HTTP 401 `invalid_token` without `WWW-Authenticate resource_metadata`. A RAG read operation that rejects a cached session RAG token with 401 MUST drop the cache entry and retry the exchange once; a second 401 → HTTP 401. The gateway MUST NOT log or audit the `SESSION_TOKEN` or the session RAG token. Exchange calls are rate limited to 30 per minute per `SESSION_TOKEN` hash (fixed). |
| FR-AGT-03 | [GW] **Pipeline (normative order).** (1) source IP (FR-AGT-01); (2) POST only, `Host` = `AGENT_MCP_HOST`, a request carrying `Origin` → 403; (3) body ≤ 1 MB; (4) bearer present → exchange (FR-AGT-02); (5) protocol validation (FR-AGT-04); (6) rate limit (FR-AGT-06); (7) dispatch; tool name MUST be in the agent catalog (FR-AGT-05) → else tool error `NOT_FOUND`; (8) argument schema validation → `INVALID_ARGUMENT`; (9) call the RAG API with the session RAG token (§5.4); (10) shape the result (FR-IN-09 with `agent_max_result_tokens`), audit (FR-AGT-07), metrics. |
| FR-AGT-04 | [GW] **Protocol.** Same as FR-IN-04 (stateless Streamable HTTP, `server/discover`, `tools/list`, `tools/call`, no `Mcp-Session-Id`, `application/json` responses only), with two differences: legacy revisions 2025-11-25 and 2025-06-18 are **always** accepted on this path regardless of `legacy_protocol_compat`, because the MCP client revision is fixed by the agent versions pinned in the sandbox image; and the server identity is `{name:"<org>-rag-agent", version}`. The pinned opencode version MUST pass AC-23. Other agent CLIs are not supported on this endpoint in v1 (D-25) before an image upgrade (SPEC-AGSBX-001 AC-21). |
| FR-AGT-05 | [GW] **Tool catalog (fixed, read-only).** T1 `search`, T2 `list_knowledge_bases`, T3 `list_documents`, T4 `read_document`, with the §6.2 schemas and outputs and with these limits: `top_k` maximum 20; T4 `limit` maximum 50. `ask` (T5) and every write tool MUST NOT be exposed. The implementation MUST be the same tool module as Feature 1, parameterized by caller credential and limits; it MUST NOT be a second copy. `tools/list` descriptions of `search` and `list_documents` append the session's accessible KBs (FR-IN-07 rule, list from `ListAccessibleKBs` with the session RAG token). |
| FR-AGT-06 | [GW] **KB scope and limits.** KBs follow the RAG system: the session's KB list, the user's access, and the KBs' workspaces are whatever the RAG app returns from the exchange and enforces on each call; the gateway keeps no KB model of its own (AR-2). `kb_ids_requested` = session `kb_ids` (from the exchange) ∩ `tool_args.knowledge_base_ids` (if given) and only narrows. An empty session `kb_ids` → every tool returns an empty result (the sandbox normally does not configure `rag` then). Rate limit per session: `agent_rate_limit_session_pm` `tools/call` per minute (default 60, range 1–600); excess → tool error `RATE_LIMITED`. Result size: `agent_max_result_tokens` (default 8000, range 1000–32000). |
| FR-AGT-07 | [GW] **Audit and monitoring.** Each `tools/call` emits one `audit_events` row with `direction=agent`, `actor_type=agent_session`, `actor_id` = RAG user ID, `session_id`, `ws` (from the exchange, null if absent), tool, outcome, latency, and arguments per the ws `audit_args_mode`. No `activity` row is kept: the RAG app already tracks sessions. Metrics use `endpoint="agent"`. These events appear in the existing ws audit views (UI-03 Audit, filter `direction=agent`). |
| FR-AGT-08 | [GW] **Errors.** RAG unreachable or 5xx → tool error `UPSTREAM_ERROR`; RAG timeout (30 s) → `UPSTREAM_TIMEOUT`; RAG 403 on a KB/document → `NOT_FOUND` (no existence leak, §11). Gateway down → the agent's MCP client reports the tool as failed; the sandbox session keeps working without KB tools (SPEC-AGSBX-001 FR-LLM-05). |

---

## 7. Feature 2 — External MCP Connections

### 7.1 Functional requirements

| ID | Requirement |
|---|---|
| FR-OUT-01 | [GW] CRUD for connections. `scope ∈ {workspace, org}`. Org-scoped connections are visible to every ws and editable only by `Gateway.Admin`. Delete is soft and MUST purge user credentials and revoke tokens at the provider when supported (RFC 7009). |
| FR-OUT-02 | [GW] Fields and validation: `name` `^[a-z0-9][a-z0-9_-]{1,31}$`, unique per scope+ws, immutable; `display_name` 1–100; `description` ≤1000; `icon_url` optional https; `url` http(s) and SSRF-valid (FR-OUT-16); transport is Streamable HTTP *(fixed)*; `headers` map, max 20, key `^[A-Za-z0-9-]{1,64}$`, value ≤4096, per-entry `secret` flag; header `Authorization` and any header starting with `Mcp-` MUST be rejected; `credential_mode ∈ {none, shared, per_user}`; `auth` per §7.2; `timeouts {connect_ms 1000–30000 =10000, call_ms 1000–300000 =60000}`; `retry {count 0–5 =2, delay_ms 100–10000 =1000}` (applies only to risk=read tools); `usage_instructions` ≤4000 (text given to the agent); `enabled` (default true). [ref: deepseek-harness server-form, WeKnora MCPService] |
| FR-OUT-03 | [GW] Secrets are written only via `PUT …/credentials` and removed via `DELETE …/credentials/{field}`. GET responses MUST return secret fields as `{"set": true\|false}` only. A PATCH body containing secret fields → 400. [ref: WeKnora mcp_credentials] |
| FR-OUT-04 | [GW] Test: `POST …/connections:test` (unsaved config, inline secrets allowed, nothing persisted) and `POST …/{id}:test`. Performs protocol detection (FR-OUT-05) → `server/discover` → `tools/list` (all pages, max 16 pages / 512 tools) within `connect_ms + 20 s`. Returns 200 `{success, server_name, server_version, protocol_version, latency_ms, tools:[{name,description,input_schema,annotations}], oauth_required:bool, error?:{code,message,hint}}`. For `per_user`, the calling admin's own credential is used; if missing → `oauth_required:true`. [ref: WeKnora /test, deepseek-harness probe] |
| FR-OUT-05 | [GW] Outbound MCP client protocol. The client MUST speak MCP 2026-07-28: every request carries `_meta` `protocolVersion`, `clientCapabilities` (empty: no roots, sampling, or elicitation), and `clientInfo`; headers `MCP-Protocol-Version`, `Mcp-Method`, and `Mcp-Name` (on `tools/call`); `Accept: application/json, text/event-stream`. It MUST treat a result without `resultType` as `complete`. A result with `resultType:"input_required"` (MRTR) MUST be surfaced as `UPSTREAM_ERROR` (`input_required_unsupported`) in v1. Cancellation = closing the response stream. **Legacy servers:** the client probes modern first; on HTTP 400 with an empty or unrecognized body it MUST fall back to the `initialize` handshake (revisions 2025-11-25, 2025-06-18, 2025-03-26) and then holds the server's `Mcp-Session-Id`, if any, in instance memory for the life of the pooled connection. The detected revision is stored on the connection and re-probed on test and after 24 h. |
| FR-OUT-06 | [GW] OAuth to external servers (`auth.type=oauth`), per MCP 2026-07-28. Discovery: from the 401 `WWW-Authenticate resource_metadata` → RFC 9728 → RFC 8414 or OIDC discovery, or the pinned `auth.metadata_url`. Client registration priority: pre-registered `client_id/secret` if set → CIMD if the AS advertises `client_id_metadata_document_supported` (gateway document at `https://{GW_HOST}/oauth/client-metadata.json`) → DCR (RFC 7591, with `application_type: "web"`) → error `oauth_client_registration_unavailable`. Client credentials MUST be stored keyed by AS issuer and MUST NOT be reused with another issuer; an issuer change forces re-registration. PKCE S256 is mandatory. `resource` (canonical connection URL) MUST be sent in both the authorization and the token request. Scopes: the `scope` from the challenge is authoritative, then `auth.scopes`, then `scopes_supported`. **RFC 9207:** the expected issuer MUST be recorded before redirecting; on callback, if the AS advertises `authorization_response_iss_parameter_supported` and `iss` is absent, or `iss` differs by exact string comparison, the attempt MUST fail and the returned `error*` params MUST NOT be shown. On 403 `insufficient_scope`, re-authorize once with the union of scopes. In-flight state lives in Redis with a 10 min TTL. Redirect URI `https://{GW_HOST}/oauth/external/callback`. [ref: WeKnora mcp_oauth] |
| FR-OUT-07 | [GW] `per_user` connect: `POST /me/connections/{id}/oauth:start` → `{authorization_url, attempt_id}`. The callback stores encrypted tokens in `user_credentials` and redirects to `{RAG_UI}/integrations/callback#mcp_oauth_result=success&attempt_id=…` or `#mcp_oauth_error=<code>`. Poll `GET /me/connections/{id}/oauth/attempts/{attempt_id}` → `{phase: starting\|waiting_browser\|exchanging\|authorized\|failed\|cancelled, error?}`. Cancel: `DELETE` on the attempt. Personal-token variant: `POST /me/connections/{id}/token {token}`. [ref: deepseek-harness account phases] |
| FR-OUT-08 | [GW] `shared` OAuth: the admin authorizes once via the same flow with `principal_key=shared`. Token refresh is gateway-managed. |
| FR-OUT-09 | [GW] Token refresh: refresh when `expires_at - now < 60 s`. A cross-instance lease is taken via compare-and-set on `refresh_lease_until = now + 45 s`; losers wait up to 5 s and re-read. Refresh failure with `invalid_grant` → `status=reauth_required`. Transient failure → retry 3× with backoff, then `reauth_required`. [ref: WeKnora refresh lease] |
| FR-OUT-10 | [GW] Tool catalog cache per `(connection_id, principal_key)`, where `principal_key` is `shared` or a user ID for `per_user` connections. It holds `config_fingerprint` = sha256 of URL + auth type + header keys. Refresh on: manual refresh, fingerprint change, and expiry on next use. Expiry = the server's `ttlMs` from `tools/list`, clamped to 1 min–24 h; 24 h when the server gives none. |
| FR-OUT-11 | [GW] Tool policy per `(connection_id, tool_name)`: `enabled`, `risk ∈ {read, write, destructive}`, `approval ∈ {never, on_write, always}`. Initial values on first discovery: annotations `readOnlyHint=true` → risk `read`, enabled `true`; `destructiveHint=true` → risk `destructive`, enabled `false`; otherwise → risk `write`, enabled `false`. Approval initial value `on_write`. An admin MAY raise risk; MUST NOT lower it below `destructive` when the server declares `destructiveHint=true`. `observed_risk` (from the latest annotations) can only increase; effective risk = max(configured, observed). **Definition pinning:** the policy stores `reviewed_hash` = sha256 of the tool's name, description, input schema, and annotations at the time an admin last saved the policy (or at first discovery). When a refresh yields a different hash, the tool is flagged `changed`; a changed tool with effective risk ≠ `read` MUST be treated as disabled until an admin re-reviews it; a changed `read` tool stays enabled and is flagged in the UI. [ref: WeKnora mcp_tool_approvals] |
| FR-OUT-12 | [GW] Agent binding per agent: `{connections:[{connection_id, tool_mode: all\|selected, tools?: string[]}], access_level: read_only\|confirm_writes\|auto_write}` (default `confirm_writes`). The agent's existence and the caller's rights are verified via RAG `GetAgent`. Only enabled tools are ever exposed, regardless of `tool_mode`. |
| FR-OUT-13 | [GW] Public tool name `mcp__{connection.name}__{tool}`. Characters outside `[A-Za-z0-9_-]` become `_`. If the length is > 64 or the transformation is lossy → truncate to 55 chars + `_` + the first 8 hex of sha256(`connection\0tool`). Duplicate public names within one agent → the later connection's tools are excluded and a warning is recorded. [ref: deepseek-harness publicToolName] |
| FR-OUT-14 | [GW] Exposure mode per agent run: if the total exposed tools ≤ `direct_tool_threshold` (default 20) → `direct` (full schemas). Otherwise → `deferred`: expose exactly three meta-tools: `mcp_discover(query?: string, connection?: string) → [{public_name, description (≤160 chars)}]`; `mcp_describe(public_names: string[≤10]) → [{public_name, description, input_schema}]`; `mcp_call(public_name: string, arguments: object) → tool result`. `mcp_call` is subject to the same policy decision (FR-OUT-15) as a direct call to `public_name`. [ref: deepseek-harness on-demand loading, WeKnora deferred exposure] |
| FR-OUT-15 | [GW] Policy decision for each call, in order: (1) the tool is not bound, not enabled, or changed-and-unreviewed (FR-OUT-11) → `denied` `FORBIDDEN`; (2) `access_level=read_only` ∧ risk≠read → `denied`; (3) `approval=always` → `approval_required`; (4) risk=destructive → `approval_required`; (5) risk=write ∧ `access_level≠auto_write` ∧ `approval≠never` → `approval_required`, unless a `conversation_grants` row exists for (conversation, connection, tool); (6) otherwise `allow`. Approval TTL 10 min → status `timeout`. "Approve for conversation" is allowed only for risk=write. **Non-interactive runs** (request `interactive=false`, e.g. scheduled agents): `approval_required` becomes `denied` `APPROVAL_UNAVAILABLE`, and a missing `per_user` credential becomes `denied` `AUTH_REQUIRED`. [ref: WeKnora policy.Decide] |
| FR-OUT-16 | [GW] SSRF guard on every outbound request (MCP, OAuth discovery, token, CIMD fetch, redirects): scheme http/https; resolve DNS and reject loopback, private (RFC 1918, RFC 4193), link-local, CGNAT 100.64/10, multicast, unspecified, and cloud metadata (169.254.169.254, fd00:ec2::254) unless the host or CIDR is in the org setting `ssrf_allowlist`; connect to the **resolved IP** (anti DNS-rebinding); max 3 redirects, each re-validated; `http` only for allowlisted hosts. Violation → `SSRF_BLOCKED`. [ref: WeKnora security.go, RAGFlow mcp_ssrf] |
| FR-OUT-17 | [GW] Import/export. Format `{"mcpServers":{"<name>":{"type":"streamable-http\|http","url":"…","headers":{…}}}}`. Import returns per-entry `{name, success, action:"created\|renamed\|skipped", id?, new_name?, message?}`. Entries with other transport types are skipped with a message. Name clash → rename with suffix `-2`, `-3`… Secrets are never exported; header values marked secret are exported as `"${SECRET}"`. [ref: RAGFlow import/export] |
| FR-OUT-18 | [GW] Health probe every 5 min for enabled `none`/`shared` connections (`server/discover`; for legacy servers, `initialize`). Status per §7.3. Circuit breaker: open after 5 consecutive failures; half-open after 30 s. Open → calls fail fast with `UPSTREAM_ERROR` (`circuit_open`). |
| FR-OUT-19 | [GW] External tool results returned to the RAG runtime MUST be wrapped with `trust: "untrusted"` and `source: {connection, tool}` so the runtime can mark them as untrusted content in the prompt. Results larger than 100 KB are truncated with `truncated:true`. |
| FR-OUT-20 | [GW] When the RAG app reports `user.deleted` or `user.disabled` (`POST /internal/v1/events`) → purge `user_credentials`, `grants`, token families, `conversation_grants`, and pending approvals of that user within 5 min. `workspace.deleted` → soft-delete the workspace's endpoints and connections with the same purge. |

### 7.2 Auth config schema (connection)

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
Valid combinations: `none`→{none}; `shared`→{api_key, bearer, oauth}; `per_user`→{oauth, personal_token}.

### 7.3 Status model

| Scope | Values | Transition rules |
|---|---|---|
| Connection `health_status` | `disabled`, `unconfigured`, `healthy`, `failing` | `disabled` iff `enabled=false`. `unconfigured`: shared credential missing. `healthy`: last probe/call OK. `failing`: 3 consecutive probe failures or circuit open. |
| User credential `status` (per_user) | `not_connected`, `connecting`, `connected`, `reauth_required` | Per FR-OUT-07/09. |

### 7.4 Agent-runtime integration [RAG] + contract [GW]

| ID | Requirement |
|---|---|
| FR-OUT-21 | [RAG] Before each agent turn, the runtime MUST call `GET /internal/v1/agents/{agentId}/tools?conversation_id` and add the returned tools (direct or the three meta-tools) to the model's tool list. |
| FR-OUT-22 | [RAG] For a model tool call whose name starts with `mcp__` or is a meta-tool, the runtime MUST call `POST /internal/v1/tool-calls` and handle each `status`: `ok` → feed the result to the model; `approval_required` → render the approval card, wait for the decision, then repeat the same call (same `call_id`) with `approval_token` and the arguments returned by the decision; `auth_required` → render the connect card, wait up to 5 min for `connected` (poll), then repeat the same call, else feed `AUTH_REQUIRED` to the model; `denied` → feed the error to the model. |
| FR-OUT-23 | [RAG] If the gateway is unreachable, the runtime MUST continue without external tools and show a non-blocking notice "External tools unavailable". |

---

## 8. Monitoring and audit [GW]

| ID | Requirement |
|---|---|
| FR-MON-01 | Connection activity (replaces protocol sessions, which MCP 2026-07-28 removed). One `activity` record per `(endpoint, principal, client)`: `first_seen_at`, `last_activity_at`, `request_count`, last IP, last user agent, client name/version from `clientInfo`, protocol version. Counters live in Redis and are flushed to the DB every 60 s. A record is **active** when `last_activity_at` is within 15 min. |
| FR-MON-02 | Live metrics per ws/endpoint/connection: requests per minute, p50/p95/p99 latency, error rate, rate-limited count, active connections. Computed for 1 h windows at 10 s resolution and 30 days at 1 h resolution. |
| FR-MON-03 | Analytics queries (§9.3 `GET …/metrics`) group by `tool \| principal \| client \| outcome \| error_code` over `[from,to]` with `interval ∈ {1m,1h,1d}`. Zero-result rate for `search` per endpoint. |
| FR-MON-04 | Audit event per inbound MCP request, outbound tool call, OAuth event (authorize, token, refresh, revoke, consent), and admin mutation. Schema in §10 `audit_events`. Append-only: no update/delete API; retention purge only. |
| FR-MON-05 | The audit argument capture mode is set per ws: `full` (default) or `omitted`. Results: only `result_meta` (counts, document/chunk IDs, truncated flag). Content MUST NOT be stored. Secrets/tokens MUST be redacted by key-name patterns (`authorization`, `token`, `secret`, `password`, `api_key`, `cookie`) and by known secret values. |
| FR-MON-06 | Admin actions, each effective within 5 s and audited: **Disconnect** (revoke the token families of a user + client + endpoint; the client must re-authorize); block/unblock (user, client, SP, key; ws- or endpoint-level; optional expiry); approve/reject/block client; revoke/restore grant; disable SP; revoke key. Disconnect applies to facade tokens. For direct Entra tokens, SPs, and keys the gateway cannot revoke the credential itself, so the UI offers Block / Revoke grant / Disable instead. |
| FR-MON-07 | Export: `POST …/audit:export {filters, format: csv\|jsonl}` → async job → `GET …/exports/{id}` → `{status, download_url (signed, 15 min)}`. Max 1 M rows per export. |
| FR-MON-08 | Retention: `audit_retention_days_calls` default 180, `audit_retention_days_admin` default 730. Purged by a daily job. |

---

## 9. Interfaces

### 9.1 Conventions (Admin and Internal APIs)
- JSON UTF-8. Pagination `?page=1&page_size=50` (max 100) → `{items, page, page_size, total}`.
- Error envelope: `{"error": {"code": "<CODE>", "message": "…", "details": {…}, "request_id": "…"}}`. HTTP status mapping in §11.
- Optimistic concurrency: resources carry `version` (int). PATCH/PUT MUST send `If-Match: <version>` → 412 on mismatch.
- Every response carries an `X-Request-Id` header.

### 9.2 Inbound MCP and OAuth
Per FR-AUTH-01…13 and FR-IN-04. Public paths: `/.well-known/*`, `/oauth/*`, `/mcp/{endpointId}`, `/oauth/external/callback`, `/oauth/client-metadata.json`, `/healthz`, `/readyz`. Agent listener only (private, FR-AGT-01): `/mcp/agent`, `/healthz`, `/readyz`.

### 9.3 Admin API `/admin/v1` [GW], called only by the RAG BFF [RAG]

Auth and actor context per §5.4 (RAG → GW).

| Method | Path | Body / query | Response | Role |
|---|---|---|---|---|
| GET | `/tool-catalog` | — | `{groups[], tools[{name,group,description,input_schema}], default_tools[]}` | member |
| GET | `/ws/{ws}/endpoints` | page | list of Endpoint | member |
| POST | `/ws/{ws}/endpoints` | EndpointCreate | 201 Endpoint | ws admin |
| GET | `/ws/{ws}/endpoints/{id}` | — | Endpoint | member |
| PATCH | `/ws/{ws}/endpoints/{id}` | partial EndpointCreate | Endpoint | ws admin |
| DELETE | `/ws/{ws}/endpoints/{id}` | — | 204 | ws admin |
| GET | `/ws/{ws}/endpoints/{id}/connect-snippets` | — | `{url, snippets:{vscode,claude_code,claude_desktop,generic}}` | member |
| GET | `/ws/{ws}/activity` | `endpoint_id, active, principal_id, client_id, page` | list of Activity | ws admin |
| POST | `/ws/{ws}/activity/{id}:disconnect` | — | 204 (revokes token families) | ws admin |
| GET | `/ws/{ws}/metrics` | `scope=endpoint\|connection, id?, from, to, interval, group_by` | `{series:[{key, points:[{t, calls, errors, rate_limited, p50, p95}]}]}` | ws admin |
| GET | `/ws/{ws}/audit` | `from,to,direction,actor_id,client_id,endpoint_id,connection_id,tool,outcome,error_code,page` | list of AuditEvent | ws admin, auditor |
| POST | `/ws/{ws}/audit:export` | `{filters, format}` | 202 `{export_id}` | ws admin, auditor |
| GET | `/ws/{ws}/exports/{id}` | — | `{status, download_url?}` | ws admin, auditor |
| GET | `/ws/{ws}/clients` | `status, page` | list of `{client, approval_status, requested_by, users_count, first_seen_at}` | ws admin |
| POST | `/ws/{ws}/clients/{clientId}:approve` \| `:reject` \| `:block` | `{reason?}` | ClientApproval | ws admin |
| GET/POST | `/org/clients` | pre-registered client `{client_name, redirect_uris[], entra_app_id?}` | Client | Gateway.Admin |
| GET | `/ws/{ws}/grants` | `user_id, client_id, endpoint_id, page` | list of Grant | ws admin |
| DELETE | `/ws/{ws}/grants/{id}` | — | 204 | ws admin |
| POST | `/ws/{ws}/grants/{id}:restore` | — | Grant | ws admin |
| GET | `/ws/{ws}/integration-accounts` | — | allowlisted accounts that are members of ws | ws admin |
| GET/POST/DELETE | `/org/integration-accounts[/{userId}]` | `{user_id}` | account | Gateway.Admin |
| GET/POST | `/ws/{ws}/service-principals` | `{entra_app_id, display_name, integration_account_user_id, endpoint_ids[], expires_at?}` | SP | ws admin |
| PATCH/DELETE | `/ws/{ws}/service-principals/{id}` | partial | SP / 204 | ws admin |
| GET/POST | `/ws/{ws}/api-keys` | `{name, endpoint_id, integration_account_user_id, expires_at}` | ApiKey (+`key` once on POST) | ws admin |
| POST | `/ws/{ws}/api-keys/{id}:rotate` | — | ApiKey + `key` | ws admin |
| DELETE | `/ws/{ws}/api-keys/{id}` | — | 204 | ws admin |
| GET/POST/DELETE | `/ws/{ws}/blocks[/{id}]` | `{subject_type, subject_id, endpoint_id?, reason, expires_at?}` | Block | ws admin |
| GET/POST | `/ws/{ws}/connections` | ConnectionCreate | Connection | member (GET), ws admin |
| GET/POST | `/org/connections` | ConnectionCreate | Connection | member (GET), Gateway.Admin |
| GET/PATCH/DELETE | `/{scope}/connections/{id}` | partial | Connection / 204 | ws admin / Gateway.Admin |
| PUT | `/{scope}/connections/{id}/credentials` | `{api_key?, token?, client_secret?, headers?:{key:value}}` | `{set:{field:bool}}` | same |
| DELETE | `/{scope}/connections/{id}/credentials/{field}` | — | 204 | same |
| POST | `/ws/{ws}/connections:test` | ConnectionCreate + inline secrets | TestResult | ws admin |
| POST | `/{scope}/connections/{id}:test` | — | TestResult | ws admin |
| POST | `/{scope}/connections/{id}/tools:refresh` | — | `{tools_count, changed_count}` | ws admin |
| GET | `/{scope}/connections/{id}/tools` | — | `[{name, description, input_schema, annotations, policy:{enabled,risk,observed_risk,approval,changed}}]` | member |
| PATCH | `/{scope}/connections/{id}/tools/{tool}` | `{enabled?, risk?, approval?}` (saving re-pins `reviewed_hash`) | ToolPolicy | ws admin |
| POST | `/ws/{ws}/connections:import` | `{mcpServers:{…}}` | `{results:[…]}` | ws admin |
| GET | `/ws/{ws}/connections:export` | `ids?` | `{mcpServers:{…}}` | ws admin |
| GET/PUT | `/ws/{ws}/agents/{agentId}/mcp-binding` | AgentBinding | AgentBinding | ws admin or agent owner |
| GET | `/me/grants` | — | list of Grant | any |
| DELETE | `/me/grants/{id}` | — | 204 | any |
| GET | `/me/connections` | `ws` | `[{connection, mode, status, account_label?}]` | any |
| POST | `/me/connections/{id}/oauth:start` | `{return_url}` | `{authorization_url, attempt_id}` | any |
| GET/DELETE | `/me/connections/{id}/oauth/attempts/{attemptId}` | — | `{phase, error?}` / 204 | any |
| POST | `/me/connections/{id}/token` | `{token}` | `{status}` | any |
| DELETE | `/me/connections/{id}/credential` | — | 204 | any |
| GET/PATCH | `/org/settings`, `/ws/{ws}/settings` | settings object | settings | Gateway.Admin / ws admin |

Settings keys: org: `client_preapproval_rules`, `dcr_enabled`, `legacy_protocol_compat`, `integration_accounts`, `ssrf_allowlist`, `allowed_origins`, `direct_tool_threshold`, `audit_retention_days_calls`, `audit_retention_days_admin`, `agent_source_cidrs`, `agent_rate_limit_session_pm`, `agent_max_result_tokens`. ws: `client_registration_policy`, `api_keys_enabled`, `audit_args_mode`.

### 9.4 Required RAG API operations [RAG-EXISTING or adapter], called by the gateway

Credentials per §5.4 (GW → RAG): a user Entra token for human principals, the API key + `X-Act-As-User` for integration accounts, a session RAG token for agent sessions (`ListAccessibleKBs`, `Search`, `ListDocuments`, `ReadDocument` only), the API key alone for *(system)* operations. Operation names are logical: map each to the RAG app's actual API route during step 0 (§16). The RAG app MUST enforce its existing permissions for the identified caller.

| Operation | Request | Response | Used by |
|---|---|---|---|
| `ResolveUser` *(system)* | `{entra_oid}` | `{user_id, display_name, email, active} \| 404` | FR-AUTH-06/09/12 |
| `ProvisionUser` *(system)* | `{entra_oid, email, display_name}` | `{user_id} \| 403` (existing JIT rules) | FR-AUTH-06 |
| `GetUser` *(system)* | `{user_id}` | `{user_id, display_name, email, active, workspaces[], act_as_allowed}` | FR-AUTH-14 |
| `GetWorkspace` *(system)* | `{ws}` | `{id, name, active}` | §5.3 |
| `GetKB` *(system)* | `{ws, kb_id}` | `{id, name} \| 404` | FR-IN-02 |
| `ListAccessibleKBs` | `{ws, kb_ids?, keyword?, page, page_size}` | `{items[{id,name,description,document_count,updated_at}], total}` | T2, FR-IN-07, FR-AUTH-06 |
| `Search` | T1 input with `kb_ids` (IDs only) | T1 output (without truncation) | T1 |
| `ListDocuments` | T3 input | T3 output | T3 |
| `ReadDocument` | T4 input | T4 output | T4 |
| `RunAgent` | `{agent_id, question, kb_ids?, conversation_id?}` streaming | progress events + final `{answer, citations, conversation_id, run_id}` | T5 |
| `CancelRun` | `{run_id}` | `{}` | T5 |
| `GetAgent` | `{ws, agent_id}` | `{id, name, owner_id} \| 404` | FR-IN-02, FR-OUT-12 |
| `ExchangeSessionToken` *(system)* | `{session_token}` (body only, never a header or URL) | `{rag_token, expires_at, user_id, session_id, ws?, kb_ids[]}` (`ws` as the RAG system assigns it; absent when the RAG app has none for the session) \| 401 (unknown, expired, or revoked) | FR-AGT-02 |
| Event → GW | RAG calls `POST /internal/v1/events {type: user.deleted\|user.disabled\|workspace.deleted, id}` | 204 | FR-OUT-20 |

### 9.5 Gateway internal API for the RAG runtime `/internal/v1` [GW]

Auth and actor context per §5.4 (RAG → GW); `sub` is the end user of the conversation. Any `user_id` in a path, query, or body MUST equal the actor `sub`; otherwise 400 `INVALID_ARGUMENT`.

| Method | Path | Request | Response |
|---|---|---|---|
| GET | `/agents/{agentId}/tools` | `conversation_id` | `{mode: direct\|deferred, tools:[{public_name, description, input_schema, risk}], auth_needed:[{connection_id, display_name}]}` |
| POST | `/tool-calls` | `{call_id, agent_id, conversation_id, public_name, arguments, interactive: bool (default true), approval_token?}` | one of: `{status:"ok", content:[…], structured_content?, is_error:bool, trust:"untrusted", source:{connection,tool}, truncated}` · `{status:"approval_required", approval_id, risk, tool, connection, arguments, expires_at}` · `{status:"auth_required", connection_id, display_name}` · `{status:"denied", error:{code,message}}` |
| POST | `/approvals/{approvalId}/decision` | `{decision: approve\|reject, scope: once\|conversation, modified_arguments?, reason?}` | `{approval_token?, arguments}` (token is single use, bound to `call_id` + hash of the final arguments, 5 min) |
| GET | `/approvals?conversation_id=` | — | pending approvals |
| POST | `/tool-calls/{callId}:cancel` | — | `{cancelled:bool}` |
| POST | `/events` | per §9.4 | 204 |

**Idempotency of `POST /tool-calls`:** `call_id` identifies one model tool call. Only **terminal** outcomes are stored (`ok`, and `denied` after a rejection or timeout), for 24 h; repeating a call with a stored terminal outcome returns that outcome without executing again. `approval_required` and `auth_required` are **not** terminal: the runtime repeats the same `call_id` after the user acts. A second concurrent request with the same `call_id` while one is executing → 409 `CONFLICT`.

---

## 10. Data model [GW]

Relational DB. Common columns: `id uuid pk`, `created_at timestamptz`, `updated_at timestamptz`, `version int`. `enc` = envelope-encrypted text (AES-256-GCM, a data key wrapped by a KMS key, format `enc:v1:<kid>:<b64>`; key rotation re-wraps lazily). Soft delete = `deleted_at timestamptz null`.

| Table | Columns (type) | Constraints / indexes |
|---|---|---|
| `endpoints` | ws text, name text, description text, enabled bool, kb_scope jsonb, tools jsonb, principal_types jsonb, rate_limit_principal_pm int, rate_limit_endpoint_pm int, max_result_tokens int, ask_agent_id text null, created_by text, deleted_at | unique(ws, lower(name)) where deleted_at null |
| `mcp_clients` | client_id text, registration_type text(cimd\|preregistered\|dcr), client_name text, redirect_uris jsonb, metadata_url text null, logo_uri text null, secret_hash text null, entra_app_id text null, application_type text null, first_seen_at | unique(client_id); unique(entra_app_id) where not null |
| `client_approvals` | client_id text, ws text, status text(pending\|approved\|rejected\|blocked), requested_by text null, decided_by text null, decided_at, reason text null | unique(client_id, ws) |
| `grants` | user_id text, entra_oid text, client_id text, endpoint_id uuid, ws text, scopes jsonb, implicit bool, granted_at, revoked_at null, last_used_at null | unique(user_id, client_id, endpoint_id) (one row; revoke sets `revoked_at`, restore clears it) |
| `token_families` | grant_id uuid, entra_refresh_token enc, revoked_at null, revoke_reason text null | idx(grant_id) |
| `refresh_tokens` | family_id uuid, token_hash text, expires_at, absolute_expires_at, rotated_at null | unique(token_hash); idx(family_id) |
| `auth_codes` (Redis) | code_hash, client_id, redirect_uri, code_challenge, resource, user_id, scopes, entra_refresh_token enc | TTL 60 s |
| `integration_accounts` | user_id text, display_name text, added_by text | unique(user_id) |
| `service_principals` | ws text, entra_app_id text, display_name text, integration_account_user_id text, endpoint_ids jsonb, enabled bool, expires_at null, last_used_at null | unique(ws, entra_app_id) |
| `api_keys` | ws text, endpoint_id uuid, integration_account_user_id text, name text, key_hash text, key_hint text, expires_at, last_used_at null, revoked_at null, created_by text | unique(key_hash) |
| `service_keys` | name text, key_hash text, expires_at null, revoked_at null (the `GW_SERVICE_KEY` values the RAG backend uses) | unique(key_hash) |
| `blocks` | ws text, endpoint_id uuid null, subject_type text(user\|client\|sp\|key), subject_id text, reason text, created_by text, expires_at null, deleted_at | idx(ws, subject_type, subject_id) |
| `activity` | endpoint_id uuid, ws text, principal_type text, principal_id text, user_id text null, client_id text null, client_name text null, client_version text null, protocol_version text, last_ip inet, last_user_agent text, first_seen_at, last_activity_at, request_count bigint | unique(endpoint_id, principal_type, principal_id, coalesce(client_id,'')); idx(ws, last_activity_at) |
| `connections` | scope text(workspace\|org), ws text null, name text, display_name text, description text, icon_url text null, url text, headers jsonb (secret values enc), credential_mode text, auth jsonb (non-secret), secrets jsonb (enc values), timeouts jsonb, retry jsonb, usage_instructions text, enabled bool, protocol_version text null, health_status text, last_probe_at null, last_error jsonb null, created_by text, deleted_at | unique(scope, coalesce(ws,''), name) where deleted_at null |
| `connection_oauth_clients` | connection_id uuid, issuer text, registration_type text, client_id text, client_secret enc null, as_metadata jsonb, registered_at | unique(connection_id, issuer) |
| `user_credentials` | connection_id uuid, principal_key text (`shared` \| user_id), kind text(oauth\|token\|static), issuer text null, access_token enc, refresh_token enc null, token_type text, scopes jsonb, expires_at null, account_label text null, status text, refresh_lease_id text null, refresh_lease_until null | unique(connection_id, principal_key) |
| `oauth_attempts` (Redis) | attempt_id, connection_id, principal_key, state, code_verifier, expected_issuer, phase, error | TTL 10 min |
| `tool_catalog` | connection_id uuid, principal_key text, config_fingerprint text, server_name text, server_version text, protocol_version text, instructions text, tools jsonb (incl. per-tool definition hash), synced_at, expires_at | unique(connection_id, principal_key) |
| `tool_policies` | connection_id uuid, tool_name text, enabled bool, risk text, observed_risk text, approval text, reviewed_hash text, changed bool, updated_by text | unique(connection_id, tool_name) |
| `agent_bindings` | ws text, agent_id text, connections jsonb, access_level text, updated_by text | unique(agent_id) |
| `approvals` | call_id text, agent_id text, conversation_id text, user_id text, connection_id uuid, tool_name text, arguments jsonb (per audit mode), arguments_hash text, risk text, status text(pending\|approved\|rejected\|timeout\|cancelled), scope text null, decided_by text null, decided_at null, reason text null, expires_at | unique(call_id) |
| `conversation_grants` | conversation_id text, user_id text, connection_id uuid, tool_name text, granted_at | unique(conversation_id, connection_id, tool_name) |
| `tool_call_results` | call_id text, status text(ok\|denied), response jsonb, expires_at (24 h) | unique(call_id) |
| `audit_events` | ts timestamptz, request_id text, direction text(inbound\|outbound\|oauth\|admin\|agent), ws text null, actor_type text, actor_id text, session_id text null, entra_oid text null, client_id text null, endpoint_id uuid null, connection_id uuid null, tool text null, action text, outcome text(ok\|error\|denied\|rate_limited), error_code text null, latency_ms int null, args jsonb null, result_meta jsonb null, ip inet null, user_agent text null | partitioned by month on ts; idx(ws, ts), idx(actor_id, ts) |
| `settings` | scope text(org\|ws), ws text null, key text, value jsonb, updated_by text | unique(scope, coalesce(ws,''), key) |
| `exports` | ws text, requested_by text, filters jsonb, format text, status text, file_ref text null, expires_at | — |

Metrics go to a time-series backend (OpenTelemetry metrics), not to the DB.

---

## 11. Error codes

| Code | HTTP (admin/internal) | MCP surface | Meaning |
|---|---|---|---|
| `UNAUTHENTICATED` | 401 | 401 + WWW-Authenticate | Missing or invalid credential |
| `AUTH_REQUIRED` | 200 (status=auth_required) | tool error | per_user credential missing/expired |
| `FORBIDDEN` | 403 | 403 or tool error | Permission, block, principal type, or client not approved |
| `NOT_FOUND` | 404 | tool error | Resource missing **or not visible** (never distinguish) |
| `INVALID_ARGUMENT` | 400 | tool error (+`details.path`) | Validation failure |
| `CONFLICT` | 409 | — | Name taken; concurrent `call_id` |
| `PRECONDITION_FAILED` | 412 | — | Version mismatch |
| `RATE_LIMITED` | 429 + Retry-After | tool error (+`retry_after_s`) | Limit hit |
| `UPSTREAM_TIMEOUT` | 504 | tool error | RAG app or external server timeout |
| `UPSTREAM_ERROR` | 502 | tool error | External/RAG error (secrets redacted); includes `circuit_open`, `input_required_unsupported` |
| `APPROVAL_REJECTED` / `APPROVAL_TIMEOUT` / `APPROVAL_UNAVAILABLE` | 200 (status=denied) | — | HITL outcome |
| `SSRF_BLOCKED` | 400 | — | Target address not allowed |
| `INTERNAL` | 500 | tool error | Unexpected; includes `request_id` |

MCP protocol-level errors use the MCP 2026-07-28 JSON-RPC codes: `-32020` HeaderMismatch, `-32022` UnsupportedProtocolVersion, `-32601` method not found, `-32602` invalid params.

MCP tool errors MUST be returned as `{"resultType":"complete","isError": true, "content":[{"type":"text","text":"<CODE>: <message>"}], "structuredContent":{"error":{"code","message","details"}}}`.

---

## 12. UI specification [RAG]

General: all pages follow the RAG app design system. Every list has loading (skeleton), empty, error (with Retry), and no-permission states. Every destructive action has a confirm dialog naming the object. Every URL, snippet, and key has a Copy button with a "Copied" toast. Strings are localized EN/VI. Must meet WCAG 2.1 AA and be fully keyboard operable. Timestamps are shown relative ("2 min ago") with absolute time in a tooltip.

### 12.1 Navigation

| Location | Page | Visible to |
|---|---|---|
| Workspace Settings → Integrations → MCP Server | UI-01, UI-02, UI-03 | ws admin (members: read-only list + connect instructions) |
| Workspace Settings → Integrations → External MCP | UI-04, UI-05, UI-06 | ws admin |
| Org Admin → MCP Gateway | UI-10 | Gateway.Admin |
| My Account → Connected apps | UI-07 | all |
| My Account → My connections | UI-08 | all |
| Agent editor → Tools tab | UI-09 | agent editors |
| Chat | UI-11 cards | all |

### 12.2 Screens

**UI-01 Endpoints list**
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
- Data: `GET /ws/{ws}/endpoints`; user count = distinct active grants.
- The toggle calls PATCH `enabled` immediately (optimistic; revert on error).
- Empty state: "Publish knowledge to Claude, VS Code and other AI tools" + [Create endpoint].

**UI-02 Create/Edit endpoint (side drawer, 2 steps)** [ref: WeKnora drawer]
- Step 1 "Configure":

| Field | Control | Validation / behavior |
|---|---|---|
| Name* | text | 1–100, unique (server 409 → inline "Name already used") |
| Description | textarea | ≤1000, counter |
| Knowledge bases | toggle "All knowledge bases" + searchable multi-select | if the toggle is off, ≥1 required |
| Tools | grouped checkboxes with descriptions; group select/clear | ≥1; checking `ask` reveals an *Answering agent* select (required) |
| Who can connect | checkboxes: Users (Microsoft sign-in) ✓, Service principals, API keys | API keys disabled with tooltip "Enable API keys in workspace settings" when ws setting off; ≥1 |
| Limits | number inputs: per user/min, per endpoint/min, max result tokens | ranges per FR-IN-02 |
| Enabled | switch | default on |

- [Save] is disabled until valid. On 201, go to Step 2.
- Step 2 "Connect": URL + Copy; tabs VS Code · Claude Code · Claude Desktop · Generic, each a code block + Copy; info text "People sign in with their Microsoft account the first time they connect. No key needed."

**UI-03 Endpoint monitor (tabs)**

| Tab | Content | Actions |
|---|---|---|
| Overview | KPI tiles: Calls (24 h), Active users, Error rate, p95 latency; line chart of calls/errors over time (range 1 h/24 h/7 d/30 d); bar charts of top tools and top users; zero-result rate | range picker; auto-refresh 10 s on the 1 h range |
| Connections | table: Principal (avatar+name, or SP/key name) · Client (name + version) · First seen · Last activity · Calls · IP; filter Active/All | Disconnect (confirm; facade users only) · Block |
| Clients | table: Client (logo+name) · Status chip (Pending amber / Approved green / Rejected grey / Blocked red) · Registration type · Client ID host · Requested by · Users · First seen; filter by status | Approve · Reject · Block (confirm, reason) |
| Access | Grants table: User · Client · Granted · Last used · tags Implicit / Revoked; Blocks table: Subject · Scope · Reason · Expires | Revoke grant · Restore grant; Block user (dialog: user picker, scope ws/endpoint, reason, expiry); Unblock |
| Service principals & keys | SP table: Name · Entra app ID · Integration account · Endpoints · Expires · Last used · Enabled; Keys table: Name · Hint `mcpk_ab12…` · Integration account · Expires · Last used | Add SP (dialog: Entra app ID*, display name*, integration account* (picker limited to allowlisted accounts in this ws; empty state "Ask an org admin to add an integration account"), endpoints*, expiry); Create key (dialog → result modal "Copy this key now. You won't see it again." + Copy + "I've copied it" button required to close); Rotate (confirm → same modal); Revoke |
| Audit | table: Time · Actor · Client · Action/Tool · Outcome chip · Latency · Error code; filters per §9.3; row expand → JSON detail (args, result_meta) | Export (CSV/JSONL) → toast with progress → Download link |

**UI-04 External connections list**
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
- Status chip per §7.3; hover shows `last_error` and `last_probe_at`. A "Review needed" badge appears when any tool is flagged `changed`.
- Org connections are tagged "Org", and their edit actions are hidden for non-Gateway.Admin users.
- Import: file picker (.json) or paste → preview table of entries with per-entry result after submit.

**UI-05 Add/Edit connection (side drawer, sections)**

| Section | Fields |
|---|---|
| Server | Display name*; Name* (slug, auto-filled from display name, editable until saved, then read-only with lock icon); URL*; Description; Icon URL |
| Authentication | Mode radio: None · Shared credential · Each user connects own account. Shared → Type select: API key (Header name, default `X-API-Key`; Key*) · Bearer token (Token*) · OAuth (Client ID, Client secret, Scopes chips, Metadata URL, [Discover] shows the AS issuer + registration method that will be used (pre-registered / CIMD / DCR / unavailable), [Authorize as workspace] button after save). Per user → Type: OAuth (same fields minus authorize) · Personal token (info text). Custom headers: rows (Key, Value, Secret ☐), add/remove |
| Agent guidance | Usage instructions textarea (≤4000) |
| Advanced (collapsed) | Connect timeout, Call timeout, Retry count, Retry delay |

- Secret fields show "•••••• Set" with [Replace] [Clear]. Untouched means unchanged.
- [Test connection] is always visible at the bottom. Result panel: success → server name/version, MCP revision (with a "legacy" tag when not 2026-07-28), latency, tool count with expandable list; failure → error code, message, and hint (e.g. `SSRF_BLOCKED` → "10.0.0.5 is a private address. Ask an org admin to allowlist it."; `oauth_required` → [Authorize to test]).
- Field validation messages appear after the first Save attempt; then live. [ref: deepseek-harness problem codes]
- Save → on success, open UI-06 with a "Review tool policies" banner when any tool is disabled by default.

**UI-06 Tools & policies**
- Table: Tool name · Description (expand → input schema property list, required marked `*`) · Server hints (chips: read-only / destructive) · Risk (select read/write/destructive; options below the floor are disabled) · Approval (select Never / On write / Always) · Enabled (switch).
- A tool flagged `changed` shows a "Changed since review" chip and a [Review] action that opens a before/after diff of description and schema; saving the row re-pins it.
- Bulk bar: "Enable all read-only", "Disable all".
- Banner when > `direct_tool_threshold` tools are enabled: "Agents will discover these tools on demand." [ref: AnythingLLM >10 tools warning]
- [Refresh tools] with last sync time.

**UI-07 Connected apps (user)**
```
Connected apps
Claude Desktop   → Engineering Docs   Connected 30 Nov 2026 · Last used 2 h ago  [Disconnect]
VS Code          → HR Policies        Connected 1 Dec 2026  · Last used 5 min ago [Disconnect]
```
Disconnect = `DELETE /me/grants/{id}` (confirm).

**UI-08 My connections (user)**
```
My connections
GitHub       ● Connected as @alice       [Reconnect] [Disconnect]
Notion       ○ Not connected             [Connect]
Jira Cloud   Shared by workspace — nothing to do
Confluence   ▲ Sign-in expired           [Reconnect]
```
- Connect → popup window `authorization_url`. Row shows "Waiting for sign-in… [Open again] [Cancel]". Poll the attempt every 2 s (max 10 min). Success → toast + row update. Popup blocked → fallback link.
- Personal-token mode → dialog with a token field.

**UI-09 Agent editor → Tools tab (External MCP section)**
- List of available connections (ws + org; enabled only): checkbox, icon, name, status chip, mode. Expand → radio "All enabled tools" / "Selected tools" + tool checklist (enabled tools only).
- Per-user connections show the editor's own status and the note "Each user will be asked to connect when the agent needs it. Scheduled runs cannot use per-user connections that need sign-in."
- Access level radio: Read only · Ask before changes (default) · Act automatically. Choosing "Act automatically" shows a warning text.
- Summary line: "N tools · exposed directly | discovered on demand".

**UI-10 Org admin (Gateway.Admin)**
- Integration accounts: table (User · Email · Workspaces · Bound SPs/keys count) + [Add] (user picker) + Remove (confirm text states how many SPs and keys will be disabled).
- Pre-registered clients: table + [Add] (name, redirect URIs, Entra app ID optional).
- Settings form: client pre-approval rules (rows: client ID regex, redirect URI regex), DCR enabled, legacy protocol compatibility, SSRF allowlist (hosts/CIDRs), allowed origins, direct tool threshold, audit retention days.
- Org connections: same as UI-04/05 with scope = org.

**UI-11 Chat cards**
- *Approval card*: header "Approval needed", "**{agent}** wants to run **{connection} › {tool}**", risk chip (Write amber / Destructive red); arguments as a form generated from the input schema (fallback: JSON editor); countdown (10 min). Buttons: [Reject] (optional reason) · [Approve once] · [Approve for this conversation] (hidden for destructive). After the decision, the card collapses to "✓ Approved by you · 14:02" / "✗ Rejected".
- *Connect card*: "This step needs **{connection}**. [Connect {connection}]". After success the card shows "Connected ✓" and the run resumes automatically. On a 5 min timeout: "Continued without {connection}."
- *Tool trace row*: icon · `connection › tool` · status (running spinner / ✓ / ✗) · latency. Expand → arguments and a truncated result (first 2000 chars) + "untrusted external content" label.

### 12.3 Gateway-hosted pages [GW]
Consent, Waiting for admin approval, and Error (`client_blocked`, `user_not_allowed`, `no_access`, `endpoint_disabled`, `invalid_request`). Minimal static HTML with the org logo, EN/VI, no external scripts, CSP `default-src 'self'`.

---

## 13. Key sequences

**S1 Delegated connect (facade)**
1. Client → `POST /mcp/{id}` without a token → 401 + `resource_metadata`.
2. Client → GET protected-resource metadata → GET AS metadata. Client identifies itself by CIMD URL (or pre-registration, or DCR).
3. Browser → `/oauth/authorize?…&resource=<endpoint URL>` → 302 to Entra.
4. Entra sign-in (MFA/Conditional Access by Entra) → `/oauth/entra/callback` → ResolveUser/ProvisionUser → active/block → client approval (FR-AUTH-07) → KB check → consent.
5. Allow → 302 `redirect_uri?code&state&iss` → `POST /oauth/token` (with `resource`) → access (15 min) + refresh.
6. Client → `server/discover` (optional) → `tools/list` → `tools/call`, each a self-contained POST with bearer token, `_meta`, and `Mcp-*` headers → pipeline §5.3 → RAG API with the user's Entra token (§5.4) → result; audit; activity update.
7. Refresh every ≤15 min: the gateway redeems the Entra refresh token (which also yields a fresh RAG API token) and re-checks per FR-AUTH-09.

**S2 Service principal**
SP gets an Entra token for `api://mcp-gateway/.default` → `POST /mcp/{id}` → FR-AUTH-12 application path → SP lookup by `azp` → RAG API key + `X-Act-As-User` = bound integration account → pipeline.

**S2b Direct Entra user token**
In-house agent gets a delegated Entra token for `api://mcp-gateway/MCP.Access` → `POST /mcp/{id}` → FR-AUTH-12 delegated path → on-behalf-of exchange for a RAG API token → RAG API as the user.

**S3 Agent with a per-user tool requiring approval**
1. Runtime → `GET /internal/v1/agents/{a}/tools` → the tool list includes `mcp__jira__create_issue`; `auth_needed:[jira]`.
2. Model calls the tool → `POST /tool-calls` (call_id C) → `auth_required` → connect card → user connects (FR-OUT-07) → runtime repeats C.
3. → `approval_required` (write, confirm_writes) → approval card → user approves once → `/approvals/{id}/decision` → `approval_token` + final arguments.
4. → `POST /tool-calls` (C, token, final arguments) → gateway calls Jira MCP with the user's token → `ok` (untrusted, stored as terminal) → model; audit events for each step.

**S4 Refresh lease race**: per FR-OUT-09.

**S5 Disconnect**: admin disconnects a user → families revoked in DB + Redis publish `revoke:{family}` → all instances add `sid` to the revoked set (TTL = access-token lifetime) → the next request with that access token → 401; refresh → `invalid_grant`.

**S6 Entra account disabled**: at the next refresh (≤15 min) the Entra refresh token redemption fails → family revoked → client must re-authorize → Entra refuses sign-in.

**S7 Agent sandbox reads the KB**
1. RAG BE creates the sandbox with `SESSION_TOKEN` and `MCP_RAG_URL` (SPEC-AGSBX-001 FR-SBX-16); the agent config registers MCP server `rag`.
2. Agent → `POST https://{AGENT_MCP_HOST}:{AGENT_MCP_PORT}/mcp/agent` `tools/list` with `Bearer SESSION_TOKEN` → source-IP check → `ExchangeSessionToken` (API key) → `{rag_token, user_id, kb_ids, ws}` cached.
3. Agent → `tools/call search` → `kb_ids` narrowed to the session KBs → RAG `Search` with `Bearer rag_token` → RAG checks the session is live and applies the user's permissions → result shaped and truncated → audit `direction=agent`.
4. User stops the sandbox → RAG BE revokes `SESSION_TOKEN` → the next RAG call with the cached `rag_token` gets 401 → the gateway re-exchanges → 401 → the agent gets HTTP 401.

---

## 14. Non-functional requirements

| ID | Category | Requirement |
|---|---|---|
| NFR-01 | Latency | Gateway-added latency p95 ≤ 50 ms (excludes RAG/external time). `tools/list` p95 ≤ 300 ms. `search` end-to-end p95 ≤ 2 s with 10 KBs (depends on RAG). Admin API p95 ≤ 300 ms. |
| NFR-02 | Capacity | 2,000 users; 500 concurrently active connections; 50 req/s sustained, 200 req/s burst inbound; 100 external connections; 500 concurrent outbound calls. Validated by load test. |
| NFR-03 | Scalability | Stateless instances; all durable state in DB/Redis; any instance can serve any request; horizontal scale-out without config change. |
| NFR-04 | Availability | 99.9 % monthly for `/mcp/*` (including `/mcp/agent`) and `/oauth/*`; ≥ 2 instances across zones; zero-downtime rolling deploy; graceful shutdown drains in-flight requests ≤ 30 s (open `ask` streams are closed; clients re-issue). |
| NFR-05 | Degradation | Redis down → rate-limit fallback (§5.5), activity counters buffered in memory, OAuth attempts fail with a clear error, revocation checks fall back to the DB. RAG down → inbound tools return `UPSTREAM_ERROR`. Gateway down → RAG app keeps working without external tools (FR-OUT-23). |
| NFR-06 | Security | TLS 1.2+ with HSTS; GW ↔ RAG credentials and controls per §5.4 (user Entra tokens; no credential able to act as an arbitrary user); signing keys and API keys in KMS/Key Vault with rotation; PKCE everywhere; tokens bound to audience; no credentials in URLs; secrets envelope-encrypted (AR-3); SSRF guard (FR-OUT-16); Origin validation (§5.3); CSRF on consent; redirect-URI scheme denylist (FR-AUTH-04); OWASP ASVS L2 for the admin API and OAuth endpoints; dependency vulnerability scanning in CI. |
| NFR-07 | Privacy | Data minimization per FR-MON-05; user purge per FR-OUT-20; audit export access audited. |
| NFR-08 | Observability | OpenTelemetry traces: accept and propagate `traceparent`/`tracestate` from MCP `_meta` and HTTP headers, GW→RAG and GW→external; structured JSON logs with `request_id`, `ws`, `principal_id` (no secrets); metrics: `mcp_requests_total{endpoint,tool,outcome}`, `mcp_request_duration_seconds`, `mcp_active_connections`, `outbound_calls_total{connection,tool,outcome}`, `outbound_call_duration_seconds`, `oauth_refresh_failures_total`, `ratelimit_hits_total`, `circuit_state{connection}`. |
| NFR-09 | Reliability | Outbound auto-retry only for risk=read tools. `tool-calls` idempotent per §9.5. Circuit breaker per FR-OUT-18. |
| NFR-10 | Operability | `/healthz` (process), `/readyz` (DB, Redis, KMS, RAG reachable). Config via env vars + `settings` table. Versioned, reversible DB migrations. |
| NFR-11 | Compatibility | Inbound verified with: an MCP 2026-07-28 conformance suite, MCP Inspector, Claude Desktop, Claude Code, VS Code, and one MSAL-based agent (direct Entra token). Copilot Studio is verified **if** its MCP connector supports one of: CIMD, DCR, or a pre-registered Entra app; its mechanism is to be confirmed in step 0. Outbound verified with: one 2026-07-28 server using OAuth + CIMD or DCR, one API-key server, and one legacy (2025-06-18 or 2025-11-25) server. |
| NFR-12 | Usability | EN/VI; WCAG 2.1 AA; all flows keyboard-operable; destructive actions confirmed. |
| NFR-13 | Testability | Contract tests for the §9.4 RAG API operations; a RAG mock for gateway CI; MCP conformance tests for the inbound server. |
| NFR-14 | Standards currency | Use an MCP SDK that implements revision 2026-07-28 (Tier 1 SDK). Protocol behavior not specified here follows the MCP spec. |

---

## 15. Acceptance tests (Given / When / Then)

| ID | Scenario |
|---|---|
| AC-01 | **Given** endpoint E scoped to KB1, KB2 and user U with RAG access to KB1 only, **when** U connects Claude Desktop via Microsoft sign-in and calls `search`, **then** results contain only KB1 chunks and `list_knowledge_bases` returns only KB1. |
| AC-02 | **Given** U is connected, **when** an admin disconnects U, **then** U's next call fails with 401 within 5 s and the client must re-authorize. |
| AC-03 | **Given** ws policy `admin_approval` and a new client C, **when** U signs in, **then** the "Waiting for admin approval" page is shown, C appears as Pending with "Requested by U", and after Approve, U can complete authorization. **And** an authorize request that never completes Entra sign-in creates no approval row. |
| AC-04 | **Given** a direct Entra delegated token whose `azp` is not an approved pre-registered client, **when** it calls `/mcp/E`, **then** 403 `client_not_approved`. **Given** an implicit grant that an admin revoked, **when** the same token calls again, **then** 403 `grant_revoked` and no new grant row is created. |
| AC-05 | **Given** SP S bound to integration account IA (RAG access KB2), **when** S calls `search` on E, **then** only KB2 results are returned. An unregistered SP gets 403. **Given** a ws admin tries to bind an account that is not allowlisted, **then** 400 `FORBIDDEN`. |
| AC-06 | **Given** `api_keys_enabled=false`, **when** an admin tries to create a key, **then** 400 `FORBIDDEN`. When enabled, a rotated key's old value gets 401 within 5 s. |
| AC-07 | **Given** any inbound or outbound call, **then** exactly one audit event exists with the correct outcome, and no field contains a token, secret, or result content. |
| AC-08 | **Given** connection URL `http://169.254.169.254/` or a host resolving to 10.0.0.0/8 (not allowlisted), **when** saved, tested, or reached via redirect, **then** `SSRF_BLOCKED`. |
| AC-09 | **Given** a per_user OAuth connection, **when** U clicks Connect in UI-08, **then** the status becomes Connected and the agent lists that connection's tools for U only. **And** a callback whose `iss` differs from the recorded issuer fails the attempt. |
| AC-10 | **Given** an agent with `confirm_writes` and a write tool, **when** the model calls it, **then** the approval card is shown; Reject → the model receives `APPROVAL_REJECTED`; Approve once → repeating the same `call_id` with the token executes the tool exactly once; a later call with a new `call_id` asks again. |
| AC-11 | **Given** a destructive tool, **then** "Approve for this conversation" is not offered, and the tool is disabled by default after discovery. |
| AC-12 | **Given** an agent bound to 35 tools (> threshold 20), **then** the tools response mode is `deferred`, exactly `mcp_discover`, `mcp_describe`, `mcp_call` are exposed, and a write tool invoked through `mcp_call` still triggers approval. |
| AC-13 | **Given** two gateway instances and an expiring per_user token, **when** both receive calls concurrently, **then** exactly one refresh request is sent to the provider. |
| AC-14 | **Given** RAG emits `user.deleted` for U, **then** within 5 min U's grants, credentials, and token families are removed and U's tokens are rejected. |
| AC-15 | **Given** the gateway is down, **when** a user chats with an agent bound to external tools, **then** the chat works without them and the notice is shown. |
| AC-16 | All UI-xx screens render in EN and VI, pass an automated axe check with no serious violations, and are keyboard operable. |
| AC-17 | Load test meets NFR-01/02 with 0 % error rate (excluding intended rate limiting). |
| AC-18 | **Given** a `redirect_uri` of `javascript:alert(1)` or `data:text/html,…`, **when** registered by any mechanism or used at authorize, **then** it is rejected. |
| AC-19 | **Given** U's Entra account is disabled, **then** within 15 min U's MCP access stops (refresh fails) and re-authorization is refused. |
| AC-20 | **Given** an MCP 2026-07-28 client, **when** it sends `tools/call` with an `Mcp-Name` header that differs from `params.name`, **then** HTTP 400 with `-32020`; a GET to `/mcp/E` returns 405; no response ever carries `Mcp-Session-Id`. |
| AC-21 | **Given** an external server changes the description of a reviewed write tool, **when** the catalog refreshes, **then** the tool is flagged changed, calls are denied `FORBIDDEN`, and it works again after an admin re-reviews it. |
| AC-22 | **Given** a facade user U, **when** U calls `search`, **then** the RAG API receives a Bearer token whose `oid` is U and whose `aud` is the RAG API, and no `X-Act-As-User` header. **Given** the RAG API key is used with `X-Act-As-User` naming a user that is not an integration account, **then** the RAG app answers 403. |
| AC-23 | **Given** a sandbox running the pinned opencode with a session whose `kbIds` = [KB1] and whose user can read KB1 and KB2, **when** the agent calls `tools/list` and `search` (with and without `knowledge_base_ids:[KB2]`) through `/mcp/agent`, **then** the tool list is exactly `search`, `list_knowledge_bases`, `list_documents`, `read_document`; results contain only KB1 chunks; `top_k: 50` is rejected `INVALID_ARGUMENT`; one audit event `direction=agent` per call contains no token. |
| AC-24 | **Given** a live session, **when** the RAG BE revokes its `SESSION_TOKEN`, **then** the next `/mcp/agent` call fails with HTTP 401 within 5 s even if the gateway still caches the session RAG token. **Given** an unknown token, **then** 401 and no RAG read operation is called. |
| AC-25 | **Given** a request to `/mcp/agent` on the public listener, **then** 404; **given** a request on the agent listener from an IP outside `agent_source_cidrs`, **then** the connection is dropped; **given** an Entra token or `mcpk_` key on `/mcp/agent`, **then** 401. |

---

## 16. Delivery

The work is split into **step 0 plus two independent plans**. Plan B depends only on the Foundation part of Plan A.

| Stage | Content |
|---|---|
| **Step 0 — RAG API gap analysis** (before any plan) | Map every §9.4 operation to a real RAG API route. Confirm: (a) the RAG API accepts Entra Bearer tokens and identifies the user by `oid`; fix the App ID URI and scope name of `rag-app-api`; confirm the gateway apps can be pre-authorized and admin-consented; confirm the RAG API key can be restricted to system operations and to act-as for listed integration accounts (A-1); (b) lookup of a user by Entra `oid` and JIT provisioning; (c) which `search` parameters the RAG API honors (`mode`, `rerank`, `filters`, `min_score`, `document_ids`) and remove the rest from T1; (d) deep links to document/chunk (A-3); (e) an agent-run API with streaming and cancel (needed only for `ask`); (f) user/workspace lifecycle events; (g) how Copilot Studio authenticates to MCP servers (NFR-11); (h) `ExchangeSessionToken` and acceptance of session RAG tokens on the four read operations (A-1b), owned by the SPEC-AGSBX-001 BE work; (i) the MCP revision spoken by the pinned opencode client (FR-AGT-04). Output: a short gap list and the adapters the RAG team must add. **If (a) is not possible, stop and revisit §5.4 with the owner** (fallback: API key + a short-lived user assertion signed by the gateway). |
| **Plan A — Foundation + Feature 1** | *Foundation:* service skeleton, DB + migrations, secret vault, GW ↔ RAG credentials (§5.4: Entra user tokens, on-behalf-of, API keys), audit pipeline, settings, BFF proxy [RAG]. *A1:* facade (FR-AUTH-01…11), stateless MCP endpoint (FR-IN-01…04, 07…10), tools T1–T4, rate limits, activity + audit + monitor (FR-MON-01…06, 08), UI-01…03, UI-07, gateway pages. *A2:* direct Entra tokens (FR-AUTH-12), integration accounts + service principals (FR-AUTH-14, FR-IN-05), audit export (FR-MON-07), UI-10. *A3:* API keys (FR-AUTH-13, FR-IN-06), `ask` (T5, FR-IN-11). *A4 (needed by SPEC-AGSBX-001):* agent listener and `/mcp/agent` (FR-AGT-01…08), session-token exchange client, AC-23…25. A4 depends only on Foundation and the T1–T4 tool module of A1, so it MAY ship before the rest of A1. |
| **Plan B — Feature 2** | *B1:* connections with `none`/`shared` API-key and bearer credentials (FR-OUT-01…05, 10…16, 18, 19), agent binding, policy + approval, runtime hook (FR-OUT-21…23), UI-04…06, UI-09, UI-11 approval card and trace. *B2:* OAuth to external servers, shared and per-user (FR-OUT-06…09), UI-08, UI-11 connect card, lifecycle purge (FR-OUT-20). *B3:* import/export (FR-OUT-17), org-wide connections. |

---

## 17. Decision log

| # | Decision | Made by |
|---|---|---|
| D-1 | Primary access is delegated per user; SP secondary; API key fallback | Owner |
| D-2 | Credential modes shared + per_user | Owner |
| D-3 | Separate gateway service (ADR-1) | Owner |
| D-4 | The RAG app already exists; the spec defines the required API operations (§9.4) plus integration items [RAG] | Owner |
| D-5 | The RAG app has only SSO accounts; non-human principals bind to SSO integration accounts; the RAG permission model is unchanged | Owner |
| D-6 | The gateway calls the RAG API with the user's own Entra token (on-behalf-of) for human users; API key only for system operations, integration accounts, and RAG → GW calls | Owner |
| D-7 | Use the latest MCP revision (2026-07-28) | Owner |
| D-8 | Review fixes and scope cuts of v1.1 (Entra-backed refresh, require `resource`, two plans, stateless, cuts in §1.3) | Owner (approved review) |
| D-9 | The gateway owns both inbound and outbound (ADR-2) | Designer — review |
| D-10 | Facade supports CIMD + pre-registration, DCR kept behind `dcr_enabled` (default on); default client policy `admin_approval`; per-workspace approvals on global clients; approval evaluated after sign-in | Designer — review |
| D-11 | Direct Entra delegated tokens require a pre-registered client approved per ws; Entra consent replaces gateway consent | Designer — review |
| D-12 | User matching by Entra `oid` only; JIT provisioning via existing RAG rules; no email linking | Designer — review |
| D-13 | Admin UI in the RAG app via BFF; gateway hosts only consent/error pages | Designer — review |
| D-14 | Tokens: access 15 min; refresh 30 d sliding / 90 d absolute, rotating | Designer — review |
| D-15 | Non-read-only external tools disabled until reviewed; changed tools need re-review; destructive tools never "approve for conversation" | Designer — review |
| D-16 | Direct vs deferred threshold of 20 tools | Designer — review |
| D-17 | Integration accounts are allowlisted only by `Gateway.Admin` | Designer — review |
| D-18 | Legacy inbound clients (2025-06-18, 2025-11-25) served statelessly behind `legacy_protocol_compat` (default on); outbound falls back to `initialize` for legacy servers; legacy HTTP+SSE transport not supported | Designer — review |
| D-19 | `X-Act-As-User` limited to allowlisted integration accounts (enforced by the RAG app); plain `X-Gateway-Actor` header trusted on RAG → GW calls, with the §5.4 controls | Designer — review |
| D-20 | Audit stores query arguments by default (configurable), never result content | Designer — review |
| D-21 | Inbound tools read-only in v1 | Designer — review |
| D-22 | Agent sandboxes read the KB through the gateway (`/mcp/agent`, ADR-12), replacing the BE-hosted `/agent/mcp` of SPEC-AGSBX-001 D-15 | Owner |
| D-23 | Sandbox agents get KB tools only; no external MCP connections in v1 | Owner |
| D-24 | Agent endpoint: private listener + source CIDR allowlist; session RAG token ≤ 5 min; RAG checks session liveness per call; limits top_k 20, read limit 50, 60 calls/min per session | Designer — review |
| D-25 | Agent endpoint verified and supported for opencode only; pi removed from scope; KB scope, access and workspace follow the RAG system | Owner |

## 18. Left to the implementer

Programming language and framework; MCP SDK (must satisfy NFR-14); DB engine (relational); Redis or an equivalent; KMS provider; JWT library; chart/UI component library (within the RAG design system); container/orchestration platform; audit ingestion buffering (queue or direct write); load-test tool; exact OpenTelemetry exporter.

## 19. Reference map (for understanding only)

| Topic | Reference |
|---|---|
| MCP 2026-07-28: changelog, Streamable HTTP, authorization | https://modelcontextprotocol.io/specification/2026-07-28/changelog · https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http · https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization |
| Endpoint model, token hashing, tool catalog, 2-step drawer, connect snippets | WeKnora `internal/types/mcp_endpoint*.go`, `internal/mcpserver/`, `frontend/src/views/integrations/McpServerIntegrationSettings.vue` |
| External service model, OAuth (discovery, DCR, PKCE, refresh lease), credentials endpoint, tool approvals, SSRF | WeKnora `internal/mcp/oauth_*.go`, `internal/handler/mcp_credentials.go`, `internal/agent/approval/`, `internal/utils/security.go` |
| OIDC login (state HMAC, nonce, PKCE) | WeKnora `internal/handler/auth.go`, `internal/utils/oidc_state.go` |
| Retrieval tool schema, per-caller tools/list enrichment, import/export, secret masking, SSRF | RAGFlow `internal/mcp/tools.json`, `internal/mcp/server.go`, `internal/service/mcp_export.go`, `internal/mcp/client/mcp_ssrf.go` |
| Server lifecycle UX, per-tool toggle, >N tools warning | AnythingLLM `server/utils/MCP/`, `frontend/src/pages/Admin/Agents/MCPServers/` |
| Agent sandbox (consumer of `/mcp/agent`): `SESSION_TOKEN`, egress allowlist, agent MCP config | `specification/source-code-understanding/2026-12-07-agentic-sandbox-design.en.md` FR-LLM-02, FR-LLM-05, FR-SBX-16, FR-SBX-20, §8 |
| Status states, OAuth account phases, form validation codes, tool naming, on-demand tool loading | deepseek-harness `packages/mcp/mcp-client/`, `packages/mcp/mcp-account/`, `packages/experimental/client-ui-connectors/src/server-form.ts`, `.agents/notes/implemented/feature/2026-10-08-mcp-on-demand-tool-loading.md` |
