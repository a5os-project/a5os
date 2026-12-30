mod cursor;
mod panel;
use crate::{
    auth::{self, Event, Outcome, Prompt},
    controls::DisplayAction,
    ipc::Answer,
};
use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender};
use futures_util::StreamExt;
use gtk::{Align, Orientation, gdk, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::mpsc::Sender,
};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Username,
    Secret,
    Visible,
    Confirm,
    Busy,
    Retry,
    Complete,
}

struct Form {
    users: Vec<String>,
    preview: bool,
    attempted: Cell<bool>,
    events: UnboundedSender<Event>,
    reply: RefCell<Option<Sender<Answer>>>,
    page: Cell<Page>,
    identity: gtk::Label,
    prompt: gtk::Label,
    password: gtk::PasswordEntry,
    plain: gtk::Entry,
    submit: gtk::Button,
    lock: gtk::Image,
    spinner: gtk::Spinner,
    footer: gtk::Box,
    other: gtk::Button,
    status: gtk::Label,
    hint: gtk::Label,
    hint_epoch: Cell<u64>,
    column: gtk::Box,
    options: gtk::ScrolledWindow,
    cancel_power: gtk::Button,
    keyboard: gtk::Box,
    restarting: Cell<bool>,
}

fn label(class: &str) -> gtk::Label {
    gtk::Label::builder()
        .css_classes([class])
        .wrap(true)
        .max_width_chars(32)
        .justify(gtk::Justification::Center)
        .build()
}

fn svg(bytes: &'static [u8]) -> gtk::Svg {
    gtk::Svg::from_bytes(&glib::Bytes::from_static(bytes))
}

// Use the reserved message row without replacing a PAM or recovery message.
fn status_area(
    password: &gtk::PasswordEntry,
    status: &gtk::Label,
    hint: &gtk::Label,
) -> gtk::Stack {
    let area = gtk::Stack::new();
    area.add_child(status);
    area.add_child(hint);
    let keyboard = password
        .display()
        .default_seat()
        .and_then(|seat| seat.keyboard());
    let caps = label("status");
    caps.add_css_class("caps");
    caps.set_accessible_role(gtk::AccessibleRole::Status);
    caps.set_text("Caps Lock is on");
    area.add_child(&caps);
    let weak_keyboard = glib::WeakRef::new();
    weak_keyboard.set(keyboard.as_ref());
    let update = glib::clone!(
        #[strong]
        weak_keyboard,
        #[weak]
        hint,
        #[weak]
        password,
        #[weak]
        status,
        #[weak]
        caps,
        #[weak]
        area,
        move || {
            area.set_visible_child(if !status.text().is_empty() {
                &status
            } else if password.is_sensitive()
                && weak_keyboard.upgrade().is_some_and(|k| k.is_caps_locked())
            {
                &caps
            } else {
                &hint
            });
        }
    );
    update();
    let on_prompt = update.clone();
    password.connect_sensitive_notify(move |_| on_prompt());
    let on_message = update.clone();
    status.connect_label_notify(move |_| on_message());
    if let Some(keyboard) = keyboard {
        keyboard.connect_caps_lock_state_notify(move |_| update());
    }
    area
}

