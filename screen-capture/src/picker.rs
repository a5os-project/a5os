use super::*;
use gtk::gdk;
use std::{cell::RefCell, rc::Rc};

#[derive(Deserialize)]
pub struct Monitor {
    width: f64,
    height: f64,
    connector: Option<String>,
    pointer: Point,
    windows: Vec<Rect>,
    mode: String,
    action: String,
}

struct Picker {
    monitor: Monitor,
    source: ImageSurface,
    start: Option<Point>,
    cursor: Point,
    keyboard: Option<usize>,
    selection: Option<Rect>,
    edit: bool,
}

impl Picker {
    fn target(&self) -> Option<Rect> {
        let m = &self.monitor;
        if let Some(start) = self.start {
            let r = Rect::between(start, self.cursor);
            if m.mode != "windows" && r.width >= 2. && r.height >= 2. && r.width * r.height >= 20. {
                return Some(r.clip(m.width, m.height));
            }
        }
        if m.mode == "region" || m.mode == "scroll" {
            return None;
        }
        let window = self
            .keyboard
            .and_then(|i| m.windows.get(i))
            .or_else(|| m.windows.iter().rev().find(|r| r.contains(self.cursor)));
        window.copied()
    }

    fn screen(&self) -> Rect {
        Rect {
            width: self.monitor.width,
            height: self.monitor.height,
            ..Rect::default()
        }
    }

    fn choose(&mut self, shift: bool) -> bool {
        self.selection = self
            .target()
            .or_else(|| (self.monitor.mode == "smart").then(|| self.screen()));
        self.edit = shift;
        self.start = None;
        self.selection.is_some()
    }

    fn pixels(&self, rect: Rect) -> Rect {
        rect.pixels(
            self.source.width() as f64 / self.monitor.width,
            self.source.height() as f64 / self.monitor.height,
        )
    }

    fn paint(&self, cr: &Paint) -> Result<()> {
        let m = &self.monitor;
        cr.save()?;
        cr.scale(
            m.width / self.source.width() as f64,
            m.height / self.source.height() as f64,
        );
        cr.set_source_surface(&self.source, 0., 0.)?;
        cr.paint()?;
        cr.restore()?;
        let (x, y) = self.cursor;
        let label = if let Some(r) = self.target() {
            cr.set_fill_rule(cairo::FillRule::EvenOdd);
            self.screen().path(cr);
            r.path(cr);
            cr.set_source_rgba(0.02, 0.03, 0.06, 0.58);
            cr.fill()?;
            r.path(cr);
            cr.set_source_rgb(1., 0.27, 0.24);
            cr.set_line_width(2.);
            cr.stroke()?;
            let px = self.pixels(r);
            format!("{} × {} px", px.width, px.height)
        } else {
            cr.set_source_rgba(1., 1., 1., 0.38);
            cr.set_line_width(1.);
            cr.move_to(x.floor() + 0.5, 0.);
            cr.line_to(x.floor() + 0.5, m.height);
            cr.move_to(0., y.floor() + 0.5);
            cr.line_to(m.width, y.floor() + 0.5);
            cr.stroke()?;
            format!("{x:.0}, {y:.0}")
        };
        let label = if m.mode == "scroll" {
            format!("Scroll · {label}")
        } else if self.edit || m.action == "edit" {
            format!("Edit · {label}")
        } else {
            label
        };
        cr.select_font_face(
            "Ubuntu Sans Mono",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Bold,
        );
        cr.set_font_size(13.);
        let width = cr.text_extents(&label)?.x_advance() + 22.;
        let left = if x + width + 20. < m.width {
            x + 16.
        } else {
            x - width - 16.
        };
        let left = left.clamp(4., (m.width - width - 4.).max(4.));
        let top = if y + 50. < m.height { y + 16. } else { y - 46. };
        cr.set_source_rgba(0.07, 0.08, 0.11, 0.96);
        cr.set_line_cap(cairo::LineCap::Round);
        cr.set_line_width(28.);
        cr.move_to(left + 14., top + 14.);
        cr.line_to(left + width - 14., top + 14.);
        cr.stroke()?;
        cr.set_source_rgb(1., 1., 1.);
        cr.move_to(left + 11., top + 19.);
        cr.show_text(&label)?;

        if self.start.is_none() {
            self.paint_hints(cr)?;
        }
        Ok(())
    }

