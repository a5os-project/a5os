//! Dates as people read them, in the computer's own time zone.
use std::path::Path;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Such as "30 December 2026, 14:05".
pub fn words(time: u64) -> String {
    let time = libc::time_t::try_from(time).unwrap_or_default();
    // SAFETY: localtime_r fills the zeroed structure from a valid pointer.
    let local = unsafe {
        let mut local: libc::tm = std::mem::zeroed();
        libc::localtime_r(&raw const time, &raw mut local);
        local
    };
    let month = usize::try_from(local.tm_mon)
        .ok()
        .and_then(|month| MONTHS.get(month))
        .unwrap_or(&"?");
    format!(
        "{} {month} {}, {:02}:{:02}",
        local.tm_mday,
        local.tm_year + 1900,
        local.tm_hour,
        local.tm_min
    )
}

/// The initramfs runs in UTC. Use the time zone of the system below `root`.
pub fn use_zone_of(root: &Path) {
    let Ok(target) = std::fs::read_link(root.join("etc/localtime")) else {
        return;
    };
    let zone = match target.strip_prefix("/") {
        Ok(path) => root.join(path),
        Err(_) => root.join("etc").join(target),
    };
    // SAFETY: called before any thread starts and before the first date.
    unsafe { std::env::set_var("TZ", format!(":{}", zone.display())) };
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates_are_words() {
        // Any zone is within a day of this moment in UTC.
        let text = super::words(1_798_639_500);
        assert!(
            text.contains(" December 2026, ") && text.contains(':'),
            "{text}"
        );
    }
}
