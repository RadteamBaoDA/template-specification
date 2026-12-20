#!/bin/sh
# Runs as the user-namespace "root" (host uid 1000) inside a fresh user+network namespace (setpriv --reuid=1000 unshare -Urn):
# bring loopback up (the checks and the host probe's own positive control need it), then drop every capability and exec the command.
# No other interface exists in this namespace, so execd (127.0.0.1:44772 in the sandbox's own namespace) and the network are unreachable.
python3 -c 'import socket,fcntl,struct
s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM)
f=struct.unpack("16sH14x",fcntl.ioctl(s,0x8913,struct.pack("16sH14x",b"lo",0)))[1]
fcntl.ioctl(s,0x8914,struct.pack("16sH14x",b"lo",f|1))' || exit 1
exec setpriv --no-new-privs --bounding-set=-all --inh-caps=-all "$@"
