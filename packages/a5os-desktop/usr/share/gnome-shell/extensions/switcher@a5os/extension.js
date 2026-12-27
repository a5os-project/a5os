import Atk from 'gi://Atk';
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GObject from 'gi://GObject';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {SwitcherList, SwitcherPopup} from 'resource:///org/gnome/shell/ui/switcherPopup.js';

const BINDINGS = ['switch-windows', 'switch-windows-backward'];
const EXCLUDED = new Set(['org.a5os.Dock', 'io.github.lumen.Launcher', 'org.gnome.Shell']);

function parentWindow(window) {
    return window?.is_attached_dialog() ? window.get_transient_for() : window;
}

function windowsOn(workspace) {
    // Keep an attached dialog's place in Mutter's MRU order.
    const windows = new Set();
    for (const candidate of global.display.get_tab_list(Meta.TabList.NORMAL_ALL, workspace)) {
        const window = parentWindow(candidate);
        if (window && !window.skip_taskbar && window.located_on_workspace(workspace) &&
            !EXCLUDED.has(window.get_gtk_application_id()) && window.get_compositor_private())
            windows.add(window);
    }
    // Moving a window here can put it ahead of the actual focus in Mutter's list.
    const focused = parentWindow(global.display.focus_window);
    if (windows.delete(focused))
        return [focused, ...windows];
    return [...windows];
}

function appIcon(app, size) {
    const info = app?.get_app_info();
    const icon = info?.get_icon();
    const id = info?.get_id();
    if (id && icon instanceof Gio.FileIcon && icon.get_file().get_path()?.startsWith('/snap/')) {
        return new St.Icon({
            icon_name: id.replace(/\.desktop$/, ''),
            fallback_gicon: icon,
            icon_size: size,
        });
    }
    return app?.create_icon_texture(size);
}

function cardFor(window, width, height) {
    const app = Shell.WindowTracker.get_default().get_window_app(window);
    const card = new St.BoxLayout({
        orientation: Clutter.Orientation.VERTICAL,
        style_class: 'horizon-card',
        width,
    });
    const preview = new St.Bin({width, height});
    const source = window.get_compositor_private();
    const [w, h] = source.get_size();
    if (w && h) {
        const ratio = Math.min(width / w, height / h, 1);
        preview.child = new Clutter.Clone({
            source,
            width: Math.round(w * ratio),
            height: Math.round(h * ratio),
            x_align: Clutter.ActorAlign.CENTER,
            y_align: Clutter.ActorAlign.CENTER,
        });
    } else {
        preview.child = appIcon(app, 64) ?? null;
    }
    card.add_child(preview);

    const caption = new St.BoxLayout({style_class: 'horizon-caption'});
    caption.add_child(appIcon(app, 24) ??
        new St.Icon({icon_name: 'application-x-executable', icon_size: 24}));
    const title = new St.Label({y_align: Clutter.ActorAlign.CENTER});
    const update = () => {
        const name = window.get_title() || app?.get_name() || window.get_wm_class() || '';
        title.set_text(name.replace(/[\r\n]+/g, ' '));
    };
    update();
    window.connectObject('notify::title', update, card);
    caption.add_child(title);
    card.add_child(caption);
    return [card, title];
}

