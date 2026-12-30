#!/usr/bin/env bash
# The lock check that a5os-session-base runs after updates, with real packages
# and systemd in a disposable Debian 14 container. Needs rootless Podman and the
# greeter, session and session base packages in ../dist or $DIST.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")"/..
dist=$(realpath "${DIST:-../dist}")
version=$(../a5os version --public)
tmp=$(mktemp -d)
container=
cleanup() {
    if [[ $container ]]; then podman rm -f "$container" >/dev/null; fi
    rm -rf -- "$tmp"
}
trap cleanup EXIT
podman build -q -t a5os-update-check - >/dev/null <<'IMAGE'
FROM docker.io/library/debian:forky
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends systemd-sysv gnome-shell && \
    mkdir /debs && cd /debs && apt-get download gnome-shell
IMAGE
for name in a5os-greeter a5os-session a5os-session-base; do
    cp "$dist/${name}_${version}_amd64.deb" "$tmp/$name.deb"
done
# How 0.19.0-2 watched the files.
cat >"$tmp/a5os-shell-check.path" <<'PATHS'
[Path]
PathChanged=/usr/lib/a5os-greeter/unlock.js
PathChanged=/usr/lib/a5os-greeter/shell/ui
PathChanged=/usr/lib/a5os-greeter/shell/misc
PATHS
cat >"$tmp/check" <<'CHECK'
#!/bin/bash
set -euo pipefail
unit=a5os-shell-check lib=/usr/lib/a5os-greeter
shield=shell/ui/screenShield.js
cd /debs
fail() {
    echo "FAILED: $*" >&2
    journalctl -b -o short-monotonic --no-pager -u "$unit.service" -u "$unit.path" | tail -25 >&2
    exit 1
}
# The packages need the whole desktop, which has no part in this. The disk may be busy.
install() {
    dpkg --force-depends --force-downgrade --force-unsafe-io "$@" >/tmp/log 2>&1 || { cat /tmp/log >&2; fail "dpkg $*"; }
}
settle() {
    sleep .5 # until systemd has seen the change
    until [ -z "$(systemctl list-jobs --no-legend "$unit.*")" ] &&
        ! systemctl show "$unit.service" -p ActiveState --value | grep -q ing; do sleep .1; done
}
started() { journalctl -b -o cat --no-pager -u "$unit.service" | grep -c '^Starting' || true; }
failures() { systemctl --failed --no-legend --plain | awk '{print $1}' | grep "^$unit" | sort | xargs || true; }
# expect WHAT CHECKS [FAILED-UNITS]: how many checks ran since "mark", and what is failed now.
mark() { before=$(started); }
expect() {
    settle
    local ran=$(($(started) - before)) failed
    failed=$(failures)
    [ "$ran" = "$2" ] || fail "$1: $ran checks instead of $2"
    [ "$failed" = "${3:-}" ] || fail "$1: failed units '$failed' instead of '${3:-}'"
    echo "  $1: checks: $ran, failed units: ${failed:-none}"
}
# The same package under another version, after an edit of its files.
variant() { # NAME SOURCE SUFFIX EDIT
    dpkg-deb -R "$2.deb" "/tmp/$1"
    sed -i "s/^Version: .*/&$3/" "/tmp/$1/DEBIAN/control"
    (cd "/tmp/$1" && eval "$4")
    dpkg-deb --root-owner-group -Znone -b "/tmp/$1" "$1.deb" >/dev/null
}
cp /test/*.deb .
variant broken a5os-greeter +1 "echo changed >usr/lib/a5os-greeter/$shield"
variant next a5os-greeter +2 true
variant oldbase a5os-session-base '~old' "rm DEBIAN/postinst; cp /test/$unit.path usr/lib/systemd/system/
    sed -i -e /StartLimit/d -e 's|^ExecStart=.*|ExecStart=$lib/session --health|' usr/lib/systemd/system/$unit.service"

# An installation from before the trigger, left failed by an earlier update.
install -i a5os-greeter.deb a5os-session.deb oldbase.deb
systemctl daemon-reload
systemctl start "$unit.path"
cp -a "$lib" /tmp/files
echo changed >"$lib/$shield"
for _ in 1 2 3 4 5 6 7 8; do touch "$lib/shell/ui/x"; rm "$lib/shell/ui/x"; sleep .3; done
cp -a "/tmp/files/$shield" "$lib/$shield"
"$lib/session" --health
[ "$(failures)" = "$unit.path $unit.service" ] || fail "The file watcher did not fail as reported, but '$(failures)'"
echo '  before: the files are correct, but the watcher and its check are failed'
mark; install -i a5os-greeter.deb a5os-session.deb a5os-session-base.deb
expect 'update from the file watcher' 1
systemctl is-active -q "$unit.path" || fail 'Nothing watches for the next update'

echo changed >"$lib/$shield"
mark
systemd-run -q --wait --collect -p CPUQuota=3% -p WorkingDirectory=/debs \
    dpkg --force-depends --force-downgrade --force-unsafe-io -i next.deb gnome-shell_*.deb || fail 'The slow update failed'
expect 'slow update that starts with a wrong file' 1
mark; install -i gnome-shell_*.deb; expect 'GNOME Shell alone' 1
mark; install -i broken.deb; expect 'an update that does not fit together' 1 "$unit.service"
journalctl -b -o cat --no-pager -u "$unit.service" | grep -q "Unreviewed GNOME Shell module ui/screenShield.js" ||
    fail 'No reason in the journal'
mark; install -i next.deb; expect 'the update that repairs it' 1

# APT holds dpkg's outer lock from its first call to its last.
perl -e 'use Fcntl; open(my $f, "+<", "/var/lib/dpkg/lock-frontend") or die;
    fcntl($f, F_SETLK, pack("s s l! l! i x4", F_WRLCK, SEEK_SET, 0, 0, 0)) or die; sleep 600' &
apt=$!
sleep .5
export DPKG_FRONTEND_LOCKED=1
mark
install -i broken.deb
install -i gnome-shell_*.deb
sleep 2.5
systemctl show "$unit.service" -p ActiveState --value | grep -q activating || fail 'The check does not wait for APT'
[ -z "$(failures)" ] || fail 'The check judged half an update'
install -i next.deb
unset DPKG_FRONTEND_LOCKED
kill "$apt"
expect 'three calls of dpkg by APT' 1

# The power goes while dpkg replaces files. The next start completes what dpkg has
# unpacked. A file that never came is a real mismatch until the next update.
echo changed >"$lib/$shield"
mark
systemd-run -q --unit=cut -p CPUQuota=3% -p WorkingDirectory=/debs dpkg --force-depends --force-downgrade --force-unsafe-io -i next.deb
sleep 1
systemctl kill -s KILL cut.service
expect 'an update that is cut off' 0
mark
install --configure -a
expect 'the next start, with a file still missing' 1 "$unit.service"
mark
install -i next.deb
expect 'the update after that' 1

# Another update comes while the check has read a wrong file but not ended.
mkdir -p /usr/local/slow "/run/systemd/system/$unit.service.d"
printf '#!/bin/sh\ncase "$*" in *%%.Y*) sleep 1.5 ;; esac\nexec /usr/bin/stat "$@"\n' >/usr/local/slow/stat
chmod +x /usr/local/slow/stat
printf '[Service]\nEnvironment=PATH=/usr/local/slow:/usr/bin\n' >"/run/systemd/system/$unit.service.d/test.conf"
systemctl daemon-reload
wrong() { journalctl -b -o cat --no-pager -u "$unit.service" | grep -c Unreviewed || true; }
mark; read_before=$(wrong)
install -i broken.deb
until [ "$(wrong)" -gt "$read_before" ]; do sleep .1; done
systemctl show "$unit.service" -p ActiveState --value | grep -q activating || fail 'The first check has already ended'
install -i next.deb
expect 'an update during a check' 1
rm "/run/systemd/system/$unit.service.d/test.conf"
systemctl daemon-reload

mark
for _ in 1 2 3 4 5 6 7 8; do install -i next.deb; settle; done
expect 'eight updates in a row' 8

# systemd that refuses may not hold up an update.
printf '#!/bin/sh\nexit 1\n' >/usr/local/bin/systemctl
chmod +x /usr/local/bin/systemctl
PATH=/usr/local/bin:$PATH install -i a5os-session-base.deb
echo '  an update succeeds although systemctl fails'
CHECK
chmod +x "$tmp/check"
container=$(podman run -d --network=none --systemd=always --privileged --memory=2g \
    -v "$tmp:/test:ro" a5os-update-check /lib/systemd/systemd)
# shellcheck disable=SC2016 # The inner shell expands its own argument.
timeout 60 bash -c 'until podman exec "$1" systemctl is-system-running 2>/dev/null |
    grep -Eq "running|degraded"; do sleep .3; done' _ "$container"
podman exec "$container" /test/check
echo 'Lock check after updates passed.'
