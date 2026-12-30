// The dock requests a preview only after a sustained hover. Clone the live
// Mutter actors here so neither pixels nor window titles leave Shell.
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Pango from 'gi://Pango';
import Shell from 'gi://Shell';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const CENTER = Clutter.ActorAlign.CENTER;
const END = Clutter.ActorAlign.END;

function tool(icon, name, click) {
    const button = new St.Button({
        style_class: 'dock-preview-tool', accessible_name: name, can_focus: true,
        child: new St.Icon({icon_name: icon, icon_size: 16}), y_align: CENTER,
    });
    button.connect('clicked', click);
    return button;
}

function thumbnail(window, app, width, height) {
    const source = window.get_compositor_private();
    if (!source?.width || !source.height)
        return new St.Bin({width, height, child: app.create_icon_texture(40)});

    // GTK client shadows are part of the buffer. Frame the actual window
    // instead of scaling its transparent margins into the preview.
    const crop = new Clutter.Actor({width, height, clip_to_allocation: true});
    const clone = new Clutter.Clone({source});
    crop.add_child(clone);
    const fit = () => {
        const frame = window.get_frame_rect();
        const buffer = window.get_buffer_rect();
        if (!frame.width || !frame.height)
            return;
        const ratio = Math.min(width / frame.width, height / frame.height);
        clone.set_size(Math.round(buffer.width * ratio), Math.round(buffer.height * ratio));
        clone.set_position(Math.round((buffer.x - frame.x) * ratio + (width - frame.width * ratio) / 2),
            Math.round((buffer.y - frame.y) * ratio + (height - frame.height * ratio) / 2));
    };
    window.connectObject('size-changed', fit, crop);
    fit();
    return crop;
}

// Keep the part that distinguishes sibling windows in the narrow caption.
function caption(title, appName) {
    for (const separator of [' — ', ' – ', ' - ']) {
        const suffix = separator + appName;
        if (title.endsWith(suffix) && title.length > suffix.length)
            return title.slice(0, -suffix.length);
    }
    return title;
}

function card(window, app, width, height, act) {
    const frame = new St.Widget({layout_manager: new Clutter.BinLayout()});
    const content = new St.BoxLayout({orientation: Clutter.Orientation.VERTICAL, width});
    content.add_child(thumbnail(window, app, width, height));
    const title = new St.Label({style_class: 'dock-preview-title'});
    title.clutter_text.ellipsize = Pango.EllipsizeMode.MIDDLE;
    title.clutter_text.single_line_mode = true;
    content.add_child(title);
    const open = new St.Button({child: content, style_class: 'dock-preview-card', can_focus: true});
    open.connect('clicked', () => act(window, 'activate'));
    frame.add_child(open);

    const tools = new St.BoxLayout({
        style_class: 'dock-preview-tools', x_align: END, y_align: END, x_expand: true, y_expand: true,
    });
    const minimize = tool('window-minimize-symbolic', 'Minimize', () =>
        act(window, window.minimized ? 'activate' : 'minimize'));
    const close = tool('window-close-symbolic', 'Close', () => act(window, 'close'));
    close.add_style_class_name('close');
    tools.add_child(minimize);
    tools.add_child(close);
    frame.add_child(tools);

    const update = () => {
        const name = window.get_title()?.replace(/[\r\n\t\u2028\u2029]+/g, ' ').trim() || app.get_name();
        const space = window.get_workspace();
        const workspace = !space || window.is_on_all_workspaces()
            ? 'All workspaces' : `Workspace ${space.index() + 1}`;
        const state = window.minimized ? 'Minimized' : window.appears_focused ? 'Active' : '';
        const current = global.workspace_manager.get_active_workspace();
        const elsewhere = space && !window.located_on_workspace(current);
        title.text = (elsewhere ? `${space.index() + 1}  ·  ` : '') + caption(name, app.get_name());
        open.accessible_name = [name, workspace, state].filter(Boolean).join(', ');
        if (window.appears_focused)
            open.add_style_pseudo_class('current');
        else
            open.remove_style_pseudo_class('current');
        minimize.visible = window.minimized || window.can_minimize();
        minimize.child.icon_name = window.minimized ? 'window-restore-symbolic' : 'window-minimize-symbolic';
        minimize.accessible_name = `${window.minimized ? 'Restore' : 'Minimize'} ${name}`;
        close.visible = window.can_close();
        close.accessible_name = `Close ${name}`;
    };
    window.connectObject('notify::title', update, 'notify::minimized', update,
        'notify::appears-focused', update, 'notify::on-all-workspaces', update,
        'workspace-changed', update, frame);
    update();
    return frame;
}

