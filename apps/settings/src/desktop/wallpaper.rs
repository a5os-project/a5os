use super::{DAY, DUSK};
use crate::widgets::{error, settings};
use adw::prelude::*;
use gtk::{gdk, gdk_pixbuf::Pixbuf, gio, glib};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

const SCHEMA: &str = "org.gnome.desktop.background";
const LIGHT: &str = "picture-uri";
const DARK: &str = "picture-uri-dark";
const FIT: &str = "picture-options";

struct Scene {
    name: &'static str,
    day: &'static str,
    dusk: &'static str,
}

const SCENES: &[Scene] = &[
    Scene {
        name: "Horizon",
        day: DAY,
        dusk: DUSK,
    },
    Scene {
        name: "Ascent",
        day: "/usr/share/backgrounds/a5os/horizon-ascent-day.jpg",
        dusk: "/usr/share/backgrounds/a5os/horizon-ascent-dusk.jpg",
    },
    Scene {
        name: "Beacon",
        day: "/usr/share/backgrounds/a5os/horizon-beacon-day.jpg",
        dusk: "/usr/share/backgrounds/a5os/horizon-beacon-dusk.jpg",
    },
];

fn builtin(file: &str) -> Option<(&'static Scene, &'static str)> {
    let file = file.strip_prefix("file://")?;
    SCENES.iter().find_map(|scene| {
        [("Day", scene.day), ("Dusk", scene.dusk)]
            .into_iter()
            .find(|(_, path)| file == *path)
            .map(|(label, _)| (scene, label))
    })
}

// Share built-in textures while the cards or dialog still display them.
// Never retain a custom picture outside the dialog.
async fn artwork(path: &'static str) -> Option<gdk::Texture> {
    thread_local! {
        static CACHE: RefCell<HashMap<&'static str, glib::WeakRef<gdk::Texture>>> = RefCell::default();
    }
    if let Some(texture) = CACHE.with_borrow(|cache| cache.get(path)?.upgrade()) {
        return Some(texture);
    }
    let texture = decode(&gio::File::for_path(path)).await?;
    CACHE.with_borrow_mut(|cache| cache.insert(path, texture.downgrade()));
    Some(texture)
}

pub(super) fn style_preview(picture: &gtk::Picture, fallback: &'static str) {
    let key = if fallback == DAY { LIGHT } else { DARK };
    let prefs = gio::SettingsSchemaSource::default()
        .and_then(|source| source.lookup(SCHEMA, true))
        .filter(|schema| schema.has_key(key))
        .map(|schema| gio::Settings::new_full(&schema, gio::SettingsBackend::NONE, None));
    let selected = move |prefs: Option<&gio::Settings>| {
        prefs
            .and_then(|prefs| builtin(&prefs.string(key)))
            .map(|(scene, variant)| {
                if variant == "Day" {
                    scene.day
                } else {
                    scene.dusk
                }
            })
            .unwrap_or(fallback)
    };
    let picture_ref = picture.downgrade();
    let update = move |prefs: Option<&gio::Settings>| {
        let path = selected(prefs);
        let picture = picture_ref.clone();
        let prefs = prefs.cloned();
        glib::spawn_future_local(async move {
            let texture = match artwork(path).await {
                None if path != fallback => artwork(fallback).await,
                texture => texture,
            };
            // A new selection may have arrived while the file decoded.
            if let Some(picture) = picture.upgrade()
                && selected(prefs.as_ref()) == path
            {
                picture.set_paintable(texture.as_ref());
            }
        });
    };
    update(prefs.as_ref());
    if let Some(prefs) = prefs {
        let id = prefs.connect_changed(Some(key), move |prefs, _| update(Some(prefs)));
        let subscription = Cell::new(Some((prefs, id)));
        picture.connect_destroy(move |_| {
            if let Some((prefs, id)) = subscription.take() {
                prefs.disconnect(id);
            }
        });
    }
}

fn uri(path: &str) -> String {
    gio::File::for_path(path).uri().to_string()
}

