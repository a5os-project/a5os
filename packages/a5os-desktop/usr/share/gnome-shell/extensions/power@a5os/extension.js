import Clutter from 'gi://Clutter';
import Meta from 'gi://Meta';
import Pango from 'gi://Pango';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as SystemActions from 'resource:///org/gnome/shell/misc/systemActions.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {ModalDialog} from 'resource:///org/gnome/shell/ui/modalDialog.js';

const BINDING = 'a5os-open-power-menu';
const GUIDANCE = 'Save your work before restarting or shutting down.';
const ACTIONS = [
    ['lock-screen', 'Lock'],
    ['suspend', 'Suspend', 'Your apps stay open while the computer sleeps.'],
    ['logout', 'Log Out', 'Save your work before ending this session.'],
    ['restart', 'Restart'],
    ['power-off', 'Shut Down'],
];

function actionIcon(actions, id) {
    return new St.Icon({
        icon_name: id === 'suspend' ? 'weather-clear-night-symbolic' : actions.getIconName(id),
        style_class: `power-icon power-${id}`,
        x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER,
    });
}

function tile(actions, id, label) {
    const content = new St.BoxLayout({
        orientation: Clutter.Orientation.VERTICAL, style_class: 'power-tile-content',
        x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER,
    });
    content.add_child(actionIcon(actions, id));
    content.add_child(new St.Label({text: label, x_align: Clutter.ActorAlign.CENTER}));
    return new St.Button({
        style_class: 'button power-tile', child: content, accessible_name: label,
        can_focus: true, x_expand: true,
    });
}

