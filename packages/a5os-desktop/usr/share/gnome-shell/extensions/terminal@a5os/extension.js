import GDesktopEnums from 'gi://GDesktopEnums';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GnomeDesktop from 'gi://GnomeDesktop';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const QUICK = 'org.a5os.QuickTerminal';
const GHOSTTY = 'com.mitchellh.ghostty';
const TERMINAL = '/usr/bin/xdg-terminal-exec';

// Keep personal terminal configurations out of login-time preparation.
async function stockProfile(lifetime) {
    const dir = Gio.File.new_for_path(GLib.get_user_config_dir() + '/ghostty');
    const config = dir.get_child('config.ghostty');
    const expected = 'config-file = ?/usr/share/a5os/terminal/config.ghostty\n' +
        'config-file = ?local.ghostty\n';
    const stat = file => file.query_info_async('standard::size,standard::type',
        Gio.FileQueryInfoFlags.NOFOLLOW_SYMLINKS, GLib.PRIORITY_DEFAULT, lifetime);
    const info = await stat(config);
    if (info.get_file_type() !== Gio.FileType.REGULAR || info.get_size() !== expected.length)
        return false;
    for (const name of ['config', 'local.ghostty']) {
        try {
            await stat(dir.get_child(name));
            return false;
        } catch (error) {
            if (!error.matches(Gio.IOErrorEnum, Gio.IOErrorEnum.NOT_FOUND))
                throw error;
        }
    }

    const stream = await config.read_async(GLib.PRIORITY_DEFAULT, lifetime);
    const input = new Gio.DataInputStream({base_stream: stream});
    try {
        await input.fill_async(expected.length + 1, GLib.PRIORITY_DEFAULT, lifetime);
        return new TextDecoder().decode(input.peek_buffer()) === expected;
    } finally {
        input.close_async(GLib.PRIORITY_DEFAULT, null, null);
    }
}

function isQuick(window) {
    return window.get_window_type() === Meta.WindowType.NORMAL &&
        window.get_wm_class() === QUICK && !window.get_transient_for();
}

export default class Terminal extends Extension {
    enable() {
        const settings = this.getSettings();
        this._lifetime = new Gio.Cancellable();
        this._pending = [];
        this._requested = false;
        this._watchPreferences();
        this._owner = Gio.bus_watch_name_on_connection(Gio.DBus.session, GHOSTTY,
            Gio.BusNameWatcherFlags.NONE, (_bus, _name, owner) => {
                this._running = owner;
            }, () => this._running = null);
        Main.layoutManager.connectObject('startup-complete', () => {
            if (settings.get_strv('a5os-open-terminal').length)
                this._resolveTerminal('prepare');
        }, this);
        Main.wm.addKeybinding('a5os-open-terminal', settings, Meta.KeyBindingFlags.IGNORE_AUTOREPEAT,
            Shell.ActionMode.NORMAL, () => {
                this._requested = true;
                if (this._ghostty)
                    this._open(this._ghostty);
                else
                    this._resolveTerminal('open');
            });
        this._map = global.window_manager.connect('map', (_wm, actor) => {
            const window = actor.meta_window;
            if (!this._pending.length || window.get_wm_class() !== GHOSTTY ||
                window.get_window_type() !== Meta.WindowType.NORMAL || window.get_transient_for())
                return;
            const now = GLib.get_monotonic_time();
            this._pending = this._pending.filter(request => request.deadline > now);
            const request = this._pending[0];
            if (!request || (request.owner && request.owner !== window.get_gtk_unique_bus_name()))
                return;
            this._pending.shift();
            // GNOME 51 sets the opening transform just before this signal.
            actor.set_scale(1, 1);
            actor.opacity = 255;

            // Under strict focus policy, activate the requested window when
            // it actually maps, provided the user hasn't switched away.
            if (request.owner && Meta.prefs_get_focus_new_windows() === GDesktopEnums.FocusNewWindows.STRICT &&
                request.focus === global.display.focus_window?.get_stable_sequence() &&
                Main.actionMode === Shell.ActionMode.NORMAL &&
                window.located_on_workspace(global.workspace_manager.get_active_workspace()))
                window.activate(global.get_current_time());
        });
        Main.wm.addKeybinding('a5os-quick-terminal', settings, Meta.KeyBindingFlags.IGNORE_AUTOREPEAT,
            Shell.ActionMode.NORMAL, () => this._toggle());
        global.display.connectObject('workareas-changed', () => {
            if (this._window && !this._window.minimized)
                this._fit(this._window.get_monitor());
        }, this);
    }

