#!/bin/sh
# Runs as the user-namespace "root" (host uid 1000 or 1001) inside a fresh user+network namespace (setpriv --reuid=N unshare -Urn):
#   1. bring loopback up (the checks and the host probe's own positive control need it),
#   2. install a seccomp filter (no_new_privs + SECCOMP_MODE_FILTER, stdlib ctypes only) that forbids creating any further user namespace
#      or touching the mount surface: unshare/setns/mount/pivot_root/umount2/open_tree/move_mount/fsopen/fsconfig/fsmount/fspick/
#      mount_setattr/open_tree_attr, ptrace/process_vm_readv/process_vm_writev/pidfd_getfd/kcmp -> EPERM, clone with CLONE_NEWUSER -> EPERM, clone3 -> ENOSYS (glibc falls back to clone, so threads
#      still work); also EPERM for add_key/request_key/keyctl/perf_event_open/bpf/userfaultfd/io_uring_* (Docker default-profile parity).
#      On x86_64 any syscall nr with the x32 bit (0x40000000) set -> EPERM, so the x32 ABI cannot bypass the compares.
#      Needed because the container is seccomp-unconfined (bootstrap.execd.isolation) and untrusted code could otherwise `unshare -U`
#      again, gain full caps in a nested userns and reach nf_tables/mount. A sysctl write (max_user_namespaces) is not used: Docker
#      mounts /proc/sys read-only and that mount is locked inside a child userns. Unknown arch -> exit 1.
#      The filter is installed by the python process that then exec()s setpriv itself (python is NOT a child): the filter is inherited
#      by setpriv, the check command and everything it spawns. A self-check (unshare(CLONE_NEWUSER) must fail) gates the exec.
#   3. SIGPIPE/SIGXFSZ are reset to SIG_DFL (python ignores them), then setpriv (given `--` before the command) drops every capability and execs the command. The python program is passed with -c (not on stdin) so the check keeps its stdin.
# No other interface exists in this namespace, so execd (127.0.0.1:44772 in the sandbox's own namespace) and the network are unreachable.
# Every step fails closed (exit 1). Absolute paths, cwd / and python -I -S: the caller's cwd holds the untrusted snapshot, so a planted
# socket.py/struct.py must never be importable here (this code still has every capability of the namespace).
# Optional leading flags (agent tool path only; the checker passes none and keeps today's filter and cwd):
#   --keep-cwd     remember the caller's cwd and chdir back to it right before the final exec, after python has done all its work from /.
#   --allow-ptrace ptrace, process_vm_readv/writev and kcmp are NOT denied (the tool namespace has its own PID namespace, so they can only
#                  reach processes of the tool namespace; Yama still limits attach to descendants and every capability is dropped).
#                  pidfd_getfd stays denied.
#   --supervise    the command runs in its own process group under a small supervisor (this python process, before the filter) that has
#                  PR_SET_PDEATHSIG: if the process that started us (nsenter of tool-exec.sh) dies, even by SIGKILL, the whole process
#                  group of the command is SIGKILLed. A normal exit of the command only reaps it: its background jobs survive (the
#                  namespace holder, PID 1, adopts and reaps them).
#   --holder       (no command) become the long-lived PID 1 of the tool PID namespace: loopback up, same filter and caps drop, then a reaper
#                  loop. Writes "ready" to stdout when /proc is the fresh one, then detaches its stdio. Used only by tool-exec.sh.
KEEP=
PTRACE=
SUPERVISE=
HOLDER=
while :; do
  case "${1:-}" in
    --keep-cwd) KEEP=$(pwd -P) || exit 1 ;;
    --allow-ptrace) PTRACE=1 ;;
    --supervise) SUPERVISE=1 ;;
    --holder) HOLDER=1 ;;
    *) break ;;
  esac
  shift
