import AccountsService from 'gi://AccountsService';
import Atk from 'gi://Atk';
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import {AuthPrompt} from 'resource:///org/gnome/shell/gdm/authPrompt.js';
import * as GnomeSession from 'resource:///org/gnome/shell/misc/gnomeSession.js';
import * as Signals from 'resource:///org/gnome/shell/misc/signals.js';
import * as SystemActions from 'resource:///org/gnome/shell/misc/systemActions.js';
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
    clear() {}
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

// Exercise Shell's real animation and cleanup paths on the private display.
// The simulated prompt has no PAM connection and never submits a response.
async function checkRelock(shield) {
    // Shell inhibits animations when it renders in software, as in a container.
    if (!St.Settings.get().enable_animations)
        St.Settings.get().uninhibit_animations();
    check(St.Settings.get().enable_animations, 'Animations are off');
    const accessibility = new Gio.Settings({schema_id: 'org.gnome.desktop.a11y.interface'});
    const cycle = async ({reduce = false, animateLock = false, animateExit = true, captureName} = {}) => {
        accessibility.set_string('reduced-motion', reduce ? 'reduce' : 'no-preference');
        await until(() => (St.Settings.get().reduced_motion === St.ReducedMotion.REDUCE) === reduce,
            'Motion preference did not apply');
        shield._becomeModal();
        const dialog = new UnlockDialog(shield._lockDialogGroup);
        shield._dialog = dialog;
        dialog.open();
        const prompt = dialog._authPrompt;
        check(prompt._userVerifier instanceof Verifier, 'Expected simulated verifier');
        prompt._account.text = 'mira';
        shield.activate(animateLock);
        await until(() => shield.active, 'Repeated lock did not become active');
        shield._shortLightbox.lightOff();
        const entry = prompt._passwordEntry;
        await until(() => entry.mapped && entry.reactive && entry.has_allocation() &&
            entry.get_paint_opacity() === 255, 'Password entry is missing or transparent after wake');
        checkBounds(entry);
        check(prompt.contains(global.stage.key_focus), 'Prompt lost focus after wake');
        if (captureName)
            await capture(captureName);
        shield.deactivate(animateExit);
        const property = reduce ? 'opacity' : 'translation-y';
        if (animateExit)
            check(shield._lockDialogGroup.get_transition(property), 'Missing unlock animation');
        else
            check(!shield._dialog, 'Instant unlock started an animation');
        await until(() => !shield._dialog && !shield.active, 'Unlock did not finish');
        check(shield._lockScreenState === MessageTray.State.HIDDEN && !shield._lockScreenGroup.visible,
            'Unlock left the lock screen in an unfinished transition');
    };

    await cycle();
    await cycle({captureName: 'relock'});
    await cycle({reduce: true, animateLock: true});
    await cycle({reduce: true});
    await cycle({animateLock: true, animateExit: false});
    accessibility.reset('reduced-motion');
}

function logind(method, parameters = null) {
    return Gio.DBus.session.call_sync('org.freedesktop.login1', '/test', 'org.a5os.LockTest', method,
        parameters, null, Gio.DBusCallFlags.NONE, 2000, null).deepUnpack();
}

