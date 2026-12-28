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

    _click(actor) {
        if (!actor?.mapped || !actor.reactive)
            throw new Error('Missing click target');
        // The expanded chevron is rotated 180 degrees around its center.
        const {x, y} = actor.get_transformed_extents().get_center();
        const now = GLib.get_monotonic_time();
        this._pointer.notify_absolute_motion(now, x, y);
        this._pointer.notify_button(now, 1, Clutter.ButtonState.PRESSED);
        this._pointer.notify_button(now, 1, Clutter.ButtonState.RELEASED);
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
        const focus = global.stage.key_focus;
        const checkLayout = () => {
            const [x, y] = date.menu.box.get_transformed_position();
            const [width, height] = date.menu.box.get_transformed_size();
            check(x >= 0 && y >= Main.panel.height && x + width <= global.stage.width &&
                y + height <= global.stage.height, 'menu inside display');
            check(date._displaysSection.height >= date._eventsItem.height, 'agenda fits');
        };
        switch (step) {
        case 'start':
            check(date._eventSource instanceof Calendar.EmptyEventSource, 'no event service before first open');
            this._date = date;
            const seat = global.stage.context.get_backend().get_default_seat();
            this._pointer = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
            this._keyboard = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
            Main.overview.hide();
            break;
        case 'seed':
            // The headless Shell reports the absence of logind on our private bus.
            for (const app of tray.getSources()) {
                for (const item of [...app.notifications]) {
                    if (item.title === 'Screen Lock disabled')
                        item.destroy();
                }
            }
            this._click(date);
            this._files = source('Files', 'org.gnome.Nautilus');
            send(this._files, 'Transfer complete', '18 photos copied to Pictures');
            this._calendar = source('Calendar', 'org.gnome.Calendar');
            const event = send(this._calendar, 'Design review', 'Studio 2 · Bring the new sketches');
            event.addAction('Snooze', () => this._snoozed = true);
            event.addAction('Open calendar', () => {});
            this._mail = source('Mail', 'internet-mail');
            send(this._mail, 'Alex Rivera', 'I added the new trail to our map.');
            send(this._mail, 'Sam Lee', 'The train leaves at nine.');
            send(this._mail, 'Maya Chen', 'Weekend plans for the coast');
            break;
        case 'light':
            check(date._eventSource instanceof Calendar.DBusEventSource, 'first open requests events');
            check(badge(this._mail)?.text === '3' && !badge(this._calendar), 'collapsed counts');
            check(actions().mapped, 'actions available on first open');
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
            checkLayout();
            this._appearance.set_string('color-scheme', 'prefer-dark');
            this._a11y.set_boolean('high-contrast', false);
            break;
        case 'next':
            check(date.menu.box.has_style_class_name('a5os-calendar'), 'dark palette');
            check(date.menu.isOpen && ext._header.get_last_child().text === '5', 'history count');
            const agendaItem = date._eventsItem._eventsList.get_first_child();
            check(agendaItem.get_first_child()?.text === 'Design review', 'local calendar event');
            check(date._calendar._buttons.some(button =>
                button.has_style_class_name('calendar-today') &&
                button.has_style_class_name('calendar-day-with-events')), 'event marker');
            this._click(date._calendar._forwardButton);
            break;
        case 'today':
            check(date._date.reactive && date._eventsItem._eventsList.get_first_child().text === 'No Events',
                'month and agenda changed');
            this._click(date._date);
            break;
        case 'page':
            check(!date._date.reactive, 'returned to today');
            this._key(Clutter.KEY_Page_Down);
            break;
        case 'previous':
            check(date._date.reactive, 'paged to next month');
            this._key(Clutter.KEY_Page_Up);
            break;
        case 'previous-again':
            // A shorter month can clamp the selected day.
            check(date._calendar._selectedDate.getMonth() === new Date().getMonth(),
                'paged back to this month');
            this._key(Clutter.KEY_Page_Up);
            break;
        case 'home':
            check(date._date.reactive, 'paged to previous month');
            this._key(Clutter.KEY_Home);
            break;
        case 'group':
            check(!date._date.reactive && focus === date._calendar._monthLabel,
                'Home selected today and kept focus in the calendar');
            this._click(message(this._mail));
            break;
        case 'dismiss':
            check(view.expandedGroup?.source === this._mail, 'group expanded');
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
            check(!actions().mapped, 'actions folded');
            this._click(message(this._calendar)._header.expandButton);
            break;
        case 'action':
            check(message(this._calendar).expanded, 'actions visible');
            this._click(message(this._calendar)._buttonBox.get_first_child());
            break;
        case 'quiet':
            check(this._snoozed && ext._header.get_last_child().text === '3', 'action invoked');
            this._click(ext._quiet);
            break;
        case 'silence':
            check(!ext._settings.get_boolean('show-banners'), 'DND enabled');
            date.menu.close();
            send(this._files, 'Copy finished', 'A second transfer finished');
            break;
        case 'critical':
            check(!tray._banner && this._files.count === 2, 'ordinary notification retained silently');
            this._alert = send(source('Power', 'battery-caution-symbolic'),
                'Battery low', 'Connect a charger to keep working.', MessageTray.Urgency.CRITICAL);
            this._alert.addAction('Power settings', () => {});
            break;
        case 'dismiss-banner':
            check(tray._banner?.notification === this._alert && tray._banner.mapped, 'critical banner');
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
            check(view.empty && list._placeholder.mapped && !ext._header.get_last_child().visible, 'empty history');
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
            check(Main.sessionMode.isLocked && !list.visible && !ext._header && !badge(this._mail),
                'no private history on lock');
            Main.sessionMode.popMode('unlock-dialog');
            break;
        case 'disable':
            check(ext._quiet?.state && ext._header.get_last_child().text === '2' &&
                badge(this._mail)?.text === '2', 'history and DND restored');
            Main.extensionManager.disableExtension('calendar@a5os');
            break;
        case 'restore':
            check(!badge(this._mail) && !date.menu.actor.get_action('a5os-calendar-keys') &&
                !date.menu.box.has_style_class_name('a5os-calendar-compact'), 'decorations removed');
            check(date === this._date && !ext._header && !date.menu.box.has_style_class_name('a5os-calendar') &&
                !tray.has_style_class_name('a5os-banners') && list._clearButton.get_parent().get_n_children() === 1,
                'stock actors restored');
            break;
        case 'enable':
            Main.extensionManager.enableExtension('calendar@a5os');
            break;
        case 'verify':
            check(ext._quiet?.state, 'preserved DND setting');
            ext._settings.set_boolean('show-banners', true);
            check(!ext._quiet.state, 'external DND change');
            this._ordinary = send(source('Files', 'org.gnome.Nautilus'), 'Saved', 'Fixture only');
            break;
        case 'normal':
            check(tray._banner?.notification === this._ordinary && tray._banner.mapped, 'ordinary delivery');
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
