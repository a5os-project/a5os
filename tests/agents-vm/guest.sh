#!/bin/bash
# Runs as root inside the disposable machine. Prints one line per check.
# Usage: agents-test vm|container [CHECK...], by default every check.
set -uo pipefail
say() { echo "AGENTS-VM $*"; }
[[ -f /etc/a5os-agents-test ]] || { say 'refused: not the test machine'; exit 1; }
place=${1:-vm} wanted=("${@:2}") user=mira failed=0
shares=(src target cargo flatpak)
mkdir -p /mnt/{src,target,cargo,flatpak} /src /cache/{target,cargo}
if [[ $place == vm ]]; then
    for share in "${shares[@]}"; do mount -t 9p -o trans=virtio,version=9p2000.L,ro,msize=262144 "$share" "/mnt/$share"; done
    mkdir -p /over && mount -t tmpfs tmpfs /over -o size=1500m
    if (( ! ${#wanted[@]} )); then read -ra wanted <<< "$(sed -nE 's/.*agents\.checks=([a-z,-]*).*/\1/p' /proc/cmdline | tr , ' ')"; fi
fi
writable() {
    mkdir -p "/over/$1/upper" "/over/$1/work" "$2"
    mount -t overlay overlay -o "lowerdir=/mnt/$1,upperdir=/over/$1/upper,workdir=/over/$1/work" "$2"
}
writable src /src
writable target /cache/target
writable cargo /cache/cargo
if [[ -d /mnt/flatpak/app ]]; then
    writable flatpak /var/lib/flatpak
    # The host's theme extension links to files that only the host has.
    mount -t tmpfs tmpfs /var/lib/flatpak/extension
fi
chown "$user" /src /cache/target /cache/cargo
# The Lumen session tests install the program from its usual place.
mkdir -p /src/lumen/target && ln -sfn /cache/target/release /src/lumen/target/release
loginctl enable-linger "$user"
for ((i=0; i<60; i++)); do [[ -S /run/user/1000/bus ]] && break; sleep .5; done
as() {
    setpriv --reuid 1000 --regid 1000 --init-groups --inh-caps=-all env -i HOME="/home/$user" USER="$user" LOGNAME="$user" \
        SHELL=/bin/bash PATH=/usr/local/bin:/usr/bin:/bin LANG=C.UTF-8 XDG_RUNTIME_DIR=/run/user/1000 \
        DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus CARGO_HOME=/cache/cargo CARGO_TARGET_DIR=/cache/target \
        CARGO_NET_OFFLINE=true "$@"
}
# In the person's own service manager, where workspaces run.
session() {
    as systemd-run --user --pipe --wait --collect --quiet --working-directory=/src -E HOME -E USER -E LOGNAME -E SHELL -E PATH -E LANG \
        -E XDG_RUNTIME_DIR -E DBUS_SESSION_BUS_ADDRESS -E CARGO_HOME -E CARGO_TARGET_DIR -E CARGO_NET_OFFLINE -- "$@"
}
cd /src || exit 1
as git config --global --add safe.directory '*'
say "kernel $(uname -r), $(systemctl --version | head -1), $(bwrap --version), $(tmux -V), gnome-shell $(dpkg-query -W -f='${Version}' gnome-shell)"
say "user.max_user_namespaces $(sysctl -n user.max_user_namespaces), AppArmor restriction $(sysctl -n kernel.apparmor_restrict_unprivileged_userns 2>/dev/null || echo absent)"
# The sandbox result means something only if ordinary programs may nest here.
if as unshare --user --map-root-user --mount true; then say 'ordinary programs can create privileged namespaces: yes'
else say 'ordinary programs can create privileged namespaces: NO, so the sandbox result proves little'; fi
# One check at a time, so that none of them runs into its time limits.
check() {
    local name=$1 start=$SECONDS; shift
    if (( ${#wanted[@]} )) && [[ " ${wanted[*]} " != *" $name "* && " ${wanted[*]} " != *" ${name%%-*} "* ]]; then return; fi
    if session timeout 240 "$@" > "/tmp/$name.log" 2>&1; then say "PASS $name $((SECONDS - start))s"
    else
        failed=1
        say "FAIL $name $((SECONDS - start))s"
        grep -avE 'xkbcomp|keysym|XKEYBOARD|MESA|GResource|^>|dbus-daemon|^\s*$' "/tmp/$name.log" | tail -n 90 | cut -c1-240
    fi
}
apps=(--locked --manifest-path apps/Cargo.toml)
settings="target.'cfg(unix)'.runner = '/src/apps/settings/tests/ai.sh'"
# "sandbox-viewer" runs only that part, and several of them run at the same time.
parts=()
for name in "${wanted[@]}"; do if [[ $name == sandbox-* ]]; then parts+=("${name#sandbox-}"); fi; done
if (( ${#parts[@]} )); then wanted+=(sandbox); fi
check sandbox bash tests/agent-sandbox.sh "${parts[@]}"
if [[ -f /tmp/sandbox.log ]]; then grep -hE '^Display|^[A-Z0-9].*\.$' /tmp/sandbox.log | tail -n 20; fi
check defaults bash tests/agent-defaults.sh
check mcp /usr/bin/python3 -I tests/agent-mcp.py
check state /usr/bin/python3 -I tests/agents/state.py
check control bash tests/agents/control.sh
if [[ -d /mnt/flatpak/app ]]; then
    check browser bash tests/agent-browser.sh
    check chromium /usr/bin/python3 -I tests/agent-mcp.py browser
fi
check clients bash tests/agent-tools.sh
check units cargo test --no-fail-fast --locked --manifest-path desktop/Cargo.toml -p a5os-broker -p a5os-sandbox -p a5os-agent-state -p a5os-agent-mcp -p a5os-session
check units cargo test --no-fail-fast "${apps[@]}" -p a5os-actions -p a5os-clients -p a5os-preview -p a5os-player
for name in prompt focus block reach pacing pauses presence events broker notices actions terminal; do check "shell-$name" bash tests/agents/check.sh "$name"; done
check bridge bash tests/agents/desktop.sh
check broker bash desktop/broker/tests/session.sh
check settings cargo test "${apps[@]}" -p a5os-settings --config "$settings" ai_page -- --ignored
for name in states plans approved small sandbox misses failures timeout; do check "ask-$name" bash lumen/tests/ask.sh "$name"; done
check ask-gnome bash lumen/tests/gnome/ask.sh
say "document portal mounted for the login session: $(as gdbus call --session --dest org.freedesktop.portal.Documents \
    --object-path /org/freedesktop/portal/documents --method org.freedesktop.portal.Documents.GetMountPoint >/dev/null 2>&1; \
    grep -c ' /run/user/1000/doc ' /proc/self/mountinfo)"
if (( failed )); then say RESULT FAILED; else say RESULT PASSED; fi
exit "$failed"
