# SRS — Sandbox orchestration

| Field | Value |
|---|---|
| Document ID | SPEC-CWIKI-001-AG-OR |
| Version | 1.0 (draft) |
| Date | 2026-12-14 |
| Audience | Implementation agents, product and platform engineers |
| Language | English is normative. VI follows owner approval |
| Status | Proposed companion to SPEC-CWIKI-001-AG v1.2 |
| Change note | 1.0 (2026-12-14). Define sandbox orchestration for the Pi port |

## 0. Conventions

Inherit RFC 2119 terms, authority, reference pins and limits from the [parent](2026-12-14-code-wiki-agentic-pipeline.en.md). IDs are local. Proposed details are **(author's call)**. The parent wins on conflict.

## 1. Lifecycle and placement

```mermaid
stateDiagram-v2
    [*] --> Reserved
    Reserved --> Starting
    Starting --> Busy
    Busy --> Resetting
    Resetting --> Idle
    Idle --> Busy
    Busy --> Deleting
    Starting --> Deleting
    Resetting --> Deleting
    Reserved --> Deleting
    Idle --> Deleting
    Deleting --> Released
    Released --> [*]
```

- FR-OR-01. Use parent §§3.1–3.2. Record state change and event in the same transaction with expected generation and previous state. Treat fencing as an irreversible authorization change orthogonal to physical deletion. An old fenced process contributes to capacity on its host until absence is verified.

```mermaid
flowchart TD
    A[Eligible job] --> B{Fair same scope idle slot}
    B -->|Yes| C[Check reset and bind]
    B -->|No| D[Filter health drain ACL and freshness]
    D --> E[Compute minimum fitting slots]
    E --> F{Capacity now}
    F -->|Yes| G[Rank and reserve under lock]
    F -->|No| H[Queue or reject impossible shape]
    G --> I[Commit before create]
```

- FR-OR-02. Under the quota lock recheck the winning host and the expected scope generation. If capacity changed, retry selection before claiming. Health checks, provisioning and network retries are outside the transaction. If create times out, reconcile the opaque allocation identifier on that host before any new creation.

## 2. Failover

```mermaid
sequenceDiagram
    participant A as Host A
    participant B as BE
    participant P as PostgreSQL
    participant C as Host B
    A--xB: Bridge disconnected
    B->>P: At 45 s fence generation and job epoch
    B->>P: Reserve B if retry and quota permit
    B->>C: Create from accepted records
    A->>B: Late candidate
    B-->>A: Reject stale grant and request deletion
    B->>P: Release A only after absence
```

- FR-OR-03. Loss of lifecycle health alone stops placement. A live interactive session follows SB 2-minute loss semantics. Background jobs use the independent 45 s bridge rule. Never restore a process heap, an uncertain model call or an unaccepted candidate. Require physical deletion, fresh metrics and network canary before recovery.

## 3. Reuse, delivery and acceptance

Reuse the parent §9 contracts. Change the integration points above and deliver the new checks with [G2](2026-12-14-rust-lightweight-agent-plan.md). Retain evidence in the [ledger](2026-12-14-rust-lightweight-agent-status.md).

| ID | Given | When | Then |
|---|---|---|---|
| AC-01 | A stale host and two jobs | A disconnected worker returns | No late writes and no double release |

## 4. Risks, decisions and open points

D-1. Apply parent §11 and block rollout if AC-01 fails. Q-1. Product integration and live measurements are **(unverified)**.

### Left to the builder

Choose internal names and test harness layout within the pinned contracts.

### Reference map

Parent §§3–8 and §12. See [S] for the deployment baseline and [R] for existing service boundaries.
