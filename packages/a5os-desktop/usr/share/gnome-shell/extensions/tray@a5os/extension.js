import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';

const PROGRAM = '/usr/lib/a5os/tray';

function image(icon) {
    if (icon?.png)
        return Gio.BytesIcon.new(new GLib.Bytes(GLib.base64_decode(icon.png)));
    if (icon?.file)
        return Gio.FileIcon.new(Gio.File.new_for_path(icon.file));
    return Gio.ThemedIcon.new_with_default_fallbacks(icon?.name || 'application-x-executable-symbolic');
}

function menuRows(menu, rows, send, expanded) {
    for (const row of rows) {
        if (row.separator) {
            menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
            continue;
        }
        const item = row.submenu ? new PopupMenu.PopupSubMenuMenuItem(row.label)
            : new PopupMenu.PopupMenuItem(row.label);
        menu.addMenuItem(item);
        item.setSensitive(row.enabled);
        if (row.toggle) {
            const mark = row.toggle === 'radio' ? PopupMenu.Ornament.DOT : PopupMenu.Ornament.CHECK;
            item.setOrnament(row.checked ? mark : PopupMenu.Ornament.NONE);
        }
        if (row.submenu) {
            menuRows(item.menu, row.children, send, expanded);
            if (expanded.has(row.key))
                item.menu.open(false);
            item.menu.connect('open-state-changed', (_, open) => {
                if (open) {
                    expanded.add(row.key);
                    send('show', {key: row.key});
                } else {
                    expanded.delete(row.key);
                }
            });
        } else {
            item.connect('activate', () => send('event', {key: row.key}));
        }
    }
}

function createButton(send) {
    const button = new PanelMenu.Button(0.5, 'Application');
    const icon = new St.Icon({style_class: 'system-status-icon',
        fallback_icon_name: 'application-x-executable-symbolic'});
    button.add_child(icon);
    Main.panel.menuManager.addMenu(button.menu);
    let expanded = new Set();
    let state;
    let layout;
    // Keep a keyboard-openable target while fetching a fresh DBusMenu.
    function placeholder() {
        button.menu.removeAll();
        button.menu.addMenuItem(new PopupMenu.PopupMenuItem('Loading…', {reactive: false}));
    }
    placeholder();
    button.menu.connect('open-state-changed', (_, open) => {
        if (open) {
            send('show');
        } else {
            expanded.clear();
            send('close');
        }
    });
    function activate(which) {
        if (which === Clutter.BUTTON_PRIMARY && !state.menuOnly)
            send('activate');
        else if (which === Clutter.BUTTON_MIDDLE)
            send('secondary');
        else if (state.hasMenu)
            button.menu.toggle();
        else
            send(which === Clutter.BUTTON_SECONDARY ? 'context' : 'activate');
    }
    button._clickGesture.set_enabled(false);
    button.connect('button-press-event', (_, event) => {
        activate(event.get_button());
        return Clutter.EVENT_STOP;
    });
    button.connect('touch-event', (_, event) => {
        if (event.type() === Clutter.EventType.TOUCH_BEGIN)
            activate(Clutter.BUTTON_PRIMARY);
        return Clutter.EVENT_STOP;
    });
    button.connect('scroll-event', (_, event) => {
        const direction = event.get_scroll_direction();
        const {UP, DOWN, LEFT, RIGHT, SMOOTH} = Clutter.ScrollDirection;
        let delta, horizontal;
        if (direction === SMOOTH) {
            const [dx, dy] = event.get_scroll_delta();
            horizontal = Math.abs(dx) > Math.abs(dy);
            delta = Math.round((horizontal ? dx : -dy) * 120);
        } else {
            horizontal = direction === LEFT || direction === RIGHT;
            delta = direction === UP || direction === RIGHT ? 120 : -120;
        }
        if (delta)
            send('scroll', {delta, horizontal: Number(horizontal)});
        return Clutter.EVENT_STOP;
    });
    return {
        button,
        update(data) {
            if (data.showMenu) {
                button.menu.open();
                return;
            }
            if (data.rows) {
                if (!button.menu.isOpen || layout === JSON.stringify(data.rows))
                    return;
                const keep = new Set(expanded);
                button.menu.removeAll();
                layout = JSON.stringify(data.rows);
                menuRows(button.menu, data.rows, send, keep);
                expanded = keep;
                if (!data.rows.length)
                    button.menu.addAction('Open', () => send('activate'));
                return;
            }
            if (state?.hasMenu !== data.hasMenu) {
                layout = null;
                if (data.hasMenu)
                    placeholder();
                else {
                    button.menu.removeAll();
                    button.menu.addAction('Open', () => send('activate'));
                }
            }
            state = data;
            this.key = data.appId ? `tray:${data.appId}` : null;
            this.attention = data.attention;
            button.accessible_name = data.title;
            button.visible = !data.hidden;
            const base = image(data.icon);
            icon.gicon = data.overlay ? Gio.EmblemedIcon.new(base, Gio.Emblem.new(image(data.overlay))) : base;
            if (data.attention)
                button.add_style_pseudo_class('attention');
            else
                button.remove_style_pseudo_class('attention');
        },
    };
}

