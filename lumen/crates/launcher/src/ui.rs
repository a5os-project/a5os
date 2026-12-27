use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use gtk::{gdk, gio, glib, pango, prelude::*};
use lumen_search::{Window, WindowIndex};

use crate::{
    APP_ID, Catalog,
    rows::{self, Row},
};

// One immutable snapshot per Super press. Nothing queries the shell while typing.
type Snapshot = Vec<(String, String, String, String, u32)>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Intent {
    Open,
    NewWindow,
}

fn action<T: glib::variant::FromVariant + 'static>(
    app: &gtk::Application,
    name: &str,
    handler: impl Fn(T) + 'static,
) {
    let action = gio::SimpleAction::new(name, Some(&T::static_variant_type()));
    action.connect_activate(move |_, param| {
        if let Some(value) = param.and_then(glib::Variant::get::<T>) {
            handler(value);
        }
    });
    app.add_action(&action);
}

pub fn run() -> glib::ExitCode {
    let app = gtk::Application::builder().application_id(APP_ID).build();
    app.connect_startup(|app| {
        let launcher = Launcher::new(app);
        // Older shell extensions can still launch apps during an upgrade.
        let legacy = launcher.clone();
        action(app, "toggle", move |deadline| {
            legacy.toggle(deadline, vec![])
        });
        let current = launcher.clone();
        action(app, "toggle-windows", move |(deadline, snapshot)| {
            current.toggle(deadline, snapshot)
        });
        for (name, intent) in [
            ("prefill", Intent::Open),
            ("prefill-new", Intent::NewWindow),
        ] {
            let launcher = launcher.clone();
            action(app, name, move |(deadline, text, submit)| {
                launcher.prefill(deadline, text, submit, intent);
            });
        }
        let quit = gio::SimpleAction::new("quit", None);
        quit.connect_activate(glib::clone!(
            #[weak]
            app,
            move |_, _| app.quit()
        ));
        app.add_action(&quit);
        app.set_accels_for_action("app.quit", &["<Control>q"]);
        app.connect_activate(move |_| launcher.present());
    });
    app.run()
}

struct Launcher {
    window: gtk::ApplicationWindow,
    entry: gtk::Entry,
    results: gio::ListStore,
    selection: gtk::SingleSelection,
    list: gtk::ListView,
    empty: gtk::Label,
    status: gtk::Label,
    catalog: RefCell<Catalog>,
    windows: RefCell<WindowIndex>,
    shortcuts: gtk::Label,
    switching: RefCell<Option<gio::Cancellable>>,
    monitor: gio::AppInfoMonitor,
    request: Cell<Option<i64>>,
    early_enter: Cell<Option<Intent>>,
    focused_at: Cell<i64>,
    initial_times: RefCell<Vec<u32>>,
    deferred: RefCell<Option<glib::SourceId>>,
}

