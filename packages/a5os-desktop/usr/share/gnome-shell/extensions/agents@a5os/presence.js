import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Pango from 'gi://Pango';
import St from 'gi://St';
import {ensureActorVisibleInScrollView} from 'resource:///org/gnome/shell/misc/animationUtils.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';

import {Notices} from './notices.js';
import {reach, UNKNOWN} from './reach.js';
import {plain, Units} from './units.js';

const VIEW = '/usr/bin/agent-view';
const ATTACH = '/usr/bin/agent-attach';
const TERMINAL = '/usr/bin/xdg-terminal-exec';
const ORDER = ['waiting', 'working', undefined, 'done'];
const LABELS = {waiting: 'Waiting for you', working: 'Working', done: 'Done'};
const LIMIT = 20;
// Seconds. The tests shorten them.
export const TIMES = {force: 10, banner: 30, done: 60};
const CENTER = Clutter.ActorAlign.CENTER;

function icon(name) {
    return Gio.FileIcon.new(Gio.File.new_for_uri(import.meta.url).get_parent()
        .get_child(`icons/${name}-symbolic.svg`));
}

function elapsed(since) {
    const minutes = Math.floor((Date.now() / 1000 - since) / 60);
    if (minutes < 1)
        return '';
    if (minutes < 60)
        return ` · ${minutes} min`;
    const hours = Math.floor(minutes / 60);
    return hours < 48 ? ` · ${hours} h` : ` · ${Math.floor(hours / 24)} days`;
}

function status(unit) {
    if (unit.stopping)
        return 'Stopping…';
    const {word, since} = unit.state ?? {};
    if (!word)
        return 'Running';
    return LABELS[word] + (word === 'waiting' ? '' : elapsed(since));
}

function compare(a, b) {
    return ORDER.indexOf(a.state?.word) - ORDER.indexOf(b.state?.word) ||
        a.label.localeCompare(b.label);
}

// The windows of the programs that started a client, latest first.
function terminals(unit) {
    const pids = [];
    for (let pid = Number(unit.name); pid > 1; ) {
        pids.push(pid);
        try {
            const [, stat] = GLib.file_get_contents(`/proc/${pid}/stat`);
            // The program name can contain spaces and parentheses.
            pid = Number(new TextDecoder().decode(stat).split(')').at(-1).trim().split(' ')[1]);
        } catch {
            break;
        }
    }
    return global.get_window_actors().map(actor => actor.meta_window)
        .filter(window => pids.includes(window.get_pid()))
        .sort((a, b) => b.get_user_time() - a.get_user_time());
}

// Clutter gives wrapped text with an ellipsis a single line unless its parent
// makes room for more.
const TwoLines = GObject.registerClass(
class AgentsTwoLines extends Clutter.BinLayout {
    vfunc_get_preferred_height(container, width) {
        const [label] = container.get_children();
        const [, height] = label.get_preferred_height(-1);
        const [, natural] = label.get_preferred_width(-1);
        const total = width > 0 && natural > width ? 2 * height : height;
        return [total, total];
    }
});

// One submenu per agent. The text can change while the menu is open, but rows
// keep their place so a click never lands on a different agent.
class Row {
    constructor(unit, actions) {
        this._unit = unit;
        this._actions = actions;
        this.item = new PopupMenu.PopupSubMenuMenuItem('');
        const text = new St.BoxLayout({
            orientation: Clutter.Orientation.VERTICAL, x_expand: true, y_align: CENTER,
        });
        const header = new St.BoxLayout({style_class: 'agents-header'});
        this._name = new St.Label({style_class: 'agents-name', x_expand: true, y_align: CENTER});
        this._status = new St.Label({style_class: 'agents-status', y_align: CENTER});
        this._message = new St.Label({style_class: 'agents-message', x_expand: true, y_expand: true});
        this._message.clutter_text.set({
            line_wrap: true, line_wrap_mode: Pango.WrapMode.WORD_CHAR,
            ellipsize: Pango.EllipsizeMode.END,
        });
        header.add_child(this._name);
        header.add_child(this._status);
        text.add_child(header);
        const message = new St.Widget({layout_manager: new TwoLines()});
        message.add_child(this._message);
        this._message.bind_property('visible', message, 'visible', GObject.BindingFlags.SYNC_CREATE);
        text.add_child(message);
        // Replace the single label and its spacer.
        this.item.label_actor = null;
        for (const actor of [this.item.label, this.item.label.get_next_sibling()])
            actor.destroy();
        this.item.insert_child_at_index(text, 1);
        this.sync();
    }

