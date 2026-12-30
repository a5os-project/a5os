import Clutter from 'gi://Clutter';
import GdkPixbuf from 'gi://GdkPixbuf';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

// Sample only the wallpaper file, never the framebuffer. Cap the decoded
// thumbnail and use a conservative tint for slideshows and missing files.
export class WallpaperTint {
    constructor() {
        this._background = new Gio.Settings({schema_id: 'org.gnome.desktop.background'});
        this._background.connectObject('changed', () => this.update(), this);
        const live = Gio.SettingsSchemaSource.get_default().lookup('org.a5os.backdrop', true);
        this._live = live && new Gio.Settings({settings_schema: live});
        this._live?.connectObject('changed::enabled', () => this.update(), this);
        Main.layoutManager.connectObject('monitors-changed', () => this.update(), this);
        Main.panel.connectObject('notify::height', () => this._syncTint(), this);
        this.update();
    }

    update() {
        this._pending?.cancel();
        this._thumbnail = null;
        Main.panel.remove_style_class_name('a5os-dim-wallpaper');
        const monitor = Main.layoutManager.primaryMonitor;
        const dark = Main.getStyleVariant() === 'dark';
        const uri = this._background.get_string(dark ? 'picture-uri-dark' : 'picture-uri');
        const mode = this._background.get_string('picture-options');
        // The colors behind the bar change while a live wallpaper moves.
        if (this._live?.get_boolean('enabled') || !monitor || !uri.startsWith('file:///') || !['zoom', 'stretched'].includes(mode))
            return;

        const pending = new Gio.Cancellable();
        this._pending = pending;
        const priority = GLib.PRIORITY_LOW;
        Gio.File.new_for_uri(uri).read_async(priority, pending, (file, result) => {
            let stream;
            try {
                stream = file.read_finish(result);
            } catch {
                return;
            }
            const Pixbuf = GdkPixbuf.Pixbuf;
            Pixbuf.new_from_stream_at_scale_async(stream, 160, 160, true, pending, (_, res) => {
                stream.close_async(priority, null, null);
                let image;
                try {
                    image = Pixbuf.new_from_stream_finish(res);
                } catch {
                    return;
                }
                if (pending.is_cancelled() || image.has_alpha)
                    return;
                this._thumbnail = image;
                this._syncTint();
            });
        });
    }

    _syncTint() {
        const image = this._thumbnail;
        const monitor = Main.layoutManager.primaryMonitor;
        if (!image || !monitor || !Main.panel.height)
            return;
        // Zoom crops the centered image horizontally or vertically. Sample
        // just the visible band and reuse the thumbnail when text size changes.
        const zoom = this._background.get_string('picture-options') === 'zoom';
        const scale = Math.max(monitor.width / image.width, monitor.height / image.height);
        const width = zoom ? monitor.width / scale : image.width;
        const height = zoom ? monitor.height / scale : image.height;
        const left = Math.max(0, Math.floor((image.width - width) / 2));
        const top = Math.max(0, (image.height - height) / 2);
        const bottom = Math.min(image.height, Math.ceil(top + height * Main.panel.height / monitor.height));
        const pixels = image.get_pixels();
        for (let y = Math.floor(top); y < bottom; y++) {
            for (let x = left; x < image.width - left; x++) {
                const i = y * image.rowstride + x * image.n_channels;
                if (.213 * pixels[i] + .715 * pixels[i + 1] + .072 * pixels[i + 2] >= 165) {
                    Main.panel.remove_style_class_name('a5os-dim-wallpaper');
                    return;
                }
            }
        }
        Main.panel.add_style_class_name('a5os-dim-wallpaper');
    }

    destroy() {
        this._pending?.cancel();
        this._thumbnail = null;
        Main.panel.disconnectObject(this);
        this._background.disconnectObject(this);
        this._live?.disconnectObject(this);
        Main.layoutManager.disconnectObject(this);
        Main.panel.remove_style_class_name('a5os-dim-wallpaper');
    }
}

