import Atk from 'gi://Atk';
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import Meta from 'gi://Meta';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

function countsForWorkspace(window) {
    return !window.skip_taskbar && !window.is_on_all_workspaces() &&
        !window.get_transient_for() &&
        !['org.a5os.Dock', 'io.github.lumen.Launcher'].includes(window.get_gtk_application_id());
}

function workspaceButton(workspace, preferences) {
    const i = workspace.index();
    const content = new St.Widget({
        layout_manager: new Clutter.BinLayout(),
        x_expand: true, y_expand: true,
    });
    content.add_child(new St.Label({
        text: String(i + 1),
        x_expand: true, y_expand: true,
        x_align: Clutter.ActorAlign.CENTER,
        y_align: Clutter.ActorAlign.CENTER,
    }));
    const dot = new St.Widget({
        style_class: 'a5os-occupied',
        x_expand: true, y_expand: true,
        x_align: Clutter.ActorAlign.CENTER,
        y_align: Clutter.ActorAlign.END,
    });
    content.add_child(dot);
    const button = new St.Button({
        style_class: 'a5os-workspace',
        child: content,
        accessible_role: Atk.Role.RADIO_BUTTON,
        can_focus: true,
    });

    // Mutter can emit window-removed before list_windows() changes. Refresh
    // only the affected buttons once the move is complete, before repaint.
    let occupied;
    const updateName = () => {
        const name = Meta.prefs_get_workspace_name(i);
        button.accessible_name = occupied ? `${name}, occupied` : `${name}, empty`;
    };
    const work = Main.initializeDeferredWork(button, () => {
        const next = workspace.list_windows().some(countsForWorkspace);
        if (occupied === next)
            return;
        occupied = next;
        dot.visible = occupied;
        updateName();
    });
    const sync = () => Main.queueDeferredWork(work);
    workspace.connectObject('window-added', sync, 'window-removed', sync, button);
    preferences.connectObject('changed::workspace-names', updateName, button);
    button.connect('clicked', () => Main.wm.actionMoveWorkspace(workspace));
    return button;
}

export default class Panel extends Extension {
    enable() {
        const {activities, quickSettings} = Main.panel.statusArea;
        Main.panel.add_style_class_name('a5os-panel');
        quickSettings.add_style_class_name('a5os-status');

        // Keep the native overview gesture, keyboard focus and drag target.
        this._dots = activities.get_first_child();
        activities.remove_child(this._dots);
        this._icon = new St.Icon({
            icon_name: 'focus-windows-symbolic',
            style_class: 'a5os-overview',
            y_align: Clutter.ActorAlign.CENTER,
        });
        activities.add_child(this._icon);

        this._strip = new St.Widget({
            layout_manager: new Clutter.BinLayout(),
            style_class: 'a5os-workspaces',
            reactive: true,
        });
        this._strip.connect('scroll-event', (_actor, event) =>
            Main.wm.handleWorkspaceScroll(event));
        this._marker = new St.Bin({
            child: new St.Widget({
                style_class: 'a5os-underline',
                x_expand: true, y_expand: true,
                x_align: Clutter.ActorAlign.CENTER,
                y_align: Clutter.ActorAlign.END,
            }),
            style_class: 'a5os-marker',
            x_align: Clutter.ActorAlign.START,
            x_expand: true,
            y_expand: true,
        });
        this._strip.add_child(this._marker);
        this._buttons = new St.BoxLayout({y_expand: true});
        this._strip.add_child(this._buttons);
        activities.container.get_parent().insert_child_above(this._strip, activities.container);
        this._preferences = new Gio.Settings({schema_id: 'org.gnome.desktop.wm.preferences'});
        // A single window transition often emits several restack, size and
        // monitor signals. Read the final state once before repaint.
        this._backgroundWork = Main.initializeDeferredWork(this._strip, () => this._syncBackground());
        this._rebuild();

        global.workspace_manager.connectObject(
            'workspaces-reordered', () => this._rebuild(),
            'notify::n-workspaces', () => this._rebuild(),
            'active-workspace-changed', () => this._select(true), this);
        const refresh = () => Main.queueDeferredWork(this._backgroundWork);
        global.display.connectObject('restacked', refresh, 'window-entered-monitor', refresh, this);
        global.window_manager.connectObject('size-changed', refresh,
            'minimize', refresh, 'unminimize', refresh, this);
        Main.layoutManager.connectObject('monitors-changed', refresh, this);
        const settings = St.Settings.get();
        const syncTheme = () => {
            this._clearTheme();
            if (!settings.high_contrast)
                Main.uiGroup.add_style_class_name(`a5os-session-${Main.getStyleVariant()}`);
        };
        settings.connectObject('notify::high-contrast', () => {
            refresh();
            syncTheme();
        }, 'notify::color-scheme', syncTheme, 'notify::shell-color-scheme', syncTheme, this);
        syncTheme();
    }