function buildMenu(dialog, actions) {
    const title = new St.Label({text: 'Power', style_class: 'power-title'});
    dialog.label_actor = title;
    const header = new St.BoxLayout({
        orientation: Clutter.Orientation.VERTICAL, style_class: 'power-header',
    });
    header.add_child(title);
    const description = new St.Label({text: GUIDANCE, style_class: 'power-description'});
    description.clutter_text.ellipsize = Pango.EllipsizeMode.NONE;
    description.clutter_text.line_wrap = true;
    header.add_child(description);
    dialog.contentLayout.add_child(header);
    const row = new St.Widget({
        layout_manager: new Clutter.BoxLayout({homogeneous: true, spacing: 10}),
    });
    dialog.contentLayout.add_child(row);

    const cancel = dialog.addButton({
        label: 'Cancel', key: Clutter.KEY_Escape, action: () => dialog.close(),
    });
    dialog.setInitialKeyFocus(cancel);
    const buttons = [cancel];
    let confirm = null;
    let pending = null;

    for (const [id, label, prompt] of ACTIONS) {
        const button = tile(actions, id, label);
        buttons.push(button);
        row.add_child(button);
        const property = `can-${id}`;
        function sync() {
            const enabled = actions[property];
            button.reactive = button.can_focus = enabled;
            if (!enabled && (button.has_key_focus() || pending === id))
                cancel.grab_key_focus();
            if (pending === id) {
                confirm.reactive = confirm.can_focus = enabled;
                description.text = enabled ? prompt : `${label} is no longer available.`;
            }
        }
        actions.connectObject(`notify::${property}`, sync, dialog);
        sync();

        function activate() {
            if (!actions[property] || Main.sessionMode.isLocked || Main.sessionMode.isGreeter)
                return;
            // Release the Shell grab before GNOME presents authentication or inhibitors.
            dialog.close();
            try {
                actions.activateAction(id);
            } catch (error) {
                Main.notifyError(`Could not perform “${label}”`, error.message);
            }
        }
        button.connect('clicked', () => {
            if (!prompt) {
                activate();
                return;
            }
            pending = id;
            title.text = `${label}?`;
            header.insert_child_at_index(actionIcon(actions, id), 0);
            row.hide();
            confirm = dialog.addButton({label, action: activate});
            confirm.button_mask = St.ButtonMask.PRIMARY;
            buttons.push(confirm);
            sync();
            cancel.grab_key_focus();
        });
    }

    const saver = Extension.lookupByUUID('screensaver@a5os');
    if (saver?.enabled) {
        const choose = dialog.addButton({
            label: 'Screensavers', key: Clutter.KEY_s,
            action: () => {
                if (pending)
                    return;
                dialog.close();
                saver.choose();
            },
        });
        // Keep the arrow sequence for power actions stable. The footer
        // shortcut is available with S, Tab or a click.
        row.connectObject('notify::visible', () => choose.visible = row.visible, dialog);
    }

    // Measure with the current font and scale before choosing a single row.
    const monitor = Main.layoutManager.currentMonitor;
    const scale = St.ThemeContext.get_for_stage(global.stage).scale_factor;
    const [, width] = row.get_preferred_width(-1);
    if (width + 72 * scale > monitor.width) {
        dialog.dialogLayout.add_style_class_name('power-compact');
        row.layout_manager.orientation = Clutter.Orientation.VERTICAL;
        row.layout_manager.spacing = 4 * scale;
        for (const button of row.get_children()) {
            button.child.orientation = Clutter.Orientation.HORIZONTAL;
            button.child.x_align = Clutter.ActorAlign.FILL;
            button.child.x_expand = true;
        }
    }

    const keys = new Clutter.KeyController();
    keys.connect('key-press', () => {
        const [, symbol] = keys.get_key();
        if (!pending && (symbol === Clutter.KEY_Home || symbol === Clutter.KEY_End)) {
            const enabled = buttons.slice(1).filter(b => b.can_focus);
            const target = symbol === Clutter.KEY_Home ? enabled[0] : enabled.at(-1);
            (target ?? cancel).grab_key_focus();
            return Clutter.EVENT_STOP;
        }
        let delta;
        if (symbol === Clutter.KEY_Right || symbol === Clutter.KEY_Down)
            delta = 1;
        else if (symbol === Clutter.KEY_Left || symbol === Clutter.KEY_Up)
            delta = -1;
        else
            return Clutter.EVENT_PROPAGATE;
        const choices = buttons.filter(b => b.mapped && b.can_focus);
        const index = choices.indexOf(global.stage.key_focus);
        const next = index < 0 ? cancel : choices[(index + delta + choices.length) % choices.length];
        next.grab_key_focus();
        return Clutter.EVENT_STOP;
    });
    dialog.add_action_full('power-navigation', Clutter.EventPhase.CAPTURE, keys);
}

export default class Power extends Extension {
    enable() {
        Main.wm.addKeybinding(BINDING, this.getSettings(), Meta.KeyBindingFlags.IGNORE_AUTOREPEAT,
            Shell.ActionMode.NORMAL | Shell.ActionMode.OVERVIEW, () => this.open());
        this._enabled = true;
    }

    open() {
        if (!this._enabled || Main.sessionMode.isLocked || Main.sessionMode.isGreeter)
            return false;
        if (this._dialog)
            return true;
        try {
            const actions = SystemActions.getDefault();
            actions.forceUpdate();
            const dialog = new ModalDialog({
                styleClass: 'a5os-power', shouldFadeIn: false, shouldFadeOut: false,
            });
            this._dialog = dialog;
            dialog.connect('destroy', () => this._dialog = null);
            if (!St.Settings.get().high_contrast)
                dialog.dialogLayout.add_style_class_name(`power-${Main.getStyleVariant()}`);
            buildMenu(dialog, actions);
            if (dialog.open())
                return true;
        } catch (error) {
            logError(error, 'Cannot open A5OS Power');
            this._dialog?.popModal();
        }
        this._dialog?.destroy();
        return false;
    }

    disable() {
        this._enabled = false;
        Main.wm.removeKeybinding(BINDING);
        this._dialog?.close();
    }
}