export default class Tray extends Extension {
    enable() {
        this._buttons = new Map();
        this._tray = new St.BoxLayout({style_class: 'a5os-tray', visible: false});
        this._toggle = new St.Button({
            style_class: 'panel-button a5os-tray-toggle', can_focus: true,
            visible: false, child: new St.Icon({icon_size: 14, icon_name: 'go-previous-symbolic'}),
        });
        this._tray.add_child(this._toggle);
        this._toggle.child.set_pivot_point(.5, .5);
        this._page = 0;
        this._toggle.connect('clicked', () => {
            this._page++;
            this._visibility(true);
        });
        const right = Main.panel._rightBox;
        const anchor = Main.panel.statusArea.quickSettings.container;
        right.insert_child_below(this._tray, anchor);
        const resize = () => {
            if (!this._resize) {
                this._resize = GLib.idle_add_once(GLib.PRIORITY_DEFAULT_IDLE, () => {
                    this._resize = 0;
                    this._visibility();
                });
            }
        };
        const watch = actor => {
            if (actor !== this._tray)
                actor.connectObject('notify::width', resize, 'notify::visible', resize, this._tray);
        };
        right.get_children().forEach(watch);
        Main.panel.connectObject('notify::width', resize, this._tray);
        Main.panel._centerBox.connectObject('notify::width', resize, this._tray);
        right.connectObject('child-added', (_, actor) => {
            watch(actor);
            resize();
            if (anchor.get_parent() === right && this._tray.get_next_sibling() !== anchor)
                right.set_child_below_sibling(this._tray, anchor);
        }, 'child-removed', (_, actor) => {
            actor.disconnectObject(this._tray);
            resize();
        }, this._tray);
        this._legacy = new Map();
        this.setLayout(Main.extensionManager.lookup('panel@a5os')?.stateObj?.indicatorLayout);
        // XEmbed windows belong to Mutter. Shell supplies the actual composited
        // actors and translates native input into events for their X clients.
        if (Shell.TrayManager) {
            this._manager = new Shell.TrayManager();
            this._manager.connectObject('tray-icon-added', (_, icon) => this._addLegacy(icon),
                'tray-icon-removed', (_, icon) => this._removeLegacy(icon), this._tray);
            this._manager.manage_screen(Main.panel);
        }
        // Shell can tear down the panel before extension disable on logout.
        this._tray.connect('destroy', () => this._stop());
        this._restarts = 0;
        this._start();
    }

