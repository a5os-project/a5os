use super::{Target, descriptors};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

#[derive(Default)]
pub(super) struct Sampler {
    last: Option<(Instant, u64)>,
    tasks: crate::process::Threads,
}

pub(super) struct Summary {
    pub cpu: Option<f64>,
    pub memory: u64,
    pub threads: u64,
    pub uptime: String,
    pub state: &'static str,
    pub exe: Option<PathBuf>,
}

fn uptime(seconds: u64) -> String {
    let clock = format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60
    );
    match seconds / 86400 {
        0 => clock,
        days => format!("{days}d {clock}"),
    }
}

pub(super) enum Detail {
    Summary,
    Threads(Option<Vec<[String; 4]>>, Option<(u32, String)>),
    Paths(Option<descriptors::Entries>),
}

impl Sampler {
    pub fn reset_threads(&mut self) {
        self.tasks = crate::process::Threads::default();
    }

    pub fn read(
        &mut self,
        target: &Target,
        page: &str,
        selected: Option<u32>,
    ) -> Option<(Summary, Detail)> {
        if !target.is_current() {
            return None;
        }
        let root = PathBuf::from(format!("/proc/{}", target.pid));
        let summary = self.summary(&root)?;
        let detail = match page {
            "Threads" => {
                let rows = self.tasks.sample(target).ok();
                let tid = selected.or_else(|| rows.as_ref()?.first()?[1].parse().ok());
                let schedule =
                    tid.and_then(|id| Some((id, crate::threads::scheduling(&root, id)?)));
                Detail::Threads(rows, schedule)
            }
            "Files" | "Network" => Detail::Paths(descriptors::read(&root, page == "Network").ok()),
            _ => Detail::Summary,
        };
        target.is_current().then_some((summary, detail))
    }

    fn summary(&mut self, root: &Path) -> Option<Summary> {
        let bytes = fs::read(root.join("stat")).ok()?;
        let stat = String::from_utf8_lossy(&bytes);
        // comm can contain whitespace, line breaks and closing parentheses.
        let fields: Vec<_> = stat
            .rsplit_once(')')?
            .1
            .split_ascii_whitespace()
            .take(22)
            .collect();
        let number = |n: usize| fields.get(n - 3)?.parse::<u64>().ok();
        let state = match *fields.first()? {
            "R" => "Running",
            "S" => "Sleeping",
            "D" => "Waiting",
            "I" => "Idle",
            "T" | "t" => "Stopped",
            "Z" | "X" | "x" => return None,
            _ => "Other",
        };
        // SAFETY: sysconf only reads the system's clock tick frequency and page size.
        let (hz, page) = unsafe {
            (
                libc::sysconf(libc::_SC_CLK_TCK),
                libc::sysconf(libc::_SC_PAGESIZE),
            )
        };
        if hz <= 0 || page <= 0 {
            return None;
        }
        let ticks = number(14)?.checked_add(number(15)?)?;
        let now = Instant::now();
        let cpu = self.last.replace((now, ticks)).and_then(|(then, old)| {
            let elapsed = now.duration_since(then).as_secs_f64();
            let delta = ticks.checked_sub(old)?;
            (elapsed > 0.).then(|| 100. * delta as f64 / (hz as f64 * elapsed))
        });
        let since_boot = fs::read_to_string("/proc/uptime")
            .ok()?
            .split_ascii_whitespace()
            .next()?
            .parse::<f64>()
            .ok()?;
        Some(Summary {
            cpu,
            state,
            threads: number(20)?,
            memory: number(24)?.checked_mul(page as u64)?,
            uptime: uptime((since_boot - number(22)? as f64 / hz as f64) as u64),
            exe: fs::read_link(root.join("exe"))
                .ok()
                .filter(|p| p.is_absolute()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn summary_handles_odd_names_and_does_not_report_zombies() {
        let root = std::env::temp_dir().join(gtk::glib::uuid_string_random());
        fs::create_dir(&root).unwrap();
        let write = |state| {
            fs::write(
                root.join("stat"),
                format!("44 (a ) b\n) {state} 0 0 0 0 0 0 0 0 0 0 12 3 0 0 20 0 7 0 2 0 9"),
            )
            .unwrap()
        };
        let mut sampler = Sampler::default();
        write('R');
        let data = sampler.summary(&root).unwrap();
        assert_eq!(data.state, "Running");
        assert_eq!(data.threads, 7);
        assert!(data.memory > 0 && data.cpu.is_none());
        assert_eq!(sampler.summary(&root).unwrap().cpu, Some(0.));
        write('Z');
        assert!(sampler.summary(&root).is_none());
        assert_eq!(uptime(90061), "1d 01:01:01");
        fs::remove_dir_all(root).unwrap();
    }
}
