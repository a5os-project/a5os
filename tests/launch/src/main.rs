//! Observe packaged applications from outside their process on a private Xvfb.
use std::env;
use std::fs;
use std::io::{Error, Result as IoResult};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::{Event, xproto::*};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const LIMIT: Duration = Duration::from_secs(8);

// Terminate the test app even if a measurement fails or the app stops responding.
struct App(Child);
impl Drop for App {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl App {
    fn check(&mut self, start: Instant) -> Result<()> {
        if let Some(status) = self.0.try_wait()? {
            return Err(format!("App exited unexpectedly ({status})").into());
        }
        if start.elapsed() > LIMIT {
            return Err("Window did not respond in time".into());
        }
        Ok(())
    }

    fn proc_value(&self, file: &str, key: &str) -> IoResult<u64> {
        fs::read_to_string(format!("/proc/{}/{file}", self.0.id()))?
            .lines()
            .find_map(|line| {
                line.strip_prefix(key)?
                    .split_whitespace()
                    .next()?
                    .parse()
                    .ok()
            })
            .ok_or_else(|| Error::other(format!("Missing {key} in {file}")))
    }

    fn ticks(&self) -> IoResult<u64> {
        // After the process name (which can contain spaces), utime starts at index 11.
        let stat = fs::read_to_string(format!("/proc/{}/stat", self.0.id()))?;
        let mut fields = stat
            .rsplit_once(')')
            .ok_or_else(|| Error::other("bad stat"))?
            .1
            .split_whitespace()
            .skip(11);
        let mut next = || {
            fields
                .next()
                .and_then(|s| s.parse::<u64>().ok())
                .ok_or_else(|| Error::other("bad time"))
        };
        Ok(next()? + next()?)
    }
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.
}

fn measure(app: &str, hz: f64) -> Result<[f64; 5]> {
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;
    conn.change_window_attributes(
        root,
        &ChangeWindowAttributesAux::new().event_mask(EventMask::SUBSTRUCTURE_NOTIFY),
    )?
    .check()?;
    let atom = |name| -> Result<_> { Ok(conn.intern_atom(false, name)?.reply()?.atom) };
    let pid = atom(b"_NET_WM_PID")?;
    let wm = atom(b"WM_PROTOCOLS")?;
    let delete = atom(b"WM_DELETE_WINDOW")?;
    let mut command = Command::new(format!("usr/bin/a5os-{app}"));
    command
        .env("GSK_RENDERER", if app == "player" { "gl" } else { "cairo" })
        .stdout(Stdio::null())
        .stdin(Stdio::null());
    let start = Instant::now();
    let mut process = App(command.spawn()?);
    let (id, width, mapped) = loop {
        process.check(start)?;
        match conn.poll_for_event()? {
            Some(Event::MapNotify(event)) => {
                let stamp = ms(start);
                let owner = conn
                    .get_property(false, event.window, pid, AtomEnum::CARDINAL, 0, 1)?
                    .reply()?;
                if owner.value32().and_then(|mut p| p.next()) != Some(process.0.id()) {
                    continue;
                }
                let geo = conn.get_geometry(event.window)?.reply()?;
                if geo.width >= 200 && geo.height >= 150 {
                    break (event.window, geo.width, stamp);
                }
            }
            None => sleep(Duration::from_millis(1)),
            _ => {}
        }
    };
    // Empty mapped windows are often still transparent. Sample the center of the
    // header, excluding outer shadows, until it actually contains artwork/text.
    loop {
        process.check(start)?;
        let pixels = conn
            .get_image(ImageFormat::Z_PIXMAP, id, 40, 20, width - 80, 32, u32::MAX)?
            .reply()?
            .data;
        if pixels
            .chunks_exact(usize::from(width - 80) * 4)
            .any(|row| row.chunks_exact(4).any(|p| p != &row[..4]))
        {
            break;
        }
        sleep(Duration::from_millis(2));
    }
    let paint = ms(start);
    sleep(Duration::from_secs(1));
    let pss = process.proc_value("smaps_rollup", "Pss:")? as f64 / 1024.;
    let ticks = process.ticks()?;
    let idle = Instant::now();
    sleep(Duration::from_secs(1));
    let cpu = (process.ticks()? - ticks) as f64 * 100. / hz / idle.elapsed().as_secs_f64();
    let request = ClientMessageEvent::new(32, id, wm, [delete, x11rb::CURRENT_TIME, 0, 0, 0]);
    let close = Instant::now();
    conn.send_event(false, id, EventMask::NO_EVENT, request)?
        .check()?;
    loop {
        if let Some(status) = process.0.try_wait()? {
            if !status.success() {
                return Err(format!("Close failed ({status})").into());
            }
            break;
        }
        if close.elapsed() > LIMIT {
            return Err("Close timed out".into());
        }
        sleep(Duration::from_millis(1));
    }
    Ok([mapped, paint, pss, cpu, ms(close)])
}

fn main() -> Result<()> {
    if env::var("A5OS_LAUNCH_TEST")? != "private"
        || env::var("DBUS_SYSTEM_BUS_ADDRESS")? != env::var("DBUS_SESSION_BUS_ADDRESS")?
    {
        return Err("Run through tests/launch.sh".into());
    }
    let hz: f64 = env::var("CLK_TCK")?.parse()?;
    let warm: usize = env::var("WARM_RUNS")?.parse()?;
    if !(1..=99).contains(&warm) {
        return Err("Expected 1 to 99 warm runs".into());
    }
    let apps = [
        "calculator",
        "disks",
        "monitor",
        "editor",
        "preview",
        "player",
        "settings",
    ];
    let filter = env::args().skip(1).collect::<Vec<_>>();
    for name in &filter {
        if !apps.contains(&name.as_str()) {
            return Err(format!("Unknown app {name}, choose from {}", apps.join(", ")).into());
        }
    }
    println!("app,run,map_ms,header_ms,pss_mib,idle_cpu_pct,close_ms");
    for app in apps {
        if !filter.is_empty() && !filter.iter().any(|name| name == app) {
            continue;
        }
        let mut samples = Vec::new();
        let report = |run: &str, [map, paint, pss, cpu, close]: [f64; 5]| {
            println!("{app},{run},{map:.2},{paint:.2},{pss:.2},{cpu:.2},{close:.2}");
        };
        for index in 0..=warm {
            let sample = measure(app, hz).map_err(|e| format!("{app}: {e}"))?;
            if index == 0 {
                report("initial", sample);
            } else {
                report(&index.to_string(), sample);
                samples.push(sample);
            }
        }
        report(
            "median",
            std::array::from_fn(|i| {
                samples.sort_by(|a, b| a[i].total_cmp(&b[i]));
                (samples[(warm - 1) / 2][i] + samples[warm / 2][i]) / 2.
            }),
        );
    }
    Ok(())
}
