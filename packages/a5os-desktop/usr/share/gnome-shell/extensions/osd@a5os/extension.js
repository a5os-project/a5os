import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import Meta from 'gi://Meta';
import Pango from 'gi://Pango';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension, InjectionManager} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {getMixerControl} from 'resource:///org/gnome/shell/ui/status/volume.js';

function titleFor(icon) {
    if (icon?.startsWith('audio-volume-'))
        return 'Volume';
    if (icon?.startsWith('microphone-sensitivity-'))
        return 'Microphone';
    if (icon === 'display-brightness-symbolic')
        return 'Brightness';
    if (icon === 'keyboard-brightness-symbolic')
        return 'Keyboard brightness';
    return null;
}

function adjustBrightness(scale, delta) {
    // The global scale keeps the relative levels of individual displays
    // and emits GNOME's own per-monitor OSD once for each change.
    if (scale)
        scale.value = Math.clamp(scale.value + delta, 0, 1);
}

function switchOutput(mixer) {
    // Stay on active sinks. Don't change card profiles, volume or mute state.
    const sinks = mixer.get_sinks().filter(s =>
        !s.get_ports().length || mixer.lookup_device_from_stream(s)?.port_available);
    const current = mixer.get_default_sink();
    const next = sinks[sinks.indexOf(current) + 1] ?? sinks[0];
    if (!next || (next !== current && !mixer.set_default_sink(next))) {
        Main.osdWindowManager.showAll(Gio.Icon.new_for_string('action-unavailable-symbolic'),
            'Audio output unavailable');
        return;
    }

    const level = next.is_muted ? 0 : next.volume / mixer.get_vol_max_norm();
    const state = level === 0 ? 'muted' : level > 1 ? 'overamplified' :
        level > 2 / 3 ? 'high' : level > 1 / 3 ? 'medium' : 'low';
    const icon = Gio.Icon.new_for_string(`audio-volume-${state}-symbolic`);
    Main.osdWindowManager.showAll(icon, next.description, level, level > 1
        ? mixer.get_vol_max_amplified() / mixer.get_vol_max_norm() : 1);
}

function applyTheme(box) {
    const contrast = St.Settings.get().high_contrast;
    const light = Main.getStyleVariant() === 'light';
    for (const [style, active] of [['osd-light', light], ['osd-dark', !light]]) {
        if (active && !contrast)
            box.add_style_class_name(style);
        else
            box.remove_style_class_name(style);
    }
}

export default class Overlays extends Extension {
    enable() {
        const settings = this.getSettings();
        this._brightness = Main.brightnessManager;
        this._mixer = getMixerControl();
        Main.wm.addKeybinding('a5os-switch-output', settings,
            Meta.KeyBindingFlags.IGNORE_AUTOREPEAT, Shell.ActionMode.NORMAL,
            () => switchOutput(this._mixer));
        Main.wm.addKeybinding('a5os-brightness-up-precise', settings,
            Meta.KeyBindingFlags.NONE, Shell.ActionMode.NORMAL,
            () => adjustBrightness(this._brightness.globalScale, 0.01));
        Main.wm.addKeybinding('a5os-brightness-down-precise', settings,
            Meta.KeyBindingFlags.NONE, Shell.ActionMode.NORMAL,
            () => adjustBrightness(this._brightness.globalScale, -0.01));

        this._windows = new Map();
        this._injections = new InjectionManager();
        const manager = Main.osdWindowManager;
        // GNOME 51 routes both showAll and monitor-specific requests here.
        // Shell still controls placement, fades, stacking and the hide timer.
        this._injections.overrideMethod(manager, '_showOsdWindow', original =>
            (index, icon, label, level, maxLevel) => {
                const window = manager._osdWindows[index];
                const name = icon?.get_names?.()[0];
                const title = titleFor(name);
                const muted = name?.endsWith('-muted-symbolic');
                if (title && (muted || Number.isFinite(level))) {
                    label = this._decorate(window, index, title, label, muted, level);
                    // A key during Shell's fade-out must also cancel its pending reset.
                    if (window.visible && !window._hideTimeoutId) {
                        window.remove_transition('opacity');
                        window.opacity = 255;
                    }
                } else {
                    this._restore(window);
                }
                original.call(manager, index, icon, label, level, maxLevel);
            });
    }

