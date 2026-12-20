import type { DatabaseSync } from "node:sqlite";
import { commitReceipt, EventLedger, expireProjections, rescanCommitted, sweepOutbox, type LedgerEvent, type Lease } from "../../app/achl/receipt.js";
import { OneShot } from "../../app/achl/oneshot.js";
import { GrantStore } from "../../app/proxy.js";
import type { SandboxClient } from "../../app/sandbox.js";
import { SEED_SCOPE } from "../../app/achl/fixtures.js";
import { type Json, type Staged } from "./stage.js";

// A sandbox double: create/findByRun/destroy are all the teardown touches.
function fakeSandbox(failDestroy: boolean): SandboxClient {
  const live = new Map<string, string>();
  return {
    async create(runId: string) {
      const id = `sbx-${runId}`;
      live.set(id, runId);
      return { id };
    },
    async provision() { throw new Error("not used"); },
    async provisionAchl() { throw new Error("not used"); },
    async findByRun(runId: string) { return [...live].filter(([, r]) => r === runId).map(([id]) => id); },
    async destroy(id: string) {
      if (failDestroy) throw new Error("destroy_unconfirmed");
      live.delete(id);
    },
  } as unknown as SandboxClient;
}

export function lifecycle(db: DatabaseSync, caseId: string, input: Json): Staged {
  return {
    async done() {
      const l = input.lease ?? {};
      const events: LedgerEvent[] = input.events ?? [];
      const lease: Lease = {
        runId: l.runId ?? `run-${caseId}`,
        attempt: l.attempt ?? 1,
        allocation: l.allocation ?? "a1",
        generation: l.currentGeneration,
        epoch: l.currentEpoch,
        policyRev: l.policyRev ?? "p1",
        deploymentRev: l.deploymentRev ?? "d1",
        templateId: l.templateId ?? null,
      };
      const now = Date.now();
      db.prepare("INSERT INTO achl_run(scope, run_id, attempt, generation, epoch, lease_owner, lease_expires_at) VALUES (?, ?, ?, ?, ?, 'contract', ?)").run(
        SEED_SCOPE, lease.runId, lease.attempt, lease.generation, lease.epoch, now + 60_000,
      );

      // Teardown first: its confirmed deletion is what the receipt records.
      const sandbox = fakeSandbox(l.deletionConfirmed === false);
      await sandbox.create(lease.runId, new AbortController().signal);
      const oneshot = new OneShot({ db, grants: new GrantStore(), sandbox, store: {} as never, hub: {} as never, checker: {} as never, settings: {} as never, retryMs: 1 });
      // confirmCleanup waits on an unref'd timer; without a ref'd handle a failed teardown drains the loop (exit 13, no reply).
      const keep = setInterval(() => undefined, 1_000);
      let teardown;
      try { teardown = await oneshot.finalizeForContract(lease); } finally { clearInterval(keep); }

      const ledgerOf = (): EventLedger => {
        const ledger = new EventLedger(lease);
        for (const e of events) ledger.accept(e);
        return ledger;
      };
      const killed = l.killBeforeFinalUpload === true;
      const commit = (defer = false) =>
        commitReceipt(db, {
          lease, ledger: ledgerOf(), outcome: killed ? "killed" : "verified", code: killed ? "KILLED" : "OK", firstCode: null,
          projection: input.projection, deletionConfirmed: teardown.deleted, killedBeforeUpload: killed, deferProcessing: defer,
        });

      let result;
      let rescanRecovered = false;
      let sweeperRecovered = false;
      if (l.alreadyCommitted) {
        commit();
        if (l.projectionExpired) expireProjections(db, now + 120_000);
        result = commit(); // the replay
      } else if (l.unprocessedAfterExpiry) {
        expireProjections(db, now + 120_000);
        result = commit();
      } else if (l.crashAfterCommit && l.durableReceiptExists) {
        result = commit(true);
        rescanRecovered = rescanCommitted(db) > 0;
      } else if (l.wakeupDropped && l.outboxPending) {
        result = commit(true);
        sweeperRecovered = sweepOutbox(db) > 0;
      } else {
        result = commit();
      }
      const receipts = (db.prepare("SELECT COUNT(*) AS n FROM achl_receipt WHERE scope = ? AND run_id = ?").get(SEED_SCOPE, lease.runId) as { n: number }).n;
      return {
        ...result,
        rescanRecovered,
        sweeperRecovered,
        grantRevoked: teardown.grantRevoked,
        capacityReservedUntilAbsence: teardown.capacityReservedUntilAbsence,
        stateArchived: teardown.stateArchived,
        userCompletionBlocked: teardown.userCompletionBlocked,
        doubleCount: receipts > 1,
      };
    },
  };
}
