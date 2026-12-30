// Window, Settings and launch access for the action broker, and nobody else.
//
// `focus` is true only for a step in a plan that the person approved in Start.
// For an agent it is false, and then the keyboard stays where it is. A window
// that takes it, even in a pause, could catch the password someone is typing.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import {InjectionManager} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const BROKER = 'org.a5os.Actions';
const SETTINGS = '/usr/bin/a5os-settings';
const SETTINGS_APP = 'org.a5os.Settings.desktop';
const INTERFACE = `
<node>
  <interface name="org.a5os.Agents.Desktop">
    <method name="Ready"><arg name="ready" type="b" direction="out"/></method>
    <method name="ListWindows"><arg name="windows" type="a(ssssubb)" direction="out"/></method>
    <method name="ActivateWindow">
      <arg name="id" type="s" direction="in"/><arg name="activated" type="b" direction="out"/>
    </method>
    <method name="MarkWindow">
      <arg name="id" type="s" direction="in"/><arg name="marked" type="b" direction="out"/>
    </method>
    <method name="OpenSettings">
      <arg name="panel" type="s" direction="in"/><arg name="focus" type="b" direction="in"/>
      <arg name="opened" type="b" direction="out"/>
    </method>
    <method name="LaunchApp">
      <arg name="app" type="s" direction="in"/><arg name="focus" type="b" direction="in"/>
      <arg name="launched" type="b" direction="out"/>
    </method>
    <method name="OpenFile">
      <arg name="uri" type="s" direction="in"/><arg name="type" type="s" direction="in"/>
      <arg name="focus" type="b" direction="in"/><arg name="opened" type="b" direction="out"/>
    </method>
    <method name="RevealFile">
      <arg name="uri" type="s" direction="in"/><arg name="focus" type="b" direction="in"/>
      <arg name="revealed" type="b" direction="out"/>
    </method>
  </interface>
</node>`;
// The broker returns 64 and uses one more to tell that some are missing.
const MAX_WINDOWS = 65;
// How long the windows of an app stay behind after an agent used it, in case it
// starts slowly, and those of all others, in case its window does not name it.
const APP_MS = 120000;
const OTHERS_MS = 30000;
const LAUNCHER = 'io.github.lumen.Launcher';
// Window numbers start again at each login. The token makes an old ID fail.
const TOKEN = GLib.uuid_string_random().slice(0, 8);

// The same windows that Lumen offers, most recently used first.
function windows() {
    return global.display.get_tab_list(Meta.TabList.NORMAL, null).filter(window =>
        !window.skip_taskbar && window.get_workspace() &&
        ![LAUNCHER, 'org.gnome.Shell', 'org.a5os.Dock']
            .includes(window.get_gtk_application_id()));
}

function find(number) {
    return windows().find(window => String(window.get_stable_sequence()) === number);
}

function appId(window) {
    return Shell.WindowTracker.get_default().get_window_app(window)?.get_id();
}

function row(window) {
    const app = Shell.WindowTracker.get_default().get_window_app(window);
    return [
        `${TOKEN}-${window.get_stable_sequence()}`,
        app?.get_app_info()?.get_id() ?? '',
        app?.get_name() ?? window.get_wm_class() ?? '',
        window.get_title() ?? '',
        window.is_on_all_workspaces() ? 0 : window.get_workspace().index() + 1,
        window.has_focus(),
        window.minimized,
    ];
}

// An app started from D-Bus has no recent input to justify taking focus. For an
// agent, the time lies before the last input, so Mutter marks the app's window
// instead of raising it. It also lies before the last change of focus, or else
// Shell takes the focus away from every window until the app appears. Mutter's
// times are 32 bits of milliseconds, and it compares across half of that range.
function launchTime(focus) {
    return focus ? global.display.get_current_time_roundtrip()
        : Math.max(1, global.display.get_last_user_time() - 2 ** 30);
}

function launchContext(focus) {
    return global.create_app_launch_context(launchTime(focus), -1);
}

// GNOME's own way to ask for someone. It shows a notification, and the dock
// marks the app. A window in full view needs neither.
function mark(window) {
    if (!window.has_focus())
        window.set_demands_attention();
}

// Keeps the keyboard where it is while an app opens something for an agent.
//
// Mutter gives the focus to every new window that says nothing about its
// launch, and most say nothing. It also lets some apps raise a window
// themselves: every X11 app, and the app that has the focus already.
class Quiet {
    constructor() {
        this._apps = new Map();     // Until when each may still open something
        this._waiting = new Set();
        this._behind = new WeakSet();
        this._timer = 0;
    }