    _createReading(window) {
        const box = window._hbox;
        const value = new St.Label({
            style_class: 'a5os-reading',
            y_align: Clutter.ActorAlign.CENTER,
        });
        const attributes = new Pango.AttrList();
        attributes.insert(Pango.attr_font_features_new('tnum'));
        value.clutter_text.set_attributes(attributes);
        const ellipsize = window._label.clutter_text.ellipsize;
        window._label.clutter_text.ellipsize = Pango.EllipsizeMode.MIDDLE;
        box.add_child(value);
        box.add_style_class_name('a5os-osd');
        const sync = () => applyTheme(box);
        St.Settings.get().connectObject('notify::high-contrast', sync,
            'notify::color-scheme', sync, 'notify::shell-color-scheme', sync, value);
        sync();

        const destroy = window.connect('destroy', () => {
            this._injections.restoreMethod(window, 'setLevel');
            this._windows.delete(window);
        });
        const item = {value, ellipsize, destroy};
        // Shell normally eases each new target over 100 ms. Set the native
        // bar directly so repeats and reversals match the number in this frame.
        window._level.remove_transition('value');
        this._injections.overrideMethod(window, 'setLevel', original => level => {
            if (level == null) {
                original.call(window, level);
                return;
            }
            window._level.visible = !item.muted;
            window._level.value = level;
        });
        this._windows.set(window, item);
        return item;
    }

    _decorate(window, index, title, label, muted, level) {
        const item = this._windows.get(window) ?? this._createReading(window);
        const scale = St.ThemeContext.get_for_stage(global.stage).scale_factor;
        const compact = Main.layoutManager.monitors[index].width < 520 * scale;
        // Key repeats usually change just the level. Avoid calling into St
        // for either class until the monitor geometry or mute state changes.
        if (item.compact !== compact) {
            item.compact = compact;
            if (compact)
                window._hbox.add_style_class_name('osd-compact');
            else
                window._hbox.remove_style_class_name('osd-compact');
        }
        if (item.muted !== muted) {
            item.muted = muted;
            if (muted)
                window._hbox.add_style_class_name('osd-muted');
            else
                window._hbox.remove_style_class_name('osd-muted');
        }
        item.label = label;
        item.level = level;
        const device = label?.trim().replace(/\s+/g, ' ') || title;
        const text = muted ? 'Muted' : `${Math.round(level * 100)}%`;
        const subject = device === title ? title : `${title}, ${device}`;
        const accessibleName = `${subject}, ${text}`;
        if (item.value.accessible_name !== accessibleName) {
            item.value.text = text;
            item.value.accessible_name = accessibleName;
        }
        return device;
    }

    _restore(window) {
        const item = this._windows.get(window);
        if (!item)
            return;
        window.disconnect(item.destroy);
        this._windows.delete(window);
        this._injections.restoreMethod(window, 'setLevel');
        window._label.clutter_text.ellipsize = item.ellipsize;
        item.value.destroy();
        for (const style of ['a5os-osd', 'osd-light', 'osd-dark', 'osd-muted', 'osd-compact'])
            window._hbox.remove_style_class_name(style);
        if (window.visible) {
            window._level.visible = item.level != null;
            window.setLabel(item.label);
        }
    }

    disable() {
        for (const window of this._windows.keys())
            this._restore(window);
        this._injections.clear();
        Main.wm.removeKeybinding('a5os-switch-output');
        Main.wm.removeKeybinding('a5os-brightness-up-precise');
        Main.wm.removeKeybinding('a5os-brightness-down-precise');
        this._brightness = null;
        this._mixer = null;
    }
}
