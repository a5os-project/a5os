#!/usr/bin/env bash
# GNOME turns added extensions off when Shell fails within a minute of its start.
# Ending a session on purpose must never do that, a crash still must. Uses
# GNOME's own units with real systemd in a disposable container. A stand-in for
# Shell can hang or crash on purpose.
# Usage: bash tests/session-stop.sh [--stock]    --stock leaves the A5OS files out and has to fail
set -euo pipefail
cd "$(dirname "$(realpath "$0")")/.."
if [[ ! -f /run/.containerenv ]]; then
    image=$(tests/debian/images check)
    guest=a5os-session-stop-$$
    trap 'podman rm --force --time 1 "$guest" >/dev/null 2>&1 || true' EXIT
    podman run --detach --name "$guest" --systemd=always --user root --network none --memory 1g \
        --volume "$PWD:/src:ro" --entrypoint /sbin/init "$image" >/dev/null
    podman exec --workdir /src "$guest" bash tests/session-stop.sh "$@"
    exit
fi

user=mira
units=/etc/systemd/user
desktop=/src/packages/a5os-desktop
shell=org.gnome.Shell@a5os.service
run=/run/user/1000
key=(org.gnome.shell disable-user-extensions)
as_user() { runuser -u "$user" -- env XDG_RUNTIME_DIR=$run DBUS_SESSION_BUS_ADDRESS=unix:path=$run/bus "$@"; }
manager() { as_user systemctl --user "$@"; }
until_true() { for _ in $(seq 100); do if "$@" >/dev/null 2>&1; then return; fi; sleep .1; done; echo "Timeout: $*" >&2; return 1; }

# GNOME's unit, without the parts that need a complete graphical session. The
# stand-in reports from a child process.
mkdir -p $units
sed -E '/^(RefuseManual|Requisite|PartOf|Before|After|AssertEnvironment)/d; s/ gnome-session-shutdown.target$//; s/^Type=notify$/&\nNotifyAccess=all/' \
    /usr/lib/systemd/user/org.gnome.Shell@.service >"$units/org.gnome.Shell@.service"
grep -q '^OnFailure=org.gnome.Shell-disable-extensions.service$' "$units/org.gnome.Shell@.service"
grep -q '^TimeoutStopSec=' "$units/org.gnome.Shell@.service"
if [[ ${1-} != --stock ]]; then
    mkdir -p "$units/$shell.d" /usr/lib/a5os
    cp "$desktop/usr/lib/systemd/user/$shell.d/60-a5os-stop.conf" "$units/$shell.d/"
    cp -R "$desktop/usr/lib/systemd/user/org.gnome.Shell-disable-extensions.service.d" "$units/"
    install -m755 "$desktop/usr/lib/a5os/"shell-stop{ped,ping} /usr/lib/a5os/
    # A private checkout has files that only its owner can read.
    chmod -R a+rX "$units"
fi
cat >/usr/bin/gnome-shell <<'SH'
#!/bin/bash
# Behaves as "$XDG_RUNTIME_DIR/behavior" says. Like Shell, it leaves the file that arms GNOME's switch.
behavior=$(<"$XDG_RUNTIME_DIR/behavior")
cd "$XDG_RUNTIME_DIR"
# Without its X server the real Shell waits for an answer without end.
trap 'sleep .3; while [[ -e xwayland-gone ]]; do :; done; touch shell-ended; rm -f gnome-shell-disable-extensions; exit 0' TERM
if [[ $behavior == *hang* ]]; then trap '' TERM; fi
touch "$XDG_RUNTIME_DIR/gnome-shell-disable-extensions"
/usr/local/lib/Xwayland xwayland-gone &
/usr/local/lib/app app-ended &
if [[ $behavior != *starting* ]]; then systemd-notify --ready; fi
touch "$XDG_RUNTIME_DIR/shell-runs"
if [[ $behavior == *crash* ]]; then sleep .5; ulimit -c 0; kill -SEGV $$; fi
while :; do sleep .1; done
SH
cat >/usr/local/lib/app <<'SH'
#!/bin/bash
trap 'touch "$1"; exit' TERM
while :; do sleep .05; done
SH
cp /usr/local/lib/app /usr/local/lib/Xwayland
chmod 755 /usr/bin/gnome-shell /usr/local/lib/{app,Xwayland}

