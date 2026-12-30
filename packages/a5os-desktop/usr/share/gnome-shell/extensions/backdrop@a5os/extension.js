import Clutter from 'gi://Clutter';
import Cogl from 'gi://Cogl';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import St from 'gi://St';
import {Extension, InjectionManager} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Background from 'resource:///org/gnome/shell/ui/background.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

Gio._promisify(Gio.File.prototype, 'load_contents_async');

const DESKTOP = 'org.gnome.desktop.background';
const INTERVAL = 40;        // slow motion needs no more than 25 frames a second
const START = 40;           // begin with the shapes already spread out
const VISIBLE = 0.12;       // tiled windows leave gaps and the bar
const UPOWER = 'org.freedesktop.UPower';

// Clutter keeps one snippet per class, so every scene needs a class of its own.
// Shell keeps this module loaded, and a type can be registered only once.
const effects = new Map();
function effectFor(scene, {common, finish, body}) {
    if (!effects.has(scene)) {
        effects.set(scene, GObject.registerClass({
            GTypeName: `A5osBackdrop_${scene}`,
        }, class extends Clutter.ShaderEffect {
            vfunc_get_static_snippet() {
                const snippet = Cogl.Snippet.new(Cogl.SnippetHook.FRAGMENT, `
                    uniform float t, px, aspect, shade, corner;
                    uniform vec2 crop;
                    uniform vec3 A, B, C;
                    ${common}`, null);
                snippet.set_replace(`
                    vec2 p = (cogl_tex_coord_in[0].xy - 0.5) * vec2(aspect, 1.0);
                    vec3 col = A;
                    { ${body} }
                    ${finish}
                    float seen = 1.0;
                    if (corner > 0.0) {
                        vec2 edge = abs(p) - crop + corner;
                        seen = clamp(0.5 + (corner - length(max(edge, 0.0))) / px, 0.0, 1.0);
                    }
                    cogl_color_out = vec4(col, 1.0) * cogl_color_in.a * seen;`);
                return snippet;
            }
        }));
    }
    return effects.get(scene);
}

function rgb(text) {
    const [ok, colour] = Cogl.Color.from_string(text);
    return ok ? [colour.red / 255, colour.green / 255, colour.blue / 255] : null;
}

function parse(bytes) {
    const file = new GLib.KeyFile();
    file.set_list_separator(';'.charCodeAt(0));
    file.load_from_bytes(new GLib.Bytes(bytes), GLib.KeyFileFlags.NONE);
    const [names] = file.get_keys('Palettes');
    const [groups] = file.get_groups();
    return {
        palettes: Object.fromEntries(names.map(name => [name, file.get_string_list('Palettes', name)])),
        scenes: Object.fromEntries(groups.filter(name => name !== 'Palettes').map(name => [name, {
            palette: file.get_string(name, 'Palette'),
            rows: file.get_integer(name, 'Rows'),
        }])),
    };
}

// The share of an area that a few overlapping rectangles leave free.
function visibleShare(area, rects) {
    const {x, y, width, height} = area;
    const boxes = rects.map(r => ({
        left: Math.max(r.x, x), right: Math.min(r.x + r.width, x + width),
        top: Math.max(r.y, y), bottom: Math.min(r.y + r.height, y + height),
    })).filter(b => b.left < b.right && b.top < b.bottom);
    const edges = [...new Set([x, x + width, ...boxes.flatMap(b => [b.left, b.right])])].sort((a, b) => a - b);
    let free = 0;
    for (let i = 1; i < edges.length; i++) {
        // Between two edges every box spans the full column or none of it.
        const column = boxes.filter(b => b.left < edges[i] && b.right > edges[i - 1]).sort((a, b) => a.top - b.top);
        let open = height, reached = y;
        for (const {top, bottom} of column) {
            open -= Math.max(0, bottom - Math.max(top, reached));
            reached = Math.max(reached, bottom);
        }
        free += open * (edges[i] - edges[i - 1]);
    }
    return free / (width * height);
}

