//! The two small helpers the worker loop is built from: periodic timers and
//! "only send what changed".

use std::time::{Duration, Instant};

/// A periodic job: [`Every::due`] is true once per period.
pub struct Every {
    period: Duration,
    next: Instant,
}

impl Every {
    /// Due right away, then every `period`.
    pub fn new(period: Duration) -> Self {
        Every { period, next: Instant::now() }
    }

    /// First due after `delay`, then every `period`.
    pub fn starting_in(period: Duration, delay: Duration) -> Self {
        Every { period, next: Instant::now() + delay }
    }

    /// True (once) when the job should run; the next run is then a period away.
    pub fn due(&mut self, now: Instant) -> bool {
        if now < self.next {
            return false;
        }
        self.next = now + self.period;
        true
    }

    /// Run after `delay` instead (e.g. right after a command changed what this job reads).
    pub fn again_in(&mut self, delay: Duration) {
        self.next = Instant::now() + delay;
    }
}

/// The last value sent to the UI, so unchanged values aren't sent again
/// (every update re-renders every bar and popout).
pub struct Last<T>(Option<T>);

impl<T: PartialEq + Clone> Last<T> {
    pub fn new() -> Self {
        Last(None)
    }

    /// True if `value` differs from the last one (it then becomes the last one).
    pub fn changed(&mut self, value: &T) -> bool {
        if self.0.as_ref() == Some(value) {
            return false;
        }
        self.0 = Some(value.clone());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_runs_once_per_period() {
        let mut job = Every::new(Duration::from_secs(1));
        let start = Instant::now();
        assert!(job.due(start));
        assert!(!job.due(start + Duration::from_millis(500)));
        assert!(job.due(start + Duration::from_millis(1000)));
        assert!(!job.due(start + Duration::from_millis(1500)));
    }

    #[test]
    fn last_reports_changes_only() {
        let mut last = Last::new();
        assert!(last.changed(&1));
        assert!(!last.changed(&1));
        assert!(last.changed(&2));
    }
}
