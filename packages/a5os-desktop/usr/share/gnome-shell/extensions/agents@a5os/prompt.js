import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Pango from 'gi://Pango';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {EventEmitter} from 'resource:///org/gnome/shell/misc/signals.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {ModalDialog} from 'resource:///org/gnome/shell/ui/modalDialog.js';

import {Pacing} from './pacing.js';

const BROKER = 'org.a5os.Actions';
const PATH = '/org/a5os/Agents/Prompt';
const INTERFACE = `<node><interface name="org.a5os.Agents.Prompt">
  <method name="Confirm">
    <arg name="id" type="s" direction="in"/>
    <arg name="kind" type="s" direction="in"/>
    <arg name="client" type="s" direction="in"/>
    <arg name="workspace" type="s" direction="in"/>
    <arg name="title" type="s" direction="in"/>
    <arg name="details" type="a(ss)" direction="in"/>
    <arg name="answer" type="s" direction="out"/>
  </method>
  <method name="Withdraw"><arg name="id" type="s" direction="in"/></method>
</interface></node>`;

// Seconds. The tests shorten them. "pauses" follow the first, second, third and
// every later dialog that ends without Allow. A client starts over once it had
// neither such a dialog nor a pause for "quiet".
export const LIMITS = {
    idle: 60, shown: 180, wait: 60, again: 600, quiet: 3600, pauses: [0, 300, 900, 3600],
};
// Locking the screen disables the extension. That must not start the count
// again or end a block, so this lives as long as Shell.
const pacing = new Pacing(LIMITS);
const WAITING = 3;
const SETTLE = 700 * 1000;
const ACTIVATE = [Clutter.KEY_Return, Clutter.KEY_KP_Enter, Clutter.KEY_ISO_Enter, Clutter.KEY_space];
const NAVIGATE = [
    Clutter.KEY_Tab, Clutter.KEY_ISO_Left_Tab, Clutter.KEY_Shift_L, Clutter.KEY_Shift_R,
    Clutter.KEY_Left, Clutter.KEY_Right, Clutter.KEY_Up, Clutter.KEY_Down,
];
const now = () => GLib.get_monotonic_time();
const seconds = count => count * GLib.USEC_PER_SEC;

function text(content, styleClass) {
    const label = new St.Label({style_class: styleClass, x_expand: true});
    label.clutter_text.set({
        line_wrap: true, line_wrap_mode: Pango.WrapMode.WORD_CHAR,
        ellipsize: Pango.EllipsizeMode.NONE,
    });
    // A hyphen at a line break would not be part of the exact argument.
    label.clutter_text.set_markup(
        `<span insert_hyphens="false">${GLib.markup_escape_text(content, -1)}</span>`);
    return label;
}