pub fn show(
    window: &gtk::Window,
    users: Vec<String>,
    preview: bool,
    recovery: bool,
    loop_: &glib::MainLoop,
    events: UnboundedSender<Event>,
    mut incoming: UnboundedReceiver<Event>,
) {
    let overlay = gtk::Overlay::new();
    let column = gtk::Box::new(Orientation::Vertical, 0);
    column.set_halign(Align::Center);
    column.set_valign(Align::Center);
    // Balance the reserved status line and the SVG’s top inset.
    column.set_margin_top(24);
    column.set_width_request(336);
    overlay.set_child(Some(&column));
    let body = gtk::Box::new(Orientation::Vertical, 0);
    overlay.set_vexpand(true);
    body.append(&overlay);
    let keyboard = gtk::Box::new(Orientation::Vertical, 0);
    keyboard.set_visible(false);
    keyboard.set_halign(Align::Center);
    body.append(&keyboard);
    window.set_child(Some(&body));

    let wordmark = svg(include_bytes!(
        "../../packages/a5os-desktop/usr/share/backgrounds/a5os/wordmark.svg"
    ));
    let brand = gtk::Picture::for_paintable(&wordmark);
    brand.set_alternative_text(Some("A5OS"));
    brand.set_halign(Align::Center);
    brand.set_size_request(104, 73);
    brand.set_margin_start(116);
    brand.set_margin_end(116);
    brand.set_margin_bottom(28);
    column.append(&brand);
    let prompt = label("prompt");
    column.append(&prompt);

    let line = gtk::Box::new(Orientation::Horizontal, 0);
    line.add_css_class("line");
    let password = gtk::PasswordEntry::builder()
        .css_classes(["secret"])
        .hexpand(true)
        .placeholder_text("Password")
        .build();
    let plain = gtk::Entry::builder().hexpand(true).max_length(256).build();
    if WidgetExt::display(window).type_().name() == "GdkWaylandDisplay" {
        cursor::install(window, &password, &plain);
    }
    let lock = gtk::Image::from_paintable(Some(&svg(include_bytes!("lock.svg"))));
    lock.set_pixel_size(23);
    lock.set_margin_start(5);
    let submit = gtk::Button::new();
    submit.set_tooltip_text(Some("Continue (Enter)"));
    line.append(&plain);
    line.append(&submit);
    line.append(&password);
    let spinner = gtk::Spinner::builder()
        .valign(Align::Center)
        .visible(false)
        .build();
    line.append(&spinner);
    column.append(&line);
    let status = label("status");
    status.set_accessible_role(gtk::AccessibleRole::Status);
    let hint = label("status");
    hint.set_accessible_role(gtk::AccessibleRole::Status);
    column.append(&status_area(&password, &status, &hint));

    let footer = gtk::Box::new(Orientation::Horizontal, 12);
    footer.add_css_class("footer");
    footer.set_halign(Align::Center);
    footer.set_valign(Align::End);
    let identity = label("identity");
    identity.set_max_width_chars(16);
    identity.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let other = gtk::Button::with_label("F2  Other account");
    if users.len() == 1 {
        footer.set_spacing(4);
        footer.append(&gtk::Label::new(Some("Sign in as")));
    }
    footer.append(&identity);
    if users.len() > 1 {
        footer.append(&gtk::Separator::new(Orientation::Vertical));
        footer.append(&other);
    }
    overlay.add_overlay(&footer);

    if preview {
        let banner = label("preview");
        banner.set_text("Preview · Sample input only");
        banner.set_halign(Align::Start);
        banner.set_max_width_chars(48);
        banner.set_valign(Align::Start);
        overlay.add_overlay(&banner);
    }

    let form = Rc::new(Form {
        users,
        preview,
        attempted: Cell::new(false),
        events,
        reply: RefCell::default(),
        page: Cell::new(Page::Busy),
        identity,
        prompt,
        password,
        plain,
        submit,
        lock,
        spinner,
        footer,
        other,
        status,
        hint,
        hint_epoch: Cell::new(0),
        column,
        keyboard,
        cancel_power: gtk::Button::with_label("Cancel"),
        options: gtk::ScrolledWindow::builder()
            .visible(false)
            .margin_top(48)
            .build(),
        restarting: Cell::new(false),
    });
    panel::install(&form, &overlay, window, loop_);
    for input in [
        form.password.upcast_ref::<gtk::Editable>(),
        form.plain.upcast_ref(),
    ] {
        input.connect_changed(glib::clone!(
            #[weak]
            form,
            move |_| {
                form.dismiss_hint();
                form.clear_failure();
            }
        ));
    }
    form.password.connect_activate(glib::clone!(
        #[weak]
        form,
        move |_| form.submit()
    ));
    form.plain.connect_activate(glib::clone!(
        #[weak]
        form,
        move |_| form.submit()
    ));
    form.submit.connect_clicked(glib::clone!(
        #[weak]
        form,
        move |_| form.submit()
    ));
    form.other.connect_clicked(glib::clone!(
        #[weak]
        form,
        move |_| form.switch()
    ));
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.connect_key_pressed(glib::clone!(
        #[weak]
        form,
        #[strong]
        loop_,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, modifiers| {
            if modifiers.contains(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK) {
                return glib::Propagation::Proceed;
            }
            match key {
                gdk::Key::F1 => form.show_options(!form.options.is_visible()),
                gdk::Key::F3 => form.toggle_keyboard(),
                gdk::Key::F4 => form.speak_prompt(),
                gdk::Key::F6 => form.change_output(DisplayAction::Cycle),
                gdk::Key::F7 => form.change_output(DisplayAction::Scale),
                gdk::Key::Escape if form.cancel_power.is_mapped() => {
                    form.cancel_power.emit_clicked()
                }
                gdk::Key::Escape if form.options.is_visible() => form.show_options(false),
                _ if form.options.is_visible() => return glib::Propagation::Proceed,
                gdk::Key::Escape if form.keyboard.is_visible() => form.toggle_keyboard(),
                gdk::Key::F2 => form.switch(),
                gdk::Key::Escape if form.page.get() == Page::Username && form.users.len() == 1 => {
                    form.begin(&form.users[0]);
                }
                gdk::Key::Escape if preview => loop_.quit(),
                gdk::Key::Escape => form.clear(),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        }
    ));
    window.add_controller(keys);
    if let [only] = form.users.as_slice() {
        form.identity.set_text(only);
        if recovery {
            form.recovery();
        } else if preview {
            form.display(Page::Secret, "Password:");
        } else {
            form.display(Page::Busy, "");
        }
    } else {
        form.username();
    }
    let loop_ = loop_.clone();
    glib::spawn_future_local(async move {
        while let Some(event) = incoming.next().await {
            match event {
                Event::Ask(prompt, reply) => {
                    form.reply.replace(Some(reply));
                    match prompt {
                        Prompt::Secret(text) => form.display(Page::Secret, &text),
                        Prompt::Visible(text) => form.display(Page::Visible, &text),
                        Prompt::Confirm => form.display(Page::Confirm, ""),
                    }
                }
                Event::Notice(message) => {
                    form.clear_failure();
                    form.status.set_text(&message);
                }
                Event::Finished(_) if form.restarting.get() => {
                    loop_.quit();
                    break;
                }
                Event::Finished(Outcome::Started) if form.preview => {
                    form.display(Page::Complete, "Signed in · Preview only");
                    form.status.set_text("No session was started.");
                }
                Event::Finished(Outcome::Started) => {
                    loop_.quit();
                    break;
                }
                Event::Finished(Outcome::Rejected) => {
                    form.begin(&form.identity.text());
                    form.failure("Sign-in failed. Try again.");
                }
                Event::Finished(Outcome::Incompatible) => form.recovery(),
                Event::Finished(Outcome::Unavailable) => {
                    form.display(Page::Retry, "Sign-in unavailable")
                }
                Event::Finished(Outcome::Cancelled) => form.username(),
            }
        }
    });
}

impl Form {
    fn recovery(&self) {
        self.display(Page::Retry, "Desktop lock check failed");
        self.status.set_text("Recovery console · Ctrl+Alt+F3");
    }

    fn failure(&self, message: &str) {
        self.column.add_css_class("failed");
        self.status.set_text(message);
    }

    fn clear_failure(&self) {
        if self.column.has_css_class("failed") {
            self.column.remove_css_class("failed");
            self.status.set_text("");
        }
    }

    fn clear(&self) {
        self.dismiss_hint();
        self.password.set_text("");
        self.plain.set_text("");
    }

    fn display(&self, page: Page, prompt: &str) {
        self.clear();
        self.page.set(page);
        let prompt = prompt.trim();
        let standard = page == Page::Secret
            && prompt
                .trim_end_matches(':')
                .eq_ignore_ascii_case("password");
        self.prompt.set_visible(!standard && !prompt.is_empty());
        self.prompt.set_text(prompt);
        // Keep the frame still across startup, submission and retry. Only a
        // live PAM prompt accepts input, even during a very slow handoff.
        let busy = page == Page::Busy;
        if busy
            && !self.options.is_visible()
            && let Some(root) = self.column.root()
        {
            root.set_focus(None::<&gtk::Widget>);
        }
        self.password.set_sensitive(page == Page::Secret);
        self.password.set_visible(busy || page == Page::Secret);
        // GTK delays the spinner's first paint, so fast logins stay still.
        self.spinner.set_visible(busy);
        self.spinner.set_spinning(busy);
        if busy {
            self.column.add_css_class("busy");
        } else {
            self.column.remove_css_class("busy");
        }
        self.plain
            .set_visible(matches!(page, Page::Username | Page::Visible));
        self.footer.set_visible(
            page != Page::Username && !self.options.is_visible() && !self.keyboard.is_visible(),
        );
        self.other.set_sensitive(page != Page::Busy);
        self.submit.set_sensitive(page != Page::Busy);
        self.submit.set_hexpand(!matches!(
            page,
            Page::Username | Page::Visible | Page::Secret | Page::Busy
        ));
        let action = match page {
            Page::Busy => "Please wait",
            Page::Confirm => "Sign in",
            Page::Retry => "Try again",
            Page::Complete => "Restart preview",
            _ => "Continue",
        };
        self.submit
            .update_property(&[gtk::accessible::Property::Label(action)]);
        self.column
            .update_state(&[gtk::accessible::State::Busy(busy)]);
        match page {
            Page::Busy => {
                self.submit.set_child(Some(&self.lock));
                self.password.set_placeholder_text(Some("Password"));
            }
            Page::Secret => {
                self.submit.set_child(Some(&self.lock));
                let name = if standard { "Password" } else { prompt };
                self.password.set_placeholder_text(Some(if standard {
                    "Password"
                } else {
                    "Response"
                }));
                self.password
                    .update_property(&[gtk::accessible::Property::Label(name)]);
            }
            Page::Username | Page::Visible => {
                self.submit.set_label("→");
                let name = if page == Page::Username {
                    "Username"
                } else {
                    "Response"
                };
                self.plain.set_placeholder_text(Some(name));
                self.plain
                    .update_property(&[gtk::accessible::Property::Label(
                        if page == Page::Username { name } else { prompt },
                    )]);
            }
            _ => self.submit.set_label(action),
        }
        self.focus_prompt();
    }

    fn focus_prompt(&self) {
        if self.options.is_visible() || self.page.get() == Page::Busy {
            return;
        }
        match self.page.get() {
            Page::Secret => self.password.grab_focus(),
            Page::Username | Page::Visible => self.plain.grab_focus(),
            _ => self.submit.grab_focus(),
        };
    }

    fn username(&self) {
        self.clear_failure();
        self.status
            .set_text(if self.preview && self.users.len() > 1 {
                "Sample accounts: mira, leo"
            } else if self.preview {
                "Sample account: mira"
            } else {
                "Recovery console · Ctrl+Alt+F3"
            });
        self.display(Page::Username, "");
    }

    fn begin(&self, user: &str) {
        self.clear_failure();
        self.status.set_text("");
        self.identity.set_text(user);
        if self.preview {
            self.display(Page::Secret, "Password:");
        } else {
            self.display(Page::Busy, "");
            auth::begin(user.to_owned(), self.events.clone());
        }
    }

    fn switch(&self) {
        match self.page.get() {
            Page::Busy | Page::Username => (),
            _ if self.reply.borrow_mut().take().is_some() => self.display(Page::Busy, ""),
            _ => self.username(),
        }
    }

    fn submit(&self) {
        if self.options.is_visible() {
            return;
        }
        let page = self.page.get();
        match page {
            Page::Busy => (),
            Page::Username => {
                let name = self.plain.text();
                if self.users.iter().any(|u| u == name.as_str()) {
                    self.begin(&name);
                } else {
                    self.clear();
                    self.failure("Check your local username.");
                    self.plain.grab_focus();
                }
            }
            Page::Retry | Page::Complete => {
                self.attempted.set(false);
                self.begin(&self.identity.text());
            }
            _ if self.preview => {
                // Deliberately never read password text or contact a daemon.
                let outcome = if self.attempted.replace(true) {
                    Outcome::Started
                } else {
                    Outcome::Rejected
                };
                self.display(Page::Busy, "");
                self.status.set_text("");
                let events = self.events.clone();
                glib::timeout_add_local_once(std::time::Duration::from_millis(1200), move || {
                    let _ = events.unbounded_send(Event::Finished(outcome));
                });
            }
            _ => {
                let answer = match page {
                    Page::Secret => secret(&self.password),
                    Page::Visible => Answer::new(self.plain.text().to_string()),
                    _ => Answer::default(),
                };
                self.display(Page::Busy, "");
                self.status.set_text("");
                if let Some(reply) = self.reply.borrow_mut().take() {
                    let _ = reply.send(answer);
                }
            }
        }
    }
}

fn secret(entry: &gtk::PasswordEntry) -> Answer {
    use glib::translate::ToGlibPtr;
    let editable: &gtk::Editable = entry.upcast_ref();
    // gtk_editable_get_text borrows valid UTF-8 until the next edit. Copy directly
    // into the zeroizing reply to avoid gtk-rs creating an extra owned GString.
    unsafe {
        let text = gtk::ffi::gtk_editable_get_text(editable.to_glib_none().0);
        Answer::new(
            std::ffi::CStr::from_ptr(text)
                .to_string_lossy()
                .into_owned(),
        )
    }
}
