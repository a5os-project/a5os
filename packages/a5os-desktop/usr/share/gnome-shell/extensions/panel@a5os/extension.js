import Atk from 'gi://Atk';
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Pango from 'gi://Pango';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {ExtensionState} from 'resource:///org/gnome/shell/misc/extensionUtils.js';
import {Status} from './status.js';
import {applicationMenu} from './application.js';
import {AutoHide, WallpaperTint} from './surface.js';
import {Privacy} from './privacy.js';

function startMenu() {
    const lumen = Main.extensionManager.lookup('lumen@local');
    return lumen?.state === ExtensionState.ACTIVE && lumen.stateObj?.toggleStart
        ? lumen.stateObj : null;
}

function clockText(settings) {
    const weekday = settings.get_boolean('clock-show-weekday') ? '%a ' : '';
    const date = settings.get_boolean('clock-show-date') ? '%-d %b ' : '';
    const seconds = settings.get_boolean('clock-show-seconds') ? '.%S' : '';
    // GLib disallows per-desktop overrides for this locale-dependent key.
    // Default only this label to 24h, preserving explicit and managed choices.
    const format = settings.is_writable('clock-format')
        ? settings.get_user_value('clock-format')?.unpack() : settings.get_string('clock-format');
    const time = format === '12h'
        ? `%-I.%M${seconds} %p` : `%H.%M${seconds}`;
    const now = GLib.DateTime.new_now_local();
    const prefix = weekday || date ? now.format(weekday + date) : '';
    return [prefix, now.format(time)];
}

function countsForWorkspace(window) {
    return !window.skip_taskbar && !window.is_on_all_workspaces() &&
        !window.get_transient_for() &&
        !['org.a5os.Dock', 'io.github.lumen.Launcher'].includes(window.get_gtk_application_id());
}

function workspaceButton(workspace, preferences) {
    const i = workspace.index();
    const content = new St.Widget({
        layout_manager: new Clutter.BinLayout(),
        x_expand: true, y_expand: true,
    });
    content.add_child(new St.Label({
        text: String(i + 1),
        x_expand: true, y_expand: true,
        x_align: Clutter.ActorAlign.CENTER,
        y_align: Clutter.ActorAlign.CENTER,
    }));
    const dot = new St.Widget({
        style_class: 'a5os-occupied',
        x_expand: true, y_expand: true,
        x_align: Clutter.ActorAlign.CENTER,
        y_align: Clutter.ActorAlign.END,
    });
    content.add_child(dot);
    const button = new St.Button({
        style_class: 'a5os-workspace',
        child: content,
        accessible_role: Atk.Role.RADIO_BUTTON,
        can_focus: true,
    });

    // Mutter can emit window-removed before list_windows() changes. Refresh
    // only the affected buttons once the move is complete, before repaint.
    let occupied;
    const updateName = () => {
        const name = Meta.prefs_get_workspace_name(i);
        button.accessible_name = occupied ? `${name}, occupied` : `${name}, empty`;
    };
    const work = Main.initializeDeferredWork(button, () => {
        const next = workspace.list_windows().some(countsForWorkspace);
        if (occupied === next)
            return;
        occupied = next;
        dot.visible = occupied;
        updateName();
    });
    const sync = () => Main.queueDeferredWork(work);
    workspace.connectObject('window-added', sync, 'window-removed', sync, button);
    preferences.connectObject('changed::workspace-names', updateName, button);
    button.connect('clicked', () => Main.wm.actionMoveWorkspace(workspace));
    return button;
}

