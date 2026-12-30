import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Pango from 'gi://Pango';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import {MessageDialogContent} from 'resource:///org/gnome/shell/ui/dialog.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {ModalDialog} from 'resource:///org/gnome/shell/ui/modalDialog.js';
import {Avatar} from 'resource:///org/gnome/shell/ui/userWidget.js';

const prefix = GLib.getenv('PROMPT_TEST');
const wait = ms => new Promise(resolve =>
    GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, ms, resolve));

function check(condition, message) {
    if (!condition)
        throw new Error(message);
}

function checkBounds(actor) {
    const [x, y] = actor.get_transformed_position();
    const [width, height] = actor.get_transformed_size();
    check(actor.mapped && x >= 0 && y >= 0 && width > 0 && height > 0 &&
        x + width <= global.stage.width && y + height <= global.stage.height,
        `Clipped ${actor} at ${x},${y} (${width} × ${height})`);
}

async function capture(name) {
    const file = Gio.File.new_for_path(`${prefix}-${name}.png`);
    const stream = file.create(Gio.FileCreateFlags.NONE, null);
    await new Shell.Screenshot().screenshot(false, stream);
    stream.close(null);
}

function column(styleClass) {
    return new St.BoxLayout({
        style_class: styleClass,
        orientation: Clutter.Orientation.VERTICAL,
    });
}

// Model Shell 51's Polkit and network layouts with inert, empty controls.
// No account service, authentication session or network connection.
async function exercise(name, wifi = false) {
    const dialog = new ModalDialog({styleClass: 'prompt-dialog'});
    const header = new MessageDialogContent({
        title: wifi ? 'Authentication required' : 'Authentication Required',
        description: wifi
            ? 'Passwords or encryption keys are required to access the wireless network “Studio”'
            : 'Authentication is required to install software updates.',
    });
    dialog.contentLayout.add_child(header);
    let form = header;
    if (!wifi) {
        const body = new MessageDialogContent();
        dialog.contentLayout.add_child(body);
        const account = column('polkit-dialog-user-layout');
        const avatar = new Avatar(null, {});
        avatar.x_align = Clutter.ActorAlign.CENTER;
        avatar.update();
        account.add_child(avatar);
        account.add_child(new St.Label({style_class: 'polkit-dialog-user-label', text: 'Alex'}));
        body.add_child(account);
        form = column('prompt-dialog-password-layout');
        body.add_child(form);
    }
    const field = new St.PasswordEntry({
        style_class: 'prompt-dialog-password-entry',
        hint_text: 'Password', can_focus: true, x_align: Clutter.ActorAlign.CENTER,
    });
    form.add_child(field);
    const warning = wifi ? null : new St.Label({style_class: 'prompt-dialog-null-label'});
    if (!wifi) {
        warning.clutter_text.ellipsize = Pango.EllipsizeMode.NONE;
        warning.clutter_text.line_wrap = true;
        form.add_child(warning);
    }

    let cancelled = false;
    const cancel = dialog.addButton({
        label: 'Cancel', key: Clutter.KEY_Escape,
        action: () => {
            cancelled = true;
            dialog.close();
        },
    });
    const action = dialog.addButton({
        label: wifi ? 'Connect' : 'Authenticate', default: wifi,
        action: () => { throw new Error('Unexpected activation'); },
    });
    action.can_focus = action.reactive = false;
    dialog.setInitialKeyFocus(field);
    check(dialog.open(), 'Could not open dummy prompt');
    await wait(350);
    const card = dialog.contentLayout.get_parent();
    check(card.get_theme_node().get_length('spacing') === 12, 'Prompt stylesheet missing');
    check(field.contains(global.stage.key_focus), 'Missing initial entry focus');
    await capture(name);
    check(card.get_transformed_position()[0] >= 12, 'Missing edge margin');
    const group = Main.layoutManager.modalDialogGroup;
    const variant = St.Settings.get().high_contrast ? null : Main.getStyleVariant();
    for (const scheme of ['dark', 'light'])
        check(group.has_style_class_name(`a5os-prompts-${scheme}`) === (variant === scheme),
            `Incorrect ${scheme} style in ${name}`);
    for (const actor of [card, header, field, cancel, action])
        checkBounds(actor);

    if (name === 'polkit') {
        Main.extensionManager.disableExtension('prompts-theme@local');
        await wait(300);
        check(!group.has_style_class_name('a5os-prompts-dark') &&
            card.get_theme_node().get_length('spacing') !== 12, 'Did not restore stock theme');
        Main.extensionManager.enableExtension('prompts-theme@local');
        await wait(300);
        check(group.has_style_class_name('a5os-prompts-dark') &&
            card.get_theme_node().get_length('spacing') === 12, 'Did not restore A5OS theme');
        check(field.contains(global.stage.key_focus), 'Lost focus during theme changes');
    }
    if (!wifi) {
        warning.style_class = 'prompt-dialog-error-label';
        warning.text = 'Authentication failed. Please try again.';
        cancel.grab_key_focus();
        await wait(200);
        check(cancel.has_key_focus(), 'Cancel cannot receive focus');
        checkBounds(warning);
        await capture(`${name}-error`);
    }
    const seat = global.stage.context.get_backend().get_default_seat();
    const keyboard = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
    for (const state of [Clutter.KeyState.PRESSED, Clutter.KeyState.RELEASED])
        keyboard.notify_keyval(GLib.get_monotonic_time(), Clutter.KEY_Escape, state);
    await wait(300);
    check(cancelled, 'Escape did not cancel');
}

async function run() {
    check(!Main.sessionMode.components.length, 'Expected a session without agents');
    while (Main.layoutManager._startingUp)
        await wait(100);
    Main.overview.hide();
    // Closing the overview takes the key focus away from a prompt opened early.
    while (Main.overview.visible)
        await wait(100);
    await wait(500);
    check(Main.getStyleVariant() === 'dark', 'Missing dark theme');
    await exercise('polkit');
    await exercise('wifi', true);
    const settings = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
    settings.set_string('color-scheme', 'prefer-light');
    await wait(500);
    check(Main.getStyleVariant() === 'light', 'Missing light theme');
    settings.set_double('text-scaling-factor', 1.25);
    await exercise('light');
    settings.reset('text-scaling-factor');
    const a11y = new Gio.Settings({schema_id: 'org.gnome.desktop.a11y.interface'});
    a11y.set_boolean('high-contrast', true);
    await wait(500);
    check(St.Settings.get().high_contrast, 'Missing high contrast');
    await exercise('contrast', true);
    Main.extensionManager.disableExtension('prompts-theme@local');
    a11y.set_boolean('high-contrast', false);
    await wait(300);
    const group = Main.layoutManager.modalDialogGroup;
    check(!group.has_style_class_name('a5os-prompts-light') &&
        !group.has_style_class_name('a5os-prompts-dark'), 'Style returned after disable');
    print(`PROMPTS PASS ${global.stage.width} × ${global.stage.height}`);
}

export default class Test extends Extension {
    enable() {
        if (prefix && global.backend.is_headless() && GLib.getenv('WAYLAND_DISPLAY') === 'prompts-test')
            run().catch(logError).finally(() => {
                Gio.bus_own_name_on_connection(Gio.DBus.session, 'org.a5os.PromptsTest.Done',
                    Gio.BusNameOwnerFlags.NONE, null, null);
            });
    }

    disable() {}
}
