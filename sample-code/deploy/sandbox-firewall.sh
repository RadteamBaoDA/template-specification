#!/bin/sh
# Keep sandboxes on the default bridge (docker0) away from every private/host address except the VM's own
# services (proxy on the docker0 gateway goes through INPUT, not FORWARD, so it is unaffected).
# Idempotent: rebuilds chain SANDBOX-FW and keeps one jump to it at the top of DOCKER-USER.
set -eu
ipt=iptables
$ipt -N SANDBOX-FW 2>/dev/null || true
$ipt -F SANDBOX-FW
$ipt -A SANDBOX-FW -m conntrack --ctstate RELATED,ESTABLISHED -j RETURN
# DNS to the resolvers the VM/host uses (sandboxes inherit them in /etc/resolv.conf).
for ns in $(awk '$1=="nameserver"{print $2}' /etc/resolv.conf | grep -E '^[0-9.]+$'); do
  for p in udp tcp; do $ipt -A SANDBOX-FW -p $p -d "$ns" --dport 53 -j RETURN; done
done
for net in 10.0.0.0/8 172.16.0.0/12 192.168.0.0/16 100.64.0.0/10 169.254.0.0/16; do
  $ipt -A SANDBOX-FW -d $net -j DROP
done
$ipt -A SANDBOX-FW -j RETURN
while $ipt -D DOCKER-USER -i docker0 -j SANDBOX-FW 2>/dev/null; do :; done
$ipt -I DOCKER-USER 1 -i docker0 -j SANDBOX-FW
# IPv6: the default bridge has no IPv6 (verified); nothing to filter.
$ipt -S SANDBOX-FW
