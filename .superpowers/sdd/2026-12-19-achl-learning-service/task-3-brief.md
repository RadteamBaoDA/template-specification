### Task 3: Package and assignment builder that the Rust `load_launch` accepts

**Files:**
- Create: `app/achl/packages.ts`, `tests/achl/packages.test.ts`

**Interfaces:**
- Consumes: catalog rows (Task 2), `Settings.dataDir`.
- Produces:
  - `interface CatalogEntry {id; kind: "prompt"|"skill"|"lesson"|"reference"; path; bytes: number; sha256; profile?; language?; triggers?: string[]}`. JSON keys are exactly these; there is no rename.
  - `interface PackageManifest {schema: 1; release; family; profile; image; policy; prompt; skill; lesson?; active: string[]; deferred: string[]; checks: string[]; limits: {turns; repairs; delegates: 0; toolCalls?}}`.
  - `buildPackage(dataDir, input: {release; family; profile; image; policy; promptId; skillId; lessonId?; active; deferred; checks; limits; items: Array<{id; kind; text; profile?; language?; triggers?}>}): {digest: string; dir: string; entries: CatalogEntry[]}`.
    - The package is written to `data/packages/<digest>/` with `manifest.json` and `items/<sha256>.md`.
    - `digest` is the sha256 hex of the exact `manifest.json` bytes.
    - The function is idempotent, and it rejects forbidden extensions, `#!` and anything over the size limits.
  - `buildAssignment(input: {binding; expiresAt: number /* unix secs */; packageDigest; entries; contract: TaskContract; route: RouteBinding; allowedTools: string[]; limits: {maxTurns; maxRepairs: 0|1; maxDelegates: 0; maxToolCalls?}; family; profile; image; policy}): string`. It returns camelCase JSON with `schema: 1` and `maxPackageBytes: 4194304`, and is ≤ 256 KiB.
  - `TaskContract {templateId; family; language; constraints; outputContract; requiredChecks; sourceHandles}`.
  - `RouteBinding` uses the [R] field names:
    - `profileId`, `provider`, `modelId`, `reportedRevision`, `gatewayDeployment`.
    - `proxyUrl` (the sandbox-reachable proxy `/v1`) and `protocolAdapter: "openai-completions"`.
    - `region`, `language`, `policy`, `contextWindow`, `maxTokens`.
    - `localOnly`, and `scopedGrantEnv: "ACHL_GRANT"`.

- [ ] **Step 1: Write the failing tests**

```ts
it("digest is sha256 of manifest bytes and rebuild is byte-identical", () => {});
it("rejects .py, .mjs and shebang items", () => {});
it("manifest checks ⊇ contract.requiredChecks and active ∩ deferred = ∅", () => {});
const bin = join(repoRoot, "rust-lightweight-agent/target/debug/rust-lightweight-agent" + (process.platform === "win32" ? ".exe" : ""));
it.skipIf(!existsSync(bin))("Rust load_launch accepts the package", async () => {
  // spawn bin ["run","--rpc","--achl-assignment",file,"--achl-package",dir] with env {ACHL_GRANT:"x", PATH}
  // write {"id":"s1","type":"get_state"} then close stdin; expect a get_state response with achlMetrics and exit 0, no launch error code on stderr
});
it.skipIf(!existsSync(bin))("Rust rejects a tampered item", async () => { /* flip one byte → non-zero exit, stderr has a digest error code */ });
```

- [ ] **Step 2: Run** `npx vitest run tests/achl/packages.test.ts`. Expected: FAIL. If the binary is missing, build it with `cargo build` inside `rust-lightweight-agent/`. The build only writes to `target/`, which is gitignored.
- [ ] **Step 3: Implement** with `node:crypto` and `node:fs`. Do not reimplement Rust validation beyond the listed rejects.
- [ ] **Step 4: Run** the tests. Expected: PASS, with the Rust tests not skipped.
- [ ] **Step 5: Commit** `feat(achl): build content-addressed packages and Rust-valid assignments`.

