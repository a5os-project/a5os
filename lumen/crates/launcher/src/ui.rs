use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use gtk::{gdk, gio, glib, prelude::*};
use lumen_search::{Window, WindowIndex};

use crate::{
    APP_ID, Catalog,
    actions::{self, Action},
    calculate, chrome,
    clips::{self, Clips},
    files,
    rows::{self, Row},
};

// Match the row and vertical padding in style.css.
const PAGE: i32 = 6;
const ROW_HEIGHT: i32 = 50;
const LIST_PADDING: i32 = 18;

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
        crate::renderer::configure();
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
    visible: gtk::SliceListModel,
    expand: RefCell<Option<glib::SourceId>>,
    selection: gtk::SingleSelection,
    list: gtk::ListView,
    panel: gtk::Overlay,
    empty: gtk::Label,
    error: gtk::Label,
    shortcuts: gtk::Box,
    position: gtk::Label,
    primary: gtk::Label,
    secondary: gtk::Label,
    alternate: Cell<bool>,
    reviewing: Cell<bool>,
    catalog_results: Cell<bool>,
    clips: RefCell<Clips>,
    pending: RefCell<Option<glib::JoinHandle<()>>>,
    catalog: RefCell<Catalog>,
    windows: RefCell<WindowIndex>,
    switching: RefCell<Option<gio::Cancellable>>,
    monitor: gio::AppInfoMonitor,
    request: Cell<Option<i64>>,
    early_enter: Cell<Option<Intent>>,
    focused_at: Cell<i64>,
    dragging: Rc<Cell<bool>>,
    initial_times: RefCell<Vec<u32>>,
    deferred: RefCell<Option<glib::SourceId>>,
    idle_exit: Cell<Option<glib::SourceId>>,
}

impl Launcher {
    fn new(app: &gtk::Application) -> Rc<Self> {
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("App and Window Search")
            .resizable(false)
            .default_width(640)
            .hide_on_close(true)
            .build();
        chrome::style(&window);

        let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
        window.set_child(Some(&body));
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 16);
        header.add_css_class("query");
        let icon = gtk::Image::from_icon_name("system-search-symbolic");
        icon.set_pixel_size(26);
        header.append(&icon);
        let entry = gtk::Entry::builder()
            .placeholder_text("Search")
            .hexpand(true)
            .has_frame(false)
            .max_length(256)
            .build();
        entry.set_enable_undo(false);
        entry.update_property(&[gtk::accessible::Property::Label(
            "Search apps, windows, files and actions",
        )]);
        header.append(&entry);
        entry.set_secondary_icon_tooltip_text(Some("Clear search"));
        body.append(&header);

        let results = gio::ListStore::new::<glib::BoxedAnyObject>();
        let visible = gtk::SliceListModel::new(Some(results.clone()), 0, u32::MAX);
        let selection = gtk::SingleSelection::new(Some(visible.clone()));
        selection.set_autoselect(false);
        selection.set_can_unselect(true);
        let dragging = Rc::new(Cell::new(false));
        let list = gtk::ListView::new(
            Some(selection.clone()),
            Some(rows::factory(dragging.clone())),
        );
        list.set_focusable(false);
        let scroller = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .min_content_height(ROW_HEIGHT + LIST_PADDING)
            .max_content_height(PAGE * ROW_HEIGHT + LIST_PADDING)
            .build();
        let panel = gtk::Overlay::new();
        panel.add_css_class("results");
        panel.set_visible(false);
        panel.set_child(Some(&scroller));
        let empty = gtk::Label::new(None);
        empty.add_css_class("empty");
        empty.set_wrap(true);
        panel.add_overlay(&empty);
        body.append(&panel);

