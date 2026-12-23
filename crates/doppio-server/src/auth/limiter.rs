use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::error::{Error, Result};

const MAX_KEYS: usize = 10_000;

/// Counts attempts per key inside a sliding window. A login takes back the ones that were right,
/// so what is left are failures.
pub struct RateLimiter {
    max: usize,
    window: Duration,
    failures: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl RateLimiter {
    pub fn new(max: usize, window: Duration) -> Self {
        Self {
            max,
            window,
            failures: Mutex::new(HashMap::new()),
        }
    }

    /// Counts an attempt as a failure before its outcome is known, so attempts made at the same
    /// moment cannot pass the limit together. Fails with a retry time if the key has used up
    /// its failures. An attempt that turns out well is taken back with `forgive` or `clear`.
    pub fn attempt(&self, key: &str) -> Result<()> {
        let now = Instant::now();
        let mut failures = self.failures.lock().unwrap_or_else(PoisonError::into_inner);
        if failures.len() >= MAX_KEYS {
            failures.retain(|_, recent| {
                recent
                    .back()
                    .is_some_and(|at| now.duration_since(*at) < self.window)
            });
        }
        let recent = failures.entry(key.to_owned()).or_default();
        while recent
            .front()
            .is_some_and(|at| now.duration_since(*at) >= self.window)
        {
            recent.pop_front();
        }
        if recent.len() >= self.max {
            let wait = recent.front().map_or(self.window, |at| {
                self.window.saturating_sub(now.duration_since(*at))
            });
            return Err(Error::rate_limited(wait.as_secs().max(1)));
        }
        recent.push_back(now);
        Ok(())
    }

    pub fn forgive(&self, key: &str) {
        let mut failures = self.failures.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(recent) = failures.get_mut(key) {
            recent.pop_back();
        }
    }

    pub fn clear(&self, key: &str) {
        self.failures
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_blocked_after_max_failures_and_others_are_not() {
        let limiter = RateLimiter::new(3, Duration::from_secs(60));
        for _ in 0..3 {
            assert!(limiter.attempt("a").is_ok());
        }
        assert!(limiter.attempt("a").is_err());
        assert!(limiter.attempt("b").is_ok());
        limiter.clear("a");
        assert!(limiter.attempt("a").is_ok());
    }

    #[test]
    fn a_forgiven_attempt_does_not_count() {
        let limiter = RateLimiter::new(1, Duration::from_secs(60));
        for _ in 0..5 {
            assert!(limiter.attempt("a").is_ok());
            limiter.forgive("a");
        }
    }

    #[test]
    fn failures_leave_the_window() {
        let limiter = RateLimiter::new(1, Duration::from_millis(20));
        assert!(limiter.attempt("a").is_ok());
        assert!(limiter.attempt("a").is_err());
        std::thread::sleep(Duration::from_millis(40));
        assert!(limiter.attempt("a").is_ok());
    }
}
