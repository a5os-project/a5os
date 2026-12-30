import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import {InhibitFlags} from 'resource:///org/gnome/shell/misc/gnomeSession.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {chooser, canvas} from './view.js';

const MANAGER = 'org.gnome.SessionManager';

export default class Screensaver extends Extension {
    enable() {
        this.enabled = true;
        this._prefs = this.getSettings();
        this._session = new Gio.Settings({schema_id: 'org.gnome.desktop.session'});
        this._idle = global.backend.get_core_idle_monitor();
        this._session.connectObject('changed::idle-delay', () => this._schedule(), this);
        this._prefs.connectObject('changed::automatic', () => this._schedule(), this);
        this._schedule();

        // Watch GNOME's own idle inhibitors (including Keep Awake and media
        // players). Wait for known, active session state before auto-starting.
        const request = this._request = new Gio.Cancellable();
        Gio.DBusProxy.new_for_bus(Gio.BusType.SESSION, Gio.DBusProxyFlags.DO_NOT_AUTO_START,
            null, MANAGER, '/org/gnome/SessionManager', MANAGER, request, (_, result) => {
                try {
                    const proxy = Gio.DBusProxy.new_for_bus_finish(result);
                    if (request.is_cancelled())
                        return;
                    this._manager = proxy;
                    const check = () => {
                        if (this._automatic && !this._allowed())
                            this._close();
                    };
                    proxy.connectObject('g-properties-changed', check, 'notify::g-name-owner', check, this);
                } catch (error) {
                    if (!request.is_cancelled())
                        logError(error, 'Cannot check session idle inhibitors');
                }
            });
    }

    _allowed() {
        const property = key => this._manager?.get_cached_property(key)?.unpack();
        const flags = property('InhibitedActions');
        return property('SessionIsActive') && flags !== undefined && !(flags & InhibitFlags.IDLE);
    }

    _schedule() {
        if (this._watch)
            this._idle.remove_watch(this._watch);
        this._watch = 0;
        if (this._automatic)
            this._close();
        const blank = this._session.get_uint('idle-delay');
        this._delay = Math.min(120, Math.floor(blank / 2));
        if (this._delay && this._prefs.get_boolean('automatic')) {
            this._watch = this._idle.add_idle_watch(this._delay * 1000, () => {
                const idle = this._idle.get_idletime();
                if (idle >= this._delay * 1000 && idle < blank * 1000 && this._allowed())
                    this._show(true);
            });
        }
    }

    choose() {
        if (!this.enabled || this._dialog || this._root || Main.sessionMode.isLocked ||
            Main.sessionMode.isGreeter || Main.screenShield?.activationTime)
            return;
        if (Main.overview.visible)
            Main.overview.hide();
        const dialog = chooser(this._prefs, this._delay, () => this._show(false));
        this._dialog = dialog;
        dialog.connect('destroy', () => this._dialog = null);
        Main.layoutManager.connectObject('monitors-changed', () => dialog.close(), dialog);
        if (!dialog.open())
            dialog.destroy();
    }

    _show(automatic) {
        if (!this.enabled || this._root || Main.actionMode !== Shell.ActionMode.NORMAL ||
            Main.sessionMode.isLocked || Main.sessionMode.isGreeter || Main.screenShield?.activationTime ||
            Main.overview.visible || !Main.layoutManager.primaryMonitor)
            return;
        if (automatic && Main.layoutManager.monitors.some(m => global.display.get_monitor_in_fullscreen(m.index)))
            return;
        const root = new St.Widget({
            reactive: true, can_focus: true, accessible_name: 'A5OS screensaver',
            width: global.stage.width, height: global.stage.height, style: 'background-color: black;',
        });
        this._root = root;
        this._automatic = automatic;
        Main.uiGroup.add_child(root);
        this._grab = Main.pushModal(root, {actionMode: Shell.ActionMode.POPUP});
        const close = () => this._close();
        if (this._grab.is_revoked()) {
            close();
            return;
        }
        try {
            this._grab.connectObject('notify::revoked', close, root);
            Main.layoutManager.connectObject('monitors-changed', close, 'system-modal-opened', close, root);
            Main.sessionMode.connectObject('updated', close, root);
            // Yield as soon as the shield takes focus, including the idle
            // fade before the session enters unlock-dialog mode.
            global.stage.connectObject('notify::key-focus', () => {
                if (global.stage.key_focus !== root)
                    close();
            }, root);
            root.connect('event', (_actor, event) => {
                switch (event.type()) {
                case Clutter.EventType.KEY_PRESS:
                case Clutter.EventType.MOTION:
                case Clutter.EventType.BUTTON_PRESS:
                case Clutter.EventType.SCROLL:
                case Clutter.EventType.TOUCH_BEGIN:
                    close();
                    return Clutter.EVENT_STOP;
                }
                return Clutter.EVENT_PROPAGATE;
            });
            for (const monitor of Main.layoutManager.monitors) {
                const {x, y, width, height} = monitor;
                const art = canvas(this._prefs, width, height);
                art.set_position(x, y);
                root.add_child(art);
            }
            global.stage.context.get_backend().get_default_seat().inhibit_unfocus();
            this._cursor = global.backend.get_cursor_tracker();
            this._cursor.inhibit_cursor_visibility();
        } catch (error) {
            close();
            throw error;
        }
    }

    _close() {
        if (!this._root)
            return;
        const root = this._root;
        this._root = null;
        this._automatic = false;
        this._cursor?.uninhibit_cursor_visibility();
        if (this._cursor)
            global.stage.context.get_backend().get_default_seat().uninhibit_unfocus();
        this._cursor = null;
        Main.popModal(this._grab);
        this._grab = null;
        root.destroy();
    }

    disable() {
        this.enabled = false;
        this._request.cancel();
        this._manager?.disconnectObject(this);
        this._manager = null;
        this._dialog?.close();
        this._close();
        if (this._watch)
            this._idle.remove_watch(this._watch);
        this._watch = 0;
        this._session.disconnectObject(this);
        this._prefs.disconnectObject(this);
        this._session = this._prefs = this._idle = null;
    }
}
