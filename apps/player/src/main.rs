mod mpris;
mod mpv;

use gtk::{
    Orientation::{Horizontal, Vertical},
    gdk, gio, glib,
    prelude::*,
};
use mpv::{Engine, Update};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

thread_local! {
    static ACTIVE: RefCell<Option<Rc<Player>>> = const { RefCell::new(None) };
}

fn active(f: impl FnOnce(&Player)) {
    if let Some(player) = ACTIVE.with_borrow(Clone::clone) {
        f(&player);
    }
}

fn action(icon: &str, tip: &str, handler: impl Fn(&Player) + 'static) -> gtk::Button {
    let button = a5os_ui::button(icon, tip);
    button.add_css_class("flat");
    button.connect_clicked(move |_| active(&handler));
    button
}

fn clock(seconds: f64) -> String {
    let s = seconds as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

struct Player {
    engine: Engine,
    bus: Option<gio::DBusConnection>,
    track: Cell<u64>,
    duration: Cell<f64>,
    position: Cell<f64>,
    index: Cell<i64>,
    count: Cell<i64>,
    window: gtk::ApplicationWindow,
    video: gtk::GLArea,
    title: gtk::Label,
    status: gtk::Box,
    controls: gtk::Box,
    seek: gtk::Scale,
    elapsed: gtk::Label,
    total: gtk::Label,
    play: gtk::Button,
    mute: gtk::Button,
    volume: gtk::Scale,
    fullscreen: gtk::Button,
    compact: gtk::Button,
    previous_size: Cell<Option<(i32, i32)>>,
    loaded: Cell<bool>,
    has_video: Cell<bool>,
    paused: Cell<bool>,
    eof: Cell<bool>,
}

impl Player {
    fn new(app: &gtk::Application, engine: Engine) -> Self {
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("Player")
            .default_width(900)
            .default_height(630)
            .build();
        a5os_ui::style_window(&window);
        window.set_icon_name(Some("org.a5os.Player"));
        let header = a5os_ui::header("Player");
        let title = gtk::Label::new(Some("Player"));
        title.add_css_class("heading");
        title.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        header.set_title_widget(Some(&title));
        header.pack_start(&action(
            "document-open-symbolic",
            "Open media (Ctrl+O)",
            |p| p.choose(false),
        ));
        let fullscreen = action(
            "view-fullscreen-symbolic",
            "Fullscreen (F)",
            Self::toggle_fullscreen,
        );
        header.pack_end(&fullscreen);
        let compact = action(
            "view-restore-symbolic",
            "Compact mode (P)",
            Self::toggle_compact,
        );
        header.pack_end(&compact);
        window.set_titlebar(Some(&header));

        let layout = gtk::Box::new(Vertical, 0);
        let overlay = gtk::Overlay::builder().vexpand(true).build();
        let video = gtk::GLArea::builder()
            // GTK can negotiate an EGL/GLES context on Wayland even when desktop GL is unavailable.
            .allowed_apis(gdk::GLAPI::GL | gdk::GLAPI::GLES)
            .auto_render(false)
            .build();
        video.connect_realize(|area| {
            area.make_current();
            active(|p| {
                let result = match area.error() {
                    Some(error) => Err(error.to_string()),
                    None => p.engine.attach(),
                };
                if let Err(message) = result {
                    p.error(&message);
                }
            });
        });
        video.connect_unrealize(|area| {
            area.make_current();
            active(|p| p.engine.detach());
        });
        video.connect_render(|_, _| {
            active(|p| {
                if let Err(message) = p.engine.draw() {
                    p.error(&message);
                }
            });
            glib::Propagation::Stop
        });
        let click = gtk::GestureClick::new();
        click.connect_released(|_, count, _, _| {
            if count == 2 {
                active(Self::toggle_fullscreen);
            }
        });
        video.add_controller(click);
        overlay.set_child(Some(&video));
        let status = gtk::Box::new(Vertical, 0);
        status.add_css_class("player-status");
        overlay.add_overlay(&status);
        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        drop.connect_drop(|_, value, _, _| {
            let Ok(files) = value.get::<gdk::FileList>() else {
                return false;
            };
            active(|p| p.open(&files.files()));
            true
        });
        overlay.add_controller(drop);
        layout.append(&overlay);

        let controls = gtk::Box::new(Horizontal, 6);
        controls.add_css_class("player-controls");
        controls.set_margin_start(12);
        controls.set_margin_end(12);
        controls.set_margin_top(9);
        controls.set_margin_bottom(9);
        let play = action(
            "media-playback-start-symbolic",
            "Play (Space)",
            Self::toggle,
        );
        play.set_css_classes(&[
            "circular",
            "suggested-action",
            "a5os-primary",
            "player-toggle",
        ]);
        let elapsed = gtk::Label::new(Some("0:00"));
        let total = gtk::Label::new(Some("0:00"));
        elapsed.add_css_class("numeric");
        total.add_css_class("numeric");
        total.add_css_class("dim-label");
        let seek = gtk::Scale::with_range(Horizontal, 0., 1., 0.1);
        seek.set_hexpand(true);
        seek.update_property(&[gtk::accessible::Property::Label("Playback position")]);
        seek.connect_change_value(|_, _, value| {
            active(|p| p.command(&["seek", &value.to_string(), "absolute"]));
            glib::Propagation::Proceed
        });
        let mute = action("audio-volume-high-symbolic", "Mute (M)", |p| {
            p.command(&["cycle", "mute"])
        });
        let volume = gtk::Scale::with_range(Horizontal, 0., 100., 1.);
        volume.set_width_request(95);
        volume.update_property(&[gtk::accessible::Property::Label("Volume")]);
        volume.connect_change_value(|_, _, value| {
            active(|p| p.command(&["set", "volume", &value.to_string()]));
            glib::Propagation::Proceed
        });
        controls.append(&action(
            "media-seek-backward-symbolic",
            "Back 10 seconds (←)",
            |p| p.jump(-10.),
        ));
        controls.append(&play);
        controls.append(&action(
            "media-seek-forward-symbolic",
            "Forward 10 seconds (→)",
            |p| p.jump(10.),
        ));
        controls.append(&elapsed);
        controls.append(&seek);
        controls.append(&total);
        controls.append(&mute);
        controls.append(&volume);
        let subs = gtk::MenuButton::builder()
            .icon_name("media-view-subtitles-symbolic")
            .tooltip_text("Subtitles")
            .build();
        subs.add_css_class("flat");
        let popover = gtk::Popover::new();
        let options = gtk::Box::new(Vertical, 3);
        for (text, handler) in [
            (
                "Show or hide subtitles",
                (|p: &Player| p.command(&["cycle", "sub-visibility"])) as fn(&Player),
            ),
            ("Next subtitle track", |p| p.command(&["cycle", "sub"])),
            ("Open subtitles…", |p| p.choose(true)),
        ] {
            let item = gtk::Button::with_label(text);
            item.add_css_class("flat");
            let weak = popover.downgrade();
            item.connect_clicked(move |_| {
                if let Some(menu) = weak.upgrade() {
                    menu.popdown();
                }
                active(handler);
            });
            options.append(&item);
        }
        popover.set_child(Some(&options));
        subs.set_popover(Some(&popover));
        controls.append(&subs);
        layout.append(&controls);
        window.set_child(Some(&layout));

        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(|_, key, _, mods| {
            let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
            match key {
                gdk::Key::o if ctrl => active(|p| p.choose(false)),
                gdk::Key::q if ctrl => active(|p| p.window.close()),
                gdk::Key::p => active(Self::toggle_compact),
                gdk::Key::f => active(Self::toggle_fullscreen),
                gdk::Key::Escape => active(|p| {
                    if p.window.is_fullscreen() {
                        p.window.unfullscreen();
                    } else if p.previous_size.get().is_some() {
                        p.toggle_compact();
                    }
                }),
                gdk::Key::space => active(Self::toggle),
                gdk::Key::Left => active(|p| p.jump(-10.)),
                gdk::Key::Right => active(|p| p.jump(10.)),
                gdk::Key::m => active(|p| p.command(&["cycle", "mute"])),
                gdk::Key::s => active(|p| p.command(&["cycle", "sub-visibility"])),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        window.add_controller(keys);
        window.connect_fullscreened_notify(|w| {
            active(|p| {
                p.controls.set_visible(
                    p.loaded.get() && p.previous_size.get().is_none() && !w.is_fullscreen(),
                );
                p.fullscreen.set_icon_name(if w.is_fullscreen() {
                    "view-restore-symbolic"
                } else {
                    "view-fullscreen-symbolic"
                });
            })
        });
        let player = Self {
            engine,
            bus: app.dbus_connection(),
            track: Cell::new(0),
            duration: Cell::new(0.),
            position: Cell::new(0.),
            index: Cell::new(0),
            count: Cell::new(0),
            window,
            title,
            video,
            status,
            controls,
            seek,
            elapsed,
            total,
            play,
            mute,
            volume,
            fullscreen,
            compact,
            previous_size: Cell::new(None),
            loaded: Cell::new(false),
            has_video: Cell::new(false),
            paused: Cell::new(true),
            eof: Cell::new(false),
        };
        player.idle();
        player
    }

    fn show(&self, icon: &str, title: &str, message: &str, open: bool) {
        while let Some(child) = self.status.first_child() {
            self.status.remove(&child);
        }
        let view = a5os_ui::empty_state(icon, title, message);
        self.status.append(&view);
        if open {
            let button = gtk::Button::with_label("Open Media…");
            button.set_css_classes(&["suggested-action", "a5os-primary", "pill"]);
            button.set_halign(gtk::Align::Center);
            button.connect_clicked(|_| active(|p| p.choose(false)));
            view.append(&button);
        }
        self.status.set_visible(true);
    }

    fn idle(&self) {
        self.loaded.set(false);
        if self.previous_size.get().is_some() {
            self.toggle_compact();
        }
        self.window.unfullscreen();
        self.compact.set_sensitive(false);
        self.title.set_label("Player");
        self.controls.set_visible(false);
        self.show(
            "video-x-generic-symbolic",
            "Player",
            "Open a video or audio file to begin.",
            true,
        );
    }

    fn error(&self, message: &str) {
        if self.previous_size.get().is_some() {
            self.toggle_compact();
        }
        self.loaded.set(false);
        self.title.set_label("Player");
        self.compact.set_sensitive(false);
        self.controls.set_visible(false);
        self.window.unfullscreen();
        self.show(
            "dialog-warning-symbolic",
            "Unable to play media",
            message,
            true,
        );
    }

    fn toggle_compact(&self) {
        if let Some((w, h)) = self.previous_size.take() {
            self.window.set_default_size(w, h);
            self.compact.set_tooltip_text(Some("Compact mode (P)"));
            self.controls.set_visible(self.loaded.get());
        } else if self.loaded.get() && !self.window.is_fullscreen() {
            self.previous_size
                .set(Some((self.window.width(), self.window.height())));
            self.controls.set_visible(false);
            self.window.unmaximize();
            self.window.set_default_size(420, 285);
            self.compact.set_tooltip_text(Some("Restore player (P)"));
        }
    }

    fn toggle_fullscreen(&self) {
        if self.window.is_fullscreen() {
            self.window.unfullscreen()
        } else {
            self.window.fullscreen()
        }
    }

    fn command(&self, args: &[&str]) {
        if let Err(message) = self.engine.command(args) {
            self.error(&message);
        }
    }

    fn choose(&self, subtitles: bool) {
        let dialog = gtk::FileDialog::builder()
            .title(if subtitles {
                "Open subtitles"
            } else {
                "Open media"
            })
            .build();
        dialog.open(Some(&self.window), gio::Cancellable::NONE, move |result| {
            if let Ok(file) = result {
                active(|p| {
                    if subtitles {
                        if let Some(path) = file.path() {
                            p.command(&["sub-add", &path.to_string_lossy(), "select"]);
                            p.command(&["set", "sub-visibility", "yes"]);
                        }
                    } else {
                        p.open(&[file]);
                    }
                });
            }
        });
    }

    fn open(&self, files: &[gio::File]) {
        if files.is_empty() {
            return;
        }
        self.loaded.set(false);
        self.position.set(0.);
        self.elapsed.set_label("0:00");
        self.seek.set_value(0.);
        self.status.set_visible(false);
        self.controls.set_visible(false);
        for (i, file) in files.iter().enumerate() {
            let Some(path) = file.path() else {
                self.error("Choose a local file.");
                return;
            };
            self.command(&[
                "loadfile",
                &path.to_string_lossy(),
                if i == 0 { "replace" } else { "append-play" },
            ]);
        }
        self.command(&["set", "pause", "no"]);
    }

    fn resume(&self) {
        if self.eof.get() {
            self.command(&["seek", "0", "absolute"]);
        }
        self.command(&["set", "pause", "no"]);
    }

    fn toggle(&self) {
        if !self.loaded.get() {
            self.choose(false);
        } else if self.paused.get() || self.eof.get() {
            self.resume();
        } else {
            self.command(&["set", "pause", "yes"]);
        }
    }

    fn jump(&self, seconds: f64) {
        if self.loaded.get() {
            self.command(&["seek", &seconds.to_string(), "relative"]);
        }
    }

    fn drain(&self) {
        let mut changed = false;
        let mut seeked = false;
        while let Some(update) = self.engine.next() {
            changed |= !matches!(update, Update::Time(_) | Update::Restarted);
            match update {
                Update::Restarted => seeked = true,
                Update::Index(value) => self.index.set(value),
                Update::Count(value) => self.count.set(value),
                Update::Loaded => {
                    self.loaded.set(true);
                    self.track.set(self.track.get() + 1);
                    self.compact.set_sensitive(true);
                    self.controls.set_visible(
                        self.previous_size.get().is_none() && !self.window.is_fullscreen(),
                    );
                    self.media_view();
                }
                Update::Error(message) => self.error(&message),
                Update::CommandError(message) => {
                    if self.loaded.get() {
                        gtk::AlertDialog::builder()
                            .message("Could not complete the action")
                            .detail(&message)
                            .build()
                            .show(Some(&self.window));
                    } else {
                        self.error(&message);
                    }
                }
                Update::Video(value) => {
                    self.has_video.set(value);
                    self.media_view();
                }
                Update::Title(text) => {
                    self.title.set_label(&text);
                    self.media_view();
                }
                Update::Paused(value) => {
                    self.paused.set(value);
                    self.play_icon();
                }
                Update::Eof(value) => {
                    self.eof.set(value);
                    self.play_icon();
                }
                Update::Muted(value) => self.mute.set_icon_name(if value {
                    "audio-volume-muted-symbolic"
                } else {
                    "audio-volume-high-symbolic"
                }),
                Update::Volume(value) => self.volume.set_value(value),
                Update::Time(value) => {
                    if self.position.replace(value) as u64 != value as u64 {
                        self.elapsed.set_label(&clock(value));
                    }
                    self.seek.set_value(value);
                }
                Update::Duration(value) => {
                    self.duration.set(value);
                    self.total.set_label(&clock(value));
                    self.seek.set_range(0., value.max(0.1));
                    self.seek.set_value(self.position.get());
                }
            }
        }
        if changed {
            mpris::changed(self);
        }
        if seeked {
            mpris::seeked(self);
        }
    }

    fn media_view(&self) {
        if self.loaded.get() {
            if self.has_video.get() {
                self.status.set_visible(false);
            } else {
                self.show(
                    "audio-x-generic-symbolic",
                    "Now playing",
                    &self.title.label(),
                    false,
                );
            }
        }
    }

    fn play_icon(&self) {
        if self.paused.get() || self.eof.get() {
            self.play
                .update_property(&[gtk::accessible::Property::Label("Play")]);
            self.play.set_icon_name("media-playback-start-symbolic");
            self.play.set_tooltip_text(Some("Play (Space)"));
        } else {
            self.play
                .update_property(&[gtk::accessible::Property::Label("Pause")]);
            self.play.set_icon_name("media-playback-pause-symbolic");
            self.play.set_tooltip_text(Some("Pause (Space)"));
        }
    }
}

fn show(app: &gtk::Application, files: &[gio::File]) {
    if ACTIVE.with_borrow(Option::is_none) {
        let engine = match Engine::new() {
            Ok(engine) => engine,
            Err(error) => {
                let window = gtk::ApplicationWindow::builder()
                    .application(app)
                    .title("Player")
                    .build();
                window.set_child(Some(&a5os_ui::empty_state(
                    "dialog-error-symbolic",
                    "Player couldn't start",
                    &error,
                )));
                window.present();
                return;
            }
        };
        let player = Rc::new(Player::new(app, engine));
        if let Some(bus) = &player.bus
            && let Err(error) = mpris::register(bus)
        {
            eprintln!("Media keys unavailable: {error}");
        }
        ACTIVE.set(Some(player));
    }
    active(|p| {
        p.window.present();
        if !files.is_empty() {
            p.open(files);
        }
    });
}

fn main() -> glib::ExitCode {
    // libmpv requires LC_NUMERIC=C even in locales that use decimal commas.
    gtk::disable_setlocale();
    let app = gtk::Application::builder()
        .application_id("org.a5os.Player")
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();
    app.connect_startup(|_| {
        a5os_ui::init();
        let css = gtk::CssProvider::new();
        css.load_from_string(".player-status { background-color: var(--window-bg-color); } window.a5os button.a5os-primary.player-toggle { min-width: 32px; min-height: 32px; padding: 2px; border-radius: 50%; }");
        gtk::style_context_add_provider_for_display(&gdk::Display::default().unwrap(),&css,gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    });
    app.connect_activate(|app| show(app, &[]));
    app.connect_open(|app, files, _| show(app, files));
    app.connect_shutdown(|_| ACTIVE.set(None));
    app.run()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn elapsed_time_uses_hours_only_when_needed() {
        assert_eq!(clock(-1.), "0:00");
        assert_eq!(clock(59.99), "0:59");
        assert_eq!(clock(60.), "1:00");
        assert_eq!(clock(3599.8), "59:59");
        assert_eq!(clock(3661.), "1:01:01");
    }
}
