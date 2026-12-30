import Atk from 'gi://Atk';
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension, InjectionManager} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {ensureActorVisibleInScrollView} from 'resource:///org/gnome/shell/misc/animationUtils.js';
import {Switch} from 'resource:///org/gnome/shell/ui/popupMenu.js';
import {QuickMenuToggle, QuickToggle} from 'resource:///org/gnome/shell/ui/quickSettings.js';

import {keepAwake} from './awake.js';
import {addMixer, addPlayers, onOpen, syncWhenOpen} from './audio.js';
import {addClipboard, ClipboardHistory} from './clipboard.js';

const CENTER = Clutter.ActorAlign.CENTER;

function label(text, styleClass) {
    return new St.Label({text, style_class: styleClass, y_align: CENTER});
}

function applyTheme(box, owner) {
    const settings = St.Settings.get();
    function sync() {
        const classes = box.style_class.split(/\s+/)
            .filter(name => name !== 'cc-dark' && name !== 'cc-light');
        if (!settings.high_contrast)
            classes.push(Main.getStyleVariant() === 'light' ? 'cc-light' : 'cc-dark');
        box.style_class = classes.join(' ');
    }
    settings.connectObject('notify::high-contrast', sync, 'notify::color-scheme', sync,
        'notify::shell-color-scheme', sync, owner);
    sync();
}

function action(title, icon, callback) {
    const row = new St.BoxLayout({
        style_class: 'cc-action', orientation: Clutter.Orientation.VERTICAL, x_align: CENTER,
    });
    row.add_child(new St.Icon({icon_name: icon, icon_size: 18}));
    row.add_child(label(title, 'cc-caption'));
    const button = new St.Button({
        style_class: 'button flat cc-shortcut', child: row,
        accessible_name: title, can_focus: true, x_expand: true,
    });
    button.connect('clicked', callback);
    return button;
}

function tool(title, icon, toggle = false) {
    return new St.Button({
        style_class: 'icon-button flat cc-tool', can_focus: true,
        accessible_name: title, toggle_mode: toggle,
        accessible_role: toggle ? Atk.Role.TOGGLE_BUTTON : Atk.Role.PUSH_BUTTON,
        child: new St.Icon({icon_name: icon, icon_size: 17}),
    });
}

// Retain the native actors and their bindings, including hotplug changes.
function omit(item, owner, restore = null) {
    if (!item)
        return;
    const visible = item.visible;
    item.hide();
    item.connectObject('notify::visible', () => {
        if (item.visible)
            item.hide();
    }, owner);
    owner.connect('destroy', () => {
        item.disconnectObject(owner);
        item.visible = restore ? restore() : visible;
    });
}

function switchFor(button) {
    const indicator = new Switch(button.checked);
    // The full row owns activation, focus and the accessible toggle state.
    indicator.reactive = false;
    button.child.add_child(indicator);
    button.connectObject('notify::checked', () => {
        indicator.state = button.checked;
    }, indicator);
    return indicator;
}

function darkSwitch(button) {
    const indicator = switchFor(button);
    // Shell 51's toggle freezes a full-stage capture before fading it out.
    // Keep the native button and setting binding.
    if (button._toggleMode && button._settings) {
        const hooks = new InjectionManager();
        hooks.overrideMethod(button, '_toggleMode', () => function () {
            this._settings.set_string('color-scheme', this.checked ? 'default' : 'prefer-dark');
        });
        indicator.connect('destroy', () => hooks.clear());
    }
    return indicator;
}

