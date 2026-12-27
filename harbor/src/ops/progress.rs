//! Workers overwrite a single snapshot. Large directory walks and per-chunk
//! callbacks cannot flood the GTK main context or block on a hidden popover.
use super::*;
use std::sync::{Arc, Mutex};

#[derive(Default, Clone)]
pub(super) struct Tracker(Arc<Mutex<Reading>>);

#[derive(Default, Clone)]
struct Reading {
    name: String,
    position: usize,
    items: usize,
    bytes: u64,
    size: u64,
    verifying: bool,
}

impl Reading {
    fn fraction(&self) -> Option<f64> {
        (self.size > 0).then(|| (self.bytes as f64 / self.size as f64).min(1.0))
    }

    fn detail(&self) -> String {
        let amount = glib::format_size(self.bytes);
        if let Some(fraction) = self.fraction() {
            format!(
                "{amount} of {}   ·   {:.0}%",
                glib::format_size(self.size),
                fraction * 100.
            )
        } else if self.bytes > 0 {
            format!("{amount} processed")
        } else {
            "Working…".into()
        }
    }
}

impl Tracker {
    fn lock(&self) -> std::sync::MutexGuard<'_, Reading> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub(super) fn item(&self, position: usize, items: usize) {
        let mut current = self.lock();
        current.position = position;
        current.items = items;
    }
    pub(super) fn begin(&self, file: &File, size: u64, verifying: bool) {
        let display = file
            .basename()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| file.parse_name().to_string());
        let mut current = self.lock();
        current.name = display;
        current.verifying = verifying;
        current.size = size;
        current.bytes = 0;
    }
    pub(super) fn set_size(&self, size: u64) {
        self.lock().size = size;
    }
    pub(super) fn advance(&self, n: usize) {
        let mut current = self.lock();
        current.bytes = current.bytes.saturating_add(n as u64);
    }
    pub(super) fn report(&self, bytes: i64, total: i64) {
        let mut current = self.lock();
        current.bytes = bytes.max(0) as u64;
        if total > 0 {
            current.size = total as u64;
        }
    }
}

/// Keeps cancellation responsive while tar requests chunks from a file.
pub(super) struct Counted<'a, R> {
    pub job: &'a Job,
    pub source: R,
}
impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.job.cancel.is_cancelled() {
            return Err(std::io::Error::other("Cancelled"));
        }
        let n = self.source.read(buf)?;
        self.job.tracker.advance(n);
        Ok(n)
    }
}

fn action_name(action: &str) -> &'static str {
    match action {
        "move" => "Moving",
        "transfer" | "duplicate" => "Copying",
        "compress" => "Compressing",
        "extract" => "Extracting",
        "empty-trash" => "Emptying Trash",
        "delete" => "Deleting",
        "trash" => "Moving to Trash",
        "rename" => "Renaming",
        "restore" => "Restoring",
        "undo" => "Undoing",
        "redo" => "Redoing",
        _ => "Working",
    }
}

pub(super) struct Display {
    button: gtk::MenuButton,
    popover: gtk::Popover,
    panel: gtk::Box,
    heading: gtk::Label,
    filename: gtk::Label,
    detail: gtk::Label,
    bar: gtk::ProgressBar,
    cancel_button: gtk::Button,
    cancel: Cancellable,
    title: &'static str,
    detached: Option<gtk::Window>,
    started: std::time::Instant,
}

