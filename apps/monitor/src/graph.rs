use crate::metrics::{Reading, bytes};
use adw::prelude::*;
use gtk::{
    Orientation::{Horizontal, Vertical},
    glib, pango,
};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    rc::Rc,
};

const HISTORY: usize = 60;

struct History {
    samples: VecDeque<f64>,
    percent: bool,
}

impl History {
    fn push(&mut self, value: f64) {
        if self.samples.len() == HISTORY {
            self.samples.pop_front();
        }
        self.samples.push_back(value);
    }

    fn ceiling(&self) -> f64 {
        if self.percent {
            100.
        } else {
            // Powers of two keep the scale stable as the current rate changes.
            let peak = self.samples.iter().copied().fold(1024., f64::max);
            2f64.powf(peak.log2().ceil())
        }
    }

    fn format(&self, value: f64) -> String {
        if self.percent {
            format!("{value:.0}%")
        } else {
            format!("{}/s", bytes(value))
        }
    }

    fn sample_at(&self, x: f64, width: i32) -> Option<(usize, f64)> {
        let last = self.samples.len().checked_sub(1)?;
        let fraction = ((x - 5.) / f64::from((width - 10).max(1))).clamp(0., 1.);
        let index = (fraction * last as f64).round() as usize;
        Some((last - index, self.samples[index]))
    }

    fn draw(&self, area: &gtk::DrawingArea, cr: &gtk::cairo::Context, w: i32, h: i32, mini: bool) {
        let color = area.color();
        let ink = |alpha| {
            cr.set_source_rgba(
                color.red().into(),
                color.green().into(),
                color.blue().into(),
                alpha,
            )
        };
        let pad = if mini { 2. } else { 5. };
        let width = (w as f64 - 2. * pad).max(1.);
        let height = (h as f64 - 2. * pad).max(1.);
        cr.translate(pad, pad);
        if !mini {
            cr.set_line_width(1.);
            cr.set_source_rgba(0.52, 0.52, 0.56, 0.19);
            for i in 0..=4 {
                let y = (height * i as f64 / 4.).floor() + 0.5;
                cr.move_to(0., y);
                cr.line_to(width, y);
            }
            let _ = cr.stroke();
        }
        let Some(last) = self.samples.back() else {
            return;
        };
        let max = self.ceiling();
        let y = |v: &f64| height * (1. - (v / max).clamp(0., 1.));
        let step = width / self.samples.len().saturating_sub(1).max(1) as f64;
        if self.samples.len() > 1 {
            let mut prev = y(&self.samples[0]);
            cr.move_to(0., prev);
            for (i, sample) in self.samples.iter().enumerate().skip(1) {
                let x = i as f64 * step;
                let next = y(sample);
                // Keep every sample and never overshoot a measured peak.
                cr.curve_to(x - step * 0.62, prev, x - step * 0.38, next, x, next);
                prev = next;
            }
            cr.set_line_width(if mini { 1.6 } else { 2.35 });
            ink(1.);
            let _ = cr.stroke_preserve();
            cr.line_to(width, height);
            cr.line_to(0., height);
            cr.close_path();
            let gradient = gtk::cairo::LinearGradient::new(0., 0., 0., height);
            for (offset, opacity) in [(0., 0.46), (1., 0.045)] {
                gradient.add_color_stop_rgba(
                    offset,
                    color.red().into(),
                    color.green().into(),
                    color.blue().into(),
                    opacity,
                );
            }
            let _ = cr.set_source(&gradient);
            let _ = cr.fill();
        }
        if !mini {
            ink(0.16);
            cr.arc(width, y(last), 6., 0., std::f64::consts::TAU);
            let _ = cr.fill();
        }
        ink(1.);
        cr.arc(
            width,
            y(last),
            if mini { 1.7 } else { 3.4 },
            0.,
            std::f64::consts::TAU,
        );
        let _ = cr.fill();
    }
}

fn label(text: &str, class: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.)
        .css_classes([class])
        .build()
}

fn ends(left: &gtk::Label, right: &gtk::Label) -> gtk::Box {
    let line = gtk::Box::new(Horizontal, 12);
    right.set_hexpand(true);
    right.set_xalign(1.);
    right.set_ellipsize(pango::EllipsizeMode::End);
    line.append(left);
    line.append(right);
    line
}

