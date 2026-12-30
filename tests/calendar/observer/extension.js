import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Calendar from 'resource:///org/gnome/shell/ui/calendar.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as MessageTray from 'resource:///org/gnome/shell/ui/messageTray.js';

export default class Probe extends Extension {
    enable() {
        // This observer is copied only into the private test session.
        if (!global.backend.is_headless() || GLib.getenv('WAYLAND_DISPLAY') !== 'a5os-calendar-test')
            return;
        this._probe = Gio.DBusExportedObject.wrapJSObject(`
            <node><interface name="org.a5os.CalendarTest">
                <method name="Run"><arg type="s" direction="in"/></method>
                <method name="Capture"><arg type="s" direction="in"/></method>
            </interface></node>`, this);
        this._probe.export(Gio.DBus.session, '/org/a5os/CalendarTest');
        const ready = () => {
            this._name = Gio.bus_own_name_on_connection(Gio.DBus.session, 'org.a5os.CalendarTest',
                Gio.BusNameOwnerFlags.NONE, null, null);
        };
        if (Main.layoutManager._startingUp)
            Main.layoutManager.connectObject('startup-complete', ready, this);
        else
            ready();
    }

    _click(actor, button = 1) {
        if (!actor?.mapped || !actor.reactive)
            throw new Error('Missing click target');
        // The expanded chevron is rotated 180 degrees around its center.
        const {x, y} = actor.get_transformed_extents().get_center();
        const now = GLib.get_monotonic_time();
        this._pointer.notify_absolute_motion(now, x, y);
        this._pointer.notify_button(now, button, Clutter.ButtonState.PRESSED);
        this._pointer.notify_button(now, button, Clutter.ButtonState.RELEASED);
    }

    _key(symbol, modifier = null) {
        const send = (key, state) =>
            this._keyboard.notify_keyval(GLib.get_monotonic_time(), key, state);
        if (modifier)
            send(modifier, Clutter.KeyState.PRESSED);
        send(symbol, Clutter.KeyState.PRESSED);
        send(symbol, Clutter.KeyState.RELEASED);
        if (modifier)
            send(modifier, Clutter.KeyState.RELEASED);
    }

