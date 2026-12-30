import Atk from 'gi://Atk';
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Dialog from 'resource:///org/gnome/shell/ui/dialog.js';
import {ModalDialog} from 'resource:///org/gnome/shell/ui/modalDialog.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';

function check(value, message) {
    if (!value)
        throw new Error(message);
}

function delay(ms) {
    return new Promise(resolve => GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, ms, resolve));
}

async function until(test, message) {
    for (let count = 0; count < 100; count++) {
        if (test())
            return;
        await delay(50);
    }
    throw new Error(message);
}

async function capture(name) {
    const file = Gio.File.new_for_path(`${GLib.get_home_dir()}/${name}.png`);
    const stream = file.create(Gio.FileCreateFlags.NONE, null);
    await new Shell.Screenshot().screenshot(false, stream);
    stream.close(null);
}

export default class TestObserver extends Extension {
    enable() {
        if (!global.backend.is_headless() || GLib.getenv('WAYLAND_DISPLAY') !== 'a5os-panel-test')
            return;
        this._run().then(() => print('PANEL PASS')).catch(logError).finally(() => {
            Gio.bus_own_name_on_connection(Gio.DBus.session, 'org.a5os.PanelTest.Done',
                Gio.BusNameOwnerFlags.NONE, null, null);
        });
    }

