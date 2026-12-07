# SRS — Agentic Sandbox: Source Code Understanding and Document Generation

| Field | Value |
|---|---|
| Document ID | SPEC-AGSBX-001 |
| Version | 1.0 (draft) |
| Date | 2026-12-07 |
| Audience | Implementation agents and engineers |
| Language | English (Vietnamese: `2026-12-07-agentic-sandbox-design.vi.md`; this English file is normative on conflict) |
| Status | Owner decisions recorded (§19.1); open points in §19.2 |

---

## 0. Conventions

- Keywords **MUST**, **MUST NOT**, **SHOULD**, **MAY** follow RFC 2119.
- Requirement IDs: `FR-SRC` code sources, `FR-SBX` sandbox lifecycle, `FR-IMG` sandbox image, `FR-LLM` LLM access, `FR-BRG` in-sandbox bridge, `FR-EVT` event stream, `FR-ART` artifacts, `FR-SCAN` PII/secret scan, `FR-RET` retention, `FR-AUD` audit and usage, `FR-API` backend API, `UI` user interface, `NFR` non-functional, `AC` acceptance test.
- "RAG app" = the existing application (Node.js backend "BE", React frontend "FE" modelled on RAGFlow, PostgreSQL, Redis, S3-compatible object store, Entra ID SSO).
- "Agent" = a coding-agent CLI running inside a sandbox: **opencode** or **pi**.
- "Session" = one Agent conversation in the chat UI (many turns). "Run" = one user turn: from the user's prompt until the agent is idle again.
- "Sandbox" = one isolated container that serves one session at a time: a gVisor container on an on-prem Docker host, or a Kata micro-VM pod on AKS.
- "Sandbox host" = one OpenSandbox endpoint the BE can place sandboxes on: one per on-prem Docker server, one for the AKS cluster.
- "Agent profile" = a saved agent configuration (agent kind, model, instructions, skills, KBs, default source) that sessions are started from (§15.2).
- Every default value is a configurable setting unless marked *(fixed)*.
- `[ref: X]` points to a reference implementation in this repo or upstream. Use it to understand behavior; do not copy code.
- Items marked **(author's call)** were decided by the spec author, not the owner. The owner may overrule them.
- Version pins in §3.2 are the versions verified on 2026-12-07. The builder MAY move to newer patch versions after re-verifying the facts this spec relies on (listed per component).

---

## 1. Purpose and scope

### 1.1 Why
The RAG app answers questions from documents. Users also need an agent that can **work**: read and explain a company code base, and produce real documents (docx, pptx, xlsx, pdf) by running scripts and templates. These tasks need a shell, files, long multi-step reasoning, sub-agents and tools such as a code graph and grep. Running them on the BE is unsafe. They need a disposable, isolated machine per user that the platform creates, limits, and cleans up by itself.

### 1.2 Goals
- G1. A general-purpose agent (opencode or pi) runs inside an isolated sandbox with full rights **inside** the sandbox and no internet.
- G2. Code from a connected git repository or an uploaded zip is available in the sandbox, pre-indexed by codegraph, together with grep/ripgrep and the RAG knowledge base (via MCP).
- G3. Anthropic's open-source document skills (docx, pdf, pptx, xlsx, …) work out of the box.
- G4. The sandbox uses the LLM providers configured in the RAG app without ever seeing a real provider credential.
- G5. The chat UI streams the agent's text, reasoning, tool calls, sub-agents and plan/todo list in real time.
- G6. Files the agent produces (artifacts) are stored by the BE, scanned for PII and secrets, previewable and downloadable.
- G7. The user can browse and view the source files the agent talks about, and click `path:line` citations.
- G8. The same BE code runs on-premise (a fixed number of Docker hosts) and on Azure Kubernetes Service (autoscaling), by configuration only.

### 1.3 Non-goals (v1)
- The agent modifying the user's source code, producing patches or diffs, or pushing to git *(owner decision)*.
- Users uploading their own skills. Only admin-enabled skills from the pinned `anthropics/skills` commit are available.
- Internet access from the sandbox, including package registries.
- Step-by-step human approval of agent commands *(owner decision: the sandbox is the boundary)*.
- More than one running sandbox per user.
- Interactive terminal (PTY) access for the user.
- Running the user's application or its tests as a service with exposed ports.

### 1.4 Anti-requirements (MUST NOT happen)
- AR-1. A real LLM provider API key, git credential, S3 credential or Entra token **MUST NOT** enter a sandbox (environment, file, image, or log).
- AR-2. A sandbox **MUST NOT** reach any network destination other than the allowlist in FR-SBX-20.
- AR-3. A sandbox **MUST NOT** run as a privileged container, share the host network/PID namespace, or mount the container runtime socket.
- AR-4. A user **MUST NOT** see, resume, or download from another user's session, sandbox or artifacts.
- AR-5. An artifact flagged as containing a secret **MUST NOT** be downloadable until an admin releases it.
- AR-6. Temporary data and artifacts **MUST NOT** be kept longer than 7 days *(owner decision)*.
- AR-7. The agent **MUST NOT** see source code or knowledge bases the user is not allowed to read in the RAG app.

### 1.5 Sizing
| Quantity | Value |
|---|---|
| Running sandboxes per user | 1 *(fixed)* |
| Max running sandboxes | per host: `max_slots` of each sandbox host (e.g. a 16 vCPU / 32 GiB server ≈ 6 slots); global: `min(agent.maxRunningSandboxes, Σ max_slots of healthy hosts)` (FR-SBX-04). On AKS the host's `max_slots` is large and node autoscaling supplies capacity. |
| Sandbox resource ceiling (`resourceLimits`, setting) | 2 vCPU, 4 GiB RAM, 20 GiB disk; hard cap per sandbox (OOM kill on RAM, write errors on disk). On AKS `resourceRequests` MAY be set lower for bin-packing. |
| Repository size accepted | ≤ 2 GiB unpacked, ≤ 200,000 files (settings) |
| Users | 500 to 5,000 registered **(author's call, not confirmed)** |

---

## 2. Approaches considered

Licence rule *(owner decision)*: every open-source component MUST be MIT or Apache-2.0. Prefer existing open source over custom code.

Platform constraint *(owner decision D-17)*: on-prem servers run **Docker only**: no Kubernetes and no KVM (so no Kata, Firecracker or other micro-VMs). AKS is used for the cloud deployment.

| | A. OpenSandbox (chosen) | B. Thin custom orchestrator in BE | Rejected |
|---|---|---|---|
| What | Apache-2.0 lifecycle server with a Docker runtime (on-prem; **one OpenSandbox server per Docker host**, the BE places sandboxes across hosts, §6.4) and a Kubernetes runtime built on `kubernetes-sigs/agent-sandbox` (AKS). TTL, pools (Kubernetes only), gVisor/Kata support. | BE drives Docker Engine API on-prem and agent-sandbox CRDs on AKS directly. | Need KVM: E2B self-host, BoxLite, microsandbox, Kata/Firecracker on-prem. Need Kubernetes on-prem: agent-sandbox alone, openkruise/agents, Volcano AgentCube. Licence: Nomad (BUSL), Daytona, Coder, Arrakis (AGPL). No sandbox API or egress control: Docker Swarm, llm-sandbox, agent-infra/sandbox, SWE-ReX. RAGFlow `agent/sandbox` (short code snippets only). |
| Gain | One API for both environments; the BE talks to N endpoints of the same API. TTL, runtimes, pools already built. | Full control, fewer moving parts. | — |
| Cost | Young project; one more service to operate. | Two backends to write and maintain; warm pools on Docker by hand. | — |

**Chosen: A** *(owner decision)*. The BE uses only a small subset of the OpenSandbox API (§6.1). That keeps a later switch to B possible without changing anything above the orchestrator client.

**Isolation and egress (owner decision D-17):** on-prem uses **gVisor** (`runsc`, systrap platform, no KVM needed). OpenSandbox's own egress policy does not work with gVisor, so egress is enforced **outside** the sandbox: host firewall rules on each Docker server, and Kubernetes NetworkPolicy on AKS (§6.5). Rejected for on-prem: Sysbox (shares the host kernel, best-effort maintenance, not a supported OpenSandbox runtime); it is the fallback if the spike (NFR-08) shows a required tool cannot run under gVisor. Plain runc is rejected because root plus untrusted code on a shared kernel is too weak.

Within A, two smaller choices **(author's call)**:
- **Bridge connects out.** A small process in the sandbox (the *bridge*) opens a WebSocket **to** the BE. The BE never connects into a sandbox. This removes all ingress differences between Docker and Kubernetes and works with a deny-all ingress posture.
- **LLM through a BE proxy.** The sandbox gets a short-lived session token and a BE URL, never a provider key (AR-1). The proxy also feeds the existing token-usage recorder.

---

## 3. Architecture

### 3.1 Components

```
 Browser (FE)
   │  REST + SSE (/api/agent/...)
   ▼
 RAG BE (Node) ──────────────────────────────────────────────────────────────┐
   ├─ Agent Session Service   sessions, runs, queue, quota, lifecycle         │
   ├─ Sandbox Scheduler + Orchestrator client                                  │
   │     ├──► OpenSandbox @ on-prem server 1 ──► Docker + gVisor  (host fw)    │
   │     ├──► OpenSandbox @ on-prem server N ──► Docker + gVisor  (host fw)    │
   │     └──► OpenSandbox @ AKS ──► Kata pods (NetworkPolicy)                  │
   ├─ Bridge Hub  (WSS /agent/bridge) ◄──────── bridge (in sandbox) ───────────┤
   ├─ LLM Proxy   (/agent/llm/v1, OpenAI-compatible) ◄── opencode / pi ────────┤
   ├─ Source Service  git pull / zip upload → S3 snapshot → index job          │
   ├─ Artifact Service  S3, scan queue, preview, download                      │
   └─ Scanner client ──► scanner service (Presidio analyzer + gitleaks)        │
   └─ ExchangeSessionToken (system API for the MCP Gateway)                    │
 MCP Gateway agent listener (/mcp/agent, read-only KB tools) ◄── agent MCP ───┘
 S3-compatible object store  ◄── presigned GET/PUT from bridge
 PostgreSQL, Redis (existing)
```

Inside one sandbox:

```
 /opt/bridge      bridge (Node)  ── supervises ──► opencode serve (127.0.0.1)  or  pi --mode rpc (stdio)
 /workspace/src   source snapshot (read-only by convention), contains .codegraph/
 /workspace/out   artifacts the agent writes (watched by the bridge)
 /workspace/tmp   scratch
 ~/.agents/skills enabled Anthropic skills (baked into image)
 MCP servers: codegraph (local stdio), rag (remote → MCP Gateway `/mcp/agent`)
```

### 3.2 Component versions and licences

| Component | Licence | Pin (verified 2026-12-07) | Facts this spec relies on |
|---|---|---|---|
| OpenSandbox server + SDK | Apache-2.0 | `release-1.3.0` | Lifecycle API §6.1, `networkPolicy`, `[secure_runtime]`, Pool CRD |
| gVisor (`runsc`) | Apache-2.0 | latest release at build time, pinned | systrap platform without KVM; packets leave via the container veth so host firewall applies (verified by spike, NFR-08) |
| kubernetes-sigs/agent-sandbox (AKS only) | Apache-2.0 | controller ≥ v0.5.0 | OpenSandbox `workload_provider = "agent-sandbox"` |
| Kata Containers (AKS only) | Apache-2.0 | managed by AKS | AKS Pod Sandboxing `kata-vm-isolation` |
| opencode | MIT | **v2.4.5** *(owner decision D-16)* | v2 HttpApi (`/api/session`, `/api/session/{id}/prompt`, `/interrupt`, `GET /api/event`), v2 native config, `subagent` tool, `todowrite` tool behind `experimental.todo` |
| pi coding agent (`@earendil-works/pi-coding-agent`) | MIT | 1.8.0 | `--mode rpc` JSONL, `models.json`, native MCP (`mcp.json`), example extensions `todo`, `plan-mode`, `subagent` |
| codegraph (`@colbymchenry/codegraph`) | MIT | 1.6.7 | `codegraph init`, `.codegraph/codegraph.db`, `codegraph serve --mcp` |
| anthropics/skills | Apache-2.0 per enabled skill (§7.2) | pinned commit SHA | `SKILL.md` format |
| Microsoft Presidio | MIT | 2.2.x | analyzer runs offline with baked NER model |
| gitleaks | MIT | v8.30.x | `gitleaks dir` / `stdin`, offline |
| ripgrep | MIT / Unlicense (dual; used under MIT) | distro package | — |

**Why opencode v2 (owner decision D-16):** v2 is the maintained line; v1 receives no more fixes. v2 covers everything this spec needs (verified 2026-12-07 against `anomalyco/opencode` v2.4.5: sessions, async prompt, interrupt, SSE, sub-agents, MCP, skills, permissions, resume after restart). Its OpenAPI calls the HttpApi "experimental" and releases land every few days, so the version MUST be pinned exactly in the image and upgraded only after the adapter contract tests pass (AC-21). v2 has no todo event or endpoint: the plan comes from the `todowrite` tool result (§8.3).

### 3.3 Ownership
| Concern | Owner |
|---|---|
| Who may run, quota, queue, lifecycle policy (idle, TTL, resume) | BE Agent Session Service |
| Which host gets a sandbox, host health, drain | BE Sandbox Scheduler (§6.4) |
| Create/delete container, isolation runtime, TTL, pools (AKS) | OpenSandbox |
| Egress enforcement | Host firewall on each on-prem server; NetworkPolicy on AKS (§6.5), owned by operations |
| Agent process supervision, event normalisation, file sync | Bridge |
| Provider credentials, model routing, usage recording | BE LLM Proxy (+ existing token-usage recorder) |
| RAG KB access control for the agent | MCP Gateway `/mcp/agent` (SPEC-MCPGW-001 §6.3) for the MCP protocol; the BE for identity (session-token exchange) and the RAG app's existing KB permission checks |

---

## 4. Code sources

### 4.1 Model
- A **source** is either a git connection or a zip upload. It belongs to a RAG **knowledge base (KB)** and inherits the KB's permissions **(author's call)**: a user who can read the KB can run the agent on its sources; a user who can edit the KB can create, edit and delete its sources (in KB settings, FR-API-11). Admins see and manage all sources.
- A **snapshot** is an immutable copy of a source at one point: `snapshot_key = commit SHA` (git) or `SHA-256 of the zip` (upload). Stored in S3 as three objects under `sources/{sourceId}/{snapshotKey}/`: `code.tar.zst` (written only by the BE pull worker, never by a sandbox), `files.json` (file index, BE-written), `index.tar.zst` (the `.codegraph/` directory only, produced by the index job).

### 4.2 Requirements
| ID | Requirement |
|---|---|
| FR-SRC-01 | Git connection fields: `url` (https or ssh), `branch` (default: remote HEAD), credential (`none`, `https_token`, `ssh_deploy_key`), `schedule` (cron, optional), `kbId`. Credentials MUST be stored encrypted with the app's existing secret mechanism and MUST NOT be returned by any read API. |
| FR-SRC-02 | Git pull runs in a BE worker (not in a sandbox): shallow clone (`--depth 1 --single-branch`) of `branch`, drop `.git/`, tar+zstd, upload. The worker MUST reject repos over the size limits (§1.5) and MUST NOT follow submodules **(author's call)**. |
| FR-SRC-03 | Zip upload: max 500 MiB compressed (setting). The worker MUST reject entries with absolute paths, `..` segments, symlinks pointing outside the root, and archives whose unpacked size or file count exceeds §1.5 (zip-bomb guard). Then tar+zstd and upload as for git. |
| FR-SRC-04 | Pull triggers: (a) `schedule`, (b) "Pull latest" by a KB editor in admin UI, (c) user ticks "Pull latest" when starting an Agent session. If a pull of the same source is already running, the request MUST join it (Redis lock per source). If the remote HEAD SHA equals the latest snapshot, no new snapshot is created. |
| FR-SRC-05 | After a new snapshot is stored, the BE MUST start an **index job**: a short-lived sandbox (same image, same egress policy) downloads the snapshot, runs `codegraph init /workspace/src`, and the bridge uploads **only** `.codegraph/` as `index.tar.zst` via a presigned PUT for that one key. The BE MUST check that the uploaded archive contains nothing but `.codegraph/**` regular files and is under 1 GiB; otherwise the snapshot becomes `ready_no_index`. The code archive is never re-uploaded, so a malicious repo cannot alter the code that users browse **(author's call)**. Index jobs take a slot on the host they run on (host capacity, FR-SBX-24) but do not count toward the global session cap and do not wait in the user queue; at most `agent.maxIndexJobs` (default 2) run at once, the rest wait in their own FIFO. Indexing runs in a sandbox because parsers process untrusted code. |
| FR-SRC-06 | Snapshot status: `pulling → indexing → ready` or `failed` (with error). Only `ready` snapshots can be used by sessions. If indexing fails, the snapshot MAY be marked `ready_no_index`; the agent then works with grep only and the UI shows "code graph unavailable". |
| FR-SRC-07 | Keep the last 3 snapshots per source (setting) plus any snapshot referenced by a session that is not yet purged (§12). Older snapshots are deleted. Source snapshots are not "temp" data and are not subject to the 7-day rule **(author's call)**. |
| FR-SRC-08 | Session start with "Pull latest" waits for pull + index in status `preparing` **without holding a slot or a queue position** (UI shows progress); it enters placement/queue only when the snapshot is `ready`, so it can never block its own index job. Without it, the session uses the latest `ready` snapshot. |
| FR-SRC-09 | A session unpacks `code.tar.zst` then `index.tar.zst` into `/workspace/src`. The builder MUST verify that a codegraph index built at `/workspace/src` works when restored to the same path in another sandbox. Paths are kept identical on purpose. If it does not, the bridge runs `codegraph sync` after restore (FR-BRG-04). |

---

## 5. Sessions, runs and quota

| ID | Requirement |
|---|---|
| FR-SBX-01 | Session fields: owner `userId`, `profileId` + `profileSnapshot` (the agent profile's settings copied at creation; later profile edits do not change existing sessions), `agentKind ∈ {opencode, pi}` (from the profile, immutable), optional `sourceId` + `snapshotKey` (fixed for the session's life), optional `kbIds[]` for RAG MCP, `modelId` (from the LLM proxy model list), title, status. |
| FR-SBX-02 | Session status: `preparing → queued → starting → running ⇄ idle → stopped → expired`, plus `failed`. `running` = a run is in progress; `idle` = sandbox up, no run. There is no paused state **(author's call)**: a paused Kata VM still holds its memory, and pause support on the Kubernetes runtime is unconfirmed; stop + restore (FR-SBX-12/13) gives the same user experience with a fixed cost model. |
| FR-SBX-03 | **One sandbox per user** *(fixed)*. Starting or resuming a session while the user has another session with a live sandbox (`starting`, `running`, `idle`) MUST first stop that sandbox (persisting its state, FR-SBX-12) after the user confirms in the UI. A user MAY have many stopped sessions. |
| FR-SBX-04 | **Caps.** Live sandboxes counted as `starting + running + idle`, plus warm-pool sandboxes (§6.3) and sandboxes still persisting state, MUST NOT exceed `max_slots` on any host nor the global cap `min(agent.maxRunningSandboxes, Σ max_slots of healthy, non-draining hosts)`. The counter and the per-user lock MUST be atomic across BE pods (Redis Lua script or PostgreSQL advisory lock + row count; builder's choice). |
| FR-SBX-05 | **Queue.** When the cap is reached the session enters `queued`, FIFO. The FE shows the position, updated on change. A queued entry is dropped after 10 min (setting) with status `failed: queue_timeout`, or when the user cancels. |
| FR-SBX-06 | **Idle stop.** A sandbox `idle` for 30 min (setting `agent.idleStopMinutes`) is stopped: state persisted (FR-SBX-12), sandbox deleted, slot freed. A new prompt resumes the session (FR-SBX-13). |
| FR-SBX-07 | *(removed — merged into FR-SBX-06)* |
| FR-SBX-08 | **Limits** *(owner decision D-10)*: no token or daily budget limits. One safety ceiling per run: wall time 4 h (setting `agent.maxRunHours`); on breach the BE aborts the run (FR-SBX-10) and it ends `limit_exceeded` with a clear message, so a stuck agent cannot hold a sandbox forever. Other resource limits are the idle stop (FR-SBX-06) and the per-sandbox CPU/RAM/disk ceiling (§1.5). Token usage is still recorded and shown (FR-LLM-07, UI-02). |
| FR-SBX-09 | **Backstop expiry:** each sandbox is created with OpenSandbox `timeout` = idle stop + 10 min, and the BE renews it (`renew-expiration`) on every bridge heartbeat while the session is `starting`, `running` or `idle`. If the BE dies or loses the session, OpenSandbox deletes the sandbox on its own. A stuck run is ended by FR-SBX-08; the user can also stop it (FR-SBX-10) or stop the sandbox (FR-API-05) from the UI, and admins can kill it (UI-A2). |
| FR-SBX-10 | **Abort.** User "Stop" during a run MUST abort the agent run within 5 s (opencode `POST /api/session/{id}/interrupt?resume=false`; pi `abort`) and keep the sandbox. |
| FR-SBX-11 | **Kill.** Admin "Kill" deletes the sandbox immediately without persisting state; the session becomes `stopped` with reason `killed_by_admin`. |
| FR-SBX-12 | **Persist at run end and on stop.** After every run ends, and before a sandbox is deleted, the bridge (1) runs the final artifact sweep (FR-ART-02), then (2) uploads `state.tar.zst` = **only** the agent session store (opencode: `$XDG_DATA_HOME/opencode/` incl. `opencode.db`, with `XDG_DATA_HOME=/workspace/.agent-data`; pi: `~/.pi/agent/sessions`), max 200 MiB (setting), to `agent-state/{sessionId}/{stopSeq}.tar.zst`. `/workspace/out` is not in the state (artifacts are already in S3) and `/workspace/tmp` is discarded. Timeout 2 min; a failed upload at run end is retried at the next run end or stop; on failure at stop the session is still stopped, keeps the last successful archive, and is marked `state_lost` only if none exists (resume starts a fresh agent conversation; chat history in the RAG DB remains). |
| FR-SBX-13 | **Resume.** Resuming a `stopped` session creates a new sandbox, restores the source snapshot, the latest state archive, and every **unexpired** artifact's latest version into `/workspace/out`, then re-opens the same agent conversation (opencode: same session id; pi: `switch_session`). Restored artifact files are recorded by the bridge with their sha256 and are **not** re-uploaded unless their content changes (FR-RET-01). A session whose latest state archive was purged (§12) is `expired`: the UI keeps the chat history read-only and offers "Start new session with same settings". |
| FR-SBX-14 | Sandbox metadata in OpenSandbox (`metadata`): `app=rag-agent`, `sessionId`, `userId`, `env`. A reconciler in the BE (every 60 s, one pod via Redis lock) MUST compare each host's OpenSandbox list with the DB and delete orphans (sandbox with no live session) and mark sessions whose sandbox vanished as `stopped` (`state_lost`). |

### 5.1 Lifecycle summary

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

## 6. Sandbox orchestration

### 6.1 OpenSandbox usage (the only calls the BE makes)
| Call | Use |
|---|---|
| `POST /sandboxes` | Create: `image`, `entrypoint` = bridge, `env` (FR-SBX-16), `resourceLimits`, `timeout`, `metadata`, `extensions.poolRef` (AKS pool only). `networkPolicy` is **not** sent (§6.5). |
| `GET /sandboxes/{id}`, `GET /sandboxes?metadata=app=rag-agent` | Status; reconciler. |
| `POST /sandboxes/{id}/renew-expiration` | Backstop expiry renewal (FR-SBX-09). |
| `DELETE /sandboxes/{id}` | Stop / kill. |

Every call goes to the OpenSandbox endpoint of the sandbox's host (`agent_session.host_id`). The BE MUST call OpenSandbox with that host's API key (`OPEN-SANDBOX-API-KEY`) over a private network; the OpenSandbox server MUST NOT be reachable from sandboxes or the internet. The BE does **not** use `execd` or the endpoint proxy; all in-sandbox interaction goes through the bridge.

| ID | Requirement |
|---|---|
| FR-SBX-15 | Isolation runtime: on-prem **gVisor** — OpenSandbox `[secure_runtime] type="gvisor"`, `docker_runtime="runsc"`, runsc installed on every server with the systrap platform; AKS **Kata** — `[secure_runtime] type="kata"`, `k8s_runtime_class="kata-vm-isolation"` (AKS Pod Sandboxing node pool). Plain runc MUST NOT be used for agent sandboxes or index jobs. |
| FR-SBX-16 | Sandbox env contains only: `BRIDGE_URL`, `SESSION_TOKEN`, `SESSION_ID`, `AGENT_KIND`, `BRIDGE_TLS_NAME`, `LLM_BASE_URL`, `MCP_RAG_URL` (`BRIDGE_URL` is IP-based so it works before any name resolution; the LLM and MCP URLs use allowlisted names that the bridge maps in `/etc/hosts` from `init`, §6.2), and non-secret flags. `SESSION_TOKEN` is the sole credential (FR-LLM-02). |
| FR-SBX-17 | Container runs as root inside the sandbox (gVisor sentry or Kata VM) *(owner decision: full rights inside the sandbox)*. AR-3 still applies: no `--privileged`, no host namespaces, no host-path mounts, no runtime socket. Root filesystem writable; `/workspace` on the sandbox's own disk (`resourceLimits.disk`). |
| FR-SBX-18 | On-prem: every Docker server runs its own OpenSandbox server (`[runtime] type="docker"`, local SQLite store) reachable only from the BE network. Sandboxes attach to a dedicated Docker bridge network `rag-agent-net` with a fixed IPv4 subnet (default `172.30.0.0/16`, setting per host) and IPv6 disabled; if OpenSandbox 1.3 cannot select the network, the spike (NFR-08) decides between configuring it as the daemon default and a small OpenSandbox patch upstreamed. The image MUST be pre-pulled on every server. |
| FR-SBX-19 | AKS: one OpenSandbox server (`[runtime] type="kubernetes"`, `workload_provider="agent-sandbox"`), dedicated Kata node pool (Azure Linux, Gen2 VM size with nested virtualisation) with cluster autoscaler, a dedicated namespace `rag-agent`, CNI with NetworkPolicy enforcement (Cilium recommended). Sandbox pods MUST NOT be scheduled on system or BE node pools. |
| FR-SBX-20 | **Egress allowlist** *(owner decision: only local IPs; author's call: only the specific internal endpoints, not whole private ranges, so a root agent cannot reach databases, Redis or admin pages on the LAN)*: a sandbox MAY open TCP connections only to the listed `IP:port` pairs — BE (bridge hub + LLM proxy), the MCP Gateway agent listener (`AGENT_MCP_HOST:AGENT_MCP_PORT`, SPEC-MCPGW-001 FR-AGT-01) and the object store — set as `agent.egressAllowlist`. Everything else is dropped, including DNS (UDP/TCP 53) and all IPv6. Enforced outside the sandbox (§6.5). |
| FR-SBX-21 | Ingress: none. Nothing in the sandbox listens on a non-loopback interface except what OpenSandbox itself requires. opencode serve MUST bind `127.0.0.1` and require `OPENCODE_PASSWORD` (random per sandbox). |

### 6.2 Startup sequence
1. BE: quota check (FR-SBX-04), create DB rows, mint `SESSION_TOKEN` (FR-LLM-02).
2. BE Scheduler picks a host (§6.4); BE → that host's OpenSandbox `POST /sandboxes` (or claim from pool on AKS, §6.3).
3. Bridge starts, connects to `BRIDGE_URL` with `SESSION_TOKEN`, sends `hello{bridgeVersion, imageVersion}`.
4. BE → bridge `init{snapshotUrl, indexUrl?, stateUrl?, agentConfig, instructions, mcp, skillsEnabled[], hosts, limits}` (presigned GET URLs, valid 15 min). `hosts` maps every allowlisted name to its IP; the bridge writes them to `/etc/hosts` first, because the sandbox has no DNS (FR-SBX-20). `BRIDGE_URL` itself is given as an IP-based URL with the expected TLS server name in `BRIDGE_TLS_NAME`.
5. Bridge downloads and unpacks snapshot to `/workspace/src` (and state if resuming), writes agent config (§7.3), starts the agent, waits for health, replies `ready`.
6. Session → `idle` (or `running` if a prompt is pending). Target: ≤ 60 s p95 from step 2 for a 500 MiB repo (on-prem cold start with pre-pulled image; AKS with warm pool); ≤ 20 s for the no-source case.

### 6.3 Warm pool
- **AKS only.** The OpenSandbox Pool CRD (or agent-sandbox `SandboxWarmPool`) keeps `agent.warmPoolSize` (default 2) sandboxes started with the bridge waiting for `init`. Pool pods carry the `app=rag-agent-sandbox` label, so the namespace NetworkPolicy (§6.5) applies to them like any other sandbox.
- Because pooled sandboxes start before a session exists and a pool template cannot carry per-sandbox env, the bridge in a pooled sandbox connects with a **shared pool secret** (from the pool template env) plus its sandbox id (hostname) **(author's call)**. The BE accepts such a connection only if OpenSandbox reports that sandbox id as an existing, unclaimed member of the configured pool; the connection can do nothing but wait for `init`, and each sandbox id is accepted once. `init` then carries the session's `SESSION_TOKEN`. The pool secret grants no LLM, MCP or upload access, so leaking it only allows a fake bridge to idle on the hub. LLM and MCP calls are impossible until `init`.
- On-prem there is no warm pool (OpenSandbox pools are Kubernetes-only); the pre-pulled image and gVisor's fast start keep cold start acceptable. AKS warm sandboxes count toward the AKS host's slots **(author's call)**.


### 6.4 Sandbox hosts and scheduler (BE)
| ID | Requirement |
|---|---|
| FR-SBX-22 | **Host registry** (`sandbox_host`, managed in UI-A6): `name`, `kind ∈ {docker_gvisor, k8s_kata}`, OpenSandbox `endpoint`, API key (encrypted), `max_slots`, `enabled`, `draining`, health fields. On-prem has one row per Docker server; AKS has one row. |
| FR-SBX-23 | **Health:** the BE calls each host's OpenSandbox `GET /health` every 15 s. Three consecutive failures → `unhealthy`; one success → `healthy`. Unhealthy, disabled and draining hosts receive no new sandboxes. A host whose OpenSandbox is unhealthy but whose sandboxes' bridges are still connected is **degraded**: its sessions keep running normally; only placement stops. |
| FR-SBX-24 | **Placement:** inside the same atomic section as FR-SBX-04, choose among healthy, enabled, non-draining hosts with a free slot the host with the most free slots (tie: least recently used). Store `host_id` on the session. Index jobs (FR-SRC-05) use the same placement and take a host slot while they run (they are outside the global session cap). If no host has a free slot, the session is queued (FR-SBX-05). Resume (FR-SBX-13) may land on any host. |
| FR-SBX-25 | **Host loss:** a session's sandbox is **lost** only when its bridge has been disconnected for 2 min (setting) **and** its host is unhealthy. Then: the session becomes `stopped` with reason `host_lost`, its `SESSION_TOKEN` is revoked (so a sandbox that is in fact still alive can no longer call the LLM proxy, MCP or upload, and its bridge is refused on reconnect), and its slot is freed. It resumes from its last persisted state (FR-SBX-12, at most one run old) or as `state_lost` if none. When the host comes back, the reconciler deletes leftover sandboxes. Users see "The server running your sandbox became unavailable. Your session was restored to the end of your last completed request." A sandbox whose bridge is connected is never declared lost, so a session never has two live sandboxes. |
| FR-SBX-26 | **Drain:** an admin can drain a host (maintenance): it takes no new sandboxes; existing ones continue until they stop; the UI shows the remaining count. |
| FR-SBX-27 | **Egress canary:** once a day and after every host health recovery, the BE starts a short canary sandbox on each host that tries a public IP, a public name, a LAN address outside the allowlist and each allowlisted endpoint, and reports the results. On an on-prem host, two consecutive canaries with an unexpected success → the host is set `draining` automatically and admins are alerted. On the AKS host (a single row serving all cloud sessions) failures only alert admins **(author's call)**. |

### 6.5 Egress enforcement (outside the sandbox)
**On-prem (each Docker server)** — an idempotent firewall script installed as a boot service, owned by operations, renders `agent.egressAllowlist` into rules for the `rag-agent-net` subnet:
```
# DOCKER-USER (forwarded traffic from sandboxes)
-A DOCKER-USER -s <SUBNET> -m conntrack --ctorigdst <BE_IP> --ctorigdstport 443 -p tcp -j RETURN
-A DOCKER-USER -s <SUBNET> -m conntrack --ctorigdst <S3_IP> --ctorigdstport 443 -p tcp -j RETURN
-A DOCKER-USER -s <SUBNET> -j DROP
# INPUT (traffic from sandboxes to the host itself)
-A INPUT -i <rag-agent-net bridge> -m conntrack --ctstate ESTABLISHED,RELATED -j ACCEPT
-A INPUT -i <rag-agent-net bridge> -j DROP
# IPv6 disabled on the network; ip6tables DROP for the bridge as a second guard
```
- Matching uses the **original** destination (`conntrack --ctorigdst/--ctorigdstport`), so an allowlisted endpoint that is a Docker container behind a published port on the same or another server still matches after DNAT. If an allowlisted endpoint runs directly on the sandbox server (not in a container), its port additionally gets an explicit INPUT ACCEPT before the DROP. Recommended topology: BE and object store do not run on sandbox servers **(author's call)**.
- A deployment is either on-prem or AKS, never both *(owner decision D-4)*, and all on-prem servers reach the BE and object store at the same IPs; so `agent.egressAllowlist`, `BRIDGE_URL` and the `/etc/hosts` map are deployment-wide settings, not per host.
- The builder MUST check whether the hosts use Docker's iptables or nftables backend and write the equivalent rules (Docker documents the DOCKER-USER migration for nftables).
- The rules live in the host's network namespace, which a root process inside a gVisor sandbox cannot modify.

**AKS** — a static NetworkPolicy in namespace `rag-agent` selecting `app=rag-agent-sandbox`: ingress none; egress only to (a) the BE pods by `namespaceSelector` + `podSelector` on port 443/the BE container port (service and load-balancer IPs are translated to pod IPs before policy evaluation, so an `ipBlock` for them would never match), and (b) the object store's **private endpoint** IP by `ipBlock` /32 + 443 (the object store MUST be reachable through a private endpoint so it is a local IP); no DNS. With Cilium, an equivalent `CiliumNetworkPolicy` MAY be used. OpenSandbox does not create NetworkPolicies, so it is deployed with the Helm chart.

---

## 7. Sandbox image

### 7.1 Contents
| ID | Requirement |
|---|---|
| FR-IMG-01 | One image `rag-agent-sandbox:{version}`, Debian/Ubuntu LTS base, built in CI, tagged and referenced by digest in the BE setting `agent.image`. |
| FR-IMG-02 | Agents: opencode v2.4.5 (exact version), pi 1.8.0 (+ its example extensions `todo`, `plan-mode`, `subagent` copied from the same pi release into the pi extensions directory). Auto-update MUST be disabled (`"update": "disable"` for opencode; no update checks for pi). |
| FR-IMG-03 | Tools: codegraph 1.6.7, ripgrep, git (for local history-free inspection only), jq, curl, zstd, unzip, Node LTS, Python 3.12. |
| FR-IMG-04 | Document-skill runtime (from the skills' `SKILL.md`): Python `pypdf pdfplumber reportlab pandas openpyxl markitdown python-pptx Pillow lxml defusedxml pytesseract pdf2image`; Node `docx pptxgenjs react react-dom react-icons sharp` (global); CLI `libreoffice pandoc poppler-utils qpdf tesseract-ocr` (+ language packs `eng`, `vie`); fonts incl. Vietnamese-capable fonts (Noto). |
| FR-IMG-05 | The bridge (`/opt/bridge`). |
| FR-IMG-06 | Skills from `anthropics/skills` at a pinned commit, copied into `~/.agents/skills/<name>/` (the directory both opencode and pi load). At session start the bridge removes skills not in `skillsEnabled[]` = skills enabled by the admin (UI-A3) ∩ skills selected in the session's agent profile (§15.2). |
| FR-IMG-07 | CI MUST: verify each included skill's `LICENSE.txt` is Apache-2.0 or MIT (fail otherwise); produce an SBOM; scan for CVEs (fail on critical with a fix available); write the third-party notices file into the image. |
| FR-IMG-08 | Expected size 2–3 GiB. Acceptable; mitigated by pre-pull (on-prem) and image streaming/caching on AKS nodes. |

### 7.2 Skills enabled by default
`docx`, `pdf`, `pptx`, `xlsx`, `doc-coauthoring`, `canvas-design`, `theme-factory`, `brand-guidelines`, `internal-comms` **(author's call)**. Admins can enable/disable any skill present in the image (UI-A3). `docx/pdf/pptx/xlsx` and `skill-creator` were verified Apache-2.0 on 2026-12-07; the rest are checked by FR-IMG-07.

### 7.3 Agent configuration written by the bridge
**opencode** (`~/.config/opencode/opencode.json`, v2 native format; `OPENCODE_CONFIG_DIR` MAY point elsewhere):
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
- Everything allowed *(owner decision D-14)*. Rule order matters (last match wins): the explicit `.env` allow overrides opencode's built-in `ask` for `.env` reads; the two denies are the FR-IMG-10 accident guard. The bridge MUST still auto-answer any `permission.asked` with allow-once and any `form.created` (the `question` tool) with a cancel plus the reply "No interactive user. Decide yourself and continue.", and log both, so a run can never block waiting for a human.
- `codegraph` is added only when the session has a snapshot with an index; `rag` only when `kbIds[]` is non-empty.
- The provider package MUST be available offline in the image. The builder MUST verify against v2.4.5: the `model`/`small_model` keys, the `package` value form, and `settings.apiKey` with `{env:…}` (not verified end to end on 2026-12-07); the config MUST load with no diagnostics.

**pi** (`~/.pi/agent/models.json` and `~/.pi/agent/mcp.json`):
```json
{ "providers": { "rag": { "baseUrl": "${LLM_BASE_URL}", "api": "openai-completions", "apiKey": "${SESSION_TOKEN}", "models": [ { "id": "<modelId>" } ] } } }
```
```json
{ "mcpServers": {
  "codegraph": { "command": "codegraph", "args": ["serve", "--mcp"] },
  "rag": { "url": "${MCP_RAG_URL}", "headers": { "Authorization": "Bearer ${SESSION_TOKEN}" } } } }
```

**Instructions file** (both agents read `AGENTS.md`; the bridge writes it to the agent's global location — opencode `~/.config/opencode/AGENTS.md`, pi `~/.pi/agent/AGENTS.md`; the builder verifies both paths for the pinned versions). Content, in this order:
1. The agent profile's `instructions` (§15.2), verbatim.
2. The **platform rules**, which win on conflict and are stated as such: workspace layout (§3.1); `/workspace/src` is read-only reference material and must not be modified; deliverables go to `/workspace/out`; cite code as `path:line` or `path:start-end` relative to `/workspace/src`; cite knowledge-base content as `[kb:<documentId>#<chunkId>]` exactly as returned by `rag_search`; prefer the `codegraph` tools for structure questions and `rg` for text search; no internet; never ask the user to approve actions, decide and continue.

| ID | Requirement |
|---|---|
| FR-IMG-10 | The bridge MUST `chmod -R a-w /workspace/src` after unpacking and configure the opencode `edit`/`write` deny rules on `/workspace/src/**` (§7.3) **(author's call)**. Root can bypass this; it is a guard against accidents, not a security boundary. Nothing under `/workspace/src` is ever exported. |

---

## 8. Bridge

### 8.1 Role
A Node process, PID 1's child (entrypoint via a tiny init such as `tini`), that: connects to the BE; prepares the workspace; writes agent config; supervises the agent; converts the agent's native events into the normalised events of §9; uploads artifacts; persists state on stop.

### 8.2 Requirements
| ID | Requirement |
|---|---|
| FR-BRG-01 | Connection: WSS to `BRIDGE_URL`, `Authorization: Bearer SESSION_TOKEN` (or pool token, §6.3). Heartbeat every 15 s. Reconnect with exponential backoff (1 s → 30 s) and resume from the last acknowledged event sequence number. |
| FR-BRG-02 | Every outbound event carries `seq` (monotonic per session). The bridge keeps un-acknowledged events in memory (cap 10,000 events / 50 MiB) and resends after reconnect. The BE acks in batches. |
| FR-BRG-03 | Commands from BE: `init`, `prompt{runId, text, attachments[]}`, `abort{runId}`, `persist{stateUrl}`, `shutdown`, `upload_grant{artifactId, putUrl}`. |
| FR-BRG-04 | After restore, if `codegraph status /workspace/src` reports a problem, run `codegraph sync /workspace/src` before `ready` (FR-SRC-09). |
| FR-BRG-05 | Agent crash: restart once and report `agent.restarted`; a second crash in the same run ends the run `failed: agent_crashed`. |
| FR-BRG-06 | The bridge MUST NOT log `SESSION_TOKEN` or presigned URLs. |

### 8.3 Adapters
| | opencode (v2.4.5) | pi (1.8.0) |
|---|---|---|
| Start | `opencode serve --hostname 127.0.0.1 --port 4096`, env `OPENCODE_PASSWORD` (random per sandbox), `XDG_DATA_HOME=/workspace/.agent-data`; Basic auth `opencode:<pw>` on every call; ready when `GET /api/info` returns 200 (503 = starting) | `pi --mode rpc` (stdio) with `PI_CODING_AGENT_DIR` |
| Session | `POST /api/session` with `id` = our session id (idempotent) | `new_session` / `switch_session` |
| Prompt | `POST /api/session/{id}/prompt` with `id` = runId (deduplicated) | `{"type":"prompt","message":…}` |
| Abort | `POST /api/session/{id}/interrupt?resume=false` | `{"type":"abort"}` |
| Events | `GET /api/event` (SSE). Text/reasoning: `session.text.*`, `session.reasoning.*`. Tools: name from `session.tool.input.started`, then `session.tool.called` / `.progress` / `.success` / `.failed`, correlated by `id` | JSONL on stdout (`message_update`, `tool_execution_*`) |
| Run end | `session.execution.succeeded` / `.failed` / `.interrupted` for the root session **and** no child session still active (`GET /api/session/active`) | `agent_settled` |
| Todo / plan | `experimental.todo: true`; on `session.tool.success` of a tool named `todowrite`, read `metadata.todos` (`[{content, status}]`) → `todo.updated` | `todo` extension's entries (builder verifies the event it emits; if none is observable, the plan panel shows "not available for pi") |
| Sub-agents | tool `subagent` (async, input `{agent, description, prompt}`); child sessions appear as `session.created` with `parentID`; child events carry the child `sessionID` → `subagent.started/finished` (finished on the child's `session.execution.*`) and nested tool events | `subagent` extension (best effort, same rule as todo) |
| Permission / forms | auto-answer `permission.asked` (`POST /api/session/{id}/permission/{requestID}/reply`) and cancel `form.created` (§7.3) | n/a |
| Resume | restored `opencode.db`; same session id | `switch_session` to the restored session file |

pi is a **secondary** agent: text, reasoning, tool calls and artifacts MUST work; plan and sub-agent display are best effort **(author's call)**.

---

## 9. Event stream

### 9.1 Normalised events (bridge → BE → FE)
Envelope: `{ seq, sessionId, runId, ts, type, data }`.

| type | data |
|---|---|
| `run.started` / `run.finished` | `{status: completed|aborted|failed|limit_exceeded, error?}` |
| `message.text.delta` | `{messageId, delta}` |
| `message.reasoning.delta` | `{messageId, delta}` |
| `message.completed` | `{messageId, text}` (final text, used for persistence) |
| `tool.started` / `tool.updated` / `tool.finished` | `{toolCallId, parentAgentId?, name, title, input (truncated 4 KiB), output (truncated 16 KiB), status, durationMs}` |
| `subagent.started` / `subagent.finished` | `{agentId, parentAgentId?, name, description}` |
| `todo.updated` | `{items:[{id, content, status: pending|in_progress|completed|cancelled, priority?}]}` (full list each time) |
| `artifact.created` / `artifact.updated` | `{artifactId, path, size, mime, scanStatus}` |
| `citations.updated` | `{messageId, code:[{path, startLine, endLine, snippet}], kb:[{documentId, chunkId, documentName, kbId, snippet}]}` (emitted by the BE after `message.completed`, FR-EVT-07) |
| `sandbox.status` | `{status, queuePosition?, hostName?, message?}` |
| `usage.updated` | `{runTokensIn, runTokensOut, sessionTokensTotal}` (emitted by BE, from proxy) |
| `agent.restarted`, `error` | `{message, code}` |

### 9.2 Requirements
| ID | Requirement |
|---|---|
| FR-EVT-01 | BE → FE transport is **SSE** on `GET /api/agent/sessions/{id}/events?after={seq}`, matching how RAGFlow's chat streams. The FE reconnects with the last `seq` and receives the missed events. |
| FR-EVT-02 | The BE fans out events to every FE connection of the owner (multiple tabs, multiple BE pods) via Redis pub/sub on `agent:session:{id}`. |
| FR-EVT-03 | Replay buffer: the last 2,000 events per live session in a Redis stream (`XADD … MAXLEN ~ 2000`), so any BE pod can serve `after=seq`. |
| FR-EVT-04 | Persistence: on `message.completed`, `tool.finished`, `todo.updated`, `subagent.*`, `artifact.*`, `run.*` the BE writes the event to `agent_event` (§13) so a reloaded page and a resumed session show full history. Text/reasoning deltas are not stored individually. |
| FR-EVT-05 | Ordering: the FE applies events in `seq` order and ignores duplicates. |
| FR-EVT-07 | **Citations:** on `message.completed` the BE parses the final text for `path:line[-line]` tokens and `[kb:…#…]` tokens. A code citation is kept only if `path` exists in the session snapshot's `files.json` and the lines exist (snippet = the cited lines, max 20, from the snapshot); a KB citation only if the chunk is readable by the session's user (snippet from the chunk). The result is persisted with the message and emitted as `citations.updated`. Invalid tokens are left as plain text. |
| FR-EVT-06 | Backpressure: if an FE connection falls more than 1,000 events behind, the BE drops deltas for that connection and sends a `resync` event; the FE refetches state (`GET /api/agent/sessions/{id}`). |

---

## 10. LLM access

| ID | Requirement |
|---|---|
| FR-LLM-01 | The BE exposes an OpenAI-compatible endpoint `/agent/llm/v1` with `chat/completions` (streaming and non-streaming, tools/function calling, reasoning fields passed through) and `models`. |
| FR-LLM-02 | `SESSION_TOKEN`: opaque random 256-bit value; the BE stores only its hash with `{sessionId, userId, sandboxId, expiresAt}`. Valid only while the session's sandbox is live; revoked on stop/kill; rotated when a new sandbox is created for the session. Used for the LLM proxy, the bridge hub and the MCP Gateway agent endpoint (FR-LLM-05); the gateway never uses it against the RAG app except to exchange it. |
| FR-LLM-03 | Model list: the models available to the session's user in the RAG app's provider configuration, filtered to chat models that support tool calling (admin flag `agentEnabled` on the model, **author's call**). Model ids exposed to the sandbox are the RAG app's internal model ids, never provider account names. |
| FR-LLM-04 | Routing: the proxy resolves model id → provider config (base URL, credential, provider-specific headers), forwards the request, and streams the response back unchanged except for removing provider-identifying headers. If a provider is not OpenAI-compatible, the proxy uses whatever adapter the RAG app already uses for that provider; the builder MUST list the provider types in the RAG app and confirm each is covered (§20). |
| FR-LLM-05 | RAG KB access *(owner decision D-15)*: the BE hosts an MCP server at `MCP_RAG_URL` = `{BE}/agent/mcp` (Streamable HTTP transport, stateless; pi rejects legacy SSE), authenticated by `SESSION_TOKEN`. It does **not** go through the MCP Gateway, because the gateway reads RAG data as a user only with that user's Entra token (SPEC MCP gateway §5.4, ADR-10) and a sandbox has none. Tools, all read-only: `rag_search{query, kbIds?, topK≤20}` (the app's existing retrieval incl. rerank; returns chunks with `documentId`, `documentName`, `kbId`, `score`, text), `rag_list_documents{kbId, cursor?}`, `rag_get_document{documentId, chunkRange?}` (text of chunks, max 50 per call). Every call runs as the session's user through the same permission checks as normal chat retrieval **and** is limited to the session's `kbIds[]` (AR-7). The tool implementations MUST call the RAG app's existing retrieval/document services, not re-implement them; if the MCP Gateway's RAG MCP server and this endpoint can share one tool module, they SHOULD. Rate limit 60 calls/min per session (setting). |
| FR-LLM-06 | Rate limits: per session max 4 concurrent LLM requests and 60 requests/min (settings); 429 with `Retry-After` beyond that. |
| FR-LLM-07 | Usage: every proxied call is recorded through the existing token-usage recorder (SPEC-TOKDASH-001) with `userId` and `ragRequestId = runId`. One run counts as **one** RAG request: the proxy sets `requestCounted` for a call only if it wins `SET agent:run:{runId}:counted NX` in Redis, so only the first call of a run is `firstInRequest`; the proxy also keeps a per-run running total in Redis for `usage.updated`. |
| FR-LLM-08 | The proxy MUST NOT log prompt or completion bodies (AR-3 of SPEC-TOKDASH-001 applies). |

---

## 11. Artifacts and scanning

### 11.1 Artifacts
| ID | Requirement |
|---|---|
| FR-ART-01 | An artifact is any regular file under `/workspace/out` (recursive), max 200 MiB per file and 1 GiB per session (settings). |
| FR-ART-02 | The bridge watches `/workspace/out`. A file is uploaded when it has not changed for 3 s **and** at the end of every run (final sweep). Re-written files create a new version of the same artifact (`path` is the identity within a session). |
| FR-ART-03 | Upload: bridge asks `upload_request{path, size, sha256}` → BE checks limits and replies `upload_grant{artifactId, putUrl}` (presigned PUT, 15 min) → bridge PUTs to `artifacts/{sessionId}/{artifactId}/{version}` → bridge reports `uploaded` → BE verifies size/sha256 via HEAD and enqueues the scan. |
| FR-ART-04 | Download and preview go through the BE (`GET /api/agent/artifacts/{id}/content`, auth + owner check), served from S3 by redirect to a short-lived presigned GET (60 s) or streamed **(builder's choice)**. "Download all" returns a zip of all `clean`/`pii_warn` artifacts. |
| FR-ART-05 | Preview reuses RAGFlow's `document-preview` components (pdf, docx, xlsx/csv, pptx, md, txt, images). Code and other text files open in the Monaco viewer (§15.1, UI-09). Unsupported types show download only. |
| FR-ART-06 | Artifacts of a session are listed in the Artifacts tab and as chips under the assistant message of the run that produced them. |

### 11.2 PII and secret scan
| ID | Requirement |
|---|---|
| FR-SCAN-01 | Every artifact version is scanned before it can be downloaded: status `pending → clean | pii_warn | secret_blocked | scan_failed`. While `pending`, preview and download are disabled. |
| FR-SCAN-02 | Text extraction: plain-text and code directly; docx/pptx/xlsx/pdf via text extraction (builder's choice of library in the scanner, e.g. `markitdown`); images are not OCR-scanned in v1 **(author's call)**. |
| FR-SCAN-03 | Secrets: gitleaks (`stdin` / `dir`) with default rules. Any finding → `secret_blocked`. The artifact can be previewed by the owner with findings masked but not downloaded until an admin releases it (UI-A4) or the user deletes it. AR-5. |
| FR-SCAN-04 | PII: Presidio analyzer, entities: email, phone, credit card, IBAN, person name, location, national ID numbers (incl. Vietnamese CCCD via a custom regex recognizer), score threshold 0.6 (setting). Findings → `pii_warn`: download allowed after the user confirms a warning dialog listing entity types and counts **(author's call; setting `agent.scan.piiAction = warn|block`, default warn)**. |
| FR-SCAN-05 | The scanner runs as a separate internal service (Presidio analyzer + gitleaks + extractor, offline, NER model baked into its image), called by a BE queue worker. Max 50 MiB of extracted text per artifact; beyond that `scan_failed` (download blocked, admin can release). |
| FR-SCAN-06 | Scan results (entity type, count, location ranges; never the matched values) are stored with the artifact version and shown in the UI. |

---

## 12. Retention

| ID | Requirement |
|---|---|
| FR-RET-01 | Every artifact version, every `agent-state/` archive and any temporary upload object MUST be deleted 7 days after **that object's** creation *(owner decision; clock per object, author's call)*. Restoring an object into a sandbox does not reset its clock: restored artifacts are not re-uploaded unless changed (FR-SBX-13), and the state archive holds only the agent conversation, which the chat history in the DB keeps anyway. Implement with an object-store lifecycle rule on the prefixes **and** a daily BE job that deletes DB rows and verifies the objects are gone. |
| FR-RET-02 | A session whose state is gone becomes `expired` (FR-SBX-13). Chat history (messages and persisted events) stays in the DB like other RAG chats. |
| FR-RET-03 | Sandbox disk is ephemeral: deleted with the sandbox. Nothing on sandbox disk outlives FR-SBX-07. |
| FR-RET-04 | Source snapshots follow FR-SRC-07. A session referencing a deleted snapshot can be viewed but not resumed. |
| FR-RET-05 | Audit records (§13) are kept 90 days **(author's call; not temp data)**. |

---

## 13. Data model (PostgreSQL)

| Table | Key columns |
|---|---|
| `agent_profile` | id, owner_user_id, visibility (private/org), name, description, icon, agent_kind, model_id, small_model_id, instructions (text ≤ 20,000 chars), skill_mode (selected/all), skills[], kb_ids[], default_source_id, pull_latest_default, opening_message, suggested_prompts[] (≤ 6), version, created_at, updated_at, deleted_at |
| `sandbox_host` | id, name, kind (docker_gvisor/k8s_kata), endpoint, api_key_ref (encrypted), max_slots, enabled, draining, health (healthy/unhealthy), last_health_at, last_canary_at, last_canary_ok |
| `code_source` | id, kb_id, kind (git/zip), name, git_url, git_branch, credential_ref (encrypted), schedule, created_by, created_at, deleted_at |
| `code_snapshot` | id, source_id, snapshot_key, status, error, size_bytes, file_count, indexed (bool), s3_key, created_at |
| `agent_session` | id, user_id, profile_id, profile_snapshot (jsonb), host_id, title, agent_kind, source_id, snapshot_id, kb_ids[], model_id, status, status_reason, sandbox_id, state_s3_key, state_expires_at, last_active_at, created_at |
| `agent_run` | id, session_id, prompt_message_id, status, started_at, ended_at, tokens_in, tokens_out, error |
| `agent_event` | session_id, seq, run_id, type, data (jsonb), ts — PK (session_id, seq) |
| `agent_artifact` | id, session_id, run_id, path, latest_version |
| `agent_artifact_version` | artifact_id, version, s3_key, size, sha256, mime, scan_status, scan_summary (jsonb), released_by, expires_at |
| `agent_session_token` | token_hash, session_id, user_id, sandbox_id, kind (session/pool), expires_at, revoked_at |
| `agent_audit` | id, ts, user_id, session_id, run_id, action, detail (jsonb) |

- Chat messages (user prompts and final assistant text) are stored in the RAG app's existing conversation/message tables with `conversation.kind = 'agent'` and `agent_session_id`, so the session list reuses the existing chat list **(author's call)**.
- Settings live in the app's existing settings mechanism under `agent.*`.
- Citations (FR-EVT-07) are stored with the assistant message (`citations jsonb`) in the existing message table **(author's call)**.

---

## 14. Backend API (FE-facing, under existing auth)

| ID | Method and path | Purpose |
|---|---|---|
| FR-API-01 | `POST /api/agent/sessions` | Create: `{profileId, sourceId?, pullLatest?, kbIds?, modelId?, prompt?}` (overrides allowed only for the fields §15.2 marks user-changeable — source, pull-latest, KBs ⊆ profile KBs, model; fixed by this spec, not configurable per profile) → session (may be `queued`). |
| FR-API-02 | `GET /api/agent/sessions/{id}` | Session state incl. todo list, artifacts, run status, queue position. |
| FR-API-03 | `POST /api/agent/sessions/{id}/messages` | Send prompt `{text, attachments[]}` → `runId`. 409 if a run is active. Resumes a stopped session automatically (FR-SBX-13). |
| FR-API-04 | `POST /api/agent/sessions/{id}/abort` | Abort current run. |
| FR-API-05 | `POST /api/agent/sessions/{id}/stop` | Persist and stop sandbox. |
| FR-API-06 | `GET /api/agent/sessions/{id}/events?after=` | SSE (§9). |
| FR-API-07 | `GET /api/agent/sessions/{id}/files?path=` | Directory listing of the session's snapshot (from S3 archive index, not from the sandbox, so it works while the session is stopped). |
| FR-API-08 | `GET /api/agent/sessions/{id}/files/content?path=` | File content from the snapshot; max 2 MiB; binary → 415. |
| FR-API-09 | `GET /api/agent/artifacts/{id}`, `/content`, `/versions` ; `POST /api/agent/sessions/{id}/artifacts/zip` | Artifact metadata, download, zip. |
| FR-API-10 | `DELETE /api/agent/artifacts/{id}` | Owner deletes. |
| FR-API-11 | `/api/kbs/{kbId}/code-sources` CRUD, `POST …/{id}/pull`, `GET …/{id}/snapshots` (KB editors of that KB, or admin); `GET /api/admin/agent/sources` (admin, all KBs) | Source management. |
| FR-API-12 | Admin: `GET /api/admin/agent/sandboxes`, `POST …/{sessionId}/kill` | Monitor and kill. |
| FR-API-13 | Admin: `GET/PUT /api/admin/agent/settings` | Settings (UI-A3). |
| FR-API-14 | Admin: `POST /api/admin/agent/artifacts/{id}/release` | Release a `secret_blocked`/`scan_failed` artifact (audited). |
| FR-API-15 | Admin: `GET /api/admin/agent/audit?…` | Audit search. |
| FR-API-16 | `GET/POST /api/agent/profiles`, `GET/PUT/DELETE /api/agent/profiles/{id}`, `POST …/{id}/duplicate` | Agent profiles (§15.2). Private profiles: owner only. Org profiles: readable by all users, editable by admins. Validation per §15.2 table; 422 with field errors. |
| FR-API-17 | `GET /api/agent/skills` | Skill catalogue visible to users: admin-enabled skills with `name`, `description`, `license`, `source commit`. `GET /api/agent/skills/{name}/files[?path=]` returns the read-only `SKILL.md` and file list. |
| FR-API-18 | Admin: `GET/POST /api/admin/agent/hosts`, `PUT/DELETE …/{id}`, `POST …/{id}/drain`, `POST …/{id}/test` | Sandbox hosts (UI-A6). `test` = health + egress canary (FR-SBX-27). |
| FR-API-19 | Admin: `PUT /api/admin/agent/skills/{name}` `{enabled}` | Enable/disable a skill. |
| FR-API-21 | `GET /api/agent/sessions/{id}/citations?messageId=` | Citations of a message (FR-EVT-07), for reload. |
| FR-API-20 | `ExchangeSessionToken` (system API, RAG API key, private network) | Called only by the MCP Gateway (SPEC-MCPGW-001 §9.4): `{session_token}` → `{rag_token, expires_at, user_id, session_id, ws, kb_ids[]}` or 401 (FR-LLM-05). Not an FE route. |

Snapshot browsing (FR-API-07/08): the source-pipeline worker writes, next to each archive, a `files.json` index (path, size, is_binary) so listing does not unpack the archive; content is read by range from an uncompressed per-file layout **or** by unpacking into a BE-side cache on first access **(builder's choice)**.

All endpoints enforce: session owner == caller (or admin for admin routes); source access via KB permission (AR-4, AR-7).

---

## 15. User interface

The chat area follows RAGFlow's next-chats layout for ~80% of the experience *(owner decision)*: conversation list on the left, chat box in the centre, the same message rendering, markdown, and input box. New parts are below **(author's design)**. Reuse: `components/next-message-item`, `components/document-preview`, `@monaco-editor/react`, `react-resizable-panels`, RAGFlow's chat-settings form patterns [ref: ragflow/web `pages/next-chats/chat/app-settings`].

### 15.1 Agent chat screen and context drawer

```
Drawer closed                                         Drawer open (after clicking [src/auth/login.ts:42])
┌──────────────┬──────────────────────────────────────┐ ┌──────────────┬───────────────────────┬────────────────────────────────┐
│ Conversations│ Code Explainer ▾ · api-service@a1b2c3 │ │ Conversations│ Code Explainer ▾ …    │ Context ✕   ⇔ (resize)        │
│ (RAGFlow     │ ● Running 4m12s · 182k tok           │ │              │                       │ [Citations 5][Plan][Context]   │
│  list, agent │   [■ Stop run] [⏻ Stop sandbox] [▤ 5]│ │              │ You: explain the auth │ [Files][Artifacts 1]           │
│  badge)      ├──────────────────────────────────────┤ │              │ flow, write a docx    │ ‹ Citations                    │
│              │ You: explain the auth flow and       │ │              │                       │ src/auth/login.ts  L42–58      │
│ + New agent  │      write it up as a docx           │ │              │ ▸ Thinking (12s)      │ ┌────────────────────────────┐ │
│   session    │ ▸ Thinking (12s)                     │ │              │ ▸ codegraph … ✔       │ │40 │                        │ │
│              │ ▸ codegraph_explore login        ✔   │ │              │ ▸ rg "refresh…" ✔     │ │41 │ export async function  │ │
│ Agents       │ ▸ rg "refreshToken"  14 hits     ✔   │ │              │ The flow starts in    │ │42▶│   login(req, res) {    │ │
│  (profiles)  │ ▾ Sub-agent: explore                 │ │              │ [src/auth/login.ts:42]│ │43▶│   const user = await … │ │
│              │    ▸ read src/auth/jwt.ts        ✔   │ │              │ ← highlighted         │ └────────────────────────────┘ │
│              │ The flow starts in                   │ │              │ … see [Eng Wiki ¹]    │ [Open in Files] [Copy path]    │
│              │ [src/auth/login.ts:42] where …       │ │              │ 📎 auth-flow.docx ✓   │                                │
│              │ … policy in [Eng Wiki ¹]             │ │              │                       │                                │
│              │ Sources: 4 code · 1 KB   [View all ▸]│ │              │                       │                                │
│              │ 📎 auth-flow.docx ✓ clean [👁][⬇]     │ │              │                       │                                │
│              ├──────────────────────────────────────┤ │              ├───────────────────────┤                                │
│              │ [Ask the agent…]            [Send ➤] │ │              │ [Ask the agent…]      │                                │
└──────────────┴──────────────────────────────────────┘ └──────────────┴───────────────────────┴────────────────────────────────┘
```

| ID | Requirement |
|---|---|
| UI-01 | **New agent session dialog:** choose an agent profile (cards: icon, name, description, agent kind, skill count; "Manage agents" link). Then the profile's user-changeable fields: source (searchable list of sources the user can read, latest snapshot time and index status; "none" allowed), "Pull latest" checkbox, KBs (subset of the profile's KBs), model. Shows the profile's opening message and suggested prompts as clickable chips. If the user has a live sandbox, show "Your other session X will be saved and stopped" and require confirm (FR-SBX-03). |
| UI-02 | **Header bar:** profile name (menu: "View agent settings", "Start new session with this agent"), agent kind icon, source name + short snapshot key (tooltip: full key, pulled at), KB chips, model selector (disabled during a run), status pill (`Preparing code…`, `Queued #3`, `Starting…`, `Running`, `Idle`, `Stopped`, `Expired`, `Failed` with reason), run timer, run token count, **Stop run** during a run (FR-SBX-10), **Stop sandbox** whenever a sandbox is live (FR-API-05; confirm "Save and shut down this sandbox?"), and a **drawer toggle** with a badge = number of citations + new artifacts since last opened. |
| UI-03 | **Message rendering:** an assistant turn is a vertical list of blocks in event order: reasoning (collapsed by default, shows duration), tool cards (icon by tool kind: codegraph, grep/search, read file, bash, MCP rag, skill; one-line title; status spinner/✔/✖; expand to show input and output, monospace, truncated with "show more"), sub-agent groups (collapsible, nested tool cards, indent ≤ 2 levels then flatten), and text (markdown, existing renderer). Streaming text appends in place. |
| UI-04 | **Inline citations in the final answer:** after `citations.updated`, code tokens `path:line[-line]` render as link chips (file icon + `login.ts:42`, tooltip full path + 3-line snippet); KB tokens `[kb:…#…]` render as RAGFlow-style numbered reference markers (tooltip: document name + snippet). Clicking a code chip opens the drawer on **Citations → file view** at that file, scrolls to and highlights the cited lines; clicking a KB marker opens the drawer on **Citations → document view** (RAGFlow `document-preview`, chunk highlighted). A **"Sources: N code · M KB [View all]"** row under the answer opens the Citations list. Tokens that failed validation stay plain text. While streaming (before validation), tokens render as plain text. |
| UI-05 | **Context drawer:** right-side drawer, closed by default; opens from the header toggle, any citation, a tool card's "Show in context", or an artifact chip. Width resizable 360–960 px (remembered per user); at ≥ 1280 px it pushes the chat, below that it overlays; `Esc` closes it; it keeps its tab and scroll state while closed. Tabs: **Citations**, **Plan**, **Context**, **Files**, **Artifacts**; a tab shows a badge when its content changes while not visible. |
| UI-06 | **Citations tab:** two groups for the selected answer (default: the latest answer; a selector lists earlier answers): **Code** — rows `path L42–58`, snippet (syntax-highlighted, ≤ 5 lines), click → in-drawer Monaco viewer at the lines with a back arrow to the list, actions "Open in Files", "Copy path", "Copy permalink"; **Knowledge** — rows document name + KB + snippet, click → in-drawer document preview at the chunk. Empty state: "This answer has no citations." |
| UI-07 | **Plan tab:** the latest `todo.updated` list: icon per status, in-progress item highlighted, completed struck through, counter "3/7". Empty state: "The agent has not made a plan for this run." For pi without the todo extension signal: "Plan not available for pi." |
| UI-08 | **Context tab** (context output): a searchable, filterable (by tool kind, status, sub-agent) chronological list of every tool call of the selected run with full input/output (as stored), each sub-agent's final result, skills activated, and KB chunks returned by `rag_search`. Clicking a file path inside any output opens the file view at that line. "Copy" and "Download as .md" for the whole run log. |
| UI-09 | **Files tab:** lazy tree of the snapshot (FR-API-07), filter box (filename substring), Monaco **read-only** viewer with language by extension, line numbers, line highlight, "Copy path", "Copy permalink" (`…?file=path#L42`, opening the session with the drawer on that file). Files > 2 MiB or binary show "Not previewable". Up to 5 open file tabs. |
| UI-10 | **Artifacts tab:** list with name, size, time, version, scan badge (`Scanning…`, `Clean`, `PII warning`, `Blocked – secret`, `Scan failed`), actions Preview / Download / Delete; "Download all (zip)". Preview opens inside the drawer using `document-preview`; text/code open in Monaco. `PII warning` download shows a confirm dialog with entity types and counts. `Blocked` shows masked findings and "Ask an admin to release". Artifact chips under the assistant message (name, scan badge, preview, download) open this tab. |
| UI-11 | **Queue state:** chat input disabled; banner "All agent sandboxes are busy. You are #3 in the queue." with Cancel. |
| UI-12 | **Expired session:** history read-only (citations still open file views while the snapshot exists); banner "This session's workspace was deleted after 7 days." with "Start new session with same agent". |
| UI-13 | **Errors:** limit exceeded, agent crashed, sandbox network failure, host lost, state lost: inline system message in the chat with a plain explanation and the next action. |
| UI-14 | Accessibility: drawer is a labelled complementary region with focus moved to it on open and returned on close; citation chips are buttons with accessible names ("Open login.ts line 42"); tool cards and tabs keyboard-navigable; status changes announced via `aria-live="polite"`; colour never the only status signal. |
| UI-15 | i18n: all new strings through the existing i18n setup (vi, en). |

### 15.2 Agent settings (agent profiles)

Users manage agents the way RAGFlow users manage chat assistants: an **Agents** list (cards) and an **agent settings** form. Org agents are created by admins and visible to everyone; users may duplicate an org agent into a private one.

```
┌ Agent settings — Code Explainer ─────────────────────────────────────────────┐
│ [General] [Instructions] [Skills] [Knowledge & code] [Model]   [Save] [Cancel]│
│──────────────────────────────────────────────────────────────────────────────│
│ Instructions                                         Platform rules (read-only)│
│ ┌──────────────────────────────────────────────┐   ┌─────────────────────────┐│
│ │ You explain code to new engineers. Always … │   │ • /workspace/src is     ││
│ │ Write docs in Vietnamese unless asked …     │   │   read-only             ││
│ │                                    4,210/20k │   │ • Deliverables go to    ││
│ └──────────────────────────────────────────────┘   │   /workspace/out …      ││
│ Opening message  [Hi! Pick a repo and ask …   ]    └─────────────────────────┘│
│ Suggested prompts [Explain the auth flow ✕] [+]                               │
│──────────────────────────────────────────────────────────────────────────────│
│ Skills   (search…)                          Mode: (•) Selected only ( ) All   │
│ ☑ docx   Create and edit Word documents …   Apache-2.0  [View SKILL.md]       │
│ ☑ pptx   Build slide decks …                Apache-2.0  [View SKILL.md]       │
│ ☐ canvas-design  …                                                            │
└──────────────────────────────────────────────────────────────────────────────┘
```

**Fields (normative):**

| Tab | Field | Type / validation | Default | User-changeable per session |
|---|---|---|---|---|
| General | Name | 1–80 chars, unique per owner | — | no |
| General | Description | ≤ 500 chars | empty | no |
| General | Icon | one of a built-in icon set | robot | no |
| General | Visibility | private / org (org: admin only) | private | no |
| General | Agent | opencode / pi (only admin-enabled agents listed) | opencode | no |
| Instructions | Instructions | markdown text, ≤ 20,000 chars; live counter; stored verbatim; MUST NOT contain secrets (the save runs the gitleaks check of FR-SCAN-03 and rejects on findings) | empty | no |
| Instructions | Opening message | ≤ 1,000 chars | empty | no |
| Instructions | Suggested prompts | ≤ 6 items, each ≤ 200 chars | none | no |
| Skills | Skill mode | `selected` (only the ticked skills are present in the sandbox) / `all` (every admin-enabled skill) | selected | no |
| Skills | Skills | multi-select of admin-enabled skills; each row shows name, description (from `SKILL.md` frontmatter), licence, "View SKILL.md" (read-only viewer with the skill's file tree) | `docx, pdf, pptx, xlsx` | no |
| Knowledge & code | Knowledge bases | multi-select of KBs the profile owner can read; for org profiles, a user only gets the KBs they can read (AR-7) | none | subset |
| Knowledge & code | Default code source | one source from those KBs or none | none | yes |
| Knowledge & code | Pull latest by default | boolean | false | yes |
| Model | Model | from agent-enabled models (FR-LLM-03) | admin default | yes |
| Model | Small model | from the same list; used for titles/summaries | same as model | no |

- A **preview panel** on the Instructions tab shows the platform rules that are appended after the user's instructions and win on conflict (§7.3), so users see the full effective instructions.
- Saving increments `version`; sessions keep the snapshot they started with (FR-SBX-01). A banner on an open session says "This agent was updated after your session started. Start a new session to use the new settings."
- Deleting a profile does not affect existing sessions (they keep their snapshot).
- If an admin disables a skill or agent kind used by a profile, the profile shows a warning and new sessions start without that skill (or cannot start, for the agent kind) until edited.

| ID | Requirement |
|---|---|
| UI-20 | **Agents list:** tabs "My agents" / "Organisation"; cards with icon, name, description, agent kind, skills count, last updated; actions: Start session, Edit (if allowed), Duplicate, Delete (confirm). Empty state offers "Create agent" and a sample org agent. |
| UI-21 | **Agent settings form:** tabs and fields as above; unsaved-changes guard; field-level validation messages; Save disabled while invalid. |
| UI-22 | **Skill viewer:** read-only modal showing `SKILL.md` rendered as markdown, plus the skill's file tree (scripts, templates) with Monaco read-only viewing; shows licence and source commit. |

### 15.3 Admin screens
| ID | Screen |
|---|---|
| UI-A1 | **Code sources** (a "Code sources" tab in KB settings for KB editors; an admin page lists all KBs' sources with the same actions): list (name, kind, branch, schedule, latest snapshot, status, index status, size), create/edit git connection (with "Test connection"), upload zip (progress), Pull now, snapshot history with status/errors, delete. |
| UI-A2 | **Running sandboxes:** table (user, session, agent profile, host, status, started, idle for, tokens this run), filter by host and status, Stop / Kill (confirm). Header: live count / global cap, queue length. |
| UI-A3 | **Agent platform settings:** max running sandboxes (global), resources (per-sandbox CPU/RAM/disk ceiling), idle-stop timer (default 30 min), max run time (default 4 h), warm pool size (AKS), image version, egress allowlist (`IP:port` rows, read-only reminder that host firewalls must match), enabled agents (opencode/pi), models enabled for agents + default model, PII action (warn/block), retention (display: 7 days, fixed). |
| UI-A4 | **Blocked artifacts:** list of `secret_blocked`/`scan_failed`, masked findings, Release (with reason) / Delete. |
| UI-A5 | **Audit log:** search by user, session, action, date; export CSV. |
| UI-A6 | **Sandbox hosts:** table (name, kind, endpoint, slots used/max, health, last canary result and time, enabled, draining); add/edit host (endpoint, API key, max slots, kind) with "Test" (health + canary); Drain / Undrain; Disable; delete only when no live sandboxes. |
| UI-A7 | **Skills catalogue:** every skill in the image with name, description, licence, source commit, enabled toggle, number of profiles using it, "View SKILL.md". |

---

## 16. Audit, usage and observability

| ID | Requirement |
|---|---|
| FR-AUD-01 | Audit actions: session created/resumed/stopped/killed, run started/finished (with tokens), every `tool.finished` (tool name, title, truncated input ≤ 1 KiB, status — not output), artifact created/downloaded/deleted/released, source created/pulled/deleted, settings changed. |
| FR-AUD-02 | Token usage per run, session, user and model is available via the token-usage dashboard (SPEC-TOKDASH-001) by filtering on `ragRequestId = runId` and a new event attribute `feature = 'agent'` **(author's call; requires adding `feature` to the usage event — coordinate with that spec)**. |
| FR-AUD-03 | Metrics: live sandboxes, queue length and wait time, sandbox start latency (p50/p95, cold vs pooled), run duration, run outcome counts, LLM proxy latency and errors, scan latency and outcomes, bridge reconnects, orphan cleanups. |
| FR-AUD-04 | Logs: structured, with `sessionId`, `runId`, `sandboxId`; never tokens, presigned URLs, prompt or completion text. |

---

## 17. Non-functional requirements

| ID | Requirement |
|---|---|
| NFR-01 | Start and resume latency: §6.2 targets. |
| NFR-02 | First streamed event visible in the FE ≤ 1 s after the agent emits it (p95). |
| NFR-03 | BE pods stay stateless: all session state in PostgreSQL/Redis/S3; any pod can serve any FE or bridge connection. A bridge reconnect to a different pod MUST work (FR-BRG-01). |
| NFR-04 | Failure isolation: one host down → only its sessions are affected (FR-SBX-25), new sessions go to other hosts; all hosts down → new sessions `failed: sandbox_unavailable`, existing chats readable; normal RAG chat unaffected. |
| NFR-05 | Security review before production covering: egress enforcement test (AC-05), token handling, zip extraction, multi-tenant access checks, gVisor and Kata configuration, host firewall rules and AKS NetworkPolicy. |
| NFR-06 | Same BE build for on-prem and AKS; differences only in OpenSandbox config and settings. |
| NFR-08 | **Spike gate before build:** on one on-prem server, prove (1) gVisor systrap runs the image: opencode, pi, codegraph indexing, LibreOffice headless conversion, pandoc, Python and Node skill scripts; (2) traffic from a gVisor sandbox on `rag-agent-net` is subject to the DOCKER-USER rules (AC-05 passes); (3) OpenSandbox 1.3 can place sandboxes on `rag-agent-net` (FR-SBX-18); (4) cold start meets §6.2. If (1) fails for a required tool, fall back to Sysbox for on-prem and re-run (2). |
| NFR-07 | All open-source components MIT or Apache-2.0 (FR-IMG-07 enforces for the image; the builder checks BE/FE dependencies added by this feature). |

---

## 18. Acceptance tests

| ID | Given / When / Then |
|---|---|
| AC-01 | Given max running = 1 and user A running, when user B creates a session, then B is `queued #1` and starts automatically when A's sandbox stops (idle stop or manual stop). |
| AC-02 | Given user A has a running session S1, when A starts S2, then the UI asks for confirmation, S1 is persisted and stopped, S2 starts; A never has two live sandboxes. |
| AC-03 | Given a git source with a schedule, when the remote branch gets a new commit, then after the next scheduled pull a new snapshot reaches `ready` with `indexed = true`, and a new session uses it. |
| AC-04 | Given a zip containing `../evil` and a 10 GB zip-bomb, when uploaded, then both are rejected with a clear error and nothing is written outside the work dir. |
| AC-05 | Given a running sandbox on each host kind, when the agent (as root) runs `curl https://example.com`, `curl https://1.1.1.1`, `nslookup example.com`, `pip install requests`, a connection to a LAN database port, and `iptables -F` followed by the same tests, then all fail; calls to the LLM proxy, bridge hub, MCP Gateway `/mcp/agent` and object store succeed. |
| AC-06 | Given a running sandbox, when the agent runs `env`, reads every file under `/` and `~`, then no provider API key, git credential, S3 key or Entra token is found. |
| AC-07 | Given an opencode session on a repo, when the user asks "who calls `login`?", then the stream shows a codegraph tool card, the answer contains a `path:line` citation, and clicking it opens the file at that line. |
| AC-08 | Given an opencode run that creates a todo list, then the Plan tab shows the items and updates their status live. |
| AC-09 | Given the user asks for a pptx summary of the KB, when the run ends, then `/workspace/out/*.pptx` appears as an artifact, is scanned, previews in the UI and downloads. |
| AC-10 | Given an artifact containing an AWS-style key, then it is `secret_blocked`, cannot be downloaded by the user, and an admin release makes it downloadable and is audited. |
| AC-11 | Given an artifact with emails and phone numbers, then it is `pii_warn` and download requires confirming the dialog. |
| AC-12 | Given a session stopped 3 days ago, when the user sends a message, then a new sandbox restores state, the agent remembers the earlier conversation, earlier artifacts are listed and present in `/workspace/out`, and no artifact gets a new version unless the agent changed it. |
| AC-13 | Given a session stopped 8 days ago, then it is `expired`, its artifacts and state are gone from S3, and the chat history is readable. |
| AC-14 | Given a session idle for 30 min, then its state is persisted, the sandbox is deleted and the slot is freed; given the BE is down for 45 min, then OpenSandbox has deleted the sandbox by itself; given a run still active after 4 h, then it is aborted and ends `limit_exceeded`; given the user clicks Stop sandbox, then state is persisted and the slot is freed. |
| AC-15 | Given a browser tab that loses connection for 30 s during a run, when it reconnects, then no event is lost or duplicated in the rendered conversation. |
| AC-16 | Given the BE pod holding a bridge connection is killed, then the bridge reconnects to another pod and the run continues without lost events. |
| AC-17 | Given user B, when B requests user A's session, events, files or artifacts by id, then every endpoint returns 404. |
| AC-18 | Given the same configuration except the OpenSandbox runtime section, then AC-01..AC-17 pass on both on-prem Docker+gVisor and AKS+Kata. |
| AC-19 | Given a pi session, then text, reasoning, tool calls and artifacts stream and work; the Plan tab either shows the todo extension's list or "Plan not available for pi". |
| AC-20 | Given an orphan sandbox (session row deleted), then the reconciler deletes it within 2 minutes. |
| AC-22 | Given two on-prem hosts with 2 and 4 free slots, when a session starts, then it is placed on the 4-slot host; given one host is stopped, then within 2 min its sessions are `stopped (host_lost)`, new sessions go to the other host, and a resumed session continues from the end of its last completed run; given only the OpenSandbox process on a host is stopped while its sandboxes keep running, then those sessions keep working and only new placements avoid the host. |
| AC-23 | Given a host is drained, then it receives no new sandboxes and its running sessions continue until they stop. |
| AC-24 | Given an agent profile with instructions "Answer in Vietnamese" and skills `docx` only, when a session starts, then the agent's `AGENTS.md` contains the instructions followed by the platform rules, only `docx` is present in the skills directory, and later edits to the profile do not change this session. |
| AC-25 | Given a final answer citing `src/auth/login.ts:42-58` and a KB chunk, then the answer shows a code chip and a reference marker; clicking the chip opens the drawer at the file with lines 42–58 highlighted; clicking the marker opens the document preview at the chunk; a citation to a non-existent path renders as plain text. |
| AC-26 | Given an egress rule is removed from one host's firewall, then after two consecutive canary failures the on-prem host is `draining` and admins are alerted. |
| AC-21 | Given the pinned opencode and pi versions, a CI contract test starts each agent in the image with a stub LLM and checks: config loads without diagnostics, a prompt streams text and tool events, `todowrite` produces `todo.updated`, a `subagent` call produces `subagent.started/finished`, interrupt works, no `permission.asked`/`form.created` blocks the run, and a resumed session continues. Upgrading either agent requires this test to pass. |

---

## 19. Decisions and open points

### 19.1 Owner decisions
| ID | Decision |
|---|---|
| D-1 | General-purpose agent with sandbox; code understanding and document generation are two uses of it. |
| D-2 | Code enters via git connection or zip upload, stored in S3; pulled on schedule or on request; the sandbox reads from S3. |
| D-3 | One sandbox per user at a time; global max running is a setting. |
| D-4 | Two deployments: on-prem with limited machines, and AKS with autoscaling. |
| D-5 | Open source only under MIT or Apache-2.0; prefer existing open source → OpenSandbox. |
| D-6 | Skills: Anthropic's `anthropics/skills`. |
| D-7 | Chat UI ~80% like RAGFlow; the rest designed by the author. |
| D-8 | Resume stopped sessions: yes. |
| D-9 | The agent does not modify code; no patch/diff/PR. |
| D-10 | Idle stop after 30 min to save resources; one safety ceiling of 4 h per run; no token limits; the user can stop a run or the sandbox from the UI. Sandbox ceiling 2 vCPU / 4 GiB RAM / 20 GiB disk (setting). |
| D-11 | Audit log: yes, including token usage. |
| D-12 | All temp data and artifacts kept ≤ 7 days to save storage. |
| D-13 | PII scan on artifacts: yes. |
| D-14 | Full rights inside the sandbox because internet is disabled; no per-step approval. |
| D-15 | Agent reads the RAG KB through the MCP Gateway's read-only agent endpoint `/mcp/agent` (SPEC-MCPGW-001 D-22, revised 2026-12-07; earlier: BE-hosted `/agent/mcp`). No external MCP connections in the sandbox (SPEC-MCPGW-001 D-23). |
| D-16 | opencode v2 (pinned v2.4.5). |
| D-17 | On-prem servers run Docker only (no KVM, no Kubernetes): OpenSandbox per server + BE scheduler, gVisor isolation, egress enforced by host firewall allowing only local endpoints; AKS keeps Kata + NetworkPolicy. |
| D-18 | Agent settings UI with instructions and skills (agent profiles, §15.2). |
| D-19 | Chat has a drawer for context output and code citations; clicking opens the file at the referenced lines of the final answer. |

### 19.2 Open points (owner)
| ID | Question | Default if unanswered |
|---|---|---|
| O-2 | Sizing (users, typical concurrent sessions) | §1.5 values. |
| O-3 | `pii_warn` default action warn vs block | warn. |

---

## 20. Left to the builder

- Redis vs PostgreSQL for the quota lock (FR-SBX-04); presigned redirect vs streaming for downloads (FR-ART-04); snapshot file-content serving strategy (§14).
- Text extraction library in the scanner; Presidio custom recognizers beyond the listed entities.
- Exact opencode v2.4.5 event payloads (verify against `packages/protocol/openapi.json` at that tag), especially where the child `sessionID` appears in the `subagent` tool result; exact pi `todo`/`subagent` extension event shapes.
- Whether the codegraph index is relocatable (FR-SRC-09).
- List of provider types in the RAG app and the proxy adapter for each (FR-LLM-04).
- AKS Helm values and NetworkPolicy manifest; OpenSandbox TOML for each host kind; the on-prem host provisioning script (runsc install, `rag-agent-net`, firewall service, image pre-pull); CI pipeline for the image.
- Exact global `AGENTS.md` paths for the pinned opencode and pi versions (§7.3).
- UI component structure and state management within the RAGFlow-style FE.

---

## 21. Reference map (for understanding only)

| Topic | Where |
|---|---|
| RAGFlow chat layout, message item, document preview | `ragflow/web/src/pages/next-chats/`, `ragflow/web/src/components/next-message-item/`, `ragflow/web/src/components/document-preview/` |
| RAGFlow code-exec sandbox (short snippets; contrast, not reuse) | `ragflow/agent/sandbox/` |
| OpenSandbox lifecycle and execd APIs | github.com/opensandbox-group/OpenSandbox `specs/sandbox-lifecycle.yml`, `specs/execd-api.yaml`, `docs/architecture/network/egress.md`, `docs/guides/secure-container.md` |
| agent-sandbox on AKS with Kata | agent-sandbox.sigs.k8s.io/docs/use-cases/examples/kata-aks/ |
| gVisor platforms and networking | gvisor.dev/docs/architecture_guide/platforms/, gvisor.dev/docs/user_guide/networking/ |
| Docker egress filtering (DOCKER-USER, nftables) | docs.docker.com/engine/network/packet-filtering-firewalls/, docs.docker.com/engine/network/firewall-nftables/ |
| OpenSandbox gVisor + egress limitation | OpenSandbox `docs/guides/network-security.md`, `docs/guides/secure-container.md` |
| AKS pod sandboxing, network policies | learn.microsoft.com/azure/aks/use-pod-sandboxing, learn.microsoft.com/azure/aks/use-network-policies |
| RAGFlow chat settings form | `ragflow/web/src/pages/next-chats/chat/app-settings/` |
| opencode v2 HttpApi, events, config, permissions, skills, sub-agents | github.com/anomalyco/opencode at tag `v2.4.5`: `packages/protocol/openapi.json`, `packages/core/src/config/`, `packages/core/src/tool/plugin/{subagent,todo}.ts`, `packages/core/src/permission.ts`, `packages/server/src/` |
| pi RPC, events, models, MCP, skills, extensions | github.com/earendil-works/pi `packages/coding-agent/docs/{rpc,json,models,mcp,skills}.md`, `examples/extensions/` |
| codegraph | github.com/colbymchenry/codegraph |
| Token usage recorder | `specification/token-dashboard/2026-12-03-token-dashboard-design.en.md` |
| MCP Gateway agent endpoint, session-token exchange, tool catalog |  `specification/mcp/2026-12-03-mcp-gateway-design.en.md` |