// Calls "answer" exactly once, with "allowed" only after a deliberate press.
const Question = GObject.registerClass(
class AgentsQuestion extends ModalDialog {
    _init({title, asker, details = [], note, accept, block}, answer) {
        super._init({styleClass: 'a5os-prompt', shouldFadeIn: false, shouldFadeOut: false});
        this._answer = answer;
        this.connect('destroy', () => this._take()?.('closed'));

        const box = new St.BoxLayout({
            style_class: 'prompt-text', orientation: Clutter.Orientation.VERTICAL, x_expand: true,
        });
        const heading = text(title, 'prompt-title');
        this.label_actor = heading;
        box.add_child(heading);
        if (asker)
            box.add_child(text(asker, 'prompt-asker'));
        const rows = details.map(([label, value]) => {
            const row = new St.BoxLayout({style_class: 'prompt-detail', x_expand: true});
            row.add_child(text(label, 'prompt-label'));
            row.add_child(text(value, 'prompt-value'));
            row.get_first_child().x_expand = false;
            box.add_child(row);
            return row;
        });
        box.add_child(text(note, 'prompt-note'));
        // A screen reader reads the description before the focused button.
        this.get_accessible().set_description([asker,
            ...details.map(([label, value]) => `${label}: ${value}`), note].filter(Boolean).join('\n'));

        this._scroll = new St.ScrollView({
            child: box, x_expand: true, hscrollbar_policy: St.PolicyType.NEVER,
            vscrollbar_policy: St.PolicyType.AUTOMATIC,
        });
        this.contentLayout.add_child(this._scroll);
        const cancel = this.addButton({
            label: 'Cancel', key: Clutter.KEY_Escape, action: () => this.finish('denied'),
        });
        const deliberate = result => () => {
            // Assistive technology can press the button without an input event.
            if (this._deliberate || now() >= this._ready)
                this.finish(result);
        };
        const allow = this.addButton({label: accept, action: deliberate('allowed')});
        for (const button of [cancel, allow])
            button.button_mask = St.ButtonMask.PRIMARY;
        // Tab and Enter can still belong to what the person was typing.
        allow.connect('key-focus-in', () => this._settle());
        if (block) {
            // Apart from the others and last in the Tab order, because it lasts.
            const button = new St.Button({
                style_class: 'modal-dialog-button', label: block, can_focus: true,
            });
            button.connect('clicked', deliberate('blocked'));
            button.connect('key-focus-in', () => this._settle());
            this.buttonLayout.get_parent().add_child(new St.Bin({
                style_class: 'modal-dialog-button-box prompt-block', child: button,
                x_align: Clutter.ActorAlign.CENTER,
            }));
        }
        this.setInitialKeyFocus(cancel);
        // Shell can give the keyboard to a notification while the dialog is open.
        // Take it back once that is done, so that Escape always works.
        global.stage.connectObject('notify::key-focus', () => {
            this._refocus ??= GLib.idle_add_once(GLib.PRIORITY_HIGH, () => {
                this._refocus = null;
                const {key_focus: focus} = global.stage;
                if (global.stage.get_grab_actor() === this && !(focus && this.contains(focus)))
                    cancel.grab_key_focus();
            });
        }, this.dialogLayout);
        this._fit(rows);
        this.connect('captured-event', (_, event) => this._filter(event));
    }

    // Measure with the current font and scale.
    _fit(rows) {
        const monitor = Main.layoutManager.monitors[global.display.get_current_monitor()];
        const {scale_factor: scale} = St.ThemeContext.get_for_stage(global.stage);
        const margin = 16 * scale;
        const [, width] = this.dialogLayout.get_preferred_width(-1);
        if (width + 2 * margin > monitor.width) {
            this.dialogLayout.add_style_class_name('prompt-compact');
            const [, wide] = this.dialogLayout.get_preferred_width(-1);
            const [, inner] = this.contentLayout.get_preferred_width(-1);
            const fit = Math.floor((monitor.width - 2 * margin - wide + inner) / scale);
            this.contentLayout.style = `width: ${fit}px; max-width: ${fit}px;`;
            rows.forEach(row => { row.orientation = Clutter.Orientation.VERTICAL; });
        }
        // Long details scroll. The buttons always stay on screen.
        const buttons = this.buttonLayout.get_parent().get_children()
            .filter(child => child !== this.contentLayout)
            .reduce((sum, child) => sum + child.get_preferred_height(-1)[1], 0);
        this._scroll.style = `max-height: ${
            Math.floor((monitor.height - buttons - 8 * margin) / scale)}px;`;
    }

    open() {
        // Nobody can answer a dialog before it is drawn.
        this._deliberate = false;
        this._ready = Infinity;
        global.stage.connectObject('after-paint', () => {
            global.stage.disconnectObject(this);
            this._settle();
        }, this);
        this._start = this._input = now();
        this._watch();
        return super.open();
    }

    // Ignore presses for a moment after the dialog appears or a key is pressed.
    _settle() {
        this._deliberate = false;
        this._ready = now() + SETTLE;
    }

    // Shell can handle a press late, so its own time counts.
    _press(time, repeated) {
        // A held key keeps repeating. Only its first press can be deliberate.
        if (repeated && this._deliberate)
            return Clutter.EVENT_STOP;
        if (repeated || time < this._ready) {
            this._settle();
            return Clutter.EVENT_STOP;
        }
        this._deliberate = true;
        return Clutter.EVENT_PROPAGATE;
    }

    _filter(event) {
        const type = event.type();
        this._input = now();
        if (type === Clutter.EventType.BUTTON_PRESS || type === Clutter.EventType.TOUCH_BEGIN)
            return this._press(event.get_time_us(), false);
        if (type !== Clutter.EventType.KEY_PRESS)
            return Clutter.EVENT_PROPAGATE;
        const symbol = event.get_key_symbol();
        if (ACTIVATE.includes(symbol))
            return this._press(event.get_time_us(),
                (event.get_flags() & Clutter.EventFlags.FLAG_REPEATED) !== 0);
        if (symbol === Clutter.KEY_Up || symbol === Clutter.KEY_Down) {
            const {vadjustment} = this._scroll;
            vadjustment.value += (symbol === Clutter.KEY_Up ? -1 : 1) * vadjustment.step_increment;
            return Clutter.EVENT_STOP;
        }
        if (!NAVIGATE.includes(symbol) && symbol !== Clutter.KEY_Escape)
            this._settle();
        return Clutter.EVENT_PROPAGATE;
    }

    _watch() {
        const end = Math.min(this._input + seconds(LIMITS.idle),
            this._start + seconds(LIMITS.shown));
        const left = Math.ceil((end - now()) / 1000);
        if (left <= 0) {
            this._timer = null;
            this.finish('expired');
            return;
        }
        this._timer = GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, left, () => this._watch());
    }

    _take() {
        const answer = this._answer;
        this._answer = null;
        global.stage.disconnectObject(this.dialogLayout);
        for (const source of [this._timer, this._refocus].filter(Boolean))
            GLib.Source.remove(source);
        this._timer = this._refocus = null;
        return answer;
    }

    // Close first, so that the answer can open the next dialog.
    finish(result) {
        const answer = this._take();
        if (answer) {
            this.close();
            answer(result);
        }
    }
});