        let shortcuts = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        shortcuts.add_css_class("shortcuts");
        let position = gtk::Label::builder()
            .hexpand(true)
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        position.add_css_class("hint");
        shortcuts.append(&position);
        let shortcut = |key| {
            let group = gtk::Box::new(gtk::Orientation::Horizontal, 7);
            let key = gtk::Label::new(Some(key));
            key.add_css_class("keycap");
            let action = gtk::Label::new(None);
            group.append(&key);
            group.append(&action);
            shortcuts.append(&group);
            action
        };
        let primary = shortcut("Enter");
        let secondary = shortcut("Tab");
        shortcuts.set_visible(false);
        body.append(&shortcuts);

        let error = gtk::Label::new(None);
        error.add_css_class("error");
        error.set_wrap(true);
        error.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        error.set_max_width_chars(64);
        error.set_justify(gtk::Justification::Center);
        error.set_visible(false);
        body.append(&error);
        let this = Rc::new(Self {
            window,
            entry,
            results,
            visible,
            expand: RefCell::default(),
            selection,
            list,
            panel,
            error,
            shortcuts,
            position,
            primary,
            secondary,
            alternate: Cell::new(false),
            reviewing: Cell::new(false),
            catalog_results: Cell::new(false),
            clips: RefCell::default(),
            pending: RefCell::default(),
            empty,
            monitor: gio::AppInfoMonitor::get(),
            request: Cell::new(None),
            early_enter: Cell::new(None),
            focused_at: Cell::new(0),
            dragging,
            initial_times: RefCell::default(),
            deferred: RefCell::new(None),
            idle_exit: Cell::new(None),
            catalog: RefCell::new(Catalog::load()),
            windows: RefCell::default(),
            switching: RefCell::default(),
        });
        this.wire();
        // Also cover service activation with no valid request (e.g. a timeout).
        this.update_idle_exit();
        WidgetExt::realize(&this.window);
        this
    }

    // Keep rapid relaunches warm. Never discard saved snippets or take
    // copied text away from a user while Lumen still owns the clipboard.
    fn update_idle_exit(self: &Rc<Self>) {
        if let Some(id) = self.idle_exit.take() {
            id.remove();
        }
        if self.window.is_visible() || !self.clips.borrow().is_empty() {
            return;
        }
        let weak = Rc::downgrade(self);
        self.idle_exit
            .set(Some(glib::timeout_add_seconds_local_once(120, move || {
                if let Some(this) = weak.upgrade() {
                    this.idle_exit.take();
                    if !this.entry.clipboard().is_local()
                        && let Some(app) = this.window.application()
                    {
                        app.quit();
                    }
                }
            })));
    }

    fn wire(self: &Rc<Self>) {
        let this = self;
        this.list
            .vadjustment()
            .unwrap()
            .connect_value_changed(glib::clone!(
                #[weak]
                this,
                move |adjustment| {
                    if adjustment.value() > 0.0 && this.expand.borrow().is_some() {
                        this.expand_results();
                    }
                }
            ));
        this.window.connect_visible_notify(glib::clone!(
            #[weak]
            this,
            move |_| this.update_idle_exit()
        ));
        this.selection.connect_selected_item_notify(glib::clone!(
            #[weak]
            this,
            move |_| this.update_shortcuts(false)
        ));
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
        this.list.connect_activate(glib::clone!(
            #[weak]
            this,
            move |_, pos| this.activate(pos, Intent::Open)
        ));
        this.entry.connect_icon_release(glib::clone!(
            #[weak]
            this,
            move |_, _| this.escape()
        ));
        this.window.connect_is_active_notify(glib::clone!(
            #[weak]
            this,
            move |window| {
                if window.is_active() {
                    this.focused_at.set(glib::monotonic_time());
                // A native Wayland drag temporarily transfers keyboard focus.
                // Keep its source surface alive until GTK finishes the transfer.
                } else if window.is_visible() && !this.dragging.get() {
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
                    gdk::Key::Tab | gdk::Key::ISO_Left_Tab => {
                        this.update_shortcuts(!this.alternate.get())
                    }
                    gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
                        if state.contains(gdk::ModifierType::SHIFT_MASK) =>
                    {
                        this.enter(Intent::NewWindow);
                    }
                    gdk::Key::Down | gdk::Key::Up | gdk::Key::Page_Up | gdk::Key::Page_Down => {
                        let step = match key {
                            gdk::Key::Down => 1,
                            gdk::Key::Up => -1,
                            gdk::Key::Page_Down => PAGE,
                            _ => -PAGE,
                        };
                        let pos = match this.selection.selected() {
                            gtk::INVALID_LIST_POSITION => 0,
                            selected => selected.saturating_add_signed(step),
                        };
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
                            if this.catalog_results.get() {
                                this.search(selected.as_ref());
                            }
                        }
                    ),
                );
            }
        ));
    }

    fn cancel_expansion(&self) {
        if let Some(id) = self.expand.take() {
            id.remove();
        }
    }

    fn expand_results(&self) {
        self.cancel_expansion();
        self.visible.set_size(u32::MAX);
    }

    fn select(&self, pos: u32) {
        if pos >= self.visible.size() {
            self.expand_results();
        }
        if pos < self.selection.n_items() {
            self.selection.set_selected(pos);
            self.list.scroll_to(pos, gtk::ListScrollFlags::NONE, None);
        }
    }

    fn update_shortcuts(&self, alternate: bool) {
        self.alternate.set(false);
        let Some(item) = self
            .selection
            .selected_item()
            .and_downcast::<glib::BoxedAnyObject>()
        else {
            self.shortcuts.set_visible(false);
            return;
        };
        let row = item.borrow::<Row>();
        let (primary, secondary) = match &*row {
            Row::Action(action) => action.shortcuts(self.reviewing.get()),
            Row::App(..) => ("Open", Some("New window")),
            Row::Window(_, app) => ("Switch", app.is_some().then_some("New window")),
        };
        let total = self.results.n_items();
        let mut position = if total > 1 {
            format!("{} of {total}", self.selection.selected() + 1)
        } else {
            String::new()
        };
        if let Row::Window(window, _) = &*row
            && window.workspace != 0
            && self.entry.text().trim() == "@"
        {
            if !position.is_empty() {
                position.push_str("     ·     ");
            }
            let n = window.workspace;
            position.push_str(&format!("@{n} for workspace {n}"));
        }
        self.position.set_text(&position);
        self.secondary
            .parent()
            .unwrap()
            .set_visible(secondary.is_some());
        if let Some(secondary) = secondary {
            self.alternate.set(alternate);
            let (active, other) = if alternate {
                (secondary, primary)
            } else {
                (primary, secondary)
            };
            self.primary.set_text(active);
            self.secondary.set_text(other);
        } else {
            self.primary.set_text(primary);
        }
        self.shortcuts.set_visible(true);
    }

    fn search(self: &Rc<Self>, preserve: Option<&glib::BoxedAnyObject>) {
        if let Some(task) = self.pending.take() {
            task.abort();
        }
        self.catalog_results.set(false);
        self.reviewing.set(false);
        let input = self.entry.text();
        let query = input.trim();
        self.error.set_visible(false);
        self.shortcuts.set_visible(false);
        if query.is_empty() {
            // A collapsed panel must have no target for Enter or Shift+Enter.
            self.panel.set_visible(false);
            self.cancel_expansion();
            self.results.remove_all();
            self.entry.set_secondary_icon_name(None);
            return;
        }
        if let Some(term) = query.strip_prefix('/') {
            self.search_files(term.trim());
            return;
        }
        if let Some(text) = query.strip_prefix('>') {
            let text = text.trim();
            if text.is_empty() {
                self.show(vec![], "Type a command to review in Terminal", None);
            } else if input.chars().count() >= 256
                || text.chars().any(|c| {
                    c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                })
            {
                self.show(
                    vec![],
                    "Use a single line of fewer than 256 characters",
                    None,
                );
            } else {
                self.show(vec![Row::Action(Action::Terminal(text.into()))], "", None);
            }
            return;
        }
        if query.eq_ignore_ascii_case("clip")
            || query
                .get(..5)
                .is_some_and(|s| s.eq_ignore_ascii_case("clip "))
        {
            let rows = self
                .clips
                .borrow()
                .results(&query[4..])
                .into_iter()
                .map(Row::Action)
                .collect();
            self.show(rows, "No matching saved text", None);
            return;
        }
        if let Some(answer) = calculate::evaluate(query) {
            match answer {
                Ok(answer) => self.show(vec![Row::Action(Action::Copy(answer))], "", None),
                Err(message) => self.show(vec![], message, None),
            }
            return;
        }
        self.catalog_results.set(true);
        let catalog = self.catalog.borrow();
        let windows = self.windows.borrow();
        let rows = actions::shortcut(query)
            .into_iter()
            .map(Row::Action)
            .chain(
                catalog
                    .index
                    .search_all(query, &windows)
                    .into_iter()
                    .map(|hit| Row::new(hit, &catalog, &windows)),
            )
            .collect();
        let empty = if query.trim_start().starts_with('@') {
            "No matching windows"
        } else if catalog.apps.is_empty() && windows.entries().is_empty() {
            "No applications available"
        } else {
            "No matching apps or windows"
        };
        self.show(rows, empty, preserve);
    }

    fn show(self: &Rc<Self>, rows: Vec<Row>, empty: &str, preserve: Option<&glib::BoxedAnyObject>) {
        let alternate = self.alternate.get();
        let selected = preserve.and_then(|old| {
            rows.iter()
                .position(|row| row.same_target(&old.borrow::<Row>()))
        });
        let items: Vec<_> = rows.into_iter().map(glib::BoxedAnyObject::new).collect();
        // GTK binds many more rows than fit in the panel. Keep two pages
        // ready during typing, then expose the full ranking on scroll or
        // once input settles. Never delay actions or a preserved selection.
        self.cancel_expansion();
        let initial = 2 * PAGE as u32;
        let partial =
            self.catalog_results.get() && items.len() > initial as usize && preserve.is_none();
        if partial {
            self.visible.set_size(initial);
        }
        self.results.splice(0, self.results.n_items(), &items);
        if partial {
            let this = self;
            let id = glib::timeout_add_local_once(
                Duration::from_millis(120),
                glib::clone!(
                    #[weak]
                    this,
                    move || {
                        this.expand.take();
                        this.visible.set_size(u32::MAX);
                    }
                ),
            );
            self.expand.replace(Some(id));
        } else {
            self.visible.set_size(u32::MAX);
        }
        if let Some(index) = selected {
            self.select(index as u32);
        } else if preserve.is_none() {
            self.select(0);
        } else {
            self.selection.set_selected(gtk::INVALID_LIST_POSITION);
        }
        self.update_shortcuts(selected.is_some() && alternate);
        self.empty.set_visible(items.is_empty());
        self.empty.set_text(empty);
        self.entry
            .set_secondary_icon_name(Some("window-close-symbolic"));
        self.panel.set_visible(true);
    }

    // Dropping GIO futures cancels their requests. A changed query or
    // dismissal also aborts debounce timers and suppresses stale completions.
    fn run_task<T: 'static>(
        self: &Rc<Self>,
        work: impl Future<Output = Result<T, &'static str>> + 'static,
        finish: impl FnOnce(&Rc<Self>, T) + 'static,
    ) {
        let weak = Rc::downgrade(self);
        let handle = glib::spawn_future_local(async move {
            let result = work.await;
            if let Some(this) = weak.upgrade() {
                this.pending.take();
                match result {
                    Ok(value) => finish(&this, value),
                    Err(message) => this.error(message),
                }
            }
        });
        self.pending.replace(Some(handle));
    }

    fn search_files(self: &Rc<Self>, term: &str) {
        if term.chars().count() < 2 {
            self.show(vec![], "Type at least two characters after /", None);
            return;
        }
        self.show(vec![], "Searching Files…", None);
        let Some(bus) = self.window.application().and_then(|a| a.dbus_connection()) else {
            self.show(vec![], "File search needs a desktop session", None);
            return;
        };
        self.run_task(files::search(bus, term.to_owned()), |this, hits| {
            this.show(
                hits.into_iter()
                    .map(|hit| Row::Action(Action::File(hit)))
                    .collect(),
                "No matching files",
                None,
            );
        });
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
        // The Shell handoff may supply a pending Enter over D-Bus. Require
        // a local activation of the visible Save row for clipboard reads.
        if self
            .selection
            .selected_item()
            .and_downcast::<glib::BoxedAnyObject>()
            .is_some_and(|item| matches!(*item.borrow::<Row>(), Row::Action(Action::Save)))
        {
            return;
        }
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
        if self.switching.borrow().is_some() || self.pending.borrow().is_some() {
            return;
        }
        let Some(item) = self
            .selection
            .item(pos)
            .and_downcast::<glib::BoxedAnyObject>()
        else {
            return;
        };
        let row = item.borrow::<Row>();
        let alternate = self.alternate.get() && pos == self.selection.selected();
        if let Row::Action(action) = &*row {
            if intent == Intent::Open {
                self.perform(action, alternate);
            }
            return;
        }
        let intent = if alternate { Intent::NewWindow } else { intent };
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

    fn perform(self: &Rc<Self>, action: &Action, alternate: bool) {
        match action {
            Action::Copy(answer) => {
                let mut value = answer.text.clone();
                if alternate {
                    value = format!(
                        "{} = {value}",
                        self.entry.text().trim().trim_start_matches('=')
                    );
                }
                self.entry.clipboard().set_text(&value);
            }
            Action::File(file) => {
                let Some(bus) = self.window.application().and_then(|a| a.dbus_connection()) else {
                    self.error("Could not reach the desktop session.");
                    return;
                };
                let context = WidgetExt::display(&self.window)
                    .app_launch_context()
                    .upcast();
                let file = file.clone();
                self.run_task(
                    async move { file.open(bus, alternate, context).await },
                    |this, ()| this.dismiss(),
                );
                return;
            }
            Action::Cancel => {
                self.escape();
                return;
            }
            Action::Power(..) | Action::Terminal(_) if !self.reviewing.get() => {
                self.cancel_submit();
                self.catalog_results.set(false);
                self.reviewing.set(true);
                self.show(
                    vec![Row::Action(Action::Cancel), Row::Action(action.clone())],
                    "",
                    None,
                );
                let prompt = match action {
                    Action::Terminal(text) => format!("Run this command in Terminal?\n{text}"),
                    Action::Power(_, "--logout") => {
                        "Log out? GNOME will ask for confirmation.".into()
                    }
                    _ => format!(
                        "{} the computer? GNOME will ask for confirmation.",
                        action.presentation().1
                    ),
                };
                self.error(&prompt);
                return;
            }
            Action::Save => {
                self.run_task(clips::read(self.entry.clipboard()), |this, text| {
                    this.clips.borrow_mut().save(text);
                    this.search(None);
                });
                return;
            }
            Action::Clip(text) if alternate => {
                self.clips.borrow_mut().remove(text);
                self.search(None);
                return;
            }
            Action::Clip(text) => self.entry.clipboard().set_text(text),
            Action::Clear => {
                self.clips.take();
                self.search(None);
                return;
            }
            _ => {
                let target = if alternate && matches!(action, Action::Updates) {
                    &Action::Panel("Updates", "updates")
                } else {
                    action
                };
                if let Err(message) = target.launch() {
                    self.error(message);
                    return;
                }
            }
        }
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
        // The user may have cleared the search during a window switch.
        if !self.panel.is_visible() {
            return;
        }
        if self.results.n_items() == 0 {
            self.empty.set_text(message);
            return;
        }
        self.error.set_text(message);
        self.error.set_visible(true);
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
        self.windows.take();
        self.entry.set_text("");
    }
}
