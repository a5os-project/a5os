import AccountsService from 'gi://AccountsService';
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Gio from 'gi://Gio';
import Shell from 'gi://Shell';
import {AuthPrompt} from 'resource:///org/gnome/shell/gdm/authPrompt.js';
import {LoginDialog} from 'resource:///org/gnome/shell/gdm/loginDialog.js';
import {MessageType} from 'resource:///org/gnome/shell/gdm/userVerifier.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as Signals from 'resource:///org/gnome/shell/misc/signals.js';

const fixture = {
    is_loaded: true, locked: false,
    get_user_name: () => 'fixture',
    get_real_name: () => 'Alex',
    get_icon_file: () => null,
    is_logged_in: () => false,
    is_local_account: () => true,
    is_system_account: () => false,
    connectObject() {},
};
const multi = GLib.getenv('MULTI') === '1';
const accounts = [fixture];
if (multi)
    accounts.push({...fixture, get_real_name: () => 'Morgan', get_user_name: () => 'other',
        get_icon_file: () => GLib.getenv('SRC') + '/backgrounds/a5os/horizon-day.jpg'});
const users = {is_loaded: true, list_users: () => accounts, connectObject() {}};

function check(condition, message) {
    if (!condition)
        throw new Error(message);
}

class Verifier extends Signals.EventEmitter {
    needsUsername() { return true; }
    cancelRequested() { return false; }
    reset() {}
    cancel() {}
    clear() {}
    destroy() {}
    async begin(name, hold) {
        check(accounts.some(user => user.get_user_name() === name), 'Expected a mock account');
        hold?.release();
        GLib.idle_add_once(GLib.PRIORITY_DEFAULT, () => this.emit('ask-question', {
            serviceName: 'fixture', question: 'Password:', secret: true,
            answerHandler: () => { throw new Error('No input expected'); },
        }));
    }
}

function checkNameOnly(widget) {
    const [width, height] = widget._avatar.get_transformed_size();
    check(!width || !height, 'Unexpected account portrait');
    bounds(widget._label);
}

function delay(ms) {
    return new Promise(resolve => GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, ms, resolve));
}

async function until(ready, message) {
    for (let i = 0; i < 100; i++) {
        if (ready())
            return;
        await delay(50);
    }
    throw new Error(message);
}

function bounds(actor) {
    const [x, y] = actor.get_transformed_position();
    const [w, h] = actor.get_transformed_size();
    check(actor.mapped && w > 0 && h > 0 && x >= 0 && y >= 0 &&
        x + w <= global.stage.width && y + h <= global.stage.height, `Clipped or hidden ${actor}`);
    return {x, y, w, bottom: y + h};
}

async function capture(name) {
    const file = Gio.File.new_for_path(`${GLib.getenv('OUT')}/${name}.png`);
    const stream = file.replace(null, false, Gio.FileCreateFlags.NONE, null);
    await new Shell.Screenshot().screenshot(false, stream);
    stream.close(null);
    print('PREVIEW captured', name);
}

async function run() {
    await until(() => !Main.layoutManager._startingUp && Main.screenShield._dialog?._userListLoaded,
        'GDM startup timed out');
    const dialog = Main.screenShield._dialog;
    const prompt = dialog._authPrompt;
    const back = prompt.cancelButton;
    // GDM fades in the entire dialog independently of its prompt and wordmark.
    await until(() => dialog.opacity === 255 && dialog._logoBin.get_first_child()?.mapped,
        'Dialog did not finish opening');
    const logo = bounds(dialog._logoBin);
    bounds(dialog._a11yMenuButton);
    const seat = global.stage.context.get_backend().get_default_seat();
    const keyboard = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
    const tap = sym => {
        for (const state of [Clutter.KeyState.PRESSED, Clutter.KeyState.RELEASED])
            keyboard.notify_keyval(GLib.get_monotonic_time(), sym, state);
    };

    async function checkPrompt(name) {
        await until(() => dialog._userName === name && !dialog._userSelectionBox.visible &&
            prompt._entry.mapped && prompt._entry.reactive && prompt._entry.get_paint_opacity() === 255,
            'Wrong account or prompt missing');
        check(prompt._userVerifier instanceof Verifier && prompt._entry === prompt._passwordEntry &&
            prompt._entry.contains(global.stage.key_focus) && !prompt._entry.text,
            'Expected an empty, focused mock password entry');
        checkNameOnly(prompt._userWell.child);
        const user = bounds(prompt._userWell.child);
        const entry = bounds(prompt._entry);
        check(user.bottom <= entry.y && entry.bottom < logo.y &&
            Math.abs(entry.x + entry.w / 2 - global.stage.width / 2) <= 1,
            'Prompt overlaps or is off center');
        bounds(prompt._nextButton);
    }

    if (!multi) {
        await checkPrompt('fixture');
        check(!back.opacity && !back.reactive && !back.can_focus, 'Unexpected initial Back action');
        await capture('prompt');
        tap(Clutter.KEY_Escape);
    }

    await until(() => dialog._userList.numItems() === accounts.length && !prompt.visible &&
        dialog._userSelectionBox.mapped && dialog._userSelectionBox.get_paint_opacity() === 255 &&
        dialog._userList.contains(global.stage.key_focus),
        'Expected the native chooser');
    await delay(300);
    for (const user of accounts)
        checkNameOnly(dialog._userList.getItemFromUserName(user.get_user_name())._userWidget);
    const list = bounds(dialog._userList);
    const alternate = bounds(dialog._notListedButton);
    check(list.bottom < alternate.y && alternate.bottom < logo.y, 'Chooser overlaps');
    await capture('chooser');

    if (multi)
        tap(Clutter.KEY_Down);
    const selected = multi ? 'other' : 'fixture';
    await until(() => dialog._userList.getItemFromUserName(selected).has_key_focus(),
        'Wrong keyboard selection');
    tap(Clutter.KEY_Return);
    await checkPrompt(selected);
    check(back.opacity === 255 && back.reactive && back.can_focus, 'Back was not restored');
    bounds(back);
    prompt._userVerifier.emit('show-message', {
        message: 'Please try again.\nCheck your keyboard layout.', type: MessageType.ERROR,
    });
    await delay(200);
    const warning = bounds(prompt._message);
    check(prompt._message.opacity && warning.y >= bounds(prompt._entry).bottom &&
        warning.bottom < logo.y, 'Warning obscured');
    await capture('warning');
    print('PREVIEW done');
}

export default class Fixture extends Extension {
    enable() {
        check(GLib.getenv('GDM_GREETER_TEST') === '1' &&
            GLib.getenv('DBUS_SYSTEM_BUS_ADDRESS') === GLib.getenv('DBUS_SESSION_BUS_ADDRESS'),
            'Expected private bus');
        AuthPrompt.prototype._createUserVerifier = () => new Verifier();
        LoginDialog.prototype._getGreeterSessionProxy = () => {};
        LoginDialog.prototype._updateSessions = () => {};
        AccountsService.UserManager.get_default = () => users;
        const prev = LoginDialog.prototype._init;
        LoginDialog.prototype._init = function (...args) {
            prev.apply(this, args);
            this._userManager = users;
        };
        run().catch(error => console.error('PREVIEW failed', error));
    }
    disable() {}
}