    sync() {
        const unit = this._unit;
        this._name.text = unit.label;
        this._status.text = status(unit);
        const waiting = unit.state?.word === 'waiting' && !unit.stopping;
        this._status[waiting ? 'add_style_class_name' : 'remove_style_class_name']('agents-waiting');
        this._message.text = unit.state?.message ? `“${unit.state.message}”` : '';
        this._message.visible = this._message.text !== '';
        this.item.accessible_name = [unit.label, this._status.text, this._message.text]
            .filter(Boolean).join(', ');

        const actions = this._actions(unit);
        const access = unit.sandboxed ? ['Sandboxed', ...unit.reach ?? [UNKNOWN]].join('\n')
            : 'Full access to your files';
        this.item.get_accessible().set_description(access);
        const layout = [access, ...actions.map(([label]) => label)].join('\n');
        if (layout === this._layout)
            return;
        this._layout = layout;
        const {menu} = this.item;
        menu.removeAll();
        const item = new PopupMenu.PopupMenuItem(access, {reactive: false, style_class: 'agents-access'});
        item.label.clutter_text.set({line_wrap: true, ellipsize: Pango.EllipsizeMode.NONE});
        menu.addMenuItem(item);
        for (const [label, callback] of actions)
            menu.addAction(label, callback);
    }
}

// The top bar indicator and its menu.
export class Presence {
    constructor(prompt) {
        this._prompt = prompt;
        this._rows = new Map();
        this._timers = new Map();
        this._cancel = new Gio.Cancellable();
        this._button = new PanelMenu.Button(0.5, 'Agents');
        this._button.visible = false;
        this._button.add_style_class_name('a5os-agents');
        const box = new St.BoxLayout({style_class: 'agents-indicator'});
        this._icon = new St.Icon({style_class: 'system-status-icon'});
        this._count = new St.Label({style_class: 'agents-count', y_align: CENTER});
        box.add_child(this._icon);
        box.add_child(this._count);
        this._button.add_child(box);
        this._icons = {idle: icon('agents'), waiting: icon('agents-waiting')};
        this._notices = new Notices(this._icons.idle, unit => this._actions(unit),
            unit => unit.client && terminals(unit).includes(global.display.focus_window), TIMES);
        this._fillMenu();
        Main.panel.addToStatusArea('a5os-agents', this._button, 0, 'right');
        global.display.connectObject('workareas-changed', () => this._queue(), this._button);
        prompt.connectObject('changed', () => this._queue(), this._button);
        this._units = new Units(unit => this._changed(unit));
    }

    _fillMenu() {
        const {menu} = this._button;
        menu.box.add_style_class_name('a5os-agents-menu');
        // The outer section gives the menu a scrolling child. The inner one
        // holds the rows.
        const outer = new PopupMenu.PopupMenuSection();
        this._list = new PopupMenu.PopupMenuSection();
        this._list._setParent(outer);
        this._scroll = new St.ScrollView({
            child: this._list.actor, hscrollbar_policy: St.PolicyType.NEVER,
            vscrollbar_policy: St.PolicyType.AUTOMATIC,
        });
        outer.actor.add_child(this._scroll);
        menu.addMenuItem(outer);
        this._scroll.connect('notify::mapped', () => {
            if (!this._scroll.mapped) {
                global.stage.disconnectObject(this._scroll);
                return;
            }
            global.stage.connectObject('notify::key-focus', () => {
                const focus = global.stage.key_focus;
                if (focus && this._scroll.contains(focus))
                    ensureActorVisibleInScrollView(this._scroll, focus);
            }, this._scroll);
        });
        // Closing happens while an item still handles its click, so the old
        // rows stay until the next opening.
        menu.connect('open-state-changed', (_, open) => {
            if (open) {
                this._notices.clear();
                this._rows.clear();
                this._more = null;
                this._list.removeAll();
                this._addHeld();
                this._sync();
            }
        });
    }

