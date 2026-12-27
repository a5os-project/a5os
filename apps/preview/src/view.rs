use crate::document::Rect;

#[derive(Clone, Copy, Default)]
pub struct View {
    pub zoom: Option<f64>,
    pub pan: (f64, f64),
}

#[derive(Clone, Copy)]
pub struct Layout {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    width: i32,
    height: i32,
}

impl View {
    pub fn layout(&self, window: (i32, i32), image: (i32, i32)) -> Layout {
        let (w, h) = (window.0 as f64, window.1 as f64);
        let (iw, ih) = (image.0 as f64, image.1 as f64);
        let scale = self
            .zoom
            .unwrap_or_else(|| ((w - 40.).max(1.) / iw).min((h - 40.).max(1.) / ih).min(1.));
        let position = |space: f64, size: f64, pan: f64| {
            let margin = (space - size * scale) / 2.;
            margin + pan.clamp(margin.min(0.), (-margin).max(0.))
        };
        Layout {
            x: position(w, iw, self.pan.0),
            y: position(h, ih, self.pan.1),
            scale,
            width: image.0,
            height: image.1,
        }
    }
}

impl Layout {
    pub fn selection(&self, start: (f64, f64), end: (f64, f64)) -> Option<Rect> {
        let range = |a: f64, b: f64, offset: f64, max: i32| {
            let pixel = |v: f64| ((v - offset) / self.scale).round().clamp(0., max as f64) as i32;
            let (a, b) = (pixel(a), pixel(b));
            (a.min(b), (a - b).abs())
        };
        let (x, width) = range(start.0, end.0, self.x, self.width);
        let (y, height) = range(start.1, end.1, self.y, self.height);
        (width > 0 && height > 0).then_some(Rect {
            x,
            y,
            width,
            height,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_and_reverse_drag_clip_to_image() {
        let layout = View::default().layout((540, 540), (1000, 500));
        assert_eq!((layout.x, layout.y, layout.scale), (20., 145., 0.5));
        assert_eq!(
            layout.selection((560., 245.), (0., 0.)),
            Some(Rect {
                x: 0,
                y: 0,
                width: 1000,
                height: 200
            })
        );
        assert_eq!(layout.selection((0., 0.), (100., 100.)), None);
    }

    #[test]
    fn pan_stops_at_both_edges() {
        let view = View {
            zoom: Some(2.),
            pan: (-5000., 1000.),
        };
        let layout = view.layout((500, 300), (400, 200));
        assert_eq!((layout.x, layout.y), (-300., 0.));
    }
}