    fn paint_hints(&self, cr: &Paint) -> Result<()> {
        let m = &self.monitor;
        let edit = if m.action == "edit" {
            ("", "Edit before export")
        } else {
            ("Shift", "Edit first")
        };
        let cancel = ("Esc", "Cancel");
        let display = ("Ctrl+A", "Full display");
        let hints: &[(&str, &str)] = match m.mode.as_str() {
            "scroll" => &[
                ("", "Drag a scrolling area"),
                ("S", "Normal capture"),
                cancel,
            ],
            "region" => &[("", "Drag an area"), edit, cancel],
            "windows" => &[
                ("Tab", "Switch window"),
                ("Enter", "Capture"),
                display,
                edit,
                cancel,
            ],
            _ => &[
                ("", "Drag an area or click a window"),
                ("Tab", "Windows"),
                display,
                edit,
                ("S", "Scroll"),
                cancel,
            ],
        };

        // Keep each key beside its description, even on a portrait display.
        cr.select_font_face(
            "Ubuntu Sans",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Normal,
        );
        cr.set_font_size(14.);
        let mut rows = vec![];
        let (mut start, mut width) = (0, 0.);
        for (i, (key, text)) in hints.iter().enumerate() {
            let item = cr.text_extents(key)?.x_advance()
                + cr.text_extents(text)?.x_advance()
                + if key.is_empty() { 0. } else { 6. };
            if i > start && width + 22. + item > m.width - 56. {
                rows.push((&hints[start..i], width));
                start = i;
                width = 0.;
            }
            width += item + if i == start { 0. } else { 22. };
        }
        rows.push((&hints[start..], width));
        let height = (rows.len() - 1) as f64 * 42.;
        let mut center = if self.cursor.1 > m.height - height - 98. {
            38.
        } else {
            m.height - height - 38.
        };
        for (row, width) in rows {
            let left = (m.width - width) / 2.;
            cr.set_source_rgba(0.10, 0.10, 0.15, 0.96);
            cr.set_line_width(36.);
            cr.move_to(left, center);
            cr.line_to(left + width, center);
            cr.stroke()?;
            cr.move_to(left, center + 5.);
            for (key, text) in row {
                if !key.is_empty() {
                    cr.set_source_rgb(1., 0.68, 0.51);
                    cr.show_text(key)?;
                    cr.rel_move_to(6., 0.);
                }
                cr.set_source_rgb(1., 1., 1.);
                cr.show_text(text)?;
                cr.rel_move_to(22., 0.);
            }
            center += 42.;
        }
        Ok(())
    }
}

