import Atk from 'gi://Atk';
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {grid, populate, preview, wallpaper} from './preview.js';

const BINDING = 'a5os-workspace-overview';
const HINT = 'Drag windows to move   ·   Tab to select a window   ·   Esc to close';

function contains(bounds, x, y) {
    return x >= bounds.x && x < bounds.x + bounds.width &&
        y >= bounds.y && y < bounds.y + bounds.height;
}

function movable(window) {
    return window.get_workspace() && !window.is_on_all_workspaces() &&
        !window.skip_taskbar && !window.get_transient_for() &&
        !['org.a5os.Dock', 'io.github.lumen.Launcher'].includes(window.get_gtk_application_id());
}

export default class WorkspaceOverview extends Extension {
    enable() {
        Main.wm.addKeybinding(BINDING, this.getSettings(), Meta.KeyBindingFlags.IGNORE_AUTOREPEAT,
            Shell.ActionMode.NORMAL, () => this._open());
        const activities = Main.panel.statusArea.activities;
        activities.connectObject('captured-event', (_actor, event) => {
            if (Main.actionMode !== Shell.ActionMode.NORMAL || Main.overview.visible)
                return Clutter.EVENT_PROPAGATE;
            const type = event.type();
            if ((type === Clutter.EventType.BUTTON_PRESS || type === Clutter.EventType.BUTTON_RELEASE) &&
                event.get_button() === Clutter.BUTTON_PRIMARY) {
                if (type === Clutter.EventType.BUTTON_RELEASE)
                    this._open();
                return Clutter.EVENT_STOP;
            }
            return Clutter.EVENT_PROPAGATE;
        }, this);
    }

    disable() {
        this._close();
        Main.panel.statusArea.activities.disconnectObject(this);
        Main.wm.removeKeybinding(BINDING);
    }

    _open() {
        const monitor = Main.layoutManager.primaryMonitor;
        if (this._root || !monitor || Main.sessionMode.isLocked || Main.overview.visible ||
            Main.actionMode !== Shell.ActionMode.NORMAL)
            return;
        this._root = new St.Widget({
            name: 'a5os-workspace-overview', reactive: true, can_focus: true,
            accessible_role: Atk.Role.DIALOG,
            width: global.stage.width, height: global.stage.height,
        });
        Main.uiGroup.add_child(this._root);
        this._grab = Main.pushModal(this._root);
        try {
            this._build(monitor);
        } catch (error) {
            this._close();
            throw error;
        }
    }

    _build(monitor) {
        const root = this._root;
        const {x, y, width, height} = monitor;
        wallpaper(root, {x, y, width, height});
        root.add_child(new St.Widget({style_class: 'a5os-overview-shade',
            width: root.width, height: root.height}));
        this._scale = St.ThemeContext.get_for_stage(global.stage).scale_factor;
        const manager = global.workspace_manager;
        const active = manager.get_active_workspace_index();
        const count = Math.min(5, manager.n_workspaces);
        const first = Math.max(0, Math.min(active - 2, manager.n_workspaces - count));
        this._columns = Math.min(width > height ? 3 : 2, count);
        const gap = Math.min(24 * this._scale, Math.round(height / 35));
        const top = Math.min(94 * this._scale, Math.round(height * 0.13));
        const side = Math.round(width * 0.055);
        const boxes = grid(count, this._columns, width - side * 2, height - 2 * top, gap);
        this._cards = boxes.map((box, i) => {
            box.x += x + side;
            box.y += y + top;
            const workspace = manager.get_workspace_by_index(first + i);
            workspace.connectObject('window-added', () => this._queueUpdate(),
                'window-removed', () => this._queueUpdate(), root);
            return preview(root, workspace, box, first + i === active, this._scale);
        });
        const label = (style, pos, text) => {
            const row = new Clutter.Actor({x: x + side, y: pos, width: width - 2 * side,
                height: top, layout_manager: new Clutter.BinLayout()});
            root.add_child(row);
            const child = new St.Label({
                style_class: 'a5os-overview-' + style, text,
                x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER,
            });
            row.add_child(child);
            return child;
        };
        label('title', y, 'Workspaces');
        this._hint = label('hint', y + height - top, HINT);
        const close = () => this._close();
        manager.connectObject('notify::n-workspaces', close, 'active-workspace-changed', close, root);
        Main.layoutManager.connectObject('monitors-changed', close, root);
        Main.sessionMode.connectObject('updated', close, root);
        Main.overview.connectObject('showing', close, root);
        global.window_manager.connectObject('map', () => this._queueUpdate(), root);
        root.connect('event', (_actor, event) => this._event(event));
        this._selected = this._cards[active - first];
        this._update();
        root.opacity = 0;
        root.ease({opacity: 255, duration: 130, mode: Clutter.AnimationMode.EASE_OUT_CUBIC});
    }

    _queueUpdate() {
        if (this._later)
            return;
        this._later = global.compositor.get_laters().add(Meta.LaterType.BEFORE_REDRAW, () => {
            this._later = 0;
            this._update();
            return GLib.SOURCE_REMOVE;
        });
    }

    _update() {
        this._item = null;
        this._cancelDrag();
        const windows = global.display.get_tab_list(Meta.TabList.NORMAL, null)
            .filter(w => movable(w) && w.get_compositor_private()?.width > 0 &&
                w.get_compositor_private().height > 0);
        for (const card of this._cards) {
            populate(card, windows.filter(w => w.get_workspace() === card.workspace), this._scale);
            for (const item of card.windows) {
                item.window.connectObject('size-changed', () => this._queueUpdate(),
                    'notify::on-all-workspaces', () => this._queueUpdate(),
                    'unmanaged', () => this._queueUpdate(), item.frame);
            }
        }
        this._select(this._selected);
    }

