# SRS — Run monitor and review

| Field | Value |
|---|---|
| Document ID | SPEC-CWIKI-001-AG-UX |
| Version | 1.0 (draft) |
| Date | 2026-12-14 |
| Audience | Implementation agents, product and platform engineers |
| Language | English is normative. VI follows owner approval |
| Status | Proposed companion to SPEC-CWIKI-001-AG v1.2 |
| Change note | 1.0 (2026-12-14). Define run monitor and review for the Pi port |

## 0. Conventions

Inherit RFC 2119 terms, authority, reference pins and limits from the [parent](2026-12-14-code-wiki-agentic-pipeline.en.md). IDs are local. Proposed details are **(author's call)**. The parent wins on conflict.

## 1. FE states and sample view

```text
Orders / Generate wiki                   Running    [Cancel]
Source 87b0587     developer             3 / 12 pages
Plan               Active work                    Evidence
✓ Outline          Read order handler             orders.rs L40–72
↳ Cancellation     Writer · local · 8,102/10,649  3 checked ranges
  Refunds          Output reserve 4,096           View plan
Activity | Usage | Artifacts | Quality
Draft pending validation                 Previous publication available
```

- UI-03. On entry choose wiki, document or patch and show pinned source versions, applicable KBs, path scope, model locality and estimated limits. Recheck changed selections before POST. Preserve the same idempotency key until a definitive admission result. On 409 link the active run only if readable.
- UI-04. Queued shows policy-safe reason and position. Starting shows provisioning. Running displays current unit and accepted versus total. A reconnect banner retains the last committed snapshot. After reset replace stale data and replay above lastSeq. Cancellation disables duplicate clicks until refreshed. Distinguish stopped work from cleanup pending and already published scopes.
- UI-05. For failed or blocked units show stable error, remediation and checked evidence. Separate estimated from billed cost. Mark untested patches explicitly. No preview or download until approved scan state and current ACL. Show expired items without active links. A task failure must leave prior chat citations accessible under their original ACL.
- UI-06. Maintain focus on updates, use a polite status region for phase changes, label all actions and announce scan failures. Test keyboard-only cancel, pause, tab reconnect, access revocation and reloading during publication.

## 2. Reuse, delivery and acceptance

Reuse the parent §9 contracts. Change the integration points above and deliver the new checks with [G3](2026-12-14-rust-lightweight-agent-plan.md). Retain evidence in the [ledger](2026-12-14-rust-lightweight-agent-status.md).

| ID | Given | When | Then |
|---|---|---|---|
| AC-01 | Two tabs and a replay gap | One tab cancels | Both show refreshed state without duplicate events |

## 3. Risks, decisions and open points

D-1. Apply parent §11 and block rollout if AC-01 fails. Q-1. Product integration and live measurements are **(unverified)**.

### Left to the builder

Choose internal names and test harness layout within the pinned contracts.

### Reference map

Parent §§3–8 and §12. See [S] for the deployment baseline and [R] for existing service boundaries.
