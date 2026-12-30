import Clutter from 'gi://Clutter';
import Shell from 'gi://Shell';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const ALT = Clutter.ModifierType.MOD1_MASK;
const HINT = 'Drag to move    ·    Drag down to hide    ·    Click to hide or show    ·    Right-click to collapse';
const {EVENT_STOP, EVENT_PROPAGATE, EventType} = Clutter;

function altOnly(state) {
    const mods = Clutter.ModifierType;
    return !!(state & ALT) && !(state & (mods.CONTROL_MASK | mods.SUPER_MASK | mods.SHIFT_MASK));
}

function contains(actor, x, y) {
    const [left, top] = actor.get_transformed_position();
    const [width, height] = actor.get_transformed_size();
    return x >= left && x < left + width && y >= top && y < top + height;
}

function middle(actor) {
    return actor.get_transformed_position()[0] + actor.get_transformed_size()[0] / 2;
}

export class Gestures {
    constructor(status) {
        this._status = status;
        this.editing = false;
        this._hint = new St.Label({
            style_class: 'a5os-edit-hint', visible: false, y_align: Clutter.ActorAlign.CENTER,
            text: HINT,
        });
        Main.panel._centerBox.add_child(this._hint);
        Main.panel.connectObject('captured-event', (_actor, event) => this._event(event),
            'notify::mapped', () => {
                if (!Main.panel.mapped)
                    this._end();
            }, this);
        // Watch modifier changes even when a Wayland client has key focus.
        this._keymap = global.stage.get_context().get_backend().get_default_seat().get_keymap();
        this._keymap.connectObject('state-changed', () => {
            const [x, y, state] = global.get_pointer();
            const focus = global.stage.key_focus;
            if (!this._press)
                this._edit(altOnly(state) && (contains(Main.panel, x, y) ||
                    !!focus && Main.panel.contains(focus)));
        }, this);
        Main.overview.connectObject('showing', () => this._end(), this);
    }

    _edit(active) {
        active = active && Main.panel.mapped && Main.sessionMode.allowSettings &&
            Main.actionMode === Shell.ActionMode.NORMAL && !Main.overview.visible;
        if (this.editing === active)
            return;
        this.editing = active;
        if (!active)
            this._select(null);
        this._status.render();
        this._showHint(active);
    }

    _showHint(active, hiding = false) {
        this._hint.text = hiding ? 'Release to hide    ·    Esc to cancel' : HINT;
        const panel = Main.panel;
        const space = panel.width - 2 * Math.max(panel._leftBox.get_preferred_width(-1)[1],
            panel._rightBox.get_preferred_width(-1)[1]);
        this._hint.visible = active && space > this._hint.get_preferred_width(-1)[1] + 24;
    }

    _event(event) {
        const type = event.type();
        if (type === EventType.KEY_PRESS || type === EventType.KEY_RELEASE)
            return this._key(event);
        if (![EventType.MOTION, EventType.ENTER, EventType.LEAVE, EventType.BUTTON_PRESS,
            EventType.BUTTON_RELEASE].includes(type))
            return EVENT_PROPAGATE;
        const [x, y] = event.get_coords();
        const inside = contains(Main.panel, x, y);
        // Synthesized crossings between panel children can omit modifiers.
        // Keep the layout steady under a stationary Alt key.
        const crossing = type === EventType.ENTER || type === EventType.LEAVE;
        // Clutter needs all enter/leave events to update hover during a grab.
        if (crossing && this._press)
            return EVENT_PROPAGATE;
        const alt = altOnly(crossing ? global.get_pointer()[2] : event.get_state());
        if (this._press) {
            if (type === EventType.MOTION)
                this._drag(x, y);
            if (type === EventType.BUTTON_RELEASE && event.get_button() === this._press.button) {
                this._finish(alt && (inside || this._press.hiding));
                this._edit(inside && alt);
            }
            return EVENT_STOP;
        }
        this._edit(inside && alt);
        if (!this.editing || type !== EventType.BUTTON_PRESS)
            return EVENT_PROPAGATE;
        const button = event.get_button();
        for (const group of this._status.groups()) {
            const items = group.filter(i => i.actor.mapped);
            const item = items.find(i => contains(i.actor, x, y));
            if (!item || button !== Clutter.BUTTON_PRIMARY &&
                !(item.tray && button === Clutter.BUTTON_SECONDARY))
                continue;
            const slots = items.map(i => ({item: i, x: middle(i.actor)})).sort((a, b) => a.x - b.x);
            const grab = Main.pushModal(Main.panel);
            if (grab.is_revoked()) {
                Main.popModal(grab);
                return EVENT_STOP;
            }
            this._press = {item, target: item, slots, x, y, button, grab,
                offset: x - middle(item.actor), opacity: item.actor.opacity};
            item.actor.add_style_class_name('a5os-moving');
            item.actor.connectObject('destroy', () => this._end(), this);
            return EVENT_STOP;
        }
        return EVENT_PROPAGATE;
    }

