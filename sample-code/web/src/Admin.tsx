import { useCallback, useEffect, useState, type FormEvent } from "react";
import {
  ApiError,
  adminApprove,
  adminAudit,
  adminCells,
  adminProfile,
  adminFixtureApprove,
  adminFixtureRevoke,
  adminFixtures,
  adminPause,
  adminRelease,
  adminReleaseFile,
  adminRollback,
  adminSetBudget,
  adminSetRole,
  listTemplates,
  type AdminAuditRow,
  type AdminCell,
  type AdminFixture,
  type AdminRelease,
} from "./api";

// AR-1: this view shows ids, digests, enums and numbers only. No prompt, file content or error text. Errors show their code.
const errorCode = (err: unknown): string => (err instanceof ApiError ? err.message : "request_failed");

/** Probes the ACHL user routes: null when ACHL answers, else the error code it gave (achl_disabled, unauthorized, ...). */
export async function probeAchl(): Promise<string | null> {
  return listTemplates().then(() => null, (err) => errorCode(err));
}

/** Banner for a failed probe: only achl_disabled says ACHL is off; any other failure keeps its code. */
export const achlOffNotice = (code: string): string =>
  code === "achl_disabled" ? "ACHL is disabled: this view is read-only." : `ACHL state unknown (${code}): this view is read-only.`;
const pct = (rate: number | null): string => (rate === null ? "—" : `${(rate * 100).toFixed(1)}%`);
const when = (ms: number | null): string => (ms === null ? "—" : new Date(ms).toISOString());

/** Read-only until the probe says ACHL is on: null (probe pending) and false (disabled or unreachable) both lock the controls. */
export const isReadOnly = (achlOn: boolean | null): boolean => achlOn !== true;

function ProfileBadge({ profile }: { profile: string }) {
  return <span className="badge profile" title="Threshold profile of this decision">{profile}</span>;
}