pub(super) fn row(group: &adw::PreferencesGroup) {
    if settings(group, SCHEMA, &[LIGHT, DARK, FIT]).is_none() {
        return;
    }
    let row = adw::ActionRow::builder()
        .title("Wallpaper")
        .subtitle("Horizon, Ascent, Beacon or your own picture")
        .activatable(true)
        .build();
    row.add_prefix(&gtk::Image::from_icon_name(
        "preferences-desktop-wallpaper-symbolic",
    ));
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    row.connect_activated(|row| editor().present(Some(row)));
    group.add(&row);
}

// Keep gallery textures and at most two custom files while the dialog is open.
// GSettings delays changes on this private instance until the user applies.
struct Editor {
    draft: gio::Settings,
    dark: Cell<bool>,
    preview: gtk::Picture,
    name: gtk::Label,
    textures: RefCell<HashMap<String, gdk::Texture>>,
}

impl Editor {
    fn key(&self) -> &'static str {
        if self.dark.get() { DARK } else { LIGHT }
    }

    fn refresh(&self) {
        let file = self.draft.string(self.key());
        let mut textures = self.textures.borrow_mut();
        let paths = [
            self.draft.string(LIGHT).to_string(),
            self.draft.string(DARK).to_string(),
        ];
        textures.retain(|key, _| paths.contains(key) || builtin(key).is_some());
        let image = textures.get(file.as_str());
        self.preview.set_paintable(image);
        let title = if let Some((scene, label)) = builtin(&file) {
            format!("{} {label}", scene.name)
        } else if image.is_none() {
            "Preview unavailable".into()
        } else {
            gio::File::for_uri(&file)
                .basename()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        };
        self.name.set_label(&title);
    }

    fn choose(&self, path: &str) {
        if self.draft.string(self.key()) != path
            && let Err(e) = self.draft.set_string(self.key(), path)
        {
            error(&self.preview, "Could not select wallpaper", &e.to_string());
        }
        self.refresh();
    }
}

fn picture(height: i32) -> gtk::Picture {
    gtk::Picture::builder()
        .content_fit(gtk::ContentFit::Cover)
        .overflow(gtk::Overflow::Hidden)
        .css_classes(["landscape"])
        .height_request(height)
        .build()
}

pub(crate) fn editor() -> adw::Dialog {
    let dialog = adw::Dialog::builder()
        .title("Wallpaper")
        .content_width(558)
        .content_height(660)
        .build();
    let draft = gio::Settings::new(SCHEMA);
    draft.delay();
    let editor = Rc::new(Editor {
        draft,
        dark: Cell::new(adw::StyleManager::default().is_dark()),
        preview: picture(160),
        name: gtk::Label::builder()
            .css_classes(["heading"])
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .max_width_chars(28)
            .build(),
        textures: RefCell::new(HashMap::new()),
    });
    editor.refresh();
    dialog.connect_closed(glib::clone!(
        #[strong]
        editor,
        move |_| editor.draft.revert()
    ));
    let view = adw::ToolbarView::new();
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    let cancel = gtk::Button::with_label("Cancel");
    cancel.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        move |_| {
            dialog.close();
        }
    ));
    header.pack_start(&cancel);
    let apply = gtk::Button::builder()
        .label("Apply")
        .css_classes(["suggested-action", "a5os-primary"])
        .build();
    editor
        .draft
        .bind_property("has-unapplied", &apply, "sensitive")
        .sync_create()
        .build();
    apply.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        #[strong]
        editor,
        move |_| {
            editor.draft.apply();
            dialog.close();
        }
    ));
    header.pack_end(&apply);
    view.add_top_bar(&header);

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(14)
        .margin_start(14)
        .margin_end(14)
        .margin_bottom(18)
        .margin_top(6)
        .build();
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    editor.name.set_hexpand(true);
    editor.name.set_xalign(0.);
    top.append(&editor.name);
    let styles = gtk::Box::builder().css_classes(["linked"]).build();
    let light = gtk::ToggleButton::with_label("Light");
    let dark = gtk::ToggleButton::with_label("Dark");
    dark.set_group(Some(&light));
    if editor.dark.get() {
        dark.set_active(true)
    } else {
        light.set_active(true)
    }
    dark.connect_toggled(glib::clone!(
        #[strong]
        editor,
        move |button| {
            editor.dark.set(button.is_active());
            editor.refresh();
        }
    ));
    styles.append(&light);
    styles.append(&dark);
    top.append(&styles);
    content.append(&top);
    let frame = gtk::AspectFrame::new(0.5, 0.5, 16. / 9., false);
    frame.set_child(Some(&editor.preview));
    content.append(&frame);

    let scenes = gtk::Stack::new();
    let pairs = gtk::Stack::new();
    for scene in SCENES {
        let (cards, pair) = gallery(&editor, &view, scene);
        scenes.add_titled(&cards, Some(scene.name), scene.name);
        pairs.add_named(&pair, Some(scene.name));
    }
    if let Some((scene, _)) = builtin(&editor.draft.string(editor.key())) {
        scenes.set_visible_child_name(scene.name);
    }
    scenes
        .bind_property("visible-child-name", &pairs, "visible-child-name")
        .sync_create()
        .build();
    content.append(
        &gtk::StackSwitcher::builder()
            .stack(&scenes)
            .css_classes(["wallpaper-scenes", "linked"])
            .build(),
    );
    content.append(&scenes);
    let bottom = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    bottom.append(&pairs);
    bottom.append(&gtk::Box::builder().hexpand(true).build());
    bottom.append(&placement(&editor));
    content.append(&bottom);

    load_current(&editor);
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&content)
        .build();
    view.set_content(Some(&scroll));
    dialog.set_child(Some(&view));
    dialog
}

