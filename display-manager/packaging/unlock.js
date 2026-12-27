// Loaded only by the A5OS session's GNOME Shell 51 unlock dialog.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import {EventEmitter} from 'resource:///org/gnome/shell/misc/signals.js';
import St from 'gi://St';
import {AuthPrompt} from 'resource:///org/gnome/shell/gdm/authPrompt.js';
import {MessageType} from 'resource:///org/gnome/shell/gdm/userVerifier.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const serviceName = 'a5os-unlock';

class PamVerifier extends EventEmitter {
    selectedMechanism = {preemptiveInput: true};
    allowedFailures = 0;
    hasPendingMessages = false;

    constructor(prompt) {
        super();
        this._prompt = prompt;
    }

    async begin(userName) {
        this.reset();
        if (userName !== GLib.get_user_name())
            return;

        const attempt = {};
        this._attempt = attempt;
        this.emit('ask-question', {
            serviceName,
            secret: true,
            question: 'Password:',
            answerHandler: answer => this._submit(attempt, answer),
        });
    }

    _submit(attempt, answer) {
        if (attempt !== this._attempt || attempt.child || !Main.screenShield.locked ||
            Main.screenShield._dialog?._authPrompt !== this._prompt)
            return;

        try {
            const flags = Gio.SubprocessFlags.STDIN_PIPE |
                Gio.SubprocessFlags.STDOUT_SILENCE | Gio.SubprocessFlags.STDERR_SILENCE;
            const child = Gio.Subprocess.new(['/usr/lib/a5os-greeter/a5os-unlock'], flags);
            attempt.child = child;
            attempt.timeout = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, 90, () => {
                attempt.timeout = 0;
                child.force_exit();
                this._finish(attempt, false);
                return GLib.SOURCE_REMOVE;
            });
            child.communicate_utf8_async(answer, null, (proc, result) => {
                let success = false;
                try {
                    proc.communicate_utf8_finish(result);
                    success = proc.get_successful();
                } catch {
                    // A broken pipe, cancellation or child failure cannot unlock.
                }
                this._finish(attempt, success);
            });
        } catch {
            attempt.child?.force_exit();
            this._finish(attempt, false);
        }
    }

    _finish(attempt, success) {
        if (attempt !== this._attempt)
            return;
        this._attempt = null;
        if (attempt.timeout)
            GLib.Source.remove(attempt.timeout);
        const shield = Main.screenShield;
        if (!shield.locked || shield._dialog?._authPrompt !== this._prompt)
            return;

        if (success && !Main.timeLimitsManager.shouldLockSession) {
            this.emit('verification-complete');
            shield.deactivate(true);
            return;
        }

        this.emit('verification-failed', {serviceName, canRetry: true});
        this.emit('show-message', {
            message: _('Sign-in failed. Try again.'),
            type: MessageType.ERROR,
        });
        this._prompt.promptStep = 0;
        this.begin(GLib.get_user_name());
    }

    reset() {
        const previous = this._attempt;
        this._attempt = null;
        if (previous?.timeout)
            GLib.Source.remove(previous.timeout);
        previous?.child?.force_exit();
    }

    cancel() { this.reset(); }
    clear() { this.reset(); }
    destroy() {
        this.reset();
        this._prompt = null;
    }

    cancelRequested() { return false; }
    async handlePendingMessages() {}
}