// Use one line per device. Keep Shell's native toggle, menu arrow, keyboard
// navigation and translated labels. Restore the original layout on disable.
function deviceList(grid, owner) {
    const layout = grid.layout_manager;
    const columns = layout.n_columns;
    layout.n_columns = 1;
    const restore = new Map();
    function add(item) {
        const toggle = item instanceof QuickMenuToggle ? item.child.get_first_child() : item;
        if (!(toggle instanceof QuickToggle) || !toggle._title || restore.has(item))
            return;
        const text = toggle._title.get_parent();
        const {orientation, x_align: align} = text;
        const subtitle = toggle._subtitle;
        const subtitleAlign = subtitle.x_align;
        text.orientation = Clutter.Orientation.HORIZONTAL;
        text.x_align = Clutter.ActorAlign.FILL;
        subtitle.x_align = Clutter.ActorAlign.END;
        text.add_style_class_name('cc-device');
        let state = null;
        if (item instanceof QuickMenuToggle) {
            state = label('', 'quick-toggle-subtitle');
            text.add_child(state);
            const sync = () => {
                state.visible = !toggle.subtitle;
                state.text = toggle.checked ? 'On' : 'Off';
            };
            toggle.connectObject('notify::subtitle', sync, 'notify::checked', sync, state);
            sync();
        }
        // Hot-unplug can dispose a toggle's children before the grid
        // announces its removal. Only restore rows that are being moved.
        const destroyed = text.connect('destroy', () => restore.delete(item));
        restore.set(item, () => {
            text.disconnect(destroyed);
            state?.destroy();
            text.orientation = orientation;
            text.x_align = align;
            subtitle.x_align = subtitleAlign;
            text.remove_style_class_name('cc-device');
        });
    }
    grid.get_children().forEach(add);
    grid.connectObject('child-added', (_, item) => add(item),
        'child-removed', (_, item) => {
            restore.get(item)?.();
            restore.delete(item);
        }, owner);
    owner.connect('destroy', () => {
        grid.disconnectObject(owner);
        layout.n_columns = columns;
        for (const reset of restore.values())
            reset();
    });
}

// Shell hides its profile chooser on two-mode machines. Keep explicit
// choices available there too, using Shell's live list and authorization.
function powerMode(toggle, owner) {
    if (!toggle?._profileItems)
        return;
    const sync = () => {
        if (toggle._profileItems.size === 2 && !toggle.menuEnabled)
            toggle.menuEnabled = true;
    };
    toggle.connectObject('notify::menu-enabled', sync, owner);
    toggle.menu.box.add_style_class_name('cc-power-menu');
    sync();
    owner.connect('destroy', () => {
        toggle.disconnectObject(owner);
        toggle.menu.box.remove_style_class_name('cc-power-menu');
        toggle.menuEnabled = toggle._profileItems.size > 2;
    });
}

function fitControls(menu, scroll, surface) {
    const theme = St.ThemeContext.get_for_stage(global.stage);
    const resize = () => {
        const area = Main.layoutManager.getWorkAreaForMonitor(Main.layoutManager.primaryIndex);
        if (area.width / theme.scale_factor < 440)
            surface.add_style_class_name('cc-compact');
        else
            surface.remove_style_class_name('cc-compact');
    };
    resize();
    global.display.connectObject('workareas-changed', resize, scroll);
    theme.connectObject('notify::scale-factor', resize, scroll);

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
            // Split menus include our full-width row in the grid allocation.
            const extra = scroll.get_parent() === menu._grid ? scroll.height : 0;
            const available = (area.height - menu._grid.height + extra) / scale - 64;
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
    function scrollToTop() {
        // Initial focus can start a scroll using the previous page's height.
        scroll.vadjustment.remove_transition('value');
        scroll.vadjustment.value = 0;
    }
    onOpen(menu, scroll, scrollToTop);
    return scrollToTop;
}

export default class Controls extends Extension {
    enable() {
        const settings = this.getSettings('org.a5os.controls');
        this._history = new ClipboardHistory(settings);
        Main.wm.addKeybinding('a5os-open-clipboard', settings, Meta.KeyBindingFlags.IGNORE_AUTOREPEAT,
            Shell.ActionMode.NORMAL, () => this._openClipboard?.());
        const panel = Main.panel.statusArea.quickSettings;
        // Panel extensions can replace the menu and move its items synchronously.
        // Release the old actors before destruction, then bind after the move.
        panel.connectObject('menu-set', () => {
            this._detach();
            this._pending = GLib.idle_add_once(GLib.PRIORITY_DEFAULT_IDLE, () => {
                this._pending = 0;
                this._bind(panel);
            });
        }, this);
        this._bind(panel);
    }

