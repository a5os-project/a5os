import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const wait = ms => new Promise(resolve => GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, ms, resolve));
function check(ok, message) {
    if (!ok)
        throw new Error(message);
}

async function until(test, message) {
    for (let i = 0; i < 80; i++) {
        if (test())
            return;
        await wait(50);
    }
    throw new Error(message);
}

async function capture(name) {
    await wait(220);
    const file = Gio.File.new_for_path(`${GLib.getenv('OUT')}/${name}.png`);
    const stream = file.replace(null, false, Gio.FileCreateFlags.NONE, null);
    await new Shell.Screenshot().screenshot(false, stream);
    stream.close(null);
}

async function run() {
    await until(() => !Main.layoutManager._startingUp && !Main.overview.visible, 'Startup');
    await until(() => Extension.lookupByUUID('screensaver@a5os') &&
        Extension.lookupByUUID('power@a5os'), 'Power and screensaver extensions');
    const saver = Extension.lookupByUUID('screensaver@a5os');
    const power = Extension.lookupByUUID('power@a5os');
    const prefs = new Gio.Settings({schema_id: 'org.a5os.screensaver'});
    const session = new Gio.Settings({schema_id: 'org.gnome.desktop.session'});
    const seat = global.stage.context.get_backend().get_default_seat();
    const keyboard = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
    const pointer = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
    const key = (symbol, down) => keyboard.notify_keyval(GLib.get_monotonic_time(), symbol,
        down ? Clutter.KeyState.PRESSED : Clutter.KeyState.RELEASED);
    const tap = async symbol => {
        key(symbol, true);
        key(symbol, false);
        await wait(140);
    };
    let pos = 40;
    const move = () => pointer.notify_absolute_motion(GLib.get_monotonic_time(), pos += 20, 120);
    const click = async actor => {
        const [x, y] = actor.get_transformed_position();
        // The first motion can stop at a monitor edge on just one axis.
        await until(() => {
            pointer.notify_absolute_motion(GLib.get_monotonic_time(), x + actor.width / 2, y + actor.height / 2);
            return actor.hover;
        }, 'Pointer did not reach the control');
        for (const state of [Clutter.ButtonState.PRESSED, Clutter.ButtonState.RELEASED])
            pointer.notify_button(GLib.get_monotonic_time(), Clutter.BUTTON_PRIMARY, state);
        await wait(140);
    };
    const motion = new Gio.Settings({schema_id: 'org.gnome.desktop.a11y.interface'});
    motion.set_string('reduced-motion', 'no-preference');
    await wait(350);
    key(Clutter.KEY_Super_L, true);
    await tap(Clutter.KEY_Escape);
    key(Clutter.KEY_Super_L, false);
    await until(() => power._dialog, 'Power menu');
    await capture('power');
    await tap(Clutter.KEY_Up);
    check(global.stage.key_focus.accessible_name === 'Shut Down', 'Power action order changed');
    await tap(Clutter.KEY_Down);
    check(global.stage.key_focus.label === 'Cancel', 'Cancel lost its place');
    await tap(Clutter.KEY_s);
    await until(() => saver._dialog, 'Screensavers chooser');
    await capture('chooser');
    const frame = saver._dialog.contentLayout.get_parent();
    const [x, y] = frame.get_transformed_position();
    check(x >= 0 && y >= 0 && x + frame.width <= global.stage.width &&
        y + frame.height <= global.stage.height, 'Chooser exceeds screen');
    const auto = saver._dialog.contentLayout.get_child_at_index(3);
    await click(auto);
    check(!prefs.get_boolean('automatic') && !saver._watch, 'Cannot turn off automatic start');
    await click(auto);
    check(prefs.get_boolean('automatic') && saver._watch, 'Cannot restore automatic start');
    for (const id of ['rabbit-hole', 'clockwork', 'horizon']) {
        check(prefs.get_string('scene') === id, 'Incorrect selection ' + id);
        if (id === 'clockwork')
            await click(saver._dialog.buttonLayout.get_last_child());
        else
            await tap(Clutter.KEY_Return);
        await until(() => saver._root?.mapped, 'Start Now');
        const outputs = saver._root.get_children();
        check(outputs.length === (GLib.getenv('SIZE') === 'dual' ? 2 : 1), 'Missing screensaver output');
        let frames = 0;
        outputs[0].connect('repaint', () => frames++);
        await capture(id);
        await until(() => frames > 1, 'No animation frames');
        if (id === 'horizon') {
            motion.set_string('reduced-motion', 'reduce');
            await until(() => St.Settings.get().reduced_motion === St.ReducedMotion.REDUCE, 'Motion preference');
            await wait(200);
            const last = frames;
            await wait(350);
            check(last === frames, 'Redrawing under reduced motion');
            motion.reset('reduced-motion');
            await until(() => frames > last, 'Animation did not resume');
        }
        if (id === 'rabbit-hole')
            await tap(Clutter.KEY_Escape);
        else
            move();
        await until(() => !saver._root && Main.actionMode === Shell.ActionMode.NORMAL, 'Dismiss');
        saver.choose();
        await tap(Clutter.KEY_Right);
    }
    await tap(Clutter.KEY_Escape);
    check(!saver._dialog, 'Escape left chooser open');
    print('SAVER manual scenes, selection and dismissal passed');

    const state = {SessionIsActive: true, InhibitedActions: 8};
    const service = Gio.DBusExportedObject.wrapJSObject(`<node><interface name="org.a5os.TestSession">
        <property name="SessionIsActive" type="b" access="read"/>
        <property name="InhibitedActions" type="u" access="read"/>
        </interface></node>`, state);
    service.export(Gio.DBus.session, '/org/gnome/SessionManager');
    Gio.bus_own_name_on_connection(Gio.DBus.session, 'org.a5os.TestSession',
        Gio.BusNameOwnerFlags.NONE, null, null);
    const inhibit = flags => {
        state.InhibitedActions = flags;
        service.emit_property_changed('InhibitedActions', new GLib.Variant('u', flags));
    };
    await until(() => saver._manager?.get_cached_property('InhibitedActions'), 'Session state');
    move();
    session.set_uint('idle-delay', 3);
    await wait(1600);
    check(!saver._root && saver._watch, 'Keep Awake failed');
    inhibit(0);
    move();
    await until(() => saver._automatic, 'No automatic start');
    inhibit(8);
    await until(() => !saver._root, 'Late inhibition');
    session.set_uint('idle-delay', 0);
    await until(() => !saver._watch, 'Never ignored');
    session.set_uint('idle-delay', 300);
    prefs.set_boolean('automatic', false);
    await until(() => !saver._watch, 'Automatic opt-out ignored');
    saver._show(false);
    check(saver._root, 'Manual start with automatic off');
    Main.extensionManager.disableExtension('screensaver@a5os');
    await until(() => !saver._root && !saver.enabled, 'Disable left visible overlay');
    check(Main.actionMode === Shell.ActionMode.NORMAL, 'Leaked grab');
    print('SAVER PASS', GLib.getenv('SIZE'));
}

export default class Test extends Extension {
    enable() {
        if (global.backend.is_headless() && GLib.getenv('WAYLAND_DISPLAY') === 'saver-test')
            run().catch(logError).finally(() => Gio.bus_own_name_on_connection(Gio.DBus.session,
                'org.a5os.SaverTest.Done', Gio.BusNameOwnerFlags.NONE, null, null));
    }
    disable() {}
}
