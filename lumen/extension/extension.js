import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import St from 'gi://St';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {ControlsState} from 'resource:///org/gnome/shell/ui/overviewControls.js';

const APP = 'io.github.lumen.Launcher';
const PATH = '/io/github/lumen/Launcher';
const WINDOWS_IFACE = `
<node>
  <interface name="io.github.lumen.Windows">
    <method name="Activate">
      <arg type="s" direction="in" name="windowId"/>
      <arg type="b" direction="out" name="activated"/>
    </method>
  </interface>
</node>`;
const TIMEOUT_MS = 2000;
// Match the GTK header so the first frame and the native entry line up.
const WINDOW_WIDTH = 640;
const WINDOW_HEIGHT = 400;

function isLauncher(window) {
    return window?.get_gtk_application_id() === APP;
}

function canOpen() {
    return Main.actionMode === Shell.ActionMode.NORMAL &&
        !Main.sessionMode.isLocked && !Main.overview.visible;
}

function switchableWindows() {
    // Mutter's MRU list includes minimized windows. A null workspace spans
    // every workspace, with the usual task switcher exclusions.
    return global.display.get_tab_list(Meta.TabList.NORMAL, null).filter(window =>
        !window.skip_taskbar && !isLauncher(window) && window.get_workspace() &&
        !['org.gnome.Shell', 'org.a5os.Dock'].includes(window.get_gtk_application_id()));
}

function windowId(window) {
    return String(window.get_stable_sequence());
}

function windowSnapshot() {
    const tracker = Shell.WindowTracker.get_default();
    return switchableWindows().map(window => {
        const app = tracker.get_window_app(window);
        const workspace = window.is_on_all_workspaces() ? 0 : window.get_workspace().index() + 1;
        return [
            windowId(window),
            app?.get_app_info()?.get_id() ?? '',
            app?.get_name() || window.get_wm_class() || '',
            window.get_title() ?? '',
            workspace,
        ];
    });
}

export default class LumenExtension extends Extension {
    enable() {
        // Mutter emits overlay-key only for a tap. Leave all chord handling
        // and the user's configured overlay key intact.
        this._stock = GObject.signal_handler_find(global.display, {signalId: 'overlay-key'});
        if (!this._stock)
            throw new Error('GNOME overlay-key handler unavailable');

        this._windows = Gio.DBusExportedObject.wrapJSObject(WINDOWS_IFACE, this);
        this._windows.export(Gio.DBus.session, '/io/github/lumen/Windows');
        this._watch = Gio.bus_watch_name_on_connection(Gio.DBus.session, APP,
            Gio.BusNameWatcherFlags.NONE,
            (_bus, _name, owner) => this._owner = owner,
            () => this._owner = null);

        this._a11y = new Gio.Settings({schema_id: 'org.gnome.desktop.a11y.keyboard'});
        this._entry = this._createEntry();
        this._map = global.window_manager.connect('map', (_wm, actor) =>
            this._onMap(actor.meta_window));
        this._overlay = global.display.connect('overlay-key', () => this._onSuper());
        GObject.signal_handler_block(global.display, this._stock);
        // The standalone launcher doesn't install A5OS shortcut defaults.
        const shortcuts = Gio.SettingsSchemaSource.get_default().lookup('org.a5os.shortcuts', true);
        if (shortcuts && Main.sessionMode.currentMode === 'ubuntu') {
            this._shortcuts = new Gio.Settings({settings_schema: shortcuts});
            Main.wm.addKeybinding('a5os-open-lumen', this._shortcuts,
                Meta.KeyBindingFlags.IGNORE_AUTOREPEAT, Shell.ActionMode.NORMAL,
                () => this._onSuper(true));
        }

        // A5OS keeps the window picker as the last vertical overview state.
        // Leave horizontal workspace gestures and standalone Lumen alone.
        const adjustment = Main.overview._overview?.controls?._stateAdjustment;
        const bindings = new Gio.Settings({schema_id: 'org.gnome.shell.keybindings'});
        if (Main.sessionMode.currentMode === 'ubuntu' &&
            !bindings.get_strv('toggle-application-view').length &&
            adjustment?.upper === ControlsState.APP_GRID) {
            this._overviewAdjustment = adjustment;
            adjustment.upper = ControlsState.WINDOW_PICKER;
            // Shell initializes the picker state even when Ubuntu starts on
            // the desktop. Match the hidden overview before the first shortcut.
            if (!Main.overview.visible && !adjustment.getStateTransitionParams().transitioning)
                adjustment.value = ControlsState.HIDDEN;
        }

        // Warm the catalog and GTK without opening a window. GNOME Shell 51
        // promisifies Gio.DBusConnection.call in its environment module.
        this._lifetime = new Gio.Cancellable();
        Gio.DBus.session.call(
            'org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus',
            'StartServiceByName', new GLib.Variant('(su)', [APP, 0]),
            null, Gio.DBusCallFlags.NONE, TIMEOUT_MS, this._lifetime
        ).catch(() => {}); // Retry on the first actual request.
    }

