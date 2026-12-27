mod editor;
mod picker;
mod scroll;

use anyhow::{Context, Result, bail};
use cairo::{Context as Paint, Format, ImageSurface};
use gtk::{gio, glib, prelude::*};
use serde::Deserialize;
use std::{
    env, fs,
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, serde::Serialize)]
struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

type Point = (f64, f64);

impl Rect {
    fn between(a: Point, b: Point) -> Self {
        Self {
            x: a.0.min(b.0),
            y: a.1.min(b.1),
            width: (a.0 - b.0).abs(),
            height: (a.1 - b.1).abs(),
        }
    }

    fn contains(self, (x, y): Point) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.width && y < self.y + self.height
    }

    fn clip(self, width: f64, height: f64) -> Self {
        let clamp = |x: f64, y: f64| (x.clamp(0., width), y.clamp(0., height));
        Self::between(
            clamp(self.x, self.y),
            clamp(self.x + self.width, self.y + self.height),
        )
    }

    fn pixels(self, sx: f64, sy: f64) -> Self {
        let round = |x: f64, y: f64| ((x * sx).round(), (y * sy).round());
        Self::between(
            round(self.x, self.y),
            round(self.x + self.width, self.y + self.height),
        )
    }

    fn path(self, cr: &Paint) {
        cr.rectangle(self.x, self.y, self.width, self.height);
    }

    fn crop(self, source: &ImageSurface) -> Result<ImageSurface> {
        let rect = self
            .clip(source.width().into(), source.height().into())
            .pixels(1., 1.);
        if rect.width < 1. || rect.height < 1. {
            bail!("Empty selection");
        }
        // The picker and editor only read the source. Share the Cairo surface
        // when the rounded selection covers the entire frame.
        if rect.width == f64::from(source.width()) && rect.height == f64::from(source.height()) {
            return Ok(source.clone());
        }
        let image = ImageSurface::create(Format::ARgb32, rect.width as i32, rect.height as i32)?;
        let cr = Paint::new(&image)?;
        cr.set_source_surface(source, -rect.x, -rect.y)?;
        cr.paint()?;
        Ok(image)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Both,
    Copy,
    Save,
    Edit,
}

fn save(folder: &Path, name: &str, png: &[u8]) -> Result<PathBuf> {
    fs::create_dir_all(folder)?;
    for index in 0..10000 {
        let suffix = if index == 0 {
            String::new()
        } else {
            format!("-{index}")
        };
        let path = folder.join(format!("{name}{suffix}.png"));
        let mut file = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        };
        if let Err(e) = file.write_all(png) {
            let _ = fs::remove_file(&path);
            return Err(e.into());
        }
        return Ok(path);
    }
    bail!("Too many screenshots with the same timestamp")
}

// A private pipe to the parent Shell extension keeps clipboard ownership
// alive after the picker exits. PNG bytes follow a little-endian JSON length
// and its UTF-8 header. Cancellation sends nothing.
fn reply(header: serde_json::Value, payload: &[u8]) -> Result<()> {
    let json = serde_json::to_vec(&header)?;
    let mut pipe = io::stdout().lock();
    pipe.write_all(&(json.len() as u32).to_le_bytes())?;
    pipe.write_all(&json)?;
    pipe.write_all(payload)?;
    Ok(())
}

fn export(image: &ImageSurface, action: Action) -> Result<()> {
    let mut png = Vec::new();
    image.write_to_png(&mut png)?;
    let mut path = None;
    let mut error = None;
    if action != Action::Copy {
        let folder = env::var_os("A5OS_SCREENSHOT_DIR")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                glib::user_special_dir(glib::UserDirectory::Pictures)
                    .unwrap_or_else(|| glib::home_dir().join("Pictures"))
                    .join("Screenshots")
            });
        let name = glib::DateTime::now_local()?.format("screenshot-%Y-%m-%d_%H-%M-%S")?;
        match save(&folder, &name, &png) {
            Ok(file) => path = Some(file),
            Err(e) => error = Some(format!("{}: {e}", folder.display())),
        }
    }
    reply(
        serde_json::json!({"path": path, "error": error}),
        if action == Action::Save { &[] } else { &png },
    )
}

