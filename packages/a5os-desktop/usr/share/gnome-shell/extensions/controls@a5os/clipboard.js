import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import Meta from 'gi://Meta';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const CLIPBOARD = Meta.SelectionType.SELECTION_CLIPBOARD;
const LIMIT = 64 * 1024;
const FORMATS = ['text/plain;charset=utf-8', 'text/plain;charset=UTF-8', 'UTF8_STRING', 'text/plain'];
const PRIVATE = new Set(['x-kde-passwordmanagerhint', 'application/x-kde-passwordmanagerhint',
    'application/x-keepassxc', 'application/x-gnome-copied-files', 'x-special/gnome-copied-files',
    'org.nspasteboard.concealedtype', 'org.nspasteboard.transienttype']);

export class ClipboardHistory {
    constructor(settings) {
        this.settings = settings;
        this.items = [];
        this.selection = global.display.get_selection();
        this.changed = settings.connect('changed::clipboard-history', () => this._sync());
        this.mode = Main.sessionMode.connect('updated', () => this._sync());
        this._sync();
    }

    _sync() {
        const enabled = this.settings.get_boolean('clipboard-history') &&
            !Main.sessionMode.isLocked && !Main.sessionMode.isGreeter;
        if (enabled && !this.listener) {
            this.listener = this.selection.connect('owner-changed', (_, type, source) => {
                if (type === CLIPBOARD)
                    this._read(source);
            });
        } else if (!enabled) {
            this._stop();
        }
        this.refresh?.();
    }

    _read(source) {
        this.pending?.cancel();
        this.pending = null;
        if (!source)
            return;
        const types = this.selection.get_mimetypes(CLIPBOARD);
        if (types.some(t => PRIVATE.has(t.toLowerCase())))
            return;
        const format = FORMATS.find(t => types.includes(t));
        if (!format)
            return;
        const stream = Gio.MemoryOutputStream.new_resizable();
        const request = new Gio.Cancellable();
        this.pending = request;
        this.selection.transfer_async(CLIPBOARD, format, LIMIT + 1, stream, request, (selection, result) => {
            try {
                selection.transfer_finish(result);
                stream.close(null);
                if (request !== this.pending || stream.get_data_size() > LIMIT)
                    return;
                const text = new TextDecoder('utf-8', {fatal: true})
                    .decode(stream.steal_as_bytes().get_data());
                if (!text.trim() || text.includes('\0'))
                    return;
                this.items = [text, ...this.items.filter(t => t !== text)].slice(0, 20);
                this.refresh?.();
            } catch {
                // A source can disappear, cancel a transfer or offer invalid text.
            } finally {
                if (this.pending === request)
                    this.pending = null;
            }
        });
    }

    clear() {
        this.pending?.cancel();
        this.pending = null;
        this.items = [];
        this.refresh?.();
    }

    _stop() {
        if (this.listener)
            this.selection.disconnect(this.listener);
        this.listener = 0;
        this.clear();
    }

    destroy() {
        Main.sessionMode.disconnect(this.mode);
        this.settings.disconnect(this.changed);
        this._stop();
    }
}

export function addClipboard(history, menu, pages, onBack) {
    const section = new St.BoxLayout({
        style_class: 'cc-clipboard', orientation: Clutter.Orientation.VERTICAL, visible: false,
    });
    pages.add_child(section);
    const header = new St.BoxLayout({style_class: 'cc-clip-header'});
    const back = new St.Button({
        style_class: 'icon-button flat', icon_name: 'go-previous-symbolic',
        accessible_name: 'Back to controls', can_focus: true,
    });
    header.add_child(back);
    header.add_child(new St.Label({text: 'Clipboard', style_class: 'cc-heading',
        x_expand: true, y_align: Clutter.ActorAlign.CENTER}));
    const toggle = new St.Button({style_class: 'button flat cc-button', can_focus: true});
    const clear = new St.Button({label: 'Clear', accessible_name: 'Clear history',
        style_class: 'button flat cc-button', can_focus: true});
    header.add_child(toggle);
    header.add_child(clear);
    section.add_child(header);
    const list = new St.BoxLayout({style_class: 'cc-entries', orientation: Clutter.Orientation.VERTICAL});
    section.add_child(list);

    function refresh() {
        if (!section.visible)
            return;
        const enabled = !!history.listener;
        toggle.label = enabled ? 'Disable history' : 'Enable history';
        toggle.accessible_name = enabled ? 'Turn off history' : 'Turn on history';
        clear.visible = history.items.length > 0;
        list.destroy_all_children();
        if (!history.items.length) {
            list.add_child(new St.Label({style_class: 'cc-hint', text: enabled
                ? 'History clears when you lock the screen.'
                : 'Enable history to remember copied text.'}));
        }
        for (const text of history.items) {
            const preview = Array.from(text.replace(/\s+/gu, ' ').trim().slice(0, 160));
            const name = preview.length > 80 ? preview.slice(0, 79).join('') + '…' : preview.join('');
            const item = new St.Button({
                style_class: 'button flat cc-button cc-clip', can_focus: true,
                accessible_name: name, child: new St.Label({text: name, x_expand: true}),
            });
            item.connect('clicked', () => {
                menu.close();
                St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, text);
            });
            list.add_child(item);
        }
    }

    section.connect('notify::visible', () => {
        if (section.visible) {
            refresh();
            (history.items.length ? list.get_first_child() : toggle).grab_key_focus();
        } else {
            list.destroy_all_children();
        }
    });
    history.refresh = refresh;
    toggle.connect('clicked', () => history.settings.set_boolean('clipboard-history', !history.listener));
    clear.connect('clicked', () => {
        history.clear();
        toggle.grab_key_focus();
    });
    back.connect('clicked', onBack);
    section.connect('destroy', () => {
        history.refresh = null;
    });
    return section;
}