export class WindowPreviews {
    constructor(id, area, edge, vertical, act, dismiss) {
        this.id = id;
        this._area = area;
        this._edge = edge;
        this._vertical = vertical;
        this._act = act;
        this._dismiss = dismiss;
        this._scale = St.ThemeContext.get_for_stage(global.stage).scale_factor;
        const root = this._root = new St.BoxLayout({
            style_class: 'dock-previews', orientation: Clutter.Orientation.VERTICAL,
            reactive: true,
        });
        Main.layoutManager.addChrome(root);
        root.connect('notify::allocation', () => this._checkPointer());
        // Keep keyboard focus in the app. Only Escape belongs to the
        // previews, and only while they are visible in the normal session.
        this._escape = global.display.grab_accelerator('Escape', Meta.KeyBindingFlags.NONE);
        if (this._escape !== Meta.KeyBindingAction.NONE) {
            Main.wm.allowKeybinding(Meta.external_binding_name_for_action(this._escape),
                Shell.ActionMode.NORMAL);
            global.display.connectObject('accelerator-activated', (_display, action) => {
                if (action === this._escape)
                    dismiss();
            }, root);
        }
        global.backend.get_cursor_tracker().connectObject('position-invalidated',
            () => this._checkPointer(), root);
        global.workspace_manager.connectObject('active-workspace-changed', dismiss, root);
        Main.layoutManager.connectObject('monitors-changed', dismiss, root);
        Main.sessionMode.connectObject('updated', dismiss, root);
    }

    _overPanel() {
        const [x, y] = global.get_pointer();
        const root = this._root;
        return x >= root.x && x < root.x + root.width && y >= root.y && y < root.y + root.height;
    }

    _overTile() {
        const [x, y] = global.get_pointer();
        const {x: cx, y: cy, radius} = this._anchor;
        return Math.abs(x - cx) <= radius && Math.abs(y - cy) <= radius;
    }

