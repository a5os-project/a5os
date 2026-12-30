use super::*;
use crate::controls::{self, Power};
use std::io::{self, Write};

fn request_layout(path: &std::path::Path, layout: &str) -> io::Result<()> {
    let mut file = std::fs::File::create_new(path)?;
    if let Err(error) = file.write_all(layout.as_bytes()) {
        let _ = std::fs::remove_file(path);
        return Err(error);
    }
    Ok(())
}

const LAYOUTS: &[(&str, &str)] = &[
    ("us", "English (US)"),
    ("dk", "Danish"),
    ("gb", "English (UK)"),
    ("de", "German"),
    ("fr", "French"),
    ("es", "Spanish"),
    ("it", "Italian"),
    ("no", "Norwegian"),
    ("se", "Swedish"),
    ("fi", "Finnish"),
    ("nl", "Dutch"),
    ("pl", "Polish"),
    ("pt", "Portuguese"),
    ("br", "Brazilian"),
    ("ch", "Swiss"),
    ("ca", "Canadian"),
    ("jp", "Japanese"),
    ("system", "System default"),
];

impl Form {
    fn input(&self) -> Option<&gtk::Editable> {
        match self.page.get() {
            Page::Secret => Some(self.password.upcast_ref()),
            Page::Username | Page::Visible => Some(self.plain.upcast_ref()),
            _ => None,
        }
    }

    fn key(&self, key: &str) {
        let Some(input) = self.input() else { return };
        match key {
            "Enter" => self.submit(),
            "⌫" => {
                if input.selection_bounds().is_some() {
                    input.delete_selection();
                } else {
                    let end = input.position();
                    if end > 0 {
                        input.delete_text(end - 1, end);
                    }
                }
            }
            _ => {
                input.delete_selection();
                let mut pos = input.position();
                input.insert_text(if key == "Space" { " " } else { key }, &mut pos);
                input.set_position(pos);
            }
        }
    }

    fn keyboard(self: &Rc<Self>) -> gtk::Box {
        let keys = gtk::Box::new(Orientation::Vertical, 3);
        keys.add_css_class("keys");
        let shift = gtk::ToggleButton::with_label("Shift");
        for (lower, upper) in [
            ("1234567890-=", "!@#$%^&*()_+"),
            ("qwertyuiop[]", "QWERTYUIOP{}"),
            ("asdfghjkl;'\\", "ASDFGHJKL:\"|"),
            ("zxcvbnm,./`", "ZXCVBNM<>?~"),
        ] {
            let row = gtk::Box::new(Orientation::Horizontal, 3);
            row.set_homogeneous(true);
            for (a, b) in lower.chars().zip(upper.chars()) {
                let key = gtk::Button::with_label(&a.to_string());
                key.set_focus_on_click(false);
                shift.connect_toggled(glib::clone!(
                    #[weak]
                    key,
                    move |s| {
                        let ch = if s.is_active() { b } else { a };
                        key.set_label(&ch.to_string());
                    }
                ));
                key.connect_clicked(glib::clone!(
                    #[weak(rename_to=form)]
                    self,
                    move |button| {
                        if let Some(text) = button.label() {
                            form.key(&text);
                        }
                    }
                ));
                row.append(&key);
            }
            keys.append(&row);
        }
        let row = gtk::Box::new(Orientation::Horizontal, 4);
        row.set_homogeneous(true);
        shift.set_focus_on_click(false);
        row.append(&shift);
        for name in ["Space", "⌫", "Enter", "Hide"] {
            let key = gtk::Button::with_label(name);
            key.set_focus_on_click(false);
            if name == "⌫" {
                key.update_property(&[gtk::accessible::Property::Label("Backspace")]);
            }
            key.connect_clicked(glib::clone!(
                #[weak(rename_to=form)]
                self,
                move |_| {
                    if name == "Hide" {
                        form.toggle_keyboard();
                    } else {
                        form.key(name);
                    }
                }
            ));
            row.append(&key);
        }
        keys.append(&row);
        keys
    }

    pub(super) fn toggle_keyboard(&self) {
        let opening = !self.keyboard.is_visible();
        self.show_options(false);
        self.keyboard.set_visible(opening);
        self.footer
            .set_visible(!self.keyboard.is_visible() && self.page.get() != Page::Username);
    }

