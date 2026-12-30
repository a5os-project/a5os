#!/usr/bin/env bash
# Whatever is still running after all units have stopped gets 90 seconds from
# systemd-shutdown. Debian's brltty.service always is, and brltty sometimes never
# ends. Shuts down real systemd in a disposable container with a brltty that hangs.
# Usage: bash tests/shutdown.sh [--stock]    --stock leaves the A5OS file out and has to fail
set -euo pipefail
cd "$(dirname "$(realpath "$0")")/.."
limit=20
image=$(tests/debian/images check)
guest=a5os-shutdown-$$
tmp=$(mktemp -d)
trap 'podman rm --force --time 1 "$guest" >/dev/null 2>&1 || true; rm -rf -- "$tmp"' EXIT

# What matters here from Debian's unit, brltty 6.9.1+repack-4. The test image has no brltty.
cat >"$tmp/brltty.service" <<'UNIT'
[Unit]
DefaultDependencies=no
Before=sysinit.target
[Service]
Type=notify
NotifyAccess=all
ExecStart=/usr/local/bin/brltty
TimeoutStopSec=10
Restart=always
RestartSec=30
UNIT
cat >"$tmp/brltty" <<'SH'
#!/bin/bash
trap '' TERM
systemd-notify --ready
while :; do sleep 1; done
SH
chmod 755 "$tmp/brltty"
mounts=(--volume "$tmp/brltty.service:/etc/systemd/system/brltty.service:ro" --volume "$tmp/brltty:/usr/local/bin/brltty:ro")
if [[ ${1-} != --stock ]]; then
    dropin=usr/lib/systemd/system/brltty.service.d
    mounts+=(--volume "$PWD/packages/a5os-desktop/$dropin:/$dropin:ro")
fi
podman run --detach --name "$guest" --systemd=always --user root --network none --memory 1g \
    "${mounts[@]}" --entrypoint /sbin/init "$image" >/dev/null
for _ in $(seq 100); do
    if podman exec "$guest" systemctl is-active --quiet dbus.service 2>/dev/null; then break; fi
    sleep .2
done
podman exec "$guest" systemctl start brltty.service

began=$SECONDS
podman exec "$guest" systemctl poweroff --no-block
if ! timeout "$limit" podman wait "$guest" >/dev/null; then
    echo "FAIL  the shutdown still waits after $limit seconds. Stopping now:" >&2
    podman exec "$guest" bash -c 'systemctl list-jobs --no-pager | grep running
        journalctl -b -q --no-pager -o short-monotonic | tail -15 | cut -c1-160' >&2 || true
    exit 1
fi
echo "A hanging brltty held up the shutdown for $((SECONDS - began)) seconds at most."