export const PamPrompt = GObject.registerClass(
class PamPrompt extends AuthPrompt {
    _init(...args) {
        super._init(...args);
        // Reuse the greeter's art and keep the native password entry, submit
        // button, busy indicator, on-screen keyboard and accessibility hooks.
        this.set_style('width: 336px; margin: 0; spacing: 28px;');
        this._brand = new St.Bin({
            accessible_name: 'A5OS',
            x_align: Clutter.ActorAlign.CENTER,
            style: 'width: 224px; height: 73px;',
        });
        // Load at double resolution so the 172 px SVG is rasterized
        // above the 224 px display size, including on scaled monitors.
        const theme = St.ThemeContext.get_for_stage(global.stage);
        const wordmark = Gio.File.new_for_path('/usr/lib/a5os-greeter/wordmark.svg');
        const loadBrand = () => {
            this._brand.child = St.TextureCache.get_default().load_file_async(
                wordmark, 224, 73, theme.scale_factor, 2);
        };
        theme.connectObject('notify::scale-factor', loadBrand, this);
        loadBrand();
        this.insert_child_at_index(this._brand, 0);
        this._account = new St.Label({
            text: GLib.get_user_name(),
            x_align: Clutter.ActorAlign.CENTER,
            style: 'font: 14px "Lato"; color: #ded8d2;',
        });
        this.add_child(this._account);
        this.cancelButton.hide();
        this._mainBox.get_last_child().hide(); // matching spacer for the cancel button
        this._entryArea.set_style('margin: 0; height: 68px;');
        this._mainBox.set_style('height: 68px;');
        this._passwordEntry.show_peek_icon = false;
        this._entryStyle =
            'background-color: rgba(0,0,0,0.52); color: #fff5ec; box-shadow: none; ' +
            'font: 19.5px "Lato"; caret-color: #fff; ' +
            'padding: 0 19px 0 54px; height: 66px; border-radius: 20px; ' +
            'border: 1px solid rgba(255,255,255,0.48);';
        this._passwordEntry.set_style(this._entryStyle);
        this._passwordEntry.clutter_text.connect('text-changed', () => {
            this._passwordEntry.set_style(this._entryStyle);
        });
        this._defaultButtonWell.x_align = Clutter.ActorAlign.START;
        this._nextButton.style_class = 'a5os-submit';
        this._defaultButtonWell.style_class = 'a5os-submit-area';
        this._nextButton.set_style('padding: 0; margin: 0; width: 62px; height: 68px;');
        this._nextButton.set_child(new St.Widget({
            x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER,
            style: "width: 23px; height: 23px; background-size: contain; " +
                "background-image: url('file:///usr/lib/a5os-greeter/lock.svg');",
        }));
        this._message.set_style('font: 14px "Lato"; color: #ff9898;');
        this.connect('next', () => this._passwordEntry.set_text(''));
    }

    setQuestion(question) {
        super.setQuestion(question);
        this._passwordEntry.get_hint_actor()?.set_style(
            'color: #b6b6b6; margin: 0; padding: 0 2px;');
    }

    _onVerificationFailed(args) {
        super._onVerificationFailed(args);
        this._passwordEntry.set_style(this._entryStyle + 'border-color: #fa7373;');
    }

    cancel() {
        // Escape, inactivity and suspend cancel any in-flight PAM result,
        // clear partial input and immediately ask a new question.
        this._clearPreemptiveState();
        this.reset();
    }

    setUser() {
        // The account is fixed to this session. Never create an avatar.
        this._userWell.hide();
    }

    vfunc_allocate(box) {
        super.vfunc_allocate(box);
        if (this._mainContent !== this._inputWell) {
            this.translation_x = this.translation_y = 0;
            return;
        }

        // GNOME positions its stack for a full portrait. Center the visible
        // group within the primary monitor, excluding the message and Caps
        // Lock rows. Use logical monitor coordinates.
        const monitor = this.get_parent().get_parent().get_parent();
        const offset = (actor, axis) => {
            let value = 0;
            for (; actor !== monitor; actor = actor.get_parent())
                value += actor.get_allocation_box()[axis];
            return value;
        };
        const first = offset(this._brand, 'y1');
        const last = offset(this._mainBox, 'y1') + this._mainBox.height;
        // Match the GTK form's 24 px top inset and 34 px status row.
        const scale = St.ThemeContext.get_for_stage(global.stage).scale_factor;
        const left = offset(this, 'x1');
        this.translation_x = Math.floor((monitor.width - this.width) / 2) - left;
        this.translation_y = Math.floor((monitor.height - first - last - 10 * scale) / 2);
        this._account.translation_y = Math.round(monitor.height - 37 * scale -
            this._account.height / 2 - offset(this._account, 'y1') - this.translation_y);
    }

    _createUserVerifier() {
        return new PamVerifier(this);
    }
});