    _addLegacy(icon) {
        const button = new PanelMenu.Button(0.5, icon.title || icon.wm_class || 'Application', true);
        const size = () => {
            const pixels = 16 * St.ThemeContext.get_for_stage(global.stage).scale_factor;
            icon.set_size(pixels, pixels);
        };
        St.ThemeContext.get_for_stage(global.stage).connectObject('notify::scale-factor', size, button);
        size();
        icon.y_align = Clutter.ActorAlign.CENTER;
        button.add_child(icon);
        for (const signal of ['button-release-event', 'key-press-event', 'key-release-event'])
            button.connect(signal, (_, event) => {
                icon.click(event);
                return Clutter.EVENT_STOP;
            });
        this._legacy.set(icon, button);
        this._tray.add_child(button.container);
        this._arrange();
    }

    _removeLegacy(icon) {
        const button = this._legacy.get(icon);
        if (!button)
            return;
        this._legacy.delete(icon);
        button.remove_child(icon);
        button.destroy();
        this._visibility();
    }

    get entries() {
        if (!this._tray)
            return [];
        const legacy = [...this._legacy].map(([icon, button]) => ({
            key: icon.wm_class ? `legacy:${icon.wm_class}` : null, button,
        }));
        return [...this._buttons.values(), ...legacy];
    }

    setLayout(layout = new Map(), editing = false) {
        if (!this._tray)
            return;
        this._layout = layout;
        this._editing = editing;
        this._arrange();
    }

    _arrange() {
        const rank = new Map([...this._layout.keys()].map((key, index) => [key, index]));
        const position = entry => rank.get(entry.key) ?? rank.size;
        const entries = this.entries.sort((a, b) => position(a) - position(b));
        entries.forEach(({button}, index) => {
            if (this._tray.get_child_at_index(index + 1) !== button.container)
                this._tray.set_child_at_index(button.container, index + 1);
        });
        this._visibility();
    }

    _visibility(animate = false) {
        const {panel} = Main;
        const entries = this.entries;
        const order = panel._rightBox.get_children();
        const occupied = order.filter(c => c !== this._tray && c.visible)
            .reduce((width, actor) => width + actor.get_preferred_width(-1)[1], 0);
        // Shell reserves half the panel on either side of the center box.
        const space = (panel.width - panel._centerBox.get_preferred_width(-1)[1]) / 2 - occupied;
        const children = this._tray.get_children();
        const active = entries.filter(e => e.button.visible &&
            (this._editing || this._layout.get(e.key) !== 'hide'));
        const tucked = e => !this._editing && this._layout.get(e.key) === 'collapse' && !e.attention;
        const priority = e => tucked(e) ? 2 : e.attention ? 0 : 1;
        active.sort((a, b) => priority(a) - priority(b) ||
            children.indexOf(a.button.container) - children.indexOf(b.button.container));
        const count = active.filter(e => !tucked(e)).length;
        const width = Math.max(1, ...active.map(e => e.button.get_preferred_width(-1)[1]));
        const toggle = count < active.length || count * width > space;
        const capacity = Math.max(1, Math.floor((space - this._toggle.get_preferred_width(-1)[1]) / width));
        const first = Math.min(count, capacity);
        const pages = toggle ? 1 + Math.ceil((active.length - first) / capacity) : 1;
        if (this._page >= pages)
            this._page = 0;
        const start = active.length <= capacity ? 0 : first + (this._page - 1) * capacity;
        const shown = new Set(!toggle ? active : this._page
            ? active.slice(start, first + this._page * capacity) : active.slice(0, first));
        const before = this._tray.width;
        for (const entry of entries) {
            const {key, button} = entry;
            const mode = this._layout.get(key);
            const actor = button.container;
            const reveal = !actor.visible && shown.has(entry);
            actor.visible = shown.has(entry);
            if (reveal && animate) {
                actor.opacity = 0;
                actor.ease({opacity: 255, duration: 140, mode: Clutter.AnimationMode.EASE_OUT_CUBIC});
            } else if (this._editing || !actor.get_transition('opacity')) {
                actor.opacity = this._editing && mode === 'hide' ? 100 : 255;
            }
            if (this._editing && mode === 'collapse')
                button.add_style_class_name('a5os-collapsed');
            else
                button.remove_style_class_name('a5os-collapsed');
        }
        this._toggle.visible = toggle;
        this._toggle.accessible_name = this._page + 1 < pages ? 'Show more tray apps' : 'Collapse tray apps';
        if (animate) {
            const direction = this._tray.get_text_direction() === Clutter.TextDirection.RTL ? -1 : 1;
            this._toggle.translation_x += direction * (this._tray.get_preferred_width(-1)[1] - before);
            this._toggle.ease({translation_x: 0, duration: 150, mode: Clutter.AnimationMode.EASE_OUT_CUBIC});
        }
        const angle = this._page && this._page === pages - 1 ? 180 : 0;
        if (this._angle !== angle) {
            this._angle = angle;
            this._toggle.child.ease({rotation_angle_z: angle, duration: animate ? 150 : 0,
                mode: Clutter.AnimationMode.EASE_OUT_CUBIC});
        }
        this._tray.visible = active.length > 0;
    }