// Ask for a lock in every way there is, at many moments around an unlock. The
// session has to end up locked, and logind has to know.
async function checkRequests(shield) {
    const send = (name, value) => logind('Send', new GLib.Variant('(sb)', [name, value]));
    const describe = () => JSON.stringify({
        locked: shield.locked, hint: logind('State')[0], state: shield._lockScreenState, dialog: !!shield._dialog,
        grab: !!shield._grab, visible: shield.actor.visible, mode: Main.sessionMode.currentMode,
        windows: global.window_group.visible,
    });
    const covered = () => shield.locked && logind('State')[0] && shield._dialog && shield._grab && shield.actor.visible &&
        Main.sessionMode.currentMode === 'unlock-dialog' && !global.window_group.visible &&
        [MessageTray.State.SHOWING, MessageTray.State.SHOWN].includes(shield._lockScreenState);
    const open = () => !shield.locked && !logind('State')[0] && !shield._dialog && !shield._grab && !shield.actor.visible &&
        !shield.active && !shield._lockTimeoutId && Main.sessionMode.currentMode !== 'unlock-dialog' &&
        shield._lockScreenState === MessageTray.State.HIDDEN;
    const unlockAfterLock = async animate => {
        shield.lock(false);
        await until(covered, `The first lock failed ${describe()}`);
        await delay(30);
        shield.deactivate(animate);
    };
    const finish = async what => {
        shield.deactivate(false);
        await until(open, `${what}: the desktop did not come back ${describe()}`);
        // Shell must hold off sleep again while nothing is locked.
        await until(() => logind('State')[1], `${what}: nothing delays sleep`);
    };
    await until(() => Extension.lookupByUUID('screensaver@a5os')?.enabled &&
        Main.actionMode === Shell.ActionMode.NORMAL && !shield.activationTime, 'Desktop did not return');
    const saver = Extension.lookupByUUID('screensaver@a5os');
    saver._show(false);
    await until(() => saver._root?.mapped, 'Screensaver did not start before lock');
    shield.lock(true);
    await until(() => covered() && !saver._root, 'Screensaver blocked lock');
    await finish('screensaver');
    print('LOCK REQUEST animated screensaver yielded to the shield');
    const requests = {
        'lock-session': () => send('Lock', true),
        'suspend': () => send('PrepareForSleep', true),
        'ScreenSaver.Lock': () => Gio.DBus.session.call('org.gnome.Shell.ScreenShield', '/org/gnome/ScreenSaver',
            'org.gnome.ScreenSaver', 'Lock', null, null, Gio.DBusCallFlags.NONE, -1, null, null),
        'without animation': () => shield.lock(false),
    };
    const moments = [0, 10, 40, 80, 120, 160, 200, 230, 245, 255, 270, 300, 400, 600];
    for (const [name, request] of Object.entries(requests)) {
        const passed = [];
        for (const ms of moments) {
            const what = `${name} ${ms} ms into an unlock`;
            await unlockAfterLock(true); // eslint-disable-line no-await-in-loop
            if (ms)
                await delay(ms); // eslint-disable-line no-await-in-loop
            const inhibited = logind('State')[1];
            request();
            await delay(450); // eslint-disable-line no-await-in-loop
            check(covered(), `${what} was lost ${describe()}`);
            check(name !== 'suspend' || ms < 40 || inhibited, `${what}: nothing delayed sleep`);
            // Someone touches a key or the mouse. No password.
            if (shield._becameActiveId)
                shield._onUserBecameActive();
            await delay(30); // eslint-disable-line no-await-in-loop
            check(covered(), `${what}: activity opened the desktop ${describe()}`);
            if (name === 'suspend')
                send('PrepareForSleep', false);
            await finish(what); // eslint-disable-line no-await-in-loop
            passed.push(ms);
        }
        print('LOCK REQUEST', name, 'locked at', passed.join(' '), 'ms');
    }
    for (const ms of [0, 60, 120, 200, 240, 300]) {
        // The idle timer starts a lock that only comes later.
        await unlockAfterLock(true); // eslint-disable-line no-await-in-loop
        if (ms)
            await delay(ms); // eslint-disable-line no-await-in-loop
        shield._onStatusChanged(GnomeSession.PresenceStatus.IDLE);
        await delay(450); // eslint-disable-line no-await-in-loop
        check(shield._lockTimeoutId || shield.locked, `Idle ${ms} ms into an unlock forgot to lock ${describe()}`);
        shield._onUserBecameActive();
        await finish(`idle at ${ms} ms`); // eslint-disable-line no-await-in-loop
        // A screen saver without a lock may not leave Shell between two modes.
        await unlockAfterLock(true); // eslint-disable-line no-await-in-loop
        if (ms)
            await delay(ms); // eslint-disable-line no-await-in-loop
        shield.activate(true);
        await delay(450); // eslint-disable-line no-await-in-loop
        check(shield._lockScreenState === MessageTray.State.SHOWN && shield._dialog, `Screen saver at ${ms} ms ${describe()}`);
        await finish(`screen saver at ${ms} ms`); // eslint-disable-line no-await-in-loop
    }
    print('LOCK REQUEST idle and screen saver keep their lock and mode');
    // Handlers of the signals that an unlock emits half way.
    for (const signal of ['wake-up-screen', 'locked-changed', 'active-changed']) {
        shield.lock(false);
        await until(covered, 'The first lock failed'); // eslint-disable-line no-await-in-loop
        const id = shield.connect(signal, () => {
            shield.disconnect(id);
            shield.lock(false);
        });
        shield.deactivate(true);
        await delay(450); // eslint-disable-line no-await-in-loop
        check(covered(), `A lock from ${signal} was lost ${describe()}`);
        await finish(signal); // eslint-disable-line no-await-in-loop
    }
    // The fade to black after a manual lock may not hit an unlocked desktop.
    shield.lock(true);
    await until(() => shield._lockScreenState === MessageTray.State.SHOWN, 'Not shown');
    shield.deactivate(false);
    await delay(700);
    check(open() && !shield._shortLightbox.visible, `An unlocked desktop went black ${describe()}`);
    // Waking locks a session that is open, whatever happened before sleep.
    await finish('fade');
    send('PrepareForSleep', false);
    await until(covered, `An open session stayed open on waking ${describe()}`);
    await finish('waking');
    // A program of this account cannot switch the lock off.
    const lockdown = new Gio.Settings({schema_id: 'org.gnome.desktop.lockdown'});
    lockdown.set_boolean('disable-lock-screen', true);
    shield.lock(false);
    await until(covered, `disable-lock-screen prevented a lock ${describe()}`);
    await finish('disable-lock-screen');
    check(SystemActions.getDefault().canLockScreen, 'disable-lock-screen removed the lock action');
    lockdown.reset('disable-lock-screen');
    // A lock that fails must end the session, never leave the desktop open.
    for (const failure of [() => { throw new Error('Simulated failure'); }, () => false]) {
        let reason = null;
        shield._endSession = text => (reason = text);
        shield._ensureUnlockDialog = failure;
        shield.lock(false);
        check(reason, 'A failed lock left the desktop open');
        delete shield._ensureUnlockDialog;
        delete shield._endSession;
        shield._isLocked = false;
        shield.deactivate(false);
        await delay(50); // eslint-disable-line no-await-in-loop
    }
    print('LOCK REQUEST handlers, fade, waking, disable-lock-screen and failures are covered');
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
    // Shell also constructs fresh dialogs during relock and suspend. Have all
    // of them look up the same fictional account as the mock verifier.
    GLib.get_user_name = user.get_user_name;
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
            check(prompt._brand.width === 104 && prompt._brand.height === 73 &&
                prompt._passwordEntry.width === 336 && prompt._passwordEntry.height === 68,
                'Wordmark or password field size differs from sign-in');
            check(x + 168 === global.stage.width / 2 && bx + 52 === x + 168 &&
                y === global.stage.height / 2 + 11 && y - by === 101,
                'Sign-in and unlock positions differ');
        };
        checkForm();
        check(!prompt._userWell.visible, 'Unexpected avatar');
        await capture('prompt');
        const prefs = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
        const logo = prompt._brand.child;
        prefs.set_string('accent-color', 'slate');
        await until(() => prompt._brand.child !== logo, 'Unlock accent did not update');
        await delay(350);
        await capture('slate');
        prefs.reset('accent-color');
        tap(Clutter.KEY_a);
        await until(() => prompt._passwordEntry.get_text().length === 1, 'No keyboard input');
        check(prompt._passwordEntry.clutter_text.get_password_char(), 'Input is not masked');
        checkForm();
        await capture('masked');
        tap(Clutter.KEY_Escape);
        await until(() => !prompt._passwordEntry.get_text(), 'Escape did not clear the field');
        // Nor may an earlier error leave its red border on an empty field.
        prompt._onVerificationFailed({serviceName: 'fixture', canRetry: true});
        check(prompt._passwordEntry.style.includes('border-color'), 'A failed attempt is not marked');
        prompt.cancel();
        check(!prompt._passwordEntry.style.includes('border-color'), 'Cancelling kept the mark of an error');
        // The failure animation may still be moving the field after cancel.
        await until(() => !prompt._entryArea.get_transition('translation-x') &&
            prompt._entryArea.translation_x === 0, 'Password field did not settle');
        checkForm();
        dialog.popModal();
        Main.sessionMode.popMode('unlock-dialog');
        dialog.destroy();
        shield._dialog = null;
        shield.actor.hide();
        await checkRelock(shield);
        // Time does not depend on the size.
        if (GLib.getenv('SIZE') === '1280x720')
            await checkRequests(shield);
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
    const prefs = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
    prefs.set_string('accent-color', 'slate');
    await until(() => mark.style.includes('slate.svg'), 'Clock accent did not update');
    await delay(350);
    await capture('slate');
    prefs.reset('accent-color');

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

    // Load the high-contrast theme in the desktop mode that owns it.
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
