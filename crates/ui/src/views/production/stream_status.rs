//! How the stream's status per destination reads (TASK.md 9.5a,
//! ADR-0072): on each channel's row of the Channels panel, and summed up
//! beside Go Live in the transport bar.
//!
//! The statuses come from the stream status port with each resource
//! sample, about once a second while the tab is shown (see
//! [`super::sampling`]). Everything here is pure, and its texts are made
//! when a sample changes what is shown, never while drawing: the
//! Production view renders with every preview frame.

use gpui::SharedString;
use openrecord_application::ports::streaming::{DestinationStatus, LinkStatus, StreamFailure};
use openrecord_domain::ids::DestinationId;

use super::controls::elapsed;
use crate::components::StatusTone;

/// A few words for `failure`, for a channel's row. The full sentence
/// ([`StreamFailure::message`]) goes to its accessible description.
pub fn short_reason(failure: StreamFailure) -> &'static str {
    match failure {
        StreamFailure::NotConfigured => "No server or key",
        StreamFailure::UnsupportedProtocol => "Protocol not supported",
        StreamFailure::UnsupportedCodec => "Codec not accepted",
        StreamFailure::InvalidServerUrl => "Invalid server URL",
        StreamFailure::HostNotFound => "Server not found",
        StreamFailure::ConnectionRefused => "Connection refused",
        StreamFailure::TimedOut => "Timed out",
        StreamFailure::ConnectionLost => "Connection lost",
        StreamFailure::Stalled => "Network stalled",
        StreamFailure::Certificate => "Certificate rejected",
        StreamFailure::Tls => "Secure connection failed",
        StreamFailure::Handshake => "Handshake failed",
        StreamFailure::Rejected => "Stream key rejected",
        StreamFailure::Protocol => "Protocol error",
        StreamFailure::Internal => "Internal error",
    }
}

/// The full sentence for `failure`, as a channel's accessible
/// description.
pub fn failure_sentence(failure: StreamFailure) -> String {
    format!("Failed: {}.", failure.message())
}

/// `kbps` as "850 kbps", or "6.2 Mbps" from 1000 kbps.
pub fn bitrate(kbps: u32) -> String {
    if kbps < 1_000 {
        format!("{kbps} kbps")
    } else {
        let tenths = (u64::from(kbps) + 50) / 100;
        format!("{}.{} Mbps", tenths / 10, tenths % 10)
    }
}

/// "Live 12:04 · 6.2 Mbps": the time live, and the bitrate once one was
/// measured.
fn live_text(live_for: std::time::Duration, kbps: u32) -> String {
    let time = elapsed(live_for);
    if kbps == 0 {
        format!("Live {time}")
    } else {
        format!("Live {time} · {}", bitrate(kbps))
    }
}

/// "Live · 6.2 Mbps", the summary's text while some channel is live: the
/// bitrate once one was measured. The time on air leads the summary in
/// the transport bar (see [`super::live::OnAir`]), kept through each
/// channel's reconnections; a row keeps the time of its own connection.
fn summary_live_text(kbps: u32) -> String {
    if kbps == 0 {
        "Live".to_owned()
    } else {
        format!("Live · {}", bitrate(kbps))
    }
}

/// What a channel's row says about its connection, besides its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkLine {
    /// The second line of the row; `None` when the row keeps its own
    /// (offline, stopped, connecting or stopping: the state, the platform
    /// and the protocol).
    pub text: Option<SharedString>,
    /// The full failure sentence, for the row's accessible description.
    pub reason: Option<SharedString>,
    /// It failed, so it can be retried while the stream runs.
    pub failed: bool,
}

/// The line for `status`.
pub fn link_line(status: &DestinationStatus) -> LinkLine {
    let plain = LinkLine {
        text: None,
        reason: None,
        failed: false,
    };
    match status.status {
        LinkStatus::Live { bitrate_kbps, .. } => LinkLine {
            text: Some(live_text(status.live_for.unwrap_or_default(), bitrate_kbps).into()),
            ..plain
        },
        LinkStatus::Reconnecting { attempt, .. } => LinkLine {
            text: Some(format!("Reconnecting (attempt {attempt})").into()),
            ..plain
        },
        LinkStatus::Failed { reason } => LinkLine {
            text: Some(format!("Failed: {}", short_reason(reason)).into()),
            reason: Some(failure_sentence(reason).into()),
            failed: true,
        },
        LinkStatus::Idle | LinkStatus::Connecting | LinkStatus::Stopping | LinkStatus::Stopped => {
            plain
        }
    }
}

