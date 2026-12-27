import AccountsService from 'gi://AccountsService';
import Atk from 'gi://Atk';
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import {AuthPrompt} from 'resource:///org/gnome/shell/gdm/authPrompt.js';
import * as Signals from 'resource:///org/gnome/shell/misc/signals.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as MessageTray from 'resource:///org/gnome/shell/ui/messageTray.js';
import {UnlockDialog} from 'resource:///org/gnome/shell/ui/unlockDialog.js';

function check(condition, message) {
    if (!condition)
        throw new Error(message);
}

const user = {
    is_loaded: true,
    get_user_name: () => 'fixture',
    get_real_name: () => 'Alex',
    get_icon_file: () => null,
    connectObject() {},
};

class Verifier extends Signals.EventEmitter {
    needsUsername() { return true; }
    cancelRequested() { return false; }
    reset() {}
    cancel() {}
    destroy() {}
    async begin(name, hold) {
        check(name === 'fixture', 'Expected the fictional account');
        hold?.release();
        GLib.idle_add_once(GLib.PRIORITY_DEFAULT, () => this.emit('ask-question', {
            serviceName: 'fixture', question: 'Password:', secret: true,
            answerHandler: () => { throw new Error('No input expected'); },
        }));
    }
}

function delay(ms) {
    return new Promise(resolve => GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, ms, resolve));
}

async function until(test, message) {
    for (let i = 0; i < 120; i++) {
        if (test())
            return;
        await delay(50);
    }
    throw new Error(message);
}

function checkBounds(actor) {
    const [x, y] = actor.get_transformed_position();
    const [width, height] = actor.get_transformed_size();
    check(actor.mapped && width > 0 && height > 0 && x >= 0 && y >= 0 &&
        x + width <= global.stage.width && y + height <= global.stage.height,
        `Clipped or hidden actor ${actor}`);
}

function checkClock(clock, mark) {
    check(mark.accessible_role === Atk.Role.STATIC && mark.accessible_name === 'A5OS' &&
        !mark.reactive && !mark.can_focus, 'Expected a named, non-interactive wordmark');
    let bottom = 0;
    for (const child of [mark, clock._time, clock._date, clock._hint]) {
        checkBounds(child);
        const [x, y] = child.get_transformed_position();
        const [width, height] = child.get_transformed_size();
        check(Math.abs(x + width / 2 - global.stage.width / 2) <= 1, 'Clock row off center');
        check(y >= bottom - 1, 'Clock rows overlap');
        bottom = y + height;
    }
}

async function capture(name) {
    const file = Gio.File.new_for_path(`${GLib.getenv('OUT')}/${name}.png`);
    const stream = file.replace(null, false, Gio.FileCreateFlags.NONE, null);
    await new Shell.Screenshot().screenshot(false, stream);
    stream.close(null);
    print('LOCK captured', name);
}

