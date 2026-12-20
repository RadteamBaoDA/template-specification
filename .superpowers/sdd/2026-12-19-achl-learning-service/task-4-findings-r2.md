# Task 4 — fix round 2 findings (FIX_BASE 56dd525)

## Important (new breakage in fix diff)
N-1 `releases.ts:486-492` seed cell identity placeholders (`achl-image:1`, profile `production`, policy `default-policy`) do not match runtime: `Settings.achlImage` default is `agent-sample-achl:local` (app/config.ts:160). A cell key built from settings will not equal any seeded cell → every fresh-install run gets NO_AUTHORIZED_RELEASE. Fix: `seedCellIdentity`/`seedBaselineReleases` take `{image, profile, policy}` (image from `Settings.achlImage`; profile/policy from the same source the route binding uses — read app/achl/model-roles.ts / routes-policy.ts and packages.ts RouteBinding to use the real values; if none exists, export one constant pair used by both the seed and the route binding). Tests pass the same values and assert a settings-built cell key resolves.

## Promoted out-of-scope (RULING: security — risk-gate bypass; closes the one remaining R0–R2 authority-expansion path)
G-1 Gate is relative to a caller-chosen parent and ignores the draft's cell. Fix in `diffReleases`/`createRelease`:
  - load the parent by `child.parent` from the DB (`getRelease`); the passed parent must equal it;
  - require `child.cell === parent.cell` and `parent.digest === achl_deployment.stable_digest` for that cell (else push `identity_change`/UNKNOWN);
  - check `manifestMismatch(child.manifest, getCellIdentity(child.cell))` (else R3/UNKNOWN).
  - stable/canary arms in `resolve.ts:37-47` also reject a release whose manifest mismatches the cell identity.
  Tests: reviewer probe C (cell move + skill switch) → UNKNOWN/R3; child classified against a held/rejected wider parent → UNKNOWN.
G-2 Classified manifest not bound to the launching package. Fix: `createRelease` reads the manifest from `data/packages/<digest>/manifest.json` (or recomputes the digest from `draft.manifest` bytes and requires equality with the package digest), and verifies each package item's sha256 equals the catalog row's sha256. Mismatch → throw. Test.

## Promoted minors (cheap)
m-1 manifest role field must reference an item of the same kind (`items.get(id).kind === field`), else UNKNOWN (releases.ts:164-167).
m-2 `registerCell` asserts `cellKey(identity) === cell`.
m-3 `authorizeGeneral` looks up the template by the cell's template id, not by family.
m-4 own `"__proto__"` key in manifest → treat as unclassified (UNKNOWN); iterate with Object.keys + Object.hasOwn.
