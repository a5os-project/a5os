import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';
import {Extension, InjectionManager} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {ensureActorVisibleInScrollView} from 'resource:///org/gnome/shell/misc/animationUtils.js';
import {QuickToggle} from 'resource:///org/gnome/shell/ui/quickSettings.js';

import {addMixer, addPlayers, syncWhenOpen} from './audio.js';

const CENTER = Clutter.ActorAlign.CENTER;

function label(text, styleClass) {
    return new St.Label({text, style_class: styleClass, y_align: CENTER});
}

function applyTheme(box, owner) {
    const settings = St.Settings.get();
    function sync() {
        box.remove_style_class_name('cc-dark');
        box.remove_style_class_name('cc-light');
        if (!settings.high_contrast)
            box.add_style_class_name(Main.getStyleVariant() === 'light' ? 'cc-light' : 'cc-dark');
    }
    settings.connectObject('notify::high-contrast', sync, 'notify::color-scheme', sync,
        'notify::shell-color-scheme', sync, owner);
    sync();
}

function action(title, icon, callback) {
    const row = new St.BoxLayout({style_class: 'cc-action', x_align: CENTER});
    row.add_child(new St.Icon({icon_name: icon, icon_size: 16}));
    row.add_child(label(title, 'cc-caption'));
    const button = new St.Button({
        style_class: 'button flat cc-button', child: row,
        accessible_name: title, can_focus: true, x_expand: true,
    });
    button.connect('clicked', callback);
    return button;
}

function permission(settings, device, title, icon) {
    const key = `disable-${device}`;
    const button = new QuickToggle({title, accessible_name: `Block ${device}`});
    button.add_style_class_name('cc-permission');
    function sync() {
        const blocked = settings.get_boolean(key);
        button.checked = blocked;
        button.icon_name = blocked ? `${device}-disabled-symbolic` : icon;
        button.subtitle = blocked ? 'Blocked' : 'Allowed';
        button.reactive = button.can_focus = settings.is_writable(key);
    }
    settings.connectObject(`changed::${key}`, sync, `writable-changed::${key}`, sync, button);
    button.connect('clicked', () => settings.set_boolean(key, !settings.get_boolean(key)));
    sync();
    return button;
}

function fitControls(menu, scroll) {
    // The grid's overlay animates its height every frame. Hide the
    // extra controls once per submenu transition, outside allocation.
    const sync = () => {
        scroll.visible = !menu._overlay.get_children().some(a => a.visible);
    };
    const watch = actor => actor.connectObject('notify::visible', sync, scroll);
    sync();
    menu._overlay.get_children().forEach(watch);
    menu._overlay.connectObject('child-added', (_, actor) => watch(actor), scroll);
    // Device hotplug can resize the grid while the menu is open.
    // Wait until Shell finishes allocating it before resizing the list.
    let pending = 0;
    const fit = () => {
        if (!scroll.mapped || pending)
            return;
        pending = GLib.idle_add_once(GLib.PRIORITY_DEFAULT_IDLE, () => {
            pending = 0;
            const area = Main.layoutManager.getWorkAreaForMonitor(Main.layoutManager.primaryIndex);
            const scale = St.ThemeContext.get_for_stage(global.stage).scale_factor;
            const available = (area.height - menu._grid.height) / scale - 64;
            scroll.style = `max-height: ${Math.max(1, Math.floor(available))}px;`;
        });
    };
    menu._grid.connectObject('notify::height', fit, scroll);
    global.display.connectObject('workareas-changed', fit, scroll);
    function cancel() {
        if (pending)
            GLib.Source.remove(pending);
        pending = 0;
    }
    scroll.connect('destroy', cancel);
    scroll.connect('notify::mapped', () => {
        if (!scroll.mapped) {
            cancel();
            global.stage.disconnectObject(scroll);
            return;
        }
        fit();
        global.stage.connectObject('notify::key-focus', () => {
            const focus = global.stage.key_focus;
            if (focus && scroll.child.contains(focus))
                ensureActorVisibleInScrollView(scroll, focus);
        }, scroll);
    });
    menu.connectObject('open-state-changed', (_menu, open) => {
        if (open)
            scroll.vadjustment.value = 0;
    }, scroll);
}

export default class Controls extends Extension {
    enable() {
        const panel = Main.panel.statusArea.quickSettings;
        this._menu = panel?.menu;
        this._actors = [];
        if (!this._menu?._grid)
            return;

        // Shell loads network and Bluetooth asynchronously before building the grid.
        if (panel._system) {
            this._attach(panel);
        } else {
            this._menu._grid.connectObject('child-added', () => {
                if (panel._system) {
                    this._menu._grid.disconnectObject(this);
                    this._attach(panel);
                }
            }, this);
        }
    }

    _own(actor) {
        this._actors.push(actor);
        return actor;
    }

