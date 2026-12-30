import Atk from 'gi://Atk';
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GObject from 'gi://GObject';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import {ensureActorVisibleInScrollView} from 'resource:///org/gnome/shell/misc/animationUtils.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {NotificationMessage} from 'resource:///org/gnome/shell/ui/messageList.js';
import {Notifications} from './cards.js';

// Shell can change the top card when urgency changes. Keep one count with
// the visible title, moving it to the group heading while reading the stack.
function watchGroup(group, owner, menu) {
    const {source} = group;
    let badge = null;
    let alignment = null;
    function sync() {
        const size = source.count;
        if (size < 2) {
            badge?.destroy();
            return;
        }
        const time = group.expanded ? null : group.get_first_child()?.child?._header.timeLabel;
        const title = group.expanded ? group._headerBox : time?.get_parent();
        if (!title)
            return;
        if (!badge) {
            badge = new St.Label({
                style_class: 'a5os-group-count',
                y_align: Clutter.ActorAlign.CENTER,
            });
            badge.connect('destroy', () => {
                badge = alignment = null;
            });
        }
        if (badge.get_parent() !== title) {
            badge.get_parent()?.remove_child(badge);
            title.insert_child_at_index(badge, 1);
            alignment?.unbind();
            badge.translation_x = 0;
            alignment = time?.bind_property('translation-x', badge, 'translation-x',
                GObject.BindingFlags.SYNC_CREATE);
        }
        badge.text = String(size);
    }

    function removed(_source, notification) {
        const card = group._notificationToMessage.get(notification);
        const focus = global.stage.key_focus;
        if (menu.isOpen && focus && card?.contains(focus)) {
            // The action may remove its own card. Keep navigation in the menu.
            if (!menu.actor.navigate_focus(card, St.DirectionType.TAB_FORWARD, false))
                menu.actor.grab_key_focus();
        }
        sync();
    }
    source.connectObject('notification-added', sync, 'notification-removed', removed, owner);
    group.connectObject('notify::expanded', sync, 'notify::first-child', sync, owner);
    sync();
    return () => {
        source.disconnectObject(owner);
        group.disconnectObject(owner);
        badge?.destroy();
    };
}

// GNOME's action buttons are children of a focusable card, so normal
// Tab navigation skips them. Keep activation and dismissal with Shell.
function navigate(dateMenu, keys) {
    const [, symbol] = keys.get_key();
    const [, pressed, latched] = keys.get_state();
    const mods = Clutter.ModifierType;
    if ((pressed | latched) & (mods.CONTROL_MASK | mods.MOD1_MASK | mods.SUPER_MASK))
        return Clutter.EVENT_PROPAGATE;

    const focus = global.stage.key_focus;
    if (!focus)
        return Clutter.EVENT_PROPAGATE;
    const rtl = focus.get_text_direction() === Clutter.TextDirection.RTL;
    const forward = symbol === (rtl ? Clutter.KEY_Left : Clutter.KEY_Right);
    const back = symbol === (rtl ? Clutter.KEY_Right : Clutter.KEY_Left);
    const tab = symbol === Clutter.KEY_Tab || symbol === Clutter.KEY_ISO_Left_Tab;
    if (!forward && !back && !tab)
        return Clutter.EVENT_PROPAGATE;

    const list = dateMenu._messageList;
    let card = focus;
    while (card && card !== list && !(card instanceof NotificationMessage))
        card = card.get_parent();
    if (!card?.notification)
        return Clutter.EVENT_PROPAGATE;
    const group = list._messageView._notificationSourceToGroup.get(card.notification.source);
    if (!group)
        return Clutter.EVENT_PROPAGATE;
    if (!group.expanded) {
        if (!forward)
            return Clutter.EVENT_PROPAGATE;
        group.emit('expand-toggle-requested');
        return Clutter.EVENT_STOP;
    }
    const reverse = back || symbol === Clutter.KEY_ISO_Left_Tab ||
        (tab && ((pressed | latched) & mods.SHIFT_MASK));
    if (focus === card && reverse) {
        if (back && card.expanded)
            card.unexpand(true);
        else if (back && list._messageView.expandedGroup)
            list._messageView.collapse();
        else
            return Clutter.EVENT_PROPAGATE;
        return Clutter.EVENT_STOP;
    }

    const buttons = card._buttonBox?.get_children() ?? [];
    const index = buttons.indexOf(focus) + (reverse ? -1 : 1);
    const target = index < 0 ? card : buttons[index];
    if (target) {
        card.expand(false);
        target.grab_key_focus();
        ensureActorVisibleInScrollView(list._scrollView, target);
    } else if (forward && !card.expanded && card._header.expandButton.opacity) {
        card.expand(true);
    } else {
        return Clutter.EVENT_PROPAGATE;
    }
    return Clutter.EVENT_STOP;
}