    async _run() {
        const {panel, layoutManager, extensionManager} = Main;
        const {activities, dateMenu, quickSettings, a11y} = panel.statusArea;
        const dots = activities.get_first_child();
        const calendar = dateMenu.menu;
        const controls = quickSettings.menu;
        const manager = global.workspace_manager;
        const preferences = new Gio.Settings({schema_id: 'org.gnome.desktop.wm.preferences'});
        const active = () => manager.get_active_workspace_index();
        const strip = () => panel._leftBox.get_children().find(actor =>
            actor.has_style_class_name('a5os-workspaces'));
        const buttons = () => strip().get_last_child().get_children();
        const seat = global.stage.get_context().get_backend().get_default_seat();
        const pointer = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
        const keyboard = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        const click = async actor => {
            check(actor.mapped, 'Hidden click target');
            const [x, y] = actor.get_transformed_position();
            // Mutter can stop one motion on a monitor edge and move along one axis.
            const target = [x + actor.width / 2, y + actor.height / 2];
            for (let count = 0; count < 3; count++) {
                pointer.notify_absolute_motion(GLib.get_monotonic_time(), ...target);
                await delay(60);
                if (global.get_pointer().slice(0, 2).every((at, axis) => Math.abs(at - target[axis]) <= 1))
                    break;
            }
            for (const state of [Clutter.ButtonState.PRESSED, Clutter.ButtonState.RELEASED])
                pointer.notify_button(GLib.get_monotonic_time(), 1, state);
        };
        const key = sym => {
            for (const state of [Clutter.KeyState.PRESSED, Clutter.KeyState.RELEASED])
                keyboard.notify_keyval(GLib.get_monotonic_time(), sym, state);
        };
        const menu = async button => {
            await click(button);
            await until(() => button.menu.isOpen, `Could not open ${button.accessible_name}`);
            if (button === a11y) {
                await delay(240);
                await capture('menu');
            }
            key(Clutter.KEY_Escape);
            await until(() => !button.menu.isOpen, 'Escape did not dismiss menu');
            await delay(200);
        };

        await until(() => strip()?.mapped && !layoutManager._startingUp, 'Panel did not load');
        const configure = args => Gio.Subprocess.new(['gdctl', 'set', ...args],
            Gio.SubprocessFlags.NONE).wait_check_async(null);
        await configure(['-L', '-M', 'Meta-0', '--primary']);
        await until(() => panel.width === 1440, 'Primary panel did not resize');
        await delay(450);
        check(buttons().length === 5 && buttons()[0].checked, 'Wrong initial selection');
        const area = layoutManager.getWorkAreaForMonitor(layoutManager.primaryIndex);
        check(area.y === panel.height, 'Panel strut differs from panel height');
        check(panel.height === 24, `Unexpected panel height: ${panel.height}`);
        const topBar = () => extensionManager.lookup('panel@a5os').stateObj;
        const alpha = () => panel.get_theme_node().get_background_color().alpha;
        check(alpha() > 0 && alpha() < 255, 'Expected translucent wallpaper tint');
        check(!layoutManager.panelBox.get_effects().some(effect => effect instanceof Shell.BlurEffect),
            'Panel repaint must not sample the framebuffer');
        await until(() => panel.has_style_class_name('a5os-dim-wallpaper'), 'Dusk tint unavailable');
        const clockAtEnd = () => Main.messageTray.bannerAlignment === Clutter.ActorAlign.END &&
            panel._rightBox.get_last_child() === dateMenu.container &&
            quickSettings.container.get_next_sibling() === dateMenu.container;
        check(clockAtEnd(), 'Clock did not follow Control Center');
        const marker = strip().get_first_child();
        let animated = false;
        const changed = manager.connect('active-workspace-changed', () => {
            animated = !!marker.get_transition('translation-x');
        });
        await click(buttons()[2]);
        await until(() => active() === 2, 'Workspace click failed');
        manager.disconnect(changed);
        check(animated, 'No active workspace transition');
        await delay(650);
        const selected = buttons()[2];
        check(selected.checked && Math.abs(marker.get_transformed_position()[0] -
            selected.get_transformed_position()[0]) <= 2, 'Indicator missed workspace 3');
        const line = marker.child;
        const number = selected.child.get_first_child();
        check(line.get_transformed_position()[1] >= number.get_transformed_position()[1] + number.height - 1,
            'Active marker overlaps workspace number');
        pointer.notify_absolute_motion(GLib.get_monotonic_time(), 480, 340);
        await delay(200);
        await capture('panel');
        print('PANEL compact status row, click and animated marker verified');

        const settings = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
        const clockMatches = format =>
            dateMenu._clockDisplay.text === GLib.DateTime.new_now_local().format(format);
        await until(() => clockMatches('%a %-d %b %H.%M'), 'Unexpected default clock format');
        const labelWidth = digits => {
            dateMenu._clockDisplay.text = digits;
            return dateMenu._clockDisplay.get_preferred_width(-1)[1];
        };
        const originalTime = dateMenu._clockDisplay.text;
        const stableDigits = labelWidth('11.11') === labelWidth('00.00');
        dateMenu._clockDisplay.text = originalTime;
        check(stableDigits, 'Clock digits change width');
        settings.set_boolean('clock-show-seconds', true);
        await until(() => clockMatches('%a %-d %b %H.%M.%S'), 'Missing seconds');
        const tick = dateMenu._clockDisplay.text;
        await until(() => dateMenu._clockDisplay.text !== tick &&
            clockMatches('%a %-d %b %H.%M.%S'), 'Clock stopped updating');
        settings.set_boolean('clock-show-weekday', false);
        settings.set_boolean('clock-show-date', false);
        settings.set_string('clock-format', '12h');
        await until(() => clockMatches('%-I.%M.%S %p'), 'Time-only or 12-hour setting ignored');
        settings.set_boolean('clock-show-weekday', true);
        for (const key of ['clock-show-seconds', 'clock-show-date', 'clock-format'])
            settings.reset(key);
        await until(() => clockMatches('%a %-d %b %H.%M'), 'Clock preferences did not reset');
        print(`PANEL clock, ticking and preferences verified: ${dateMenu._clockDisplay.text}`);
        const wallpaper = new Gio.Settings({schema_id: 'org.gnome.desktop.background'});
        const dusk = wallpaper.get_string('picture-uri-dark');
        const dim = () => panel.has_style_class_name('a5os-dim-wallpaper');
        wallpaper.set_string('picture-options', 'zoom');
        wallpaper.set_string('picture-uri-dark', `file://${GLib.get_home_dir()}/wide.png`);
        await until(dim, 'Cropped wallpaper edges changed the tint');
        settings.set_double('text-scaling-factor', 1.5);
        await until(() => !dim(), 'Newly visible bright strip did not darken the panel');
        wallpaper.set_string('picture-uri-dark', dusk);
        await until(dim, 'Dusk tint did not return');
        const backdrop = new Gio.Settings({schema_id: 'org.a5os.backdrop'});
        backdrop.set_boolean('enabled', true);
        await until(() => !dim(), 'Live wallpaper kept the picture tint');
        backdrop.reset('enabled');
        await until(dim, 'Switching back to the picture did not restore its tint');
        await until(() => panel.height > 32 && buttons()[2].height === panel.height &&
            layoutManager.getWorkAreaForMonitor(layoutManager.primaryIndex).y === panel.height,
            'Panel did not follow larger text');
        await delay(350);
        await capture('large-text');
        check(marker.width === buttons()[2].width && Math.abs(marker.get_transformed_position()[0] -
            buttons()[2].get_transformed_position()[0]) <= 1, 'Large text marker misaligned');
        settings.reset('text-scaling-factor');
        await until(() => panel.height === 24, 'Panel did not return to compact height');
        const slate = () => Main.uiGroup.has_style_class_name('a5os-accent-slate');
        settings.set_string('accent-color', 'slate');
        await until(slate, 'Live accent change did not reach Shell');
        check(!Main.uiGroup.has_style_class_name('a5os-accent-orange'), 'Old accent still active');
        await until(() => {
            const color = line.get_theme_node().get_background_color();
            return color.red === 175 && color.green === 195 && color.blue === 223;
        }, 'Slate workspace marker did not update');
        Main.uiGroup.add_style_class_name('test-other-extension');
        let restyles = 0;
        const notify = Main.uiGroup.connect('notify::style-class', () => restyles++);
        settings.set_string('color-scheme', 'prefer-light');
        await until(() => Main.uiGroup.has_style_class_name('a5os-session-light'),
            'Shell did not switch to light');
        for (const button of [dateMenu, quickSettings])
            check(button.get_theme_node().get_foreground_color().red > 200,
                'Dark text on the dark panel in light mode');
        settings.set_string('color-scheme', 'prefer-dark');
        await until(() => Main.uiGroup.has_style_class_name('a5os-session-dark'),
            'Shell did not switch back to dark');
        Main.uiGroup.disconnect(notify);
        check(restyles === 2, `Expected one root restyle per switch, got ${restyles}`);
        check(slate() && Main.uiGroup.has_style_class_name('test-other-extension'),
            'Style switch lost the accent or another extension’s class');
        Main.uiGroup.remove_style_class_name('test-other-extension');
        settings.set_boolean('enable-animations', false);
        await until(() => !St.Settings.get().enable_animations, 'Reduced motion unavailable');
        const checked = b => b.get_accessible().ref_state_set().contains_state(Atk.StateType.CHECKED);
        check(selected.accessible_role === Atk.Role.RADIO_BUTTON && checked(selected) &&
            !checked(buttons()[0]), 'Workspace selection not exposed to assistive technology');
        selected.grab_key_focus();
        key(Clutter.KEY_Right);
        await until(() => buttons()[3].has_key_focus(), 'Arrow key did not move focus');
        await capture('keyboard');
        key(Clutter.KEY_space);
        await until(() => active() === 3, 'Keyboard activation failed');
        check(checked(buttons()[3]) && !checked(selected), 'Stale accessible selection');
        check(!marker.get_transition('translation-x'), 'Animation under reduced motion');
        await click(buttons()[3]);
        pointer.notify_discrete_scroll(GLib.get_monotonic_time(),
            Clutter.ScrollDirection.UP, Clutter.ScrollSource.WHEEL);
        await until(() => active() === 2, 'Workspace scroll failed');
        await click(activities);
        await until(() => Main.overview.visible, 'Activities did not open overview');
        key(Clutter.KEY_Escape);
        await until(() => !Main.overview.visible, 'Overview did not exit');
        print('PANEL reduced motion, keyboard, scroll and overview verified');

        const fixture = Gio.Subprocess.new(['gjs', '-m', this.path + '/window.js'], Gio.SubprocessFlags.NONE);
        await until(() => global.display.focus_window?.get_title() === 'Panel fixture', 'No fixture');
        const window = global.display.focus_window;
        await until(() => topBar()._application.mapped && topBar()._application.accessible_name !== window.get_title(),
            'Focused app missing or leaking window title');
        window.move_frame(false, 500, 300);
        await delay(250);
        await capture('focused');
        window.move_frame(false, 500, area.y + 1);
        await until(() => window.get_frame_rect().y === area.y + 1, 'Window did not reach panel');
        await delay(250);
        await capture('near-panel');
        window.move_frame(false, 500, 300);
        const appButton = topBar()._application;
        await click(appButton);
        await until(() => appButton.menu.isOpen, 'Could not open focused app menu');
        window.hide_from_window_list();
        await until(() => !appButton.visible && !appButton.menu.isOpen,
            'Hidden window kept its application menu');
        window.show_in_window_list();
        await until(() => appButton.mapped, 'Restored window lost its application menu');
        await click(appButton);
        await until(() => appButton.menu.isOpen, 'Application menu did not open');
        const action = text => appButton.menu._getMenuItems().find(item => item.label?.text === text);
        check(action('Hide').mapped && action('Quit').mapped, 'Application actions missing');
        await delay(200);
        await capture('application');
        await click(action('Minimize'));
        await until(() => window.minimized && !appButton.visible, 'Minimize did not update the bar');
        Main.activateWindow(window);
        await until(() => !window.minimized && appButton.mapped, 'App did not return');
        const occupied = i => buttons()[i].child.get_last_child().visible;
        await until(() => occupied(2), 'Running window not indicated');
        window.change_workspace_by_index(0, false);
        await until(() => occupied(0) && !occupied(2), 'Window move missed');
        pointer.notify_absolute_motion(GLib.get_monotonic_time(), 480, 340);
        await delay(350);
        await capture('occupied');
        const first = buttons()[0];
        check(first.width >= 32 && first.height === panel.height, 'Workspace hit target too small');
        const dot = first.child.get_last_child();
        const label = first.child.get_first_child();
        check(dot.mapped && dot.y >= label.y + label.height - 1, 'Dot overlaps workspace number');
        const [x] = first.get_transformed_position();
        pointer.notify_absolute_motion(GLib.get_monotonic_time(), x + first.width / 2, 0);
        await until(() => first.hover, 'No hover at screen edge');
        await capture('hover');
        pointer.notify_absolute_motion(GLib.get_monotonic_time(), 480, 340);
        activities.grab_key_focus();
        key(Clutter.KEY_Right);
        await until(() => first.has_key_focus(), 'Cannot reach workspace strip from Activities');
        await capture('occupied-focus');
        key(Clutter.KEY_Escape);
        manager.reorder_workspace(window.get_workspace(), 1);
        await until(() => !occupied(0) && occupied(1), 'Occupancy did not follow reordered workspace');
        window.change_workspace_by_index(2, false);
        await until(() => !occupied(1) && occupied(2), 'Window return missed');
        window.stick();
        await until(() => buttons().every((_b, i) => !occupied(i)), 'Sticky window indicated');
        window.unstick();
        await until(() => occupied(2), 'Unstuck window missing');
        preferences.set_strv('workspace-names', ['', '', 'Studio']);
        await until(() => buttons()[2].accessible_name === 'Studio, occupied', 'Stale custom name');
        print('PANEL occupancy, sticky windows, custom names verified');

        const extra = new PanelMenu.Button(0.5, 'Extra status');
        extra.add_child(new St.Icon({icon_name: 'starred-symbolic', style_class: 'system-status-icon'}));
        extra.menu.addAction('Fixture', () => {});
        panel.addToStatusArea('fixture', extra);
        const accessibility = new Gio.Settings({schema_id: 'org.gnome.desktop.a11y'});
        accessibility.set_boolean('always-show-universal-access-status', true);
        await until(() => a11y.mapped && extra.mapped, 'Missing status indicators');
        for (const button of [dateMenu, quickSettings, extra, a11y])
            await menu(button);
        print('PANEL native menus, accessibility and third-party indicator verified');

        // Exercise the real Shell modal layout without requesting a permission.
        const prompt = new ModalDialog();
        prompt.contentLayout.add_child(new Dialog.MessageDialogContent({
            title: 'Share your screen?',
            description: 'Studio will be able to see the selected window.',
        }));
        let response;
        const choose = value => {
            response = value;
            prompt.close();
        };
        const cancel = prompt.addButton({
            label: 'Cancel', key: Clutter.KEY_Escape, action: () => choose('cancel'),
        });
        prompt.addButton({label: 'Share', action: () => choose('share')});
        prompt.setInitialKeyFocus(cancel);
        check(prompt.open(), 'Could not open test dialog');
        await delay(320);
        check(cancel.has_key_focus(), 'Initial focus moved away from Cancel');
        await capture('permission');
        key(Clutter.KEY_Escape);
        await until(() => response === 'cancel', 'Could not cancel permission prompt');
        await delay(250);

        window.maximize();
        await until(() => panel.has_style_class_name('a5os-solid') &&
            window.get_frame_rect().y === area.y, 'Maximized window or background failed');
        check(alpha() === 255, 'Maximized panel must be opaque');
        window.hide_from_window_list();
        await until(() => window.skip_taskbar && !occupied(2) &&
            !panel.has_style_class_name('a5os-solid'), 'Hidden window kept the marker or solid tint');
        window.show_in_window_list();
        await until(() => occupied(2) && panel.has_style_class_name('a5os-solid'),
            'Reappearing window did not restore marker and tint');
        window.minimize();
        await until(() => !panel.has_style_class_name('a5os-solid'), 'Stale background on minimize');
        check(occupied(2), 'Minimized window lost');
        window.unminimize();
        await until(() => panel.has_style_class_name('a5os-solid'), 'Stale background on restore');
        window.make_fullscreen();
        await until(() => !panel.mapped, 'Panel stayed visible in fullscreen');
        window.unmake_fullscreen();
        await until(() => panel.mapped, 'Panel did not return');
        window.unmaximize();
        await until(() => !panel.has_style_class_name('a5os-solid'), 'Transparency not restored');
        // A hidden, maximized desktop surface must not force a solid panel.
        window.hide_from_window_list();
        window.stick();
        window.maximize();
        await until(() => window.maximized_vertically && window.skip_taskbar && !occupied(2),
            'Desktop window fixture did not settle');
        check(!panel.has_style_class_name('a5os-solid'), 'Desktop window forced solid panel');
        window.show_in_window_list();
        window.unstick();
        await until(() => occupied(2), 'Restored window not indicated');
        window.delete(global.get_current_time());
        await fixture.wait_check_async(null);
        await until(() => !topBar()._application.visible && alpha() < 255, 'Stale app name or opaque panel');
        await until(() => !occupied(2) && buttons()[2].accessible_name === 'Studio, empty',
            'Closed window still indicated');
        print('PANEL maximize, work area and fullscreen verified');

        preferences.set_int('num-workspaces', 4);
        await until(() => buttons().length === 4 && buttons()[2].checked, 'Stale workspace count');
        preferences.set_int('num-workspaces', 5);
        await until(() => buttons().length === 5, 'Fifth button missing');
        const contrast = new Gio.Settings({schema_id: 'org.gnome.desktop.a11y.interface'});
        contrast.set_boolean('high-contrast', true);
        await until(() => panel.has_style_class_name('a5os-solid'), 'High contrast background');
        await delay(350);
        const styled = () => ['light', 'dark'].some(variant =>
            Main.uiGroup.has_style_class_name(`a5os-session-${variant}`));
        check(!styled() && !slate(), 'Session palette overrides high contrast');
        await capture('contrast');
        contrast.set_boolean('high-contrast', false);
        await until(() => !panel.has_style_class_name('a5os-solid'), 'Stale high contrast mode');

        await until(() => styled() && slate(), 'Session palette not restored after high contrast');
        await configure(['-L', '-M', 'Meta-0', '--scale', '1',
            '-L', '-M', 'Meta-1', '--right-of', 'Meta-0', '--primary', '--scale', '2']);
        await until(() => panel.width === 800 && layoutManager.primaryMonitor.x === 1440,
            'Panel did not follow new primary at 2x');
        await delay(350);
        check(layoutManager.getWorkAreaForMonitor(0).y === 0, 'Stale secondary strut');
        check(layoutManager.getWorkAreaForMonitor(layoutManager.primaryIndex).y === panel.height,
            'Missing primary strut at 2x');
        await click(buttons()[4]);
        await until(() => active() === 4, 'Scaled pointer input failed');
        await capture('scaled');
        preferences.set_int('num-workspaces', 36);
        await until(() => buttons().length === 36, 'Workspace count did not grow');
        manager.get_workspace_by_index(35).activate(global.get_current_time());
        await until(() => buttons()[35].mapped && buttons()[35].checked, 'Last workspace hidden');
        await delay(350);
        check(buttons().filter(b => b.mapped).length === 5, 'Too many workspaces on the panel');
        check(strip().get_transformed_position()[0] + strip().width <
            dateMenu.get_transformed_position()[0], 'Workspace strip overlaps clock');
        await capture('last');
        await click(buttons()[33]);
        await until(() => active() === 33, 'Wrong workspace in the last group');
        manager.get_workspace_by_index(2).activate(global.get_current_time());
        await until(() => buttons()[2].mapped && buttons()[2].checked, 'First group hidden');
        preferences.set_int('num-workspaces', 5);
        await until(() => buttons().length === 5, 'Workspace count did not shrink');
        print('PANEL reached workspace 36 without overlapping the clock');
        await configure(['-L', '-M', 'Meta-1', '--primary', '--scale', '1.25']);
        await until(() => panel.width === 1280 && panel.height === 24, 'Fractional scale changed bar size');
        await click(buttons()[1]);
        await until(() => active() === 1, 'Fractional scale click missed');
        await capture('fractional');
        await configure(['-L', '-M', 'Meta-0', '--primary']);
        await until(() => panel.width === 1440, 'Panel did not follow restored primary');
        await click(buttons()[2]);
        await until(() => active() === 2, 'Workspace not restored');
        print('PANEL workspace count, contrast, mixed scale and primary change verified');

        const box = quickSettings._indicators;
        const original = box.get_children();
        const preferencesPanel = topBar().getSettings('org.a5os.panel');
        pointer.notify_absolute_motion(GLib.get_monotonic_time(), 510, 300);
        preferencesPanel.set_boolean('auto-hide', true);
        await until(() => panel.translation_y === 1 - panel.height &&
            layoutManager.getWorkAreaForMonitor(layoutManager.primaryIndex).y === 0,
            'Auto-hide did not release work area');
        pointer.notify_absolute_motion(GLib.get_monotonic_time(), 510, 0);
        await until(() => panel.translation_y === 0, 'Top edge did not reveal bar');
        pointer.notify_absolute_motion(GLib.get_monotonic_time(), 510, 300);
        await until(() => panel.translation_y < 0, 'Leaving the edge did not hide the bar');
        settings.set_double('text-scaling-factor', 1.5);
        await until(() => panel.height > 32, 'No large text');
        await until(() => panel.translation_y === 1 - panel.height, 'Stale hidden height after text scaling');
        settings.reset('text-scaling-factor');
        await until(() => panel.height === 24 && panel.translation_y === 1 - panel.height,
            'No reveal edge after restoring text scale');
        panel.toggleCalendar();
        await until(() => calendar.isOpen && panel.translation_y === 0, 'Clock shortcut did not reveal bar');
        await delay(500);
        check(calendar.actor.get_transformed_position()[1] >= panel.height, 'Clock menu covers revealed bar');
        key(Clutter.KEY_Escape);
        await until(() => !calendar.isOpen && panel.translation_y < 0, 'Panel stayed up after closing clock');
        Main.panel.toggleQuickSettings();
        await until(() => controls.isOpen && panel.translation_y === 0, 'Shortcut did not reveal bar');
        await delay(500);
        check(panel.translation_y === 0, 'Bar hid behind open menu');
        key(Clutter.KEY_Escape);
        await until(() => !controls.isOpen, 'Could not close auto-hide menu');
        for (const [device, expected] of [[quickSettings._camera, 'Studio'],
            [quickSettings._volumeInput, 'Application unavailable']]) {
            global.stage.set_key_focus(null);
            pointer.notify_absolute_motion(GLib.get_monotonic_time(), 510, 300);
            await until(() => panel.translation_y < 0, 'Bar still visible before capture');
            // The headless mixer has no input stream to supply a microphone icon.
            if (device === quickSettings._volumeInput)
                device._indicator.icon_name = 'audio-input-microphone-symbolic';
            device._indicator.visible = true;
            await until(() => device.mapped && device.width > 0 && panel.translation_y === 0,
                'Capture did not reveal the bar for ' + expected);
            await delay(350);
            await click(device);
            const privacy = () => topBar()._privacy._menu;
            await until(() => privacy()?.isOpen && privacy()._getMenuItems()[1]?.label.text === expected,
                'Wrong capture app for ' + expected);
            check(!controls.isOpen, 'Privacy click also opened Control Center');
            if (device === quickSettings._camera)
                await capture('camera');
            else {
                key(Clutter.KEY_Escape);
                await until(() => !privacy(), 'Escape did not close the capture menu');
                quickSettings.grab_key_focus();
                key(Clutter.KEY_Menu);
                await until(() => privacy()?.isOpen, 'Could not open capture details with Menu');
            }
            device._indicator.visible = false;
            await until(() => !privacy(), 'Stale capture menu');
            check(!panel.menuManager.activeMenu, 'Another menu opened when capture ended');
        }
        print('PANEL capture attribution, fallback and alert reveal verified');
        const agent = new PanelMenu.Button(.5, 'Agents');
        agent.add_style_class_name('a5os-agents');
        agent.visible = false;
        panel.addToStatusArea('fixture-agent', agent);
        global.stage.set_key_focus(null);
        pointer.notify_absolute_motion(GLib.get_monotonic_time(), 510, 300);
        await until(() => panel.translation_y < 0, 'Idle agent kept the bar visible');
        agent.visible = true;
        await delay(700);
        check(panel.translation_y === 1 - panel.height, 'Running agent kept the bar visible');
        agent.add_style_class_name('agents-attention');
        await until(() => panel.translation_y === 0, 'Agent request did not reveal the bar');
        agent.remove_style_class_name('agents-attention');
        await until(() => panel.translation_y < 0, 'Answered request kept the bar visible');
        agent.add_style_class_name('agents-attention');
        await until(() => panel.translation_y === 0, 'Second request did not reveal the bar');
        agent.destroy();
        await until(() => panel.translation_y < 0, 'Removed agent kept bar visible');
        preferencesPanel.reset('auto-hide');
        await until(() => panel.translation_y === 0 &&
            layoutManager.getWorkAreaForMonitor(layoutManager.primaryIndex).y === panel.height,
            'Auto-hide did not restore work area');
        print('PANEL application menu, edge reveal and keyboard access verified');
        preferencesPanel.set_value('indicators', new GLib.Variant('a(ss)', [
            ['system:volumeOutput', 'show'], ['system:nightLight', 'hide'],
            ['system:camera', 'hide'], ['system:remoteAccess', 'hide'],
        ]));
        const custom = () => !quickSettings._nightLight.get_parent() &&
            box.get_children().indexOf(quickSettings._volumeOutput) < box.get_children().indexOf(quickSettings._darkMode);
        await until(custom, 'System indicator customization failed');
        check([quickSettings._camera, quickSettings._remoteAccess, quickSettings._volumeInput,
            quickSettings._location, quickSettings._system].every(actor => actor.get_parent() === box),
            'Protected status indicator removed');
        Main.sessionMode.pushMode('unlock-dialog');
        await until(() => !strip() && !dateMenu.mapped && quickSettings.mapped,
            'Unlock mode did not restore native panel');
        Main.sessionMode.popMode('unlock-dialog');
        await until(() => strip()?.mapped && dateMenu.mapped, 'Panel did not resume');
        check(clockAtEnd(), 'Clock lost its position after unlock');
        await until(() => clockMatches('%a %-d %b %H.%M'), 'Clock lost its format after unlock');
        check(buttons()[2].checked, 'Wrong selection after unlock');
        await until(custom, 'Indicator settings lost on unlock');

        extensionManager.disableExtension('panel@a5os');
        await until(() => !strip() && activities.mapped, 'Could not disable');
        check(original.every((actor, index) => box.get_child_at_index(index) === actor),
            'System indicator order was not restored');
        check(!styled() && !slate() && activities.get_first_child() === dots && !panel.has_style_class_name('a5os-panel'),
            'Native Activities or panel style not restored');
        check(Main.messageTray.bannerAlignment === Clutter.ActorAlign.CENTER &&
            dateMenu.container.get_parent() === panel._centerBox &&
            dateMenu._clockDisplay.text === dateMenu._clock.clock &&
            dateMenu.menu === calendar && quickSettings.menu === controls &&
            !quickSettings.has_style_class_name('a5os-status') && extra.mapped,
            'Native menus, styling or extra indicator not restored');
        // Reparenting is synchronous, but the next layout moves the clock.
        // A click at its old position can open Quick Settings instead.
        const center = layoutManager.primaryMonitor.x + panel.width / 2;
        await until(() => dateMenu.has_allocation() &&
            Math.abs(dateMenu.get_transformed_position()[0] + dateMenu.width / 2 - center) <= 1,
            'Native clock did not return to the center of the panel');
        await menu(dateMenu);
        await menu(quickSettings);
        pointer.notify_absolute_motion(GLib.get_monotonic_time(), 480, 340);
        await delay(200);
        await capture('restored');
        extra.destroy();
        print('PANEL unlock mode and disable recovery verified');
    }

    disable() {}
}
