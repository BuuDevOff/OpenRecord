//! A sound level as a state that does not flutter.

use std::time::Duration;

/// How far under its level a sound falls before it counts as quieter.
pub const FALL_DB: f32 = 3.0;

/// How long it stays there before it counts as quieter: a voice stops
/// between two words.
pub const HOLD: Duration = Duration::from_millis(500);

/// Whether a sound is over a level: at once when it reaches it, and no
/// more once it stayed [`FALL_DB`] under it for [`HOLD`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LevelGate {
    over: bool,
    quiet_since: Option<Duration>,
}

impl LevelGate {
    /// Read `level` at `now`; returns whether the sound is over `threshold`,
    /// both in dBFS.
    pub fn read(&mut self, level: f32, threshold: f32, now: Duration) -> bool {
        if level >= threshold {
            self.over = true;
            self.quiet_since = None;
        } else if self.over && level < threshold - FALL_DB {
            let since = *self.quiet_since.get_or_insert(now);
            if now.saturating_sub(since) >= HOLD {
                self.over = false;
                self.quiet_since = None;
            }
        } else {
            self.quiet_since = None;
        }
        self.over
    }
}
