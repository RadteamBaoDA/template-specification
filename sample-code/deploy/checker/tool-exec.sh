#!/bin/sh
# Agent tool wrapper (wss-serve --client-wrapper "/bin/sh /opt/sandbox/tool-exec.sh"): `tool-exec.sh <program> <args...>`.
# All tool commands of one sandbox share ONE long-lived namespace set (user + net + PID + mount), so a server started by one call is
# reachable from the next, a call may leave background jobs behind, and ptrace works inside it. Per call:
#   1. take a lock (/tmp/.toolns-<uid>/lock), find the holder through /tmp/.toolns-<uid>/holder.pid, start one if absent or refused;
#      the holder is `unshare -Urnpf --kill-child --mount-proc -- /bin/sh netns-exec.sh --holder` in its own session: PID 1 of the tool PID
#      namespace, same seccomp filter and no capabilities as every tool, reaps every orphan, never exits on its own;
#   2. verify the target (the pidfile is UNTRUSTED: tools run as namespace-root of the same uid and can write it): owned by our uid and its
#      user, net, PID and mount namespaces all differ from ours. Any uid-1000 process outside the tool namespace (wss-serve, execd, the
#      provisioning shell, this wrapper) shares our namespaces and is therefore refused. The namespace files are opened and compared
#      by file descriptor and nsenter enters through those same descriptors, so the target cannot change between check and use;
#   3. exec `nsenter ... -- /bin/sh netns-exec.sh --keep-cwd --allow-ptrace --supervise <program> <args>`: the command runs in the
#      caller's cwd under the filter of netns-exec.sh (nested userns / mount surface / pidfd_getfd denied, caps dropped) in its own process
#      group with a parent-death supervisor: when this wrapper or nsenter dies (timeout kill, even SIGKILL) the call's process group is
#      SIGKILLed; on a normal exit its background jobs keep running.
# Fails closed: any doubt that cannot be settled by starting a fresh holder exits non-zero without running the command.
# Absolute paths, cwd / and python -I -S: the caller's cwd may hold untrusted files. The caller's cwd travels in TOOLNS_CWD.
[ $# -gt 0 ] || exit 1
TOOLNS_CWD=$(pwd -P) || exit 1
export TOOLNS_CWD
cd / || exit 1
PY=$(cat <<'PY'
import os, sys, stat, fcntl, subprocess, time, select, signal
cwd = os.environ.pop("TOOLNS_CWD", "")
if not cwd or not sys.argv[1:]:
    raise SystemExit(1)
uid = os.geteuid()
base = "/tmp/.toolns-%d" % uid
NS = ("user", "net", "pid", "mnt")
own = {n: (lambda s: (s.st_dev, s.st_ino))(os.stat("/proc/self/ns/" + n)) for n in NS}
NOFOLLOW = os.O_NOFOLLOW | os.O_CLOEXEC

def holder_fds(pid):
    """Open the four namespace files of `pid`; None unless it is ours and every namespace differs from ours."""
    fds = []
    try:
        if pid < 2 or os.stat("/proc/%d" % pid).st_uid != uid:
            return None
        for n in NS:
            fds.append(os.open("/proc/%d/ns/%s" % (pid, n), os.O_RDONLY | os.O_CLOEXEC))
        for n, fd in zip(NS, fds):
            st = os.fstat(fd)
            if (st.st_dev, st.st_ino) == own[n]:
                raise OSError
        return fds
    except (OSError, ValueError):
        for fd in fds:
            os.close(fd)
        return None

def child_of(ppid):
    for d in os.listdir("/proc"):
        if d.isdigit():
            try:
                with open("/proc/%s/stat" % d) as f:
                    if f.read().rpartition(")")[2].split()[1] == str(ppid):
                        return int(d)
            except (OSError, IndexError):
                pass
    return 0

def start():
    log = os.open(base + "/holder.log", os.O_WRONLY | os.O_CREAT | os.O_TRUNC | NOFOLLOW, 0o600)
    p = subprocess.Popen(["/usr/bin/unshare", "-Urnpf", "--kill-child", "--mount-proc", "--", "/bin/sh", "/opt/sandbox/netns-exec.sh", "--holder"],
                         stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=log, start_new_session=True)
    os.close(log)
    ok = bool(select.select([p.stdout], [], [], 10)[0]) and p.stdout.readline() == b"ready\n"
    p.stdout.close()
    pid = child_of(p.pid) if ok else 0
    fds = holder_fds(pid) if pid else None
    if not fds:
        p.kill()
        raise SystemExit("tool-exec: namespace holder did not start: " + open(base + "/holder.log", errors="replace").read()[-400:])
    tmp = base + "/holder.pid.tmp"
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC | NOFOLLOW, 0o600)
    os.write(fd, b"%d\n" % pid)
    os.close(fd)
    os.rename(tmp, base + "/holder.pid")
    return fds

try:
    os.mkdir(base, 0o700)
except FileExistsError:
    pass
st = os.lstat(base)
if not stat.S_ISDIR(st.st_mode) or st.st_uid != uid or st.st_mode & 0o022:
    raise SystemExit("tool-exec: unsafe state directory")
lock = os.open(base + "/lock", os.O_RDWR | os.O_CREAT | NOFOLLOW, 0o600)
deadline = time.monotonic() + 30
while True:
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        break
    except OSError:
        if time.monotonic() > deadline:
            raise SystemExit("tool-exec: lock timeout")
        time.sleep(0.02)
fds = None
try:
    fd = os.open(base + "/holder.pid", os.O_RDONLY | NOFOLLOW)
    fds = holder_fds(int(os.read(fd, 32)))
    os.close(fd)
except (OSError, ValueError):
    pass
if not fds:
    fds = start()
os.close(lock)
for fd in fds:
    os.set_inheritable(fd, True)
opts = ["--%s=/proc/self/fd/%d" % (o, fd) for o, fd in zip(("user", "net", "pid", "mount"), fds)]
os.execv("/usr/bin/nsenter", ["/usr/bin/nsenter", *opts, "--preserve-credentials", "--wd=" + cwd, "--", "/bin/sh", "/opt/sandbox/netns-exec.sh",
         "--keep-cwd", "--allow-ptrace", "--supervise", *sys.argv[1:]])
PY
) || exit 1
exec /usr/bin/python3 -I -S -c "$PY" "$@"