fn gallery(
    editor: &Rc<Editor>,
    view: &adw::ToolbarView,
    scene: &'static Scene,
) -> (gtk::Box, gtk::Button) {
    let gallery = gtk::Box::builder().spacing(10).homogeneous(true).build();
    let pair = gtk::Button::builder()
        .label(format!("Use {} Pair", scene.name))
        .sensitive(false)
        .build();
    pair.connect_clicked(glib::clone!(
        #[strong]
        editor,
        move |_| {
            for (key, path) in [(LIGHT, scene.day), (DARK, scene.dusk)] {
                if let Err(e) = editor.draft.set_string(key, &uri(path)) {
                    error(
                        &editor.preview,
                        "Could not choose wallpaper pair",
                        &e.to_string(),
                    );
                    return;
                }
            }
            editor.refresh();
        }
    ));
    for (label, path) in [("Day", scene.day), ("Dusk", scene.dusk)] {
        let button = gtk::Button::builder()
            .css_classes(["style-card"])
            .sensitive(false)
            .build();
        let card = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let image = picture(68);
        card.append(&image);
        card.append(&gtk::Label::new(Some(label)));
        button.set_child(Some(&card));
        button.connect_clicked(glib::clone!(
            #[strong]
            editor,
            move |_| editor.choose(&uri(path))
        ));
        gallery.append(&button);
        glib::spawn_future_local(glib::clone!(
            #[weak]
            button,
            #[weak]
            editor,
            #[weak]
            pair,
            async move {
                if let Some(texture) = artwork(path).await {
                    image.set_paintable(Some(&texture));
                    editor.textures.borrow_mut().insert(uri(path), texture);
                    button.set_sensitive(true);
                    pair.set_sensitive(
                        [scene.day, scene.dusk]
                            .iter()
                            .all(|p| editor.textures.borrow().contains_key(&uri(p)))
                            && [LIGHT, DARK].iter().all(|k| editor.draft.is_writable(k)),
                    );
                    editor.refresh();
                }
            }
        ));
    }
    let add = gtk::Button::builder().css_classes(["style-card"]).build();
    let custom = gtk::Box::new(gtk::Orientation::Vertical, 6);
    custom.append(
        &gtk::Image::builder()
            .icon_name("list-add-symbolic")
            .height_request(68)
            .pixel_size(28)
            .build(),
    );
    custom.append(&gtk::Label::new(Some("File…")));
    add.set_tooltip_text(Some("Choose a local picture"));
    add.set_child(Some(&custom));
    add.connect_clicked(glib::clone!(
        #[strong]
        editor,
        #[weak]
        view,
        move |button| choose_file(&editor, button, &view)
    ));
    gallery.append(&add);
    (gallery, pair)
}

