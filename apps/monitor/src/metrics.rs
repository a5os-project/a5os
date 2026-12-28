use crate::{
    gpu::Gpu,
    process::{Group, Processes},
};
use std::{collections::HashMap, fs, path::Path, time::Instant};

pub fn bytes(mut n: f64) -> String {
    for unit in ["B", "KiB", "MiB", "GiB", "TiB"] {
        if n < 1024. || unit == "TiB" {
            return if unit == "B" || n >= 100. {
                format!("{n:.0} {unit}")
            } else {
                format!("{n:.1} {unit}")
            };
        }
        n /= 1024.;
    }
    unreachable!()
}

pub struct Reading {
    pub value: f64,
    pub text: String,
    pub detail: String,
}

impl Reading {
    fn percent(value: f64, detail: String) -> Self {
        Self {
            value,
            text: format!("{value:.0}%"),
            detail,
        }
    }
}

pub struct Snapshot {
    pub readings: [Option<Reading>; 5],
    pub groups: Vec<Group>,
    pub count: usize,
}

#[derive(Default)]
pub struct Sampler {
    cpu: Option<(u64, u64)>,
    disk: Rates,
    network: Rates,
    gpu: Option<Gpu>,
    processes: Processes,
}

fn cpu(stat: &str) -> Option<(u64, u64)> {
    let line = stat.lines().next()?.strip_prefix("cpu ")?;
    // Guest time is already included in user/nice time.
    let fields = line
        .split_ascii_whitespace()
        .take(8)
        .map(str::parse::<u64>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    Some((fields.iter().sum(), fields.get(3)? + fields.get(4)?))
}

fn memory(info: &str) -> Option<Reading> {
    let kib = |key| -> Option<u64> {
        info.lines()
            .find_map(|line| line.strip_prefix(key))?
            .split_ascii_whitespace()
            .next()?
            .parse()
            .ok()
    };
    let total = kib("MemTotal:")?;
    let used = total.checked_sub(kib("MemAvailable:")?)?;
    if total == 0 {
        return None;
    }
    Some(Reading {
        value: used as f64 * 100. / total as f64,
        text: bytes(used as f64 * 1024.),
        detail: format!("of {}", bytes(total as f64 * 1024.)),
    })
}

type Counters = HashMap<String, (u64, u64)>;

fn disks(root: &Path) -> Option<Counters> {
    // Whole hardware devices only, avoiding partitions, loop and device mapper.
    Some(
        fs::read_dir(root)
            .ok()?
            .flatten()
            .filter_map(|entry| {
                if !entry.path().join("device").exists() {
                    return None;
                }
                let stat = fs::read_to_string(entry.path().join("stat")).ok()?;
                Some((entry.file_name().into_string().ok()?, disk_bytes(&stat)?))
            })
            .collect(),
    )
}

fn disk_bytes(stat: &str) -> Option<(u64, u64)> {
    // The block layer reports 512-byte sectors even on drives with 4K sectors.
    let mut columns = stat.split_ascii_whitespace();
    let read: u64 = columns.nth(2)?.parse().ok()?;
    let write: u64 = columns.nth(3)?.parse().ok()?;
    Some((read.checked_mul(512)?, write.checked_mul(512)?))
}

fn network(dev: &str) -> Counters {
    dev.lines()
        .filter_map(|line| {
            let (name, data) = line.rsplit_once(':')?;
            let name = name.trim();
            if name == "lo" {
                return None;
            }
            let mut fields = data.split_ascii_whitespace();
            let rx = fields.next()?.parse().ok()?;
            let tx = fields.nth(7)?.parse().ok()?;
            Some((name.into(), (rx, tx)))
        })
        .collect()
}

#[derive(Default)]
struct Rates(Option<(Instant, Counters)>);

impl Rates {
    fn read(
        &mut self,
        now: Instant,
        counters: Option<Counters>,
        labels: [&str; 2],
    ) -> Option<Reading> {
        let current = counters?;
        if current.is_empty() {
            self.0 = None;
            return None;
        }
        let [first, second] = labels;
        let (then, old) = self.0.replace((now, current))?;
        let elapsed = now.duration_since(then).as_secs_f64();
        if elapsed == 0. {
            return None;
        }
        let mut a = 0.;
        let mut b = 0.;
        for (name, &(x, y)) in &self.0.as_ref()?.1 {
            if let Some(&(px, py)) = old.get(name) {
                a += x.saturating_sub(px) as f64 / elapsed;
                b += y.saturating_sub(py) as f64 / elapsed;
            }
        }
        Some(Reading {
            value: a + b,
            text: format!("{}/s", bytes(a + b)),
            detail: format!(
                "{first} {}   {second} {}",
                bytes(a).replace(' ', " "),
                bytes(b).replace(' ', " ")
            ),
        })
    }
}

impl Sampler {
    pub fn sample(&mut self) -> Snapshot {
        let now = Instant::now();
        let current = fs::read_to_string("/proc/stat").ok().and_then(|s| cpu(&s));
        let prev = std::mem::replace(&mut self.cpu, current);
        let delta = current.zip(prev).and_then(|((total, idle), (last, rest))| {
            let n = total.checked_sub(last)?;
            (n > 0).then_some((n, idle.saturating_sub(rest).min(n)))
        });
        let (groups, count) = self
            .processes
            .sample(Path::new("/proc"), delta.map(|d| d.0))
            .unwrap_or_default();
        let cpu = delta.map(|(n, idle)| {
            Reading::percent(
                (n - idle) as f64 * 100. / n as f64,
                format!("{} logical CPUs", unsafe {
                    libc::sysconf(libc::_SC_NPROCESSORS_ONLN)
                }),
            )
        });
        let memory = fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|s| memory(&s));
        let disk = self
            .disk
            .read(now, disks(Path::new("/sys/block")), ["R", "W"]);
        let network = self.network.read(
            now,
            fs::read_to_string("/proc/net/dev")
                .ok()
                .map(|s| network(&s)),
            ["↓", "↑"],
        );
        let gpu = self
            .gpu
            .get_or_insert_with(Gpu::detect)
            .busiest()
            .map(|v| Reading::percent(v as f64, "Utilization".into()));
        Snapshot {
            readings: [cpu, memory, disk, network, gpu],
            groups,
            count,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn cpu_excludes_guest_and_memory_uses_available() {
        assert_eq!(cpu("cpu  1 2 3 4 5 6 7 8 9 10\ncpu0 ..."), Some((36, 9)));
        assert_eq!(cpu("cpu 1 2 3"), None);
        let ram = memory("MemTotal: 2048 kB\nMemFree: 1 kB\nMemAvailable: 512 kB").unwrap();
        assert_eq!((ram.value, ram.text.as_str()), (75., "1.5 MiB"));
        assert!(memory("MemTotal: 99 kB").is_none());
    }

    #[test]
    fn disk_counters_use_sector_fields() {
        assert_eq!(disk_bytes("2 3 4 5 6 7 8 9 10 11 12"), Some((2048, 4096)));
        assert_eq!(disk_bytes("1 2 3"), None);
    }

    #[test]
    fn rates_use_elapsed_time_and_ignore_new_or_reset_devices() {
        let mut rates = Rates::default();
        let now = Instant::now();
        let first = network("lo: 44 0 0 0 0 0 0 0 99\nen0: 100 0 0 0 0 0 0 0 8");
        assert_eq!(first.len(), 1);
        assert!(rates.read(now, Some(first), ["↓", "↑"]).is_none());
        let next = network("en0: 300 0 0 0 0 0 0 0 2\nen1: 9999 0 0 0 0 0 0 0 8");
        let value = rates
            .read(now + Duration::from_secs(2), Some(next), ["↓", "↑"])
            .unwrap();
        assert_eq!(value.value, 100.);
    }
}