fn window(title: &str) -> (gtk::Window, glib::MainLoop) {
    let window = gtk::Window::builder().title(title).build();
    let main_loop = glib::MainLoop::new(None, false);
    let running = main_loop.clone();
    window.connect_close_request(move |_| {
        running.quit();
        glib::Propagation::Proceed
    });
    (window, main_loop)
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "--version") {
        println!("Screen Capture {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args
        .first()
        .is_some_and(|arg| matches!(arg.as_str(), "-h" | "--help"))
    {
        println!("Usage: a5os-screen-capture [smart|region|windows|scroll] [--copy|--save|--edit]");
        return Ok(());
    }
    if args
        .first()
        .is_none_or(|a| a != "--picker" && a != "--editor" && a != "--stitch")
    {
        let (mut mode, mut action) = ("smart", "both");
        for arg in &args {
            match arg.as_str() {
                "smart" | "region" | "windows" | "scroll" => mode = arg,
                "--copy" | "--save" | "--edit" => action = &arg[2..],
                _ => bail!("Unknown option {arg}. See a5os-screen-capture --help."),
            }
        }
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)?;
        bus.call_sync(
            Some("org.gnome.Shell"),
            "/org/a5os/ScreenCapture",
            "org.a5os.ScreenCapture",
            "Select",
            Some(&(mode, action).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            5000,
            gio::Cancellable::NONE,
        )
        .context("Enable the screen-capture@a5os GNOME extension to capture screenshots")?;
        return Ok(());
    }
    glib::set_prgname(Some("a5os-screen-capture"));
    glib::set_application_name("Screen Capture");
    gtk::init()?;
    gtk::Window::set_default_icon_name("a5os-screen-capture");
    let image = if args[0] == "--stitch" {
        scroll::stitch(io::stdin().lock())?
    } else {
        ImageSurface::create_from_png(&mut io::stdin().lock())?
    };
    let result = if args[0] != "--picker" {
        editor::run(image)?
    } else {
        let info = serde_json::from_str(&env::var("A5OS_CAPTURE_CONTEXT")?)?;
        match picker::run(image, info)? {
            Some((image, Action::Edit)) => editor::run(image)?,
            other => other,
        }
    };
    if let Some((image, action)) = result {
        export(&image, action)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_full_frame_shares_the_capture() {
        let source = ImageSurface::create(Format::Rgb24, 80, 48).unwrap();
        let full = Rect::between((-1., 0.), (79.8, 48.)).crop(&source).unwrap();
        assert_eq!(source.to_raw_none(), full.to_raw_none());
        let part = Rect::between((1., 0.), (80., 48.)).crop(&source).unwrap();
        assert_ne!(source.to_raw_none(), part.to_raw_none());
        assert_eq!((part.width(), part.height()), (79, 48));
    }

    #[test]
    fn reversed_drag_rounds_edges_at_fractional_scale() {
        let rect = Rect::between((24., 13.), (1., 2.)).pixels(1.5, 1.5);
        assert_eq!(
            (rect.x, rect.y, rect.width, rect.height),
            (2., 3., 34., 17.)
        );
    }

    #[test]
    fn clips_spanning_windows() {
        let rect = Rect::between((-30., -9.), (80., 140.)).clip(100., 90.);
        assert_eq!(
            (rect.x, rect.y, rect.width, rect.height),
            (0., 0., 80., 90.)
        );
        assert!(!rect.contains((80., 5.)));
    }

    #[test]
    fn captures_never_overwrite_an_existing_file() {
        let folder = env::temp_dir().join(format!("screen-capture-test-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let first = save(&folder, "a", b"first").unwrap();
        let next = save(&folder, "a", b"second").unwrap();
        assert_ne!(first, next);
        assert_eq!(fs::read(first).unwrap(), b"first");
        fs::remove_dir_all(folder).unwrap();
    }
}
