use crate::metrics::Reading;
use adw::prelude::*;
use gtk::{Orientation::Vertical, pango};
use std::{cell::RefCell, collections::VecDeque, rc::Rc};

const HISTORY: usize = 30;

pub struct Graph {
    pub card: gtk::Box,
    number: gtk::Label,
    detail: gtk::Label,
    plot: gtk::DrawingArea,
    history: Rc<RefCell<VecDeque<f64>>>,
}

impl Graph {
    pub fn new(title: &str, class: &str, description: &str, percent: bool) -> Self {
        let card = gtk::Box::new(Vertical, 0);
        card.set_css_classes(&["a5os-card", "metric", class]);
        card.set_tooltip_text(Some(description));
        let label = |text, css: &[&str]| {
            let item = gtk::Label::builder()
                .label(text)
                .xalign(0.)
                .ellipsize(pango::EllipsizeMode::End)
                .css_classes(css)
                .build();
            card.append(&item);
            item
        };
        label(title, &["metric-title"]);
        let number = label("—", &["number"]);
        let detail = label("Measuring…", &["a5os-muted", "a5os-caption"]);
        let plot = gtk::DrawingArea::builder()
            .content_height(52)
            .margin_top(8)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        plot.add_css_class("plot");
        detail.set_wrap(true);
        detail.set_lines(2);
        plot.set_valign(gtk::Align::End);
        plot.set_vexpand(true);
        let small = number.clone();
        plot.connect_resize(move |_, width, _| {
            if width < 128 {
                small.add_css_class("compact");
            } else {
                small.remove_css_class("compact");
            }
        });
        let history = Rc::new(RefCell::new(VecDeque::<f64>::with_capacity(HISTORY)));
        let points = history.clone();
        plot.set_draw_func(move |area, cr, w, h| {
            let samples = points.borrow();
            if samples.is_empty() {
                return;
            }
            let color = area.color();
            let source = |alpha| {
                cr.set_source_rgba(
                    color.red().into(),
                    color.green().into(),
                    color.blue().into(),
                    alpha,
                )
            };
            let width = w as f64;
            let height = h as f64;
            let max = if percent {
                100.
            } else {
                samples.iter().copied().fold(1., f64::max) * 1.1
            };
            source(0.16);
            cr.set_line_width(1.);
            for i in 0..=2 {
                let y = (height - 2.) * i as f64 / 2. + 0.5;
                cr.move_to(0., y);
                cr.line_to(width, y);
            }
            let _ = cr.stroke();
            let step = (width - 4.) / (HISTORY - 1) as f64;
            let start = width - 2. - step * (samples.len() - 1) as f64;
            let mut last = 0.;
            for (i, value) in samples.iter().enumerate() {
                last = height - 3. - (height - 6.) * (value / max).clamp(0., 1.);
                cr.line_to(start + i as f64 * step, last);
            }
            cr.set_line_width(2.);
            cr.set_line_join(gtk::cairo::LineJoin::Round);
            source(1.);
            let _ = cr.stroke_preserve();
            cr.line_to(width - 2., height);
            cr.line_to(start, height);
            cr.close_path();
            source(0.15);
            let _ = cr.fill();
            source(1.);
            cr.arc(width - 2., last, 2., 0., std::f64::consts::TAU);
            let _ = cr.fill();
        });
        card.append(&plot);
        Self {
            card,
            number,
            detail,
            plot,
            history,
        }
    }

    pub fn update(&self, reading: Option<Reading>) {
        let mut history = self.history.borrow_mut();
        if let Some(sample) = reading {
            self.number.set_label(&sample.text);
            self.detail.set_label(&sample.detail);
            self.detail.set_tooltip_text(Some(&sample.detail));
            if history.len() == HISTORY {
                history.pop_front();
            }
            history.push_back(sample.value);
        } else {
            self.number.set_label("—");
            self.detail.set_label("No reading");
            self.detail.set_tooltip_text(None);
            history.clear();
        }
        self.plot.queue_draw();
    }
}
