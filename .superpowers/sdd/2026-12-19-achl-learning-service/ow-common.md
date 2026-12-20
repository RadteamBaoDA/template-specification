# Owner wave — common rules (read first)

Context: ACHL learning service in `sample-code/` is complete on branch `feat/achl-learning-service` (bcdfc41). The owner
asked to resolve 8 open points "with the best solution, so the e2e tests run". You do ONE slice of that wave in your own
worktree/branch. Other agents work in parallel on other slices in other worktrees — stay inside your file scope.

Authorities: spec `specification/lightweight-agent/2026-12-19-automatic-continuous-harness-learning-design.en.md`
(SPEC-ACHL-001, normative), design `docs/superpowers/specs/2026-12-19-achl-learning-service-design.md`.
Review findings referenced as N-x / O-x: `.superpowers/sdd/2026-12-19-achl-learning-service/final-rereview.md` in
`D:/Project/AIProject/template-specification/.worktrees/achl` (read the section for your items only).

Hard rules
- Never use bare `git stash`. Never push. Never touch `main` or other worktrees. Commit on your branch only.
- Do not dispatch subagents.
- AR-1: no user content or hashes of it in any learning store, reply or log.
- `harness2/` (repo root) stays unmodified. Reference clones are read-only.
- `rust-lightweight-agent/`: only OW1 may edit, and only the files named in its brief.
- Test-first: write the failing test, see it fail, then fix. Keep diffs minimal; no speculative abstractions.
- Commit message style: `fix(achl): ...` / `feat(achl): ...`, ending with
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

Setup in your worktree (once): `cd sample-code && npm ci` (add `cd web && npm ci` only if you touch web/ or run e2e).
Verification (run what your slice touches, all must pass before you report):
- `cd sample-code && npx vitest run` (expect 678+ passing) and `npx tsc --noEmit`
- learner: from `sample-code`: `PYTHONPATH="learner;D:/Project/AIProject/template-specification/harness2" python -m pytest learner/tests -q --ignore=learner/tests/test_h2_demo.py`
- web: `cd sample-code/web && npx vitest run`
Do not run two vitest processes in the same tree at once (corrupts the cache).

Report: write the full report to the report path given in your dispatch (what changed, per item: FIXED / PARTIAL / NOT
DONE with reason, test evidence with counts, any ruling you made as `Ruling: <what> — <why> — <cost if wrong>`).
Return only: status (DONE / DONE_WITH_CONCERNS / BLOCKED), commit SHAs, one-line test summary, concerns.
