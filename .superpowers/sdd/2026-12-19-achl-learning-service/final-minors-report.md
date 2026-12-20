# Final minors
A: netns-exec.sh resets SIGPIPE/SIGXFSZ to SIG_DFL, `--` before setpriv argv, EPERM for add_key/request_key/keyctl/perf_event_open/bpf/userfaultfd (per-arch) and io_uring 425-427; pin test updated. Numbers from kernel tables (image has no headers).
Smoke: thread ok rc0; nested rc1 (EPERM); worker 0 + fs ok; hi; keyctl -1 errno 1, bpf -1 errno 1; SigIgn 0, CapEff 0, NoNewPrivs 1, Seccomp 2.
B: checks.mjs shared root inert element (parentElement null), junit file decode inverse order, comments stripped; 3 new tests (48 pass).
C: seedLocal compares normalizeBaseUrl (exported from app/env-models.ts) on both sides; new test.
Suites: checks 48, sample-code vitest 789, learner 83, web 30; tsc clean.