function quietButton(settings) {
    const button = new St.Button({
        style_class: 'icon-button flat a5os-quiet',
        accessible_name: _('Do Not Disturb'), accessible_role: Atk.Role.TOGGLE_BUTTON,
        toggle_mode: true, can_focus: true,
        child: new St.Icon({icon_size: 17}),
    });
    settings.bind('show-banners', button, 'checked', Gio.SettingsBindFlags.INVERT_BOOLEAN);
    const sync = () => {
        button.child.icon_name = button.checked
            ? 'notifications-disabled-symbolic' : 'preferences-system-notifications-symbolic';
    };
    button.connect('notify::checked', sync);
    button.connect('destroy', () => Gio.Settings.unbind(button, 'checked'));
    sync();
    return button;
}

export default class NotificationExtension extends Extension {
    enable() {
        // Keep the native message view and menu grab. Shell still owns
        // acknowledgement, privacy, shortcuts and banner policy.
        const dateMenu = Main.panel.statusArea.dateMenu;
        const list = dateMenu._messageList;
        dateMenu.menu.box.add_style_class_name('a5os-date-layout');
        this._notifications = new Notifications(dateMenu);
        const controls = list._clearButton.get_parent();
        this._settings = new Gio.Settings({schema_id: 'org.gnome.desktop.notifications'});
        this._quiet = quietButton(this._settings);
        controls.insert_child_at_index(this._quiet, 0);
        this._column = dateMenu._calendar.get_parent();
        this._wasVisible = this._column.visible;
        this._column.hide();
        dateMenu.connectObject('captured-event', (_, event) => {
            if (event.type() !== Clutter.EventType.BUTTON_PRESS ||
                event.get_button() !== Clutter.BUTTON_SECONDARY)
                return Clutter.EVENT_PROPAGATE;
            const app = Shell.AppSystem.get_default().lookup_app('org.gnome.Calendar.desktop');
            if (!app)
                return Clutter.EVENT_PROPAGATE;
            dateMenu.menu.close();
            app.activate();
            return Clutter.EVENT_STOP;
        }, this._quiet);
        const owner = this._quiet;
        const view = list._messageView;
        this._groups = new Map();
        const watch = source => {
            const group = view._notificationSourceToGroup.get(source);
            this._notifications.watch(group);
            this._groups.set(source, watchGroup(group, owner, dateMenu.menu));
        };
        Main.messageTray.getSources().forEach(watch);
        Main.messageTray.connectObject(
            'source-added', (_, source) => watch(source),
            'source-removed', (_, source) => {
                this._groups.get(source)?.();
                this._groups.delete(source);
            }, owner);

        this._keys = new Clutter.KeyController();
        this._keys.connect('key-press', keys => navigate(dateMenu, keys));
        dateMenu.menu.actor.add_action_full('a5os-calendar-keys', Clutter.EventPhase.CAPTURE, this._keys);

        const settings = St.Settings.get();
        const syncTheme = () => {
            this._style(!settings.high_contrast, Main.getStyleVariant() === 'light');
        };
        settings.connectObject(
            'notify::high-contrast', syncTheme,
            'notify::color-scheme', syncTheme,
            'notify::shell-color-scheme', syncTheme, owner);
        syncTheme();
    }

    _style(enabled, light) {
        this._notifications.style(enabled);
        const menu = Main.panel.statusArea.dateMenu.menu.box;
        for (const [actor, name] of [[menu, 'a5os-calendar'], [Main.messageTray, 'a5os-banners']]) {
            if (enabled)
                actor.add_style_class_name(name);
            else
                actor.remove_style_class_name(name);
            if (enabled && light)
                actor.add_style_class_name('a5os-calendar-light');
            else
                actor.remove_style_class_name('a5os-calendar-light');
        }
    }

    disable() {
        this._style(false, false);
        this._notifications.destroy();
        this._notifications = null;
        const dateMenu = Main.panel.statusArea.dateMenu;
        dateMenu.menu.box.remove_style_class_name('a5os-date-layout');
        dateMenu.menu.actor.remove_action(this._keys);
        this._keys = null;
        for (const stop of this._groups.values())
            stop();
        this._groups.clear();
        this._column.visible = this._wasVisible;
        this._column = null;
        this._quiet.destroy();
        this._quiet = this._settings = null;
    }
}
