//! What the usage statistics count (ADR-0369), with a consent of their
//! own: totals added up on this computer and told as things are done, once a
//! minute at most (ADR-0381). They say how often, and nothing on who.

/// Something counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Used {
    /// Open Record was started.
    Starts,
    /// It was the first start on this computer.
    FirstStarts,
    /// It was another version than the time before.
    Updates,
    /// The time before did not end normally.
    UnexpectedEnds,
    /// A recording was started.
    Recordings,
    /// A stream was started.
    Streams,
    /// A clip was saved.
    Clips,
    /// A stream reached several destinations.
    Multistreams,
    /// Several videos were encoded at once.
    MultiEncodes,
    /// A stream had an Instant Delay.
    DelayedStreams,
    /// Seconds open.
    OpenSeconds,
    /// Seconds recording.
    RecordingSeconds,
    /// Seconds streaming.
    StreamingSeconds,
}

impl Used {
    /// Everything counted, the durations last.
    pub const ALL: [Self; 13] = [
        Self::Starts,
        Self::FirstStarts,
        Self::Updates,
        Self::UnexpectedEnds,
        Self::Recordings,
        Self::Streams,
        Self::Clips,
        Self::Multistreams,
        Self::MultiEncodes,
        Self::DelayedStreams,
        Self::OpenSeconds,
        Self::RecordingSeconds,
        Self::StreamingSeconds,
    ];

    /// Whether it counts seconds.
    #[must_use]
    pub const fn is_time(self) -> bool {
        matches!(
            self,
            Self::OpenSeconds | Self::RecordingSeconds | Self::StreamingSeconds
        )
    }

    /// Its name, in the file and, for a count, in a report.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Starts => "starts",
            Self::FirstStarts => "first_starts",
            Self::Updates => "updates",
            Self::UnexpectedEnds => "unexpected_ends",
            Self::Recordings => "recordings",
            Self::Streams => "streams",
            Self::Clips => "clips",
            Self::Multistreams => "multistreams",
            Self::MultiEncodes => "multi_encodes",
            Self::DelayedStreams => "delayed_streams",
            Self::OpenSeconds => "open_seconds",
            Self::RecordingSeconds => "recording_seconds",
            Self::StreamingSeconds => "streaming_seconds",
        }
    }
}

/// How often each thing was done.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UsageTotals([u64; Used::ALL.len()]);

impl UsageTotals {
    /// How often `used` was.
    #[must_use]
    pub const fn get(&self, used: Used) -> u64 {
        self.0[used as usize]
    }

    /// Add `more` to `used`.
    pub const fn add(&mut self, used: Used, more: u64) {
        let count = &mut self.0[used as usize];
        *count = count.saturating_add(more);
    }
}

/// The totals of some days, ready to be told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageReport {
    /// Drawn at random for this report alone.
    pub id: u128,
    /// The days they cover, from 1.
    pub days: u32,
    /// The totals.
    pub totals: UsageTotals,
    /// The language chosen for the interface, such as `fr`; `None` for the
    /// system's.
    pub language: Option<String>,
    /// Whether the theme is the dark one; `None` when none was chosen.
    pub dark: Option<bool>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_thing_has_a_count_of_its_own() {
        let mut totals = UsageTotals::default();
        for (at, used) in Used::ALL.into_iter().enumerate() {
            totals.add(used, at as u64 + 1);
        }
        for (at, used) in Used::ALL.into_iter().enumerate() {
            assert_eq!(totals.get(used), at as u64 + 1, "{}", used.name());
        }
    }
}