    _attach(panel) {
        try {
            const menu = this._menu;
            const system = panel._system.quickSettingsItems[0];
            // Both pointer and keyboard activation open this same submenu.
            // Keep GNOME's controls available if the A5OS dialog cannot open.
            this._injections = new InjectionManager();
            if (system.menu) {
                this._injections.overrideMethod(system.menu, 'open', original => function (...args) {
                    const power = Main.extensionManager.lookup('power@a5os')?.stateObj;
                    if (power?.open && menu.isOpen && !Main.sessionMode.isLocked) {
                        menu.close();
                        try {
                            if (power.open())
                                return;
                        } catch (error) {
                            logError(error, 'Could not open A5OS power controls');
                        }
                        menu.open();
                    }
                    return original.apply(this, args);
                });
            }
            const title = this._own(label('Control Center', 'cc-title'));
            title.x_expand = true;
            system.child.insert_child_at_index(title, 0);
            const monitor = this._own(new St.Button({
                style_class: 'icon-button', can_focus: true,
                accessible_name: 'System Monitor',
                child: new St.Icon({icon_name: 'utilities-system-monitor-symbolic', icon_size: 16}),
            }));
            monitor.connect('clicked', () => {
                menu.close();
                Main.overview.hide();
                try {
                    Gio.Subprocess.new(['/usr/bin/a5os-monitor'], Gio.SubprocessFlags.NONE);
                } catch (error) {
                    Main.notifyError('Could not open System Monitor', error.message);
                }
            });
            system.child.insert_child_at_index(monitor, 1);
            menu.box.add_style_class_name('a5os-controls');
            applyTheme(menu.box, title);

            for (const indicator of [panel._volumeOutput, panel._volumeInput, panel._brightness]) {
                const item = indicator?.quickSettingsItems[0];
                if (!item?.slider)
                    continue;
                const value = this._own(label('', 'cc-level'));
                item.child.insert_child_at_index(value, 2);
                const sync = syncWhenOpen(menu, value, () => {
                    value.text = `${Math.round(item.slider.value * 100)}%`;
                });
                item.slider.connectObject('notify::value', sync, value);
                sync();
            }

            const content = new St.BoxLayout({
                style_class: 'cc-content', orientation: Clutter.Orientation.VERTICAL,
            });
            const scroll = this._own(new St.ScrollView({
                child: content, style_class: 'cc-scroll',
                overlay_scrollbars: true, hscrollbar_policy: St.PolicyType.NEVER,
            }));
            fitControls(menu, scroll);
            menu.box.add_child(scroll);

            // Keep privacy and Settings in the same place as streams and players come and go.
            const settings = new Gio.Settings({schema_id: 'org.gnome.desktop.privacy'});
            const access = new St.BoxLayout({style_class: 'cc-access'});
            access.add_child(permission(settings, 'microphone', 'Microphone', 'audio-input-microphone-symbolic'));
            access.add_child(permission(settings, 'camera', 'Camera', 'camera-web-symbolic'));
            content.add_child(access);

            const links = new St.BoxLayout({style_class: 'cc-links'});
            for (const [name, icon, route] of [
                ['Network', 'network-wireless-symbolic', 'network'],
                ['Displays', 'video-display-symbolic', 'display'],
                ['Sound', 'audio-speakers-symbolic', 'sound'],
                ['Privacy', 'preferences-system-privacy-symbolic', 'privacy'],
            ])
                links.add_child(action(name, icon, () => this._settings(route)));
            content.add_child(links);

            const source = Main.panel.statusArea.dateMenu?._messageList?._messageView?._mediaSource;
            if (source) {
                const players = new St.BoxLayout({
                    style_class: 'cc-players', orientation: Clutter.Orientation.VERTICAL,
                });
                content.add_child(players);
                addPlayers(players, source, menu);
            }
            const mixer = new St.BoxLayout({
                style_class: 'cc-mixer', orientation: Clutter.Orientation.VERTICAL,
            });
            content.add_child(mixer);
            mixer.add_child(label('App volume', 'cc-heading'));
            addMixer(mixer, menu);
        } catch (error) {
            this.disable();
            logError(error, 'A5OS Control Center could not attach');
        }
    }

    _settings(route) {
        if (!Main.sessionMode.allowSettings)
            return;
        this._menu.close();
        Main.overview.hide();
        try {
            Gio.Subprocess.new(['/usr/bin/a5os-settings', route], Gio.SubprocessFlags.NONE);
        } catch (error) {
            Main.notifyError('Could not open Settings', error.message);
        }
    }

    disable() {
        this._injections?.clear();
        this._injections = null;
        this._menu?._grid?.disconnectObject(this);
        for (const style of ['a5os-controls', 'cc-dark', 'cc-light'])
            this._menu?.box.remove_style_class_name(style);
        for (const actor of this._actors)
            actor.destroy();
        this._actors = [];
        this._menu = null;
    }
}
