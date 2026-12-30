import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Mtk from 'gi://Mtk';
import Shell from 'gi://Shell';
import St from 'gi://St';

import {Extension, InjectionManager} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as DND from 'resource:///org/gnome/shell/ui/dnd.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {DockSlide, INSET} from './slide.js';
import {WindowPreviews} from './previews.js';

const DOCK = 'org.a5os.Dock';
const LUMEN = 'io.github.lumen.Launcher';
const INTERFACE = `
<node>
  <interface name="org.a5os.Dock">
    <method name="Snapshot">
      <arg type="as" direction="out" name="runningDesktopIds"/>
      <arg type="s" direction="out" name="focusedDesktopId"/>
      <arg type="i" direction="out" name="availableLength"/>
      <arg type="a{s(ubu)}" direction="out" name="appStatus"/>
    </method>
    <signal name="Changed"/>
    <method name="Icons">
      <arg type="a(siii)" direction="in" name="tiles"/>
    </method>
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

function activate(window) {
    if (window.minimized)
        window.unminimize();
    Main.activateWindow(window);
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
        this._settings = new Gio.Settings({schema_id: 'org.a5os.dock'});
        this._tracked = new Set();
        this._icons = new Map();
        this._previousIcons = new Map();
        this._sensor = new St.Widget({reactive: true, track_hover: true, visible: false});
        this._sensor.connect('destroy', () => { this._sensor = null; });
        Main.layoutManager.addChrome(this._sensor);
        const reveal = () => {
            this._revealed = true;
            this._queuePosition();
        };
        this._sensor.connect('notify::hover', () => {
            if (this._sensor.hover)
                reveal();
        });
        // Wayland file drags have their own grab and don't generate hover
        // events. Reveal at the same edge without accepting the drop in Shell.
        this._sensor._delegate = {
            handleDragOver() {
                reveal();
                return DND.DragMotionResult.CONTINUE;
            },
        };
        this._cursor = global.backend.get_cursor_tracker();
        this._injections = new InjectionManager();
        this._dash = Main.overview.dash;
        this._dashVisible = this._dash.visible;
        this._dash.connectObject('notify::visible', () => {
            if (this._dock)
                this._dash.hide();
        }, 'destroy', () => {
            // Shell ends without disabling extensions. For a moment it still
            // runs their callbacks, after most of its objects are gone.
            this._ended = true;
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
        // Shell owns the notification list. The dock only needs counts.
        const watch = source => source.connectObject('notify::count', refresh, this);
        Main.messageTray.getSources().forEach(watch);
        Main.messageTray.connectObject(
            'source-added', (_tray, source) => {
                watch(source);
                refresh();
            },
            'source-removed', (_tray, source) => {
                source.disconnectObject(this);
                refresh();
            }, this);
        const reposition = () => this._queuePosition();
        St.Settings.get().connectObject(
            'notify::enable-animations', reposition,
            'notify::reduced-motion', reposition, this);
        this._settings.connectObject(
            'changed::dock-position', () => {
                this._dismissPreviews();
                refresh();
            },
            'changed::animation-time', reposition,
            'changed::background-opacity', reposition,
            'changed::hide-delay', () => {
                this._cancelHide();
                reposition();
            },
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
                    if (name === DOCK) {
                        this._held = false;
                        this._dismissPreviews();
                    } else {
                        this._dragging = false;
                    }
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
            St.Settings.get(), this._dash, Main.messageTray, ...Main.messageTray.getSources(),
            ...this._tracked])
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
            if (this._client !== client || this._ended)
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
        if (this._ended)
            return;
        this._dismissPreviews();
        this._cancelHide();
        this._icons.clear();
        for (const [window, previous] of this._previousIcons)
            window.set_icon_geometry(previous);
        this._previousIcons.clear();
        this._slide?.destroy();
        this._slide = null;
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
                this._slide = new DockSlide(window.get_compositor_private());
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
        const reposition = () => {
            if (window === this._dock)
                this._iconsDirty = true;
            this._queuePosition();
        };
        window.connectObject(
            'position-changed', reposition, 'size-changed', reposition,
            'workspace-changed', () => this._queue(),
            'notify::demands-attention', () => this._queue(),
            'notify::urgent', () => this._queue(),
            'unmanaged', () => {
                window.disconnectObject(this);
                this._tracked.delete(window);
                this._previousIcons.delete(window);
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
        if (!this._bus || this._pending || this._ended)
            return;
        this._pending = GLib.idle_add(GLib.PRIORITY_DEFAULT_IDLE, () => {
            this._pending = 0;
            // Window objects report live geometry. Reuse membership during
            // moves and pointer events, but always check overlap again.
            const refresh = !this._windows;
            const list = this._windows ??= windows();
            this._position(list);
            if (!refresh && !this._iconsDirty)
                return GLib.SOURCE_REMOVE;
            const ids = list.map(desktopId);
            this._syncIcons(list, ids);
            if (this._previews) {
                const id = this._previews.id;
                const icon = this._icons.get(id);
                if (icon) {
                    const matches = list.filter((_, i) => ids[i] === id);
                    this._previews.sync(matches, icon, this._dock.get_frame_rect());
                } else {
                    this._dismissPreviews();
                }
            }
            this._iconsDirty = false;
            if (!refresh)
                return GLib.SOURCE_REMOVE;
            for (const window of list)
                this._track(window);
            const state = this._snapshot(list, ids);
            const last = this._last;
            if (!last || state[1] !== last[1] || state[2] !== last[2] ||
                JSON.stringify(state[3]) !== JSON.stringify(last[3]) ||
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
                if (!this._pending && this._inside() !== this._revealed)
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

    _cancelHide() {
        if (this._hideTimer)
            GLib.Source.remove(this._hideTimer);
        this._hideTimer = 0;
    }

    _position(list, elapsed = false) {
        const actor = this._dock?.get_compositor_private();
        if (!actor || !this._sensor)
            return;
        const {monitor, area, edge, vertical} = geometry(this._settings);
        const blocked = !monitor || Main.overview.visible || global.display.get_monitor_in_fullscreen(monitor.index);
        if (blocked) {
            this._dismissPreviews();
            this._cancelHide();
            this._revealed = false;
            this._watchPointer(false);
            this._sensor?.hide();
            this._slide.setVisible(false, edge, 0);
            return;
        }
        const rect = this._dock.get_frame_rect();
        const dx = Math.max(0, area.width - rect.width);
        const dy = Math.max(0, area.height - rect.height);
        const x = area.x + (vertical ? (edge === 'LEFT' ? 0 : dx) : Math.round(dx / 2));
        const y = area.y + (vertical ? Math.round(dy / 2) : (edge === 'TOP' ? 0 : dy));
        if (rect.x !== x || rect.y !== y)
            this._dock.move_frame(false, x, y);

        if (this._held || this._dragging || Main.sessionMode.isLocked)
            this._dismissPreviews();
        this._slide.backdrop(rect, this._settings.get_double('background-opacity'));
        const auto = this._settings.get_boolean('autohide');
        const overlaps = window => {
            if (window.minimized || !window.showing_on_its_workspace())
                return false;
            const other = window.get_frame_rect();
            // Do not dodge a window that only touches the transparent gutter.
            return other.x < x + rect.width - INSET && other.x + other.width > x + INSET &&
                other.y < y + rect.height - INSET && other.y + other.height > y + INSET;
        };
        const hide = !this._settings.get_boolean('dock-fixed') &&
            (this._settings.get_boolean('intellihide') ? list.some(overlaps) : auto);
        this._revealed = hide && auto && (this._revealed || this._slide.shown) && this._inside();
        const shown = !hide || this._revealed || this._held || this._dragging || !!this._previews;
        const delay = Math.clamp(this._settings.get_double('hide-delay'), 0, 2) * 1000;
        // A brief overlap or pointer excursion shouldn't displace the dock.
        // Recheck the live window positions once, without restarting the
        // timer on every frame of a window move.
        if (!shown && this._slide.shown && !elapsed && delay > 0) {
            this._watchPointer(auto);
            this._sensor.hide();
            this._hideTimer ||= GLib.timeout_add(GLib.PRIORITY_DEFAULT, delay, () => {
                this._hideTimer = 0;
                this._position(this._windows ?? windows(), true);
                return GLib.SOURCE_REMOVE;
            });
            return;
        }
        this._cancelHide();
        this._watchPointer(this._revealed);
        const prefs = St.Settings.get();
        const animate = prefs.enable_animations && prefs.reduced_motion !== St.ReducedMotion.REDUCE;
        const seconds = this._settings.get_double('animation-time');
        this._slide.setVisible(shown, edge, animate ? Math.clamp(seconds, 0, 1) * 1000 : 0);
        if (auto && !shown) {
            this._sensor.set_position(edge === 'RIGHT' ? area.x + area.width - 1 : x,
                edge === 'BOTTOM' ? area.y + area.height - 1 : y);
            this._sensor.set_size(vertical ? 1 : rect.width, vertical ? rect.height : 1);
            this._sensor.show();
        } else {
            this._sensor?.hide();
        }
    }

    SnapshotAsync(_args, invocation) {
        const [ids, focus, length, status] = this._last && this._windows
            ? this._last : this._snapshot(windows());
        const client = invocation.get_sender() === this._owners.get(DOCK);
        invocation.return_value(new GLib.Variant('(assia{s(ubu)})',
            [ids, focus, length, client && !Main.sessionMode.isLocked ? status : {}]));
    }

    _snapshot(list, ids = list.map(desktopId)) {
        const {area, vertical} = geometry(this._settings);
        const focused = list.findIndex(window => window.appears_focused);
        const length = area ? (vertical ? area.height : area.width) : 0;
        const running = [...new Set(ids.filter(Boolean))];
        const status = Object.create(null);
        for (const [i, window] of list.entries()) {
            if (!ids[i])
                continue;
            const entry = status[ids[i]] ??= [0, false, 0];
            entry[0]++;
            entry[1] ||= window.demands_attention || window.urgent;
        }
        for (const source of Main.messageTray.getSources()) {
            const id = (source.app ?? source._app)?.get_id?.();
            if (id && source.count)
                (status[id] ??= [0, false, 0])[2] += source.count;
        }
        return [running, ids[focused] ?? '', length, status];
    }

    IconsAsync([tiles], invocation) {
        if (invocation.get_sender() === this._owners.get(DOCK)) {
            this._icons = new Map(tiles.map(([id, x, y, size]) => [id, {x, y, size}]));
            this._iconsDirty = true;
            this._queuePosition();
        }
        invocation.return_value(null);
    }

    // Let GNOME animate minimize and restore for every window of the app,
    // including actions initiated from a shortcut or a title bar.
    _syncIcons(list, ids) {
        if (!this._dock)
            return;
        const frame = this._dock.get_frame_rect();
        const active = new Set();
        for (const [index, window] of list.entries()) {
            const icon = this._icons.get(ids[index]);
            if (!icon || icon.x < 0 || icon.y < 0 || icon.size <= 0 ||
                icon.x + icon.size > frame.width || icon.y + icon.size > frame.height)
                continue;
            active.add(window);
            const [hasIcon, current] = window.get_icon_geometry();
            if (!this._previousIcons.has(window))
                this._previousIcons.set(window, hasIcon ? current : null);
            const rect = new Mtk.Rectangle({
                x: frame.x + icon.x, y: frame.y + icon.y,
                width: icon.size, height: icon.size,
            });
            if (!hasIcon || !rect.equal(current))
                window.set_icon_geometry(rect);
        }
        for (const [window, previous] of this._previousIcons) {
            if (!active.has(window)) {
                window.set_icon_geometry(previous);
                this._previousIcons.delete(window);
            }
        }
    }

    _dismissPreviews() {
        if (!this._previews)
            return;
        this._previews.destroy();
        this._previews = null;
        this._queuePosition();
    }

    _showPreviews(id, matches) {
        const icon = this._icons.get(id);
        const {monitor, area, edge, vertical} = geometry(this._settings);
        if (!icon || !this._slide.shown || this._held || this._dragging ||
            Main.actionMode !== Shell.ActionMode.NORMAL || !area ||
            global.display.get_monitor_in_fullscreen(monitor.index) || this._previews?.id === id)
            return;

        this._dismissPreviews();
        const dismiss = () => this._dismissPreviews();
        const act = (window, action) => {
            // Never substitute a sibling if a window closes under the pointer.
            dismiss();
            if (Main.actionMode !== Shell.ActionMode.NORMAL || Main.sessionMode.isLocked ||
                Main.overview.visible || !windows().includes(window) || desktopId(window) !== id)
                return;
            if (action === 'activate')
                activate(window);
            else if (action === 'minimize' && window.can_minimize())
                window.minimize();
            else if (action === 'close' && window.can_close())
                window.delete(global.get_current_time());
        };
        this._previews = new WindowPreviews(id, area, edge, vertical, act, dismiss);
        this._previews.sync(matches, icon, this._dock.get_frame_rect());
        this._queuePosition();
    }

    ActionAsync([id, action], invocation) {
        const sender = invocation.get_sender();
        invocation.return_value(null);
        if (!this._dock || sender !== this._owners.get(DOCK) ||
            Main.sessionMode.isLocked || Main.overview.visible)
            return;
        const matches = windows().filter(window => desktopId(window) === id);
        const target = matches[0];
        if (!target)
            return;
        if (action === 'preview') {
            this._showPreviews(id, matches);
            return;
        }
        this._dismissPreviews();
        if (action === 'quit') {
            Shell.WindowTracker.get_default().get_window_app(target).request_quit();
        } else if (action === 'next' || action === 'previous') {
            // MRU order changes on every activation and would alternate
            // between just two windows. Use creation order for cycling.
            matches.sort((a, b) => a.get_stable_sequence() - b.get_stable_sequence());
            const index = matches.findIndex(window => window.appears_focused);
            const step = action === 'next' ? 1 : -1;
            const next = index < 0 ? target : matches[(index + step + matches.length) % matches.length];
            activate(next);
        } else if (action === 'toggle') {
            if (target.appears_focused && target.can_minimize())
                target.minimize();
            else
                activate(target);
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
