use gtk::{
    Orientation::{Horizontal, Vertical},
    glib,
    prelude::*,
};

use super::{Editor, button};

pub struct Find {
    pub panel: gtk::Box,
    query: gtk::Entry,
    replacement: gtk::Entry,
    replace_row: gtk::Box,
    feedback: gtk::Label,
}

impl Find {
    pub fn new() -> Self {
        let panel = gtk::Box::new(Vertical, 6);
        panel.set_visible(false);
        panel.set_margin_top(8);
        panel.set_margin_bottom(8);
        panel.set_margin_start(12);
        panel.set_margin_end(12);
        let row = gtk::Box::new(Horizontal, 6);
        let query = gtk::Entry::builder()
            .placeholder_text("Find text")
            .tooltip_text("Find exact text")
            .hexpand(true)
            .build();
        let feedback = gtk::Label::new(None);
        feedback.add_css_class("caption");
        row.append(&query);
        row.append(&feedback);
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
            .placeholder_text("Replace with")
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
        Self {
            panel,
            query,
            replacement,
            replace_row,
            feedback,
        }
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
        keys.connect_key_pressed(glib::clone!(
            #[weak]
            e,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, state| {
                if key == gtk::gdk::Key::Tab && state.is_empty() && e.find.replace_row.is_visible()
                {
                    e.find.replacement.grab_focus();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
        ));
        self.find.query.add_controller(keys);
        self.find.query.connect_changed(glib::clone!(
            #[weak]
            e,
            move |_| e.search(false, true)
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
        }
        self.find.query.grab_focus();
        self.find.query.select_region(0, -1);
    }

    fn search(&self, reverse: bool, include_current: bool) {
        if !self.find.panel.is_visible() {
            self.show_find(false);
            return;
        }
        let text = self.find.query.text();
        self.find.feedback.set_label("");
        if text.is_empty() {
            return;
        }
        let b = &self.buffer;
        let point = b.iter_at_mark(&b.get_insert());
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
            self.find.feedback.set_label("No matches");
        }
    }

    fn replace(&self, all: bool) {
        let query = self.find.query.text();
        let to = self.find.replacement.text();
        if self.busy.get() || query.is_empty() || query == to {
            return;
        }
        let b = &self.buffer;
        if all {
            let (mut start, mut end) = b.bounds();
            let text = b.text(&start, &end, true);
            let count = text.matches(query.as_str()).count();
            if count
                .saturating_mul(to.len())
                .saturating_add(text.len() - count * query.len())
                > 32 * 1024 * 1024
            {
                self.find.feedback.set_label("Result too large");
                return;
            }
            if count > 0 {
                b.begin_user_action();
                b.delete(&mut start, &mut end);
                b.insert(&mut start, &text.replace(query.as_str(), &to));
                b.end_user_action();
            }
            self.find.feedback.set_label(&format!("{count} replaced"));
            return;
        }
        if let Some((mut start, mut end)) = b.selection_bounds()
            && b.text(&start, &end, true) == query
        {
            b.begin_user_action();
            b.delete(&mut start, &mut end);
            b.insert(&mut start, &to);
            b.place_cursor(&start);
            b.end_user_action();
        }
        self.search(false, false);
    }
}