    _bind(panel) {
        this._menu = panel.menu;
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
            // On desktops Shell uses a shutdown glyph even though this opens
            // Quick Settings. Let the native battery binding win on laptops.
            const status = panel._system._indicator;
            const syncIcon = () => {
                if (!system.powerToggle.visible && status.icon_name === 'system-shutdown-symbolic')
                    status.icon_name = 'preferences-system-symbolic';
            };
            status.connectObject('notify::icon-name', syncIcon, this);
            syncIcon();
            this._restoreIcon = () => {
                status.disconnectObject(this);
                if (status.icon_name === 'preferences-system-symbolic')
                    status.icon_name = 'system-shutdown-symbolic';
            };
            // Shell binds visibility to session policy. Keep those bindings live
            // off the row so disable restores the current state of each button.
            const actions = new Set(['ScreenshotItem', 'SettingsItem', 'LockItem', 'ShutdownItem']);
            const row = system.child;
            const children = row.get_children();
            this._restoreHeader = () => {
                children.forEach((child, index) => {
                    if (actions.has(child.constructor.name) && !child.get_parent())
                        row.insert_child_at_index(child, index);
                });
            };
            for (const child of children) {
                if (actions.has(child.constructor.name))
                    row.remove_child(child);
            }
            // On laptops keep the native battery readout at the start of
            // the row. The Settings glyph remains available on every device.
            const settings = this._own(tool('Open Settings', 'preferences-system-symbolic'));
            const more = this._own(tool('Settings shortcuts', 'view-more-horizontal-symbolic', true));
            const caption = new St.BoxLayout({style_class: 'cc-settings'});
            const icon = settings.child;
            settings.set_child(null);
            caption.add_child(icon);
            const name = label('Settings', 'cc-caption');
            caption.add_child(name);
            settings.set_child(caption);
            const syncCaption = () => {
                name.visible = !system.powerToggle.visible;
            };
            system.powerToggle.connectObject('notify::visible', syncCaption, settings);
            syncCaption();
            settings.connect('clicked', () => this._settings(''));
            row.insert_child_above(settings, system.powerToggle);
            row.insert_child_above(more, settings);
            const quiet = this._own(tool('Do Not Disturb', 'notifications-disabled-symbolic', true));
            const clipboard = this._own(tool('Clipboard history', 'edit-paste-symbolic', true));
            const monitor = this._own(tool('System Monitor', 'utilities-system-monitor-symbolic'));
            const notifications = new Gio.Settings({schema_id: 'org.gnome.desktop.notifications'});
            notifications.bind('show-banners', quiet, 'checked', Gio.SettingsBindFlags.INVERT_BOOLEAN);
            const syncQuiet = () => {
                quiet.child.icon_name = quiet.checked
                    ? 'notifications-disabled-symbolic' : 'preferences-system-notifications-symbolic';
            };
            quiet.connect('notify::checked', syncQuiet);
            syncQuiet();
            row.add_child(quiet);
            row.add_child(clipboard);
            monitor.connect('clicked', () => {
                menu.close();
                Main.overview.hide();
                try {
                    Gio.Subprocess.new(['/usr/bin/a5os-monitor'], Gio.SubprocessFlags.NONE);
                } catch (error) {
                    Main.notifyError('Could not open System Monitor', error.message);
                }
            });
            row.add_child(monitor);
            // Quick Settings Audio Panel uses a full-screen box containing
            // multiple popups. Only the main grid is a menu surface there.
            const split = menu._grid.has_style_class_name('popup-menu-content');
            this._surface = split ? menu._grid : menu.box;
            this._surface.add_style_class_name('a5os-controls');
            applyTheme(this._surface, settings);
            omit(panel._doNotDisturb?.quickSettingsItems[0], settings);
            omit(panel._nightLight?.quickSettingsItems[0], settings,
                () => global.backend.get_monitor_manager().night_light_supported);
            deviceList(menu._grid, settings);
            const dark = panel._darkMode?.quickSettingsItems[0];
            if (dark)
                this._own(darkSwitch(dark));
            powerMode(panel._powerProfiles?.quickSettingsItems[0], settings);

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
            const pages = new St.BoxLayout({orientation: Clutter.Orientation.VERTICAL});
            pages.add_child(content);
            const scroll = this._own(new St.ScrollView({
                child: pages, style_class: 'cc-scroll',
                overlay_scrollbars: false, hscrollbar_policy: St.PolicyType.NEVER,
            }));
            const scrollToTop = fitControls(menu, scroll, this._surface);
            if (split)
                menu.addItem(scroll, 2);
            else
                menu.box.add_child(scroll);
            const awake = keepAwake();
            switchFor(awake);
            content.add_child(awake);
            const links = new St.BoxLayout({style_class: 'cc-links', visible: false});
            links.layout_manager.homogeneous = true;
            pages.add_child(links);
            const history = addClipboard(this._history, menu, pages, () => {
                show(content);
                clipboard.grab_key_focus();
            });

            // Animate the incoming page only. Keep Shell in charge of the
            // popup transition and never animate height or slider updates.
            function show(page) {
                if (page.visible)
                    return;
                for (const child of pages) {
                    child.remove_transition('opacity');
                    child.remove_transition('translation-y');
                    child.visible = child === page;
                }
                clipboard.checked = page === history;
                more.checked = page === links;
                scrollToTop();
                page.opacity = 255;
                page.translation_y = 0;
                if (menu.isOpen && St.Settings.get().enable_animations) {
                    page.opacity = 80;
                    page.translation_y = 5;
                    page.ease({
                        opacity: 255, translation_y: 0, duration: 140,
                        mode: Clutter.AnimationMode.EASE_OUT_QUAD,
                    });
                }
            }
            clipboard.connect('clicked', () => show(clipboard.checked ? history : content));
            this._openClipboard = () => {
                if (!menu.isOpen)
                    Main.panel.toggleQuickSettings();
                if (menu.isOpen)
                    show(history);
            };
            more.connect('clicked', () => {
                show(more.checked ? links : content);
                if (links.visible)
                    links.get_first_child().grab_key_focus();
                else
                    more.grab_key_focus();
            });
            menu.actor.connectObject('hide', () => show(content), pages);
            for (const [name, icon, route] of [
                ['Network', 'network-wireless-symbolic', 'network'],
                ['Displays', 'video-display-symbolic', 'display'],
                ['Sound', 'audio-speakers-symbolic', 'sound'],
                ['Privacy', 'preferences-system-privacy-symbolic', 'privacy'],
            ])
                links.add_child(action(name, icon, () => this._settings(route)));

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
        Main.wm.removeKeybinding('a5os-open-clipboard');
        Main.panel.statusArea.quickSettings.disconnectObject(this);
        this._detach();
        this._history?.destroy();
        this._history = null;
    }

    _detach() {
        this._openClipboard = null;
        if (this._pending)
            GLib.Source.remove(this._pending);
        this._pending = 0;
        this._menu?._grid?.disconnectObject(this);
        for (const style of ['a5os-controls', 'cc-dark', 'cc-light', 'cc-compact'])
            this._surface?.remove_style_class_name(style);
        this._surface = null;
        for (const actor of this._actors)
            actor.destroy();
        this._restoreIcon?.();
        this._restoreIcon = null;
        this._restoreHeader?.();
        this._restoreHeader = null;
        this._actors = [];
        this._menu = null;
    }
}