    _select(card, item = null) {
        this._selected?.frame.remove_style_pseudo_class('focus');
        this._item?.frame.remove_style_pseudo_class('focus');
        this._selected = card;
        this._item = item;
        card.frame.add_style_pseudo_class('focus');
        const name = item?.window.get_title() || '';
        if (item)
            item.frame.add_style_pseudo_class('focus');
        this._hint.text = item ? name + '   ·   Shift + arrows to move   ·   Enter to open' : HINT;
        this._root.accessible_name = [card.name, card.count.text, name].join(' ');
    }

    _event(event) {
        const type = event.type();
        if (type === Clutter.EventType.KEY_PRESS) {
            this._key(event);
        } else if (type === Clutter.EventType.MOTION || type === Clutter.EventType.BUTTON_PRESS ||
                   type === Clutter.EventType.BUTTON_RELEASE) {
            const [x, y] = event.get_coords();
            const card = this._cards.find(c => contains(c.bounds, x, y));
            const item = card?.windows.find(w => contains(w.bounds, x, y));
            if (type === Clutter.EventType.MOTION) {
                if (this._press?.item)
                    this._drag(x, y, card);
                else if (card && (card !== this._selected || (item ?? null) !== this._item))
                    this._select(card, item);
            } else if (event.get_button() === Clutter.BUTTON_PRIMARY) {
                if (type === Clutter.EventType.BUTTON_PRESS) {
                    this._press = {x, y, card, item};
                } else if (this._press) {
                    const press = this._press;
                    const dragging = !!this._ghost;
                    this._cancelDrag();
                    if (dragging)
                        this._move(press.item.window, press.card, card);
                    else if (press.card === card && press.item === item)
                        this._activate(card, item);
                }
            }
        }
        return Clutter.EVENT_STOP;
    }

    _drag(x, y, card) {
        const press = this._press;
        if (!this._ghost) {
            if (Math.hypot(x - press.x, y - press.y) < global.stage.get_context().get_settings().dnd_drag_threshold)
                return;
            const {clone, bounds} = press.item;
            this._ghost = new Clutter.Clone({source: clone.source, width: bounds.width,
                height: bounds.height, opacity: 230});
            this._root.add_child(this._ghost);
            clone.opacity = 70;
            this._hint.text = 'Drop on a workspace   ·   Esc to cancel';
        }
        this._ghost.set_position(x - press.x + press.item.bounds.x, y - press.y + press.item.bounds.y);
        const drop = card !== press.card ? card : null;
        if (drop === this._drop)
            return;
        this._drop?.frame.remove_style_pseudo_class('drop');
        this._drop = drop;
        this._drop?.frame.add_style_pseudo_class('drop');
    }

    _cancelDrag() {
        const press = this._press;
        this._press = null;
        if (!this._ghost)
            return;
        this._ghost.destroy();
        this._ghost = null;
        this._drop?.frame.remove_style_pseudo_class('drop');
        this._drop = null;
        press.item.clone.opacity = 255;
        this._select(this._selected);
    }

    _key(event) {
        const key = event.get_key_symbol();
        if (key === Clutter.KEY_Escape) {
            if (this._press)
                this._cancelDrag();
            else
                this._close();
            return;
        }
        if (this._press)
            return;
        const card = this._selected;
        const index = this._cards.indexOf(card);
        if (key === Clutter.KEY_Return || key === Clutter.KEY_KP_Enter || key === Clutter.KEY_space) {
            this._activate(card, this._item);
        } else if (key === Clutter.KEY_Tab || key === Clutter.KEY_ISO_Left_Tab) {
            const n = card.windows.length;
            if (n) {
                const i = card.windows.indexOf(this._item);
                const next = event.has_shift_modifier() ? (i < 0 ? n - 1 : (i + n - 1) % n) : (i + 1) % n;
                this._select(card, card.windows[next]);
            }
        } else {
            const offsets = {[Clutter.KEY_Left]: -1, [Clutter.KEY_Right]: 1,
                [Clutter.KEY_Up]: -this._columns, [Clutter.KEY_Down]: this._columns};
            if (key in offsets) {
                const next = Math.max(0, Math.min(index + offsets[key], this._cards.length - 1));
                if (event.has_shift_modifier() && this._item)
                    this._move(this._item.window, card, this._cards[next]);
                else
                    this._select(this._cards[next]);
                return;
            }
            const number = key - Clutter.KEY_1;
            const target = this._cards.find(c => c.workspace.index() === number);
            if (target && !event.has_shift_modifier())
                this._activate(target);
        }
    }

    _move(window, source, target) {
        if (!target || source === target || !movable(window) || window.get_workspace() !== source.workspace)
            return;
        window.change_workspace(target.workspace);
        this._select(target);
        this._queueUpdate();
    }

    _activate(card, item) {
        this._close();
        if (item && movable(item.window))
            Main.activateWindow(item.window);
        else if (card)
            card.workspace.activate(global.get_current_time());
    }

    _close() {
        if (!this._root)
            return;
        if (this._later)
            global.compositor.get_laters().remove(this._later);
        this._later = 0;
        Main.popModal(this._grab);
        this._root.destroy();
        this._root = this._grab = this._cards = this._selected = this._hint = null;
        this._press = this._ghost = this._drop = this._item = null;
    }
}
