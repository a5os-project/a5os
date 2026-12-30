import Atk from 'gi://Atk';
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Meta from 'gi://Meta';
import Pango from 'gi://Pango';
import Shell from 'gi://Shell';
import St from 'gi://St';
import Switcher from 'gi://A5Switcher?version=1.0';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {SwitcherPopup} from 'resource:///org/gnome/shell/ui/switcherPopup.js';

const BINDINGS = ['switch-windows', 'switch-windows-backward'];
const EXCLUDED = new Set(['org.a5os.Dock', 'io.github.lumen.Launcher', 'org.gnome.Shell']);

function parentWindow(window) {
    while (window?.is_attached_dialog())
        window = window.get_transient_for();
    return window;
}

function windowsOn(workspace, backward) {
    const candidates = [];
    for (const candidate of global.display.get_tab_list(Meta.TabList.NORMAL_ALL, workspace)) {
        const window = parentWindow(candidate);
        if (window && !window.skip_taskbar && window.located_on_workspace(workspace) &&
            !EXCLUDED.has(window.get_gtk_application_id()) && window.get_compositor_private())
            candidates.push(window);
    }
    const focus = parentWindow(global.display.focus_window);
    const [order, initial] = Switcher.order(candidates.map(w => w.get_stable_sequence()),
        focus?.get_stable_sequence() ?? -1, backward);
    return {windows: order?.map(i => candidates[i]) ?? [], initial};
}

function previewFor(window, app, width, height) {
    const source = window.get_compositor_private();
    if (!source?.width || !source.height)
        return appIcon(app, 64) ?? null;

    const clone = new Clutter.Clone({
        source,
        x_align: Clutter.ActorAlign.CENTER,
        y_align: Clutter.ActorAlign.CENTER,
    });
    const fit = () => {
        const [w, h] = source.get_size();
        if (!w || !h)
            return;
        clone.set_size(...Switcher.preview(w, h, width, height));
    };
    source.connectObject('notify::size', fit, clone);
    fit();
    return clone;
}

function appIcon(app, size) {
    const info = app?.get_app_info();
    const icon = info?.get_icon();
    const id = info?.get_id();
    if (id && icon instanceof Gio.FileIcon) {
        return new St.Icon({
            icon_name: id.replace(/\.desktop$/, ''),
            fallback_gicon: icon,
            icon_size: size,
        });
    }
    return app?.create_icon_texture(size);
}

function layoutFor(monitor, count, counterHeight) {
    const scale = St.ThemeContext.get_for_stage(global.stage).scale_factor;
    const [columns, rows, width, height, compact] =
        Switcher.layout(monitor.width, monitor.height, scale, count, Math.ceil(counterHeight));
    return {columns, rows, width, height, compact, scale};
}

function cardFor(window, layout) {
    const {width, height, compact} = layout;
    const iconSize = compact ? 16 : 20;
    const app = Shell.WindowTracker.get_default().get_window_app(window);
    const appName = app?.get_name() || window.get_wm_class() || '';
    const card = new St.BoxLayout({
        orientation: Clutter.Orientation.VERTICAL,
        style_class: 'horizon-card',
        width,
    });
    card.add_child(new St.Bin({width, height, child: previewFor(window, app, width, height)}));

    const caption = new St.BoxLayout({style_class: 'horizon-caption'});
    caption.add_child(appIcon(app, iconSize) ??
        new St.Icon({icon_name: 'application-x-executable', icon_size: iconSize}));
    const title = new St.Label({
        style_class: 'horizon-title', x_expand: true, y_align: Clutter.ActorAlign.CENTER,
    });
    title.clutter_text.ellipsize = Pango.EllipsizeMode.MIDDLE;
    title.clutter_text.single_line_mode = true;
    const update = () => {
        const name = window.get_title()?.replace(/[\r\n\t\u2028\u2029]+/g, ' ');
        title.set_text(name?.trim() ? name : appName);
    };
    update();
    window.connectObject('notify::title', update, card);
    caption.add_child(title);
    caption.add_child(new St.Icon({
        style_class: 'horizon-check', icon_name: 'object-select-symbolic',
        icon_size: 14, y_align: Clutter.ActorAlign.CENTER,
    }));
    card.add_child(caption);

    const button = new St.Button({
        style_class: 'item-box', child: card, accessible_role: Atk.Role.LIST_ITEM,
    });
    button.label_actor = title;
    title.bind_property('text', button, 'accessible-name', GObject.BindingFlags.SYNC_CREATE);
    button.get_accessible().set_description(appName);
    button.add_accessible_state(Atk.StateType.SELECTABLE);
    return button;
}

