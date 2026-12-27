import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {OsdWindowManager} from 'resource:///org/gnome/shell/ui/osdWindow.js';

const prefix = GLib.getenv('OSD_TEST');
const wait = ms => new Promise(resolve =>
    GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, ms, resolve));
const icon = name => Gio.Icon.new_for_string(name + '-symbolic');

function check(ok, message) {
    if (!ok)
        throw new Error(message);
}

async function until(test, message) {
    for (let count = 0; count < 80; count++) {
        if (test())
            return;
        await wait(50);
    }
    throw new Error(message);
}

async function capture(name) {
    await wait(250);
    const file = Gio.File.new_for_path(`${prefix}-${name}.png`);
    const stream = file.create(Gio.FileCreateFlags.NONE, null);
    await new Shell.Screenshot().screenshot(false, stream);
    stream.close(null);
}

async function shortcuts(window) {
    const extension = Extension.lookupByUUID('osd@a5os');
    const scale = {value: 0.6};
    const speaker = {description: 'Speakers', volume: 74, get_ports: () => []};
    const unplugged = {get_ports: () => ['line-out']};
    const headset = {description: 'Headphones', volume: 20, is_muted: true, get_ports: () => []};
    let current = speaker;
    // Replace both targets before sending any virtual keyboard events.
    extension._brightness = {globalScale: scale};
    extension._mixer = {
        get_sinks: () => [speaker, unplugged, headset],
        get_default_sink: () => current,
        set_default_sink: sink => (current = sink),
        lookup_device_from_stream: () => ({port_available: false}),
        get_vol_max_norm: () => 100,
    };
    const seat = global.stage.context.get_backend().get_default_seat();
    const keyboard = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
    const chord = async (mod, key) => {
        for (const sym of [mod, key])
            keyboard.notify_keyval(GLib.get_monotonic_time(), sym, Clutter.KeyState.PRESSED);
        for (const sym of [key, mod])
            keyboard.notify_keyval(GLib.get_monotonic_time(), sym, Clutter.KeyState.RELEASED);
        await wait(100);
    };
    await chord(Clutter.KEY_Alt_L, 0x1008ff02); // XF86MonBrightnessUp
    check(scale.value === 0.61, 'Alt+Brightness Up');
    await chord(Clutter.KEY_Alt_L, 0x1008ff03); // XF86MonBrightnessDown
    check(scale.value === 0.6, 'Alt+Brightness Down');
    scale.value = 0;
    await chord(Clutter.KEY_Alt_L, 0x1008ff03);
    check(scale.value === 0, 'Brightness below zero');
    await chord(Clutter.KEY_Super_L, 0x1008ff12); // XF86AudioMute
    check(current === headset && headset.is_muted && window._label.text === 'Headphones',
        'Output selection or mute preservation failed');
    await chord(Clutter.KEY_Super_L, 0x1008ff12);
    check(current === speaker && window._label.text === 'Speakers', 'Output cycle failed');
    extension._mixer.get_sinks = () => [];
    await chord(Clutter.KEY_Super_L, 0x1008ff12);
    check(window._label.text === 'Audio output unavailable', 'Missing output handling');
    print('OSD virtual Alt+Brightness and Super+Mute passed with simulated devices');
}