    // Keep xdg-terminal-exec authoritative without starting a process for
    // every keypress. Only cache the stock entry. A change to a preference
    // list or the installed apps invalidates even an in-flight lookup.
    _watchPreferences() {
        this._generation = 0;
        this._monitors = [];
        const invalidate = () => {
            if (this._generation !== null)
                this._generation++;
            // Shell rebuilds its app list shortly after login. Recheck a
            // cached choice once the burst settles, outside the key handler.
            if (this._ghostty || this._refresh) {
                this._ghostty = null;
                if (this._refresh)
                    GLib.Source.remove(this._refresh);
                this._refresh = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 150, () => {
                    this._refresh = 0;
                    if (!this._ghostty)
                        this._resolveTerminal('refresh');
                    return GLib.SOURCE_REMOVE;
                });
            }
        };
        Shell.AppSystem.get_default().connectObject('installed-changed', invalidate, this);
        const directories = new Set([GLib.get_user_config_dir(), ...GLib.get_system_config_dirs(),
            ...GLib.get_system_data_dirs().map(dir => dir + '/xdg-terminal-exec')]);
        for (const dir of directories) {
            try {
                const monitor = Gio.File.new_for_path(dir).monitor_directory(Gio.FileMonitorFlags.NONE, null);
                monitor.connect('changed', (_monitor, file) => {
                    if (file.get_basename()?.endsWith('xdg-terminals.list'))
                        invalidate();
                });
                this._monitors.push(monitor);
            } catch {
                // If not all preferences can be watched, resolve on each press.
                this._generation = null;
                break;
            }
        }
    }

    _resolveTerminal(mode) {
        const lifetime = this._lifetime;
        const generation = this._generation;
        const query = Gio.Subprocess.new([TERMINAL, '--print-path'], Gio.SubprocessFlags.STDOUT_PIPE);
        query.communicate_utf8_async(null, lifetime, (process, result) => {
            if (lifetime.is_cancelled())
                return;
            let path;
            try {
                const [, output] = process.communicate_utf8_finish(result);
                if (process.get_successful() && generation === this._generation)
                    path = output.trimEnd();
            } catch {
                // Fall back to the dispatcher if the chosen path isn't UTF-8.
            }

            const info = Shell.AppSystem.get_default().lookup_app(GHOSTTY + '.desktop')?.get_app_info();
            if (path !== `/usr/share/applications/${GHOSTTY}.desktop` ||
                info?.get_filename() !== path || !info.list_actions().includes('new-window')) {
                if (mode === 'open')
                    Gio.Subprocess.new([TERMINAL], Gio.SubprocessFlags.NONE);
                return;
            }
            if (generation !== null)
                this._ghostty = info;
            if (mode === 'prepare' && !this._running)
                this._prepare(generation, lifetime).catch(error => {
                    if (!lifetime.is_cancelled() && !error.matches?.(Gio.IOErrorEnum, Gio.IOErrorEnum.NOT_FOUND))
                        logError(error, 'Could not prepare Ghostty');
                });
            else if (mode === 'open')
                this._open(info);
        });
    }

    async _prepare(generation, lifetime) {
        if (!await stockProfile(lifetime) || lifetime.is_cancelled() ||
            this._running || this._requested || generation !== this._generation ||
            !this.getSettings().get_strv('a5os-open-terminal').length)
            return;

        // Only this login instance stays ready. Setting the quit policy in
        // the shared profile would keep standalone terminal commands alive.
        const argv = ['/usr/bin/ghostty', '--gtk-single-instance=true',
            '--initial-window=false', '--quit-after-last-window-closed=false'];
        const launcher = new Gio.SubprocessLauncher({flags: Gio.SubprocessFlags.NONE});
        // Let glibc release smaller renderer allocations when a window closes.
        // Only tune the packaged Shell default and restore it for every child.
        const threshold = launcher.getenv('MALLOC_MMAP_THRESHOLD_');
        if (threshold === '131072') {
            launcher.setenv('MALLOC_MMAP_THRESHOLD_', '32768', true);
            argv.push(`--env=MALLOC_MMAP_THRESHOLD_=${threshold}`);
        }
        const service = launcher.spawnv(argv);
        const pid = Number(service.get_identifier());
        // Keep the service windowless. Destroying a temporary surface can race
        // pending GTK Wayland text-input callbacks after its widget is gone.
        GnomeDesktop.start_systemd_scope('/usr/bin/ghostty', pid, null, null, null, () => {});
    }

    _open(info) {
        // A running application only needs its action. Creating a startup
        // notification here can block Shell for a frame on first use.
        if (this._running)
            info.launch_action('new-window', null);
        else
            Gio.Subprocess.new([TERMINAL], Gio.SubprocessFlags.NONE);
        const now = GLib.get_monotonic_time();
        this._pending = this._pending.filter(request => request.deadline > now);
        this._pending.push({owner: this._running, deadline: now + 2 * GLib.USEC_PER_SEC,
            focus: global.display.focus_window?.get_stable_sequence()});
    }

    _track(window) {
        this._window = window;
        window.connectObject('unmanaged', () => {
            window.disconnectObject(this);
            this._window = null;
        }, this);
    }

    _toggle() {
        if (this._starting) {
            // Remember every press while GTK starts, without spawning another shell.
            this._showOnMap = !this._showOnMap;
            return;
        }

        if (!this._window) {
            // Reclaim a surviving window after unlock or extension reload.
            const existing = global.display.get_tab_list(Meta.TabList.NORMAL, null).find(isQuick);
            if (!existing) {
                this._launch();
                return;
            }
            this._track(existing);
        }

        const focus = global.display.focus_window;
        if (focus?.get_transient_for() === this._window)
            return;
        if (focus === this._window && !this._window.minimized) {
            // Mutter restores the most recently focused window on this workspace.
            this._window.minimize();
        } else {
            this._show();
        }
    }

    _launch() {
        // GNOME lacks layer-shell. Use a separate GTK application ID so
        // toggling never minimizes a regular Ghostty project window.
        this._starting = Gio.Subprocess.new(['/usr/bin/ghostty', '--class=' + QUICK,
            '--gtk-single-instance=false', '--window-decoration=none'], Gio.SubprocessFlags.NONE);
        this._showOnMap = true;
        global.window_manager.connectObject('map', (_wm, actor) => {
            const window = actor.meta_window;
            if (window.get_pid() !== Number(this._starting.get_identifier()) || !isQuick(window))
                return;
            this._finishLaunch();
            this._track(window);
            if (this._showOnMap && Main.actionMode === Shell.ActionMode.NORMAL)
                this._show();
            else
                window.minimize();
        }, this);
        this._starting.wait_async(null, (process, result) => {
            process.wait_finish(result);
            if (process === this._starting)
                this._finishLaunch();
        });
    }

    _finishLaunch() {
        global.window_manager.disconnectObject(this);
        this._starting = null;
    }

    _show() {
        const workspace = global.workspace_manager.get_active_workspace();
        const monitor = global.display.get_current_monitor();
        const window = this._window;
        if (!window.located_on_workspace(workspace))
            window.change_workspace(workspace);
        if (monitor !== window.get_monitor())
            window.move_to_monitor(monitor);
        this._fit(monitor);
        if (window.minimized)
            window.unminimize();
        Main.activateWindow(window);
    }

    _fit(monitor) {
        const window = this._window;
        if (monitor < 0 || !Main.layoutManager.monitors[monitor] || window.fullscreen || window.is_maximized())
            return;
        const {x, y, width, height} = Main.layoutManager.getWorkAreaForMonitor(monitor);
        const half = Math.round(height / 2);
        const frame = window.get_frame_rect();
        if (frame.x !== x || frame.y !== y || frame.width !== width || frame.height !== half)
            window.move_resize_frame(false, x, y, width, half);
    }

    disable() {
        this._lifetime.cancel();
        if (this._refresh)
            GLib.Source.remove(this._refresh);
        this._refresh = 0;
        Gio.bus_unwatch_name(this._owner);
        this._running = null;
        this._ghostty = null;
        for (const monitor of this._monitors)
            monitor.cancel();
        this._monitors = [];
        Shell.AppSystem.get_default().disconnectObject(this);
        Main.layoutManager.disconnectObject(this);
        global.window_manager.disconnect(this._map);
        Main.wm.removeKeybinding('a5os-open-terminal');
        Main.wm.removeKeybinding('a5os-quick-terminal');
        global.display.disconnectObject(this);
        this._window?.disconnectObject(this);
        this._window = null;
        this._finishLaunch();
    }
}