fn placement(editor: &Rc<Editor>) -> gtk::DropDown {
    // Preserve a placement chosen elsewhere, including spanned backgrounds.
    let original = editor.draft.string(FIT);
    let mut labels = vec!["Crop", "Fit"];
    if !matches!(original.as_str(), "zoom" | "scaled") {
        labels.push(match original.as_str() {
            "none" => "None",
            "centered" => "Center",
            "wallpaper" => "Tile",
            "stretched" => "Stretch",
            "spanned" => "Span",
            _ => "Custom",
        });
    }
    let fit = gtk::DropDown::from_strings(&labels);
    fit.set_tooltip_text(Some("Wallpaper placement for both styles"));
    editor
        .draft
        .bind(FIT, &fit, "selected")
        .mapping(|v, _| {
            Some(
                match v.str()? {
                    "zoom" => 0u32,
                    "scaled" => 1,
                    _ => 2,
                }
                .to_value(),
            )
        })
        .set_mapping(move |v, _| {
            Some(
                match v.get::<u32>().ok()? {
                    0 => "zoom",
                    1 => "scaled",
                    2 => original.as_str(),
                    _ => return None,
                }
                .to_variant(),
            )
        })
        .build();
    let update = glib::clone!(
        #[strong]
        editor,
        move |fit: &gtk::DropDown| {
            editor.preview.set_content_fit(match fit.selected() {
                0 => gtk::ContentFit::Cover,
                1 => gtk::ContentFit::Contain,
                _ if editor.draft.string(FIT) == "stretched" => gtk::ContentFit::Fill,
                _ => gtk::ContentFit::ScaleDown,
            });
            editor
                .preview
                .set_opacity(if editor.draft.string(FIT) == "none" {
                    0.
                } else {
                    1.
                });
        }
    );
    update(&fit);
    fit.connect_selected_notify(update);
    fit
}

fn load_current(editor: &Rc<Editor>) {
    for key in [LIGHT, DARK] {
        let path = editor.draft.string(key).to_string();
        if builtin(&path).is_some() || (key == DARK && path == editor.draft.string(LIGHT)) {
            continue;
        }
        glib::spawn_future_local(glib::clone!(
            #[weak]
            editor,
            async move {
                if let Some(texture) = decode(&gio::File::for_uri(&path)).await {
                    editor.textures.borrow_mut().insert(path, texture);
                }
                editor.refresh();
            }
        ));
    }
}

async fn decode(file: &gio::File) -> Option<gdk::Texture> {
    let path = file.path()?;
    let (width, height, stride, alpha, bytes) = gio::spawn_blocking(move || {
        let meta = path.metadata().ok()?;
        if !meta.is_file() || meta.len() > 64 * 1024 * 1024 {
            return None;
        }
        let (format, w, h) = Pixbuf::file_info(&path)?;
        if !matches!(format.name()?.as_str(), "jpeg" | "png" | "webp")
            || w <= 0
            || h <= 0
            || i64::from(w) * i64::from(h) > 64_000_000
        {
            return None;
        }
        let image = Pixbuf::from_file_at_scale(path, 1024, 640, true)
            .ok()?
            .apply_embedded_orientation()?;
        Some((
            image.width(),
            image.height(),
            image.rowstride(),
            image.has_alpha(),
            image.read_pixel_bytes(),
        ))
    })
    .await
    .ok()??;
    let format = if alpha {
        gdk::MemoryFormat::R8g8b8a8
    } else {
        gdk::MemoryFormat::R8g8b8
    };
    Some(gdk::MemoryTexture::new(width, height, format, &bytes, stride as usize).upcast())
}

