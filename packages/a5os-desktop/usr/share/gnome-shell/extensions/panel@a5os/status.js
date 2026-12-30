import GLib from 'gi://GLib';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Gestures} from './gestures.js';

// Only ordinary indicators participate. Shell owns privacy, warning and
// recording indicators, external extensions and the permanent power button.
const SYSTEM = [
    'nightLight', 'network', 'darkMode', 'doNotDisturb', 'backlight',
    'bluetooth', 'rfkill', 'autoRotate', 'volumeOutput', 'powerProfiles',
];

function tray() {
    return Main.extensionManager.lookup('tray@a5os')?.stateObj;
}

export class Status {
    constructor(settings) {
        this._settings = settings;
        this._quick = Main.panel.statusArea.quickSettings;
        this._box = this._quick._indicators;
        this._system = [];
        this.layout = this._read();
        this._gestures = new Gestures(this);
        // Shell imports hardware modules asynchronously during startup.
        const ready = () => {
            if (this._quick._system?.get_parent() !== this._box)
                return;
            this._box.disconnectObject(this);
            this._system = SYSTEM.map(id => ({
                key: 'system:' + id, actor: this._quick['_' + id],
            })).filter(row => row.actor?.get_parent() === this._box);
            // Remember the fixed actor after each run of movable slots.
            const movable = new Set(this._system.map(row => row.actor));
            for (const row of this._system) {
                let anchor = row.actor.get_next_sibling();
                while (movable.has(anchor))
                    anchor = anchor.get_next_sibling();
                row.anchor = anchor;
            }
            this.render();
        };
        this._box.connectObject('child-added', ready, this);
        ready();
        settings.connectObject('changed::indicators', () => {
            this.layout = this._read();
            this.render();
        }, this);
        tray()?.setLayout(this.layout);
    }

    _read() {
        return new Map(this._settings.get_value('indicators').deepUnpack());
    }

    groups() {
        const apps = (tray()?.entries ?? []).filter(entry => entry.key)
            .map(({key, button}) => ({key, actor: button, tray: true}));
        return [apps, this._system];
    }

    _ordered(rows, layout) {
        const rank = new Map([...layout.keys()].map((key, index) => [key, index]));
        return [...rows].sort((a, b) => (rank.get(a.key) ?? rank.size) - (rank.get(b.key) ?? rank.size));
    }

    change(item, target, toggle) {
        const rows = this._ordered(this.groups()[item.tray ? 0 : 1], this.layout);
        const keys = [...new Set(rows.map(row => row.key))];
        if (!keys.includes(item.key) || !keys.includes(target.key))
            return this.layout;
        const to = keys.indexOf(target.key);
        keys.splice(keys.indexOf(item.key), 1);
        keys.splice(to, 0, item.key);
        // Fill existing slots first so offline clients retain their positions.
        const active = new Set(keys);
        const result = new Map();
        for (const old of this.layout.keys()) {
            const key = active.has(old) ? keys.shift() : old;
            result.set(key, this.layout.get(key) ?? 'show');
        }
        for (const key of keys)
            result.set(key, this.layout.get(key) ?? 'show');
        if (toggle)
            result.set(item.key, result.get(item.key) === toggle ? 'show' : toggle);
        return result;
    }

    save(layout) {
        if (!this._settings.set_value('indicators', new GLib.Variant('a(ss)', [...layout])))
            this.render();
    }

    render(layout = this.layout) {
        const editing = this._gestures.editing;
        const visible = [];
        for (const row of this._system) {
            const hidden = layout.get(row.key) === 'hide';
            if (hidden && editing)
                row.actor.add_style_class_name('a5os-muted');
            else
                row.actor.remove_style_class_name('a5os-muted');
            if (!hidden || editing)
                visible.push(row);
            else if (row.actor.get_parent() === this._box)
                this._box.remove_child(row.actor);
        }
        // Fill Shell's original slots on either side of the unsafe-mode
        // warning. Never change an indicator's native visibility binding.
        const ordered = this._ordered(visible, layout);
        for (let i = ordered.length - 1; i >= 0; i--) {
            const {actor} = ordered[i];
            const {anchor} = visible[i];
            const next = visible[i + 1]?.anchor === anchor ? ordered[i + 1].actor : anchor;
            if (!actor.get_parent()) {
                const shown = actor.visible;
                this._box.insert_child_below(actor, next);
                actor.visible = shown;
            } else if (actor.get_next_sibling() !== next) {
                this._box.set_child_below_sibling(actor, next);
            }
        }
        tray()?.setLayout(layout, editing);
    }

    destroy() {
        this._settings.disconnectObject(this);
        this._box.disconnectObject(this);
        this._gestures.destroy();
        this.render(new Map());
    }
}