    _drag(x, y) {
        const press = this._press;
        if (!press.moved && Math.hypot(x - press.x, y - press.y) < 5)
            return;
        press.moved = true;
        if (press.button !== Clutter.BUTTON_PRIMARY)
            return;
        const panel = Main.panel;
        const hiding = y >= panel.get_transformed_position()[1] + 2 * panel.height;
        if (hiding !== !!press.hiding) {
            press.hiding = hiding;
            press.item.actor.opacity = hiding ? 90 : press.opacity;
            this._showHint(true, hiding);
        }
        if (hiding)
            return;
        // Fixed slot centers prevent oscillation when actors trade positions.
        const slots = press.slots;
        const center = Math.max(slots[0].x, Math.min(slots.at(-1).x, x - press.offset));
        const slot = slots.reduce((a, b) => Math.abs(a.x - center) <= Math.abs(b.x - center) ? a : b);
        press.item.actor.translation_x = center - slot.x;
        if (slot.item.key === press.target.key)
            return;
        const order = slots.map(s => s.item);
        const previous = order.indexOf(press.target);
        const next = slots.indexOf(slot);
        order.splice(order.indexOf(press.item), 1);
        order.splice(previous, 0, press.item);
        press.target = slot.item;
        this._status.render(this._status.change(press.item, press.target));
        // Offset shifted neighbors by one slot, preserving any motion
        // still in progress when the pointer rapidly crosses several icons.
        const live = new Set(this._status.groups().flat().map(i => i.actor));
        const step = Math.sign(next - previous);
        for (let i = previous; i !== next; i += step) {
            const {actor} = order[i + step];
            if (!live.has(actor))
                continue;
            actor.translation_x += slots[i + step].x - slots[i].x;
            actor.ease({translation_x: 0, duration: 130, mode: Clutter.AnimationMode.EASE_OUT_CUBIC});
        }
    }

    _finish(commit) {
        const {item, target, button, grab, moved, hiding, opacity} = this._press;
        this._press = null;
        item.actor.disconnectObject(this);
        item.actor.opacity = opacity;
        item.actor.translation_x = 0;
        this._showHint(this.editing);
        item.actor.remove_style_class_name('a5os-moving');
        Main.popModal(grab);
        if (commit && hiding && this._status.layout.get(item.key) !== 'hide') {
            this._status.save(this._status.change(item, item, 'hide'));
        } else if (commit && !hiding && (!moved || item.key !== target.key)) {
            const toggle = button === Clutter.BUTTON_SECONDARY ? 'collapse' : 'hide';
            this._status.save(this._status.change(item, target, moved ? null : toggle));
        } else {
            this._status.render();
        }
    }

    _key(event) {
        const key = event.get_key_symbol();
        const altKey = key === Clutter.KEY_Alt_L || key === Clutter.KEY_Alt_R;
        if (this._press) {
            if (key === Clutter.KEY_Escape || altKey && event.type() === EventType.KEY_RELEASE)
                this._end();
            return EVENT_STOP;
        }
        if (altKey) {
            this._edit(event.type() === EventType.KEY_PRESS);
            return EVENT_PROPAGATE;
        }
        if (event.type() !== EventType.KEY_PRESS || !altOnly(event.get_state()))
            return EVENT_PROPAGATE;
        this._edit(true);
        if (!this.editing)
            return EVENT_PROPAGATE;
        const focus = global.stage.key_focus;
        for (const group of this._status.groups()) {
            const items = group.filter(i => i.actor.mapped).sort((a, b) => middle(a.actor) - middle(b.actor));
            let item = items.find(i => i.actor === focus);
            if (focus === Main.panel.statusArea.quickSettings && items.length && !items[0].tray) {
                if (key === Clutter.KEY_Up || key === Clutter.KEY_Down) {
                    const step = key === Clutter.KEY_Down ? 1 : -1;
                    const index = this._selected ? items.indexOf(this._selected) : step > 0 ? -1 : 0;
                    this._select(items[(index + step + items.length) % items.length]);
                    return EVENT_STOP;
                }
                item = this._selected;
            }
            if (!item)
                continue;
            const offset = key === Clutter.KEY_Left ? -1 : key === Clutter.KEY_Right ? 1 : 0;
            const toggle = key === Clutter.KEY_h ? 'hide' : item.tray && key === Clutter.KEY_c ? 'collapse' : null;
            if (!offset && !toggle)
                return EVENT_PROPAGATE;
            const target = items[items.indexOf(item) + offset];
            if (target)
                this._status.save(this._status.change(item, target, toggle));
            return EVENT_STOP;
        }
        return EVENT_PROPAGATE;
    }

    _select(item) {
        this._selected?.actor.remove_style_class_name('a5os-moving');
        this._selected = item;
        item?.actor.add_style_class_name('a5os-moving');
    }

    _end() {
        if (this._press)
            this._finish(false);
        this._edit(false);
    }

    destroy() {
        this._end();
        Main.panel.disconnectObject(this);
        this._keymap.disconnectObject(this);
        Main.overview.disconnectObject(this);
        this._hint.destroy();
    }
}
