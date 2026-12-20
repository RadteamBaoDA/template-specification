# OW4 re-review, fix rounds 2+3 (db87592..c600b9b)

Read-only. Inputs: ow-4-brief.md, ow-4-rereview-r1.md, progress.md ("Ruling OW4 r2", "OW4 fix r2"), ow-4-report.md "Fix round 2"/"Fix round 3", `review-db87592..c600b9b.diff`, worktree `.worktrees/achl-ow4` @ c600b9b. Test suites not re-run.

Own probes (scratch `rr3/`):
- The filter builder was extracted from `netns-exec.sh`, run in `agent-sample-checker:ow4` with the prctl calls removed, and disassembled.
- The real wrapper was mounted read-only and run under `--security-opt seccomp=unconfined --security-opt apparmor=unconfined --cap-add SYS_ADMIN`, as `setpriv --reuid=1000 … unshare -Urn -- /bin/sh netns-exec.sh`.

### BPF program, decoded (45 insns, 360 bytes)

```
 0 LD   4                 arch
 1 JEQ  0xc000003e  ->2 / ->21     x86_64 else next arch
 2 LD   0                 nr
 3 JGE  0x40000000  ->42(EPERM)    x32 guard
 4-16 JEQ 272,308,165,155,166,428,429,430,431,432,433,442,467 ->42(EPERM)
17 JEQ  435  ->43(ENOSYS)          clone3
18 JEQ  56   ->19 / ->41(ALLOW)    clone
19 LD   16                args[0] low word (LE)
20 JSET 0x10000000 ->42(EPERM) / ->41(ALLOW)
21 LD   4
22 JEQ  0xc00000b7  ->23 / ->44(KILL)   aarch64 else kill
23 LD   0
24-36 JEQ 97,268,40,41,39,428..433,442,467 ->42(EPERM)
37 JEQ  435 ->43(ENOSYS)
38 JEQ  220 ->39 / ->41(ALLOW)
39 LD   16
40 JSET 0x10000000 ->42 / ->41
41 RET 0x7fff0000  42 RET 0x00050001  43 RET 0x00050026  44 RET 0x80000000
```

The checks below all hold:
- **Opcodes.** LD|W|ABS is 0x20, JEQ 0x15, JGE 0x35, JSET 0x45 and RET 0x06.
- **Jump offsets.** Every offset is relative and forward, and every one is ≤ 38, which fits the u8 field.
- **`seccomp_data` offsets.** `nr` is read at 0, `arch` at 4 and the low word of `args[0]` at 16 (little-endian).
- **Encoding.** `struct.pack("HBBI")` gives 8 bytes per instruction, the `sock_filter` layout. `Fprog` is `{c_ushort; c_void_p}`, which matches `sock_fprog` with its natural padding.
- **Syscall numbers.**
  - x86_64: unshare 272, setns 308, mount 165, pivot_root 155, umount2 166, clone 56.
  - aarch64: 97, 268, 40, 41, 39 and clone 220.
  - Generic: open_tree 428, move_mount 429, fsopen 430, fsconfig 431, fsmount 432, fspick 433, clone3 435, mount_setattr 442, open_tree_attr 467.
- **Compat ABIs are killed.** i386 (`int 0x80` from a 64-bit process, 0x40000003), arm32 (0x40000028) and aarch64be all reach insn 44. An unknown arch is killed in the filter, and the python step itself also exits 1 before installing anything.
- **Return values.** ALLOW is 0x7fff0000, ERRNO|EPERM 0x50001, ERRNO|ENOSYS 0x50026 and KILL_PROCESS 0x80000000. On a pre-4.14 kernel, KILL_PROCESS masks to KILL_THREAD, so it still kills.

### Finding verdicts

- **N-1 (Important, `/proc/sys` read-only → every run unavailable): ADDRESSED.**
  - The `max_user_namespaces` write is gone, and the static test pins that it does not come back.
  - The seccomp filter replaces it. Since round 3 the filter is installed in the process that `os.execv`s `setpriv`.
  - Probe evidence:
    - `CapEff 0`, `NoNewPrivs 1` and `Seccomp 2` inside the wrapper.
    - Nested `unshare -U` and `unshare -n` both fail with EPERM.
    - Positive control: the same chain without the wrapper gives `nested_without_filter=0`.
    - The controller's smoke shows threads, a worker, stdin and lo all working.
- **Controller CRITICAL (filter installed in a python child that exits): ADDRESSED.**
  - `exec /usr/bin/python3 -I -S -c "$PY" "$@"` → `os.execv("/usr/bin/setpriv", …)` keeps one pid chain.
  - The filter, NNP and the fds 0/1/2 are inherited.
  - The ctypes socket is non-inheritable under PEP 446, so it closes on exec.
  - The program travels in `-c`, so stdin is untouched. `-c` also ends option parsing, so `"$@"` cannot be parsed as python options.
  - The self-check `libc.unshare(CLONE_NEWUSER) != -1 → exit 1` gates the exec.
  - Every python exception exits 1, so every failure path fails closed.
