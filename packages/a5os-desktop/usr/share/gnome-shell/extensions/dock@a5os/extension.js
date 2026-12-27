import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import St from 'gi://St';

import {Extension, InjectionManager} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const DOCK = 'org.a5os.Dock';
const LUMEN = 'io.github.lumen.Launcher';
const INTERFACE = `
<node>
  <interface name="org.a5os.Dock">
    <method name="Snapshot">
      <arg type="as" direction="out" name="runningDesktopIds"/>
      <arg type="s" direction="out" name="focusedDesktopId"/>
      <arg type="i" direction="out" name="availableLength"/>
    </method>
    <signal name="Changed"/>
    <method name="Action">
      <arg type="s" direction="in" name="desktopId"/>
      <arg type="s" direction="in" name="action"/>
    </method>
    <method name="Hold">
      <arg type="b" direction="in" name="enabled"/>
    </method>
    <method name="Dragging">
      <arg type="b" direction="in" name="enabled"/>
    </method>
  </interface>
</node>`;

function windows() {
    // All workspaces, including minimized windows, in Mutter's MRU order.
    return global.display.get_tab_list(Meta.TabList.NORMAL, null).filter(window =>
        !window.skip_taskbar && window.get_workspace() &&
        ![DOCK, LUMEN, 'org.gnome.Shell'].includes(window.get_gtk_application_id()));
}

function desktopId(window) {
    return Shell.WindowTracker.get_default().get_window_app(window)?.get_app_info()?.get_id();
}

function geometry(settings) {
    const monitor = Main.layoutManager.primaryMonitor;
    const edge = settings.get_string('dock-position');
    const vertical = edge === 'LEFT' || edge === 'RIGHT';
    const area = monitor && Main.layoutManager.getWorkAreaForMonitor(monitor.index);
    return {monitor, edge, vertical, area};
}

export default class DockExtension extends Extension {
    enable() {
        this._settings = new Gio.Settings({schema_id: 'org.gnome.shell.extensions.dash-to-dock'});
        this._tracked = new Set();
        this._sensor = new St.Widget({reactive: true, track_hover: true, visible: false});
        this._sensor.connect('destroy', () => { this._sensor = null; });
        Main.layoutManager.addChrome(this._sensor);
        this._sensor.connect('notify::hover', () => {
            if (this._sensor.hover) {
                this._revealed = true;
                this._queuePosition();
            }
        });
        this._cursor = global.backend.get_cursor_tracker();
        this._injections = new InjectionManager();
        this._dash = Main.overview.dash;
        this._dashVisible = this._dash.visible;
        this._dash.connectObject('notify::visible', () => {
            if (this._dock)
                this._dash.hide();
        }, this);

        const refresh = () => this._queue();
        global.display.connectObject(
            'window-created', (_display, window) => this._prepare(window),
            'notify::focus-window', refresh,
            'workareas-changed', refresh,
            'in-fullscreen-changed', refresh, this);
        global.window_manager.connectObject(
            'map', (_wm, actor) => this._map(actor.meta_window),
            'destroy', refresh, 'minimize', refresh, 'unminimize', refresh, this);
        global.workspace_manager.connectObject('active-workspace-changed', refresh, this);
        Main.layoutManager.connectObject('monitors-changed', refresh, this);
        Main.overview.connectObject('showing', refresh, 'hidden', refresh, this);
        Shell.WindowTracker.get_default().connectObject('tracked-windows-changed', refresh, this);
        const reposition = () => this._queuePosition();
        this._settings.connectObject(
            'changed::dock-position', refresh,
            'changed::dock-fixed', reposition,
            'changed::intellihide', reposition,
            'changed::autohide', reposition, this);
        this._bus = Gio.DBusExportedObject.wrapJSObject(INTERFACE, this);
        this._bus.export(Gio.DBus.session, '/org/a5os/Dock');
        this._owners = new Map();
        this._watches = [DOCK, LUMEN].map(name =>
            Gio.bus_watch_name_on_connection(Gio.DBus.session, name, Gio.BusNameWatcherFlags.NONE,
                (_bus, _name, owner) => this._owners.set(name, owner),
                () => {
                    this._owners.delete(name);
                    if (name === DOCK)
                        this._held = false;
                    else
                        this._dragging = false;
                    this._queue();
                }));
        this._failures = 0;
        this._launch();
    }