export default class Panel extends Extension {
    enable() {
        const {activities, dateMenu, quickSettings} = Main.panel.statusArea;
        Main.panel.add_style_class_name('a5os-panel');
        quickSettings.add_style_class_name('a5os-status');
        const theme = St.ThemeContext.get_for_stage(global.stage);
        this._blur = new Shell.BlurEffect({
            mode: Shell.BlurMode.BACKGROUND, brightness: 1, radius: 18 * theme.scale_factor,
        });
        Main.layoutManager.panelBox.add_effect(this._blur);
        theme.connectObject('notify::scale-factor', () => {
            this._blur.radius = 18 * theme.scale_factor;
        }, this);

        // Shell rebuilds the panel boxes on mode changes. Keep the native
        // calendar button and its menu together at the end of the status row.
        const clock = dateMenu.container;
        const placeClock = () => {
            const {_centerBox, _rightBox} = Main.panel;
            if (!clock.visible || clock.get_parent() !== _centerBox)
                return;
            this._clockIndex = _centerBox.get_children().indexOf(clock);
            _centerBox.remove_child(clock);
            _rightBox.add_child(clock);
            // Shell suppresses banners while a menu in the same box is open.
            this._bannerAlignment = Main.messageTray.bannerAlignment;
            Main.messageTray.bannerAlignment = Clutter.ActorAlign.END;
        };
        Main.sessionMode.connectObject('updated', placeClock, this);
        placeClock();

        // Keep the native overview gesture, keyboard focus and drag target.
        this._dots = activities.get_first_child();
        activities.remove_child(this._dots);
        this._icon = new St.Icon({
            icon_name: 'focus-windows-symbolic',
            style_class: 'a5os-overview',
            y_align: Clutter.ActorAlign.CENTER,
        });
        activities.add_child(this._icon);

        // Reuse the Activities slot. Its native gestures and the independent
        // workspace overview remain attached to the original button.
        this._start = new St.Button({
            style_class: 'panel-button a5os-start',
            child: new St.Icon({
                gicon: Gio.FileIcon.new(this.dir.get_child('start-symbolic.svg')),
                style_class: 'a5os-start-icon',
                y_align: Clutter.ActorAlign.CENTER,
            }),
            can_focus: true, x_expand: true, y_expand: true,
            accessible_name: 'A5 Start menu',
        });
        this._start.connect('clicked', () => startMenu()?.toggleStart());
        this._start.connect('scroll-event', (_actor, event) =>
            Main.wm.handleWorkspaceScroll(event));
        const syncStart = () => {
            activities.container.child = startMenu() ? this._start : activities;
        };
        Main.extensionManager.connectObject('extension-state-changed', (_manager, extension) => {
            if (extension.uuid === 'lumen@local')
                syncStart();
        }, this);
        syncStart();

        this._strip = new St.Widget({
            layout_manager: new Clutter.BinLayout(),
            style_class: 'a5os-workspaces',
            reactive: true,
        });
        this._strip.connect('scroll-event', (_actor, event) =>
            Main.wm.handleWorkspaceScroll(event));
        this._marker = new St.Bin({
            child: new St.Widget({
                style_class: 'a5os-underline',
                x_expand: true, y_expand: true,
                x_align: Clutter.ActorAlign.CENTER,
                y_align: Clutter.ActorAlign.END,
            }),
            style_class: 'a5os-marker',
            x_align: Clutter.ActorAlign.START,
            x_expand: true,
            y_expand: true,
        });
        this._strip.add_child(this._marker);
        this._buttons = new St.BoxLayout({y_expand: true});
        this._strip.add_child(this._buttons);
        activities.container.get_parent().insert_child_above(this._strip, activities.container);
        this._application = applicationMenu(activities, this._strip);
        this._tint = new WallpaperTint();
        const prefs = this.getSettings('org.a5os.panel');
        const syncBlur = () => this._syncBlur();
        this._autoHide = new AutoHide(prefs, syncBlur);
        Main.overview.connectObject('showing', syncBlur, 'hidden', syncBlur, this);
        syncBlur();
        this._preferences = new Gio.Settings({schema_id: 'org.gnome.desktop.wm.preferences'});
        // A single window transition often emits several restack, size and
        // monitor signals. Read the final state once before repaint.
        this._backgroundWork = Main.initializeDeferredWork(this._strip, () => this._syncBackground());
        this._rebuild();

        global.workspace_manager.connectObject(
            'workspaces-reordered', () => this._rebuild(),
            'notify::n-workspaces', () => this._rebuild(),
            'active-workspace-changed', () => this._select(true), this);
        // Windows still close while Shell ends, after the strip is gone.
        let present = true;
        this._strip.connect('destroy', () => (present = false));
        const refresh = () => present && Main.queueDeferredWork(this._backgroundWork);
        global.display.connectObject('restacked', refresh, 'window-entered-monitor', refresh, this);
        global.window_manager.connectObject('size-changed', refresh,
            'minimize', refresh, 'unminimize', refresh, this);
        Main.layoutManager.connectObject('monitors-changed', refresh, this);
        const settings = St.Settings.get();
        this._interface = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
        // Use Shell's wall clock for ticks, time zone and preference changes.
        // Its binding updates the accessible label first.
        const text = dateMenu._clockDisplay.clutter_text;
        this._clockAttrs = text.get_attributes();
        const syncClock = () => {
            const [prefix, time] = clockText(this._interface);
            dateMenu._clockDisplay.text = prefix + time;
            // Give the date a little breathing room without changing the
            // accessible string. Pango indexes UTF-8 bytes, including locales
            // whose month abbreviations contain multibyte characters.
            const attrs = this._clockAttrs?.copy() ?? new Pango.AttrList();
            if (prefix) {
                const gap = Pango.attr_letter_spacing_new(2 * Pango.SCALE);
                gap.end_index = new TextEncoder().encode(prefix).length;
                gap.start_index = gap.end_index - 1;
                attrs.insert(gap);
            }
            text.set_attributes(attrs);
        };
        dateMenu._clock.connectObject('notify::clock', syncClock, this);
        syncClock();
        const syncTheme = () => {
            this._setTheme(settings.high_contrast ? [] : [
                `a5os-session-${Main.getStyleVariant()}`,
                `a5os-accent-${this._interface.get_string('accent-color')}`,
            ]);
        };
        this._interface.connectObject('changed::accent-color', syncTheme, this);
        settings.connectObject('notify::high-contrast', () => {
            refresh();
            syncTheme();
        }, 'notify::color-scheme', syncTheme, 'notify::shell-color-scheme', syncTheme, this);
        syncTheme();
        settings.connectObject('notify::color-scheme', () => this._tint.update(),
            'notify::shell-color-scheme', () => this._tint.update(), this);
        this._status = new Status(prefs);
        this._privacy = new Privacy();
    }

