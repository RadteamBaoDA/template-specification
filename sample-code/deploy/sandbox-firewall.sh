#!/bin/sh
# Scope only to the Compose sandbox bridge. Never touch docker0 or flush host chains.
set -eu
bridge=br-agent-sample
port=${PROXY_PORT:-8788}
case "$port" in ''|*[!0-9]*) exit 2 ;; esac

# Replace only our chains and jumps in a single filter-table commit.
jump() {
  if iptables -w -C "$1" -i "$bridge" -j "$2" 2>/dev/null; then
    echo "-D $1 -i $bridge -j $2"
  fi
}
forward=$(jump DOCKER-USER ASAMPLE-FWD)
input=$(jump INPUT ASAMPLE-IN)
if [ "${1:-}" = off ]; then
  for chain in INPUT FORWARD; do
    if ip6tables -w -C "$chain" -i "$bridge" -j DROP 2>/dev/null; then
      ip6tables -w -D "$chain" -i "$bridge" -j DROP
    fi
  done
  [ -z "$forward$input" ] && exit 0
  iptables-restore -w --noflush <<EOF
*filter
$forward
$input
-F ASAMPLE-FWD
-F ASAMPLE-IN
-X ASAMPLE-FWD
-X ASAMPLE-IN
COMMIT
EOF
  exit 0
fi

ip link show dev "$bridge" >/dev/null
if ip -6 addr show dev "$bridge" scope global | grep -q inet6; then
  echo "IPv6 on sandbox bridge is unsupported" >&2
  exit 1
fi
for chain in INPUT FORWARD; do
  ip6tables -w -C "$chain" -i "$bridge" -j DROP 2>/dev/null ||
    ip6tables -w -I "$chain" 1 -i "$bridge" -j DROP
done
iptables -w -S DOCKER-USER >/dev/null
iptables-restore -w --noflush <<EOF
*filter
:ASAMPLE-FWD - [0:0]
:ASAMPLE-IN - [0:0]
$forward
$input
-F ASAMPLE-FWD
-F ASAMPLE-IN
-A ASAMPLE-FWD -m conntrack --ctstate ESTABLISHED,RELATED -j RETURN
-A ASAMPLE-FWD -j DROP
-A ASAMPLE-IN -m conntrack --ctstate ESTABLISHED,RELATED -j RETURN
-A ASAMPLE-IN -d 172.28.249.1 -p tcp --dport $port -j RETURN
-A ASAMPLE-IN -j DROP
-I DOCKER-USER 1 -i $bridge -j ASAMPLE-FWD
-I INPUT 1 -i $bridge -j ASAMPLE-IN
COMMIT
EOF
iptables -w -S ASAMPLE-FWD
iptables -w -S ASAMPLE-IN