    // Call this before the app hears about the request.
    begin(app) {
        const now = GLib.get_monotonic_time();
        this._apps.set(app, now + APP_MS * 1000);
        this._others = now + OTHERS_MS * 1000;
        this._leaving = false;
        // An app that is running is easy to recognize. One that is not may show
        // a window that does not name it.
        this._shown = Boolean(Shell.AppSystem.get_default().lookup_app(app ?? '')?.get_windows().length);
        if (this._timer) {
            GLib.Source.remove(this._timer);
        } else {
            this._protect(global.display.focus_window);
            this._followShell();
            global.display.connectObject(
                'window-created', (_display, window) => this._watch(window),
                'window-demands-attention', (_display, window) => {
                    this._shown ||= this._isAgents(window);
                },
                'notify::focus-window', () => this._moved(), this);
            Main.overview.connectObject('showing', () => { this._leaving = true; }, this);
        }
        this._timer = GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, APP_MS, () => {
            this._timer = 0;
            this._stop();
        });
    }

    // The person opens this themselves.
    expect(app) {
        this._apps.delete(app);
        this._leaving = true;
    }

    destroy() {
        if (this._timer)
            GLib.Source.remove(this._timer);
        this._timer = 0;
        this._stop();
    }

    _stop() {
        global.display.disconnectObject(this);
        Main.overview.disconnectObject(this);
        for (const window of this._waiting)
            window.disconnectObject(this);
        this._waiting.clear();
        this._apps.clear();
        this._choice = null;
        this._protect(null);
        this._injections?.clear();
        this._injections = null;
    }

    _protect(window) {
        this._focus?.disconnectObject(this);
        this._focus = window;
        // When it closes, the focus has to go somewhere.
        window?.connectObject('unmanaging', () => this._protect(null), this);
    }

    // Shell raises a window only because someone chose it, for example in the
    // dock or in Start. An app that raises itself does not come through here.
    _followShell() {
        const own = this;
        this._injections = new InjectionManager();
        const follow = original => function (...args) {
            own._chosen = true;
            // Shell reports a change of focus only after the call has returned, if
            // this runs while it reports another one.
            if (this instanceof Meta.Window)
                own._choice = this;
            try {
                return original.apply(this, args);
            } finally {
                own._chosen = false;
            }
        };
        this._injections.overrideMethod(Meta.Window.prototype, 'activate', follow);
        this._injections.overrideMethod(Meta.Window.prototype, 'focus', follow);
        this._injections.overrideMethod(Meta.Workspace.prototype, 'activate_with_focus', follow);
    }

    _watch(window) {
        this._waiting.add(window);
        const done = () => {
            window.disconnectObject(this);
            this._waiting.delete(window);
        };
        window.connectObject('unmanaged', done, 'notify::mapped', () => {
            done();
            if (!this._mayTakeFocus(window))
                this._showBehind(window);
        }, this);
    }

    _isAgents(window) {
        return this._apps.get(appId(window)) > GLib.get_monotonic_time();
    }

    // Whether the person is behind this new window. In doubt, no: a window that
    // waits behind the current one is a smaller mistake than a lost password.
    _mayTakeFocus(window) {
        if (this._isAgents(window)) {
            this._shown = true;
            return false;
        }
        // The same process proves nothing. A terminal shows all its windows from one.
        return this._shown || this._leaving || GLib.get_monotonic_time() > this._others ||
            Boolean(global.display.focus_window?.is_ancestor_of_transient(window));
    }

    // Mutter decides about the focus right after it calls a window mapped, and
    // leaves out utility windows. It then puts this one below the current window
    // and marks it. The type is back before anything is drawn.
    _showBehind(window) {
        const type = window.window_type;
        if (![Meta.WindowType.NORMAL, Meta.WindowType.DIALOG, Meta.WindowType.MODAL_DIALOG].includes(type))
            return;
        this._behind.add(window);
        window.set_type(Meta.WindowType.UTILITY);
        this._soon(window, () => {
            window.set_type(type);
            // Shell shows no notification for a utility window, so ask again.
            window.unset_demands_attention();
            mark(window);
        });
    }

    _soon(window, action) {
        global.compositor.get_laters().add(Meta.LaterType.BEFORE_REDRAW, () => {
            if (window.get_compositor_private())
                action();
            return GLib.SOURCE_REMOVE;
        });
    }

    _moved() {
        const window = global.display.focus_window;
        const previous = this._focus;
        if (window === previous)
            return;
        if (window && previous && this._raisedItself(window)) {
            // No key can arrive before this handler returns.
            previous.activate(global.display.get_current_time_roundtrip());
            this._soon(window, () => mark(window));
            return;
        }
        this._choice = null;
        this._protect(window);
        // Start closes when the person opens something with it.
        this._leaving ||= previous?.get_gtk_application_id() === LAUNCHER;
        // The person went to the window, so its app is theirs again.
        if (window) {
            this._apps.delete(appId(window));
            this._behind.delete(window);
        }
    }

    // Everything the person does comes with an input event or through Shell.
    _raisedItself(window) {
        return (this._behind.has(window) || this._isAgents(window)) &&
            !this._chosen && this._choice !== window && !Clutter.get_current_event();
    }
}

// Shell turns this extension off while the screen is locked. An app that an agent
// opened just before could then take the focus, and have it after unlocking. So
// this stays until its own time is over, two minutes at most.
const quiet = new Quiet();

