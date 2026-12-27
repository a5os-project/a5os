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
            pointer.notify_absolute_motion(GLib.get_monotonic_time(),
                x + actor.width / 2, y + actor.height / 2);
            await delay(60);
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
        check(Math.abs(dateMenu.get_transformed_position()[0] + dateMenu.width / 2 -
            panel.width / 2) <= 1, 'Clock is off center');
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
        print('PANEL centered clock, click and animated marker verified');

        const settings = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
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
        check(!styled(), 'Session palette overrides high contrast');
        await capture('contrast');
        contrast.set_boolean('high-contrast', false);
        await until(() => !panel.has_style_class_name('a5os-solid'), 'Stale high contrast mode');

        await until(styled, 'Session palette not restored after high contrast');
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
        await configure(['-L', '-M', 'Meta-0', '--primary']);
        await until(() => panel.width === 1440, 'Panel did not follow restored primary');
        await click(buttons()[2]);
        await until(() => active() === 2, 'Workspace not restored');
        print('PANEL workspace count, contrast, mixed scale and primary change verified');

        Main.sessionMode.pushMode('unlock-dialog');
        await until(() => !strip() && !dateMenu.mapped && quickSettings.mapped,
            'Unlock mode did not restore native panel');
        Main.sessionMode.popMode('unlock-dialog');
        await until(() => strip()?.mapped && dateMenu.mapped, 'Panel did not resume');
        check(buttons()[2].checked, 'Wrong selection after unlock');

        extensionManager.disableExtension('panel@a5os');
        await until(() => !strip() && activities.mapped, 'Could not disable');
        check(!styled() && activities.get_first_child() === dots && !panel.has_style_class_name('a5os-panel'),
            'Native Activities or panel style not restored');
        check(dateMenu.menu === calendar && quickSettings.menu === controls &&
            !quickSettings.has_style_class_name('a5os-status') && extra.mapped,
            'Native menus, styling or extra indicator not restored');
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
