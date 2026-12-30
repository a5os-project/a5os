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
    const file = Gio.File.new_for_path(`${GLib.getenv('OUT')}/${name}.png`);
    const stream = file.replace(null, false, Gio.FileCreateFlags.NONE, null);
    await new Shell.Screenshot().screenshot(false, stream);
    stream.close(null);
}

async function run() {
    await until(() => !Main.layoutManager._startingUp && !Main.overview.visible, 'Startup');
    const live = Extension.lookupByUUID('backdrop@a5os');
    const prefs = new Gio.Settings({schema_id: 'org.a5os.backdrop'});
    const motion = new Gio.Settings({schema_id: 'org.gnome.desktop.a11y.interface'});
    const monitors = Main.layoutManager.monitors.length;
    const backgrounds = () => Main.layoutManager._bgManagers.map(m => m.backgroundActor);
    check(live._views.size === 0 && !live._timer && !live.catalog, 'Off by default, without a timer or reading files');
    check(live._power.size === 0, 'Off, but already asking for the power source');

    prefs.set_boolean('enabled', true);
    await until(() => live._views.size === monitors, 'One view on every monitor');
    await until(() => live._timer, 'Animation did not start');
    for (const scene of Object.keys(live.catalog.scenes)) {
        prefs.set_string('scene', scene);
        await until(() => live.scene === scene, `${scene} did not load`);
        await wait(120);
        for (const view of live._views) {
            const {x, y, width, height} = Main.layoutManager.monitors[view.index];
            const art = view._art.get_transformed_extents();
            check([art.origin.x - x, art.origin.y - y, art.size.width - width, art.size.height - height]
                .every(v => Math.abs(v) < 1), `${scene} does not fill monitor ${view.index}`);
        }
        await capture(scene);
    }
    print('BACKDROP scenes drawn');

    const before = live.time;
    await wait(400);
    check(live.time > before, 'Time stands still');
    prefs.set_double('speed', 0);
    check(!live._timer, 'Speed 0 keeps a timer');
    prefs.reset('speed');
    check(live._timer, 'Speed does not resume');
    const desktop = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
    desktop.set_boolean('enable-animations', false);
    await until(() => !live._timer, 'Animation preference ignored');
    desktop.reset('enable-animations');
    await until(() => live._timer, 'Animation did not resume');
    motion.set_string('reduced-motion', 'reduce');
    await until(() => St.Settings.get().reduced_motion === St.ReducedMotion.REDUCE && !live._timer, 'Reduced motion');
    motion.reset('reduced-motion');
    await until(() => live._timer, 'Motion did not resume');

    // Simulated services on the private bus stand in for a laptop.
    const serve = (name, path, property, type, value) => {
        const object = {[property]: value};
        const service = Gio.DBusExportedObject.wrapJSObject(`<node><interface name="${name}">
            <property name="${property}" type="${type}" access="read"/></interface></node>`, object);
        service.export(Gio.DBus.system, path);
        const id = Gio.DBus.system.own_name(name, Gio.BusNameOwnerFlags.NONE, null, null);
        return next => {
            if (next === undefined) {
                Gio.DBus.system.unown_name(id);
                service.unexport();
                return;
            }
            object[property] = next;
            service.emit_property_changed(property, new GLib.Variant(type, next));
        };
    };
    check(live._power.size === 2, 'Power sources are not followed');
    const battery = serve('org.freedesktop.UPower', '/org/freedesktop/UPower', 'OnBattery', 'b', false);
    await wait(300);
    check(live._timer, 'External power stopped the motion');
    battery(true);
    await until(() => !live._timer, 'Still moving on battery power');
    prefs.set_boolean('pause-on-battery', false);
    check(live._timer, 'Cannot allow motion on battery power');
    prefs.reset('pause-on-battery');
    check(!live._timer, 'Battery preference did not return');
    battery(false);
    await until(() => live._timer, 'Motion did not resume on external power');
    battery();
    const profile = serve('org.freedesktop.UPower.PowerProfiles', '/org/freedesktop/UPower/PowerProfiles',
        'ActiveProfile', 's', 'balanced');
    await wait(300);
    check(live._timer, 'Balanced mode stopped the motion');
    profile('power-saver');
    await until(() => !live._timer, 'Still moving in Power Saver');
    profile('balanced');
    await until(() => live._timer, 'Motion did not resume after Power Saver');
    profile();
    print('BACKDROP power checks passed');

    prefs.set_strv('colors', ['#101010', '#00a040', 'broken']);
    prefs.set_string('palette', 'custom');
    prefs.set_double('mark-size', 0.3);
    await wait(120);
    await capture('custom');

    Main.overview.show();
    await until(() => Main.overview.visible && !Main.overview.animationInProgress, 'Overview');
    check(live._views.size > monitors, 'Overview shows the still picture');
    await capture('overview');
    Main.overview.hide();
    await until(() => !Main.overview.visible, 'Desktop');

    const window = new Gio.Subprocess({argv: ['python3', '-I', GLib.getenv('WINDOW')], flags: Gio.SubprocessFlags.NONE});
    window.init(null);
    await until(() => global.get_window_actors().length > 0, 'Test window');
    await until(() => live._timer, 'A small window should not stop the wallpaper');
    const [actor] = global.get_window_actors();
    actor.meta_window.maximize();
    if (monitors === 1)
        await until(() => !live._timer, 'Still drawing behind a maximized window');
    else
        await until(() => live._visible.length === monitors - 1, 'Covered monitor still draws');
    actor.meta_window.unmaximize();
    await until(() => live._visible.length === monitors, 'Did not resume after restoring the window');
    // A tile leaves the bar and a gap, but nothing worth drawing for.
    const {x, y, width, height} = Main.layoutManager.getWorkAreaForMonitor(0);
    actor.meta_window.move_resize_frame(false, x + 8, y + 8, width - 16, height - 16);
    await until(() => live._visible.length === monitors - 1, 'Still drawing behind a tile');
    actor.meta_window.move_resize_frame(false, x + 8, y + 8, Math.floor(width / 2), height - 16);
    await until(() => live._visible.length === monitors, 'Half of the desktop is visible but still');
    actor.meta_window.minimize();
    await until(() => live._timer && live._visible.length === monitors, 'Did not resume after minimize');
    window.force_exit();

    prefs.set_boolean('enabled', false);
    check(live._views.size === 0 && !live._timer, 'Views left after turning off');
    check(backgrounds().every(a => a.get_n_children() === 0), 'Children left on the background');
    prefs.set_boolean('enabled', true);
    await until(() => live._views.size === monitors, 'Turning on again');
    Main.extensionManager.disableExtension('backdrop@a5os');
    await until(() => backgrounds().every(a => a.get_n_children() === 0), 'Disable left views');
    check(!live._timer, 'Disable left a timer');
    Main.extensionManager.enableExtension('backdrop@a5os');
    await until(() => live._views?.size === monitors && live._timer, 'Enable again');
    print('BACKDROP PASS');
}

export default class Observer extends Extension {
    enable() {
        run().catch(error => logError(error, 'BACKDROP FAIL')).finally(() =>
            Gio.bus_own_name(Gio.BusType.SESSION, 'org.a5os.BackdropTest.Done', Gio.BusNameOwnerFlags.NONE, null, null, null));
    }

    disable() {}
}
