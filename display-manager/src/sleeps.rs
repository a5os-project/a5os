//! Notice that the computer slept between the password and the desktop.
//!
//! Someone can enter the password and close the lid at once. The computer then
//! sleeps before any program of the session runs, and none of them hears about it.
//! The greeter notes the kernel's counters with the password. The session compares.
use rustix::time::{ClockId, clock_gettime};
use std::time::Duration;

pub const VARIABLE: &str = "A5OS_SLEEPS";

/// Successful and failed sleeps, then the milliseconds spent asleep.
pub fn now() -> String {
    // The clocks also cover hibernation, but can miss a sleep of under a second.
    let count = |name| {
        std::fs::read_to_string(format!("/sys/power/suspend_stats/{name}"))
            .ok()
            .and_then(|text| text.trim().parse::<u64>().ok())
            .unwrap_or(0)
    };
    let clock = |id| Duration::try_from(clock_gettime(id)).unwrap_or_default();
    let monotonic = clock(ClockId::Monotonic);
    let asleep = clock(ClockId::Boottime).saturating_sub(monotonic);
    format!(
        "{}:{}:{}",
        count("success"),
        count("fail"),
        asleep.as_millis()
    )
}

/// Anything unreadable counts as a sleep, so that the session locks.
pub fn since(before: &str) -> bool {
    differ(before, &now())
}

fn differ(before: &str, after: &str) -> bool {
    let parse = |text: &str| -> Option<[u64; 3]> {
        let numbers: Option<Vec<_>> = text.split(':').map(|part| part.parse().ok()).collect();
        numbers?.try_into().ok()
    };
    match (parse(before), parse(after)) {
        // Reading two clocks takes a moment, so they never agree exactly.
        (Some(a), Some(b)) => a[..2] != b[..2] || a[2].abs_diff(b[2]) > 500,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_sleep_or_doubt_counts() {
        assert!(!since(&now()));
        assert!(!differ("3:0:81000", "3:0:81002"));
        assert!(differ("3:0:81000", "4:0:81000"), "a short sleep");
        assert!(differ("3:0:81000", "3:1:81000"), "a failed sleep");
        assert!(differ("3:0:81000", "3:0:95000"), "hibernation");
        for damaged in ["", "3:0", "3:0:x", "3:0:81000:1"] {
            assert!(differ(damaged, "3:0:81000"), "{damaged:?}");
        }
    }
}
