mod dialogs;
mod document;
mod input;
mod view;

use adw::prelude::*;
use document::{Edit, Frame, Image, Rect};
use gtk::{cairo, gdk, gio, glib};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use view::{Layout, View};

const APP_ID: &str = "org.a5os.Preview";
const MAX_WINDOWS: usize = 6;

fn main() -> glib::ExitCode {
    glib::set_application_name("Preview");
    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();
    app.connect_startup(|_| a5os_ui::init());
    app.connect_activate(|app| Viewer::open(app, None));
    app.connect_open(|app, files, _| {
        for file in files
            .iter()
            .take(MAX_WINDOWS.saturating_sub(app.windows().len()) + 1)
        {
            Viewer::open(app, Some(file));
        }
    });
    app.run()
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Tool {
    #[default]
    Pan,
    Copy,
    Crop,
    Mark,
}

#[derive(Default)]
struct State {
    path: PathBuf,
    page: u32,
    pages: Option<u32>,
    image: Option<Image>,
    surface: Option<cairo::ImageSurface>,
    undo: Option<(Image, bool)>,
    view: View,
    tool: Tool,
    selection: Option<Rect>,
    dirty: bool,
    busy: bool,
}

struct Viewer {
    window: glib::WeakRef<adw::ApplicationWindow>,
    title: adw::WindowTitle,
    overlay: adw::ToastOverlay,
    empty: adw::StatusPage,
    spinner: gtk::Spinner,
    canvas: gtk::DrawingArea,
    controls: gtk::Box,
    navigation: gtk::Box,
    page: gtk::Label,
    zoom: gtk::Button,
    state: RefCell<State>,
}

fn button(name: &str, icon: &str, tip: &str) -> gtk::Button {
    let b = a5os_ui::button(icon, tip);
    b.set_action_name(Some(&format!("win.{name}")));
    b.add_css_class("flat");
    b
}

impl Viewer {
    fn open(app: &adw::Application, file: Option<&gio::File>) {
        if app.windows().len() >= MAX_WINDOWS {
            if let Some(window) = app.active_window() {
                window.present();
                let dialog = adw::AlertDialog::new(
                    Some("Six Documents Open"),
                    Some("Close a Preview window before opening another file."),
                );
                dialog.add_response("ok", "OK");
                dialog.present(Some(&window));
            }
            return;
        }
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Preview")
            .default_width(960)
            .default_height(720)
            .build();
        a5os_ui::style_window(&window);
        let toolbar = adw::ToolbarView::new();
        let header = adw::HeaderBar::new();
        let title = adw::WindowTitle::new("Preview", "");
        header.set_title_widget(Some(&title));
        header.pack_start(&button(
            "open",
            "document-open-symbolic",
            "Open File (Ctrl+O)",
        ));
        let spinner = gtk::Spinner::new();
        header.pack_start(&spinner);
        let tools = gio::Menu::new();
        for (label, action) in [
            ("Copy Area…", "copy"),
            ("Crop Selection", "crop"),
            ("Draw Rectangle", "mark"),
            ("Resize…", "resize"),
            ("Undo Edit", "undo"),
            ("Recognize Text…", "ocr"),
            ("Export PNG Copy…", "export"),
        ] {
            tools.append(Some(label), Some(&format!("win.{action}")));
        }
        let menu = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .tooltip_text("Image Tools")
            .menu_model(&tools)
            .build();
        header.pack_end(&menu);
        header.pack_end(&button(
            "export",
            "document-save-as-symbolic",
            "Export PNG Copy (Ctrl+Shift+S)",
        ));
        header.pack_end(&button(
            "rotate",
            "object-rotate-right-symbolic",
            "Rotate Clockwise (Ctrl+R)",
        ));
        toolbar.add_top_bar(&header);

        let open = gtk::Button::builder()
            .label("Open File…")
            .halign(gtk::Align::Center)
            .action_name("win.open")
            .css_classes(["suggested-action", "pill", "a5os-primary"])
            .build();
        let empty = adw::StatusPage::builder()
            .icon_name("image-x-generic-symbolic")
            .title("Preview")
            .description("Open an image or PDF to get started.")
            .child(&open)
            .build();
        let canvas = gtk::DrawingArea::builder()
            .hexpand(true)
            .vexpand(true)
            .build();
        let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
        empty.set_vexpand(true);
        canvas.add_css_class("view");
        body.append(&empty);
        body.append(&canvas);
        toolbar.set_content(Some(&body));

        let controls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        controls.set_halign(gtk::Align::Center);
        controls.set_margin_top(6);
        controls.set_margin_bottom(6);
        controls.add_css_class("a5os-toolbar");
        let navigation = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        let page = gtk::Label::new(None);
        page.add_css_class("numeric");
        navigation.append(&button(
            "previous",
            "go-previous-symbolic",
            "Previous Page (Page Up)",
        ));
        navigation.append(&page);
        navigation.append(&button("next", "go-next-symbolic", "Next Page (Page Down)"));
        navigation.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        controls.append(&navigation);
        controls.append(&button("out", "zoom-out-symbolic", "Zoom Out (−)"));
        let zoom = gtk::Button::builder()
            .action_name("win.actual")
            .tooltip_text("Actual Size (Ctrl+1)")
            .css_classes(["flat", "numeric"])
            .build();
        controls.append(&zoom);
        controls.append(&button("in", "zoom-in-symbolic", "Zoom In (+)"));
        controls.append(&button(
            "fit",
            "zoom-fit-best-symbolic",
            "Fit to Window (Ctrl+0)",
        ));
        toolbar.add_bottom_bar(&controls);
        let overlay = adw::ToastOverlay::new();
        overlay.set_child(Some(&toolbar));
        window.set_content(Some(&overlay));
        let viewer = Rc::new(Self {
            window: window.downgrade(),
            title,
            overlay,
            empty,
            canvas,
            controls,
            navigation,
            page,
            zoom,
            spinner,
            state: RefCell::default(),
        });
        viewer.setup(app, &window);
        viewer.input(&window);
        viewer.refresh();
        window.present();
        if let Some(file) = file {
            viewer.load(file, 1, None);
        }
    }

    fn setup(self: &Rc<Self>, app: &adw::Application, window: &adw::ApplicationWindow) {
        for (name, keys) in [
            ("open", &["<Ctrl>o"][..]),
            ("close", &["<Ctrl>w"]),
            ("rotate", &["<Ctrl>r"]),
            ("out", &["minus", "<Ctrl>minus"]),
            ("in", &["plus", "equal", "<Ctrl>equal", "<Ctrl>plus"]),
            ("actual", &["<Ctrl>1"]),
            ("fit", &["<Ctrl>0"]),
            ("previous", &["Page_Up", "Left"]),
            ("next", &["Page_Down", "Right"]),
            ("export", &["<Ctrl><Shift>s"]),
            ("undo", &["<Ctrl>z"]),
            ("mark", &["m"]),
            ("crop", &["c"]),
            ("copy", &["<Ctrl>c"]),
            ("resize", &["<Ctrl>e"]),
            ("ocr", &["<Ctrl>t"]),
            ("cancel", &["Escape"]),
        ] {
            let action = gio::SimpleAction::new(name, None);
            let viewer = self.clone();
            action.connect_activate(move |_, _| viewer.action(name));
            window.add_action(&action);
            app.set_accels_for_action(&format!("win.{name}"), keys);
        }
        let weak = Rc::downgrade(self);
        self.canvas.set_draw_func(move |_, cr, _, _| {
            if let Some(viewer) = weak.upgrade() {
                viewer.draw(cr);
            }
        });
        let weak = Rc::downgrade(self);
        self.canvas.connect_resize(move |_, _, _| {
            if let Some(viewer) = weak.upgrade() {
                viewer.update_zoom();
            }
        });
    }

    fn layout(&self, state: &State) -> Layout {
        let image = state.image.as_ref().unwrap();
        state.view.layout(
            (self.canvas.width(), self.canvas.height()),
            (image.width, image.height),
        )
    }

    fn draw(&self, cr: &cairo::Context) {
        let state = self.state.borrow();
        let Some(surface) = &state.surface else {
            return;
        };
        let layout = self.layout(&state);
        cr.translate(layout.x, layout.y);
        cr.scale(layout.scale, layout.scale);
        let _ = cr.set_source_surface(surface, 0., 0.);
        let _ = cr.paint();
        if let Some(r) = state.selection {
            cr.rectangle(r.x as f64, r.y as f64, r.width as f64, r.height as f64);
            let (red, green, blue) = if state.tool == Tool::Copy {
                (0.12, 0.53, 1.)
            } else {
                (0.9, 0.24, 0.21)
            };
            cr.set_source_rgba(red, green, blue, 0.15);
            let _ = cr.fill_preserve();
            cr.set_source_rgb(red, green, blue);
            cr.set_line_width(2. / layout.scale);
            let _ = cr.stroke();
        }
    }

    fn update_zoom(&self) {
        let state = self.state.borrow();
        if state.image.is_some() {
            self.zoom
                .set_label(&format!("{:.0}%", self.layout(&state).scale * 100.));
        }
    }

    fn refresh(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let state = self.state.borrow();
        let loaded = state.image.is_some();
        self.spinner.set_spinning(state.busy);
        self.canvas.set_visible(loaded);
        self.empty.set_visible(!loaded);
        self.controls.set_visible(loaded);
        self.navigation.set_visible(state.pages.is_some());
        if let Some(count) = state.pages {
            self.page.set_label(&format!("{} / {count}", state.page));
        }
        if let Some(image) = &state.image {
            let name = state.path.file_name().unwrap_or_default().to_string_lossy();
            self.title.set_title(&name);
            let suffix = if state.dirty { " · Edited" } else { "" };
            let dimensions = format!("{} × {} px{suffix}", image.width, image.height);
            self.title.set_subtitle(match state.tool {
                Tool::Copy => "Drag to copy · Esc to cancel",
                Tool::Crop => "Drag to crop · Esc to cancel",
                Tool::Mark => "Drag to mark · Esc to cancel",
                _ => &dimensions,
            });
            self.canvas
                .set_cursor_from_name(Some(if state.tool == Tool::Pan {
                    "default"
                } else {
                    "crosshair"
                }));
            window.set_title(Some(&format!("{name} — Preview")));
        }
        for name in window.list_actions() {
            let Some(action) = window
                .lookup_action(&name)
                .and_downcast::<gio::SimpleAction>()
            else {
                continue;
            };
            action.set_enabled(match name.as_str() {
                "open" => !state.busy,
                "close" => true,
                "in" | "out" | "fit" | "actual" => loaded,
                "previous" => !state.busy && state.page > 1,
                "next" => !state.busy && state.page < state.pages.unwrap_or(1),
                "undo" => !state.busy && state.undo.is_some(),
                _ => loaded && !state.busy,
            });
        }
        self.update_zoom();
        self.canvas.queue_draw();
    }

    fn work<T: Send + 'static>(
        self: &Rc<Self>,
        task: impl FnOnce() -> Result<T, String> + Send + 'static,
        done: impl FnOnce(&Self, T) + 'static,
    ) {
        self.state.borrow_mut().busy = true;
        self.refresh();
        let viewer = self.clone();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(task)
                .await
                .unwrap_or_else(|_| Err("The operation failed.".into()));
            viewer.state.borrow_mut().busy = false;
            match result {
                Ok(value) => done(&viewer, value),
                Err(message) => viewer.error(&message),
            }
            viewer.refresh();
        });
    }

    fn error(&self, message: &str) {
        if self.state.borrow().image.is_none() {
            self.empty.set_title("Cannot Open File");
            self.empty
                .set_description(Some(&glib::markup_escape_text(message)));
        } else {
            let toast = adw::Toast::new(message);
            toast.set_use_markup(false);
            self.overlay.add_toast(toast);
        }
    }

    fn load(self: &Rc<Self>, file: &gio::File, page: u32, known_pages: Option<u32>) {
        let Some(path) = file.path() else {
            return self.error("Choose a local file or a mounted location.");
        };
        self.work(
            move || document::load(&path, page, known_pages).map(|result| (path, result)),
            move |viewer, (path, (frame, pages))| {
                *viewer.state.borrow_mut() = State {
                    path,
                    page,
                    pages,
                    ..Default::default()
                };
                viewer.display(frame);
            },
        );
    }

    fn display(&self, frame: Frame) {
        let mut state = self.state.borrow_mut();
        state.image = Some(frame.image);
        state.surface = Some(frame.surface.into_inner());
        state.view = View::default();
        state.tool = Tool::Pan;
        state.selection = None;
    }

    fn edit(self: &Rc<Self>, edit: Edit) {
        let image = self.state.borrow().image.clone().unwrap();
        let modifies = !matches!(edit, Edit::Rotate);
        self.work(
            move || image.edit(edit),
            move |viewer, frame| {
                let mut state = viewer.state.borrow_mut();
                state.undo = Some((state.image.take().unwrap(), state.dirty));
                state.dirty |= modifies;
                drop(state);
                viewer.display(frame);
            },
        );
    }

    fn copy_area(self: &Rc<Self>, area: Rect) {
        let image = self.state.borrow().image.clone().unwrap();
        self.work(
            move || image.region(area),
            |viewer, selection| {
                let Some(window) = viewer.window.upgrade() else {
                    return;
                };
                let content = gdk::ContentProvider::for_value(&selection.texture().to_value());
                if window.clipboard().set_content(Some(&content)).is_err() {
                    viewer.error("Could not copy the selection.");
                    return;
                }
                viewer.overlay.add_toast(adw::Toast::new(&format!(
                    "Copied {} × {} pixels",
                    selection.width, selection.height
                )));
            },
        );
    }

    fn action(self: &Rc<Self>, name: &str) {
        match name {
            "open" | "export" => self.choose_file(name == "export"),
            "ocr" => {
                let image = self.state.borrow().image.clone().unwrap();
                self.work(move || image.recognize(), Self::show_text);
            }
            "resize" => self.resize(),
            "copy" | "mark" | "crop" | "cancel" => {
                let mut state = self.state.borrow_mut();
                state.tool = match name {
                    "copy" => Tool::Copy,
                    "crop" => Tool::Crop,
                    "mark" => Tool::Mark,
                    _ => Tool::Pan,
                };
                state.selection = None;
                drop(state);
                self.refresh();
            }
            "undo" => {
                let (image, dirty) = self.state.borrow_mut().undo.take().unwrap();
                self.work(
                    move || document::frame(image.pixbuf()),
                    move |viewer, frame| {
                        viewer.state.borrow_mut().dirty = dirty;
                        viewer.display(frame);
                    },
                );
            }
            "close" => self.window.upgrade().unwrap().close(),
            "rotate" => self.edit(Edit::Rotate),
            "previous" | "next" => {
                let state = self.state.borrow();
                if state.dirty {
                    return self.confirm_discard(Some(name));
                }
                let page = if name == "next" {
                    state.page + 1
                } else {
                    state.page - 1
                };
                let file = gio::File::for_path(&state.path);
                let pages = state.pages;
                drop(state);
                self.load(&file, page, pages);
            }
            "in" | "out" | "fit" | "actual" => {
                let mut state = self.state.borrow_mut();
                let scale = self.layout(&state).scale;
                state.view.zoom = match name {
                    "fit" => None,
                    "actual" => Some(1.),
                    "in" => Some((scale * 1.25).min(16.)),
                    _ => Some((scale / 1.25).max(0.01)),
                };
                let ratio = state.view.zoom.unwrap_or(scale) / scale;
                state.view.pan = if matches!(name, "fit" | "actual") {
                    (0., 0.)
                } else {
                    (state.view.pan.0 * ratio, state.view.pan.1 * ratio)
                };
                drop(state);
                self.refresh();
            }
            _ => {}
        }
    }
}
