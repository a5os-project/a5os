// Only the registered Monitor may change its own compact window. Wayland
// leaves stacking to the compositor, so this is the only Shell-side action.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const ID = 'org.a5os.Monitor';
const INTERFACE = `<node>
  <interface name="org.a5os.MiniMonitor">
    <method name="SetAbove">
      <arg type="b" direction="in" name="pinned"/>
      <arg type="b" direction="out" name="applied"/>
    </method>
  </interface>
</node>`;

export class Monitor {
    enable() {
        this._watch = Gio.bus_watch_name_on_connection(Gio.DBus.session, ID,
            Gio.BusNameWatcherFlags.NONE, (_bus, _name, owner) => this._owner = owner,
            () => this._owner = null);
        this._bus = Gio.DBusExportedObject.wrapJSObject(INTERFACE, this);
        this._bus.export(Gio.DBus.session, '/org/a5os/MiniMonitor');
    }

    SetAboveAsync([pinned], invocation) {
        const sender = invocation.get_sender();
        const window = sender === this._owner && !Main.sessionMode.isLocked &&
            global.get_window_actors().map(actor => actor.meta_window).find(w =>
                w?.get_client_type() === Meta.WindowClientType.WAYLAND &&
                w.get_gtk_application_id() === ID && w.get_title() === 'Mini Monitor' &&
                w.get_gtk_unique_bus_name() === sender);
        if (window) {
            if (pinned)
                window.make_above();
            else
                window.unmake_above();
            this._pinned = pinned ? new WeakRef(window) : null;
        }
        invocation.return_value(new GLib.Variant('(b)', [Boolean(window)]));
    }

    disable() {
        if (this._watch)
            Gio.bus_unwatch_name(this._watch);
        this._bus?.unexport();
        const window = this._pinned?.deref();
        if (window && global.get_window_actors().some(actor => actor.meta_window === window))
            window.unmake_above();
        this._pinned = null;
        this._owner = null;
    }
}
