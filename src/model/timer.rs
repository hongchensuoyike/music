//! The sleep timer: a one-shot pause on the app clock.

/// The sleep timer's choices, in minutes.
pub const SLEEP_CHOICES: [u32; 5] = [15, 30, 45, 60, 90];

/// A one-shot timer that pauses playback when it runs out. It lives on the app clock rather
/// than on the audio thread, so it also counts down while paused or while a song is loading.
#[derive(Clone, Copy, Debug, Default)]
pub struct SleepTimer {
    /// The duration the user picked, kept so the sheet shows that row as current.
    pub minutes: Option<u32>,
    /// The remaining time the header pill reads.
    pub remaining_ms: u64,
    until: f64,
}

impl SleepTimer {
    pub fn active(&self) -> bool {
        self.minutes.is_some()
    }

    pub fn set(&mut self, minutes: u32, clock: f64) {
        self.minutes = Some(minutes);
        self.until = clock + f64::from(minutes) * 60.0;
        self.remaining_ms = u64::from(minutes) * 60_000;
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Refreshes the remaining time and returns whether the deadline has passed.
    pub fn tick(&mut self, clock: f64) -> bool {
        if !self.active() {
            return false;
        }
        let remaining = (self.until - clock).max(0.0);
        self.remaining_ms = (remaining * 1000.0).round() as u64;
        remaining <= 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_down_and_fires_once() {
        let mut timer = SleepTimer::default();
        assert!(!timer.active());
        assert!(!timer.tick(1_000.0));

        timer.set(15, 10.0);
        assert!(timer.active());
        assert_eq!(timer.remaining_ms, 15 * 60_000);
        assert!(!timer.tick(310.0));
        assert_eq!(timer.remaining_ms, 10 * 60_000);
        assert!(timer.tick(910.0));
        assert_eq!(timer.remaining_ms, 0);

        timer.clear();
        assert!(!timer.active());
        assert_eq!(timer.remaining_ms, 0);
    }
}
