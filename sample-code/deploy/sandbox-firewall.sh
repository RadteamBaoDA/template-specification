#!/bin/sh
# Keep sandboxes on the default bridge (docker0) away from the LAN, the Docker Desktop host and the VM's own services.
#   SANDBOX-FW (DOCKER-USER, forwarded traffic): drop private/CGNAT/link-local destinations; replies and DNS to the host's own resolvers pass.
#   SANDBOX-IN (INPUT, traffic to the VM/host itself): only the model proxy ($PROXY_PORT, default 8788) and DNS pass.
# Idempotent. `sh sandbox-firewall.sh off` removes everything. Rules last until VM/host reboot or Docker restart.
# Affects ALL containers on the default bridge of this Docker host, not only sandboxes.
set -eu
ipt=iptables
PROXY_PORT=${PROXY_PORT:-8788}

drop_chain() { # jump-args... chain
  chain=$1; shift
  while $ipt -D "$@" -j "$chain" 2>/dev/null; do :; done
  $ipt -F "$chain" 2>/dev/null || true
  $ipt -X "$chain" 2>/dev/null || true
}

if [ "${1:-}" = "off" ]; then
  drop_chain SANDBOX-FW DOCKER-USER -i docker0
  drop_chain SANDBOX-IN INPUT -i docker0
  echo "sandbox firewall removed"
  exit 0
fi

# Fail closed: only IPv4 is filtered.
if ip -6 addr show dev docker0 scope global 2>/dev/null | grep -q inet6; then
  echo "docker0 has IPv6: unsupported, refusing"
  exit 1
fi

$ipt -N SANDBOX-FW 2>/dev/null || true
$ipt -F SANDBOX-FW
$ipt -A SANDBOX-FW -m conntrack --ctstate RELATED,ESTABLISHED -j RETURN
# DNS only to the host's upstream resolvers (they may be private: systemd-resolved, corporate DNS), picked like Docker
# does for bridge containers: systemd-resolved's real list if present (compose mounts it), else /etc/resolv.conf.
rc=/etc/resolv.conf
grep -qs '^nameserver' /run/systemd/resolve/resolv.conf && rc=/run/systemd/resolve/resolv.conf
resolvers=$(sed -n 's/^nameserver[[:space:]]\+\([0-9]\+\.[0-9]\+\.[0-9]\+\.[0-9]\+\)[[:space:]]*$/\1/p' "$rc" | grep -v '^127\.' || true)
[ -n "$resolvers" ] || echo "WARNING: no IPv4 non-loopback resolver in $rc: sandbox DNS works only via public resolvers or the docker0 gateway"
for ip in $resolvers; do
  for p in udp tcp; do $ipt -A SANDBOX-FW -d "$ip" -p $p --dport 53 -j RETURN; done
done
for net in 10.0.0.0/8 172.16.0.0/12 192.168.0.0/16 100.64.0.0/10 169.254.0.0/16; do
  $ipt -A SANDBOX-FW -d $net -j DROP
done
$ipt -A SANDBOX-FW -j RETURN
while $ipt -D DOCKER-USER -i docker0 -j SANDBOX-FW 2>/dev/null; do :; done
$ipt -I DOCKER-USER 1 -i docker0 -j SANDBOX-FW

$ipt -N SANDBOX-IN 2>/dev/null || true
$ipt -F SANDBOX-IN
$ipt -A SANDBOX-IN -m conntrack --ctstate RELATED,ESTABLISHED -j RETURN
$ipt -A SANDBOX-IN -p tcp --dport "$PROXY_PORT" -j RETURN
for p in udp tcp; do $ipt -A SANDBOX-IN -p $p --dport 53 -j RETURN; done
$ipt -A SANDBOX-IN -j DROP
while $ipt -D INPUT -i docker0 -j SANDBOX-IN 2>/dev/null; do :; done
$ipt -I INPUT 1 -i docker0 -j SANDBOX-IN
$ipt -S SANDBOX-FW
$ipt -S SANDBOX-IN