/// The stream summed up beside Go Live while it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveSummary {
    /// What the chip reads.
    pub text: SharedString,
    /// Its accessible name, with the channels counted.
    pub label: SharedString,
    /// The colour of its dot.
    pub tone: StatusTone,
    /// The destinations that failed, which its Retry connects again.
    pub failed: Vec<DestinationId>,
    /// The longest time a destination has been live on its current
    /// connection, while one is: the stream has been on air at least
    /// this long.
    pub longest_live: Option<std::time::Duration>,
}

/// The summary of `statuses`; `None` when none of them is streaming,
/// connecting, reconnecting, stopping or failed.
///
/// With some destination live it reads the bitrate of them all, and
/// keeps the longest time live for the time on air
/// ([`LiveSummary::longest_live`]); otherwise what the others are doing, in this
/// order: reconnecting (the highest attempt), connecting, stopping,
/// failed. The dot is red while one failed, amber while one is not live,
/// lit otherwise.
pub fn summary(statuses: &[DestinationStatus]) -> Option<LiveSummary> {
    let total = statuses.len();
    let mut live = 0_usize;
    let mut longest = std::time::Duration::ZERO;
    let mut kbps = 0_u32;
    let mut attempt = None::<u32>;
    let mut connecting = false;
    let mut stopping = false;
    let mut failed = Vec::new();
    let mut reasons = Vec::new();
    for status in statuses {
        match status.status {
            LinkStatus::Live { bitrate_kbps, .. } => {
                live += 1;
                longest = longest.max(status.live_for.unwrap_or_default());
                kbps = kbps.saturating_add(bitrate_kbps);
            }
            LinkStatus::Reconnecting { attempt: n, .. } => {
                attempt = Some(attempt.map_or(n, |most| most.max(n)));
            }
            LinkStatus::Connecting => connecting = true,
            LinkStatus::Stopping => stopping = true,
            LinkStatus::Failed { reason } => {
                failed.push(status.destination);
                if !reasons.contains(&reason) {
                    reasons.push(reason);
                }
            }
            LinkStatus::Idle | LinkStatus::Stopped => {}
        }
    }
    let channels = |count: usize| {
        if count == 1 {
            "1 channel".to_owned()
        } else {
            format!("{count} channels")
        }
    };
    let (text, label) = if live > 0 {
        let text = summary_live_text(kbps);
        let label = format!("{text}, on {live} of {}", channels(total));
        (text, label)
    } else if let Some(attempt) = attempt {
        let text = format!("Reconnecting (attempt {attempt})");
        (text.clone(), text)
    } else if connecting {
        ("Connecting…".to_owned(), "Connecting…".to_owned())
    } else if stopping {
        ("Stopping…".to_owned(), "Stopping…".to_owned())
    } else if let [reason] = reasons.as_slice() {
        let text = format!("Failed: {}", short_reason(*reason));
        let label = format!("{text}, on {}", channels(failed.len()));
        (text, label)
    } else if !failed.is_empty() {
        let text = format!("Failed on {}", channels(failed.len()));
        (text.clone(), text)
    } else {
        return None;
    };
    let tone = if !failed.is_empty() {
        StatusTone::Danger
    } else if live < total {
        StatusTone::Warning
    } else {
        StatusTone::Accent
    };
    Some(LiveSummary {
        text: text.into(),
        label: label.into(),
        tone,
        failed,
        longest_live: (live > 0).then_some(longest),
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use openrecord_application::ports::streaming::OutputCounters;

    use super::*;

    fn status(id: u64, status: LinkStatus, live_for: Option<u64>) -> DestinationStatus {
        DestinationStatus {
            destination: DestinationId::from_raw(id),
            status,
            counters: OutputCounters::default(),
            live_for: live_for.map(Duration::from_secs),
        }
    }

    fn live(kbps: u32) -> LinkStatus {
        LinkStatus::Live {
            bitrate_kbps: kbps,
            dropped_frames: 0,
            congested: false,
        }
    }

    fn reconnecting(attempt: u32) -> LinkStatus {
        LinkStatus::Reconnecting {
            attempt,
            next_delay: Duration::from_secs(2),
            reason: StreamFailure::ConnectionLost,
        }
    }

    fn failed(reason: StreamFailure) -> LinkStatus {
        LinkStatus::Failed { reason }
    }

    /// Longest short reason, in characters: "Failed: " and it must fit a
    /// channel's row in the rail at its narrowest.
    const REASON_BUDGET: usize = 24;

    #[test]
    fn every_failure_has_a_short_reason_and_a_sentence() {
        let mut seen = Vec::new();
        for failure in StreamFailure::ALL {
            let short = short_reason(failure);
            assert_ne!(short, "");
            assert!(
                short.chars().count() <= REASON_BUDGET,
                "{short:?} is longer than {REASON_BUDGET} characters"
            );
            assert!(!seen.contains(&short), "{short:?} twice");
            seen.push(short);
            let sentence = failure_sentence(failure);
            assert!(sentence.starts_with("Failed: ") && sentence.ends_with('.'));
        }
    }

    #[test]
    fn bitrates_read_in_kilobits_then_megabits() {
        assert_eq!(bitrate(0), "0 kbps");
        assert_eq!(bitrate(850), "850 kbps");
        assert_eq!(bitrate(999), "999 kbps");
        assert_eq!(bitrate(1_000), "1.0 Mbps");
        assert_eq!(bitrate(6_149), "6.1 Mbps");
        assert_eq!(bitrate(6_150), "6.2 Mbps");
        assert_eq!(bitrate(50_000), "50.0 Mbps");
    }

    #[test]
    fn a_row_reads_each_state() {
        let line = |link| link_line(&status(1, link, None));
        assert_eq!(line(LinkStatus::Connecting).text, None);
        assert_eq!(line(LinkStatus::Stopping).text, None);
        assert_eq!(line(LinkStatus::Stopped).text, None);
        let shown = link_line(&status(1, live(6_150), Some(3_725)));
        assert_eq!(shown.text.as_deref(), Some("Live 1:02:05 · 6.2 Mbps"));
        assert!(!shown.failed);
        // No bitrate before the first measurement.
        let first = link_line(&status(1, live(0), Some(0)));
        assert_eq!(first.text.as_deref(), Some("Live 0:00"));
        assert_eq!(
            line(reconnecting(3)).text.as_deref(),
            Some("Reconnecting (attempt 3)")
        );
        let refused = line(failed(StreamFailure::ConnectionRefused));
        assert_eq!(refused.text.as_deref(), Some("Failed: Connection refused"));
        assert_eq!(
            refused.reason.as_deref(),
            Some("Failed: the server refused the connection or could not be reached.")
        );
        assert!(refused.failed);
    }

    #[test]
    fn the_summary_follows_the_most_telling_state() {
        assert_eq!(summary(&[]), None);
        assert_eq!(
            summary(&[status(1, LinkStatus::Stopped, None)]),
            None,
            "an ended stream is not summed up"
        );
        let connecting = summary(&[status(1, LinkStatus::Connecting, None)]).unwrap();
        assert_eq!(connecting.text, "Connecting…");
        assert_eq!(connecting.tone, StatusTone::Warning);

        let all_live = summary(&[
            status(1, live(6_000), Some(65)),
            status(2, live(2_500), Some(64)),
        ])
        .unwrap();
        assert_eq!(all_live.text, "Live · 8.5 Mbps");
        assert_eq!(all_live.label, "Live · 8.5 Mbps, on 2 of 2 channels");
        assert_eq!(all_live.longest_live, Some(Duration::from_secs(65)));
        assert_eq!(all_live.tone, StatusTone::Accent);
        assert_eq!(all_live.failed, Vec::<DestinationId>::new());

        let partly = summary(&[
            status(1, live(6_000), Some(65)),
            status(2, reconnecting(2), None),
        ])
        .unwrap();
        assert_eq!(partly.text, "Live · 6.0 Mbps");
        assert_eq!(partly.tone, StatusTone::Warning);

        let reconnecting_only = summary(&[
            status(1, reconnecting(2), None),
            status(2, reconnecting(4), None),
            status(3, failed(StreamFailure::Rejected), None),
        ])
        .unwrap();
        assert_eq!(reconnecting_only.text, "Reconnecting (attempt 4)");
        assert_eq!(reconnecting_only.longest_live, None);
        assert_eq!(reconnecting_only.tone, StatusTone::Danger);
        assert_eq!(reconnecting_only.failed, [DestinationId::from_raw(3)]);

        let one_reason = summary(&[
            status(1, failed(StreamFailure::TimedOut), None),
            status(2, failed(StreamFailure::TimedOut), None),
        ])
        .unwrap();
        assert_eq!(one_reason.text, "Failed: Timed out");
        assert_eq!(one_reason.label, "Failed: Timed out, on 2 channels");
        let mixed = summary(&[
            status(1, failed(StreamFailure::TimedOut), None),
            status(2, failed(StreamFailure::Rejected), None),
        ])
        .unwrap();
        assert_eq!(mixed.text, "Failed on 2 channels");
        assert_eq!(mixed.failed.len(), 2);

        let unmeasured = summary(&[status(1, live(0), Some(2))]).unwrap();
        assert_eq!(unmeasured.text, "Live");
        assert_eq!(unmeasured.label, "Live, on 1 of 1 channel");

        let stopping = summary(&[status(1, LinkStatus::Stopping, None)]).unwrap();
        assert_eq!(stopping.text, "Stopping…");
    }
}
