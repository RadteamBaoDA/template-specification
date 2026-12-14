# SRS — Rust agent internals

| Field | Value |
|---|---|
| Document ID | SPEC-CWIKI-001-AG-RD |
| Version | 1.0 (draft) |
| Date | 2026-12-14 |
| Audience | Implementation agents, product and platform engineers |
| Language | English is normative. VI follows owner approval |
| Status | Proposed companion to SPEC-CWIKI-001-AG v1.2 |
| Change note | 1.0 (2026-12-14). Define rust agent internals for the Pi port |

## 0. Conventions

Inherit RFC 2119 terms, authority, reference pins and limits from the [parent](2026-12-14-code-wiki-agentic-pipeline.en.md). IDs are local. Proposed details are **(author's call)**. The parent wins on conflict.

## 1. Module contracts

```mermaid
flowchart TD
    W[WSS bridge] --> R[Replay and binding check]
    R --> A[Allocation supervisor]
    A --> E[Product engine]
    E --> T[Pi turn port]
    T --> S[Pi streaming port]
    T --> Q[Pi sequential tools]
    S --> C[Checked context]
    Q --> P[Policy and plan]
    P --> D[BE tool RPC]
    S --> M[BE model RPC]
    T --> V[Pi events]
    V --> W
    E --> O[Candidate builder]
    O --> W
```

- FR-RD-01. Port [P] by source using the P0–P3 rows in the plan. Separate domain events from wire messages. Translate discriminated unions to Rust enums with exhaustive matches. Preserve event and callback order on the sequential subset. Keep upstream test fixtures separate from production DTOs.
- FR-RD-02. One Tokio task owns allocation and engine mutation. A bounded reader passes authenticated frames to it. A separate writer drains encoded frames under the §6.2 byte cap. Select cancel, lease expiry and control before data. Never hold a lock through await. A full output queue stops new model requests. Reserve control capacity within the byte cap. Transport errors stop dispatch until reauthorization.
- FR-RD-03. Use a fallible async stream function taking a frozen request plus cancellation token and yielding typed deltas and one terminal outcome. A checked tool function accepts a call ID and validated action and returns a correlated outcome. No ambient filesystem or provider handles in either interface. The runtime maps outcomes to effects, the bridge alone writes sockets. The port MUST NOT embed Node in the release image.
- FR-RD-04. Allocation owns one optional binding, grant, plan revision, replay state and cancellation token. On reset cancel and join child tasks, release references to buffers, remove scratch, clear state and then acknowledge. Timeout ends the process. A fresh init cannot revive a pending future.

## 2. Turn execution

```mermaid
stateDiagram-v2
    [*] --> Ready
    Ready --> Prepare
    Prepare --> Stream
    Stream --> Tool: complete permitted call
    Tool --> Finish: correlated result
    Stream --> Finish: complete or truncated response
    Finish --> Prepare: permitted continuation
    Finish --> Submit: validated final output
    Submit --> Settled: durable receipt
    Stream --> Stopped: abort or error
    Tool --> Stopped: revoked
    Settled --> [*]
    Stopped --> [*]
```

- FR-RD-05. Pinned runLoop calls finishTurn before turn_end. Preserve terminal agent_end exactly once. Length-truncated calls produce errors and zero executions. On abort after a request, never resubmit without a receipt decision. Preserve upstream continuation tests offline. Live turns rebuild only from worker records. Reject steering, parallel batches, changed tool grants and unverified next-turn model changes.

## 3. Reuse, delivery and acceptance

Reuse the parent §9 contracts. Change the integration points above and deliver the new checks with [RA-06](2026-12-14-rust-lightweight-agent-plan.md). Retain evidence in the [ledger](2026-12-14-rust-lightweight-agent-status.md).

| ID | Given | When | Then |
|---|---|---|---|
| AC-01 | A truncated assistant response | The last event contains a tool call | No tool executes and the port produces one terminal sequence |

## 4. Risks, decisions and open points

D-1. Apply parent §11 and block rollout if AC-01 fails. Q-1. Product integration and live measurements are **(unverified)**.

### Left to the builder

Choose internal names and test harness layout within the pinned contracts.

### Reference map

Parent §§3–8 and §12. See [P] and the plan source translation table for function and test anchors.