// Everything is laid out at the size of the display and then scaled to the
// background it belongs to, so the overview shows an exact miniature.
const Backdrop = GObject.registerClass(
class Backdrop extends Clutter.Actor {
    _init(owner, index) {
        const {width, height} = Main.layoutManager.monitors[index];
        super._init({width, height, layout_manager: new Clutter.BinLayout()});
        this.index = index;
        this._owner = owner;
        // The outer effect keeps a small picture of the art and scales it up.
        this._small = new Clutter.Actor({
            x_expand: true, y_expand: true,
            x_align: Clutter.ActorAlign.START, y_align: Clutter.ActorAlign.START,
        });
        this._small.add_effect(new Clutter.DesaturateEffect({factor: 0}));
        this._art = new Clutter.Actor({background_color: new Cogl.Color()});
        this._small.add_child(this._art);
        this._mark = new St.Icon({
            gicon: Gio.FileIcon.new(owner.dir.get_child('mark-symbolic.svg')),
            style: 'color: white;',
            x_expand: true, y_expand: true,
            x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER,
        });
        this.add_child(this._small);
        this.add_child(this._mark);
        this.connect('resource-scale-changed', () => this.restyle());
        this.restyle();
    }

    // Cover a background of another shape without stretching the mark, as
    // Shell does with a zoomed picture. Its cards also have round corners.
    fit(actor) {
        const {width, height} = actor;
        if (!width || !height)
            return;
        const scale = Math.max(width / this.width, height / this.height);
        const [w, h] = [width / scale, height / scale];
        const [x, y] = [(this.width - w) / 2, (this.height - h) / 2];
        this.set_scale(scale, scale);
        // This runs during allocation, where a new position would start another.
        this.translation_x = -x * scale;
        this.translation_y = -y * scale;
        this.set_clip(x, y, w, h);
        this._crop = [w / this.height / 2, h / this.height / 2];
        this._corner = actor.content.rounded_clip_radius / scale / this.height;
        this._shape();
    }

    _shape() {
        this._effect.set_uniform_float('crop', 2, this._crop ?? [1, 1]);
        this._effect.set_uniform_float('corner', 1, [this._corner ?? 0]);
        this._art.queue_redraw();
    }

    restyle() {
        const {prefs, catalog, scene, code} = this._owner;
        if (scene !== this._scene) {
            this._scene = scene;
            this._art.clear_effects();
            this._effect = new (effectFor(scene, code))();
            this._art.add_effect(this._effect);
        }
        const {palette, rows} = catalog.scenes[scene];
        const chosen = prefs.get_string('palette');
        const own = catalog.palettes[palette];
        const colours = chosen === 'custom' ? prefs.get_strv('colors') : catalog.palettes[chosen] ?? own;
        ['A', 'B', 'C'].forEach((name, i) =>
            this._effect.set_uniform_float(name, 3, rgb(colours[i] ?? '') ?? rgb(own[i])));
        this._effect.set_uniform_float('shade', 1, [0.32]);
        const {width, height} = this;
        this._effect.set_uniform_float('aspect', 1, [width / height]);
        const share = Math.min(1, rows / (height * this.get_resource_scale()));
        const [w, h] = [Math.round(width * share), Math.round(height * share)];
        this._small.set_size(w, h);
        this._small.set_scale(width / w, height / h);
        this._art.set_size(w, h);
        this._effect.set_uniform_float('px', 1, [1 / (h * this.get_resource_scale())]);
        // The mark is 14 units tall inside a square of 24. Measure narrow and
        // portrait displays by their width.
        const tall = Math.min(height, width * 0.75) * prefs.get_double('mark-size');
        const {scaleFactor} = St.ThemeContext.get_for_stage(global.stage);
        this._mark.icon_size = Math.max(16, Math.round(tall * 24 / 14 / scaleFactor));
        this._mark.visible = prefs.get_boolean('show-mark');
        this._shape();
        this.step();
    }

    step() {
        this._effect.set_uniform_float('t', 1, [this._owner.time]);
        this._art.queue_redraw();
    }
});

export default class LiveWallpaper extends Extension {
    enable() {
        this.prefs = this.getSettings();
        this.time = START;
        this._views = new Set();
        this._injections = new InjectionManager();
        this._injections.overrideMethod(Background.BackgroundManager.prototype, '_createBackgroundActor', original => {
            const extension = this;
            return function () {
                const actor = original.call(this);
                extension._attach(this, actor);
                return actor;
            };
        });
        this._request = new Gio.Cancellable();
        this._power = new Map();
        St.Settings.get().connectObject('notify::enable-animations', () => this._sync(),
            'notify::reduced-motion', () => this._sync(), this);
        global.display.connectObject('restacked', () => this._sync(),
            'in-fullscreen-changed', () => this._sync(), this);
        global.display.connectObject('grab-op-end', () => this._sync(), this);
        global.window_manager.connectObject('size-changed', () => this._sync(), 'minimize', () => this._sync(),
            'unminimize', () => this._sync(), 'switch-workspace', () => this._sync(), this);
        Main.overview.connectObject('showing', () => this._sync(), 'hidden', () => this._sync(), this);
        this.prefs.connectObject('changed', (_, key) => {
            if (key === 'enabled' || key === 'scene') {
                this._update();
                return;
            }
            for (const view of this._views)
                view.restyle();
            this._sync();
        }, this);
        this._update();
    }

    _update() {
        this._load().catch(error => logError(error, 'Cannot show the live wallpaper'));
    }

    // Follow the power source from the first use on, without blocking Shell.
    _follow(name, path, key) {
        if (this._power.has(key))
            return;
        this._power.set(key, null);
        const request = this._request;
        Gio.DBusProxy.new_for_bus(Gio.BusType.SYSTEM, Gio.DBusProxyFlags.DO_NOT_AUTO_START, null,
            name, path, name, request, (_, result) => {
                try {
                    const proxy = Gio.DBusProxy.new_for_bus_finish(result);
                    if (request.is_cancelled())
                        return;
                    this._power.set(key, proxy);
                    proxy.connectObject('g-properties-changed', () => this._sync(),
                        'notify::g-name-owner', () => this._sync(), this);
                    this._sync();
                } catch (error) {
                    if (!request.is_cancelled())
                        logError(error, `Cannot read ${key}`);
                }
            });
    }