export class AutoHide {
    constructor(settings) {
        this._settings = settings;
        const {panel, layoutManager: layout} = Main;
        this._box = layout.panelBox;
        this._track = layout._trackedActors.find(entry => entry.actor === this._box);
        this._struts = this._track.affectsStruts;
        this._clip = this._box.clip_to_allocation;
        this._hover = panel.track_hover;
        const sync = () => this._enabled && this._sync();
        settings.connectObject('changed::auto-hide', () => this._configure(), this);
        panel.connectObject('notify::hover', sync, 'notify::height', sync, 'notify::mapped', sync, this);
        global.stage.connectObject('notify::key-focus', sync, this);
        Main.overview.connectObject('showing', sync, 'hidden', sync, this);
        layout.connectObject('monitors-changed', sync, 'startup-complete', sync, this);
        const quick = panel.statusArea.quickSettings;
        const watch = () => {
            if (quick._system?.get_parent() !== quick._indicators)
                return;
            quick._indicators.disconnectObject(this);
            this._alerts = [quick._camera, quick._volumeInput, quick._remoteAccess,
                quick._location, quick._unsafeMode].filter(Boolean);
            for (const actor of this._alerts)
                actor.connectObject('notify::visible', sync, this);
            sync();
        };
        quick._indicators.connectObject('child-added', watch, this);
        watch();
        const watchAgents = () => {
            const agent = panel._rightBox.get_children().map(c => c.get_first_child())
                .find(c => c?.has_style_class_name?.('a5os-agents'));
            if (agent !== this._agent) {
                this._agent?.disconnectObject(this);
                this._agent = agent;
                agent?.connectObject('notify::visible', sync, 'notify::style-class', sync, this);
                sync();
            }
        };
        panel._rightBox.connectObject('child-added', watchAgents, 'child-removed', watchAgents, this);
        watchAgents();
        this._configure();
    }

    _configure() {
        this._enabled = this._settings.get_boolean('auto-hide');
        this._track.affectsStruts = this._enabled ? false : this._struts;
        Main.layoutManager._queueUpdateRegions();
        Main.panel.track_hover = this._enabled || this._hover;
        this._box.clip_to_allocation = this._enabled || this._clip;
        this._sync();
    }

    _sync() {
        if (this._timer)
            GLib.Source.remove(this._timer);
        this._timer = 0;
        const {panel, layoutManager} = Main;
        const focus = global.stage.key_focus;
        const menu = panel.menuManager.activeMenu;
        const visible = !this._enabled || !panel.mapped || layoutManager._startingUp ||
            Main.overview.visible || panel.hover || (focus && panel.contains(focus)) ||
            menu || this._alerts?.some(actor => actor.visible) ||
            // Long-running workspaces can stay open all day. Reveal the
            // bar when an agent needs a response, even if it was already running.
            (this._agent?.visible && this._agent.has_style_class_name('agents-attention'));
        if (visible) {
            this._show();
            if (this._enabled && menu && menu !== this._menu) {
                this._menu?.disconnectObject(this);
                this._menu = menu;
                menu.connectObject('open-state-changed', (_, open) => {
                    if (open)
                        return;
                    menu.disconnectObject(this);
                    this._menu = null;
                    this._sync();
                }, this);
            }
        } else {
            this._timer = GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, 380, () => {
                this._timer = 0;
                this.hidden = true;
                // Keep one logical pixel reactive. Clip at the primary
                // monitor boundary even with another screen above it.
                panel.ease({translation_y: 1 - panel.height, duration: 150,
                    mode: Clutter.AnimationMode.EASE_OUT_CUBIC});
            });
        }
    }

    _show() {
        if (!this.hidden)
            return;
        this.hidden = false;
        Main.panel.remove_transition('translation-y');
        Main.panel.translation_y = 0;
    }

    destroy() {
        if (this._timer)
            GLib.Source.remove(this._timer);
        this._menu?.disconnectObject(this);
        this._agent?.disconnectObject(this);
        for (const actor of [this._settings, Main.panel, Main.panel._rightBox,
            Main.panel.statusArea.quickSettings._indicators, global.stage,
            Main.overview, Main.layoutManager, ...this._alerts ?? []])
            actor.disconnectObject(this);
        this._show();
        Main.panel.track_hover = this._hover;
        this._box.clip_to_allocation = this._clip;
        this._track.affectsStruts = this._struts;
        Main.layoutManager._queueUpdateRegions();
    }
}