async function run() {
    await until(() => !Main.layoutManager._startingUp, 'Shell startup timed out');
    Main.overview.hide();
    await delay(500);
    const shield = Main.screenShield;
    check(shield && !shield._dialog && !shield.locked, 'Expected an idle private shield');
    AccountsService.UserManager.get_default = () => ({
        get_user: () => user, can_switch: () => true, has_multiple_users: true,
    });
    AuthPrompt.prototype._createUserVerifier = () => new Verifier();
    const seat = global.stage.context.get_backend().get_default_seat();
    const keyboard = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
    const tap = sym => {
        for (const state of [Clutter.KeyState.PRESSED, Clutter.KeyState.RELEASED])
            keyboard.notify_keyval(GLib.get_monotonic_time(), sym, state);
    };
    const desktopUnlock = GLib.getenv('G_RESOURCE_OVERLAYS');
    if (desktopUnlock) {
        const {PamPrompt} = await import('./unlock.js');
        PamPrompt.prototype._createUserVerifier = () => new Verifier();
    }
    const dialog = new UnlockDialog(shield._lockDialogGroup);
    dialog._userName = 'fixture';
    dialog.allowCancel = true;
    shield._dialog = dialog;
    dialog.show();
    shield.actor.show();
    if (desktopUnlock) {
        Main.sessionMode.pushMode('unlock-dialog');
        dialog.open();
        const prompt = dialog._authPrompt;
        check(prompt._userVerifier instanceof Verifier, 'Expected simulated authentication');
        prompt._account.text = 'mira';
        await delay(700);
        check(prompt.contains(global.stage.key_focus), 'Password did not get focus');
        for (const actor of [prompt._brand, prompt._passwordEntry, prompt._account])
            checkBounds(actor);
        const checkForm = () => {
            const [x, y] = prompt._passwordEntry.get_transformed_position();
            const [bx, by] = prompt._brand.get_transformed_position();
            check(prompt._brand.width === 224 && prompt._brand.height === 73 &&
                prompt._passwordEntry.width === 336 && prompt._passwordEntry.height === 68,
                'Wordmark or password field size differs from sign-in');
            check(x + 168 === global.stage.width / 2 && bx + 112 === x + 168 &&
                y === global.stage.height / 2 + 11 && y - by === 101,
                'Sign-in and unlock positions differ');
        };
        checkForm();
        check(!prompt._userWell.visible, 'Unexpected avatar');
        await capture('prompt');
        tap(Clutter.KEY_a);
        await delay(150);
        check(prompt._passwordEntry.get_text().length === 1, 'No keyboard input');
        check(prompt._passwordEntry.clutter_text.get_password_char(), 'Input is not masked');
        checkForm();
        await capture('masked');
        tap(Clutter.KEY_Escape);
        await delay(400);
        check(!prompt._passwordEntry.get_text(), 'Escape did not clear the field');
        checkForm();
        dialog.popModal();
        Main.sessionMode.popMode('unlock-dialog');
        dialog.destroy();
        shield._dialog = null;
        shield.actor.hide();
        print('LOCK PASS');
        return;
    }
    const clock = dialog._clock;
    const original = clock.get_children();
    const originalStyle = clock.style_class;
    const marks = () => clock.get_children().filter(c => c.has_style_class_name('a5os-lock-wordmark'));
    check(!marks().length, 'Unexpected decoration in the desktop mode');
    Main.sessionMode.pushMode('unlock-dialog');
    await until(() => marks().length && clock._hint.opacity === 255, 'Missing wordmark or hint');
    check(marks().length === 1, 'Expected one wordmark');
    const [mark] = marks();
    checkClock(clock, mark);
    const normalWidth = mark.width;
    const normalHintHeight = clock._hint.height;
    const compact = Math.min(global.stage.width, global.stage.height) <= 720;
    check(clock.has_style_class_name('a5os-lock-compact') === compact,
        'Unexpected clock layout for the virtual monitor');
    const margin = () => clock.get_theme_node().get_length('margin-top');
    const styled = margin();
    await capture('clock');

    const source = new MessageTray.Source({title: 'Mail', iconName: 'internet-mail'});
    Main.messageTray.add(source);
    source.addNotification(new MessageTray.Notification({
        source, title: 'Private subject', body: 'Private body', privacyScope: MessageTray.PrivacyScope.USER,
    }));
    const row = dialog._notificationsBox._sources.get(source);
    await until(() => row.sourceBox.mapped && row.sourceBox.has_allocation(),
        'Missing notification summary');
    check(!row.detailed, 'Private details exposed');
    await capture('summary');
    checkBounds(row.sourceBox);
    const scroll = dialog._notificationsBox._scrollView;
    check(row.sourceBox.get_transformed_position()[1] + row.sourceBox.height <=
        scroll.get_transformed_position()[1] + scroll.height, 'Notification summary clipped');
    check(clock._hint.get_transformed_position()[1] + clock._hint.height <=
        row.sourceBox.get_transformed_position()[1], 'Notification covers the hint');
    const notifications = new Gio.Settings({schema_id: 'org.gnome.desktop.notifications'});
    notifications.set_boolean('show-in-lock-screen', false);
    await until(() => !row.sourceBox.mapped, 'Notifications still visible after opt-out');
    source.destroy();
    notifications.reset('show-in-lock-screen');

    dialog.grab_key_focus();
    tap(Clutter.KEY_Return);
    await delay(900);
    check(!clock.visible && dialog._authPrompt?._userVerifier instanceof Verifier, 'Missing fake prompt');
    check(!mark.mapped, 'Wordmark stayed visible on the prompt');
    const account = dialog._authPrompt._userWell.child;
    checkBounds(account._label);
    check(!account._avatar.width || !account._avatar.height, 'Unexpected unlock avatar');
    checkBounds(dialog._authPrompt._entry);
    checkBounds(dialog._otherUserButton);
    check(dialog._authPrompt.contains(global.stage.key_focus), 'Prompt did not get focus');
    await capture('prompt');
    tap(Clutter.KEY_Escape);
    await delay(650);
    check(clock.visible && mark.mapped && !dialog._authPrompt, 'Cancellation did not restore the clock');
    global.settings.set_strv('disabled-extensions', ['lock@a5os']);
    await until(() => !marks().length && margin() !== styled, 'Stylesheet not removed');
    check(clock.style_class === originalStyle && original.every((c, i) => clock.get_child_at_index(i) === c),
        'Disabling did not restore the original actors');
    await capture('stock');
    global.settings.set_strv('disabled-extensions', []);
    await until(() => marks().length === 1 && margin() === styled, 'Re-enabling failed');
    Main.sessionMode.popMode('unlock-dialog');
    await until(() => !marks().length && !shield.locked, 'Leaving unlock-dialog failed');

    // Load Ubuntu's high-contrast theme in the desktop mode that owns it.
    const accessibility = new Gio.Settings({schema_id: 'org.gnome.desktop.a11y.interface'});
    const desktop = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
    desktop.set_double('text-scaling-factor', 1.25);
    accessibility.set_boolean('high-contrast', true);
    await until(() => St.Settings.get().high_contrast, 'High contrast did not activate');
    Main.sessionMode.pushMode('unlock-dialog');
    await until(() => marks().length === 1, 'Wordmark missing on second entry');
    await until(() => marks()[0].width > normalWidth && clock._hint.height > normalHintHeight,
        'Large text did not enlarge the wordmark and hint');
    const [largeMark] = marks();
    checkClock(clock, largeMark);
    check(largeMark.get_theme_node().get_background_color().alpha === 255,
        'High contrast wordmark needs an opaque background');
    await capture('contrast');
    Main.sessionMode.popMode('unlock-dialog');
    await until(() => !marks().length && !shield.locked, 'Second mode exit failed');
    accessibility.reset('high-contrast');
    desktop.reset('text-scaling-factor');
    dialog.destroy();
    shield._dialog = null;
    shield.actor.hide();
    print('LOCK PASS');
}

export default class Fixture extends Extension {
    enable() {
        check(global.backend.is_headless() && GLib.getenv('WAYLAND_DISPLAY') === 'lock-test' &&
            GLib.getenv('GSETTINGS_BACKEND') === 'keyfile' &&
            GLib.getenv('DBUS_SYSTEM_BUS_ADDRESS') === GLib.getenv('DBUS_SESSION_BUS_ADDRESS'),
            'Expected a private test session');
        run().catch(error => print('LOCK FAIL', error, error.stack));
    }

    disable() {}
}