    disable() {
        if (this._shortcuts)
            Main.wm.removeKeybinding('a5os-open-lumen');
        this._shortcuts = null;
        if (this._overviewAdjustment?.upper === ControlsState.WINDOW_PICKER)
            this._overviewAdjustment.upper = ControlsState.APP_GRID;
        this._overviewAdjustment = null;
        this._lifetime.cancel();
        this._clearRequest();
        Gio.bus_unwatch_name(this._watch);
        this._owner = null;
        this._windows.unexport();
        this._windows = null;
        global.window_manager.disconnect(this._map);
        global.display.disconnect(this._overlay);
        if (GObject.signal_handler_is_connected(global.display, this._stock))
            GObject.signal_handler_unblock(global.display, this._stock);
        this._entry.destroy();
        this._entry = null;
        this._a11y = null;
    }

    ActivateAsync([id], invocation) {
        // Resolve the stable ID again. A window may have closed or moved
        // since Super was pressed. Never use a stale MRU index for activation.
        let target;
        if (invocation.get_sender() === this._owner && canOpen() &&
            isLauncher(global.display.focus_window)) {
            target = switchableWindows().find(window => windowId(window) === id);
        }
        if (target) {
            if (target.minimized)
                target.unminimize();
            Main.activateWindow(target);
        }
        invocation.return_value(new GLib.Variant('(b)', [Boolean(target)]));
    }

    _onSuper(explicit = false) {
        if (!explicit && this._a11y.get_boolean('stickykeys-enable'))
            return;
        if (Main.actionMode === Shell.ActionMode.OVERVIEW) {
            Main.overview.hide();
            return;
        }
        if (!canOpen())
            return;

        if (this._request) {
            // Coalesce a second tap during cold startup.
            const request = this._request;
            request.reverse = !request.reverse;
            if (request.opening) {
                if (request.reverse)
                    this._endEntry();
                else
                    this._beginEntry(request);
            }
            return;
        }

        this._toggle(!isLauncher(global.display.focus_window));
    }

    // Keep a single accessible field for the lifetime of the extension.
    // Destroying a focused ClutterText on each map races AT-SPI notifications.
    _createEntry() {
        const entry = new St.Entry({
            style_class: 'search-entry',
            hint_text: 'Search',
            accessible_name: 'Search apps and windows',
            visible: false,
            can_focus: true,
            height: 68,
        });
        entry.set_primary_icon(new St.Icon({
            icon_name: 'system-search-symbolic',
            icon_size: 26,
        }));
        entry.clutter_text.max_length = 256;
        entry.clutter_text.connect('activate', () => {
            if (this._grab) {
                this._request.submit = true;
                entry.clutter_text.editable = false;
            }
        });
        const keys = new Clutter.KeyController();
        keys.connect('key-press', () => {
            if (!this._grab)
                return Clutter.EVENT_PROPAGATE;
            const [, symbol] = keys.get_key();
            if (symbol === Clutter.KEY_Return || symbol === Clutter.KEY_KP_Enter ||
                symbol === Clutter.KEY_ISO_Enter) {
                const [, pressed, latched] = keys.get_state();
                if ((pressed | latched) & Clutter.ModifierType.SHIFT_MASK) {
                    // Shift+Enter does not emit ClutterText's activate signal.
                    // Leave the field editable for pending input-method commits.
                    this._request.submit = true;
                    this._request.newWindow = true;
                    return Clutter.EVENT_STOP;
                }
            }
            if (symbol !== Clutter.KEY_Escape)
                return Clutter.EVENT_PROPAGATE;
            if (entry.get_text()) {
                this._request.submit = false;
                this._request.newWindow = false;
                entry.clutter_text.editable = true;
                entry.set_text('');
            } else {
                this._request.reverse = true;
                this._endEntry();
            }
            return Clutter.EVENT_STOP;
        });
        entry.add_action_full('launcher-keys', Clutter.EventPhase.CAPTURE, keys);
        Main.uiGroup.add_child(entry);
        return entry;
    }