    // Clients that the person can let ask again. A stopped workspace asks nothing.
    _held(blocked) {
        const running = this._units.running.filter(unit => unit.sandboxed).map(unit => unit.name);
        return this._prompt.held.filter(account => account.blocked === blocked &&
            (!account.workspace || running.includes(account.workspace)));
    }

    // Only when the menu opens, so that no row moves under the pointer later.
    _addHeld() {
        const held = [['Requests paused', 'Resume', this._held(false)],
            ['Requests blocked', 'Unblock', this._held(true)]].filter(([, , accounts]) => accounts.length);
        for (const [title, verb, accounts] of held) {
            this._list.addMenuItem(new PopupMenu.PopupMenuItem(title,
                {reactive: false, style_class: 'agents-paused'}));
            for (const account of accounts) {
                const {workspace, client} = account;
                // Quotation marks tell a claimed name from a workspace.
                const name = workspace || (client === null ? 'other clients' : `client “${plain(client, 40)}”`);
                this._list.addAction(`${verb} ${name}`, () => this._prompt.release(account));
            }
        }
        if (held.length)
            this._list.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
    }

    _changed(unit) {
        if (unit.sandboxed && unit.values.ActiveEnterTimestamp)
            this._prompt.started(unit.name, unit.values.ActiveEnterTimestamp);
        if (unit.gone) {
            unit.question?.withdraw();
            this._cancelTimer(unit);
        } else if (unit.stopping && !this._timers.has(unit) && !unit.force) {
            // systemd waits up to 90 seconds before it kills.
            this._timers.set(unit, GLib.timeout_add_seconds_once(GLib.PRIORITY_DEFAULT, TIMES.force, () => {
                this._timers.delete(unit);
                unit.force = true;
                this._queue();
            }));
        } else if (!unit.stopping) {
            this._cancelTimer(unit);
        }
        this._notices.sync(unit);
        this._queue();
    }

    _cancelTimer(unit) {
        if (this._timers.has(unit))
            GLib.Source.remove(this._timers.get(unit));
        this._timers.delete(unit);
        unit.force = false;
    }

    // One redraw for a burst of changes.
    _queue() {
        this._redraw ??= GLib.idle_add_once(GLib.PRIORITY_DEFAULT_IDLE, () => {
            this._redraw = null;
            this._sync();
        });
    }

    _sync() {
        const units = this._units.running.sort(compare);
        const waiting = units.filter(unit => unit.state?.word === 'waiting' && !unit.stopping).length;
        const area = Main.layoutManager.getWorkAreaForMonitor(Main.layoutManager.primaryIndex);
        const {scale_factor: scale} = St.ThemeContext.get_for_stage(global.stage);
        const compact = area.width / scale < 440;
        const paused = this._held(false).length > 0;
        this._icon.gicon = waiting ? this._icons.waiting : this._icons.idle;
        this._button[waiting ? 'add_style_class_name' : 'remove_style_class_name']('agents-attention');
        this._count.text = `${waiting}`;
        this._count.visible = waiting > 0 && !compact;
        this._button.accessible_name = ['Agents', waiting && `${waiting} waiting`,
            units.length > waiting && `${units.length - waiting} running`,
            paused && 'requests paused', this._held(true).length > 0 && 'requests blocked']
            .filter(Boolean).join(', ');
        this._button.visible = units.length > 0 || paused;
        const {actor, isOpen} = this._button.menu;
        actor[compact ? 'add_style_class_name' : 'remove_style_class_name']('agents-compact');
        if (isOpen)
            this._syncRows(units);
    }

