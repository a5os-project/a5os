//! Everything a tool call can wait for: desktop events, cancellation and the end of input.
use std::collections::HashSet;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

#[derive(Default)]
struct State {
    events: u64,
    focus: Option<(String, String)>,
    waiting: HashSet<String>,
    cancelled: HashSet<String>,
    closed: bool,
}

#[derive(Default)]
pub struct Wake {
    state: Mutex<State>,
    changed: Condvar,
}

impl Wake {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn update(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.state());
        self.changed.notify_all();
    }

    /// A request was read. Only known requests can be cancelled, so the set stays small.
    pub fn queue(&self, id: &str) {
        self.state().waiting.insert(id.into());
    }

    pub fn cancel(&self, id: &str) {
        self.update(|state| {
            if state.waiting.contains(id) {
                state.cancelled.insert(id.into());
            }
        });
    }

    pub fn is_cancelled(&self, id: &str) -> bool {
        self.state().cancelled.contains(id)
    }

    /// The request is finished. Returns whether its client still wants an answer.
    pub fn finish(&self, id: &str) -> bool {
        let mut state = self.state();
        state.waiting.remove(id);
        !state.cancelled.remove(id)
    }

    pub fn close(&self) {
        self.update(|state| state.closed = true);
    }

    pub fn event(&self, focus: Option<(String, String)>) {
        self.update(|state| {
            state.events += 1;
            if focus.is_some() {
                state.focus = focus;
            }
        });
    }

    pub fn events(&self) -> u64 {
        self.state().events
    }

    /// The bus name and path that last reported keyboard focus.
    pub fn focus(&self) -> Option<(String, String)> {
        self.state().focus.clone()
    }

    /// Fails once the current request was cancelled or its client left.
    /// Requests run one at a time, so any cancelled request that is still
    /// waiting behind this one has to be told apart by its ID.
    pub fn check(&self, id: &str) -> Result<(), String> {
        let state = self.state();
        if state.closed || state.cancelled.contains(id) {
            return Err("Cancelled".into());
        }
        Ok(())
    }

    /// Returns true after an event newer than `seen`, or false at the deadline.
    pub fn wait(&self, id: &str, seen: u64, until: Instant) -> Result<bool, String> {
        let mut state = self.state();
        loop {
            if state.closed || state.cancelled.contains(id) {
                return Err("Cancelled".into());
            }
            if state.events > seen {
                return Ok(true);
            }
            let Some(left) = until.checked_duration_since(Instant::now()) else {
                return Ok(false);
            };
            state = self
                .changed
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    #[test]
    fn waits_end_with_an_event_a_deadline_or_cancellation() {
        let wake = Arc::new(Wake::default());
        let soon = || Instant::now() + Duration::from_millis(20);
        assert_eq!(wake.wait("1", 0, soon()), Ok(false));
        wake.event(None);
        assert_eq!(wake.wait("1", 0, soon()), Ok(true));
        wake.queue("1");
        let other = wake.clone();
        let thread = std::thread::spawn(move || {
            other.wait("1", 1, Instant::now() + Duration::from_secs(20))
        });
        wake.cancel("2");
        wake.cancel("1");
        assert!(thread.join().unwrap().is_err());
        assert!(!wake.finish("1"));
        assert!(wake.check("1").is_ok(), "A later request can reuse the ID");
        wake.close();
        assert!(wake.wait("3", 1, soon()).is_err());
    }
}