# A computer that shuts down ends this container too, so ask the helper directly.
if [[ ${1-} != --stock ]]; then
    stub=$(mktemp -d)
    cat >"$stub/systemctl" <<SH
#!/bin/sh
[ "\$1" != is-system-running ] || cat $stub/state
SH
    chmod 755 "$stub/systemctl"
    for state in running stopping; do
        echo $state >"$stub/state"
        SERVICE_RESULT=core-dump XDG_RUNTIME_DIR=$stub PATH=$stub:$PATH /usr/lib/a5os/shell-stopped "$shell"
        if [[ $state == running && -e $stub/a5os-shell-stopping || $state == stopping && ! -e $stub/a5os-shell-stopping ]]; then
            echo "FAIL  a crash with the computer $state" >&2
            exit 1
        fi
    done
    echo 'ok    a crash before Shell has its turn at shutdown'
fi

until_true systemctl is-active dbus.service
loginctl enable-linger "$user"
until_true systemctl is-active user@1000.service
until_true test -S $run/bus
failed=0
expect() {  # LABEL WANTED
    local got told=no
    # GNOME's switch runs in the background. Give it time when it has to act.
    for _ in $(seq 30); do
        got=$(as_user gsettings get "${key[@]}")
        if [[ $2 == false || $got == true ]]; then break; fi
        sleep .2
    done
    if [[ -e /home/$user/.local/state/a5os/extensions-off ]]; then told=yes; fi
    if [[ $got == "$2" && ($2 == false && $told == no || $2 == true && $told == yes) ]]; then
        echo "ok    $1"
    else
        echo "FAIL  $1: turned off $got, recorded $told"
        failed=1
    fi
    as_user gsettings reset "${key[@]}"
    rm -f "/home/$user/.local/state/a5os/extensions-off"
}
begin() {  # BEHAVIOR
    rm -f $run/{shell-runs,shell-ended,xwayland-gone,app-ended}
    echo "$1" >$run/behavior
    manager daemon-reload
    manager reset-failed 2>/dev/null || true
    manager start --no-block "$shell"
    until_true test -e $run/shell-runs
    if [[ $1 != *starting* && $1 != *crash* ]]; then until_true manager is-active "$shell"; fi
}
ended() {
    until_true bash -c "! runuser -u $user -- env XDG_RUNTIME_DIR=$run systemctl --user list-units --all --no-legend --plain '$shell' | grep -E ' (active|activating|deactivating) '"
    # GNOME's switch starts only after the unit has failed.
    sleep .7
}

begin good
manager stop "$shell"; ended
expect 'a normal end' false
if [[ -e $run/shell-ended && -e $run/xwayland-gone && -e $run/app-ended ]]; then
    echo 'ok    Shell ends before its X server, and apps are asked to end'
else
    echo "FAIL  a normal end left only $(cd $run && echo ./*-ended ./*-gone)"
    failed=1
fi
begin hang
manager stop "$shell"; ended
expect 'a slow Shell is killed at the end of a session' false
begin starting-hang
manager stop "$shell"; ended
expect 'the session ends while Shell is still starting' false
begin crash
ended
expect 'a crash right after signing in' true
begin starting-crash
ended
expect 'a crash while Shell is starting' true

# The rest of the session ends after a crash. Its stop request comes too late to count.
mkdir -p "$units/$shell.d"
printf '[Service]\nExecStopPost=/usr/bin/systemctl --user stop --no-block %%n\n' >"$units/$shell.d/55-test.conf"
begin crash
ended
expect 'a crash that ends the session' true
printf '[Service]\nTimeoutStartSec=2\n' >"$units/$shell.d/55-test.conf"
begin starting-hang
ended
expect 'a Shell that never gets ready' true
rm "$units/$shell.d/55-test.conf"

begin hang
systemctl stop user@1000.service
systemctl start user@1000.service
until_true test -S $run/bus
expect 'the computer shuts down with a slow Shell' false
if (( failed )); then exit 1; fi
echo 'Only a crash turns added extensions off.'
