# SRS — Deployment and performance

| Field | Value |
|---|---|
| Document ID | SPEC-CWIKI-001-AG-DP |
| Version | 1.0 (draft) |
| Date | 2026-12-14 |
| Audience | Implementation agents, product and platform engineers |
| Language | English is normative. VI follows owner approval |
| Status | Proposed companion to SPEC-CWIKI-001-AG v1.2 |
| Change note | 1.0 (2026-12-14). Define deployment and performance for the Pi port |

## 0. Conventions

Inherit RFC 2119 terms, authority, reference pins and limits from the [parent](2026-12-14-code-wiki-agentic-pipeline.en.md). IDs are local. Proposed details are **(author's call)**. The parent wins on conflict.

## 1. Deployment and boundaries

```mermaid
flowchart TB
    subgraph PrivateServices
      B[BE scheduler] --> H[Host registry]
      B --> M[Shared inference]
      B --> S[Storage and retrieval]
    end
    subgraph DockerHostA
      X[OpenSandbox A] --> A[runsc sandbox A]
    end
    subgraph DockerHostB
      Y[OpenSandbox B] --> C[runsc sandbox B]
    end
    B --> X
    B --> Y
    A & C -->|Outbound WSS| B
```

```mermaid
flowchart LR
    U[Untrusted FE input] --> V[Authenticated BE]
    R[Untrusted repo and KB] --> F[ACL version and redaction]
    F --> V
    V --> G[Restricted bridge]
    G <--> A[Untrusted sandbox]
    A --> Q[Candidate quarantine]
    Q --> T[Trusted validation and scan]
    T --> P[Publication]
```

The quarantine edge represents data through the bridge. Sandboxes never open a storage connection.

- FR-DP-01. Register each private endpoint with encrypted key, allowlisted identity, slot ceiling and measured capacity. Configure Docker runtime with secure_runtime type gvisor and docker_runtime runsc under SB §6. Validate effective runtime, CPU, memory, PID and scratch quotas before enrollment. Require read-only root, isolated writable scratch, no capabilities, no host mounts, no Docker socket and no provider secrets. Disable placement on failed egress or identity checks.
- FR-DP-02. Treat prompt injection, overbroad KB grants, forged tool results, stale workers, malformed artifacts and resource starvation as release risks. Test one denied case per class and audit the stable fault without logging protected content. Restrict network access externally to the bridge and require host health recovery checks before new work.
- NFR-05. Freeze corpus, hardware, image digests, model revisions, quotas, baseline concurrency and warm cache flags. Report peak host RAM, idle control-plane overhead, CPU seconds, GiB-seconds, queue and startup p95, accepted pages and quality by workload. Compute cost per accepted page as total host and model spend divided by accepted pages. Include failed and retried work in spend. Zero accepted pages means undefined cost and failed gate. Unknown prices remain unknown.
- NFR-06. Run the parent §8 matrix. Do not select a lower-cost configuration that fails isolation, quality or interactive latency gates. Drain unhealthy nodes, preserve leases for valid work and roll back to the previously verified agent digest. If no prior digest exists disable agentic admission.

## 2. Reuse, delivery and acceptance

Reuse the parent §9 contracts. Change the integration points above and deliver the new checks with [G4](2026-12-14-rust-lightweight-agent-plan.md). Retain evidence in the [ledger](2026-12-14-rust-lightweight-agent-status.md).

| ID | Given | When | Then |
|---|---|---|---|
| AC-01 | A cheap host with failed isolation | Admission runs | No workload is dispatched |

## 3. Risks, decisions and open points

D-1. Apply parent §11 and block rollout if AC-01 fails. Q-1. Product integration and live measurements are **(unverified)**.

### Left to the builder

Choose internal names and test harness layout within the pinned contracts.

### Reference map

Parent §§3–8 and §12. See [S] for the deployment baseline and [R] for existing service boundaries.