struct Fields {
    card: gtk::Box,
    grid: gtk::Grid,
    cells: Vec<(gtk::Label, gtk::Label)>,
}

impl Fields {
    fn new(heading: &str) -> Self {
        let grid = gtk::Grid::builder()
            .column_spacing(12)
            .row_spacing(10)
            .build();
        let card = gtk::Box::new(Vertical, 14);
        card.set_css_classes(&["a5os-card", "facts"]);
        card.set_visible(false);
        card.append(&label(heading, "a5os-section"));
        card.append(&grid);
        Self {
            card,
            grid,
            cells: vec![],
        }
    }

    fn show(&mut self, data: &[(&str, String)]) {
        self.card.set_visible(!data.is_empty());
        for (i, (name, value)) in data.iter().enumerate() {
            if i == self.cells.len() {
                let title = label("", "model");
                let number = label("", "property");
                number.set_hexpand(true);
                number.set_xalign(1.);
                number.set_selectable(true);
                self.grid.attach(&title, 0, i as i32, 1, 1);
                self.grid.attach(&number, 1, i as i32, 1, 1);
                self.cells.push((title, number));
            }
            let (title, number) = &self.cells[i];
            title.set_visible(true);
            number.set_visible(true);
            title.set_label(name);
            number.set_label(value);
        }
        for (title, number) in &self.cells[data.len()..] {
            title.set_visible(false);
            number.set_visible(false);
        }
    }
}

struct ChartLabels {
    value: gtk::Label,
    span: gtk::Label,
    peak: gtk::Label,
    scale: gtk::Label,
}

impl ChartLabels {
    fn update(&self, chart: &History) {
        if let Some(value) = chart.samples.back() {
            self.value.set_label(&chart.format(*value));
            let peak = chart.samples.iter().copied().fold(0., f64::max);
            self.peak
                .set_label(&format!("Peak  {}", chart.format(peak)));
            self.scale.set_label(&chart.format(chart.ceiling()));
            let n = chart.samples.len();
            self.span.set_label(&if n == 1 {
                "1 second".into()
            } else {
                format!("{n} seconds")
            });
        } else {
            self.value.set_label("—");
            self.peak.set_label("");
            self.scale.set_label("");
            self.span.set_label("Waiting for data");
        }
    }
}

#[derive(Default)]
struct Breakdown {
    keys: Vec<String>,
    series: HashMap<String, History>,
}

impl Breakdown {
    fn update(&mut self, series: Vec<(String, f64)>, percent: bool) -> bool {
        let changed = !self.keys.iter().eq(series.iter().map(|(key, _)| key));
        if changed {
            self.keys = series.iter().map(|(key, _)| key.clone()).collect();
            self.series.retain(|key, _| self.keys.contains(key));
        }
        for (key, value) in series {
            self.series
                .entry(key)
                .or_insert_with(|| History {
                    samples: VecDeque::with_capacity(HISTORY),
                    percent,
                })
                .push(value);
        }
        changed
    }

    fn selected(&self, index: u32) -> Option<&History> {
        self.series
            .get(self.keys.get(index.checked_sub(1)? as usize)?)
    }
}

// The grid uses the same samples as the dropdown. Only allocate the small
// charts if the user asks for them, and skip their redraws off screen.
struct Processors {
    grid: gtk::Grid,
    cells: RefCell<Vec<(String, gtk::Label, gtk::DrawingArea)>>,
    source: Rc<RefCell<Breakdown>>,
    choose: gtk::DropDown,
    toggle: gtk::ToggleButton,
}

impl Processors {
    fn new(
        source: Rc<RefCell<Breakdown>>,
        choose: gtk::DropDown,
        toggle: gtk::ToggleButton,
    ) -> Rc<Self> {
        let grid = gtk::Grid::builder()
            .visible(false)
            .column_spacing(10)
            .row_spacing(7)
            .column_homogeneous(true)
            .vexpand(true)
            .build();
        let this = Rc::new(Self {
            grid,
            source,
            choose,
            toggle,
            cells: RefCell::default(),
        });
        this.grid.connect_map(glib::clone!(
            #[weak]
            this,
            move |_| this.refresh()
        ));
        this
    }