    pub(super) fn dismiss_hint(&self) {
        self.hint_epoch.set(self.hint_epoch.get().wrapping_add(1));
        if !self.hint.text().is_empty() {
            self.hint.set_text("");
        }
    }

    // A reply from a slow helper belongs only to the prompt that requested it.
    // Editing, changing panels and starting another attempt retire that reply.
    fn run_action(
        self: &Rc<Self>,
        action: impl FnOnce(bool) -> Option<&'static str> + Send + 'static,
    ) {
        let epoch = self.hint_epoch.get();
        let preview = self.preview;
        let form = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            if let Ok(Some(message)) = gtk::gio::spawn_blocking(move || action(preview)).await
                && let Some(form) = form.upgrade()
                && form.hint_epoch.get() == epoch
            {
                form.hint.set_text(message);
            }
        });
    }

    pub(super) fn show_options(&self, open: bool) {
        if open {
            self.clear();
        } else {
            self.dismiss_hint();
        }
        self.options.set_visible(open);
        self.column.set_visible(!open);
        self.keyboard.set_visible(false);
        self.footer
            .set_visible(!open && self.page.get() != Page::Username);
        if open {
            self.options.child_focus(gtk::DirectionType::TabForward);
        } else {
            self.focus_prompt();
        }
    }

    pub(super) fn speak_prompt(self: &Rc<Self>) {
        self.show_options(false);
        // Only static guidance goes to the speech service. Never pass account
        // names, PAM messages, typed text or keyboard events.
        let guidance = match self.page.get() {
            Page::Username => "Enter your local username, then press Enter.",
            Page::Secret if self.column.has_css_class("failed") => "Sign-in failed. Try again.",
            Page::Secret if self.users.len() > 1 => {
                "Enter your secret response, then press Enter. F2 changes accounts. Control Alt F3 opens a recovery console."
            }
            Page::Secret => {
                "Enter your secret response, then press Enter. Control Alt F3 opens a recovery console."
            }
            Page::Visible => "Enter a visible response, then press Enter.",
            Page::Busy => "Please wait.",
            Page::Confirm => "Press Enter to sign in.",
            Page::Retry => "Sign-in unavailable. Control Alt F3 opens a recovery console.",
            Page::Complete => "Preview complete.",
        };
        self.run_action(move |preview| {
            if preview {
                return Some("Preview only. Speech off.");
            }
            let spoken = std::process::Command::new("/usr/bin/spd-say")
                .args(["-l", "en", guidance])
                .output()
                .is_ok_and(|r| r.status.success());
            (!spoken).then_some("Speech service unavailable.")
        });
    }

    pub(super) fn change_output(self: &Rc<Self>, action: DisplayAction) {
        self.show_options(false);
        self.run_action(move |preview| Some(controls::display(preview, action)));
    }

    fn change_layout(&self, layout: &str, loop_: &glib::MainLoop) {
        if self.page.get() == Page::Busy {
            return;
        }
        self.show_options(false);
        if self.preview {
            self.hint
                .set_text(&format!("Preview layout · {}", layout.to_uppercase()));
            return;
        }
        let Some(path) = std::env::var_os("A5OS_LAYOUT_REQUEST") else {
            return;
        };
        if request_layout(path.as_ref(), layout).is_err() {
            self.failure("Could not change layout.");
            return;
        }
        if self.reply.borrow_mut().take().is_some() {
            self.restarting.set(true);
            self.display(Page::Busy, "");
        } else {
            loop_.quit();
        }
    }
}

fn shortcut(title: &str, key: &str) -> gtk::Button {
    let row = gtk::Box::new(Orientation::Horizontal, 12);
    let label = gtk::Label::new(Some(title));
    label.set_hexpand(true);
    label.set_xalign(0.);
    row.append(&label);
    let hint = gtk::Label::new(Some(key));
    hint.add_css_class("shortcut");
    row.append(&hint);
    let button = gtk::Button::builder().child(&row).build();
    button.update_property(&[
        gtk::accessible::Property::Label(title),
        gtk::accessible::Property::KeyShortcuts(key),
    ]);
    button
}

