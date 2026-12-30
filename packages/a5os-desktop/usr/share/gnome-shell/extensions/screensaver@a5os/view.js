import Atk from 'gi://Atk';
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {CheckBox} from 'resource:///org/gnome/shell/ui/checkBox.js';
import {ModalDialog} from 'resource:///org/gnome/shell/ui/modalDialog.js';
import {scenes} from './scenes.js';

const labels = {raid: 'Raid', outpost: 'Outpost', arena: 'Arena'};

export function canvas(prefs, width, height) {
    // Limit the backing store even on large or high-density monitors.
    const scale = Math.max(1, width / 1280, height / 900);
    const area = new St.DrawingArea({width: Math.round(width / scale), height: Math.round(height / scale)});
    area.set_scale(width / area.width, height / area.height);
    let start;
    let timer = 0;
    let draw;
    let cache;
    function select() {
        cache = {};
        draw = scenes[prefs.get_string('scene')];
        start = GLib.get_monotonic_time();
        area.queue_repaint();
    }
    prefs.connectObject('changed::scene', select, area);
    select();
    area.connect('repaint', () => {
        const cr = area.get_context();
        try {
            const [w, h] = area.get_surface_size();
            draw(cr, w, h, (GLib.get_monotonic_time() - start) / 1e6, cache);
        } finally {
            cr.$dispose();
        }
    });
    const settings = St.Settings.get();
    const desktop = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
    function sync() {
        if (timer)
            GLib.Source.remove(timer);
        timer = 0;
        if (area.mapped && desktop.get_boolean('enable-animations') &&
            settings.reduced_motion !== St.ReducedMotion.REDUCE) {
            // Shell also suppresses transitions on software renderers. In
            // that case keep the artwork moving at a lower frame rate.
            timer = GLib.timeout_add(GLib.PRIORITY_LOW, settings.enable_animations ? 42 : 84, () => {
                area.queue_repaint();
                return GLib.SOURCE_CONTINUE;
            });
        }
    }
    desktop.connectObject('changed::enable-animations', sync, area);
    settings.connectObject('notify::enable-animations', sync, 'notify::reduced-motion', sync, area);
    area.connect('notify::mapped', sync);
    area.connect('destroy', () => {
        if (timer)
            GLib.Source.remove(timer);
    });
    return area;
}

export function chooser(prefs, delay, start) {
    const dialog = new ModalDialog({
        styleClass: 'a5os-screensavers', shouldFadeIn: false, shouldFadeOut: false,
    });
    if (!St.Settings.get().high_contrast)
        dialog.dialogLayout.add_style_class_name(`saver-${Main.getStyleVariant()}`);
    const title = new St.Label({text: 'Screensavers', style_class: 'saver-title'});
    dialog.label_actor = title;
    const content = dialog.contentLayout;
    content.add_child(title);
    const {width, height} = Main.layoutManager.currentMonitor;
    const scale = St.ThemeContext.get_for_stage(global.stage).scale_factor;
    const w = Math.min(520 * scale, width - 64 * scale);
    content.add_child(canvas(prefs, w, Math.max(64, Math.min(Math.round(w * 9 / 16),
        height - 315 * scale))));
    const row = new St.Widget({
        layout_manager: new Clutter.BoxLayout({homogeneous: true, spacing: 6 * scale}),
    });
    content.add_child(row);
    for (const id of Object.keys(scenes)) {
        const button = new St.Button({
            label: labels[id], style_class: 'button saver-scene',
            accessible_role: Atk.Role.RADIO_BUTTON, can_focus: true, x_expand: true,
        });
        row.add_child(button);
        const sync = () => button.checked = prefs.get_string('scene') === id;
        prefs.connectObject('changed::scene', sync, button);
        sync();
        button.connect('clicked', () => prefs.set_string('scene', id));
    }
    const duration = delay % 60 ? `${delay} second${delay === 1 ? '' : 's'}` :
        delay === 60 ? '1 minute' : `${delay / 60} minutes`;
    const auto = new CheckBox(delay ? `Start after ${duration} of inactivity` :
        'Automatic start needs screen blanking');
    auto.checked = prefs.get_boolean('automatic') && delay > 0;
    auto.reactive = auto.can_focus = delay > 0 && prefs.is_writable('automatic');
    auto.connect('clicked', () => prefs.set_boolean('automatic', auto.checked));
    content.add_child(auto);
    content.add_child(new St.Label({text: 'Screensavers leave lock settings unchanged.',
        style_class: 'saver-note'}));
    dialog.addButton({label: 'Close', key: Clutter.KEY_Escape, action: () => dialog.close()});
    dialog.addButton({label: 'Start Now', default: true, action: () => {
        dialog.close();
        start();
    }});
    const keys = new Clutter.KeyController();
    keys.connect('key-press', () => {
        const [, key] = keys.get_key();
        if (key !== Clutter.KEY_Left && key !== Clutter.KEY_Right)
            return Clutter.EVENT_PROPAGATE;
        const names = Object.keys(scenes);
        const index = names.indexOf(prefs.get_string('scene'));
        const delta = key === Clutter.KEY_Left ? -1 : 1;
        prefs.set_string('scene', names[(index + delta + names.length) % names.length]);
        return Clutter.EVENT_STOP;
    });
    dialog.add_action_full('saver-navigation', Clutter.EventPhase.CAPTURE, keys);
    return dialog;
}