const HorizonPopup = GObject.registerClass(
class HorizonPopup extends SwitcherPopup {
    _init(windows, monitor) {
        super._init(windows);
        this.add_style_class_name('horizon-popup');
        this._monitor = monitor;
        const scale = St.ThemeContext.get_for_stage(global.stage).scale_factor;
        // Fit three cards on compact displays, then let Shell scroll longer lists.
        const width = Math.min(256 * scale, Math.floor(monitor.width * 0.25));
        const height = Math.min(Math.round(width * 0.64), Math.floor(monitor.height * 0.4));
        this._switcherList = new SwitcherList(false);
        this._switcherList.add_style_class_name('horizon-switcher');
        this._switcherList.accessible_role = Atk.Role.LIST;
        for (const window of windows) {
            const [card, title] = cardFor(window, width, height);
            const button = this._switcherList.addItem(card, title);
            button.accessible_role = Atk.Role.LIST_ITEM;
            title.bind_property('text', button, 'accessible-name', GObject.BindingFlags.SYNC_CREATE);
            button.add_accessible_state(Atk.StateType.SELECTABLE);
            window.connectObject(
                'unmanaged', () => this._remove(window),
                'workspace-changed', () => {
                    if (!window.located_on_workspace(global.workspace_manager.get_active_workspace()))
                        this._remove(window);
                }, card);
        }

        Main.layoutManager.connectObject('monitors-changed', () => this.destroy(), this);
        global.workspace_manager.connectObject('active-workspace-changed', () => this.destroy(), this);
    }

    // Shell's default popup always centers on the primary display.
    vfunc_allocate(box) {
        this.set_allocation(box);
        const monitor = this._monitor;
        const list = this._switcherList;
        const [, height] = list.get_preferred_height(monitor.width);
        const [, naturalWidth] = list.get_preferred_width(height);
        const width = Math.min(naturalWidth, Math.floor(monitor.width * 0.94));
        const x = monitor.x + Math.floor((monitor.width - width) / 2);
        const y = monitor.y + Math.floor((monitor.height - height) / 2);
        list.allocate(new Clutter.ActorBox({x1: x, y1: y, x2: x + width, y2: y + height}));
    }

    _remove(window) {
        const index = this._items.indexOf(window);
        if (index >= 0) {
            if (index === this._selectedIndex)
                this._selectedButton = null;
            this._items.splice(index, 1);
            this._switcherList.removeItem(index);
        }
    }

    _select(index) {
        this._selectedButton?.remove_accessible_state(Atk.StateType.SELECTED);
        super._select(index);
        this._selectedButton = this._switcherList._items[index];
        this._selectedButton.add_accessible_state(Atk.StateType.SELECTED);
    }

    _keyPressHandler(keysym, action) {
        const rtl = Clutter.get_default_text_direction() === Clutter.TextDirection.RTL;
        if (action === Meta.KeyBindingAction.SWITCH_WINDOWS)
            this._select(this._next());
        else if (action === Meta.KeyBindingAction.SWITCH_WINDOWS_BACKWARD)
            this._select(this._previous());
        else if (keysym === Clutter.KEY_Left)
            this._select(rtl ? this._next() : this._previous());
        else if (keysym === Clutter.KEY_Right)
            this._select(rtl ? this._previous() : this._next());
        else
            return Clutter.EVENT_PROPAGATE;
        return Clutter.EVENT_STOP;
    }

    _finish(timestamp) {
        const window = this._items[this._selectedIndex];
        if (window?.get_compositor_private() &&
            window.located_on_workspace(global.workspace_manager.get_active_workspace()))
            Main.activateWindow(window, timestamp);
        super._finish(timestamp);
    }
});

export default class WindowSwitcher extends Extension {
    enable() {
        for (const name of BINDINGS)
            Main.wm.setCustomKeybindingHandler(name, Shell.ActionMode.NORMAL, this._start.bind(this));
    }

    _start(display, _window, _event, binding) {
        const windows = windowsOn(global.workspace_manager.get_active_workspace());
        if (!windows.length)
            return;

        Main.wm._workspaceSwitcherPopup?.destroy();
        this._popup?.destroy();
        // An already released chord needs no actors, icons or modal grab.
        const mask = binding.get_mask();
        if (mask && !(mask & global.get_pointer()[2])) {
            const target = binding.is_reversed() ? windows.at(-1) : windows[1] ?? windows[0];
            Main.activateWindow(target);
            return;
        }

        const index = display.focus_window?.get_monitor() ?? display.get_current_monitor();
        const monitor = Main.layoutManager.monitors[index] ?? Main.layoutManager.primaryMonitor;
        this._popup = new HorizonPopup(windows, monitor);
        this._popup.connect('destroy', () => {
            this._popup = null;
        });
        if (!this._popup.show(binding.is_reversed(), binding.get_name(), mask))
            this._popup.destroy();
    }

    disable() {
        this._popup?.destroy();
        for (const name of BINDINGS)
            Main.wm.setCustomKeybindingHandler(name, Shell.ActionMode.NORMAL, Main.wm._startSwitcher.bind(Main.wm));
    }
}