pub(super) fn install(
    form: &Rc<Form>,
    overlay: &gtk::Overlay,
    window: &gtk::Window,
    loop_: &glib::MainLoop,
) {
    let layout = std::env::var("XKB_DEFAULT_LAYOUT").unwrap_or_else(|_| "us".into());
    let open = shortcut(&format!("{}   ·   Options", layout.to_uppercase()), "F1");
    open.add_css_class("options");
    open.set_halign(Align::End);
    open.set_valign(Align::Start);
    open.connect_clicked(glib::clone!(
        #[weak]
        form,
        move |_| form.show_options(!form.options.is_visible())
    ));
    overlay.add_overlay(&open);

    // Keep full-size touch targets where space permits. Recalculate on
    // opening so switching monitors or scale never strands the keyboard.
    form.keyboard.connect_show(glib::clone!(
        #[weak]
        window,
        #[weak]
        form,
        move |keyboard| {
            if keyboard.first_child().is_none() {
                keyboard.append(&form.keyboard());
            }
            keyboard.set_width_request((window.width() - 24).clamp(320, 676));
        }
    ));
    // Keep the drop-down, its list model and power controls off the initial
    // password path. Reuse them on subsequent visits to preserve settings.
    form.options.set_hscrollbar_policy(gtk::PolicyType::Never);
    overlay.add_overlay(&form.options);
    form.options.connect_show(glib::clone!(
        #[weak]
        window,
        #[weak]
        form,
        #[strong]
        loop_,
        move |options| {
            if options.child().is_none() {
                build_options(&form, &window, &loop_, &layout);
            }
        }
    ));
}

fn build_options(form: &Rc<Form>, window: &gtk::Window, loop_: &glib::MainLoop, layout: &str) {
    let list = gtk::Box::new(Orientation::Vertical, 2);
    list.set_halign(Align::Center);
    list.set_valign(Align::Center);
    list.set_width_request(336);
    list.add_css_class("settings");
    let layouts =
        gtk::DropDown::from_strings(&LAYOUTS.iter().map(|(_, label)| *label).collect::<Vec<_>>());
    // Named choices use the base layout. A system variant is a distinct
    // choice even if the two-letter layout code happens to match.
    let variant = std::env::var("XKB_DEFAULT_VARIANT").unwrap_or_default();
    let current = LAYOUTS
        .iter()
        .position(|(id, _)| *id == layout && variant.is_empty())
        .unwrap_or(LAYOUTS.len() - 1) as u32;
    layouts.set_selected(current);
    layouts.update_property(&[gtk::accessible::Property::Label("Physical keyboard layout")]);
    list.append(&layouts);
    let apply = gtk::Button::with_label("Apply keyboard layout");
    apply.add_css_class("apply");
    apply.set_sensitive(false);
    layouts.connect_selected_notify(glib::clone!(
        #[weak]
        apply,
        move |picker| apply.set_sensitive(picker.selected() != current)
    ));
    form.options.connect_hide(glib::clone!(
        #[weak]
        layouts,
        move |_| layouts.set_selected(current)
    ));
    apply.connect_clicked(glib::clone!(
        #[weak]
        form,
        #[weak]
        layouts,
        #[strong]
        loop_,
        move |_| {
            if let Some((id, _)) = LAYOUTS.get(layouts.selected() as usize) {
                form.change_layout(id, &loop_);
            }
        }
    ));
    list.append(&apply);
    list.append(&gtk::Separator::new(Orientation::Horizontal));
    let keyboard = shortcut("On-screen keyboard (US)", "F3");
    keyboard.connect_clicked(glib::clone!(
        #[weak]
        form,
        move |_| form.toggle_keyboard()
    ));
    list.append(&keyboard);
    let voice = shortcut("Read sign-in instructions", "F4");
    voice.connect_clicked(glib::clone!(
        #[weak]
        form,
        move |_| form.speak_prompt()
    ));
    list.append(&voice);
    let outputs = shortcut("Next display", "F6");
    outputs.connect_clicked(glib::clone!(
        #[weak]
        form,
        move |_| form.change_output(DisplayAction::Cycle)
    ));
    list.append(&outputs);
    let scale = shortcut("Display scale  1× / 2×", "F7");
    scale.connect_clicked(glib::clone!(
        #[weak]
        form,
        move |_| form.change_output(DisplayAction::Scale)
    ));
    list.append(&scale);
    let access = gtk::Box::new(Orientation::Horizontal, 0);
    access.set_homogeneous(true);
    for (name, class) in [("Large text", "large"), ("High contrast", "contrast")] {
        let button = gtk::CheckButton::with_label(name);
        button.connect_toggled(glib::clone!(
            #[weak]
            window,
            move |b| {
                if b.is_active() {
                    window.add_css_class(class);
                } else {
                    window.remove_css_class(class);
                }
            }
        ));
        access.append(&button);
    }
    list.append(&access);

    list.append(&gtk::Separator::new(Orientation::Horizontal));
    let pages = gtk::Stack::new();
    pages.set_vhomogeneous(false);
    pages.add_named(&list, Some("options"));
    install_power(form, &pages, &list);
    let done = shortcut("Return to sign-in", "Esc");
    done.connect_clicked(glib::clone!(
        #[weak]
        form,
        move |_| form.show_options(false)
    ));
    list.append(&done);
    let recovery = gtk::Label::new(Some("Recovery console · Ctrl+Alt+F3"));
    recovery.add_css_class("recovery");
    list.append(&recovery);
    form.options.set_child(Some(&pages));
}

