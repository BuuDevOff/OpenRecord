//! The program side of a running stream in the summary beside Go Live
//! (ADR-0100, ADR-0132): frames the program lost and packets the
//! stream's timestamp guard left out reach every channel alike, so they
//! belong to the stream's summary, not to one channel's row.
//!
//! The chip keeps its text, and so its width; the summary's accessible
//! name says what happened since the stream started, and the dot turns
//! amber while it is happening: from one read to the next, a count rose.
//! Everything here is pure; the health is read with the statuses, about
//! once a second (see [`super::sampling`]).

use openrecord_application::ports::live::LiveHealth;

use super::stream_status::LiveSummary;
use crate::components::StatusTone;
use crate::locale::{fill, Key, Language};

/// `count` said with `one` or `many`, in `language`.
fn counted(count: u64, one: Key, many: Key, language: Language) -> String {
    let key = if count == 1 { one } else { many };
    fill(key, language, &[("count", &count.to_string())])
}

/// What the summary's accessible name adds for `health` in `language`,
/// as "the program lost 12 frames; 3 packets were left out for their
/// timestamps"; `None` while nothing was lost, left out or reported.
pub fn health_note(health: &LiveHealth, language: Language) -> Option<String> {
    let mut parts = Vec::new();
    if health.frames_lost > 0 {
        parts.push(counted(
            health.frames_lost,
            Key::StreamLostFramesOne,
            Key::StreamLostFramesMany,
            language,
        ));
    }
    if health.packets_left_out > 0 {
        parts.push(counted(
            health.packets_left_out,
            Key::StreamLeftOutOne,
            Key::StreamLeftOutMany,
            language,
        ));
    }
    if health.time_jumps > 0 {
        parts.push(counted(
            health.time_jumps,
            Key::StreamJumpedOne,
            Key::StreamJumpedMany,
            language,
        ));
    }
    if health.drift_episodes > 0 {
        parts.push(counted(
            health.drift_episodes,
            Key::StreamDriftedOne,
            Key::StreamDriftedMany,
            language,
        ));
    }
    parts
        .into_iter()
        .reduce(|first, second| joined(&first, &second, language))
}

/// `first` and `second` joined by a semicolon, as `language` writes it.
fn joined(first: &str, second: &str, language: Language) -> String {
    fill(
        Key::StreamNoteJoin,
        language,
        &[("first", first), ("second", second)],
    )
}

/// The program side of the stream from one read to the next.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct HealthWatch {
    /// The last health read while a stream ran.
    last: Option<LiveHealth>,
}

impl HealthWatch {
    /// Read `health`: whether frames were lost, packets left out or
    /// anomalies reported since the read before. A stream that ended is
    /// forgotten, so the next one starts from nothing.
    pub fn observe(&mut self, health: Option<LiveHealth>) -> bool {
        let Some(now) = health else {
            self.last = None;
            return false;
        };
        let before = self.last.replace(now).unwrap_or_default();
        now.frames_lost > before.frames_lost
            || now.packets_left_out > before.packets_left_out
            || now.time_jumps > before.time_jumps
            || now.drift_episodes > before.drift_episodes
    }
}