async function run() {
    const manager = Main.osdWindowManager;
    const native = OsdWindowManager.prototype._showOsdWindow;
    await until(() => !Main.layoutManager._startingUp && manager._showOsdWindow !== native,
        'Extension did not start');
    Main.overview.hide();
    await until(() => !Main.overview.visible, 'Overview still visible');
    await wait(300);
    const window = manager._osdWindows[0];
    const box = window._hbox;
    const children = box.get_n_children();
    const reading = () => box.get_last_child().text;
    const styled = name => box.has_style_class_name(name);
    const show = (name, level, label = null, max = 1) =>
        manager.showAll(icon(name), label, level, max);
    const verify = (label, text) => {
        check(window.visible && styled('a5os-osd') && box.get_n_children() === children + 1,
            'Missing or duplicate overlay');
        check(window._label.text === label && reading() === text,
            `Expected ${label} ${text}, got ${window._label.text} ${reading()}`);
        check(box.width < global.stage.width, 'Overlay overflow');
    };

    async function measure(level, kind) {
        const start = GLib.get_monotonic_time();
        let painted = 0;
        const id = global.stage.connect('after-paint', () => {
            if (!painted && box.mapped && box.get_paint_opacity())
                painted = GLib.get_monotonic_time();
        });
        show('audio-volume-high', level);
        await until(() => painted, 'No visible OSD frame');
        global.stage.disconnect(id);
        print(`OSD ${kind} request to first visible frame ${(painted - start) / 1000} ms`);
    }

    await measure(0.71, 'first');
    await measure(0.72, 'repeat');
    await capture('volume');
    verify('Volume', '72%');
    check(styled('osd-dark'), 'Dark style unavailable');
    const value = box.get_last_child();
    for (let i = 0; i <= 100; i++)
        show('audio-volume-medium', i / 100);
    verify('Volume', '100%');
    check(box.get_last_child() === value, 'Recreated reading on repeat');
    show('audio-volume-muted', 0);
    await capture('mute');
    verify('Volume', 'Muted');
    show('microphone-sensitivity-muted', 0);
    await capture('mic-muted');
    verify('Microphone', 'Muted');
    show('microphone-sensitivity-medium', 0.51);
    await capture('mic');
    verify('Microphone', '51%');
    const device = 'USB audio interface with a very long output description';
    show('audio-volume-overamplified', 1.24, device, 1.5);
    await capture('boost');
    verify(device, '124%');
    check(window._level.maximum_value === 1.5, 'Lost amplified range');
    show('input-touchpad', null, 'Touchpad');
    check(box.get_n_children() === children && !styled('a5os-osd'), 'Leaked onto stock OSD');
    await shortcuts(window);

    const settings = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
    settings.set_string('color-scheme', 'prefer-light');
    await until(() => Main.getStyleVariant() === 'light', 'Light scheme unavailable');
    await wait(700);
    manager.show(icon('display-brightness'), null, {0: {level: 0.63}});
    await capture('brightness');
    verify('Brightness', '63%');
    check(styled('osd-light'), 'Light style unavailable');
    show('keyboard-brightness', 0);
    verify('Keyboard brightness', '0%');
    const a11y = new Gio.Settings({schema_id: 'org.gnome.desktop.a11y.interface'});
    a11y.set_boolean('high-contrast', true);
    await until(() => St.Settings.get().high_contrast, 'High contrast unavailable');
    await wait(500);
    show('audio-volume-low', 0.22);
    await capture('contrast');
    verify('Volume', '22%');
    check(!styled('osd-dark') && !styled('osd-light'), 'Overrode high contrast');

    Main.extensionManager.disableExtension('osd@a5os');
    await until(() => manager._showOsdWindow === native, 'Native hook not restored');
    check(box.get_n_children() === children && !styled('a5os-osd') && !window._label.visible,
        'Visible OSD not restored');
    show('audio-volume-medium', 0.5);
    check(!window._label.visible && !styled('a5os-osd'), 'Stock OSD still decorated');
    Main.extensionManager.enableExtension('osd@a5os');
    await until(() => manager._showOsdWindow !== native, 'Extension not re-enabled');
    show('audio-volume-medium', 0.5);
    verify('Volume', '50%');
    await until(() => !window.visible, 'Overlay never hid');
    print(`OSD PASS ${global.stage.width} × ${global.stage.height} levels, repeats, theme, restoration and timeout`);
}

export default class Test extends Extension {
    enable() {
        if (prefix && global.backend.is_headless() && GLib.getenv('WAYLAND_DISPLAY') === 'osd-test')
            run().catch(logError).finally(() => {
                Gio.bus_own_name_on_connection(Gio.DBus.session, 'org.a5os.OsdTest.Done',
                    Gio.BusNameOwnerFlags.NONE, null, null);
            });
    }

    disable() {}
}
