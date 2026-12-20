#!/bin/sh
# Runs as the user-namespace "root" (host uid 1000 or 1001) inside a fresh user+network namespace (setpriv --reuid=N unshare -Urn):
#   1. bring loopback up (the checks and the host probe's own positive control need it),
#   2. forbid creating any further user namespace below this one (max_user_namespaces=0 in OUR userns; needs CAP_SYS_RESOURCE, so it
#      must happen before the cap drop). Without it the container is seccomp-unconfined and untrusted code could `unshare -U` again,
#      gain full caps in a nested userns and reach nf_tables/mount surface,
#   3. drop every capability and exec the command.
# No other interface exists in this namespace, so execd (127.0.0.1:44772 in the sandbox's own namespace) and the network are unreachable.
# Every step fails closed (exit 1). Absolute paths, cwd / and python -I -S: the caller's cwd holds the untrusted snapshot, so a planted
# socket.py/struct.py must never be importable here (this code still has every capability of the namespace).
cd / || exit 1
/usr/bin/python3 -I -S -c 'import socket,fcntl,struct
s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM)
f=struct.unpack("16sH14x",fcntl.ioctl(s,0x8913,struct.pack("16sH14x",b"lo",0)))[1]
fcntl.ioctl(s,0x8914,struct.pack("16sH14x",b"lo",f|1))' || exit 1
echo 0 > /proc/sys/user/max_user_namespaces || exit 1
exec /usr/bin/setpriv --no-new-privs --bounding-set=-all --inh-caps=-all "$@"