    _clearTheme() {
        Main.uiGroup.remove_style_class_name('a5os-session-dark');
        Main.uiGroup.remove_style_class_name('a5os-session-light');
    }

    _rebuild() {
        this._buttons.destroy_all_children();
        for (let i = 0; i < global.workspace_manager.n_workspaces; i++) {
            const workspace = global.workspace_manager.get_workspace_by_index(i);
            const button = workspaceButton(workspace, this._preferences);
            button.connect('notify::allocation', () => {
                if (button.checked)
                    this._moveMarker(button, false);
            });
            this._buttons.add_child(button);
        }
        this._select(false);
    }

    _select(animate) {
        const active = global.workspace_manager.get_active_workspace_index();
        const buttons = this._buttons.get_children();
        // Keep five targets even with a large workspace count. Follow the
        // selection without letting the strip overlap the centered clock.
        const start = Math.max(0, Math.min(active - 2, buttons.length - 5));
        buttons.forEach((button, i) => {
            button.visible = i >= start && i < start + 5;
            button.checked = i === active;
            if (button.checked)
                this._moveMarker(button, animate);
        });
        Main.queueDeferredWork(this._backgroundWork);
    }

    _moveMarker(button, animate) {
        // Use the allocated positions for RTL and scale changes. Shell's
        // ease() honors the user's reduced-motion preference.
        this._marker.ease({
            translation_x: button.x - this._marker.x,
            duration: animate ? 150 : 0,
            mode: Clutter.AnimationMode.EASE_OUT_CUBIC,
        });
    }

    _syncBackground() {
        const workspace = global.workspace_manager.get_active_workspace();
        // Ubuntu's desktop icons live in a maximized, taskbar-hidden window.
        const solid = St.Settings.get().high_contrast || workspace.list_windows().some(w =>
            w.maximized_vertically && !w.skip_taskbar && w.is_on_primary_monitor() &&
            w.showing_on_its_workspace());
        if (solid === this._solid)
            return;
        this._solid = solid;
        if (solid)
            Main.panel.add_style_class_name('a5os-solid');
        else
            Main.panel.remove_style_class_name('a5os-solid');
    }

    disable() {
        global.workspace_manager.disconnectObject(this);
        global.display.disconnectObject(this);
        global.window_manager.disconnectObject(this);
        Main.layoutManager.disconnectObject(this);
        St.Settings.get().disconnectObject(this);
        this._clearTheme();
        this._strip.destroy();
        this._backgroundWork = this._solid = null;
        this._preferences = null;
        this._strip = this._buttons = this._marker = null;
        this._icon.destroy();
        Main.panel.statusArea.activities.add_child(this._dots);
        this._dots = this._icon = null;
        Main.panel.statusArea.quickSettings.remove_style_class_name('a5os-status');
        Main.panel.remove_style_class_name('a5os-solid');
        Main.panel.remove_style_class_name('a5os-panel');
    }
}
