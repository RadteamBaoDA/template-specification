# Task 7 — fix round 2 findings (FIX_BASE 9222635)

RULING: round-1 findings all addressed. These are hardening items from the re-review (out-of-scope observations + fix-diff minors) promoted into round 2 because they are unearned-pass / root paths in the layer this task owns. Pinned checks.mjs stays UNMODIFIED (owner open points recorded separately).

H-1 execd reachability: OpenSandbox in-sandbox execd (127.0.0.1:44772; SDK sends secureAccess:false by default, index.js:649) may accept loopback requests from uid 1000 → root commands → forged verdict. Fix: the checker probe always includes `127.0.0.1:44772` (plus configured probeTargets) as must-be-unreachable FROM uid 1000; if reachable → fail closed. If the SDK offers secure access/auth for execd, enable it and say so. Test with fake SDK.
H-2 SIGUSR1 inspector on the runner: spawn checks-runner with `--disable-sigusr1` (verify the image's Node 22.x supports it — added in 22.14; if not, pin a base image that does and record it) and also `--no-inspect`-equivalent hardening if available. Test asserts the spawn args.
H-3 Scan runs as root over untrusted files: run scan.py as a separate unprivileged uid (e.g. 1001, no write access to /check except a private tmp, no access to the runner) — root reads its stdout. Keep scan before untrusted code. Test asserts uid/args.
H-4 Timeouts must fit: host total 120 s covers create + readiness + probe + writes + run. Set scan ≤ 20 s and runner ≤ 30 s (and readiness/probe budgets) so worst case fits inside 120 s with margin; document the budget in a comment. Test asserts constants.
H-5 Probe targets: validate each target in the constructor with the existing `splitHostPort` (host and port required; reject malformed/empty → throw). Add a positive control so a missing `timeout`/nc tool cannot report "blocked" (e.g. the probe script first proves its connect mechanism works against a listener it starts itself on loopback, or checks the tool exists; fail closed otherwise).
H-6 Runner result read on stdout `close` (not `exit` + setImmediate); a spawn `error` without `exit` resolves immediately as unavailable.
H-7 `SCAN_FAILED` returned as a fresh/frozen object.
