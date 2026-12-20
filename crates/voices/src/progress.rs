//! Download progress, reported at a bounded rate (RULE-205).

use std::time::{Duration, Instant};

const INTERVAL: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

pub(crate) struct Reporter<'a> {
    progress: Progress,
    last: Option<Instant>,
    sink: &'a mut dyn FnMut(Progress),
}

impl<'a> Reporter<'a> {
    pub(crate) fn new(total: u64, sink: &'a mut dyn FnMut(Progress)) -> Self {
        Self {
            progress: Progress { done: 0, total },
            last: None,
            sink,
        }
    }

    /// Counts `bytes`, and reports when the last report is at least [`INTERVAL`] old.
    pub(crate) fn add(&mut self, bytes: u64) {
        self.progress.done += bytes;
        if self.last.is_none_or(|at| at.elapsed() >= INTERVAL) {
            self.report();
        }
    }

    pub(crate) fn report(&mut self) {
        self.last = Some(Instant::now());
        (self.sink)(self.progress);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_and_the_forced_report_always_arrive() {
        let mut seen = Vec::new();
        let mut sink = |progress| seen.push(progress);
        let mut reporter = Reporter::new(9, &mut sink);
        reporter.add(2);
        reporter.add(7);
        reporter.report();
        assert_eq!(seen.first(), Some(&Progress { done: 2, total: 9 }));
        assert_eq!(seen.last(), Some(&Progress { done: 9, total: 9 }));
    }
}