    get indicatorLayout() {
        return this._status?.layout;
    }

    _setTheme(classes) {
        // Every change on the root restyles the entire mapped Shell tree.
        // Replace our classes together and leave other extensions' classes intact.
        const group = Main.uiGroup;
        const others = (group.style_class ?? '').split(/\s+/)
            .filter(name => name && !this._themeClasses?.includes(name));
        this._themeClasses = classes;
        group.style_class = [...others, ...classes].join(' ');
    }

    _rebuild() {
        this._buttons.destroy_all_children();
        for (let i = 0; i < global.workspace_manager.n_workspaces; i++) {
            const workspace = global.workspace_manager.get_workspace_by_index(i);
            const button = workspaceButton(workspace, this._preferences);
            button.connect('notify::allocation', () => {
                if (button.checked)
                    this._moveMarker(button, false);
            });
            this._buttons.add_child(button);
        }
        this._select(false);
    }

    _select(animate) {
        const active = global.workspace_manager.get_active_workspace_index();
        const buttons = this._buttons.get_children();
        // Keep five targets even with a large workspace count. Follow the
        // selection without letting the strip overlap the status row.
        const start = Math.max(0, Math.min(active - 2, buttons.length - 5));
        buttons.forEach((button, i) => {
            button.visible = i >= start && i < start + 5;
            button.checked = i === active;
            if (button.checked)
                this._moveMarker(button, animate);
        });
        Main.queueDeferredWork(this._backgroundWork);
    }

    _moveMarker(button, animate) {
        // Use the allocated positions for RTL and scale changes. Shell's
        // ease() honors the user's reduced-motion preference.
        this._marker.ease({
            translation_x: button.x - this._marker.x,
            duration: animate ? 150 : 0,
            mode: Clutter.AnimationMode.EASE_OUT_CUBIC,
        });
    }

    _syncBlur() {
        this._blur.enabled = !this._solid && !Main.overview.visible && !this._autoHide?.hidden;
    }

    _syncBackground() {
        const workspace = global.workspace_manager.get_active_workspace();
        // Desktop icon extensions use a maximized, taskbar-hidden window.
        const solid = St.Settings.get().high_contrast || workspace.list_windows().some(w =>
            w.maximized_vertically && !w.skip_taskbar && w.is_on_primary_monitor() &&
            w.showing_on_its_workspace());
        if (solid === this._solid)
            return;
        this._solid = solid;
        this._syncBlur();
        if (solid)
            Main.panel.add_style_class_name('a5os-solid');
        else
            Main.panel.remove_style_class_name('a5os-solid');
    }

    disable() {
        this._privacy.destroy();
        this._privacy = null;
        this._status.destroy();
        this._status = null;
        Main.overview.disconnectObject(this);
        this._autoHide.destroy();
        this._autoHide = null;
        this._tint.destroy();
        this._tint = null;
        St.ThemeContext.get_for_stage(global.stage).disconnectObject(this);
        Main.layoutManager.panelBox.remove_effect(this._blur);
        this._blur = null;
        this._application.destroy();
        this._application = null;
        Main.sessionMode.disconnectObject(this);
        const {dateMenu} = Main.panel.statusArea;
        dateMenu._clock.disconnectObject(this);
        dateMenu._clockDisplay.clutter_text.set_attributes(this._clockAttrs);
        this._clockAttrs = null;
        dateMenu._clockDisplay.text = dateMenu._clock.clock;
        const clock = dateMenu.container;
        if (this._clockIndex !== undefined && clock.get_parent() === Main.panel._rightBox) {
            // Adding a child shows it by default, even if Shell just hid it on lock.
            const visible = clock.visible;
            Main.panel._rightBox.remove_child(clock);
            Main.panel._centerBox.insert_child_at_index(clock, this._clockIndex);
            clock.visible = visible;
            if (Main.messageTray.bannerAlignment === Clutter.ActorAlign.END)
                Main.messageTray.bannerAlignment = this._bannerAlignment;
        }
        this._clockIndex = undefined;
        global.workspace_manager.disconnectObject(this);
        global.display.disconnectObject(this);
        global.window_manager.disconnectObject(this);
        Main.layoutManager.disconnectObject(this);
        this._interface.disconnectObject(this);
        this._interface = null;
        St.Settings.get().disconnectObject(this);
        this._setTheme([]);
        this._strip.destroy();
        this._backgroundWork = this._solid = null;
        this._preferences = null;
        this._strip = this._buttons = this._marker = null;
        Main.extensionManager.disconnectObject(this);
        const {activities} = Main.panel.statusArea;
        if (activities.container.child === this._start)
            activities.container.child = activities;
        this._start.destroy();
        this._start = null;
        this._icon.destroy();
        activities.add_child(this._dots);
        this._dots = this._icon = null;
        Main.panel.statusArea.quickSettings.remove_style_class_name('a5os-status');
        Main.panel.remove_style_class_name('a5os-solid');
        Main.panel.remove_style_class_name('a5os-panel');
    }
}
