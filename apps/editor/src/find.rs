use gtk::{
    Orientation::{Horizontal, Vertical},
    gdk::{Key, ModifierType},
    gio, glib,
    prelude::*,
};

use super::{Editor, button};

pub struct Find {
    pub panel: gtk::Box,
    query: gtk::Entry,
    replacement: gtk::Entry,
    replace_row: gtk::Box,
    feedback: gtk::Label,
    pending: std::cell::Cell<Option<glib::SourceId>>,
}

impl Find {
    pub fn new() -> Self {
        let panel = gtk::Box::new(Vertical, 6);
        panel.set_visible(false);
        panel.add_css_class("a5os-toolbar");
        let row = gtk::Box::new(Horizontal, 6);
        let query = gtk::Entry::builder()
            .placeholder_text("Find text")
            .tooltip_text("Find exact text")
            .width_chars(3)
            .hexpand(true)
            .build();
        let feedback = gtk::Label::new(None);
        feedback.add_css_class("caption");
        row.append(&query);
        feedback.set_xalign(0.);
        feedback.set_visible(false);
        row.append(&button(
            "go-up-symbolic",
            "Previous Match (Shift+F3)",
            "win.previous",
        ));
        row.append(&button("go-down-symbolic", "Next Match (F3)", "win.next"));
        row.append(&button(
            "edit-find-replace-symbolic",
            "Show or Hide Replace",
            "win.toggle-replace",
        ));
        row.append(&button(
            "window-close-symbolic",
            "Close Find (Escape)",
            "win.hide-find",
        ));
        let replace_row = gtk::Box::new(Horizontal, 6);
        let replacement = gtk::Entry::builder()
            .placeholder_text("With")
            .tooltip_text("Replace with")
            .width_chars(3)
            .hexpand(true)
            .build();
        replace_row.append(&replacement);
        for (label, action) in [
            ("Replace", "win.replace-one"),
            ("Replace All", "win.replace-all"),
        ] {
            let b = gtk::Button::with_label(label);
            b.set_action_name(Some(action));
            replace_row.append(&b);
        }
        panel.append(&row);
        panel.append(&replace_row);
        panel.append(&feedback);
        Self {
            panel,
            query,
            replacement,
            replace_row,
            feedback,
            pending: Default::default(),
        }
    }

    fn cancel_search(&self) {
        if let Some(id) = self.pending.take() {
            id.remove();
        }
    }

    fn message(&self, message: &str) {
        self.feedback.set_label(message);
        self.feedback.set_visible(!message.is_empty());
    }
}