    _start() {
        const child = Gio.Subprocess.new([PROGRAM],
            Gio.SubprocessFlags.STDIN_PIPE | Gio.SubprocessFlags.STDOUT_PIPE);
        this._child = child;
        const input = new Gio.DataInputStream({base_stream: child.get_stdout_pipe()});
        const output = child.get_stdin_pipe();
        const queue = [];
        const write = () => {
            if (this._child !== child || !queue.length)
                return;
            output.write_all_async(queue[0], GLib.PRIORITY_DEFAULT, null, (stream, result) => {
                try {
                    stream.write_all_finish(result);
                    queue.shift();
                    write();
                } catch {
                    if (this._child === child)
                        child.force_exit();
                }
            });
        };
        const send = (id, action, args) => {
            if (this._child !== child || queue.length >= 64)
                return;
            const [x, y] = global.get_pointer();
            const data = {id, action, x, y, time: global.get_current_time(), ...args};
            queue.push(new TextEncoder().encode(JSON.stringify(data) + '\n'));
            if (queue.length === 1)
                write();
        };
        const read = () => input.read_line_async(GLib.PRIORITY_DEFAULT, null, (stream, result) => {
            if (this._child !== child)
                return;
            try {
                const [line] = stream.read_line_finish_utf8(result);
                if (line === null)
                    return;
                const data = JSON.parse(line);
                const {id} = data;
                let entry = this._buttons.get(id);
                let arrange = false;
                if (data.remove) {
                    this._buttons.delete(id);
                    entry?.button.destroy();
                } else {
                    if (!entry && !data.rows) {
                        entry = createButton((action, args) => send(id, action, args));
                        this._buttons.set(id, entry);
                        this._tray.add_child(entry.button.container);
                    }
                    const key = entry?.key;
                    entry?.update(data);
                    arrange = entry?.key !== key;
                }
                if (arrange)
                    this._arrange();
                else
                    this._visibility();
            } catch (error) {
                logError(error, 'A5OS Tray update failed');
            }
            read();
        });
        read();
        child.wait_async(null, (process, result) => {
            process.wait_finish(result);
            if (this._child !== child)
                return;
            this._child = null;
            this._clear();
            if (++this._restarts <= 3) {
                this._retry = GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, 500 * this._restarts, () => {
                    this._retry = 0;
                    this._start();
                });
            }
        });
    }

    _clear() {
        const entries = [...this._buttons.values()];
        this._buttons.clear();
        for (const entry of entries)
            entry.button.destroy();
        this._visibility();
    }

    _stop() {
        if (this._resize)
            GLib.Source.remove(this._resize);
        this._resize = 0;
        if (this._retry)
            GLib.Source.remove(this._retry);
        this._retry = 0;
        this._child?.force_exit();
        this._child = null;
    }

    disable() {
        this._stop();
        this._manager?.unmanage_screen();
        this._manager = null;
        for (const icon of this._legacy.keys())
            this._removeLegacy(icon);
        this._clear();
        this._tray.destroy();
        this._tray = null;
        this._toggle = this._layout = null;
    }
}