    // Read the shader before changing anything on screen. The wallpaper
    // picker draws its preview from the same files.
    async _load() {
        const request = this._request;
        const scene = this.prefs.get_string('scene');
        if (this.prefs.get_boolean('enabled')) {
            this._follow(UPOWER, '/org/freedesktop/UPower', 'OnBattery');
            this._follow(`${UPOWER}.PowerProfiles`, '/org/freedesktop/UPower/PowerProfiles', 'ActiveProfile');
        }
        if (this.prefs.get_boolean('enabled') && scene !== this.scene) {
            const live = this.dir.resolve_relative_path('../../../a5os/live');
            const names = ['scenes.conf', 'common.glsl', 'finish.glsl', `${scene}.glsl`];
            try {
                const files = await Promise.all(names.map(name => live.get_child(name).load_contents_async(request)));
                // A newer choice loads its own files.
                if (request.is_cancelled() || scene !== this.prefs.get_string('scene'))
                    return;
                const [common, finish, body] = files.slice(1).map(([bytes]) => new TextDecoder().decode(bytes));
                this.catalog = parse(files[0][0]);
                this.code = {common, finish, body};
                this.scene = scene;
            } catch (error) {
                if (!request.is_cancelled())
                    logError(error, `Cannot load the live wallpaper ${scene}`);
                return;
            }
        }
        this._rebuild();
    }

    // Add or remove the view on the backgrounds that already exist.
    _rebuild() {
        if (this._views.size && this.prefs.get_boolean('enabled')) {
            for (const view of this._views)
                view.restyle();
            this._sync();
            return;
        }
        for (const view of [...this._views])
            view.destroy();
        for (const manager of Main.layoutManager._bgManagers)
            this._attach(manager, manager.backgroundActor);
        this._sync();
    }

    // A child of the background follows it to the desktop, the overview and
    // every monitor. The lock screen keeps the picture and its own mark.
    _attach(manager, actor) {
        if (!this.scene || !this.prefs?.get_boolean('enabled') || manager._settingsSchema !== DESKTOP || Main.sessionMode.isLocked)
            return;
        const view = new Backdrop(this, manager._monitorIndex);
        actor.add_child(view);
        view.fit(actor);
        actor.connectObject('notify::size', () => view.fit(actor), view);
        actor.content.connectObject('notify::rounded-clip-radius', () => view.fit(actor), view);
        this._views.add(view);
        view.connect('destroy', () => {
            this._views?.delete(view);
            this._sync();
        });
        this._sync();
    }

    _covered(index) {
        if (Main.overview.visible)
            return false;
        if (global.display.get_monitor_in_fullscreen(index))
            return true;
        const monitor = Main.layoutManager.monitors[index];
        if (!monitor)
            return true;
        const frames = global.workspace_manager.get_active_workspace().list_windows()
            .filter(window => !window.minimized).map(window => window.get_frame_rect());
        return visibleShare(monitor, frames) < VISIBLE;
    }

    _moving() {
        const style = St.Settings.get();
        const power = key => this._power.get(key)?.get_cached_property(key)?.unpack();
        return this._views.size > 0 && this.prefs.get_double('speed') > 0 &&
            style.enable_animations && style.reduced_motion !== St.ReducedMotion.REDUCE &&
            power('ActiveProfile') !== 'power-saver' &&
            !(power('OnBattery') && this.prefs.get_boolean('pause-on-battery'));
    }

    // Without a visible view there is no timer at all.
    _sync() {
        if (!this._views)
            return;
        this._visible = this._moving() ? [...this._views].filter(view => !this._covered(view.index)) : [];
        if (!this._visible.length) {
            if (this._timer)
                GLib.source_remove(this._timer);
            this._timer = 0;
        } else if (!this._timer) {
            // Large numbers lose precision in the shader. Start over out of sight.
            if (this.time > 6000)
                this.time = START;
            this._last = GLib.get_monotonic_time();
            this._timer = GLib.timeout_add(GLib.PRIORITY_DEFAULT_IDLE, INTERVAL, () => {
                const now = GLib.get_monotonic_time();
                this.time += Math.min(0.1, (now - this._last) / 1e6) * this.prefs.get_double('speed') * 1.6;
                this._last = now;
                for (const view of this._visible) {
                    if (view.mapped)
                        view.step();
                }
                return GLib.SOURCE_CONTINUE;
            });
        }
    }

    disable() {
        this._injections.clear();
        this.prefs.disconnectObject(this);
        this._request.cancel();
        for (const proxy of this._power.values())
            proxy?.disconnectObject(this);
        St.Settings.get().disconnectObject(this);
        global.display.disconnectObject(this);
        global.window_manager.disconnectObject(this);
        Main.overview.disconnectObject(this);
        const views = [...this._views];
        this._views = null;
        if (this._timer)
            GLib.source_remove(this._timer);
        this._timer = 0;
        for (const view of views)
            view.destroy();
        this.catalog = this.code = this.scene = null;
        this._visible = this._injections = this._request = this._power = this.prefs = null;
    }
}
