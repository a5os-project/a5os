import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import {ensureActorVisibleInScrollView} from 'resource:///org/gnome/shell/misc/animationUtils.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {NotificationMessage} from 'resource:///org/gnome/shell/ui/messageList.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';

// Shell can change the top card when urgency changes. Keep one count with
// the visible title, moving it to the group heading while reading the stack.
function watchGroup(group, updateCount, owner, menu) {
    const {source} = group;
    let badge = null;
    let previous = 0;
    function sync() {
        const size = source.count;
        if (previous !== size) {
            updateCount(size - previous);
            previous = size;
        }
        if (size < 2) {
            badge?.destroy();
            return;
        }
        const title = group.expanded
            ? group._headerBox
            : group.get_first_child()?.child?._header.timeLabel.get_parent();
        if (!title)
            return;
        if (!badge) {
            badge = new St.Label({
                style_class: 'a5os-group-count',
                y_align: Clutter.ActorAlign.CENTER,
            });
            badge.connect('destroy', () => badge = null);
        }
        if (badge.get_parent() !== title) {
            badge.get_parent()?.remove_child(badge);
            title.insert_child_at_index(badge, 1);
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
        updateCount(-previous);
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
    const calendar = dateMenu._calendar;
    if (calendar.contains(focus) || focus === dateMenu._date) {
        if (symbol === Clutter.KEY_Page_Up)
            calendar._backButton.emit('clicked', 1);
        else if (symbol === Clutter.KEY_Page_Down)
            calendar._forwardButton.emit('clicked', 1);
        else if (symbol === Clutter.KEY_Home) {
            calendar.setDate(new Date());
            // Loading events can rebuild every day button after setDate.
            calendar._monthLabel.grab_key_focus();
        } else {
            return Clutter.EVENT_PROPAGATE;
        }
        return Clutter.EVENT_STOP;
    }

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

export default class CalendarExtension extends Extension {
    enable() {
        // Keep Shell's calendar, media players and MessageView intact. In
        // particular, Shell owns acknowledgement, privacy and banner policy.
        const dateMenu = Main.panel.statusArea.dateMenu;
        const list = dateMenu._messageList;
        const controls = list._clearButton.get_parent();
        const column = list._scrollView.get_parent();
        this._header = new St.BoxLayout({style_class: 'a5os-history-header'});
        this._header.add_child(new St.Label({
            text: _('Notifications'),
            y_align: Clutter.ActorAlign.CENTER,
        }));
        const count = new St.Label({
            style_class: 'a5os-history-count',
            y_align: Clutter.ActorAlign.CENTER,
        });
        this._header.add_child(count);
        column.insert_child_at_index(this._header, 0);

        let total = 0;
        const update = delta => {
            total += delta;
            count.text = String(total);
            count.visible = total > 0;
        };
        update(0);
        const view = list._messageView;
        this._groups = new Map();
        const watch = source => {
            const group = view._notificationSourceToGroup.get(source);
            this._groups.set(source, watchGroup(group, update, count, dateMenu.menu));
        };
        Main.messageTray.getSources().forEach(watch);
        Main.messageTray.connectObject(
            'source-added', (_, source) => watch(source),
            'source-removed', (_, source) => {
                this._groups.get(source)?.();
                this._groups.delete(source);
            }, count);

        // Offer single-card actions on first open, without moving targets
        // under the pointer on delivery or reopening a manually folded card.
        this._shown = new Set();
        dateMenu.menu.connectObject('open-state-changed', (_, open) => {
            if (!open)
                return;
            for (const group of view._notificationSourceToGroup.values()) {
                if (group.source.count !== 1 || !group.expanded)
                    continue;
                const card = group.get_first_child()?.child;
                if (card?._buttonBox?.get_n_children() && !this._shown.has(card) && !card.expanded) {
                    this._shown.add(card);
                    card.connectObject('destroy', () => this._shown.delete(card), count);
                    card.expand(false);
                }
            }
        }, count);

        this._keys = new Clutter.KeyController();
        this._keys.connect('key-press', keys => navigate(dateMenu, keys));
        dateMenu.menu.actor.add_action_full('a5os-calendar-keys', Clutter.EventPhase.CAPTURE, this._keys);

        this._quiet = new PopupMenu.PopupSwitchMenuItem(_('Do Not Disturb'), false);
        this._quiet.add_style_class_name('a5os-quiet');
        this._quiet.insert_child_at_index(new St.Icon({
            icon_name: 'weather-clear-night-symbolic',
            icon_size: 16,
            y_align: Clutter.ActorAlign.CENTER,
        }), 0);
        controls.insert_child_at_index(this._quiet, 0);
        this._clearAlign = list._clearButton.x_align;
        list._clearButton.x_align = Clutter.ActorAlign.END;
        this._settings = new Gio.Settings({schema_id: 'org.gnome.desktop.notifications'});
        this._settings.bind('show-banners', this._quiet, 'state',
            Gio.SettingsBindFlags.INVERT_BOOLEAN);
        this._settings.bind_writable('show-banners', this._quiet, 'reactive', false);

        const settings = St.Settings.get();
        const syncTheme = () => {
            this._style(!settings.high_contrast, Main.getStyleVariant() === 'light');
        };
        settings.connectObject(
            'notify::high-contrast', syncTheme,
            'notify::color-scheme', syncTheme,
            'notify::shell-color-scheme', syncTheme, this._header);
        // Use the same geometry in high contrast, with Shell's native colors.
        const context = St.ThemeContext.get_for_stage(global.stage);
        const resize = () => {
            const monitor = Main.layoutManager.primaryMonitor;
            const scale = context.scale_factor;
            if (monitor && (monitor.height / scale <= 620 || monitor.width / scale <= 800))
                dateMenu.menu.box.add_style_class_name('a5os-calendar-compact');
            else
                dateMenu.menu.box.remove_style_class_name('a5os-calendar-compact');
        };
        Main.layoutManager.connectObject('monitors-changed', resize, this._header);
        context.connectObject('notify::scale-factor', resize, this._header);
        resize();
        syncTheme();
    }

    _style(enabled, light) {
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
        const dateMenu = Main.panel.statusArea.dateMenu;
        dateMenu.menu.box.remove_style_class_name('a5os-calendar-compact');
        dateMenu.menu.actor.remove_action(this._keys);
        for (const card of this._shown) {
            if (card.expanded)
                card.unexpand(false);
        }
        this._shown.clear();
        this._keys = null;
        for (const stop of this._groups.values())
            stop();
        this._groups.clear();
        this._header.destroy();
        Gio.Settings.unbind(this._quiet, 'state');
        Gio.Settings.unbind(this._quiet, 'reactive');
        this._quiet.destroy();
        dateMenu._messageList._clearButton.x_align = this._clearAlign;
        this._header = this._quiet = this._settings = null;
    }
}