impl Launcher {
    fn new(app: &gtk::Application) -> Rc<Self> {
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("Lumen")
            .decorated(false)
            .resizable(false)
            .default_width(620)
            .default_height(476)
            .hide_on_close(true)
            .build();
        window.add_css_class("lumen");
        let css = gtk::CssProvider::new();
        css.load_from_string(include_str!("style.css"));
        gtk::style_context_add_provider_for_display(
            &WidgetExt::display(&window),
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );

        let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
        window.set_child(Some(&body));
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        header.add_css_class("query");
        let icon = gtk::Image::from_icon_name("system-search-symbolic");
        icon.set_pixel_size(23);
        header.append(&icon);
        let entry = gtk::Entry::builder()
            .placeholder_text("Search apps and windows")
            .hexpand(true)
            .has_frame(false)
            .max_length(256)
            .build();
        entry.update_property(&[gtk::accessible::Property::Label("Search apps and windows")]);
        header.append(&entry);
        let escape = gtk::Button::with_label("Esc");
        escape.set_tooltip_text(Some("Clear or close"));
        escape.set_valign(gtk::Align::Center);
        header.append(&escape);
        body.append(&header);

        let results = gio::ListStore::new::<glib::BoxedAnyObject>();
        let selection = gtk::SingleSelection::new(Some(results.clone()));
        let list = gtk::ListView::new(Some(selection.clone()), Some(rows::factory()));
        list.set_single_click_activate(true);
        list.set_focusable(false);
        let scroller = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&scroller));
        let empty = gtk::Label::new(None);
        empty.add_css_class("dim-label");
        overlay.add_overlay(&empty);
        body.append(&overlay);

        let footer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        footer.add_css_class("footer");
        let status = gtk::Label::builder()
            .hexpand(true)
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .build();
        footer.append(&status);
        let shortcuts = gtk::Label::new(None);
        footer.append(&shortcuts);
        body.append(&footer);
        let this = Rc::new(Self {
            window,
            entry,
            results,
            selection,
            list,
            status,
            empty,
            monitor: gio::AppInfoMonitor::get(),
            request: Cell::new(None),
            early_enter: Cell::new(None),
            focused_at: Cell::new(0),
            initial_times: RefCell::default(),
            deferred: RefCell::new(None),
            catalog: RefCell::new(Catalog::load()),
            windows: RefCell::default(),
            switching: RefCell::default(),
            shortcuts,
        });
        this.wire(escape);
        WidgetExt::realize(&this.window);
        this.search(None);
        this
    }

    fn wire(self: &Rc<Self>, escape: gtk::Button) {
        let this = self;
        this.entry.connect_changed(glib::clone!(
            #[weak]
            this,
            move |_| this.search(None)
        ));
        this.entry.connect_activate(glib::clone!(
            #[weak]
            this,
            move |_| this.enter(Intent::Open)
        ));
        this.selection.connect_selected_item_notify(glib::clone!(
            #[weak]
            this,
            move |selection| {
                let item = selection
                    .selected_item()
                    .and_downcast::<glib::BoxedAnyObject>();
                this.shortcuts.set_text(
                    item.as_ref()
                        .map_or("", |item| item.borrow::<Row>().shortcuts()),
                );
            }
        ));
        this.list.connect_activate(glib::clone!(
            #[weak]
            this,
            move |_, pos| this.activate(pos, Intent::Open)
        ));
        escape.connect_clicked(glib::clone!(
            #[weak]
            this,
            move |_| this.escape()
        ));
        this.window.connect_is_active_notify(glib::clone!(
            #[weak]
            this,
            move |window| {
                if window.is_active() {
                    this.focused_at.set(glib::monotonic_time());
                } else if window.is_visible() {
                    this.dismiss();
                }
            }
        ));
        this.window.connect_close_request(glib::clone!(
            #[weak]
            this,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_| {
                this.dismiss();
                glib::Propagation::Stop
            }
        ));
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(glib::clone!(
            #[weak]
            this,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |controller, key, _, state| {
                if glib::monotonic_time() - this.focused_at.get() < 60_000
                    && this.insert_late_key(controller.current_event_time(), key, state)
                {
                    return glib::Propagation::Stop;
                }
                match key {
                    gdk::Key::Escape => this.escape(),
                    gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
                        if state.contains(gdk::ModifierType::SHIFT_MASK) =>
                    {
                        this.enter(Intent::NewWindow);
                    }
                    gdk::Key::Down | gdk::Key::Up | gdk::Key::Page_Up | gdk::Key::Page_Down => {
                        let step = match key {
                            gdk::Key::Down => 1,
                            gdk::Key::Up => -1,
                            gdk::Key::Page_Down => 6,
                            _ => -6,
                        };
                        let pos = this.selection.selected().saturating_add_signed(step);
                        this.select(pos.min(this.results.n_items().saturating_sub(1)));
                    }
                    _ => return glib::Propagation::Proceed,
                }
                glib::Propagation::Stop
            }
        ));
        this.window.add_controller(keys);

        // GIO may emit a burst while a package installs several launchers.
        let pending = Rc::new(Cell::new(false));
        this.monitor.connect_changed(glib::clone!(
            #[weak]
            this,
            move |_| {
                if pending.replace(true) {
                    return;
                }
                glib::timeout_add_local_once(
                    Duration::from_millis(120),
                    glib::clone!(
                        #[weak]
                        this,
                        #[strong]
                        pending,
                        move || {
                            pending.set(false);
                            let selected = this
                                .selection
                                .selected_item()
                                .and_downcast::<glib::BoxedAnyObject>();
                            this.catalog.replace(Catalog::load());
                            this.search(selected.as_ref());
                        }
                    ),
                );
            }
        ));
    }

    fn select(&self, pos: u32) {
        if pos < self.results.n_items() {
            self.selection.set_selected(pos);
            self.list.scroll_to(pos, gtk::ListScrollFlags::NONE, None);
        }
    }

    fn search(&self, preserve: Option<&glib::BoxedAnyObject>) {
        let catalog = self.catalog.borrow();
        let windows = self.windows.borrow();
        let query = self.entry.text();
        let hits = catalog.index.search_all(&query, &windows);
        let mut selected = 0;
        let mut items = Vec::with_capacity(hits.len());
        for hit in hits {
            let row = Row::new(hit, &catalog, &windows);
            if let Some(old) = preserve
                && row.same_target(&old.borrow::<Row>())
            {
                selected = items.len() as u32;
            }
            items.push(glib::BoxedAnyObject::new(row));
        }
        let count = items.len();
        self.results.splice(0, self.results.n_items(), &items);
        self.select(selected);
        self.empty.set_visible(count == 0);
        self.empty.set_text(if query.trim_start().starts_with('@') {
            "No matching windows. Try another title."
        } else if catalog.apps.is_empty() && windows.entries().is_empty() {
            "No visible applications installed"
        } else {
            "No matches. Try another name or keyword."
        });
        self.status.remove_css_class("error");
        if query.is_empty() && !windows.entries().is_empty() {
            self.status.set_text("@   Windows only");
        } else {
            self.status.set_text(&format!(
                "{count} result{}",
                if count == 1 { "" } else { "s" }
            ));
        }
    }

    // Mutter can deliver a queued press after a newer press during the first
    // Wayland focus change. Only correct out-of-order plain text at the end of
    // the field. Leave shortcuts, selection, editing and composition to GTK.
    fn insert_late_key(&self, time: u32, key: gdk::Key, state: gdk::ModifierType) -> bool {
        let mut times = self.initial_times.borrow_mut();
        let Some(ch) = key
            .to_unicode()
            .filter(|c| c.is_ascii_graphic() || *c == ' ')
        else {
            // The original Super press can itself arrive late. Modifier
            // events leave both the contents and their ordering intact.
            if matches!(
                key,
                gdk::Key::BackSpace
                    | gdk::Key::Delete
                    | gdk::Key::Escape
                    | gdk::Key::Left
                    | gdk::Key::Right
                    | gdk::Key::Home
                    | gdk::Key::End
            ) {
                times.clear();
            }
            return false;
        };
        let len = self.entry.text_length() as usize;
        if state.intersects(
            gdk::ModifierType::CONTROL_MASK
                | gdk::ModifierType::ALT_MASK
                | gdk::ModifierType::SUPER_MASK,
        ) || self.entry.selection_bounds().is_some()
            || self.entry.position() != len as i32
            || len < times.len()
        {
            times.clear();
            return false;
        }
        let pos = times.partition_point(|&old| time.wrapping_sub(old) as i32 >= 0);
        let later = times.len() - pos;
        times.insert(pos, time);
        if later == 0 {
            return false;
        }
        let mut offset = (len - later) as i32;
        self.entry.insert_text(&ch.to_string(), &mut offset);
        self.entry.set_position(-1);
        true
    }

    fn toggle(&self, deadline: i64, snapshot: Snapshot) {
        if glib::monotonic_time() >= deadline {
            return;
        }
        if self.window.is_visible() {
            self.dismiss();
            return;
        }
        self.request.set(Some(deadline));
        if !snapshot.is_empty() {
            let windows = snapshot
                .into_iter()
                .map(|(id, desktop_id, app_name, title, workspace)| Window {
                    id,
                    desktop_id,
                    app_name,
                    title,
                    workspace,
                })
                .collect();
            self.windows.replace(WindowIndex::new(windows));
            self.search(None);
        }
        self.present();
    }

    fn prefill(self: &Rc<Self>, deadline: i64, text: String, submit: bool, intent: Intent) {
        if self.request.get() != Some(deadline) || !self.window.is_visible() {
            return;
        }
        self.request.set(None);
        if !text.is_empty() {
            self.entry.set_text(&format!("{text}{}", self.entry.text()));
            self.entry.set_position(-1);
        }
        let early = self.early_enter.take();
        if submit {
            self.submit(intent);
        } else if let Some(intent) = early {
            self.submit(intent);
        }
    }

    fn enter(self: &Rc<Self>, intent: Intent) {
        // Never activate a partial match while a prefix is still in flight.
        if self
            .request
            .get()
            .is_some_and(|deadline| glib::monotonic_time() < deadline)
        {
            self.early_enter.set(Some(intent));
        } else {
            self.submit(intent);
        }
    }

    fn submit(self: &Rc<Self>, intent: Intent) {
        // Around a Wayland focus change GTK can receive Return before the
        // text input method commits preceding characters. Allow one frame
        // for outstanding commits only during that first burst.
        if self.request.get().is_none() && glib::monotonic_time() - self.focused_at.get() < 60_000 {
            if self.deferred.borrow().is_none() {
                let this = self;
                let id = glib::timeout_add_local_once(
                    Duration::from_millis(16),
                    glib::clone!(
                        #[weak]
                        this,
                        move || {
                            this.deferred.borrow_mut().take();
                            this.activate(this.selection.selected(), intent);
                        }
                    ),
                );
                self.deferred.replace(Some(id));
            }
        } else {
            self.activate(self.selection.selected(), intent);
        }
    }

    fn cancel_submit(&self) {
        self.early_enter.set(None);
        if let Some(id) = self.deferred.take() {
            id.remove();
        }
    }

    fn activate(self: &Rc<Self>, pos: u32, intent: Intent) {
        if self.switching.borrow().is_some() {
            return;
        }
        let Some(item) = self
            .results
            .item(pos)
            .and_downcast::<glib::BoxedAnyObject>()
        else {
            return;
        };
        let row = item.borrow::<Row>();
        if intent == Intent::Open
            && let Row::Window(window, _) = &*row
        {
            self.switch_to(&window.id);
            return;
        }
        let Some((index, app)) = row.application() else {
            self.error("This window has no installed app to launch.");
            return;
        };
        let context = WidgetExt::display(&self.window).app_launch_context();
        // Prefer an explicit desktop action, including Harbor's NewWindow.
        // For single-instance apps GIO may reuse a window on ordinary launch.
        if intent == Intent::NewWindow
            && let Some(action) = app.list_actions().into_iter().find(|a| {
                a.eq_ignore_ascii_case("new-window") || a.eq_ignore_ascii_case("newwindow")
            })
        {
            app.launch_action(&action, Some(&context));
        } else if let Err(error) = app.launch(&[], Some(&context)) {
            self.error(&format!("Could not open {}: {error}", app.display_name()));
            return;
        }
        self.catalog.borrow_mut().index.record_launch(index);
        self.dismiss();
    }

    fn switch_to(self: &Rc<Self>, id: &str) {
        let Some(bus) = self
            .window
            .application()
            .and_then(|app| app.dbus_connection())
        else {
            self.error("Window switching needs a GNOME session.");
            return;
        };
        let cancel = gio::Cancellable::new();
        self.switching.replace(Some(cancel.clone()));
        let this = self;
        bus.call(
            Some("org.gnome.Shell"),
            "/io/github/lumen/Windows",
            "io.github.lumen.Windows",
            "Activate",
            Some(&(id,).to_variant()),
            Some(&<(bool,)>::static_variant_type()),
            gio::DBusCallFlags::NO_AUTO_START,
            1000,
            Some(&cancel),
            glib::clone!(
                #[weak]
                this,
                #[strong]
                cancel,
                move |response| {
                    // A normal focus loss can dismiss us before the reply.
                    if cancel.is_cancelled() {
                        return;
                    }
                    this.switching.take();
                    match response.ok().and_then(|v| v.get::<(bool,)>()) {
                        Some((true,)) => this.dismiss(),
                        Some((false,)) => {
                            this.error("Window unavailable. Reopen Lumen to refresh.")
                        }
                        None => this.error("Could not reach GNOME Shell."),
                    }
                }
            ),
        );
    }

    fn error(&self, message: &str) {
        self.status.add_css_class("error");
        self.status.set_text(message);
        self.shortcuts.set_text("");
        self.entry.grab_focus_without_selecting();
    }

    fn escape(&self) {
        self.cancel_submit();
        if self.entry.text().is_empty() {
            self.dismiss();
        } else {
            self.entry.set_text("");
            self.entry.grab_focus();
        }
    }

    fn present(&self) {
        self.initial_times.borrow_mut().clear();
        self.focused_at.set(glib::monotonic_time());
        self.entry.grab_focus();
        self.window.present();
    }

    fn dismiss(&self) {
        self.cancel_submit();
        self.request.set(None);
        if let Some(cancel) = self.switching.take() {
            cancel.cancel();
        }
        self.window.set_visible(false);
        // Keep only the application catalog between opens, never window titles.
        let had_windows = !self.windows.take().entries().is_empty();
        if !self.entry.text().is_empty() {
            self.entry.set_text("");
        } else if had_windows || self.status.has_css_class("error") {
            self.search(None);
        } else {
            self.select(0);
        }
    }
}
