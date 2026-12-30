#!/usr/bin/env bash
# After a crash GNOME turns added extensions off. The next session says so once
# and offers them again. Lumen belongs to the A5OS session and stays on, unless
# the person turned it off.
# Usage: bash tests/shell/restore.sh [OUTPUT_DIRECTORY]
set -euo pipefail
cd "$(dirname "$0")/../.."
tmp=$(mktemp -d)
# Helpers of the private session can still write while it ends.
trap 'rm -rf -- "$tmp" 2>/dev/null || { sleep 2; rm -rf -- "$tmp"; }' EXIT
mkdir -p "$tmp"/{home,config/glib-2.0/settings,cache,data,state/a5os,schemas} "$tmp/share/gnome-shell/"{modes,extensions}
usr=$PWD/packages/a5os-desktop/usr/share
ext=$tmp/share/gnome-shell/extensions
cp -R "$usr/gnome-shell/extensions/system@a5os" tests/shell/start@local "$ext/"
cp "$usr/gnome-shell/extensions/overview@a5os/start.js" "$ext/start@local/"
cp /usr/share/glib-2.0/schemas/*.xml "$usr/glib-2.0/schemas/"*.xml "$tmp/schemas/"
glib-compile-schemas "$tmp/schemas"
# Lumen needs its program. Stand-ins show whether Shell turns the extensions on.
for uuid in lumen@local added@test.local; do
    mkdir "$ext/$uuid"
    jq -n --arg uuid "$uuid" '{uuid: $uuid, name: $uuid, description: "Fixture", "shell-version": ["51"]}' >"$ext/$uuid/metadata.json"
    echo 'export default class Fixture { enable() {} disable() {} }' >"$ext/$uuid/extension.js"
done
mkdir "$ext/restore-test@local"
jq -n '{uuid: "restore-test@local", name: "Restore test", description: "Observer", "shell-version": ["51"]}' >"$ext/restore-test@local/metadata.json"
cat >"$ext/restore-test@local/extension.js" <<'JS'
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const TITLE = 'Added extensions are off';
const wait = ms => new Promise(resolve => GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, ms, resolve));
const message = () => Main.messageTray.getSources().flatMap(source => source.notifications).find(n => n.title === TITLE);
const active = uuid => Main.extensionManager.lookup(uuid)?.state === 1;
const mark = () => GLib.file_test(`${GLib.get_user_state_dir()}/a5os/extensions-off`, GLib.FileTest.EXISTS);

export default class Observer {
    enable() {
        if (this._runs)
            return;
        this._runs = true;
        this._run().then(() => print('RESTORE PASS')).catch(error => print(`RESTORE FAIL ${error.message}`))
            .finally(() => Gio.bus_own_name(Gio.BusType.SESSION, 'org.a5os.RestoreTest.Done', 0, null, null, null));
    }

    async _run() {
        const check = (ok, text) => {
            if (!ok)
                throw new Error(`${text}. off ${global.settings.get_boolean('disable-user-extensions')}, message ${!!message()}, ` +
                    `mark ${mark()}, Lumen ${active('lumen@local')}, added ${active('added@test.local')}`);
        };
        while (Main.layoutManager._startingUp)
            await wait(100);
        await wait(1500);
        const step = GLib.getenv('RESTORE_STEP');
        if (step === 'quiet') {
            check(!message() && active('lumen@local') && active('added@test.local'), 'An ordinary session is not complete');
            return;
        }
        if (step === 'own-choice') {
            check(!message() && !active('added@test.local'), 'The own choice to turn extensions off was questioned');
            return;
        }
        if (step === 'no-lumen') {
            check(!active('lumen@local') && active('added@test.local'), 'Lumen came back although it was turned off');
            return;
        }
        check(message(), 'Nobody was told');
        check(active('lumen@local') && !active('added@test.local'), 'The wrong extensions are off');
        const [again, keep] = message().actions;
        check(again.label === 'Turn On Again' && keep.label === 'Keep Off', 'Unexpected buttons');
        const tray = Main.messageTray;
        for (let i = 0; i < 100 && tray._banner?.notification !== message(); i++)
            await wait(100);
        check(tray._banner?.notification === message(), 'Recovery banner did not appear');
        const seat = global.stage.context.get_backend().get_default_seat();
        const keyboard = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        const press = async key => {
            keyboard.notify_keyval(GLib.get_monotonic_time(), key, Clutter.KeyState.PRESSED);
            keyboard.notify_keyval(GLib.get_monotonic_time(), key, Clutter.KeyState.RELEASED);
            await wait(200);
        };
        // The VM exercises the Super+N shortcut that calls this handler.
        tray._expandActiveNotification();
        check(global.stage.key_focus?.label === again.label, 'First action cannot take focus');
        if (step === 'keep') {
            await press(Clutter.KEY_Tab);
            check(global.stage.key_focus?.label === keep.label, 'Tab did not reach Keep Off');
        }
        const stream = Gio.File.new_for_path(`${GLib.get_home_dir()}/restore-${step}.png`).replace(null, false, 0, null);
        await new Shell.Screenshot().screenshot(false, stream);
        stream.close(null);
        await press(Clutter.KEY_Return);
        await wait(700);
        check(!message() && !mark(), 'The message is not settled');
        check(active('added@test.local') === (step === 'again') && active('lumen@local'), 'The choice had no effect');
    }

    disable() {}
}
JS
jq '.enabledExtensions = ["start@local", "system@a5os", "restore-test@local", "lumen@local"]' packages/a5os-session/a5os.json \
    >"$tmp/share/gnome-shell/modes/a5os.json"
jq -e '.enabledExtensions | index("lumen@local")' packages/a5os-session/a5os.json >/dev/null

run() {  # STEP CRASHED DISABLED_KEY DISABLED_LIST
    rm -rf -- "$tmp/run"
    mkdir -m700 "$tmp/run"
    rm -f "$tmp/state/a5os/extensions-off"
    if [[ $2 == yes ]]; then touch "$tmp/state/a5os/extensions-off"; fi
    printf '[org/gnome/shell]\nenabled-extensions=%s\ndisable-user-extensions=%s\ndisabled-extensions=%s\n\n[org/gnome/desktop/interface]\ncolor-scheme=%s\n' \
        "['lumen@local', 'added@test.local']" "$3" "$4" "'prefer-dark'" >"$tmp/config/glib-2.0/settings/keyfile"
    env -i HOME="$tmp/home" PATH=/usr/bin:/bin LANG=C.UTF-8 XDG_RUNTIME_DIR="$tmp/run" XDG_CONFIG_HOME="$tmp/config" RESTORE_STEP="$1" \
        XDG_CACHE_HOME="$tmp/cache" XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state" XDG_DATA_DIRS="$tmp/share:/usr/share" \
        GSETTINGS_SCHEMA_DIR="$tmp/schemas" GSETTINGS_BACKEND=keyfile GIO_USE_VFS=local XDG_SESSION_TYPE=wayland \
        XDG_CURRENT_DESKTOP=A5OS:GNOME LIBGL_ALWAYS_SOFTWARE=1 \
        timeout 60 dbus-run-session -- bash -eu >"$tmp/log" 2>&1 <<'SESSION' || true
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
gnome-shell --mode=a5os --headless --no-x11 --virtual-monitor 1280x720@60 --wayland-display=a5os-restore-test &
shell=$!
trap 'kill "$shell" || true; wait "$shell" || true' EXIT
gdbus wait --session --timeout 45 org.a5os.RestoreTest.Done
SESSION
    if ! grep -q '^RESTORE PASS' "$tmp/log" || grep 'JS ERROR\|already disposed\|system@a5os/' "$tmp/log"; then
        grep '^RESTORE' "$tmp/log" >&2 || tail -30 "$tmp/log" >&2
        echo "FAIL $1" >&2
        return 1
    fi
    echo "ok $1"
}
run quiet no false '@as []'
run again yes true '@as []'
run keep yes true '@as []'
run own-choice no true '@as []'
run no-lumen no false "['lumen@local']"
if [[ -n ${1-} ]]; then mkdir -p "$1"; cp "$tmp"/home/restore-*.png "$1/"; fi
echo 'Added extensions are offered again after a crash, and only then.'