export function Admin() {
  const [cells, setCells] = useState<AdminCell[]>([]);
  const [fixtures, setFixtures] = useState<AdminFixture[]>([]);
  const [audit, setAudit] = useState<AdminAuditRow[]>([]);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [digest, setDigest] = useState("");
  const [release, setRelease] = useState<AdminRelease | null>(null);
  const [role, setRole] = useState<"editor" | "selector">("editor");
  const [roleProvider, setRoleProvider] = useState("");
  const [budget, setBudget] = useState("");
  const [fileId, setFileId] = useState("");
  // ACHL off (boot flag or emergency switch): the user routes answer 503 achl_disabled, so the view is read-only.
  // null until the probe settles; the controls start locked rather than assumed live.
  const [achlOn, setAchlOn] = useState<boolean | null>(null);
  const [achlCode, setAchlCode] = useState<string | null>(null);
  const [profile, setProfile] = useState<string | null>(null);
  const readOnly = isReadOnly(achlOn);

  const reload = useCallback(async () => {
    try {
      const [c, f, a] = await Promise.all([adminCells(), adminFixtures(), adminAudit(100)]);
      setCells(c);
      setFixtures(f);
      setAudit(a);
      setLoadError(null);
    } catch (err) {
      setLoadError(`Could not load: ${errorCode(err)}`);
    }
    setProfile(await adminProfile().then((p) => p.profile, () => null));
    const code = await probeAchl();
    setAchlCode(code);
    setAchlOn(code === null);
  }, []);

  useEffect(() => {
    void reload();
  }, [reload]);

  // Every decision reports its outcome by code, then reloads so the view shows the new state.
  async function act(label: string, fn: () => Promise<unknown>) {
    setNotice(null);
    try {
      await fn();
      setNotice(`${label}: done`);
    } catch (err) {
      setNotice(`${label}: refused (${errorCode(err)})`);
    }
    await reload();
  }

  const badge = profile ? <ProfileBadge profile={profile} /> : null;

  async function loadRelease(e: FormEvent) {
    e.preventDefault();
    setNotice(null);
    try {
      setRelease(await adminRelease(digest.trim()));
    } catch (err) {
      setRelease(null);
      setNotice(`Release: refused (${errorCode(err)})`);
    }
  }

  return (
    <main className="admin">
      <h2>ACHL admin</h2>
      {profile && <p>Active threshold profile: {badge}</p>}
      {loadError && <p role="alert">{loadError}</p>}
      {notice && <p role="status">{notice}</p>}
      {achlOn === false && <p role="status">{achlOffNotice(achlCode ?? "request_failed")}</p>}
      <section aria-label="Release detail">
        <h3>Release</h3>
        <form onSubmit={(e) => void loadRelease(e)}>
          <label>
            Digest
            <input value={digest} onChange={(e) => setDigest(e.target.value)} />
          </label>
          <button type="submit" disabled={digest.trim().length === 0}>Load release</button>
        </form>
        {release && (
          <div>
            <dl>
              <dt>Digest</dt>
              <dd><code>{release.digest}</code></dd>
              <dt>Cell</dt>
              <dd><code>{release.cell}</code></dd>
              <dt>Status</dt>
              <dd>{release.status}</dd>
              <dt>Risk class</dt>
              <dd>{release.riskClass}</dd>
              <dt>Parent</dt>
              <dd>{release.parent ?? "—"}</dd>
              <dt>Items</dt>
              <dd>{release.itemIds.length}</dd>
              <dt>Created</dt>
              <dd>{when(release.createdAt)}</dd>
            </dl>
            <button
              type="button"
              disabled={readOnly || !cells.some((c) => c.cell === release.cell)}
              onClick={() => {
                const cell = cells.find((c) => c.cell === release.cell);
                if (cell) void act("Approve", () => adminApprove(release.digest, cell.deployment.revision));
              }}
            >
              Approve to canary
            </button>
            {badge}
          </div>
        )}
      </section>


      {/* A disabled fieldset disables every control inside it, so nothing can be sent while ACHL is off. */}
      <fieldset disabled={readOnly} style={{ border: 0, padding: 0, margin: 0, minWidth: 0 }}>

      <section aria-label="Cells">
        <h3>Cells</h3>
        <table>
          <thead>
            <tr>
              <th>Cell</th>
              <th>Canary</th>
              <th>Revision</th>
              <th>Stable</th>
              <th>Candidate</th>
              <th>Candidate rate</th>
              <th>Stable rate</th>
              <th>Flags</th>
              <th>Decisions</th>
            </tr>
          </thead>
          <tbody>
            {cells.map((c) => (
              <tr key={c.cell}>
                <td><code>{c.cell}</code></td>
                <td>{c.deployment.percent}%</td>
                <td>{c.deployment.revision}</td>
                <td><code title={c.deployment.stable ?? ""}>{c.deployment.stable?.slice(0, 12) ?? "–"}</code></td>
                <td><code title={c.deployment.candidate ?? ""}>{c.deployment.candidate?.slice(0, 12) ?? "–"}</code></td>
                <td>{pct(c.rates.candidate)}</td>
                <td>{pct(c.rates.stable)}</td>
                <td>
                  {(c.runsByOrigin?.synthetic_traffic ?? 0) > 0 && <span className="badge">synthetic traffic: {c.runsByOrigin?.synthetic_traffic} runs</span>}
                  {c.flags.needs_fixture && <span className="badge">needs fixture</span>}
                  {c.flags.feedback_down_high && <span className="badge">checker may be missing a check: add a fixture</span>}
                </td>
                <td>
                  <button type="button" onClick={() => void act("Pause", () => adminPause(c.cell, c.deployment.revision))}>
                    Pause canary
                  </button>
                  <button type="button" onClick={() => void act("Rollback", () => adminRollback(c.cell, c.deployment.revision))}>
                    Roll back
                  </button>
                  <ProfileBadge profile={c.deployment.profile} />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </section>

      <section aria-label="Fixtures">
        <h3>Fixtures</h3>
        <table>
          <thead>
            <tr>
              <th>Fixture</th>
              <th>Family</th>
              <th>Split</th>
              <th>Status</th>
              <th>Origin</th>
              <th>Decisions</th>
            </tr>
          </thead>
          <tbody>
            {fixtures.map((f) => (
              <tr key={f.id}>
                <td><code>{f.id}</code></td>
                <td>{f.family}</td>
                <td>{f.split}</td>
                <td>{f.status}</td>
                <td>{f.origin}</td>
                <td>
                  <button type="button" onClick={() => void act("Approve fixture", () => adminFixtureApprove(f.id))}>Approve</button>
                  <button type="button" onClick={() => void act("Revoke fixture", () => adminFixtureRevoke(f.id))}>Revoke</button>
                  {badge}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </section>

      <section aria-label="Roles and budget">
        <h3>Roles and budget</h3>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void act("Role", () => adminSetRole(role, roleProvider.trim()));
          }}
        >
          <label>
            Role
            <select value={role} onChange={(e) => setRole(e.target.value as "editor" | "selector")}>
              <option value="editor">editor</option>
            </select>
          </label>
          <label>
            Provider id
            <input value={roleProvider} onChange={(e) => setRoleProvider(e.target.value)} />
          </label>
          <button type="submit" disabled={roleProvider.trim().length === 0}>Save role</button>
          {badge}
        </form>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void act("Budget", () => adminSetBudget(Number(budget)));
          }}
        >
          <label>
            Limit (USD)
            <input inputMode="decimal" value={budget} onChange={(e) => setBudget(e.target.value)} />
          </label>
          <button type="submit" disabled={budget.trim() === "" || !Number.isFinite(Number(budget))}>Save budget</button>
          {badge}
        </form>
      </section>

      <section aria-label="Blocked file release">
        <h3>Release a blocked file</h3>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void act("File release", () => adminReleaseFile(fileId.trim()));
          }}
        >
          <label>
            File id
            <input value={fileId} onChange={(e) => setFileId(e.target.value)} />
          </label>
          <button type="submit" disabled={fileId.trim().length === 0}>Release file</button>
          {badge}
        </form>
      </section>

      <section aria-label="Audit">
        <h3>Audit</h3>
        <table>
          <thead>
            <tr>
              <th>Id</th>
              <th>Time</th>
              <th>Actor</th>
              <th>Reasons</th>
              <th>Digests</th>
              <th>Revision</th>
            </tr>
          </thead>
          <tbody>
            {audit.map((r) => (
              <tr key={r.id}>
                <td>{r.id}</td>
                <td>{when(r.created_at)}</td>
                <td>{r.actor}</td>
                <td>{(r.reasons ?? []).join(", ")}</td>
                <td>{(r.digests ?? []).join(", ")}</td>
                <td>{r.revision ?? "—"}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </section>
      </fieldset>
    </main>
  );
}