- **Automated HIGH (x32 ABI bypass): ADDRESSED.** Insn 3, `JGE 0x40000000 → EPERM`, comes right after the x86_64 arch match and before every number compare.
- **N-2 (Minor, D1 false PASS): ADDRESSED.**
  - `checker-live.ts` D1 requires the `inside` marker.
  - The exit code of `echo inside; unshare -U true && echo nested_ok` is unshare's.
  - D3 (node worker) and D3b (python thread) are added.
- **N-3 (Minor, stale "root-owned /achl" comments): ADDRESSED.** Both comments are fixed: `sandbox.ts:280` and `achl-bridge.py:18`.
- **m-2 (Minor, `seedLocal` route filter and name-only match): ADDRESSED.**
  - The filter now covers `live-qualified|mocked|mocked_ok`.
  - The double is matched by name AND `baseUrl === url`. This holds on ow4, because `requireUrl` stores the value verbatim.
  - The imposter test is present.
  - See out-of-scope merge note 2.
- **m-3 (Minor, untested paths): ADDRESSED.**
  - The `main --local` editor-role refusal is tested: exit 1, no fetch.
  - The `buildSteps`/`pricedRoutes` pin is tested: pinned to p2, it throws and never falls back to p1.
  - `scanSpawn` was extracted from `runScan`, and its behaviour is identical to the inline code it replaces. The test covers wrapped, unwrapped-root and non-root.

Nothing a legitimate check needs is denied:
- glibc's pthread_create and posix_spawn try clone3, get ENOSYS and fall back to clone. Node workers use that path.
- fork/vfork are not affected.
- Nothing in `Dockerfile.checker` needs userns or mount (no chromium/puppeteer).

### New issues in the fix diff

- **N-4 (Minor): python's ignored signals leak into the check process.**
  - CPython sets SIGPIPE and SIGXFSZ to SIG_IGN at startup. `os.execv` does not restore them, and SIG_IGN survives execve.
  - Probe inside the wrapper: `SigIgn: 0000000001001000` (bits 13 and 25). `yes | head -1` prints `yes: standard output: Broken pipe`.
  - Practical impact is small:
    - The runner is node, which ignores SIGPIPE itself, and libuv resets dispositions in the children it spawns.
    - The scan is python, which does the same.
    - Still affected: a direct `sh -c` (D0–D3 probes, owner commands) and its whole subtree.
  - Fix, before `os.execv`: `import signal; signal.signal(signal.SIGPIPE, signal.SIG_DFL); signal.signal(signal.SIGXFSZ, signal.SIG_DFL)`.
- **Nit:**
  - `setpriv` parses a first command word that starts with `-` as an option. It fails closed (exit 1), and every caller passes an absolute path. A `--` before `*sys.argv[1:]` would make that explicit.
  - `cat` is the only PATH-resolved tool before the drop. PATH comes from the trusted parent, and cwd is `/`.

No Critical or Important issues.

### Out-of-scope observations

1. The unconfined container also gives the untrusted code syscalls that Docker's default profile blocks: `keyctl`/`add_key`/`request_key`, `bpf`, `perf_event_open`, `userfaultfd`, `io_uring_setup/enter/register` and `personality`. That is kernel attack surface, not a namespace escape, and the ruling scoped the filter to userns and mount. Adding those numbers to the same EPERM list costs about one line per arch tuple, if the owner wants parity with docker-default.
2. Merge hotspot with ow7: Ruling OW7 r1 makes the server store a *normalized* provider URL. `seedLocal` matches `p.baseUrl === url` exactly. If `ACHL_LOCAL_PROVIDER_URL` is not already in normalized form (for example a trailing `/` or an upper-case host), a re-run no longer finds its own double, counts the double's own route as "real" and refuses. Compare `new URL(x).href` on both sides, or the server's normalizer, when merging.
3. The report's vitest run needed `--pool=vmThreads` (the default pool gives "failed to find the current suite"). This is environmental and not re-checked here.

### Verdict

All findings addressed: N-1, N-2, N-3, m-2, m-3, the controller's CRITICAL and the automated HIGH (x32). The filter is byte-correct for x86_64 and aarch64, compat ABIs are killed, and the probe shows it effective. One new Minor (N-4, ignored-signal leak, a two-line fix) plus nits.

**Round verdict: clean.** N-4 is optional and can ride with the next touch of `netns-exec.sh`.