    // GTK cannot focus its Wayland surface until the first frame maps. Give
    // typing during that interval a real, visible, focused search field.
    _beginEntry(request) {
        const area = Main.layoutManager.getWorkAreaForMonitor(request.monitor);
        const width = Math.min(WINDOW_WIDTH, area.width);
        const settings = St.Settings.get();
        const dark = settings.color_scheme === St.SystemColorScheme.PREFER_DARK;
        const accent = dark ? '#ff9a6b' : '#c94b22';
        const palette = settings.high_contrast ? '' : `
            background-color: ${dark ? '#28263b' : '#fbf7f5'};
            color: ${dark ? '#fcf8f6' : '#211d30'};
            caret-color: ${accent};
            border: 1px solid rgba(255,255,255,0.24);
            box-shadow: 0 8px 26px rgba(4,6,20,0.24);`;
        this._entry.style = `margin: 0; padding: 0 22px; border-radius: 25px;
            font-family: Lato; font-size: 1.53em; font-weight: normal;
            transition-duration: 0ms; ${palette}`;
        this._entry.get_primary_icon().style = `margin-right: 8px;
            ${settings.high_contrast ? '' : `color: ${accent};`}`;
        this._entry.get_hint_actor().style = 'margin: 0;';
        request.submit = false;
        request.newWindow = false;
        this._entry.width = width;
        this._entry.set_position(
            area.x + Math.round((area.width - width) / 2),
            area.y + Math.max(0, Math.round((area.height - WINDOW_HEIGHT) / 2)));
        this._entry.show();
        this._grab = Main.pushModal(this._entry, {actionMode: Shell.ActionMode.NORMAL});
        this._entry.clutter_text.grab_key_focus();
    }

    _endEntry() {
        if (!this._grab)
            return;

        Main.popModal(this._grab);
        this._grab = null;
        this._entry.hide();
        this._entry.clutter_text.editable = true;
        this._entry.set_text('');
    }

    _action(name, parameter, flags = Gio.DBusCallFlags.NONE) {
        return Gio.DBus.session.call(
            APP, PATH, 'org.freedesktop.Application', 'ActivateAction',
            new GLib.Variant('(sava{sv})', [name, [parameter], {}]),
            null, flags, TIMEOUT_MS, this._lifetime);
    }

    async _toggle(opening) {
        const deadline = GLib.get_monotonic_time() + TIMEOUT_MS * 1000;
        const request = {opening, deadline, monitor: global.display.get_current_monitor()};
        this._request = request;
        // A D-Bus reply alone doesn't guarantee GTK actually mapped a window.
        request.timer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, TIMEOUT_MS, () => {
            request.timer = 0;
            this._fallback(request);
            return GLib.SOURCE_REMOVE;
        });
        try {
            if (opening)
                this._beginEntry(request);
            const windows = opening ? windowSnapshot() : [];
            await this._action('toggle-windows', new GLib.Variant('(xa(ssssu))', [deadline, windows]));
            if (!opening && request === this._request) {
                this._clearRequest();
                if (request.reverse)
                    this._toggle(true);
            }
        } catch {
            this._fallback(request);
        }
    }

    _fallback(request) {
        if (request !== this._request)
            return;
        this._clearRequest();
        if (!request.reverse && canOpen())
            Main.overview.show();
    }

    _clearRequest() {
        this._endEntry();
        if (this._request?.timer)
            GLib.Source.remove(this._request.timer);
        this._request = null;
    }

    _onMap(window) {
        const request = this._request;
        if (!request?.opening || !isLauncher(window))
            return;

        const text = this._entry.get_text();
        this._clearRequest();
        if (request.reverse || !canOpen()) {
            this._toggle(false);
            return;
        }

        const layout = Main.layoutManager;
        const monitor = layout.monitors[request.monitor] ?? layout.primaryMonitor;
        if (monitor) {
            const area = layout.getWorkAreaForMonitor(monitor.index);
            const frame = window.get_frame_rect();
            // Keep the search field fixed as the result list shrinks.
            const height = Math.max(WINDOW_HEIGHT, frame.height);
            window.move_frame(false,
                area.x + Math.max(0, Math.round((area.width - frame.width) / 2)),
                area.y + Math.max(0, Math.round((area.height - height) / 2)));
        }
        // GNOME 51 sets the initial animation transform before emitting
        // our map callback. Present the launcher fully visible on frame one.
        const actor = window.get_compositor_private();
        actor.set_scale(1, 1);
        actor.opacity = 255;
        // Always complete the handoff, even if GTK received the whole query.
        // An early Enter must wait for the full input before selecting a result.
        const prefix = new GLib.Variant('(xsb)', [request.deadline, text, request.submit]);
        const action = request.submit && request.newWindow ? 'prefill-new' : 'prefill';
        this._action(action, prefix, Gio.DBusCallFlags.NO_AUTO_START).catch(() => {});
        Main.activateWindow(window);
    }
}
