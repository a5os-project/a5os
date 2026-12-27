import Gio from 'gi://Gio';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import GLib from 'gi://GLib';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

function mark(event) {
    print(`LUMEN-PROBE ${GLib.get_monotonic_time()} ${event}`);
}

export default class TestObserver extends Extension {
    enable() {
        // This observer is staged only in the isolated Wayland test session.
        if (GLib.getenv('A5OS_DOCK_TEST') === '1') {
            this._probe = Gio.DBusExportedObject.wrapJSObject(`
                <node><interface name="org.a5os.DockTest">
                    <method name="Geometry"><arg type="s" direction="out"/></method>
                    <method name="Capture"><arg type="s" direction="in"/></method>
                </interface></node>`, this);
            this._probe.export(Gio.DBus.session, '/org/a5os/DockTest');
        }
        this._switched = global.workspace_manager.connect('active-workspace-changed', manager =>
            mark(`workspace ${manager.get_active_workspace_index() + 1}`));
        this._showing = Main.overview.connect('showing', () => {
            this._firstFrame = true;
            this._firstResult = true;
            mark('showing');
        });
        this._shown = Main.overview.connect('shown', () => {
            mark('shown');
            const upper = Main.overview._overview.controls._stateAdjustment.upper;
            mark(`overview ${upper} ${Main.overview.dash.visible && Main.overview.dash._showAppsIcon.visible}`);
        });
        this._hidden = Main.overview.connect('hidden', () => {
            this._firstResult = false;
            mark('hidden');
        });
        this._paint = global.stage.connect('after-paint', () => {
            const focus = global.display.focus_window;
            if (focus !== this._previousFocus) {
                this._previousFocus = focus;
                if (focus?.get_wm_class() === 'org.a5os.QuickTerminal')
                    mark(`quick-terminal ${focus.get_stable_sequence()}`);
                else if (focus?.get_wm_class() === 'com.mitchellh.ghostty')
                    mark('ghostty');
            }
            const active = focus?.get_gtk_application_id() === 'io.github.lumen.Launcher';
            if (active && !this._lumen) {
                this._lumen = true;
                mark('lumen');
            } else if (!active && this._lumen) {
                this._lumen = false;
                this._height = 0;
                mark('unfocused');
            }
            if (active) {
                const {x, y, width, height} = focus.get_frame_rect();
                if (height !== this._height) {
                    this._height = height;
                    mark(`panel ${x} ${y} ${width} ${height}`);
                }
            }
            if (this._firstFrame) {
                this._firstFrame = false;
                mark('frame');
            }
            if (this._firstResult) {
                const search = Main.overview.searchController._searchResults;
                const item = search._defaultResult;
                const id = item?.app?.get_id();
                // While a new search is queued the previous selection can still be mapped.
                if (!search._searchTimeoutId && item?.mapped && id &&
                    search._results.applications?.includes(id)) {
                    this._firstResult = false;
                    mark(`result ${id}`);
                }
            }
        });
        mark('ready');
    }

    Geometry() {
        const docks = global.get_window_actors().filter(a =>
            a.meta_window.get_gtk_application_id() === 'org.a5os.Dock');
        return JSON.stringify(docks.map(a => {
            const w = a.meta_window;
            const {x, y, width, height} = w.get_frame_rect();
            return {x, y, width, height, visible: a.visible && a.opacity > 0,
                dock: w.get_window_type() === Meta.WindowType.DOCK,
                sticky: w.is_on_all_workspaces(), skip: w.skip_taskbar,
                focused: w === global.display.focus_window};
        }));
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
            invocation.return_dbus_error('org.a5os.DockTest.Failed', String(e));
        }
    }

    disable() {
        this._probe?.unexport();
        global.workspace_manager.disconnect(this._switched);
        Main.overview.disconnect(this._showing);
        Main.overview.disconnect(this._shown);
        Main.overview.disconnect(this._hidden);
        global.stage.disconnect(this._paint);
    }
}