    fn refresh(&self) {
        if !self.grid.is_mapped() {
            return;
        }
        let data = self.source.borrow();
        let mut cells = self.cells.borrow_mut();
        if !cells.iter().map(|(key, _, _)| key).eq(data.keys.iter()) {
            while let Some(child) = self.grid.first_child() {
                self.grid.remove(&child);
            }
            cells.clear();
            let columns = match data.keys.len() {
                0..=4 => 2,
                5..=12 => 3,
                _ => 4,
            };
            for (i, key) in data.keys.iter().enumerate() {
                let item = gtk::Box::new(Vertical, 3);

                let percent = label("", "metric-title");
                item.append(&ends(&label(key, "caption"), &percent));
                let chart = gtk::DrawingArea::builder()
                    .content_height(23)
                    .vexpand(true)
                    .css_classes(["plot", "cpu"])
                    .accessible_role(gtk::AccessibleRole::Presentation)
                    .build();
                let source = self.source.clone();
                let id = key.clone();
                chart.set_draw_func(move |area, cr, w, h| {
                    if let Some(history) = source.borrow().series.get(&id) {
                        history.draw(area, cr, w, h, true);
                    }
                });
                item.append(&chart);
                let idx = i as i32;
                let button = gtk::Button::builder()
                    .child(&item)
                    .css_classes(["flat", "processor"])
                    .tooltip_text(format!("Inspect {key}"))
                    .build();
                let choose = self.choose.clone();
                let toggle = self.toggle.clone();
                button.connect_clicked(move |_| {
                    toggle.set_active(false);
                    choose.set_selected(i as u32 + 1);
                    choose.grab_focus();
                });
                self.grid
                    .attach(&button, idx % columns, idx / columns, 1, 1);
                cells.push((key.clone(), percent, chart));
            }
        }
        for (key, percent, chart) in cells.iter() {
            if let Some(value) = data.series[key].samples.back() {
                percent.set_label(&format!("{value:.0}%"));
            }
            chart.queue_draw();
        }
    }
}

pub struct Graph {
    pub card: gtk::ListBoxRow,
    pub view: gtk::ScrolledWindow,
    summary: gtk::Label,
    model: gtk::Label,
    labels: Rc<ChartLabels>,
    plot: gtk::DrawingArea,
    mini: gtk::DrawingArea,
    history: Rc<RefCell<History>>,
    breakdown: Rc<RefCell<Breakdown>>,
    choose: gtk::DropDown,
    all: &'static str,
    processors: Option<Rc<Processors>>,
    stats: Fields,
    hardware: Fields,
}