// Implement SwitcherPopup's list interface with whole rows. Only rows on
// screen own buttons, icons and live clones, even during extended cycling.
const WindowGrid = GObject.registerClass({
    Signals: {
        'item-activated': {param_types: [GObject.TYPE_INT]},
        'item-entered': {param_types: [GObject.TYPE_INT]},
        'item-removed': {param_types: [GObject.TYPE_INT]},
    },
}, class WindowGrid extends St.BoxLayout {
    _init(windows, monitor) {
        super._init({
            style_class: 'horizon-switcher',
            orientation: Clutter.Orientation.VERTICAL,
            accessible_role: Atk.Role.LIST,
        });
        this._windows = windows;
        this._monitor = monitor;
        this._first = 0;
        this._rows = new Map();
    }

    _addRow(row) {
        const {columns} = this.layout;
        const box = new St.BoxLayout({style_class: 'horizon-row', x_align: Clutter.ActorAlign.CENTER});
        this._rows.set(row, box);
        this.insert_child_at_index(box, row - this._first);
        const end = Math.min((row + 1) * columns, this._windows.length);
        for (let i = row * columns; i < end; i++) {
            const window = this._windows[i];
            const button = cardFor(window, this.layout);
            box.add_child(button);
            // Other windows may close before the queued grid update runs.
            const send = signal => {
                const index = this._windows[i] === window ? i : this._windows.indexOf(window);
                if (index >= 0)
                    this.emit(signal, index);
            };
            button.connect('clicked', () => send('item-activated'));
            const motion = new Clutter.MotionController();
            motion.connect('motion', () => {
                if (button !== this._selected)
                    send('item-entered');
                return Clutter.EVENT_PROPAGATE;
            });
            button.add_action(motion);
        }
    }

    // Window removal changes both MRU indices and the best grid shape.
    prepare() {
        this.destroy_all_children();
        this._rows.clear();
        this._count = this._windows.length;
        this._position = new St.Label({
            text: '1 / 1', style_class: 'horizon-position', x_align: Clutter.ActorAlign.CENTER,
        });
        this.add_child(this._position);
        const [, height] = this._position.get_preferred_height(-1);
        this.layout = layoutFor(this._monitor, this._count, height);
        this.style_class = this.layout.compact ? 'horizon-switcher compact' : 'horizon-switcher';
        this._position.visible = this._count > this.layout.rows * this.layout.columns;
    }

    stopInput() {
        for (const row of this._rows.values()) {
            for (const button of row.get_children())
                button.reactive = false;
        }
    }

    highlight(index, reflow = false) {
        if (this._selected) {
            this._selected.remove_style_pseudo_class('selected');
            this._selected.remove_accessible_state(Atk.StateType.SELECTED);
        }
        if (reflow || this._count !== this._windows.length)
            this.prepare();

        const {columns, rows} = this.layout;
        const [first, end, row, column] =
            Switcher.viewport(this._count, index, columns, rows, this._first);
        this._first = first;
        for (const [number, box] of this._rows) {
            if (number < this._first || number >= end) {
                box.destroy();
                this._rows.delete(number);
            }
        }
        for (let number = this._first; number < end; number++) {
            if (!this._rows.has(number))
                this._addRow(number);
        }
        if (this._position.visible)
            this._position.text = `${index + 1} / ${this._count}`;
        this._selected = this._rows.get(row).get_child_at_index(column);
        this._selected.add_style_pseudo_class('selected');
        this._selected.add_accessible_state(Atk.StateType.SELECTED);
    }
});