fn choose_file(editor: &Rc<Editor>, button: &gtk::Button, view: &adw::ToolbarView) {
    let Some(window) = button.root().and_downcast::<gtk::Window>() else {
        return;
    };
    let filter = gtk::FileFilter::new();
    for mime in ["image/jpeg", "image/png", "image/webp"] {
        filter.add_mime_type(mime)
    }
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let chooser = gtk::FileDialog::builder()
        .title("Choose Wallpaper")
        .filters(&filters)
        .build();
    glib::spawn_future_local(glib::clone!(
        #[weak]
        button,
        #[weak]
        view,
        #[strong]
        editor,
        async move {
            // Keep the target style fixed until the file has been validated.
            view.set_sensitive(false);
            let result = chooser.open_future(Some(&window)).await;
            match result {
                Ok(file) => {
                    if let Some(texture) = decode(&file).await {
                        editor
                            .textures
                            .borrow_mut()
                            .insert(file.uri().to_string(), texture);
                        editor.choose(&file.uri());
                    } else if button.is_mapped() {
                        error(
                            &button,
                            "Cannot preview this picture",
                            "Choose a local JPEG, PNG or WebP under 64 MiB and 64 megapixels.",
                        );
                    }
                }
                Err(err)
                    if button.is_mapped()
                        && !err.matches(gtk::DialogError::Dismissed)
                        && !err.matches(gtk::DialogError::Cancelled) =>
                {
                    error(&button, "Could not open file chooser", &err.to_string())
                }
                _ => (),
            }
            view.set_sensitive(true);
        }
    ));
}

#[cfg(test)]
pub(super) fn test_editor() {
    let (file, _) = gio::File::new_tmp(Some("a5os-wallpaper-XXXXXX.png")).unwrap();
    let path = file.path().unwrap();
    let context = glib::MainContext::default();
    std::fs::write(&path, b"not an image").unwrap();
    assert!(context.block_on(decode(&file)).is_none());
    let source = Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, true, 8, 320, 1280).unwrap();
    source.fill(0x302060ff);
    source.savev(&path, "png", &[]).unwrap();
    let scaled = context.block_on(decode(&file)).unwrap();
    assert_eq!((scaled.width(), scaled.height()), (160, 640));
    std::fs::remove_file(path).unwrap();

    let prefs = gio::Settings::new(SCHEMA);
    prefs.set_string(LIGHT, "file:///light.png").unwrap();
    prefs.set_string(DARK, "file:///dark.png").unwrap();
    prefs.set_string(FIT, "spanned").unwrap();
    let draft = gio::Settings::new(SCHEMA);
    draft.delay();
    let editor = Rc::new(Editor {
        draft,
        dark: Cell::new(true),
        preview: picture(160),
        name: gtk::Label::new(None),
        textures: RefCell::default(),
    });
    for scene in SCENES {
        let (_, pair) = gallery(&editor, &adw::ToolbarView::new(), scene);
        pair.emit_clicked();
        assert_eq!(editor.name.label(), format!("{} Dusk", scene.name));
        assert_eq!(editor.draft.string(LIGHT), uri(scene.day));
        assert_eq!(editor.draft.string(DARK), uri(scene.dusk));
        assert_eq!(prefs.string(LIGHT), "file:///light.png");
        editor.draft.revert();
    }
    let fit = placement(&editor);
    assert_eq!(fit.selected(), 2);
    assert!(!editor.draft.has_unapplied());
    editor.choose("file:///sample.png");
    fit.set_selected(1);
    assert_eq!(prefs.string(FIT), "spanned");
    assert_eq!(prefs.string(DARK), "file:///dark.png");
    editor.draft.revert();
    assert_eq!(editor.draft.string(DARK), "file:///dark.png");
    assert_eq!(fit.selected(), 2);
    editor.choose("file:///sample.png");
    fit.set_selected(0);
    editor.draft.apply();
    assert_eq!(prefs.string(FIT), "zoom");
    assert_eq!(prefs.string(LIGHT), "file:///light.png");
    assert_eq!(prefs.string(DARK), "file:///sample.png");
    assert_eq!(
        gio::Settings::new(SCHEMA).string(DARK),
        "file:///sample.png"
    );
}
