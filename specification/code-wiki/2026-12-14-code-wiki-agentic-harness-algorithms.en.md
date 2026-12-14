# SRS — Harness algorithms

| Field | Value |
|---|---|
| Document ID | SPEC-CWIKI-001-AG-HA |
| Version | 1.0 (draft) |
| Date | 2026-12-14 |
| Audience | Implementation agents, product and platform engineers |
| Language | English is normative. VI follows owner approval |
| Status | Proposed companion to SPEC-CWIKI-001-AG v1.2 |
| Change note | 1.0 (2026-12-14). Define harness algorithms for the Pi port |

## 0. Conventions

Inherit RFC 2119 terms, authority, reference pins and limits from the [parent](2026-12-14-code-wiki-agentic-pipeline.en.md). IDs are local. Proposed details are **(author's call)**. The parent wins on conflict.

## 1. Task and evidence decisions

```mermaid
flowchart LR
    I[Intent] --> A[Check plan revision and IDs]
    A --> B[Reject cycles and dependency errors]
    B --> C[Ready items in plan order]
    C --> D[Execute one item]
    D --> E{Checked evidence}
    E -->|Yes| F[Record result and unlock dependents]
    F --> C
    E -->|No| G[Block or revise pending items]
    G --> A
    C -->|All complete| H[Submit]
```

- FR-HA-01. Require unique IDs and dependency edges. Reject unknowns and self edges. Use Kahn ordering with original ordinal as tie break. If visited count differs from node count reject the entire revision. Compare-and-swap the previous revision. Preserve completed result bindings. Replanning consumes an update_plan action and cannot clear usage. Mark dependent items blocked on permanent failure. A blocked required item prevents submission.
- FR-HA-02. Use the same signed manifest for every action. Validate model action, grant and arguments after any transformation. Reject multiple actions in a production response. Check repetition against the previous canonical action and ordered evidence digests. A second identical pair blocks the unit. Resume only from a checked record.

```mermaid
flowchart TD
    R[Versioned evidence] --> A[ACL and redaction]
    A --> B[Deduplicate by source and range]
    B --> C[Reserve mandatory input and output]
    C --> D{Mandatory fits}
    D -->|No| S[Split by section or fail]
    D -->|Yes| E[Add ranked optional excerpts]
    E --> F[Retokenize final serialized prompt]
    F --> G[Freeze context handle]
```

- FR-HA-03. Scope retrieval to authorized pinned revisions before top five selection. Use parent S7 priority tiers, descending rank within tier and stable evidence ID as final tie break. Keep exact source ranges. Skip an optional excerpt that cannot fit. Remove lowest-priority optional records if final serialization overflows. Never summarize raw history into trusted facts. Rebuild after split and log included IDs and rejection reasons.

## 2. Model request

```mermaid
sequenceDiagram
    participant A as Agent
    participant B as BE
    participant L as Usage ledger
    participant M as Model gateway
    A->>B: Request with context handle
    B->>L: Reserve logical call and budget
    alt Existing receipt
        L-->>B: Checked outcome or uncertain
    else New authorized call
        B->>M: Frozen role after slot acquisition
        M-->>B: Deltas then final usage
        B->>L: Settle once and release slot
    end
    B-->>A: Correlated result
```

- FR-HA-04. Use a deterministic logical ID over run, unit, purpose, ordinal and canonical input digest. Do not include retry epoch. A rejected pre-dispatch reservation can be released. An unknown dispatch outcome stays reserved pending reconciliation. Sum only distinct provider receipts. Preserve optional cache, reasoning and image counters per Pi combineUsage, never add subsets twice. Unknown usage remains estimated. An unavailable pinned model pauses or fails under CW retry rules. No change of provider.

## 3. Reuse, delivery and acceptance

Reuse the parent §9 contracts. Change the integration points above and deliver the new checks with [RA-03, RA-04](2026-12-14-rust-lightweight-agent-plan.md). Retain evidence in the [ledger](2026-12-14-rust-lightweight-agent-status.md).

| ID | Given | When | Then |
|---|---|---|---|
| AC-01 | A cycle and a mandatory prompt overflow | Both are proposed | Reject the cycle and split or fail the prompt before dispatch |

## 4. Risks, decisions and open points

D-1. Apply parent §11 and block rollout if AC-01 fails. Q-1. Product integration and live measurements are **(unverified)**.

### Left to the builder

Choose internal names and test harness layout within the pinned contracts.

### Reference map

Parent §§3–8 and §12. See [P] and the plan source translation table for function and test anchors.