    disable() {
        for (const id of this._watches)
            Gio.bus_unwatch_name(id);
        this._bus.unexport();
        this._bus = null;
        for (const obj of [global.display, global.window_manager, global.workspace_manager,
            Main.layoutManager, Main.overview, Shell.WindowTracker.get_default(), this._settings,
            this._dash, ...this._tracked])
            obj.disconnectObject(this);
        this._tracked.clear();
        this._reset();
        this._sensor?.destroy();
        for (const id of [this._retry, this._pending]) {
            if (id)
                GLib.Source.remove(id);
        }
        this._retry = this._pending = 0;
        this._dragging = false;
        this._last = this._windows = null;
        this._client?.get_subprocess().send_signal(15);
        this._client = null;
    }

    _launch() {
        const launcher = new Gio.SubprocessLauncher({flags: Gio.SubprocessFlags.NONE});
        try {
            this._client = Meta.WaylandClient.new_subprocess(global.context, launcher,
                ['/usr/bin/a5os-dock']);
        } catch (error) {
            console.error('Cannot launch A5OS Dock', error);
            return;
        } finally {
            launcher.close();
        }
        const client = this._client;
        const started = GLib.get_monotonic_time();
        client.get_subprocess().wait_async(null, (process, result) => {
            process.wait_finish(result);
            if (this._client !== client)
                return;
            this._client = null;
            this._reset();
            // Leave the stock dash available after repeated startup failures.
            if (GLib.get_monotonic_time() - started > 30 * GLib.USEC_PER_SEC)
                this._failures = 0;
            if (++this._failures <= 3) {
                this._retry = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, 2 ** (this._failures - 1), () => {
                    this._retry = 0;
                    this._launch();
                    return GLib.SOURCE_REMOVE;
                });
            }
        });
    }

    _reset() {
        this._dock = null;
        this._held = this._revealed = false;
        this._sensor?.hide();
        this._watchPointer(false);
        this._injections.clear();
        this._dash.visible = this._dashVisible;
    }

    _prepare(window) {
        // Set the type before Mutter makes its focus-on-map decision. Leave
        // GTK menus, tooltips and drag surfaces attached to their parent.
        if (!this._client?.owns_window(window) || window.get_transient_for() ||
            ![Meta.WindowType.NORMAL, Meta.WindowType.DOCK].includes(window.get_window_type()))
            return false;
        window.set_type(Meta.WindowType.DOCK);
        window.hide_from_window_list();
        window.stick();
        return true;
    }

    _map(window) {
        if (this._prepare(window)) {
            if (!this._dock) {
                // A hidden Shell dash never maps its icons. GNOME 51 still
                // tries to measure them after a favorite or window changes.
                this._dash.setMaxSize(-1, -1);
                this._injections.overrideMethod(this._dash, 'setMaxSize', () => () => {});
            }
            this._dock = window;
            this._track(window);
            this._dash.hide();
            this._position(windows());
        }
        this._queue();
    }

    _track(window) {
        if (this._tracked.has(window))
            return;
        this._tracked.add(window);
        const reposition = () => this._queuePosition();
        window.connectObject(
            'position-changed', reposition, 'size-changed', reposition,
            'workspace-changed', () => this._queue(),
            'unmanaged', () => {
                window.disconnectObject(this);
                this._tracked.delete(window);
                if (this._dock === window)
                    this._reset();
                this._queue();
            }, this);
    }

    _queue() {
        // A focus or membership change can arrive during a pending move.
        this._windows = null;
        this._queuePosition();
    }

    _queuePosition() {
        if (!this._bus || this._pending)
            return;
        this._pending = GLib.idle_add(GLib.PRIORITY_DEFAULT_IDLE, () => {
            this._pending = 0;
            // Window objects report live geometry. Reuse membership during
            // moves and pointer events, but always check overlap again.
            if (this._windows) {
                this._position(this._windows);
                return GLib.SOURCE_REMOVE;
            }
            const list = windows();
            this._windows = list;
            this._position(list);
            for (const window of list)
                this._track(window);
            const state = this._snapshot(list);
            const last = this._last;
            if (!last || state[1] !== last[1] || state[2] !== last[2] ||
                state[0].length !== last[0].length || state[0].some((id, i) => id !== last[0][i])) {
                this._last = state;
                this._bus.emit_signal('Changed', null);
            }
            return GLib.SOURCE_REMOVE;
        });
    }

    _watchPointer(enabled) {
        if (enabled && !this._motion) {
            this._motion = this._cursor.connect('position-invalidated', () => {
                if (!this._pending && !this._inside())
                    this._queuePosition();
            });
        } else if (!enabled && this._motion) {
            this._cursor.disconnect(this._motion);
            this._motion = 0;
        }
    }

    _inside() {
        const [x, y] = global.get_pointer();
        const rect = this._dock.get_frame_rect();
        return x >= rect.x && x < rect.x + rect.width && y >= rect.y && y < rect.y + rect.height;
    }

    _position(list) {
        const actor = this._dock?.get_compositor_private();
        if (!actor || !this._sensor)
            return;
        const {monitor, area, edge, vertical} = geometry(this._settings);
        const blocked = !monitor || Main.overview.visible || global.display.get_monitor_in_fullscreen(monitor.index);
        if (blocked) {
            this._revealed = false;
            this._watchPointer(false);
            this._sensor?.hide();
            actor.hide();
            return;
        }
        const rect = this._dock.get_frame_rect();
        const dx = Math.max(0, area.width - rect.width);
        const dy = Math.max(0, area.height - rect.height);
        const x = area.x + (vertical ? (edge === 'LEFT' ? 0 : dx) : Math.round(dx / 2));
        const y = area.y + (vertical ? Math.round(dy / 2) : (edge === 'TOP' ? 0 : dy));
        if (rect.x !== x || rect.y !== y)
            this._dock.move_frame(false, x, y);

        const auto = this._settings.get_boolean('autohide');
        const overlaps = window => {
            if (window.minimized || !window.showing_on_its_workspace())
                return false;
            const other = window.get_frame_rect();
            return other.x < x + rect.width && other.x + other.width > x &&
                other.y < y + rect.height && other.y + other.height > y;
        };
        const hide = !this._settings.get_boolean('dock-fixed') &&
            (this._settings.get_boolean('intellihide') ? list.some(overlaps) : auto);
        this._revealed = hide && auto && (this._revealed || actor.visible) && this._inside();
        this._watchPointer(this._revealed);
        actor.visible = !hide || this._revealed || this._held || this._dragging;
        if (auto && !actor.visible) {
            this._sensor.set_position(edge === 'RIGHT' ? area.x + area.width - 1 : x,
                edge === 'BOTTOM' ? area.y + area.height - 1 : y);
            this._sensor.set_size(vertical ? 1 : rect.width, vertical ? rect.height : 1);
            this._sensor.show();
        } else {
            this._sensor?.hide();
        }
    }

    Snapshot() {
        // The client normally reads immediately after Changed. Only rescan
        // when a newer event has invalidated the published snapshot.
        return this._last && this._windows ? this._last : this._snapshot(windows());
    }

    _snapshot(list) {
        const {area, vertical} = geometry(this._settings);
        const ids = list.map(desktopId);
        const focused = list.findIndex(window => window.appears_focused);
        const length = area ? (vertical ? area.height : area.width) : 0;
        return [[...new Set(ids.filter(Boolean))], ids[focused] ?? '', length];
    }

    ActionAsync([id, action], invocation) {
        const sender = invocation.get_sender();
        invocation.return_value(null);
        if (!this._dock || sender !== this._owners.get(DOCK) ||
            Main.sessionMode.isLocked || Main.overview.visible)
            return;
        const target = windows().find(window => desktopId(window) === id);
        if (!target)
            return;
        if (action === 'quit') {
            Shell.WindowTracker.get_default().get_window_app(target).request_quit();
        } else if (action === 'toggle') {
            if (target.appears_focused && target.can_minimize()) {
                target.minimize();
            } else {
                if (target.minimized)
                    target.unminimize();
                Main.activateWindow(target);
            }
        }
    }

    HoldAsync([enabled], invocation) {
        if (invocation.get_sender() === this._owners.get(DOCK)) {
            this._held = enabled;
            this._queuePosition();
        }
        invocation.return_value(null);
    }

    DraggingAsync([enabled], invocation) {
        if (invocation.get_sender() === this._owners.get(LUMEN)) {
            this._dragging = enabled;
            this._queuePosition();
        }
        invocation.return_value(null);
    }
}