    _checkPointer() {
        // Allow crossing the shadow, including a diagonal path to a far card.
        if (this._overPanel() || this._overTile()) {
            this._cancelLeave();
        } else if (!this._leave) {
            this._leave = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 240, () => {
                this._leave = 0;
                this._dismiss();
                return GLib.SOURCE_REMOVE;
            });
        }
    }

    _cancelLeave() {
        if (this._leave)
            GLib.Source.remove(this._leave);
        this._leave = 0;
    }

    sync(windows, icon, frame) {
        if (!windows.length) {
            this._dismiss();
            return;
        }
        const {x, y, size} = icon;
        this._anchor = {x: frame.x + x + size / 2, y: frame.y + y + size / 2, radius: size / 2 + 6};
        this._frame = frame;
        if (!this._windows && !this._overTile()) {
            this._dismiss();
            return;
        }

        // Match wheel cycling. Start on the page with the last active
        // window, then keep close targets stable as focus changes.
        const recent = windows.find(window => window.appears_focused) ?? windows[0];
        windows.sort((a, b) => a.get_stable_sequence() - b.get_stable_sequence());
        if (!this._windows || windows.length !== this._windows.length ||
            windows.some((w, i) => w !== this._windows[i])) {
            if (!this._windows)
                this._first = windows.indexOf(recent);
            this._windows = windows;
            this._build();
        }
        this._position();
        this._checkPointer();
    }

    _build() {
        const {width, height} = this._area;
        const scale = this._scale;
        const windows = this._windows;
        const root = this._root;
        root.destroy_all_children();
        // A strip shares one dimension. The other follows each frame's
        // aspect ratio, so tall and wide windows need no fixed-size slots.
        const space = (this._vertical ? height : width) / scale;
        const capacity = Math.floor((space - 60) / (this._vertical ? 150 : 220));
        const count = Math.clamp(capacity, 1, Math.min(4, windows.length));
        const first = this._first = Math.clamp(this._first, 0, windows.length - count);
        const shown = windows.slice(first, first + count);
        const ratios = shown.map(window => {
            const rect = window.get_frame_rect();
            return Math.clamp(rect.width / Math.max(1, rect.height), 0.7, 2.2);
        });
        // Reserve the outer margins, inter-card gaps and one caption per
        // window on vertical docks. Only overflow needs navigation buttons.
        const available = space - 32 - count * (this._vertical ? 40 : 10) -
            (this._vertical && windows.length > count ? 32 : 0);
        const total = ratios.reduce((sum, ratio) => sum + (this._vertical ? 1 / ratio : ratio), 0);
        const cross = this._vertical
            ? Math.min(232, (width - this._frame.width) / scale - 36,
                Math.max(158, 132 * count / total), available / total)
            : Math.min(132, (height - this._frame.height) / scale - 96, available / total);
        const list = new St.BoxLayout({
            style_class: 'dock-preview-list',
            orientation: this._vertical ? Clutter.Orientation.VERTICAL : Clutter.Orientation.HORIZONTAL,
        });
        root.add_child(list);
        const app = Shell.WindowTracker.get_default().get_window_app(windows[0]);
        for (const [i, window] of shown.entries()) {
            const w = this._vertical ? cross : cross * ratios[i];
            const h = this._vertical ? cross / ratios[i] : cross;
            list.add_child(card(window, app, Math.round(w * scale), Math.round(h * scale), this._act));
        }

        if (count < windows.length) {
            const page = step => {
                this._first += step;
                this._build();
                this._position();
            };
            const prev = tool('go-previous-symbolic', 'Previous windows', () => page(-count));
            const next = tool('go-next-symbolic', 'Next windows', () => page(count));
            prev.reactive = first > 0;
            next.reactive = first + count < windows.length;
            const pager = new St.BoxLayout({style_class: 'dock-preview-pager', x_align: CENTER});
            pager.add_child(prev);
            pager.add_child(new St.Label({
                text: `${first + 1}–${first + count} of ${windows.length}`, y_align: CENTER,
            }));
            pager.add_child(next);
            root.add_child(pager);
        }
    }

    _position() {
        const root = this._root;
        const area = this._area;
        const frame = this._frame;
        const [, width] = root.get_preferred_width(-1);
        const [, height] = root.get_preferred_height(width);
        const gap = 8 * this._scale;
        const x = this._vertical
            ? (this._edge === 'LEFT' ? frame.x + frame.width : frame.x - width)
            : this._anchor.x - width / 2;
        const y = !this._vertical
            ? (this._edge === 'TOP' ? frame.y + frame.height : frame.y - height)
            : this._anchor.y - height / 2;
        root.set_position(Math.clamp(Math.round(x), area.x + gap, area.x + area.width - width - gap),
            Math.clamp(Math.round(y), area.y + gap, area.y + area.height - height - gap));
    }

    destroy() {
        this._cancelLeave();
        if (this._escape !== Meta.KeyBindingAction.NONE) {
            global.display.ungrab_accelerator(this._escape);
            // Each temporary grab gets a new name. GNOME 51 keeps the
            // mode entry after ungrab unless the owner removes it.
            delete Main.wm._allowedKeybindings?.[Meta.external_binding_name_for_action(this._escape)];
        }
        this._root.destroy();
    }
}
