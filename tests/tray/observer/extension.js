import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

function check(value, message) {
    if (!value)
        throw new Error(message);
}

function delay(ms) {
    return new Promise(resolve => GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, ms, resolve));
}

async function until(test, message) {
    for (let count = 0; count < 150; count++) {
        if (test())
            return;
        await delay(50);
    }
    throw new Error(message);
}

async function capture(name) {
    const file = Gio.File.new_for_path(GLib.get_home_dir() + '/' + name + '.png');
    const stream = file.create(Gio.FileCreateFlags.NONE, null);
    await new Shell.Screenshot().screenshot(false, stream);
    stream.close(null);
}

export default class Test extends Extension {
    enable() {
        if (!global.backend.is_headless() || GLib.getenv('WAYLAND_DISPLAY') !== 'a5os-tray-test')
            return;
        if (this._running)
            return;
        this._running = true;
        this._run().then(() => print('TRAY PASS')).catch(logError).finally(() => {
            Gio.bus_own_name_on_connection(Gio.DBus.session, 'org.a5os.TrayTest.Done',
                Gio.BusNameOwnerFlags.NONE, null, null);
        });
    }

    async _run() {
        const {panel, layoutManager, extensionManager} = Main;
        const {quickSettings} = panel.statusArea;
        const host = () => extensionManager.lookup('tray@a5os')?.stateObj;
        await until(() => host()?._buttons?.size === 3 && !layoutManager._startingUp, 'Missing items');
        const pointer = global.stage.get_context().get_backend().get_default_seat()
            .create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
        const icons = [...host()._buttons.values()].map(entry => entry.button);
        const tray = quickSettings.container.get_previous_sibling();
        await until(() => icons.every(i => i.mapped && i.container.get_parent() === tray), 'Incorrect tray placement');
        await delay(350);
        const padding = quickSettings.get_theme_node().get_length('-natural-hpadding');
        const centers = icons.map(i => i.get_transformed_position()[0] + i.width / 2);
        check(centers.slice(1).every((x, i) => Math.abs(x - centers[i]) === 16 + 2 * padding),
            'Tray spacing differs from Control Center');
        check(tray.get_theme_node().get_background_color().alpha === 0, 'Shared tray background');
        await capture('tray');
        const move = actor => {
            const [x, y] = actor.get_transformed_position();
            pointer.notify_absolute_motion(GLib.get_monotonic_time(), x + actor.width / 2, y + actor.height / 2);
        };
        const click = async (actor, button = 1) => {
            move(actor);
            await delay(120);
            for (const state of [Clutter.ButtonState.PRESSED, Clutter.ButtonState.RELEASED])
                pointer.notify_button(GLib.get_monotonic_time(), button, state);
            await delay(120);
        };
        const keyboard = global.stage.get_context().get_backend().get_default_seat()
            .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        const key = async (symbol, state) => {
            keyboard.notify_keyval(GLib.get_monotonic_time(), symbol, state);
            await delay(120);
        };
        const alt = down => key(Clutter.KEY_Alt_L, down ? Clutter.KeyState.PRESSED : Clutter.KeyState.RELEASED);
        const drag = async (from, to, cancel = false, dropY = 95) => {
            move(from);
            await delay(140);
            pointer.notify_button(GLib.get_monotonic_time(), 1, Clutter.ButtonState.PRESSED);
            await delay(100);
            if (to)
                move(to);
            else
                pointer.notify_absolute_motion(GLib.get_monotonic_time(), global.get_pointer()[0], dropY);
            await delay(200);
            if (cancel) {
                await key(Clutter.KEY_Escape, Clutter.KeyState.PRESSED);
                await key(Clutter.KEY_Escape, Clutter.KeyState.RELEASED);
            }
            pointer.notify_button(GLib.get_monotonic_time(), 1, Clutter.ButtonState.RELEASED);
            await delay(160);
        };
        const [first] = host().entries;
        check(first.key.startsWith('tray:tray-fixture-'), 'Missing stable tray ID');
        const fixture = Gio.Subprocess.new(['gjs', '-m', this.path + '/window.js'], Gio.SubprocessFlags.NONE);
        await until(() => global.display.focus_window?.get_title() === 'Panel fixture', 'No focused app');
        const window = global.display.focus_window;
        move(panel);
        await delay(160);
        await alt(true);
        await drag(icons[1], null, true);
        check(icons[1].mapped && icons[1].opacity === 255, 'Escape left a hidden or dim icon');
        const appearance = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
        appearance.set_double('text-scaling-factor', 1.5);
        await until(() => panel.height > 32, 'Panel did not follow text scale');
        await delay(350);
        await drag(icons[1], null, false, 2 * panel.height - 2);
        await alt(false);
        check(icons[1].mapped, 'Short drag hid an icon on the taller panel');
        move(panel);
        await alt(true);
        await drag(icons[1], null, false, 2 * panel.height + 2);
        await alt(false);
        appearance.reset('text-scaling-factor');
        await until(() => panel.height === 24, 'Panel height did not reset');
        await until(() => !icons[1].mapped, 'Drag down did not hide');
        move(panel);
        await delay(100);
        await alt(true);
        await until(() => icons[1].mapped, 'Could not reveal dragged-away app');
        await click(icons[1]);
        await drag(icons[2], icons[0], true);
        check(tray.get_child_at_index(1) === icons[0].container, 'Escape did not cancel drag');
        let shifted = false;
        const slide = icons[1].connect('notify::translation-x', actor => {
            shifted ||= actor.translation_x !== 0;
        });
        await drag(icons[2], icons[1]);
        icons[1].disconnect(slide);
        check(shifted && icons[1].translation_x === 0, 'Neighbor did not slide into place');
        check(tray.get_child_at_index(2) === icons[2].container, 'Alt-drag did not move tray icon');
        await click(icons[0], 3);
        await click(icons[1]);
        await capture('editing');
        await alt(false);
        await until(() => host()._toggle.mapped && !icons[0].mapped && !icons[1].mapped &&
            icons[2].mapped, 'Collapsed or hidden item still visible');
        check(!icons.some(icon => icon.menu.isOpen), 'Editing opened app menu');
        await capture('collapsed');
        await click(host()._toggle);
        await until(() => icons[0].mapped && !icons[1].mapped, 'Chevron did not reveal collapsed app');
        await until(() => host()._toggle.child.rotation_angle_z === 180, 'Chevron did not turn');
        await alt(true);
        move(panel);
        await until(() => icons[1].mapped, 'Alt did not reveal hidden app');
        await click(icons[1]);
        await click(icons[0], 3);
        await drag(icons[2], icons[1]);
        await alt(false);
        await until(() => !host()._toggle.visible && icons.every(i => i.mapped),
            'Alt-click did not restore tray');
        check(tray.get_child_at_index(2) === icons[1].container, 'Second drag did not restore order');
        const dnd = quickSettings._doNotDisturb;
        await until(() => dnd.mapped, 'Missing Do Not Disturb indicator');
        await alt(true);
        await click(dnd);
        await alt(false);
        await until(() => !dnd.mapped && !quickSettings.menu.isOpen, 'Could not hide system indicator');
        move(panel);
        await delay(120);
        await alt(true);
        await until(() => dnd.mapped, 'Stationary Alt did not reveal system indicator');
        await click(dnd);
        await alt(false);
        check(dnd.mapped && !quickSettings.menu.isOpen, 'Could not restore system indicator');
        window.delete(global.get_current_time());
        await fixture.wait_check_async(null);
        quickSettings.grab_key_focus();
        await alt(true);
        for (const sym of [Clutter.KEY_Down, Clutter.KEY_h]) {
            await key(sym, Clutter.KeyState.PRESSED);
            await key(sym, Clutter.KeyState.RELEASED);
        }
        await alt(false);
        await until(() => !dnd.mapped, 'Keyboard system visibility failed');
        await alt(true);
        await click(dnd);
        await alt(false);
        check(dnd.mapped, 'Keyboard-hidden indicator not restored');
        icons[0].grab_key_focus();
        await alt(true);
        for (const sym of [Clutter.KEY_Right, Clutter.KEY_Left]) {
            await key(sym, Clutter.KeyState.PRESSED);
            await key(sym, Clutter.KeyState.RELEASED);
            check(tray.get_child_at_index(sym === Clutter.KEY_Right ? 2 : 1) === icons[0].container,
                'Keyboard reorder failed');
        }
        await alt(false);
        print('TRAY Alt-drag, Escape, hide, chevron and restore verified');
        const saved = JSON.stringify([...host()._layout]);
        const occupied = panel._rightBox.get_children().filter(c => c.visible && c !== tray)
            .reduce((width, actor) => width + actor.get_preferred_width(-1)[1], 0);
        const pressure = new St.Widget({width: panel.width / 2 - occupied - 68});
        panel._rightBox.insert_child_at_index(pressure, 0);
        await until(() => host()._toggle.mapped && icons.filter(i => i.mapped).length === 1,
            'Crowded tray did not fold');
        const seen = new Set(icons.filter(i => i.mapped));
        for (let i = 0; i < 2; i++) {
            await click(host()._toggle);
            await delay(200);
            icons.filter(icon => icon.mapped).forEach(icon => seen.add(icon));
        }
        check(seen.size === 3, 'Overflow left unreachable icons');
        await capture('overflow');
        pressure.destroy();
        await until(() => !host()._toggle.visible && icons.every(i => i.mapped),
            'Tray did not expand when space returned');
        check(saved === JSON.stringify([...host()._layout]), 'Overflow changed saved layout');
        print('TRAY automatic overflow, paging and recovery verified');
        move(icons[1]);
        await until(() => icons[1].hover && !icons[0].hover && !icons[2].hover, 'Shared hover');
        await delay(200);
        await capture('hover');
        await click(icons[1]);
        const menu = icons[1].menu;
        const action = () => menu._getMenuItems().find(item => item.label?.text === 'Hide examples');
        await until(() => menu.isOpen && action()?.mapped, 'DBusMenu did not load');
        await delay(300);
        await capture('menu');
        await click(action());
        await until(() => !tray.visible && GLib.file_test(GLib.get_home_dir() + '/activated',
            GLib.FileTest.EXISTS), 'Action or passive status failed');
        print('TRAY native clients, placement, spacing, hover, menu, action and passive state verified');
        extensionManager.disableExtension('tray@a5os');
        await until(() => !panel._rightBox.get_children().some(c => c.has_style_class_name('a5os-tray')),
            'Tray not removed');
        extensionManager.enableExtension('tray@a5os');
        await until(() => host()?._buttons?.size === 3, 'Clients did not return');
        print('TRAY disable and re-registration verified');
        const launcher = new Gio.SubprocessLauncher({flags: Gio.SubprocessFlags.NONE});
        launcher.setenv('GDK_BACKEND', 'x11', true);
        const legacy = launcher.spawnv(['/usr/bin/python3', '-I', this.path + '/legacy.py']);
        try {
            await until(() => host()._legacy.size === 1, 'XEmbed client missing');
            const button = [...host()._legacy.values()][0];
            await until(() => button.mapped, 'XEmbed client unmapped');
            await delay(350);
            await click(button);
            await until(() => !host()._legacy.size, 'XEmbed activation failed');
            print('TRAY XEmbed activation and removal verified');
        } finally {
            legacy.force_exit();
        }
    }

    disable() {}
}
