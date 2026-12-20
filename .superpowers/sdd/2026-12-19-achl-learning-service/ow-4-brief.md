# OW4 — live e2e on local OpenSandbox + checker isolation + runnable live loop (owner points 7, 8, N-9). Worktree `.worktrees/achl-ow4`, branch `achl/ow4`.

Goal (owner's words): "best solution for running e2e test". Make the live end-to-end path actually run on this machine.
You own docker (Docker Desktop 29 is running; images exist: `opensandbox/server:release-1.3.1`,
`opensandbox/execd:release-1.3.1`, `agent-sample-*:local`, `agent-sample-checker:local`, `achl-learner:local`, ...).
Clean up every container/network you start; never `docker system prune`, never remove images you did not build.

File scope: `sample-code/scripts/{e2e,achl-live-loop,achl-lib,preflight}.ts`, `sample-code/deploy/*` (compose,
opensandbox.toml, Dockerfiles, checker probe in run-checks.mjs only for the execd mitigation), `sample-code/tests/*`
scripted provider/bridge helpers, `sample-code/README.md`, `sample-code/docs/achl-ac-map.md` (N-9 counts),
`sample-code/web/e2e/*`. Do NOT edit `rust-lightweight-agent/`. If the Rust agent image must be rebuilt, build from the
main checkout working tree `D:/Project/AIProject/template-specification/rust-lightweight-agent` (it compiles; the
branch base does not) into a NEW tag (e.g. `agent-sample-rust:ow4`) — do not overwrite existing tags.

1. Default e2e: `cd sample-code && npm run e2e` (test doubles) must pass, including web/e2e/achl.spec.ts. Record counts.
2. Live sandbox e2e: bring up OpenSandbox locally (compose in deploy/, opensandbox.toml), run
   `npm run e2e -- --live-sandbox`; fix whatever blocks it in our scope. Record the evidence output.
3. Owner point 7: in a live checker sandbox, verify whether execd (127.0.0.1:44772 or its real port) is reachable from
   uid 1000. If reachable: implement the strongest mitigation that works with the local runtime — prefer running the
   uid-1000 checks-runner in a separate network namespace (`unshare -n` from the root run-checks.mjs if the sandbox has
   the capability), else iptables owner-match REJECT for uid 1000 on lo, else request the capability via OpenSandbox
   sandbox creation options; keep the existing fail-closed probe. Prove with a positive control (probe blocked after,
   reachable before). If none are possible locally, document exactly why and keep fail-closed.
4. Owner point 8 (Q-1): make `npm run achl:live` runnable locally with defaults instead of "blocked on Q-1": a
   `--local` mode that seeds the scripted local provider as the qualified, PRICED route (N-9b precondition: sole route
   must have a price), assigns the editor role, sets a small learning budget, starts the learner (compose profile
   `learn`) and runs every step against live OpenSandbox. The scripted provider must produce deterministic responses
   good enough for solver, editor (plain-mode Rust agent edits skill text) and judge steps. Without `--local` and without
   Q-1 settings it still exits 2 "blocked on Q-1". Run it; record PASS/FAIL per step.
5. N-9a: update counts in docs/achl-ac-map.md to the real numbers you measure.
Report every command you ran with its result. If a live step cannot pass for an environmental reason, say exactly which
and why — never report a pass you did not see.