// Invisible and reordering characters could hide part of an argument.
function exact(content) {
    return content.replace(/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Default_Ignorable_Code_Point}]/gu,
        c => `\\u{${c.codePointAt(0).toString(16)}}`);
}

// A shortened argument is not the exact argument, so too much text is an error.
function mistake(id, kind, client, workspace, title, details) {
    const fits = (content, limit) => content.trim() !== '' && [...content].length <= limit;
    if (!/^[a-zA-Z0-9_-]{1,64}$/.test(id))
        return 'Bad id';
    if (!['once', 'grant'].includes(kind))
        return 'Bad kind';
    if (workspace ? !/^[a-zA-Z0-9][a-zA-Z0-9_-]{0,39}$/.test(workspace) : !fits(client, 40))
        return 'Bad client';
    if (!fits(title, 200))
        return 'Bad title';
    if (details.length > 8 || details.some(([label, value]) => !fits(label, 60) || [...value].length > 500))
        return 'Too many or too long details';
    return null;
}

function describe(kind, client, workspace, title, details) {
    const ending = workspace ? 'until this workspace stops' : 'until you revoke it';
    return {
        title: exact(title),
        asker: workspace ? `Asked by the workspace “${workspace}”`
            : `Asked by a client calling itself “${exact(client)}”`,
        details: details.map(pair => pair.map(exact)),
        note: kind === 'once' ? 'This allows the change once.'
            : `This stays allowed ${ending}. Results may be sent to the client’s AI service.`,
        accept: 'Allow',
        // Any other client could come back under another name.
        block: workspace ? 'Block This Workspace' : null,
    };
}

// Confirmation dialogs for the action broker and for Stop. "allowed" is the
// only yes. Emits "changed" when a client is paused, blocked or released.
export class Prompt extends EventEmitter {
    constructor() {
        super();
        this._requests = new Set();
        this._waiting = [];
        this._turns = new Map();
        this._object = Gio.DBusExportedObject.wrapJSObject(INTERFACE, this);
        this._object.export(Gio.DBus.session, PATH);
        this._schedule();
    }

    // A question from the extension itself, right after the person's own click.
    ask(question) {
        const request = this._create({question});
        if (this._shown)
            this._finish(request, 'busy');
        else
            this._show(request);
        return {answer: request.answer, withdraw: () => this._finish(request, 'closed')};
    }

    ConfirmAsync([id, kind, client, workspace, title, details], invocation) {
        const problem = mistake(id, kind, client, workspace, title, details);
        if (problem) {
            invocation.return_dbus_error('org.freedesktop.DBus.Error.InvalidArgs', problem);
            return;
        }
        const sender = invocation.get_sender();
        const request = this._create({
            id, sender,
            question: describe(kind, client, workspace, title, details),
            workspace, client: workspace ? '' : client,
            // An unverified name can change between two requests.
            content: JSON.stringify([workspace, kind, title, details]),
        });
        request.answer.then(answer => {
            if (answer)
                invocation.return_value(new GLib.Variant('(s)', [answer]));
            else
                invocation.return_dbus_error('org.freedesktop.DBus.Error.AccessDenied', 'Not the action broker');
        });
        // Reports the current owner first and every later change.
        request.watch = Gio.bus_watch_name_on_connection(Gio.DBus.session, BROKER,
            Gio.BusNameWatcherFlags.NONE, (_bus, _name, owner) => {
                if (owner !== sender)
                    this._finish(request, request.verified ? 'closed' : null);
                else if (!request.verified)
                    this._accept(request);
            }, () => this._finish(request, request.verified ? 'closed' : null));
    }

    WithdrawAsync([id], invocation) {
        for (const request of this._requests) {
            if (request.id === id && request.sender === invocation.get_sender())
                this._finish(request, 'closed');
        }
        invocation.return_value(null);
    }