pub fn run(source: ImageSurface, mut monitor: Monitor) -> Result<Option<(ImageSurface, Action)>> {
    let (window, main_loop) = window("Screen Capture");
    window.set_decorated(false);
    let area = gtk::DrawingArea::new();
    area.set_cursor_from_name(Some("crosshair"));
    window.set_child(Some(&area));
    let display = gtk::prelude::WidgetExt::display(&window);
    let output = display
        .monitors()
        .iter::<gdk::Monitor>()
        .flatten()
        .find(|m| m.connector().as_deref() == monitor.connector.as_deref());
    if let Some(m) = output {
        window.fullscreen_on_monitor(&m);
    } else {
        window.fullscreen();
    }
    monitor.windows = monitor
        .windows
        .iter()
        .map(|r| r.clip(monitor.width, monitor.height))
        .filter(|r| r.width > 0. && r.height > 0.)
        .collect();
    let state = Rc::new(RefCell::new(Picker {
        cursor: monitor.pointer,
        monitor,
        source,
        start: None,
        selection: None,
        keyboard: None,
        edit: false,
    }));
    let picker = state.clone();
    area.set_draw_func(move |_, cr, _, _| {
        if let Err(e) = picker.borrow().paint(cr) {
            eprintln!("{e}");
        }
    });
    let motion = gtk::EventControllerMotion::new();
    let picker = state.clone();
    motion.connect_motion(move |motion, x, y| {
        let mut p = picker.borrow_mut();
        p.cursor = (x, y);
        p.keyboard = None;
        motion.widget().unwrap().queue_draw();
    });
    area.add_controller(motion);
    // A drag gesture also receives the release for clicks and long drags.
    let drag = gtk::GestureDrag::new();
    let picker = state.clone();
    drag.connect_drag_begin(move |_, x, y| {
        let mut p = picker.borrow_mut();
        p.keyboard = None;
        p.start = Some((x, y));
        p.cursor = (x, y);
    });
    let picker = state.clone();
    let done = main_loop.clone();
    drag.connect_drag_end(move |drag, dx, dy| {
        let mut p = picker.borrow_mut();
        if let Some((x, y)) = p.start {
            p.cursor = (x + dx, y + dy);
            if p.choose(
                drag.current_event_state()
                    .contains(gdk::ModifierType::SHIFT_MASK),
            ) {
                done.quit();
            }
        }
    });
    area.add_controller(drag);
    let keys = gtk::EventControllerKey::new();
    let picker = state.clone();
    let view = area.clone();
    keys.connect_key_released(move |_, key, _, _| {
        let mut p = picker.borrow_mut();
        if p.selection.is_none() && matches!(key, gdk::Key::Shift_L | gdk::Key::Shift_R) {
            p.edit = false;
            view.queue_draw();
        }
    });
    let picker = state.clone();
    let done = main_loop.clone();
    keys.connect_key_pressed(move |_, key, _, mods| {
        let mut p = picker.borrow_mut();
        match key {
            gdk::Key::Escape | gdk::Key::Print => done.quit(),
            gdk::Key::Shift_L | gdk::Key::Shift_R => p.edit = true,
            gdk::Key::s => {
                p.monitor.mode = if p.monitor.mode == "scroll" {
                    "smart"
                } else {
                    "scroll"
                }
                .into();
                p.keyboard = None;
            }
            gdk::Key::a | gdk::Key::A if mods.contains(gdk::ModifierType::CONTROL_MASK) => {
                p.edit = mods.contains(gdk::ModifierType::SHIFT_MASK);
                p.monitor.mode = "smart".into();
                p.selection = Some(p.screen());
                done.quit();
            }
            gdk::Key::Return | gdk::Key::KP_Enter => {
                if p.choose(mods.contains(gdk::ModifierType::SHIFT_MASK)) {
                    done.quit();
                }
            }
            gdk::Key::Tab | gdk::Key::ISO_Left_Tab if !p.monitor.windows.is_empty() => {
                let n = p.monitor.windows.len();
                p.monitor.mode = "windows".into();
                p.keyboard = Some(if key == gdk::Key::Tab {
                    (p.keyboard.unwrap_or(0) + n - 1) % n
                } else {
                    (p.keyboard.unwrap_or(n - 1) + 1) % n
                });
            }
            _ => return glib::Propagation::Proceed,
        }
        area.queue_draw();
        glib::Propagation::Stop
    });
    window.add_controller(keys);
    window.present();
    main_loop.run();
    window.destroy();
    let p = state.borrow();
    let Some(rect) = p.selection else {
        return Ok(None);
    };
    if p.monitor.mode == "scroll" {
        reply(serde_json::json!({"scroll":rect.pixels(1.,1.)}), &[])?;
        return Ok(None);
    }
    let action = match p.monitor.action.as_str() {
        _ if p.edit => Action::Edit,
        "edit" => Action::Edit,
        "copy" => Action::Copy,
        "save" => Action::Save,
        _ => Action::Both,
    };
    Ok(Some((p.pixels(rect).crop(&p.source)?, action)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smart_picker_uses_topmost_window_or_desktop_unless_dragging() {
        let front = Rect::between((8., 4.), (20., 15.));
        let mut picker = Picker {
            monitor: Monitor {
                width: 40.,
                height: 24.,
                connector: None,
                pointer: (10., 8.),
                windows: vec![Rect::between((0., 0.), (25., 20.)), front],
                mode: "smart".into(),
                action: "both".into(),
            },
            source: ImageSurface::create(Format::Rgb24, 80, 48).unwrap(),
            cursor: (10., 8.),
            start: Some((9., 7.)),
            keyboard: None,
            selection: None,
            edit: false,
        };
        assert!(picker.choose(false));
        assert_eq!(picker.selection, Some(front));
        picker.cursor = (39., 22.);
        assert!(picker.choose(false));
        assert_eq!(picker.selection, Some(picker.screen()));
        picker.start = Some((11., 9.));
        assert!(picker.choose(true));
        assert!(picker.edit);
        assert_eq!(
            picker.pixels(picker.selection.unwrap()),
            Rect::between((22., 18.), (78., 44.))
        );
    }
}