export class Desktop {
    constructor() {
        this._object = Gio.DBusExportedObject.wrapJSObject(INTERFACE, this);
        this._object.export(Gio.DBus.session, '/org/a5os/Agents/Desktop');
    }

    destroy() {
        this._object.unexport();
        this._object = null;
        if (!Main.sessionMode.isLocked)
            quiet.destroy();
    }

    // Ask the bus for each call. A cached owner could be out of date when a
    // broker calls right after it starts.
    async _answer(invocation, type, action) {
        try {
            const reply = await Gio.DBus.session.call(
                'org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus',
                'GetNameOwner', new GLib.Variant('(s)', [BROKER]), null,
                Gio.DBusCallFlags.NONE, 2000, null);
            if (reply.deepUnpack()[0] !== invocation.get_sender())
                throw new Error('Another program owns the name');
        } catch {
            invocation.return_dbus_error('org.freedesktop.DBus.Error.AccessDenied',
                `Only ${BROKER} may call this.`);
            return;
        }
        try {
            // The screen may have locked in the meantime.
            const value = this._usable() ? await action() : null;
            if (value === null)
                throw new Error('The desktop is not available');
            invocation.return_value(new GLib.Variant(`(${type})`, [value]));
        } catch (error) {
            invocation.return_dbus_error('org.freedesktop.DBus.Error.Failed', error.message);
        }
    }

    _usable() {
        return Boolean(this._object) && !Main.sessionMode.isLocked && !Main.sessionMode.isGreeter;
    }

    ReadyAsync(_args, invocation) {
        this._answer(invocation, 'b', () => true);
    }

    ListWindowsAsync(_args, invocation) {
        this._answer(invocation, 'a(ssssubb)', () => windows().slice(0, MAX_WINDOWS).map(row));
    }

    // Only for a plan from Start. It has the bare number from its own list, which
    // it received moments ago. The broker accepts no plan with anything else.
    ActivateWindowAsync([number], invocation) {
        this._answer(invocation, 'b', () => {
            const target = find(number);
            if (!target)
                return false;
            if (target.minimized)
                target.unminimize();
            Main.activateWindow(target);
            return true;
        });
    }

    MarkWindowAsync([id], invocation) {
        this._answer(invocation, 'b', () => {
            const target = id.startsWith(`${TOKEN}-`) && find(id.slice(TOKEN.length + 1));
            if (!target)
                return false;
            mark(target);
            return true;
        });
    }

    OpenSettingsAsync([panel, focus], invocation) {
        this._answer(invocation, 'b', () => {
            if (!Main.sessionMode.allowSettings)
                return false;
            this._prepare(SETTINGS_APP, focus);
            const launcher = new Gio.SubprocessLauncher({flags: Gio.SubprocessFlags.NONE});
            // Without a token, Mutter keeps a running Settings window behind.
            const token = launchContext(focus).get_startup_notify_id(null, []);
            if (token)
                launcher.setenv('XDG_ACTIVATION_TOKEN', token, true);
            launcher.spawnv([SETTINGS, panel]);
            return true;
        });
    }

    LaunchAppAsync([id, focus], invocation) {
        this._answer(invocation, 'b', () => {
            const app = Shell.AppSystem.get_default().lookup_app(id);
            if (!app?.get_app_info()?.should_show())
                return false;
            const [open] = app.get_windows();
            if (open && !focus) {
                // The app has nothing to do, so it does not hear of this.
                mark(open);
                return true;
            }
            this._prepare(id, focus);
            // Like a click in the dock, which switches to an app that is running.
            app.activate_full(-1, launchTime(focus));
            return true;
        });
    }

    OpenFileAsync([uri, type, focus], invocation) {
        this._answer(invocation, 'b', () => {
            // The broker checked this type. Looking it up again here could pick
            // a different app if the file changed since.
            const app = Gio.AppInfo.get_default_for_type(type, false);
            if (!app)
                return false;
            this._prepare(app.get_id(), focus);
            return new Promise((resolve, reject) => {
                app.launch_uris_async([uri], launchContext(focus), null, (_app, result) => {
                    try {
                        resolve(app.launch_uris_finish(result));
                    } catch (error) {
                        reject(error);
                    }
                });
            });
        });
    }

    RevealFileAsync([uri, focus], invocation) {
        this._answer(invocation, 'b', async () => {
            const files = Gio.AppInfo.get_default_for_type('inode/directory', false);
            this._prepare(files?.get_id(), focus);
            try {
                await Gio.DBus.session.call('org.freedesktop.FileManager1', '/org/freedesktop/FileManager1',
                    'org.freedesktop.FileManager1', 'ShowItems', new GLib.Variant('(ass)', [[uri], '']),
                    null, Gio.DBusCallFlags.NONE, -1, null);
                return true;
            } catch {
                return false;
            }
        });
    }

    _prepare(app, focus) {
        if (focus) {
            quiet.expect(app);
            Main.overview.hide();
        } else {
            quiet.begin(app);
        }
    }
}
