import GLib from 'gi://GLib';
import Meta from 'gi://Meta';

const CRASH = 'org.a5os.CrashReport';

// Mutter focuses every new window that says nothing about how it was opened.
// The crash window appears on its own, possibly while someone is typing, so
// return the focus if it arrives as the window first appears, before the next
// key. The window stays in front and takes the focus as soon as it is chosen.
export class Crash {
    enable() {
        this._opening = new Set();
        this._previous = global.display.focus_window;
        global.display.connectObject(
            'window-created', (_display, window) => this._watch(window),
            'notify::focus-window', () => this._sync(), this);
    }

    // Mutter decides about the focus right after it calls a window mapped. A
    // change after the next frame is someone's choice.
    _watch(window) {
        const done = () => {
            window.disconnectObject(this);
            this._opening.delete(window);
        };
        this._opening.add(window);
        window.connectObject('unmanaged', done, 'notify::mapped', () => {
            global.compositor.get_laters().add(Meta.LaterType.BEFORE_REDRAW, () => {
                done();
                return GLib.SOURCE_REMOVE;
            });
        }, this);
    }

    _sync() {
        const window = global.display.focus_window;
        if (!window)
            return;
        const previous = this._previous;
        if (window.get_wm_class() !== CRASH || !this._opening.delete(window)) {
            this._previous = window;
            return;
        }
        // The previous window can be gone, minimized or on another workspace.
        if (previous?.get_compositor_private() && previous.showing_on_its_workspace() &&
            previous.located_on_workspace(global.workspace_manager.get_active_workspace()))
            previous.focus(global.display.get_current_time_roundtrip());
        else
            this._previous = window;
    }

    disable() {
        global.display.disconnectObject(this);
        this._opening.forEach(window => window.disconnectObject(this));
        this._opening.clear();
        this._previous = null;
    }
}
