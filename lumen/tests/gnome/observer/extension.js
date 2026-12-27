import GLib from 'gi://GLib';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

function mark(event) {
    print(`LUMEN-PROBE ${GLib.get_monotonic_time()} ${event}`);
}

export default class TestObserver extends Extension {
    enable() {
        this._switched = global.workspace_manager.connect('active-workspace-changed', manager =>
            mark(`workspace ${manager.get_active_workspace_index() + 1}`));
        this._showing = Main.overview.connect('showing', () => {
            this._firstFrame = true;
            this._firstResult = true;
            mark('showing');
        });
        this._shown = Main.overview.connect('shown', () => mark('shown'));
        this._hidden = Main.overview.connect('hidden', () => mark('hidden'));
        this._paint = global.stage.connect('after-paint', () => {
            const focus = global.display.focus_window;
            const active = focus?.get_gtk_application_id() === 'io.github.lumen.Launcher';
            if (active && !this._lumen) {
                this._lumen = true;
                mark('lumen');
            } else if (!active && this._lumen) {
                this._lumen = false;
                mark('unfocused');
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

    disable() {
        global.workspace_manager.disconnect(this._switched);
        Main.overview.disconnect(this._showing);
        Main.overview.disconnect(this._shown);
        Main.overview.disconnect(this._hidden);
        global.stage.disconnect(this._paint);
    }
}
