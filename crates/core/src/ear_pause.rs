//! What to resume after an earbud goes back in. Only what GlassShell paused is ever resumed.

use std::time::{Duration, Instant};

/// After this long the listener has moved on: a bud going back in starts nothing.
pub const EAR_RESUME_WINDOW: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Default)]
pub struct EarPause {
    sessions: Vec<String>,
    /// Buds that were in the ears before the pause.
    worn_before: u8,
    at: Option<Instant>,
}

impl EarPause {
    /// Call with what a pause actually stopped; nothing stopped keeps the earlier memory.
    pub fn paused(&mut self, sessions: Vec<String>, worn_before: u8, now: Instant) {
        if sessions.is_empty() {
            return;
        }
        *self = Self {
            sessions,
            worn_before,
            at: Some(now),
        };
    }

    /// Call when more buds are worn. Returns what to resume, once.
    pub fn take_resume(&mut self, worn: u8, now: Instant) -> Vec<String> {
        let Some(at) = self.at else {
            return Vec::new();
        };
        if now.duration_since(at) > EAR_RESUME_WINDOW {
            *self = Self::default();
            return Vec::new();
        }
        if worn < self.worn_before {
            return Vec::new();
        }
        std::mem::take(self).sessions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resumes_once_and_only_when_all_buds_are_back() {
        let t = Instant::now();
        let mut e = EarPause::default();
        assert!(e.take_resume(2, t).is_empty(), "nothing was paused");
        e.paused(vec!["player".into()], 2, t);
        e.paused(Vec::new(), 1, t);
        assert!(e.take_resume(1, t).is_empty(), "one bud still out");
        assert_eq!(e.take_resume(2, t), vec!["player".to_string()]);
        assert!(e.take_resume(2, t).is_empty());
    }

    #[test]
    fn forgets_after_the_window() {
        let t = Instant::now();
        let mut e = EarPause::default();
        e.paused(vec!["player".into()], 1, t);
        let late = t + EAR_RESUME_WINDOW + Duration::from_secs(1);
        assert!(e.take_resume(1, late).is_empty());
    }
}
