import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const prefix = GLib.getenv('DICTATION_TEST');
const name = 'com.canonical.Myna.Dictation';
const path = '/com/canonical/Myna/Dictation';
const uuid = 'dictation@a5os';
const wait = ms => new Promise(resolve =>
    GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, ms, resolve));

function check(ok, message) {
    if (!ok)
        throw new Error(message);
}

async function until(test, message) {
    for (let count = 0; count < 120; count++) {
        if (test())
            return;
        await wait(50);
    }
    throw new Error(message);
}

async function capture(state) {
    await wait(160);
    const file = Gio.File.new_for_path(`${prefix}-${state}.png`);
    const stream = file.create(Gio.FileCreateFlags.NONE, null);
    await new Shell.Screenshot().screenshot(false, stream);
    stream.close(null);
}

async function run() {
    const extension = () => Extension.lookupByUUID(uuid);
    const current = () => extension()?._label?.text;
    await until(() => !Main.layoutManager._startingUp && extension()?._watch, 'Extension missing');
    Main.overview.hide();
    await until(() => !Main.overview.visible, 'Overview still visible');
    await wait(200);
    check(!extension()._child && !current(), 'Started without service');

    let clients = 0;
    let privateReads = 0;
    const mock = {
        State: 'loading', AudioRms: 0, AudioPeak: 0,
        get DraftText() { privateReads++; return 'fixture'; },
        RegisterClient() { return ++clients; },
        UnregisterClient() { return --clients; },
    };
    const service = Gio.DBusExportedObject.wrapJSObject(`<node><interface name="${name}">
      <property name="State" type="s" access="read"/>
      <property name="AudioRms" type="d" access="read"/>
      <property name="AudioPeak" type="d" access="read"/>
      <property name="DraftText" type="s" access="read"/>
      <method name="RegisterClient"><arg type="u" direction="out"/></method>
      <method name="UnregisterClient"><arg type="u" direction="out"/></method>
    </interface></node>`, mock);
    const bus = Gio.DBus.session;
    service.export(bus, path);
    const own = () => Gio.bus_own_name_on_connection(bus, name, Gio.BusNameOwnerFlags.NONE, null, null);
    const send = (values, invalidated = [], sender = bus) => sender.emit_signal(null, path,
        'org.freedesktop.DBus.Properties', 'PropertiesChanged',
        new GLib.Variant('(sa{sv}as)', [name, values, invalidated]));
    const change = async (state, label) => {
        mock.State = state;
        send({State: new GLib.Variant('s', state), StatusMessage: new GLib.Variant('s', 'fixture')});
        await until(() => current() === label, `Expected ${label} for ${state}`);
    };
    const target = new St.Entry({text: 'Focused entry', x: 30, y: 64});
    Main.uiGroup.add_child(target);
    target.clutter_text.grab_key_focus();
    const focus = global.stage.key_focus;
    check(target.contains(focus), 'Test entry did not get focus');
    let owner = own();
    await until(() => clients === 1 && current() === 'Loading dictation', 'Missing initial state');
    const other = Gio.DBusConnection.new_for_address_sync(GLib.getenv('DBUS_SESSION_BUS_ADDRESS'),
        Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION,
        null, null);
    send({State: new GLib.Variant('s', 'error')}, [], other);
    await wait(150);
    check(current() === 'Loading dictation', 'Accepted a signal from a different sender');
    other.close_sync(null);
    await change('recording', 'Listening');
    const overlay = extension()._overlay;
    const meter = extension()._meter;
    const bars = () => meter.get_children().filter(bar => bar.opacity === 255).length;
    send({AudioRms: new GLib.Variant('d', 0.49), DraftText: new GLib.Variant('s', 'fixture')});
    await until(() => meter.visible && bars() === 5, 'Missing level');
    await capture('recording');
    const box = overlay.child;
    const [x, y] = box.get_transformed_position();
    check(x > 0 && Math.abs(2 * x + box.width - global.stage.width) <= 2 &&
        y > global.stage.height / 2 && y + box.height <= global.stage.height, `Overlay outside work area ${x},${y} ${box.width}x${box.height} on ${global.stage.width}x${global.stage.height}`);
    const hit = global.stage.get_actor_at_pos(Clutter.PickMode.REACTIVE,
        x + box.width / 2, y + box.height / 2);
    check(!overlay.contains(hit) && global.stage.key_focus === focus, 'Intercepted input');
    send({AudioRms: new GLib.Variant('d', NaN), AudioPeak: new GLib.Variant('d', 0.75)});
    await until(() => bars() === 4, 'Invalid RMS or peak handling');
    const settings = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
    settings.set_boolean('enable-animations', false);
    await until(() => !St.Settings.get().enable_animations, 'Reduced motion setting unavailable');
    send({AudioRms: new GLib.Variant('d', 1.0)});
    await until(() => !meter.visible, 'Meter still moving with reduced motion');
    settings.set_boolean('enable-animations', true);
    await change('transcribing', 'Transcribing');
    check(!meter.visible && extension()._overlay === overlay, 'Stale meter or duplicate overlay');
    await change('finalizing', 'Finishing');
    await change('idle', undefined);
    await change('notice', 'Try dictation again');
    await until(() => !current(), 'Notice did not expire');
    await change('notice', 'Try dictation again');
    await change('error', 'Dictation unavailable');
    await capture('error');
    await wait(3600);
    check(current() === 'Dictation unavailable', 'Previous notice cleared error');
    await change('fixture', 'Dictation active');
    send({}, ['State']);
    await until(() => !current(), 'Invalidated state stayed visible');
    check(global.stage.key_focus === focus, 'Lost keyboard focus');
    target.destroy();

    await change('recording', 'Listening');
    Main.sessionMode.pushMode('unlock-dialog');
    await until(() => !current() && clients === 0, 'Indicator survived lock');
    Main.sessionMode.popMode('unlock-dialog');
    await until(() => clients === 1 && current() === 'Listening', 'Unlock did not restore state');
    Main.extensionManager.disableExtension(uuid);
    await until(() => clients === 0 && !current(), 'Indicator survived disable');
    Main.extensionManager.enableExtension(uuid);
    await until(() => clients === 1 && current() === 'Listening', 'Re-enable did not restore state');
    Gio.bus_unown_name(owner);
    await until(() => !current() && clients === 0 && !extension()._child, 'Stale service');
    mock.State = 'idle';
    owner = own();
    await until(() => clients === 1, 'Service restart failed');
    check(!current() && privateReads === 0, 'Stale overlay or unexpected property read');
    Gio.bus_unown_name(owner);
    await until(() => clients === 0, 'Leaked client');
    service.unexport();
    print(`DICTATION PASS ${global.stage.width} × ${global.stage.height}`);
}

export default class Test extends Extension {
    enable() {
        if (prefix && global.backend.is_headless() && GLib.getenv('WAYLAND_DISPLAY') === 'dictation-test')
            run().catch(logError).finally(() =>
                Gio.bus_own_name_on_connection(Gio.DBus.session, 'org.a5os.DictationTest.Done',
                    Gio.BusNameOwnerFlags.NONE, null, null));
    }

    disable() {}
}