    _create(request) {
        request.answer = new Promise(resolve => { request.resolve = resolve; });
        this._requests.add(request);
        return request;
    }

    _accept(request) {
        request.verified = true;
        const {workspace, client} = request;
        // Workspaces have their own places, which other clients cannot fill.
        const full = !workspace && this._waiting.filter(other => !other.workspace).length >= WAITING;
        if (pacing.denies(request)) {
            this._finish(request, 'denied');
        } else if (full || [this._shown, ...this._waiting].some(other =>
            other?.workspace === workspace && other.client === client)) {
            this._finish(request, 'busy');
        } else {
            request.timer = GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, LIMITS.wait * 1000, () => {
                request.timer = null;
                this._finish(request, 'expired');
            });
            this._waiting.push(request);
            this._next();
        }
    }

    // Menus, other dialogs, drags and full screen come first.
    get _blocked() {
        return ![Shell.ActionMode.NORMAL, Shell.ActionMode.OVERVIEW].includes(Main.actionMode) ||
            global.display.get_monitor_in_fullscreen(global.display.get_current_monitor());
    }

    _next() {
        if (!this._shown && this._waiting.length && !this._blocked) {
            // Whoever had a dialog last goes last, so nobody can hold up the others.
            const turn = ({workspace}) => this._turns.get(workspace) ?? 0;
            const request = this._waiting.reduce((first, other) =>
                turn(other) < turn(first) ? other : first);
            this._waiting = this._waiting.filter(other => other !== request);
            this._turns.set(request.workspace, now());
            this._show(request);
        }
        const watch = !this._shown && this._waiting.length > 0;
        if (watch === Boolean(this._watching))
            return;
        this._watching = watch;
        if (watch) {
            // Shell updates its action mode around these signals, not before them.
            const later = () => {
                this._idle ??= GLib.idle_add_once(GLib.PRIORITY_DEFAULT, () => {
                    this._idle = null;
                    this._next();
                });
            };
            global.stage.connectObject('notify::is-grabbed', later, 'notify::key-focus', later, this);
            global.display.connectObject('in-fullscreen-changed', later, this);
        } else {
            global.stage.disconnectObject(this);
            global.display.disconnectObject(this);
        }
    }

    _show(request) {
        this._stopTimer(request);
        this._shown = request;
        this._dialog = new Question(request.question, answer => this._finish(request, answer));
        this._dialog.open();
    }

    _finish(request, answer) {
        if (!this._requests.delete(request))
            return;
        this._stopTimer(request);
        if (request.watch)
            Gio.bus_unwatch_name(request.watch);
        this._waiting = this._waiting.filter(other => other !== request);
        if (this._shown === request) {
            const dialog = this._dialog;
            this._shown = this._dialog = null;
            dialog.finish(answer);
            if (request.verified && !['allowed', 'locked'].includes(answer))
                this._count(request, answer);
        }
        // After "blocked" the broker also ends what was allowed before. It tells
        // the client only that the answer was no.
        request.resolve(answer);
        this._next();
    }

    _stopTimer(request) {
        if (request.timer)
            GLib.Source.remove(request.timer);
        request.timer = null;
    }

    // An ignored or withdrawn dialog interrupted the person like a refused one.
    _count(request, answer) {
        const account = pacing.count(request);
        if (answer === 'denied')
            pacing.refuse(request);
        if (answer === 'blocked') {
            account.blocked = true;
            Main.notify(`Blocked ${request.workspace}`,
                'It cannot use your desktop or ask to until it stops. To undo this, open Agents in the top bar.');
        }
        this._schedule();
        this._waiting.filter(other => pacing.denies(other))
            .forEach(other => this._finish(other, 'denied'));
    }

    // Announce a change now and again when the next pause ends.
    _schedule() {
        if (this._pause)
            GLib.Source.remove(this._pause);
        this._pause = null;
        const {left} = pacing;
        if (left < Infinity) {
            this._pause = GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, Math.ceil(left * 1000), () => {
                this._pause = null;
                this._schedule();
            });
        }
        this.emit('changed');
    }

    // Clients whose requests are refused without a dialog.
    get held() {
        return pacing.held;
    }

    release(account) {
        pacing.release(account);
        this._schedule();
    }

    // "time" tells one run of a workspace from the next.
    started(workspace, time) {
        pacing.started(workspace, time);
    }

    destroy() {
        this._object.unexport();
        this._waiting = [];
        for (const request of [...this._requests])
            this._finish(request, Main.sessionMode.isLocked ? 'locked' : 'closed');
        if (this._idle)
            GLib.Source.remove(this._idle);
        if (this._pause)
            GLib.Source.remove(this._pause);
        this._idle = this._pause = null;
    }
}