done
NETNS_KEEP_CWD=$KEEP NETNS_PTRACE=$PTRACE NETNS_SUPERVISE=$SUPERVISE NETNS_HOLDER=$HOLDER
export NETNS_KEEP_CWD NETNS_PTRACE NETNS_SUPERVISE NETNS_HOLDER
cd / || exit 1
PY=$(cat <<'PY'
import os, sys, socket, fcntl, struct, ctypes, signal
keep_cwd, ptrace, supervise, holder = (os.environ.pop(k, "") for k in ("NETNS_KEEP_CWD", "NETNS_PTRACE", "NETNS_SUPERVISE", "NETNS_HOLDER"))  # set by this script only; removed so the command never sees them
if bool(sys.argv[1:]) == bool(holder):
    raise SystemExit(1)
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
f = struct.unpack("16sH14x", fcntl.ioctl(s, 0x8913, struct.pack("16sH14x", b"lo", 0)))[1]
fcntl.ioctl(s, 0x8914, struct.pack("16sH14x", b"lo", f | 1))
if os.uname().machine not in ("x86_64", "aarch64"):
    raise SystemExit(1)
# (AUDIT_ARCH, unshare, setns, mount, pivot_root, umount2, clone); the rest are arch-independent.
ARCHS = ((0xC000003E, 272, 308, 165, 155, 166, 56), (0xC00000B7, 97, 268, 40, 41, 39, 220))
GENERIC = (428, 429, 430, 431, 432, 433, 442, 467, 425, 426, 427, 438)  # + io_uring_setup/enter/register (libuv falls back), pidfd_getfd
# Per-arch EPERM set (parity with Docker's default profile): add_key, request_key, keyctl, perf_event_open, bpf, userfaultfd;
# plus the cross-process surface (ptrace, process_vm_readv/writev, kcmp) so a same-uid process outside this sandbox's PID namespace
# can never be poked even on a host where Yama is off (pidfd_getfd is in GENERIC). --allow-ptrace drops that last group (ptrace,
# process_vm_readv/writev, kcmp) from the filter.
EXTRA = {0xC000003E: (248, 249, 250, 298, 321, 323), 0xC00000B7: (217, 218, 219, 241, 280, 282)}
XPROC = {0xC000003E: (101, 310, 311, 312), 0xC00000B7: (117, 270, 271, 272)}
LD, JEQ, JGE, JSET, RET = 0x20, 0x15, 0x35, 0x45, 0x06
prog, labels = [], {}
def ins(c, k, jt=0, jf=0):
    prog.append([c, jt, jf, k])
for n, (arch, *nrs) in enumerate(ARCHS):
    labels["a%d" % n] = len(prog)
    ins(LD, 4)
    ins(JEQ, arch, 0, "a%d" % (n + 1) if n + 1 < len(ARCHS) else "kill")
    ins(LD, 0)
    if arch == 0xC000003E:
        ins(JGE, 0x40000000, "eperm", 0)
    for nr in nrs[:-1] + list(GENERIC) + list(EXTRA[arch]) + ([] if ptrace else list(XPROC[arch])):
        ins(JEQ, nr, "eperm", 0)
    ins(JEQ, 435, "enosys", 0)
    ins(JEQ, nrs[-1], 0, "allow")
    ins(LD, 16)
    ins(JSET, 0x10000000, "eperm", "allow")
for name, k in (("allow", 0x7FFF0000), ("eperm", 0x50001), ("enosys", 0x50026), ("kill", 0x80000000)):
    labels[name] = len(prog)
    ins(RET, k)
raw = b""
for i, (c, jt, jf, k) in enumerate(prog):
    jt = labels[jt] - i - 1 if isinstance(jt, str) else jt
    jf = labels[jf] - i - 1 if isinstance(jf, str) else jf
    raw += struct.pack("HBBI", c, jt, jf, k)
buf = ctypes.create_string_buffer(raw)
libc = ctypes.CDLL(None, use_errno=True)
libc.prctl.argtypes = [ctypes.c_int, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_ulong]
if supervise:
    parent = os.getppid()
    child = os.fork()
    if child:
        try:
            os.setpgid(child, child)  # also done by the child: whoever runs first wins, so killpg below always has a group
        except OSError:
            pass
        def die(*_):
            try:
                os.killpg(child, signal.SIGKILL)
            finally:
                os._exit(137)
        signal.signal(signal.SIGTERM, die)
        if libc.prctl(1, signal.SIGTERM, 0, 0, 0) != 0 or os.getppid() != parent:
            die()  # PR_SET_PDEATHSIG failed or the parent died before it was armed
        while True:
            try:
                st = os.waitpid(child, 0)[1]
                break
            except InterruptedError:
                pass
        signal.signal(signal.SIGTERM, signal.SIG_DFL)
        if os.WIFSIGNALED(st):
            os.kill(os.getpid(), os.WTERMSIG(st))
        os._exit(os.WEXITSTATUS(st))
    os.setpgid(0, 0)
class Fprog(ctypes.Structure):
    _fields_ = [("len", ctypes.c_ushort), ("filter", ctypes.c_void_p)]
fprog = Fprog(len(prog), ctypes.addressof(buf))
if libc.prctl(38, 1, 0, 0, 0) != 0:
    raise SystemExit(1)
if libc.prctl(22, 2, ctypes.addressof(fprog), 0, 0) != 0:
    raise SystemExit(1)
if libc.unshare(0x10000000) != -1:
    raise SystemExit(1)
for sg in (signal.SIGPIPE, signal.SIGXFSZ):  # python ignores these; the ignore would leak into the check
    signal.signal(sg, signal.SIG_DFL)
if keep_cwd:
    os.chdir(keep_cwd)  # failure raises -> non-zero exit, the command never runs in the wrong directory
REAPER = """import os, sys, signal
if os.getpid() != 1 or not os.path.exists("/proc/1/stat"):
    raise SystemExit(1)
signal.pthread_sigmask(signal.SIG_BLOCK, [signal.SIGCHLD])
os.write(1, b"ready\\n")
fd = os.open("/dev/null", os.O_RDWR)
for n in (0, 1, 2):
    os.dup2(fd, n)
while True:
    try:
        while os.waitpid(-1, os.WNOHANG)[0]:
            pass
    except ChildProcessError:
        pass
    signal.sigtimedwait([signal.SIGCHLD], 5)
"""
cmd = ["/usr/bin/python3", "-I", "-S", "-c", REAPER] if holder else sys.argv[1:]
os.execv("/usr/bin/setpriv", ["/usr/bin/setpriv", "--no-new-privs", "--bounding-set=-all", "--inh-caps=-all", "--", *cmd])
PY
) || exit 1
exec /usr/bin/python3 -I -S -c "$PY" "$@"
