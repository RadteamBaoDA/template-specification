#!/bin/sh
# Runs as the user-namespace "root" (host uid 1000 or 1001) inside a fresh user+network namespace (setpriv --reuid=N unshare -Urn):
#   1. bring loopback up (the checks and the host probe's own positive control need it),
#   2. install a seccomp filter (no_new_privs + SECCOMP_MODE_FILTER, stdlib ctypes only) that forbids creating any further user namespace
#      or touching the mount surface: unshare/setns/mount/pivot_root/umount2/open_tree/move_mount/fsopen/fsmount -> EPERM, clone with
#      CLONE_NEWUSER -> EPERM, clone3 -> ENOSYS (glibc falls back to clone, so threads still work). Needed because the container is
#      seccomp-unconfined (bootstrap.execd.isolation) and untrusted code could otherwise `unshare -U` again, gain full caps in a nested
#      userns and reach nf_tables/mount. A sysctl write (max_user_namespaces) is not used: Docker mounts /proc/sys read-only and that
#      mount is locked inside a child userns. The filter is inherited across the exec below and by every check. Unknown arch -> exit 1.
#   3. drop every capability and exec the command.
# No other interface exists in this namespace, so execd (127.0.0.1:44772 in the sandbox's own namespace) and the network are unreachable.
# Every step fails closed (exit 1). Absolute paths, cwd / and python -I -S: the caller's cwd holds the untrusted snapshot, so a planted
# socket.py/struct.py must never be importable here (this code still has every capability of the namespace).
cd / || exit 1
/usr/bin/python3 -I -S - <<'PY' || exit 1
import os, socket, fcntl, struct, ctypes
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
f = struct.unpack("16sH14x", fcntl.ioctl(s, 0x8913, struct.pack("16sH14x", b"lo", 0)))[1]
fcntl.ioctl(s, 0x8914, struct.pack("16sH14x", b"lo", f | 1))
if os.uname().machine not in ("x86_64", "aarch64"):
    raise SystemExit(1)
# (AUDIT_ARCH, unshare, setns, mount, pivot_root, umount2, clone); clone3/open_tree/move_mount/fsopen/fsmount are arch-independent.
ARCHS = ((0xC000003E, 272, 308, 165, 155, 166, 56), (0xC00000B7, 97, 268, 40, 41, 39, 220))
GENERIC = (428, 429, 430, 432)
LD, JEQ, JSET, RET = 0x20, 0x15, 0x45, 0x06
prog, labels = [], {}
def ins(c, k, jt=0, jf=0):
    prog.append([c, jt, jf, k])
for n, (arch, *nrs) in enumerate(ARCHS):
    labels["a%d" % n] = len(prog)
    ins(LD, 4)
    ins(JEQ, arch, 0, "a%d" % (n + 1) if n + 1 < len(ARCHS) else "kill")
    ins(LD, 0)
    for nr in nrs[:-1] + list(GENERIC):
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
class Fprog(ctypes.Structure):
    _fields_ = [("len", ctypes.c_ushort), ("filter", ctypes.c_void_p)]
libc = ctypes.CDLL(None, use_errno=True)
if libc.prctl(38, 1, 0, 0, 0) != 0:
    raise SystemExit(1)
if libc.prctl(22, 2, ctypes.byref(Fprog(len(prog), ctypes.addressof(buf))), 0, 0) != 0:
    raise SystemExit(1)
PY
exec /usr/bin/setpriv --no-new-privs --bounding-set=-all --inh-caps=-all "$@"