impl Graph {
    pub fn new(title: &str, class: &str, description: &str, percent: bool) -> Self {
        let history = Rc::new(RefCell::new(History {
            samples: VecDeque::with_capacity(HISTORY),
            percent,
        }));
        let breakdown = Rc::new(RefCell::new(Breakdown::default()));
        let all = match class {
            "cpu" => "All processors",
            "disk" => "All disks",
            _ => "All interfaces",
        };
        let choose = gtk::DropDown::from_strings(&[all]);
        choose.set_visible(false);
        choose.set_tooltip_text(Some("Choose a chart. Statistics below show the total."));
        choose.add_css_class("flat");
        let chart = |mini| {
            let area = gtk::DrawingArea::builder()
                .content_height(if mini { 32 } else { 140 })
                .content_width(if mini { 68 } else { 0 })
                .vexpand(!mini)
                .accessible_role(gtk::AccessibleRole::Presentation)
                .css_classes(["plot", class])
                .build();
            let points = history.clone();
            let channels = breakdown.clone();
            let selector = choose.clone();
            area.set_draw_func(move |area, cr, w, h| {
                let channels = channels.borrow();
                if !mini && let Some(data) = channels.selected(selector.selected()) {
                    data.draw(area, cr, w, h, false);
                } else {
                    points.borrow().draw(area, cr, w, h, mini);
                }
            });
            area
        };
        let row = gtk::Box::new(Horizontal, 10);
        let mini = chart(true);
        mini.set_valign(gtk::Align::Center);
        let info = gtk::Box::new(Vertical, 3);
        info.set_valign(gtk::Align::Center);
        info.append(&label(title, "metric-title"));
        let summary = label("Measuring…", "caption");
        summary.set_ellipsize(pango::EllipsizeMode::End);
        summary.set_max_width_chars(21);
        info.append(&summary);
        info.set_hexpand(true);
        row.append(&info);
        row.append(&mini);
        let card = gtk::ListBoxRow::builder()
            .child(&row)
            .tooltip_text(description)
            .css_classes(["resource"])
            .build();

        let page = gtk::Box::new(Vertical, 0);
        page.add_css_class("details");
        let model = label("", "model");
        let header = gtk::Box::new(Horizontal, 12);
        let heading = gtk::Box::new(Vertical, 4);
        heading.set_hexpand(true);
        heading.append(&label(title, "a5os-heading"));
        model.set_ellipsize(pango::EllipsizeMode::End);
        model.set_single_line_mode(true);
        heading.append(&model);
        header.append(&heading);
        choose.set_valign(gtk::Align::Center);
        header.append(&choose);
        header.set_margin_bottom(18);
        page.append(&header);
        let chart_box = gtk::Box::new(Vertical, 6);
        chart_box.set_css_classes(&["a5os-card", "chart"]);
        page.append(&chart_box);
        let unit = match class {
            "ram" => "Memory in use",
            "disk" => "Read and write",
            "network" => "Receive and send",
            _ => "Utilization",
        };
        let labels = Rc::new(ChartLabels {
            value: label("—", "reading"),
            span: label("Measuring…", "caption"),
            peak: label("", "caption"),
            scale: label("", "caption"),
        });
        let value = gtk::Box::new(Horizontal, 12);
        value.append(&labels.value);
        value.append(&label(unit, "model"));
        labels.peak.set_hexpand(true);
        labels.peak.set_xalign(1.);
        value.append(&labels.peak);
        chart_box.append(&value);
        let plot = chart(false);
        plot.set_has_tooltip(true);
        let channels = breakdown.clone();
        let selector = choose.clone();
        let overall = history.clone();
        plot.connect_query_tooltip(move |plot, x, _, keyboard, tooltip| {
            let channels = channels.borrow();
            let overall = overall.borrow();
            let chart = channels.selected(selector.selected()).unwrap_or(&overall);
            let x = if keyboard { plot.width() } else { x };
            let Some((age, value)) = chart.sample_at(x.into(), plot.width()) else {
                return false;
            };
            let when = match age {
                0 => "Latest".into(),
                1 => "1 second earlier".into(),
                n => format!("{n} seconds earlier"),
            };
            tooltip.set_text(Some(&format!("{when} · {}", chart.format(value))));
            true
        });
        let plot_weak = plot.downgrade();
        let data = breakdown.clone();
        let total = history.clone();
        let current = labels.clone();
        choose.connect_selected_notify(move |choice| {
            let data = data.borrow();
            current.update(data.selected(choice.selected()).unwrap_or(&total.borrow()));
            if let Some(plot) = plot_weak.upgrade() {
                plot.queue_draw();
            }
        });
        let body = gtk::Box::new(Horizontal, 12);
        plot.set_hexpand(true);
        body.append(&plot);
        let axis = gtk::Box::new(Vertical, 0);
        labels.scale.set_xalign(1.);
        axis.append(&labels.scale);
        let zero = label("0", "caption");
        zero.set_xalign(1.);
        zero.set_vexpand(true);
        zero.set_valign(gtk::Align::End);
        axis.append(&zero);
        body.append(&axis);
        chart_box.append(&body);
        let processors = (class == "cpu").then(|| {
            let toggle = gtk::ToggleButton::builder()
                .icon_name("view-grid-symbolic")
                .tooltip_text("Show all logical processors")
                .valign(gtk::Align::Center)
                .css_classes(["flat", "a5os-icon-button"])
                .build();
            toggle.update_property(&[gtk::accessible::Property::Label(
                "Show all logical processors",
            )]);
            let processors = Processors::new(breakdown.clone(), choose.clone(), toggle.clone());
            header.append(&toggle);
            chart_box.append(&processors.grid);
            toggle
                .bind_property("active", &processors.grid, "visible")
                .sync_create()
                .build();
            toggle
                .bind_property("active", &body, "visible")
                .invert_boolean()
                .sync_create()
                .build();
            toggle.connect_toggled(glib::clone!(
                #[weak]
                choose,
                move |button| {
                    if button.is_active() {
                        choose.set_selected(0);
                    }
                    choose.set_sensitive(!button.is_active());
                }
            ));
            processors
        });
        chart_box.append(&ends(&labels.span, &label("Latest", "caption")));
        let fields = gtk::Box::new(Horizontal, 16);
        fields.set_homogeneous(true);
        fields.set_margin_top(16);
        let (first, second) = match class {
            "cpu" => ("Activity", "Processor"),
            "ram" => ("Physical memory", "Swap"),
            "disk" => ("All disks", "Devices"),
            "network" => ("All interfaces", "Interfaces"),
            _ => ("Graphics", "Device"),
        };
        let stats = Fields::new(first);
        let hardware = Fields::new(second);
        fields.append(&stats.card);
        fields.append(&hardware.card);
        page.append(&fields);
        let view = gtk::ScrolledWindow::builder()
            .child(&page)
            .hexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        Self {
            card,
            view,
            summary,
            model,
            labels,
            plot,
            mini,
            history,
            choose,
            breakdown,
            all,
            processors,
            stats,
            hardware,
        }
    }

