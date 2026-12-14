# SRS — Protocol and error handling

| Field | Value |
|---|---|
| Document ID | SPEC-CWIKI-001-AG-PR |
| Version | 1.0 (draft) |
| Date | 2026-12-14 |
| Audience | Implementation agents, product and platform engineers |
| Language | English is normative. VI follows owner approval |
| Status | Proposed companion to SPEC-CWIKI-001-AG v1.2 |
| Change note | 1.0 (2026-12-14). Define protocol and error handling for the Pi port |

## 0. Conventions

Inherit RFC 2119 terms, authority, reference pins and limits from the [parent](2026-12-14-code-wiki-agentic-pipeline.en.md). IDs are local. Proposed details are **(author's call)**. The parent wins on conflict.

## 1. Public API and bridge

- FR-PR-01. Parent §6 governs routes and binding. Require application/json, reject unknown keys and malformed UTF-8 before dispatch. Idempotency compares the normalized redacted body and frozen input selection. Return 202 with runId, state, eventsUrl. For the same key replay the original admission before re-resolving moving refs. Never expose internal host names to the FE.
- FR-PR-02. Map faults to a stable envelope with code, retryable, publicMessage, correlationId and optional retryAfterMs. Omit source text, token material and provider bodies. Map denied to 403, conflict to 409, invalid input to 422, unavailable control plane to 503. A queued run returns 202 even under temporary pressure. On WSS reject stale binding before parsing tool input. Close on protocol violations. No automatic retry for unknown provider outcome.

| Message | Direction | Required payload and effect |
|---|---|---|
| hello, heartbeat | Agent to BE | Last contiguous ack per current binding if any. Verify transport grant before accepting a backchannel |
| init, ready | BE then agent | Manifest and pinned deadline per parent example. Echo manifestId and accepted capabilities |
| action, result | Either by request owner | One action kind and typed arguments. Result has requestId correlation, success and checked output or fault. Never accept unissued evidence references |
| progress | Agent to BE | Stage, bounded counts and plan revision. No arbitrary log blobs |
| submit, ack | Agent then BE | Chunk identity, offset, byte count and digest per FR-BRG-07. Final result required |
| abort, reset, shutdown | BE to agent | Abort targets live job, reset echoes completed binding, shutdown closes allocation |
| reset_done | Agent to BE | Identical resetId, jobId and epoch. Grant no new job until verified |

### Init schema (JSON Schema 2020-12)

```json
{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","additionalProperties":false,"required":["v","type","allocationId","generation","runId","jobId","epoch","seq","requestId","payload"],"$defs":{"id":{"type":"string","minLength":1},"positive":{"type":"integer","minimum":1}},"properties":{"v":{"const":1},"type":{"const":"init"},"allocationId":{"$ref":"#/$defs/id"},"generation":{"$ref":"#/$defs/positive"},"runId":{"$ref":"#/$defs/id"},"jobId":{"$ref":"#/$defs/id"},"epoch":{"$ref":"#/$defs/positive"},"seq":{"const":1},"requestId":{"$ref":"#/$defs/id"},"payload":{"type":"object","additionalProperties":false,"required":["task","scopeKey","manifestId","deadline"],"properties":{"task":{"enum":["wiki","document","patch"]},"scopeKey":{"type":"string","pattern":"^[a-f0-9]{64}$"},"manifestId":{"$ref":"#/$defs/id"},"deadline":{"type":"string","format":"date-time"}}}}}
```

## 2. Artifact transfer

```mermaid
flowchart LR
    A[Bound candidate] --> B[Ordered chunks]
    B --> C[Length hash type and scan]
    C -->|Reject| D[Discard and audit]
    C -->|Pass| E[Private staging]
    E --> F[Worker assembly and second scan]
    F --> G[Authorized export or wiki sync]
    G --> H[Retention purge]
```

- FR-PR-03. Use one logical candidate ID per output. Reject conflicting digests. Drop incomplete buffers on deadline. Return the final result after the staged reference is committed. A successful transport acknowledgement alone cannot advance fan-in.

## 3. Reuse, delivery and acceptance

Reuse the parent §9 contracts. Change the integration points above and deliver the new checks with [RA-05](2026-12-14-rust-lightweight-agent-plan.md). Retain evidence in the [ledger](2026-12-14-rust-lightweight-agent-status.md).

| ID | Given | When | Then |
|---|---|---|---|
| AC-01 | An incomplete candidate | Transport acks all received chunks | No durable final receipt is emitted |

## 4. Risks, decisions and open points

D-1. Apply parent §11 and block rollout if AC-01 fails. Q-1. Product integration and live measurements are **(unverified)**.

### Left to the builder

Choose internal names and test harness layout within the pinned contracts.

### Reference map

Parent §§3–8 and §12. See [S] for the deployment baseline and [R] for existing service boundaries.
