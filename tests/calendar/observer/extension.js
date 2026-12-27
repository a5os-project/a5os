import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as MessageTray from 'resource:///org/gnome/shell/ui/messageTray.js';

export default class Probe extends Extension {
    enable() {
        // This observer is copied only into the private test session.
        if (GLib.getenv('WAYLAND_DISPLAY') !== 'a5os-calendar-test')
            return;
        this._probe = Gio.DBusExportedObject.wrapJSObject(`
            <node><interface name="org.a5os.CalendarTest">
                <method name="Run"><arg type="s" direction="in"/></method>
                <method name="Capture"><arg type="s" direction="in"/></method>
            </interface></node>`, this);
        this._probe.export(Gio.DBus.session, '/org/a5os/CalendarTest');
    }

    _click(actor) {
        if (!actor?.mapped || !actor.reactive)
            throw new Error('Missing click target');
        const [x, y] = actor.get_transformed_position();
        const [width, height] = actor.get_transformed_size();
        const now = GLib.get_monotonic_time();
        this._pointer.notify_absolute_motion(now, x + width / 2, y + height / 2);
        this._pointer.notify_button(now, 1, Clutter.ButtonState.PRESSED);
        this._pointer.notify_button(now, 1, Clutter.ButtonState.RELEASED);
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
        switch (step) {
        case 'start':
            this._date = date;
            this._pointer = global.stage.context.get_backend().get_default_seat().create_virtual_device(
                Clutter.InputDeviceType.POINTER_DEVICE);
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
        case 'group':
            check(!date._date.reactive, 'returned to today');
            this._click(message(this._mail));
            break;
        case 'dismiss':
            check(view.expandedGroup?.source === this._mail, 'group expanded');
            this._click(message(this._mail)._header.closeButton);
            break;
        case 'collapse':
            check(this._mail.count === 2, 'dismissed one message');
            this._click(view.expandedGroup._unexpandButton);
            break;
        case 'expand':
            check(!view.expandedGroup, 'group collapsed');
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
        case 'clear':
            this._click(list._clearButton);
            break;
        case 'empty':
            check(view.empty && list._placeholder.mapped && !ext._header.get_last_child().visible, 'empty history');
            date.menu.close();
            send(source('Mail', 'internet-mail'), 'Private', 'Fixture only');
            break;
        case 'lock':
            Main.sessionMode.pushMode('unlock-dialog');
            break;
        case 'unlock':
            check(Main.sessionMode.isLocked && !list.visible && !ext._header, 'no private history on lock');
            Main.sessionMode.popMode('unlock-dialog');
            break;
        case 'disable':
            check(ext._quiet?.state && ext._header.get_last_child().text === '1', 'history and DND restored');
            Main.extensionManager.disableExtension('calendar@a5os');
            break;
        case 'restore':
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
        this._probe?.unexport();
        this._pointer = null;
    }
}
