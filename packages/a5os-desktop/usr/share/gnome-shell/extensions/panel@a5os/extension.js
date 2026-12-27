import Clutter from 'gi://Clutter';
import Meta from 'gi://Meta';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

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
        this._marker = new St.Widget({
            style_class: 'a5os-marker',
            x_align: Clutter.ActorAlign.START,
            x_expand: true,
            y_align: Clutter.ActorAlign.CENTER,
        });
        this._strip.add_child(this._marker);
        this._buttons = new St.BoxLayout();
        this._strip.add_child(this._buttons);
        activities.container.get_parent().insert_child_above(this._strip, activities.container);
        this._rebuild();

        global.workspace_manager.connectObject(
            'notify::n-workspaces', () => this._rebuild(),
            'active-workspace-changed', () => this._select(true), this);
        const refresh = () => this._syncBackground();
        global.display.connectObject('restacked', refresh, 'window-entered-monitor', refresh, this);
        global.window_manager.connectObject('size-changed', refresh,
            'minimize', refresh, 'unminimize', refresh, this);
        Main.layoutManager.connectObject('monitors-changed', refresh, this);
        St.Settings.get().connectObject('notify::high-contrast', refresh, this);
    }

    _rebuild() {
        this._buttons.destroy_all_children();
        for (let i = 0; i < global.workspace_manager.n_workspaces; i++) {
            const button = new St.Button({
                style_class: 'a5os-workspace',
                label: String(i + 1),
                accessible_name: Meta.prefs_get_workspace_name(i),
                can_focus: true,
            });
            button.connect('clicked', () =>
                Main.wm.actionMoveWorkspace(global.workspace_manager.get_workspace_by_index(i)));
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
        this._syncBackground();
    }

    _moveMarker(button, animate) {
        // Use the allocated positions for RTL and scale changes. Shell's
        // ease() honors the user's reduced-motion preference.
        this._marker.ease({
            translation_x: button.x - this._marker.x,
            duration: animate ? 200 : 0,
            mode: Clutter.AnimationMode.EASE_OUT_CUBIC,
        });
    }

    _syncBackground() {
        const workspace = global.workspace_manager.get_active_workspace();
        const solid = St.Settings.get().high_contrast || workspace.list_windows().some(w =>
            w.is_on_primary_monitor() && w.showing_on_its_workspace() && w.maximized_vertically);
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
        this._strip.destroy();
        this._strip = this._buttons = this._marker = null;
        this._icon.destroy();
        Main.panel.statusArea.activities.add_child(this._dots);
        this._dots = this._icon = null;
        Main.panel.statusArea.quickSettings.remove_style_class_name('a5os-status');
        Main.panel.remove_style_class_name('a5os-solid');
        Main.panel.remove_style_class_name('a5os-panel');
    }
}