    Run(step) {
        const date = Main.panel.statusArea.dateMenu;
        const list = date._messageList;
        const view = list._messageView;
        const tray = Main.messageTray;
        const ext = Main.extensionManager.lookup('calendar@a5os').stateObj;
        const source = (title, iconName) => {
            const app = new MessageTray.Source({title, iconName});
            tray.add(app);
            return app;
        };
        const send = (app, title, body, urgency = MessageTray.Urgency.NORMAL) => {
            const notification = new MessageTray.Notification({source: app, title, body, urgency});
            app.addNotification(notification);
            return notification;
        };
        const check = (condition, reason) => {
            if (!condition)
                throw new Error(step + ': ' + reason);
        };
        const message = app => view.messages.find(g => g.source === app).get_first_child().child;
        const badge = app => message(app)._header.timeLabel.get_parent().get_children()
            .find(child => child.has_style_class_name('a5os-group-count'));
        const actions = () => message(this._calendar)._buttonBox;
        const checkCards = () => {
            const front = message(this._mail);
            const [x, y] = front.get_transformed_position();
            const [left, top] = front._bodyLabel.get_transformed_position();
            check(top + front._bodyLabel.height <= y + front.height &&
                left + front._bodyLabel.width <= x + front.width, 'preview fits its card');
            check(front.get_theme_node().get_background_color().alpha >= 230, 'readable card tint');
            check(list._clearButton.get_parent().opacity === 0, 'no toolbar on open');
            check(date.menu.box.get_theme_node().get_background_color().alpha === 0,
                'transparent space between cards');
            check(!actions().mapped, 'actions folded on first open');
        };
        const focus = global.stage.key_focus;
        const checkLayout = () => {
            const [x, y] = date.menu.box.get_transformed_position();
            const [width, height] = date.menu.box.get_transformed_size();
            check(x >= 0 && y >= Main.panel.height && x + width <= global.stage.width &&
                y + height <= global.stage.height, 'menu inside display');
            check(list.mapped && !date._calendar.get_parent().visible, 'notification-only menu');
            const {panel} = Main;
            const strip = panel._leftBox.get_children().find(actor =>
                actor.has_style_class_name('a5os-workspaces'));
            const buttons = strip.get_last_child().get_children();
            const last = buttons.filter(actor => actor.mapped).at(-1);
            const firstStatus = panel._rightBox.get_children().find(actor => actor.mapped);
            check(buttons[global.workspace_manager.get_active_workspace_index()].mapped,
                'active workspace outside visible strip');
            check(last.get_transformed_position()[0] + last.width <= firstStatus.get_transformed_position()[0],
                'workspaces overlap status icons');
            const clock = date._clockDisplay;
            check(clock.get_transformed_position()[0] + clock.width <= panel.width,
                'clock runs past the right edge');
            check(date._eventSource instanceof Calendar.EmptyEventSource, 'no hidden agenda service');
        };
        switch (step) {
        case 'start':
            check(date._eventSource instanceof Calendar.EmptyEventSource, 'no event service before first open');
            this._date = date;
            const seat = global.stage.context.get_backend().get_default_seat();
            this._pointer = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
            this._keyboard = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
            Main.overview.hide();
            // The fifth button starts outside the strip on the narrow fixture.
            if (Main.panel.width <= 360)
                global.workspace_manager.get_workspace_by_index(4).activate(global.get_current_time());
            break;
        case 'seed':
            // The headless Shell reports the absence of logind on our private bus.
            for (const app of tray.getSources()) {
                for (const item of [...app.notifications]) {
                    if (item.title === 'Screen Lock disabled')
                        item.destroy();
                }
            }
            this._files = source('Files', 'org.gnome.Nautilus');
            send(this._files, 'Transfer complete', '18 photos copied to Pictures');
            this._calendar = source('Calendar', 'org.gnome.Calendar');
            const event = send(this._calendar, 'Design review', 'Studio 2 · Bring the new sketches');
            event.addAction('Snooze', () => this._snoozed = true);
            event.addAction('Open calendar', () => {});
            this._mail = source('Mail', 'thunderbird');
            send(this._mail, 'Alex Rivera', 'I added the new trail to our map.');
            send(this._mail, 'Sam Lee', 'The train leaves at nine.');
            send(this._mail, 'Maya Chen', 'Weekend plans for the coast. I found a trail that takes us past the lighthouse and back to the harbor.');
            this._click(date);
            break;
        case 'light':
            check(badge(this._mail)?.text === '3' && !badge(this._calendar), 'collapsed counts');
            checkCards();
            check(message(this._mail).child.opacity === 255 &&
                view._notificationSourceToGroup.get(this._mail).get_child_at_index(2).child.child.opacity === 0,
                'only the front message draws its contents');
            checkLayout();
            this._appearance = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
            this._appearance.set_string('color-scheme', 'prefer-light');
            break;
        case 'contrast':
            check(date.menu.box.has_style_class_name('a5os-calendar-light'), 'light palette');
            this._a11y = new Gio.Settings({schema_id: 'org.gnome.desktop.a11y.interface'});
            this._a11y.set_boolean('high-contrast', true);
            break;
        case 'dark':
            check(!date.menu.box.has_style_class_name('a5os-calendar'), 'native high contrast');
            check(badge(this._mail).translation_x === 0, 'count uses native spacing');
            check(!message(this._mail).has_style_class_name('a5os-notice'),
                'high contrast restores opaque cards');
            checkLayout();
            this._appearance.set_string('color-scheme', 'prefer-dark');
            this._a11y.set_boolean('high-contrast', false);
            break;
        case 'group':
            check(date.menu.box.has_style_class_name('a5os-calendar'), 'dark palette');
            check(date.menu.isOpen && view.messages.length === 3, 'history groups');
            this._click(message(this._mail));
            break;
        case 'dismiss':
            check(view.expandedGroup?.source === this._mail, 'group expanded');
            check(message(this._mail).mapped, 'expanded message visible');
            check(view.expandedGroup._headerBox.get_child_at_index(1).text === '3' &&
                !badge(this._mail), 'expanded count');
            this._click(message(this._mail)._header.closeButton);
            break;
        case 'collapse':
            check(this._mail.count === 2, 'dismissed one message');
            this._click(view.expandedGroup._unexpandButton);
            break;
        case 'fold':
            check(!view.expandedGroup && badge(this._mail)?.text === '2', 'group collapsed');
            this._click(message(this._calendar)._header.expandButton);
            break;
        case 'expand':
            check(actions().mapped, 'actions expanded');
            check(list._clearButton.get_parent().opacity === 0, 'card hover only shows card controls');
            this._click(message(this._calendar)._header.expandButton);
            break;
        case 'action':
            check(!actions().mapped, 'actions folded');
            this._click(message(this._calendar)._header.expandButton);
            break;
        case 'snooze':
            check(message(this._calendar).expanded, 'actions visible');
            this._click(message(this._calendar)._buttonBox.get_first_child());
            break;
        case 'quiet':
            check(this._snoozed && this._calendar.count === 0, 'action invoked');
            const {x, y} = ext._quiet.get_transformed_extents().get_center();
            this._pointer.notify_absolute_motion(GLib.get_monotonic_time(), x, y);
            break;
        case 'toggle':
            check(list._clearButton.get_parent().opacity === 255, 'hover reveals history controls');
            this._click(ext._quiet);
            break;
        case 'silence':
            check(!ext._settings.get_boolean('show-banners'), 'DND enabled');
            date.menu.close();
            send(this._files, 'Copy finished', 'A second transfer finished');
            break;
        case 'critical':
            check(!list.mapped, 'history hidden after close');
            check(!tray._banner && this._files.count === 2, 'ordinary notification retained silently');
            this._alert = send(source('Power', 'battery-caution-symbolic'),
                'Battery low', 'Connect a charger to keep working.', MessageTray.Urgency.CRITICAL);
            this._alert.addAction('Power settings', () => {});
            break;
        case 'dismiss-banner':
            check(tray._banner?.notification === this._alert && tray._banner.mapped, 'critical banner');
            check(tray._banner.has_style_class_name('a5os-notice') &&
                tray._banner.get_theme_node().get_background_color().alpha >= 230, 'banner tint and layout');
            this._click(tray._banner._header.closeButton);
            break;
        case 'reopen':
            check(!tray._banner, 'banner dismissed');
            this._click(date);
            break;
        case 'keys':
            check(date.menu.isOpen, 'reopened');
            this._calendar = source('Reminder', 'org.gnome.Calendar');
            const reminder = send(this._calendar,
                'Pick up groceries', 'Bread and apples');
            reminder.addAction('Later', () => this._later = true);
            reminder.addAction('Done', () => this._done = true);
            break;
        case 'close':
            this._key(Clutter.KEY_Escape);
            break;
        case 'shortcut':
            check(!date.menu.isOpen, 'Escape closed menu');
            this._key(Clutter.KEY_m, Clutter.KEY_Super_L);
            break;
        case 'focus':
            check(date.menu.isOpen, 'Super+M opened menu');
            check(focus === view.messages[0].get_first_child().child, 'shortcut focused first message, got ' + focus);
            break;
        case 'first-message':
            if (focus !== message(this._calendar))
                this._key(Clutter.KEY_Down);
            break;
        case 'tab':
            check(focus === message(this._calendar), 'reminder focused, got ' + focus);
            this._key(Clutter.KEY_Tab);
            break;
        case 'right':
            check(focus === actions().get_first_child(), 'Tab to first action, got ' + focus);
            this._key(Clutter.KEY_Right);
            break;
        case 'back':
            check(focus === actions().get_last_child(), 'Right to second action, got ' + focus);
            this._key(Clutter.KEY_Tab, Clutter.KEY_Shift_L);
            break;
        case 'advance':
            check(focus === actions().get_first_child(), 'Shift+Tab to first action');
            this._key(Clutter.KEY_Tab);
            break;
        case 'leave':
            check(focus === actions().get_last_child(), 'Tab to second action');
            this._key(Clutter.KEY_Tab);
            break;
        case 'return':
            check(focus && !message(this._calendar).contains(focus), 'Tab leaves actions, got ' + focus);
            this._key(Clutter.KEY_Tab, Clutter.KEY_Shift_L);
            break;
        case 'reenter':
            check(focus === message(this._calendar), 'Shift+Tab returns to card, got ' + focus);
            this._key(Clutter.KEY_Right);
            break;
        case 'invoke':
            check(focus === actions().get_first_child(), 'Right to first action');
            this._key(Clutter.KEY_Return);
            break;
        case 'stack':
            check(this._later && !this._done && date.menu.isOpen, 'keyboard action');
            if (focus !== message(this._files) && focus !== message(this._mail))
                this._key(Clutter.KEY_Down);
            break;
        case 'open-stack':
            check(focus === message(this._files) || focus === message(this._mail), 'stack focus, got ' + focus);
            this._key(Clutter.KEY_Right);
            break;
        case 'close-stack':
            check(view.expandedGroup && date.menu.isOpen, 'Right opened stack');
            this._key(Clutter.KEY_Left);
            break;
        case 'clear':
            check(!view.expandedGroup && date.menu.isOpen, 'Left closed stack');
            this._click(list._clearButton);
            break;
        case 'empty':
            check(view.empty && list._placeholder.mapped && !list._clearButton.visible, 'empty history');
            date.menu.close();
            break;
        case 'open-empty':
            this._click(date);
            break;
        case 'empty-contrast':
            this._a11y.set_boolean('high-contrast', true);
            break;
        case 'empty-normal':
            checkLayout();
            check(date.menu.box.get_theme_node().get_background_color().alpha === 255,
                'high contrast needs an opaque backing behind the empty message');
            this._a11y.set_boolean('high-contrast', false);
            break;
        case 'late':
            checkLayout();
            check(list._placeholder.mapped && list.height < 180, 'compact empty state');
            this._emptyX = list._placeholder.get_transformed_position()[0];
            this._emptyWidth = list._placeholder.width;
            check(list._placeholder.y + list._placeholder.height <= list._clearButton.get_parent().y,
                'empty card above controls');
            this._appearance.set_boolean('enable-animations', false);
            this._late = send(source('Notes', 'accessories-text-editor-symbolic'), 'Saved', 'Trip notes');
            break;
        case 'arrived':
            checkLayout();
            check(!list._placeholder.visible && message(this._late.source).mapped, 'arrival in empty list');
            check(Math.abs(message(this._late.source).get_transformed_position()[0] - this._emptyX) < 1 &&
                message(this._late.source).width === this._emptyWidth, 'empty and populated card edges match');
            for (let i = 0; i < 16; i++)
                send(source('Notes', 'accessories-text-editor-symbolic'), 'Note ' + i, 'Trip notes');
            break;
        case 'scroll':
            checkLayout();
            check(view.vadjustment.upper > view.vadjustment.page_size, 'long history scrolls');
            view.vadjustment.value = view.vadjustment.upper - view.vadjustment.page_size;
            break;
        case 'bottom': {
            checkLayout();
            const last = view.messages.at(-1).get_first_child().child;
            const [, y] = last.get_transformed_position();
            const [, top] = list._scrollView.get_transformed_position();
            check(y >= top && y + last.height <= top + list._scrollView.height + 1,
                'last card fits the scrolled viewport');
            break;
        }
        case 'clear-all':
            this._click(list._clearButton);
            break;
        case 'empty-quiet':
            check(view.empty && list._placeholder.mapped, 'cleared long history');
            this._appearance.reset('enable-animations');
            this._click(ext._quiet);
            break;
        case 'private':
            check(ext._settings.get_boolean('show-banners') && !ext._quiet.checked,
                'bell restored banners');
            ext._settings.set_boolean('show-banners', false);
            date.menu.close();
            this._mail = source('Mail', 'internet-mail');
            send(this._mail, 'Private', 'Fixture only');
            send(this._mail, 'Confidential', 'Fixture only');
            break;
        case 'lock':
            Main.sessionMode.pushMode('unlock-dialog');
            break;
        case 'unlock':
            check(date._eventSource instanceof Calendar.EmptyEventSource, 'no event service on lock');
            check(Main.sessionMode.isLocked && !list.visible && !ext._notifications && !badge(this._mail),
                'no private history on lock');
            Main.sessionMode.popMode('unlock-dialog');
            break;
        case 'disable':
            check(ext._quiet?.checked && this._mail.count === 2 &&
                badge(this._mail)?.text === '2', 'history and DND restored');
            Main.extensionManager.disableExtension('calendar@a5os');
            break;
        case 'restore':
            check(message(this._mail).child.get_first_child() === message(this._mail)._header &&
                !message(this._mail).has_style_class_name('a5os-notice'), 'original notification layout');
            check(list._placeholder.get_parent() === list, 'native placeholder restored');
            check(date._calendar.get_parent().visible && date._date.visible && date._calendar._topBox.get_n_children() === 3 &&
                date._calendar._topBox.get_child_at_index(1) === date._calendar._monthLabel &&
                !date.menu.box.has_style_class_name('a5os-date-layout'), 'native month and date restored');
            check(!badge(this._mail) && !date.menu.actor.get_action('a5os-calendar-keys'), 'decorations removed');
            check(date === this._date && !ext._notifications && !date.menu.box.has_style_class_name('a5os-calendar') &&
                !tray.has_style_class_name('a5os-banners') && list._clearButton.get_parent().get_n_children() === 1,
                'stock actors restored');
            this._click(date);
            break;
        case 'enable':
            check(date._calendar.mapped && date._eventSource instanceof Calendar.DBusEventSource,
                'native calendar and event service restored');
            date.menu.close();
            Main.extensionManager.enableExtension('calendar@a5os');
            break;
        case 'verify':
            check(ext._quiet?.checked, 'preserved DND setting');
            ext._settings.set_boolean('show-banners', true);
            check(!ext._quiet.checked, 'external DND change');
            this._ordinary = send(source('Files', 'org.gnome.Nautilus'), 'Saved', 'Fixture only');
            break;
        case 'normal':
            check(tray._banner?.notification === this._ordinary && tray._banner.mapped, 'ordinary delivery');
            break;
        case 'launch':
            this._click(date, Clutter.BUTTON_SECONDARY);
            break;
        case 'calendar':
            check(!date.menu.isOpen && Shell.AppSystem.get_default().lookup_app('org.gnome.Calendar.desktop')
                .get_windows().length > 0, 'right-click opened the standalone Calendar window');
            break;
        default:
            throw new Error(step);
        }
    }

    async CaptureAsync([label], invocation) {
        try {
            if (!/^[a-z-]+$/.test(label))
                throw new Error('Bad capture name');
            const file = Gio.File.new_for_path(GLib.get_home_dir() + '/' + label + '.png');
            const stream = file.replace(null, false, Gio.FileCreateFlags.NONE, null);
            await new Shell.Screenshot().screenshot(false, stream);
            stream.close(null);
            invocation.return_value(null);
        } catch (e) {
            invocation.return_dbus_error('org.a5os.CalendarTest.Failed', String(e));
        }
    }

    disable() {
        Main.layoutManager.disconnectObject(this);
        if (this._name)
            Gio.bus_unown_name(this._name);
        this._keyboard = null;
        this._probe?.unexport();
        this._pointer = null;
    }
}