    pub fn update(&mut self, reading: Option<Reading>) {
        if let Some(sample) = reading {
            let summary = if sample.detail.is_empty() {
                sample.text
            } else {
                format!("{} · {}", sample.text, sample.detail)
            };
            self.summary.set_label(&summary);
            self.model.set_label(&sample.model);
            self.model.set_visible(!sample.model.is_empty());
            self.model
                .set_tooltip_text((!sample.model.is_empty()).then_some(&sample.model));
            self.stats.show(&sample.stats);
            self.hardware.show(&sample.hardware);
            self.history.borrow_mut().push(sample.value);
            self.update_series(sample.series);
        } else {
            self.summary.set_label("Unavailable");
            self.model.set_label("");
            self.model.set_tooltip_text(None);
            self.stats.show(&[]);
            self.hardware.show(&[]);
            self.history.borrow_mut().samples.clear();
            self.update_series(vec![]);
        }
        if let Some(grid) = &self.processors {
            grid.refresh();
        }
        self.mini.queue_draw();
        self.plot.queue_draw();
    }

    fn update_series(&self, series: Vec<(String, f64)>) {
        let percent = self.history.borrow().percent;
        let changed = self.breakdown.borrow_mut().update(series, percent);
        let data = self.breakdown.borrow();
        if changed {
            let previous = self
                .choose
                .selected_item()
                .and_downcast::<gtk::StringObject>()
                .map(|s| s.string());
            let mut keys = vec![self.all];
            keys.extend(data.keys.iter().map(String::as_str));
            self.choose.set_model(Some(&gtk::StringList::new(&keys)));
            let index = keys
                .iter()
                .position(|key| Some(*key) == previous.as_deref())
                .unwrap_or(0);
            self.choose.set_selected(index as u32);
            self.choose.set_visible(keys.len() > 2 || index != 0);
        }
        self.labels.update(
            data.selected(self.choose.selected())
                .unwrap_or(&self.history.borrow()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_histories_follow_devices_instead_of_positions() {
        let mut data = Breakdown::default();
        for n in 0..65 {
            data.update(vec![("a".into(), 2.), ("b".into(), n as f64)], false);
        }
        let history = data.selected(2).unwrap();
        assert_eq!(history.samples.len(), HISTORY);
        assert_eq!(history.samples.front(), Some(&5.));
        assert_eq!(history.sample_at(0., 120), Some((59, 5.)));
        assert_eq!(history.sample_at(120., 120), Some((0, 64.)));
        assert!(data.update(vec![("b".into(), 2345.)], false));
        assert_eq!(data.selected(1).unwrap().ceiling(), 4096.);
        assert!(!data.series.contains_key("a"));
        assert!(data.selected(0).is_none());
    }
}