/// `summary` with the program side of the stream: [`health_note`] after
/// its accessible name, in `language`, and an amber dot while
/// `worsening` (see [`HealthWatch::observe`]) unless a failed channel
/// keeps it red.
pub fn with_health(
    summary: Option<LiveSummary>,
    health: Option<&LiveHealth>,
    worsening: bool,
    language: Language,
) -> Option<LiveSummary> {
    let mut summary = summary?;
    if let Some(note) = health.and_then(|health| health_note(health, language)) {
        summary.label = joined(&summary.label, &note, language).into();
    }
    if worsening && summary.tone == StatusTone::Accent {
        summary.tone = StatusTone::Warning;
    }
    Some(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(tone: StatusTone) -> LiveSummary {
        LiveSummary {
            text: "Live · 6.2 Mbps".into(),
            label: "Live · 6.2 Mbps, on 2 of 2 channels".into(),
            tone,
            failed: Vec::new(),
            longest_live: None,
        }
    }

    #[test]
    fn a_clean_program_adds_nothing() {
        assert_eq!(health_note(&LiveHealth::default(), Language::English), None);
        let calm = with_health(
            Some(summary(StatusTone::Accent)),
            Some(&LiveHealth::default()),
            false,
            Language::English,
        );
        assert_eq!(calm, Some(summary(StatusTone::Accent)));
        assert_eq!(
            with_health(None, Some(&LiveHealth::default()), true, Language::English),
            None
        );
    }

    #[test]
    fn the_note_counts_what_the_program_lost_and_left_out() {
        let health = LiveHealth {
            frames_lost: 12,
            packets_left_out: 1,
            time_jumps: 2,
            drift_episodes: 1,
        };
        assert_eq!(
            health_note(&health, Language::English).as_deref(),
            Some(
                "the program lost 12 frames; 1 packet was left out for their timestamps; \
                 the stream's time jumped 2 times; the sound drifted from the picture 1 time"
            )
        );
        let one = LiveHealth {
            frames_lost: 1,
            ..LiveHealth::default()
        };
        assert_eq!(
            health_note(&one, Language::English).as_deref(),
            Some("the program lost 1 frame")
        );
        let left_out = LiveHealth {
            packets_left_out: 10,
            ..LiveHealth::default()
        };
        let shown = with_health(
            Some(summary(StatusTone::Accent)),
            Some(&left_out),
            false,
            Language::English,
        )
        .expect("a summary");
        assert_eq!(shown.text, "Live · 6.2 Mbps", "the chip keeps its width");
        assert_eq!(
            shown.label,
            "Live · 6.2 Mbps, on 2 of 2 channels; 10 packets were left out for their timestamps"
        );
        assert_eq!(shown.tone, StatusTone::Accent, "not while it holds still");
    }

    #[test]
    fn the_note_speaks_french() {
        let health = LiveHealth {
            frames_lost: 12,
            packets_left_out: 1,
            ..LiveHealth::default()
        };
        assert_eq!(
            health_note(&health, Language::French).as_deref(),
            Some(
                "le programme a perdu 12 images\u{a0}; 1 paquet a été écarté pour son \
                 horodatage"
            )
        );
    }

    #[test]
    fn the_dot_turns_amber_while_the_counts_rise_but_a_failure_stays_red() {
        let mut watch = HealthWatch::default();
        let clean = LiveHealth::default();
        let lost = LiveHealth {
            frames_lost: 3,
            ..LiveHealth::default()
        };
        assert!(!watch.observe(Some(clean)));
        assert!(watch.observe(Some(lost)), "frames were lost since");
        assert!(!watch.observe(Some(lost)), "nothing more since");
        let worse = LiveHealth {
            packets_left_out: 1,
            ..lost
        };
        assert!(watch.observe(Some(worse)));
        // The stream ended: the next one starts from nothing.
        assert!(!watch.observe(None));
        assert!(watch.observe(Some(lost)));

        let amber = with_health(
            Some(summary(StatusTone::Accent)),
            Some(&lost),
            true,
            Language::English,
        )
        .expect("a summary");
        assert_eq!(amber.tone, StatusTone::Warning);
        let red = with_health(
            Some(summary(StatusTone::Danger)),
            Some(&lost),
            true,
            Language::English,
        )
        .expect("a summary");
        assert_eq!(red.tone, StatusTone::Danger);
    }

    #[test]
    fn the_go_live_state_shows_the_health_read_with_the_statuses() {
        use std::time::Duration;

        use openrecord_application::ports::live::LiveStatus;
        use openrecord_application::ports::streaming::{
            DestinationStatus, LinkStatus, OutputCounters,
        };
        use openrecord_domain::ids::DestinationId;

        use super::super::live::LiveState;

        let statuses = [DestinationStatus {
            destination: DestinationId::from_raw(1),
            status: LinkStatus::Live {
                bitrate_kbps: 6_200,
                dropped_frames: 0,
                congested: false,
            },
            counters: OutputCounters::default(),
            live_for: Some(Duration::from_secs(5)),
        }];
        let mut state = LiveState::default();
        state.finish(LiveStatus::Live { destinations: 1 });
        state.apply_health(Some(LiveHealth::default()));
        assert!(state.apply_destinations(&statuses));
        let calm = state.summary().expect("a summary").clone();
        assert_eq!(calm.label, "Live · 6.2 Mbps, on 1 of 1 channel");
        assert_eq!(calm.tone, StatusTone::Accent);

        let lost = LiveHealth {
            frames_lost: 4,
            ..LiveHealth::default()
        };
        state.apply_health(Some(lost));
        assert!(state.apply_destinations(&statuses), "the summary changed");
        let shown = state.summary().expect("a summary");
        assert_eq!(
            shown.label,
            "Live · 6.2 Mbps, on 1 of 1 channel; the program lost 4 frames"
        );
        assert_eq!(shown.tone, StatusTone::Warning);
        // Nothing more lost: the note stays, the dot is lit again.
        state.apply_health(Some(lost));
        assert!(state.apply_destinations(&statuses));
        let still = state.summary().expect("a summary");
        assert!(still.label.ends_with("the program lost 4 frames"));
        assert_eq!(still.tone, StatusTone::Accent);
    }
}