    _syncRows(units) {
        for (const [unit, row] of this._rows) {
            if (units.includes(unit)) {
                row.sync();
            } else {
                row.item.destroy();
                this._rows.delete(unit);
            }
        }
        for (const unit of units) {
            if (this._rows.size === LIMIT)
                break;
            if (!this._rows.has(unit)) {
                const row = new Row(unit, () => this._actions(unit));
                this._rows.set(unit, row);
                this._list.addMenuItem(row.item);
                if (unit.sandboxed)
                    this._look(unit);
            }
        }
        this._more?.destroy();
        this._more = null;
        const hidden = units.length - this._rows.size;
        if (hidden > 0) {
            this._more = new PopupMenu.PopupMenuItem(`${hidden} more in agent-list`,
                {reactive: false, style_class: 'agents-access'});
            this._list.addMenuItem(this._more);
        }
    }

    // Read again for every opening of the menu. Until then it is unknown.
    async _look(unit) {
        unit.reach = null;
        unit.reach = await reach(unit.name, this._cancel);
        if (this._units)
            this._queue();
    }

    _actions(unit) {
        if (unit.stopping)
            return unit.force ? [['Force Stop', () => this._attempt(unit, 'stop', this._units.kill(unit))]] : [];
        // A5OS cannot tell what ending a client in an ordinary terminal would
        // lose, so there is no Stop.
        if (unit.client)
            return [['Show Terminal', () => this._showTerminal(unit)]];
        const actions = [];
        if (unit.desktop) {
            actions.push(['View', () => this._open(unit, [VIEW, unit.name])],
                ['Take Control', () => this._open(unit, [VIEW, unit.name, '--control'])]);
        }
        if (!unit.temporary)
            actions.push(['Open Terminal', () => this._open(unit, [TERMINAL, ATTACH, unit.name])]);
        actions.push(['Stop…', () => this._stop(unit)]);
        return actions;
    }

    _showTerminal(unit) {
        const [window] = terminals(unit);
        if (window)
            Main.activateWindow(window);
        else
            Main.notifyError(`Could not find the terminal of ${unit.label}`);
    }

    async _stop(unit) {
        unit.question = this._prompt.ask({
            title: unit.temporary ? 'Stop this temporary desktop?' : `Stop “${unit.name}”?`,
            note: unit.temporary
                ? 'Its apps end now. Unsaved changes and its app settings are lost. The client that opened it keeps running.'
                : 'Its commands and apps end now. Unsaved changes in them are lost. Files already saved stay where they are.',
            accept: 'Stop',
        });
        if (await unit.question.answer === 'allowed' && this._units)
            this._attempt(unit, 'stop', this._units.stop(unit));
    }

    async _attempt(unit, verb, call) {
        try {
            await call;
        } catch {
            if (this._units && !unit.gone)
                Main.notifyError(`Could not ${verb} ${unit.label}`);
        }
    }

    _open(unit, argv) {
        const failed = () => Main.notifyError(`Could not open ${unit.label}`);
        const start = GLib.get_monotonic_time();
        try {
            Gio.Subprocess.new(argv, Gio.SubprocessFlags.NONE).wait_check_async(null, (child, result) => {
                try {
                    child.wait_check_finish(result);
                } catch {
                    // Stopping a workspace also ends its viewer. Only an early
                    // exit means that it did not open.
                    if (this._units && GLib.get_monotonic_time() - start < 10 * GLib.USEC_PER_SEC)
                        failed();
                }
            });
        } catch {
            failed();
        }
    }

    destroy() {
        if (this._redraw)
            GLib.Source.remove(this._redraw);
        [...this._timers.keys()].forEach(unit => this._cancelTimer(unit));
        this._cancel.cancel();
        this._units.destroy();
        this._units = null;
        this._notices.clear();
        this._button.destroy();
    }
}
