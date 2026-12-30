import Clutter from 'gi://Clutter';
import Shell from 'gi://Shell';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';

export function applicationMenu(activities, strip) {
    const tracker = Shell.WindowTracker.get_default();
    const button = new PanelMenu.Button(.5, 'Application');
    button.add_style_class_name('a5os-app-button');
    const label = new St.Label({
        style_class: 'a5os-app-name', y_align: Clutter.ActorAlign.CENTER,
    });
    button.add_child(label);
    Main.panel._leftBox.insert_child_below(button.container, strip);
    Main.panel.menuManager.addMenu(button.menu);

    let app, window;
    const windows = () => app.get_windows().filter(w => !w.skip_taskbar && w.can_minimize() &&
        w.located_on_workspace(global.workspace_manager.get_active_workspace()));
    const create = button.menu.addAction('New Window', () => app.open_new_window(-1));
    const minimize = button.menu.addAction('Minimize', () => window.minimize());
    const hide = button.menu.addAction('Hide', () => {
        for (const w of windows())
            w.minimize();
    });
    button.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
    const quit = button.menu.addAction('Quit', () => app.request_quit());

    const sync = () => {
        const focused = global.display.focus_window;
        const current = tracker.focus_app;
        if (app !== current || window !== focused)
            button.menu.close({animate: false});
        if (window !== focused) {
            window?.disconnectObject(button);
            focused?.connectObject('notify::skip-taskbar', sync, button);
            window = focused;
        }
        app = current;
        // Never put document or conversation titles on the bar.
        const name = window && !window.skip_taskbar && app &&
            !['org.a5os.Dock', 'io.github.lumen.Launcher'].includes(window.get_gtk_application_id())
            ? app.get_app_info()?.get_display_name() || window.get_wm_class() : '';
        label.text = name || '';
        button.accessible_name = name || 'Application';
        button.visible = !!name && !Main.overview.visible &&
            Main.panel.width / 2 > activities.container.width + strip.width +
                button.get_preferred_width(-1)[1];
        button.container.visible = button.visible;
        if (!button.visible) {
            if (button.menu.isOpen)
                button.menu.close({animate: false});
            return;
        }
        create.visible = app.can_open_new_window();
        minimize.visible = window.can_minimize();
        hide.visible = windows().length > 0;
        quit.visible = app.get_windows().some(w => w.can_close());
        button.setSensitive(create.visible || minimize.visible || hide.visible || quit.visible);
    };
    tracker.connectObject('notify::focus-app', sync, button);
    global.display.connectObject('notify::focus-window', sync, button);
    Main.overview.connectObject('showing', sync, 'hidden', sync, button);
    for (const actor of [Main.panel, strip, activities.container])
        actor.connectObject('notify::width', sync, button);
    sync();
    return button;
}