const HorizonPopup = GObject.registerClass(
class HorizonPopup extends SwitcherPopup {
    _init(windows, monitor, initial) {
        super._init(windows);
        this._opened = global.get_current_time();
        this._initial = initial;
        this.add_style_class_name('horizon-popup');
        this._monitor = monitor;
        this._switcherList = new WindowGrid(windows, monitor);
        this.connect('destroy', () => {
            if (this._reflow)
                global.compositor.get_laters().remove(this._reflow);
        });
        for (const window of windows) {
            window.connectObject(
                'unmanaged', () => this._remove(window),
                'workspace-changed', () => {
                    if (!window.located_on_workspace(global.workspace_manager.get_active_workspace()))
                        this._remove(window);
                }, this);
        }

        Main.layoutManager.connectObject('monitors-changed', () => this.destroy(), this);
        global.workspace_manager.connectObject('active-workspace-changed', () => this.destroy(), this);
    }

    _initialSelection() {
        this._select(this._initial);
    }

    // Keep Shell's grab and release handling, but quick taps never need cards.
    _showImmediately() {
        if (this._initialDelayTimeoutId === 0)
            return;

        // Shell 51's unconfigured scroll controller receives no wheel ticks.
        for (const action of this.get_actions()) {
            if (action instanceof Clutter.ScrollController)
                this.remove_action(action);
        }
        const flags = Clutter.ScrollControllerFlags;
        const scroll = new Clutter.ScrollController({flags: flags.SCROLL_VERTICAL | flags.DISCRETE});
        scroll.connect('scroll', this._onScroll.bind(this));
        this.add_action(scroll);

        this._switcherList.highlight(this._selectedIndex);
        St.ThemeContext.get_for_stage(global.stage).connectObject('changed',
            () => this._queueReflow(), this);
        const sync = () => this._syncAppearance();
        St.Settings.get().connectObject('notify::high-contrast', sync,
            'notify::color-scheme', sync, 'notify::shell-color-scheme', sync, this);
        sync();
        super._showImmediately();
    }

    _syncAppearance() {
        const contrast = St.Settings.get().high_contrast;
        this.remove_style_class_name('light');
        this.remove_style_class_name('high-contrast');
        if (contrast) {
            this.add_style_class_name('high-contrast');
            this._backdrop?.destroy();
            this._backdrop = null;
            return;
        }
        if (Main.getStyleVariant() === 'light')
            this.add_style_class_name('light');
        if (!this._backdrop) {
            this._backdrop = new St.Widget();
            this._backdrop.add_effect(new Shell.BlurEffect({
                mode: Shell.BlurMode.BACKGROUND,
                radius: 36 * this._switcherList.layout.scale,
                brightness: 1,
            }));
            this.insert_child_below(this._backdrop, this._switcherList);
        }
    }

    // Shell's default popup always centers on the primary display.
    vfunc_allocate(box) {
        this.set_allocation(box);
        const monitor = this._monitor;
        this._backdrop?.allocate(new Clutter.ActorBox({
            x1: monitor.x, y1: monitor.y,
            x2: monitor.x + monitor.width, y2: monitor.y + monitor.height,
        }));
        const list = this._switcherList;
        const [, width] = list.get_preferred_width(-1);
        const [, height] = list.get_preferred_height(width);
        const x = monitor.x + Math.floor((monitor.width - width) / 2);
        const y = monitor.y + Math.floor((monitor.height - height) / 2);
        list.allocate(new Clutter.ActorBox({x1: x, y1: y, x2: x + width, y2: y + height}));
    }

    // Keep the activation target current synchronously, but rebuild the
    // visible actors only once per frame when an app closes many windows.
    _queueReflow() {
        if (this._reflow || !this._haveModal || !this._switcherList.layout)
            return;
        this._reflow = global.compositor.get_laters().add(Meta.LaterType.BEFORE_REDRAW, () => {
            this._reflow = 0;
            if (this._haveModal)
                this._switcherList.highlight(this._selectedIndex, true);
            return GLib.SOURCE_REMOVE;
        });
    }

    _remove(window) {
        if (!this._haveModal)
            return;
        const index = this._items.indexOf(window);
        if (index < 0)
            return;
        this._items.splice(index, 1);
        this._queueReflow();
        this._switcherList.emit('item-removed', index);
    }

    _select(index) {
        if (this.opacity === 0 || this._reflow)
            this._selectedIndex = index;
        else
            super._select(index);
    }

    _next() {
        return Switcher.cycle(this._items.length, this._selectedIndex, false);
    }

    _previous() {
        return Switcher.cycle(this._items.length, this._selectedIndex, true);
    }

    _keyPressHandler(keysym, action) {
        if (action === Meta.KeyBindingAction.SWITCH_WINDOWS) {
            this._select(this._next());
        } else if (action === Meta.KeyBindingAction.SWITCH_WINDOWS_BACKWARD) {
            this._select(this._previous());
        } else {
            // Before the reveal delay expires, measure without creating previews.
            if (!this._switcherList.layout)
                this._switcherList.prepare();
            const {columns, rows} = this._switcherList.layout;
            const rtl = Clutter.get_default_text_direction() === Clutter.TextDirection.RTL;
            const index = Switcher.navigate(this._items.length, this._selectedIndex,
                columns, rows, keysym, rtl);
            if (index < 0)
                return Clutter.EVENT_PROPAGATE;
            this._select(index);
        }
        return Clutter.EVENT_STOP;
    }

    // Mutter runs a shortcut at once but delivers other keys with the next
    // frame. A key released before Alt+Tab, still without Alt, can therefore
    // arrive here and look like the end of the selection.
    _onModifierChange(...args) {
        const event = Clutter.get_current_event_time();
        if (event && (event - this._opened | 0) < 0)
            return Clutter.EVENT_STOP;
        return super._onModifierChange(...args);
    }

    fadeAndDestroy() {
        // Shell releases the grab before fading. A late click must never
        // change the chosen window or undo Escape.
        this.reactive = false;
        this._switcherList.stopInput();
        super.fadeAndDestroy();
    }

    _finish(timestamp) {
        if (!this._haveModal)
            return;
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
        const {windows, initial} = windowsOn(global.workspace_manager.get_active_workspace(),
            binding.is_reversed());
        if (!windows.length)
            return;

        Main.wm._workspaceSwitcherPopup?.destroy();
        this._popup?.destroy();
        // An already released chord needs no actors, icons or modal grab.
        const mask = binding.get_mask();
        if (mask && !(mask & global.get_pointer()[2])) {
            Main.activateWindow(windows[initial]);
            return;
        }

        const index = display.focus_window?.get_monitor() ?? display.get_current_monitor();
        const monitor = Main.layoutManager.monitors[index] ?? Main.layoutManager.primaryMonitor;
        this._popup = new HorizonPopup(windows, monitor, initial);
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