fn power_row() -> gtk::Box {
    let row = gtk::Box::new(Orientation::Horizontal, 8);
    row.add_css_class("power");
    row.set_homogeneous(true);
    row
}

fn install_power(form: &Rc<Form>, pages: &gtk::Stack, list: &gtk::Box) {
    let actions = power_row();
    list.append(&actions);
    let question = gtk::Label::new(None);
    question.add_css_class("question");
    let confirm = gtk::Button::new();
    confirm.add_css_class("confirm");
    let choices = power_row();
    choices.append(&form.cancel_power);
    choices.append(&confirm);
    let page = gtk::Box::new(Orientation::Vertical, 24);
    page.add_css_class("settings");
    page.set_halign(Align::Center);
    page.set_valign(Align::Center);
    page.set_margin_bottom(form.options.margin_top());
    page.set_width_request(336);
    page.append(&question);
    page.append(&choices);
    pages.add_named(&page, Some("confirm"));
    let pending = Rc::new(Cell::new(None));
    for action in [Power::Restart, Power::Off] {
        let button = gtk::Button::with_label(action.label());
        button.connect_clicked(glib::clone!(
            #[weak]
            form,
            #[weak]
            pages,
            #[weak]
            question,
            #[weak]
            confirm,
            #[strong]
            pending,
            move |_| {
                pending.set(Some(action));
                question.set_text(&format!("{} this computer?", action.label()));
                confirm.set_label(action.label());
                pages.set_visible_child_name("confirm");
                form.cancel_power.grab_focus();
            }
        ));
        actions.append(&button);
    }
    form.cancel_power.connect_clicked(glib::clone!(
        #[weak]
        pages,
        move |_| pages.set_visible_child_name("options")
    ));
    // Disarm on *every* exit, including F1 or a shortcut to another panel.
    pages.connect_visible_child_notify(glib::clone!(
        #[strong]
        pending,
        move |pages| {
            if pages.visible_child_name().as_deref() != Some("confirm") {
                pending.set(None);
            }
        }
    ));
    form.options.connect_hide(glib::clone!(
        #[weak]
        pages,
        move |_| pages.set_visible_child_name("options")
    ));
    confirm.connect_clicked(glib::clone!(
        #[weak]
        form,
        move |_| {
            let Some(action) = pending.take() else { return };
            form.show_options(false);
            form.run_action(move |preview| Some(action.execute(preview)));
        }
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn layout_request_never_overwrites_an_existing_path() {
        let dir = nix::unistd::mkdtemp(&std::env::temp_dir().join("layout-test.XXXXXX")).unwrap();
        let request = dir.join("next");
        let alias = dir.join("alias");
        request_layout(&request, "dk").unwrap();
        symlink(&request, &alias).unwrap();
        for path in [&request, &alias] {
            assert_eq!(
                request_layout(path, "us").unwrap_err().kind(),
                io::ErrorKind::AlreadyExists
            );
        }
        assert_eq!(fs::read_to_string(&request).unwrap(), "dk");
        fs::remove_dir_all(dir).unwrap();
    }
}
