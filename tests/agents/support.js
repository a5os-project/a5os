// Shared helpers for the cases. Input goes through Mutter's virtual devices.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

export const narrow = () => global.stage.width < 440;
export const extension = () => Extension.lookupByUUID('agents@a5os');
export const wait = ms => new Promise(resolve =>
    GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, ms, resolve));

export function check(ok, message) {
    if (!ok)
        throw new Error(message);
}

export function equal(actual, expected, message) {
    const [a, b] = [actual, expected].map(value => JSON.stringify(value));
    check(a === b, `${message}: ${a} instead of ${b}`);
}

export async function until(test, message, ms = 8000) {
    for (const end = GLib.get_monotonic_time() + ms * 1000; GLib.get_monotonic_time() < end;) {
        if (test())
            return;
        await wait(30);
    }
    throw new Error(message);
}

export async function capture(name) {
    await wait(350);
    const file = Gio.File.new_for_path(`${GLib.getenv('AGENTS_SHOTS')}-${name}.png`);
    const stream = file.replace(null, false, Gio.FileCreateFlags.NONE, null);
    await new Shell.Screenshot().screenshot(false, stream);
    stream.close(null);
}

const desktop = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
const contrast = new Gio.Settings({schema_id: 'org.gnome.desktop.a11y.interface'});

// Run a function in the dark, light and high contrast styles.
export async function styles(callback) {
    for (const style of ['dark', 'light', 'contrast']) {
        desktop.set_string('color-scheme', style === 'light' ? 'prefer-light' : 'prefer-dark');
        contrast.set_boolean('high-contrast', style === 'contrast');
        await until(() => St.Settings.get().high_contrast === (style === 'contrast'), 'No contrast change');
        await wait(300);
        await callback(style);
    }
    contrast.set_boolean('high-contrast', false);
    desktop.set_string('color-scheme', 'prefer-dark');
    await wait(300);
}

export function connect() {
    return Gio.DBusConnection.new_for_address_sync(GLib.getenv('DBUS_SESSION_BUS_ADDRESS'),
        Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT |
        Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, null, null);
}

const seat = global.stage.context.get_backend().get_default_seat();
const device = type => seat.create_virtual_device(Clutter.InputDeviceType[type]);
const keyboard = device('KEYBOARD_DEVICE');
const pointer = device('POINTER_DEVICE');
const touch = device('TOUCHSCREEN_DEVICE');
const now = () => GLib.get_monotonic_time();

export function key(symbol, pressed) {
    keyboard.notify_keyval(now(), Clutter[`KEY_${symbol}`],
        pressed ? Clutter.KeyState.PRESSED : Clutter.KeyState.RELEASED);
}

export async function tap(...symbols) {
    for (const symbol of symbols) {
        key(symbol, true);
        await wait(15);
        key(symbol, false);
        await wait(60);
    }
}

export function middle(actor) {
    const [x, y] = actor.get_transformed_position();
    const [width, height] = actor.get_transformed_size();
    return [x + width / 2, y + height / 2];
}

// Wait until a new or moved actor has settled in the layout.
async function settled(actor) {
    let last = '';
    await until(() => {
        const place = actor.mapped && actor.get_transformed_position()[0] > 0 ? `${middle(actor)}` : '';
        const same = place && place === last;
        last = place;
        return same;
    }, 'An actor has no position');
}

export async function move(actor) {
    await settled(actor);
    pointer.notify_absolute_motion(now(), ...middle(actor));
    await wait(60);
}

export async function button(pressed) {
    pointer.notify_button(now(), Clutter.BUTTON_PRIMARY,
        pressed ? Clutter.ButtonState.PRESSED : Clutter.ButtonState.RELEASED);
    await wait(40);
}

export async function click(actor) {
    await move(actor);
    await button(true);
    await button(false);
}

export async function finger(actor) {
    await settled(actor);
    touch.notify_touch_down(now(), 0, ...middle(actor));
    await wait(40);
    touch.notify_touch_up(now(), 0);
    await wait(60);
}

// Texts of the visible labels inside an actor, in order.
export function texts(actor) {
    if (!actor.visible)
        return [];
    if (actor instanceof St.Label)
        return actor.text ? [actor.text] : [];
    if (actor instanceof St.Button && actor.label)
        return [actor.label];
    return actor.get_children().flatMap(texts);
}

export function inside(actor) {
    const [x, y] = actor.get_transformed_position();
    const [width, height] = actor.get_transformed_size();
    return width > 0 && x >= 0 && y >= 0 &&
        x + width <= global.stage.width + 1 && y + height <= global.stage.height + 1;
}

export const commands = () => {
    const [ok, bytes] = GLib.file_test(`${GLib.get_home_dir()}/commands`, GLib.FileTest.EXISTS)
        ? GLib.file_get_contents(`${GLib.get_home_dir()}/commands`) : [false];
    return ok ? new TextDecoder().decode(bytes).trim().split('\n') : [];
};

export const banners = () => Main.messageTray._bannerBin.get_children().flatMap(texts);