impl Editor {
    pub fn setup_find(self: &std::rc::Rc<Self>) {
        self.action("find", &["<Control>f"], |e| e.show_find(false));
        self.action("replace", &["<Control>h"], |e| e.show_find(true));
        self.action("toggle-replace", &[], |e| {
            e.find
                .replace_row
                .set_visible(!e.find.replace_row.is_visible());
        });
        self.action("hide-find", &["Escape"], |e| {
            e.find.cancel_search();
            e.find.message("");
            e.find.panel.set_visible(false);
            e.view.grab_focus();
        });
        self.action("next", &["F3", "<Control>g"], |e| e.search(false, false));
        self.action("previous", &["<Shift>F3", "<Control><Shift>g"], |e| {
            e.search(true, false)
        });
        self.action("replace-one", &[], |e| e.replace(false));
        self.action("replace-all", &[], |e| e.replace(true));
        let e = self;
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(glib::clone!(
            #[weak]
            e,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, state| {
                let modifiers = state & gtk::accelerator_get_default_mod_mask();
                if matches!(key, Key::Return | Key::KP_Enter)
                    && modifiers == ModifierType::SHIFT_MASK
                {
                    e.search(true, false);
                    return glib::Propagation::Stop;
                }
                if key == Key::Tab && modifiers.is_empty() && e.find.replace_row.is_visible() {
                    e.find.replacement.grab_focus();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
        ));
        self.find.query.add_controller(keys);
        let back = gtk::EventControllerKey::new();
        back.set_propagation_phase(gtk::PropagationPhase::Capture);
        back.connect_key_pressed(glib::clone!(
            #[weak]
            e,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, state| {
                if matches!(key, Key::Tab | Key::ISO_Left_Tab)
                    && state & gtk::accelerator_get_default_mod_mask() == ModifierType::SHIFT_MASK
                {
                    e.find.query.grab_focus_without_selecting();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
        ));
        self.find.replacement.add_controller(back);
        self.find.query.connect_changed(glib::clone!(
            #[weak]
            e,
            move |_| {
                // Let the entry finish releasing the primary selection before
                // selecting a match. Coalesce typing for larger documents.
                e.find.cancel_search();
                let delay = if e.buffer.char_count() > 128 * 1024 {
                    140
                } else {
                    0
                };
                e.find.pending.set(Some(glib::timeout_add_local_once(
                    std::time::Duration::from_millis(delay),
                    glib::clone!(
                        #[weak]
                        e,
                        move || {
                            e.find.pending.take();
                            e.search(false, true);
                        }
                    ),
                )));
            }
        ));
        self.find.query.connect_activate(glib::clone!(
            #[weak]
            e,
            move |_| e.search(false, false)
        ));
        self.find.replacement.connect_activate(glib::clone!(
            #[weak]
            e,
            move |_| e.replace(false)
        ));
    }

    fn show_find(&self, replace: bool) {
        self.find.panel.set_visible(true);
        self.find.replace_row.set_visible(replace);
        if let Some((a, b)) = self.buffer.selection_bounds()
            && a.line() == b.line()
            && b.offset() - a.offset() < 1024
        {
            self.find.query.set_text(&self.buffer.text(&a, &b, true));
            self.find.cancel_search();
        }
        self.find.query.grab_focus();
        self.find.query.select_region(0, -1);
    }

    fn search(&self, reverse: bool, include_current: bool) {
        self.find.cancel_search();
        if !self.find.panel.is_visible() {
            self.show_find(false);
            return;
        }
        let text = self.find.query.text();
        self.find.message("");
        let b = &self.buffer;
        let point = b.iter_at_mark(&b.get_insert());
        if text.is_empty() {
            return;
        }
        let (start, end) = b.selection_bounds().unwrap_or((point, point));
        let flags = gtk::TextSearchFlags::TEXT_ONLY;
        let found = if reverse {
            start
                .backward_search(&text, flags, None)
                .or_else(|| b.end_iter().backward_search(&text, flags, None))
        } else {
            let from = if include_current { start } else { end };
            from.forward_search(&text, flags, None)
                .or_else(|| b.start_iter().forward_search(&text, flags, None))
        };
        if let Some((mut a, b)) = found {
            self.buffer.select_range(&b, &a);
            self.view.scroll_to_iter(&mut a, 0.1, false, 0., 0.);
        } else {
            b.place_cursor(&point);
            self.find.message("No matches");
        }
    }

    fn replace(self: &std::rc::Rc<Self>, all: bool) {
        let query = self.find.query.text();
        let to = self.find.replacement.text();
        if self.busy.get() || query.is_empty() || query == to {
            return;
        }
        self.find.cancel_search();
        let b = &self.buffer;
        if all {
            let (start, end) = b.bounds();
            let text = b.text(&start, &end, true);
            let revision = self.revision.get();
            let e = self;
            self.busy.set(true);
            glib::spawn_future_local(glib::clone!(
                #[strong]
                e,
                async move {
                    let result = gio::spawn_blocking(move || replace_all(&text, &query, &to)).await;
                    e.busy.set(false);
                    if revision != e.revision.get() {
                        e.find.message("Document changed. Try again.");
                        return;
                    }
                    match result {
                        Ok(Ok((count, result))) => {
                            if let Some(text) = result {
                                e.replace_document(&text);
                            }
                            e.find.message(&format!("{count} replaced"));
                        }
                        Ok(Err(message)) => e.find.message(message),
                        Err(_) => e.find.message("Could not replace text"),
                    }
                }
            ));
            return;
        }
        if let Some((start, end)) = b.selection_bounds()
            && b.text(&start, &end, true) == query
        {
            self.replace_range(start, end, &to);
        }
        self.search(false, false);
    }
}

fn replace_all(text: &str, query: &str, to: &str) -> Result<(usize, Option<String>), &'static str> {
    let count = text.matches(query).count();
    if count
        .saturating_mul(to.len())
        .saturating_add(text.len() - count * query.len())
        > 32 * 1024 * 1024
    {
        return Err("Result too large");
    }
    Ok((count, (count > 0).then(|| text.replace(query, to))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replace_all_is_literal_and_bounded() {
        assert_eq!(replace_all("ααβ", "α", "αβ"), Ok((2, Some("αβαββ".into()))));
        assert_eq!(replace_all("abc", "z", ""), Ok((0, None)));
        assert!(replace_all(&"a".repeat(8193), "a", &"b".repeat(4096)).is_err());
    }
}