impl Display {
    pub(super) fn new(button: &gtk::MenuButton, action: &str, cancel: &Cancellable) -> Self {
        let panel = gtk::Box::new(gtk::Orientation::Vertical, 10);
        panel.set_size_request(295, -1);
        panel.set_margin_top(14);
        panel.set_margin_bottom(14);
        panel.set_margin_start(14);
        panel.set_margin_end(14);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let heading = gtk::Label::builder()
            .css_classes(["heading"])
            .xalign(0.)
            .hexpand(true)
            .build();
        let cancel_button = gtk::Button::builder()
            .icon_name("process-stop-symbolic")
            .tooltip_text("Cancel operation")
            .css_classes(["circular"])
            .build();
        let stop = cancel.clone();
        cancel_button.connect_clicked(move |b| {
            b.set_sensitive(false);
            stop.cancel();
        });
        row.append(&heading);
        row.append(&cancel_button);
        let filename = gtk::Label::builder()
            .xalign(0.)
            .max_width_chars(38)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .build();
        let bar = gtk::ProgressBar::new();
        let detail = gtk::Label::builder()
            .css_classes(["dim-label", "caption"])
            .xalign(0.)
            .build();
        panel.append(&row);
        panel.append(&filename);
        panel.append(&bar);
        panel.append(&detail);
        let popover = gtk::Popover::new();
        popover.set_child(Some(&panel));
        button.set_popover(Some(&popover));
        Self {
            button: button.clone(),
            popover,
            panel,
            heading,
            filename,
            bar,
            detail,
            cancel_button,
            cancel: cancel.clone(),
            title: action_name(action),
            detached: None,
            started: std::time::Instant::now(),
        }
    }

    // A window can disappear while GTK awaits a worker. Keep the job and its
    // controls available independently, without re-opening a file browser.
    pub(super) fn parent<'a>(&'a mut self, parent: &'a gtk::Window) -> &'a gtk::Window {
        if self.detached.is_none() && !parent.is_visible() {
            self.button.popdown();
            self.popover.set_child(gtk::Widget::NONE);
            let standalone = gtk::Window::builder()
                .title("Harbor — File Operation")
                .resizable(false)
                .default_width(360)
                .child(&self.panel)
                .build();
            let cancel = self.cancel.clone();
            standalone.connect_close_request(move |_| {
                cancel.cancel();
                glib::Propagation::Stop
            });
            standalone.present();
            self.detached = Some(standalone);
        }
        self.detached.as_ref().unwrap_or(parent)
    }

    pub(super) fn update(&mut self, parent: &gtk::Window, tracker: &Tracker) {
        self.parent(parent);
        if self.detached.is_none() && self.started.elapsed() < Duration::from_millis(350) {
            return;
        }
        let current = tracker.lock().clone();
        let cancelled = self.cancel.is_cancelled();
        let title = if cancelled {
            "Cancelling…"
        } else if current.verifying {
            "Verifying"
        } else {
            self.title
        };
        let heading = if current.items > 1 && current.position > 0 {
            format!("{title}   ·   {} of {}", current.position, current.items)
        } else {
            title.to_owned()
        };
        self.heading.set_text(&heading);
        self.filename.set_text(if current.name.is_empty() {
            "Preparing…"
        } else {
            &current.name
        });
        self.cancel_button.set_sensitive(!cancelled);
        self.detail.set_text(&current.detail());
        let label = if let Some(fraction) = current.fraction() {
            self.bar.set_fraction(fraction);
            format!("{:.0}%", fraction * 100.)
        } else {
            self.bar.pulse();
            "…".into()
        };
        if self.detached.is_none() {
            if self.button.label().as_deref() != Some(label.as_str()) {
                self.button.set_label(&label);
            }
            self.button.set_tooltip_text(Some(&format!(
                "{heading} {}\n{}",
                current.name,
                current.detail()
            )));
            self.button.set_visible(true);
        }
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        self.button.popdown();
        self.button.set_visible(false);
        self.button.set_popover(gtk::Popover::NONE);
        if let Some(window) = self.detached.take() {
            window.destroy();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bytes_are_scoped_to_the_current_file() {
        let tracker = Tracker::default();
        tracker.item(2, 7);
        tracker.begin(&File::for_path("/tmp/one"), 0, false);
        tracker.report(25, 100);
        assert_eq!(tracker.lock().fraction(), Some(0.25));
        tracker.report(102, 100);
        assert_eq!(tracker.lock().fraction(), Some(1.0));
        tracker.begin(&File::for_path("/tmp/two"), 0, false);
        tracker.advance(33);
        let reading = tracker.lock().clone();
        assert_eq!((reading.position, reading.items, reading.bytes), (2, 7, 33));
        assert_eq!(reading.fraction(), None);
        tracker.begin(&File::for_path("/tmp/two"), 12, true);
        tracker.advance(6);
        assert_eq!(tracker.lock().fraction(), Some(0.5));
    }
}
