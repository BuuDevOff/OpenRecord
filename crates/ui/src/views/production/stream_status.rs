//! How the stream's status per destination reads (TASK.md 9.5a,
//! ADR-0072): on each channel's row of the Channels panel, and summed up
//! beside Go Live in the transport bar.
//!
//! The statuses come from the stream status port with each resource
//! sample, about once a second while the tab is shown (see
//! [`super::sampling`]). Everything here is pure, and its texts are made
//! when a sample changes what is shown, never while drawing: the
//! Production view renders with every preview frame. They are said in the
//! language the caller passes (ADR-0118, ADR-0158).
//!
//! A channel whose queue drops video (ADR-0023's congestion policy) reads
//! as congested, with the frames it dropped, and turns the summary amber.
//! The port's own flag says whether the policy is dropping at the moment
//! of the read; one read a second would miss most of a short episode, so
//! [`CongestionWatch`] also counts a channel as congested when its count
//! of dropped frames rose since the read before.

use std::time::Duration;

use gpui::SharedString;
use openrecord_application::ports::streaming::{DestinationStatus, LinkStatus, StreamFailure};
use openrecord_domain::ids::DestinationId;

use super::controls::elapsed;
use crate::components::StatusTone;
use crate::locale::{fill, stream_advice, text, Key, Language};

/// A few words for `failure` in `language`, for a channel's row. The
/// full sentence ([`failure_sentence`]) goes to its accessible
/// description.
pub fn short_reason(failure: StreamFailure, language: Language) -> &'static str {
    let key = match failure {
        StreamFailure::NotConfigured => Key::StreamNoServer,
        StreamFailure::UnsupportedProtocol => Key::StreamNoProtocol,
        StreamFailure::UnsupportedCodec => Key::StreamNoCodec,
        StreamFailure::NoAacEncoder => Key::StreamNoAac,
        StreamFailure::InvalidServerUrl => Key::StreamBadUrl,
        StreamFailure::HostNotFound => Key::StreamNoHost,
        StreamFailure::ConnectionRefused => Key::StreamRefused,
        StreamFailure::TimedOut => Key::StreamTimedOut,
        StreamFailure::ConnectionLost => Key::StreamLost,
        StreamFailure::Stalled => Key::StreamStalled,
        StreamFailure::Certificate => Key::StreamCertificate,
        StreamFailure::Tls => Key::StreamTls,
        StreamFailure::Handshake => Key::StreamHandshake,
        StreamFailure::Rejected => Key::StreamRejected,
        StreamFailure::Protocol => Key::StreamProtocolError,
        StreamFailure::PluginNotRunning => Key::StreamPluginOff,
        StreamFailure::PluginBehind => Key::StreamPluginBehind,
        StreamFailure::PluginRefused => Key::StreamPluginRefused,
        StreamFailure::Internal => Key::StreamInternal,
    };
    text(key, language)
}

/// [`StreamFailure::message`] in `language`: a clause, said after a
/// colon.
pub fn failure_message(failure: StreamFailure, language: Language) -> &'static str {
    let key = match failure {
        StreamFailure::NotConfigured => Key::StreamWhyNotConfigured,
        StreamFailure::UnsupportedProtocol => Key::StreamWhyUnsupportedProtocol,
        StreamFailure::UnsupportedCodec => Key::StreamWhyUnsupportedCodec,
        StreamFailure::NoAacEncoder => Key::StreamWhyNoAac,
        StreamFailure::InvalidServerUrl => Key::StreamWhyInvalidServerUrl,
        StreamFailure::HostNotFound => Key::StreamWhyHostNotFound,
        StreamFailure::ConnectionRefused => Key::StreamWhyConnectionRefused,
        StreamFailure::TimedOut => Key::StreamWhyTimedOut,
        StreamFailure::ConnectionLost => Key::StreamWhyConnectionLost,
        StreamFailure::Stalled => Key::StreamWhyStalled,
        StreamFailure::Certificate => Key::StreamWhyCertificate,
        StreamFailure::Tls => Key::StreamWhyTls,
        StreamFailure::Handshake => Key::StreamWhyHandshake,
        StreamFailure::Rejected => Key::StreamWhyRejected,
        StreamFailure::Protocol => Key::StreamWhyProtocol,
        StreamFailure::PluginNotRunning => Key::StreamWhyPluginOff,
        StreamFailure::PluginBehind => Key::StreamWhyPluginBehind,
        StreamFailure::PluginRefused => Key::StreamWhyPluginRefused,
        StreamFailure::Internal => Key::StreamWhyInternal,
    };
    text(key, language)
}

/// Why `failure` happened and what to do about it, in `language`: a
/// channel's accessible description, and the tooltip of its status.
pub fn failure_sentence(failure: StreamFailure, language: Language) -> String {
    let why = fill(
        Key::StreamFailedSentence,
        language,
        &[("reason", failure_message(failure, language))],
    );
    format!("{why} {}", stream_advice(failure, language))
}

/// `kbps` as "850 kbps", or "6.2 Mbps" from 1000 kbps ("6,2 Mbit/s" in
/// French).
pub fn bitrate(kbps: u32, language: Language) -> String {
    if kbps < 1_000 {
        fill(Key::StreamKbps, language, &[("kbps", &kbps.to_string())])
    } else {
        let tenths = (u64::from(kbps) + 50) / 100;
        fill(
            Key::StreamMbps,
            language,
            &[
                ("whole", &(tenths / 10).to_string()),
                ("tenth", &(tenths % 10).to_string()),
            ],
        )
    }
}

/// "Live 12:04 · 6.2 Mbps": the time live, and the bitrate once one was
/// measured.
fn live_text(live_for: Duration, kbps: u32, language: Language) -> String {
    let time = elapsed(live_for);
    if kbps == 0 {
        fill(Key::StreamLiveFor, language, &[("time", &time)])
    } else {
        fill(
            Key::StreamLiveForAt,
            language,
            &[("time", &time), ("bitrate", &bitrate(kbps, language))],
        )
    }
}

/// "Live · 6.2 Mbps", the summary's text while some channel is live: the
/// bitrate once one was measured. The time on air leads the summary in
/// the transport bar (see [`super::live::OnAir`]), kept through each
/// channel's reconnections; a row keeps the time of its own connection.
fn summary_live_text(kbps: u32, language: Language) -> String {
    if kbps == 0 {
        text(Key::StreamLive, language).to_owned()
    } else {
        fill(
            Key::StreamLiveAt,
            language,
            &[("bitrate", &bitrate(kbps, language))],
        )
    }
}

/// "34 dropped": the video frames a channel dropped, for its row.
fn dropped_text(dropped: u64, language: Language) -> String {
    let key = if dropped == 1 {
        Key::StreamDroppedOne
    } else {
        Key::StreamDroppedMany
    };
    fill(key, language, &[("count", &dropped.to_string())])
}

/// "34 video frames dropped so far (0.5%).": the frames dropped, as a
/// share of the frames the channel was given while live (sent or
/// dropped).
fn dropped_sentence(dropped: u64, sent: u64, language: Language) -> String {
    let total = u128::from(dropped) + u128::from(sent);
    // Tenths of a percent, rounded to the nearest.
    let tenths = (u128::from(dropped) * 1_000 + total / 2) / total.max(1);
    let share = if tenths == 0 {
        text(Key::StreamShareUnder, language).to_owned()
    } else {
        fill(
            Key::StreamShare,
            language,
            &[
                ("whole", &(tenths / 10).to_string()),
                ("tenth", &(tenths % 10).to_string()),
            ],
        )
    };
    let key = if dropped == 1 {
        Key::StreamDroppedSentenceOne
    } else {
        Key::StreamDroppedSentenceMany
    };
    fill(
        key,
        language,
        &[("count", &dropped.to_string()), ("share", &share)],
    )
}

/// What a congested channel's description starts with.
const CONGESTED_SENTENCE: Key = Key::StreamCongestedSentence;

/// What a channel's row says about its connection, besides its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkLine {
    /// The second line of the row; `None` when the row keeps its own
    /// (offline, stopped, connecting or stopping: the state, the platform
    /// and the protocol).
    pub text: Option<SharedString>,
    /// The row's accessible description: the full failure sentence, why
    /// it reconnects, or the congestion and the frames it dropped.
    pub reason: Option<SharedString>,
    /// It failed, so it can be retried while the stream runs.
    pub failed: bool,
    /// It is live and dropping video: its dot turns amber.
    pub congested: bool,
}

/// The line for `status` in `language`; `congested` when
/// [`CongestionWatch`] counts the channel as congested.
///
/// A live channel reads "Live 12:04 · 6.2 Mbps", with "· 34 dropped" once
/// it dropped frames; while congested it leads with that, as "Congested ·
/// 1.2 Mbps · 34 dropped", so a narrow row still shows it. A reconnecting
/// one keeps its attempt on the row and says why in its description.
pub fn link_line(status: &DestinationStatus, congested: bool, language: Language) -> LinkLine {
    let plain = LinkLine {
        text: None,
        reason: None,
        failed: false,
        congested: false,
    };
    match status.status {
        LinkStatus::Live {
            bitrate_kbps,
            dropped_frames,
            ..
        } => {
            let dropped = (dropped_frames > 0).then(|| {
                dropped_sentence(dropped_frames, status.counters.video_frames_sent, language)
            });
            let (line, reason) = if congested {
                let mut parts = vec![text(Key::StreamCongested, language).to_owned()];
                if bitrate_kbps > 0 {
                    parts.push(bitrate(bitrate_kbps, language));
                }
                if dropped_frames > 0 {
                    parts.push(dropped_text(dropped_frames, language));
                }
                let congested = text(CONGESTED_SENTENCE, language);
                let reason = match &dropped {
                    Some(dropped) => format!("{congested} {dropped}"),
                    None => congested.to_owned(),
                };
                (parts.join(" · "), Some(reason))
            } else {
                let mut line =
                    live_text(status.live_for.unwrap_or_default(), bitrate_kbps, language);
                if dropped_frames > 0 {
                    line = format!("{line} · {}", dropped_text(dropped_frames, language));
                }
                (line, dropped)
            };
            LinkLine {
                text: Some(line.into()),
                reason: reason.map(SharedString::from),
                congested,
                ..plain
            }
        }
        LinkStatus::Reconnecting {
            attempt, reason, ..
        } => {
            let attempt = attempt.to_string();
            LinkLine {
                text: Some(
                    fill(Key::StreamReconnecting, language, &[("attempt", &attempt)]).into(),
                ),
                reason: Some(
                    fill(
                        Key::StreamReconnectingWhy,
                        language,
                        &[
                            ("attempt", &attempt),
                            ("reason", failure_message(reason, language)),
                        ],
                    )
                    .into(),
                ),
                ..plain
            }
        }
        LinkStatus::Failed { reason } => LinkLine {
            text: Some(
                fill(
                    Key::StreamFailedShort,
                    language,
                    &[("reason", short_reason(reason, language))],
                )
                .into(),
            ),
            reason: Some(failure_sentence(reason, language).into()),
            failed: true,
            ..plain
        },
        LinkStatus::Idle | LinkStatus::Connecting | LinkStatus::Stopping | LinkStatus::Stopped => {
            plain
        }
    }
}

/// Most time between two reads for a rise in a channel's dropped frames
/// to count as congestion now. Reads come about once a second while the
/// Production tab is shown; after a longer gap (the tab was hidden) the
/// rise may be minutes old.
pub const RECENT_DROPS: Duration = Duration::from_secs(3);

/// Which live channels are congested, from one read of the statuses to
/// the next.
///
/// A channel is congested when the port says its queue is dropping video
/// now, or when its dropped frames rose since the read before on the same
/// connection, at most [`RECENT_DROPS`] earlier by its time live. The
/// port's flag alone flickers: a group of pictures dropped under a short
/// burst clears before the next read.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CongestionWatch {
    /// Each live channel at the last read: its dropped frames and its
    /// time live.
    last: Vec<(DestinationId, u64, Duration)>,
}

impl CongestionWatch {
    /// Read `statuses`: the congested channels among them, in their order.
    pub fn observe(&mut self, statuses: &[DestinationStatus]) -> Vec<DestinationId> {
        let mut congested = Vec::new();
        let mut seen = Vec::with_capacity(statuses.len());
        for status in statuses {
            let LinkStatus::Live {
                dropped_frames,
                congested: dropping,
                ..
            } = status.status
            else {
                continue;
            };
            let live_for = status.live_for.unwrap_or_default();
            let rose = self
                .last
                .iter()
                .find(|(id, ..)| *id == status.destination)
                .is_some_and(|&(_, before, then)| {
                    // Earlier on the same connection, not too long ago.
                    let recent = live_for
                        .checked_sub(then)
                        .is_some_and(|gap| gap <= RECENT_DROPS);
                    dropped_frames > before && recent
                });
            if dropping || rose {
                congested.push(status.destination);
            }
            seen.push((status.destination, dropped_frames, live_for));
        }
        self.last = seen;
        congested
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
    pub longest_live: Option<Duration>,
}

/// The summary of `statuses` in `language`; `None` when none of them is
/// streaming, connecting, reconnecting, stopping or failed.
///
/// With some destination live it reads the bitrate of them all, and
/// keeps the longest time live for the time on air
/// ([`LiveSummary::longest_live`]); otherwise what the others are doing, in this
/// order: reconnecting (the highest attempt), connecting, stopping,
/// failed. The dot is red while one failed, amber while one the user did
/// not turn off is not live
/// or one of the `congested` ones (see [`CongestionWatch`]) is, lit
/// otherwise; the accessible name counts the congested channels.
pub fn summary(
    statuses: &[DestinationStatus],
    congested: &[DestinationId],
    language: Language,
) -> Option<LiveSummary> {
    // A channel the user turned off is no trouble of the stream.
    let total = statuses
        .iter()
        .filter(|status| status.status != LinkStatus::Stopped)
        .count();
    let mut live = 0_usize;
    let mut slow = 0_usize;
    let mut longest = Duration::ZERO;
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
                if congested.contains(&status.destination) {
                    slow += 1;
                }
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
    let (shown, label) = if live > 0 {
        live_words(kbps, (live, total, slow), language)
    } else if let Some(attempt) = attempt {
        let shown = fill(
            Key::StreamReconnecting,
            language,
            &[("attempt", &attempt.to_string())],
        );
        (shown.clone(), shown)
    } else if connecting {
        let shown = text(Key::StreamConnecting, language).to_owned();
        (shown.clone(), shown)
    } else if stopping {
        let shown = text(Key::StreamStopping, language).to_owned();
        (shown.clone(), shown)
    } else if !failed.is_empty() {
        failed_words(&reasons, failed.len(), language)
    } else {
        return None;
    };
    let tone = if !failed.is_empty() {
        StatusTone::Danger
    } else if live < total || slow > 0 {
        StatusTone::Warning
    } else {
        StatusTone::Accent
    };
    Some(LiveSummary {
        text: shown.into(),
        label: label.into(),
        tone,
        failed,
        longest_live: (live > 0).then_some(longest),
    })
}

/// "2 channels", in `language`.
fn channels(count: usize, language: Language) -> String {
    let key = if count == 1 {
        Key::StreamChannelsOne
    } else {
        Key::StreamChannelsMany
    };
    fill(key, language, &[("count", &count.to_string())])
}

/// The summary's text and name while some channel is live: `kbps` in
/// all, and `live` of `total` channels live, `slow` of them congested.
fn live_words(
    kbps: u32,
    (live, total, slow): (usize, usize, usize),
    language: Language,
) -> (String, String) {
    let shown = summary_live_text(kbps, language);
    let mut label = fill(
        Key::StreamOnOf,
        language,
        &[
            ("summary", &shown),
            ("live", &live.to_string()),
            ("channels", &channels(total, language)),
        ],
    );
    if slow > 0 {
        label = fill(
            Key::StreamCongestedOn,
            language,
            &[("summary", &label), ("channels", &channels(slow, language))],
        );
    }
    (shown, label)
}

/// The summary's text and name when `failed` channels failed, for
/// `reasons`: the reason when they share one.
fn failed_words(reasons: &[StreamFailure], failed: usize, language: Language) -> (String, String) {
    if let [reason] = reasons {
        let shown = fill(
            Key::StreamFailedShort,
            language,
            &[("reason", short_reason(*reason, language))],
        );
        let label = fill(
            Key::StreamFailedOn,
            language,
            &[
                ("summary", &shown),
                ("channels", &channels(failed, language)),
            ],
        );
        (shown, label)
    } else {
        let shown = fill(
            Key::StreamFailedOnMany,
            language,
            &[("channels", &channels(failed, language))],
        );
        (shown.clone(), shown)
    }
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

    const EN: Language = Language::English;

    /// The line of a channel no read counts as congested.
    fn link_line(status: &DestinationStatus) -> LinkLine {
        super::link_line(status, false, EN)
    }

    /// The summary with no channel counted as congested.
    fn summary(statuses: &[DestinationStatus]) -> Option<LiveSummary> {
        super::summary(statuses, &[], EN)
    }

    /// A live channel that has sent `sent` video frames and dropped
    /// `dropped`, `congested` by the port's flag, live for `live_for` ms.
    fn dropping(
        id: u64,
        kbps: u32,
        sent: u64,
        dropped: u64,
        congested: bool,
        live_for: u64,
    ) -> DestinationStatus {
        DestinationStatus {
            destination: DestinationId::from_raw(id),
            status: LinkStatus::Live {
                bitrate_kbps: kbps,
                dropped_frames: dropped,
                congested,
            },
            counters: OutputCounters {
                video_frames_sent: sent,
                dropped_gop: dropped,
                ..OutputCounters::default()
            },
            live_for: Some(Duration::from_millis(live_for)),
        }
    }

    /// Longest short reason, in characters: "Failed: " and it must fit a
    /// channel's row in the rail at its narrowest.
    const REASON_BUDGET: usize = 24;

    #[test]
    fn every_failure_has_a_short_reason_and_a_sentence() {
        for language in Language::ALL {
            let mut seen = Vec::new();
            for failure in StreamFailure::ALL {
                let short = short_reason(failure, language);
                assert_ne!(short, "");
                assert!(
                    short.chars().count() <= REASON_BUDGET,
                    "{short:?} is longer than {REASON_BUDGET} characters"
                );
                assert!(!seen.contains(&short), "{short:?} twice");
                seen.push(short);
                let sentence = failure_sentence(failure, language);
                assert!(sentence.ends_with('.'), "{sentence}");
            }
        }
        for failure in StreamFailure::ALL {
            assert!(failure_sentence(failure, EN).starts_with("Failed: "));
            // The English clause is the port's own sentence.
            assert_eq!(failure_message(failure, EN), failure.message());
        }
    }

    #[test]
    fn the_status_speaks_french_with_french_numbers() {
        let fr = Language::French;
        assert_eq!(bitrate(850, fr), "850 kbit/s");
        assert_eq!(bitrate(6_150, fr), "6,2 Mbit/s");
        let shown = super::link_line(&status(1, live(6_150), Some(3_725)), false, fr);
        assert_eq!(
            shown.text.as_deref(),
            Some("En direct 1:02:05 · 6,2 Mbit/s")
        );
        let refused = super::link_line(
            &status(1, failed(StreamFailure::ConnectionRefused), None),
            false,
            fr,
        );
        assert_eq!(
            refused.text.as_deref(),
            Some("Échec\u{a0}: Connexion refusée")
        );
        assert_eq!(
            refused.reason.as_deref(),
            Some(
                "Échec\u{a0}: le serveur a refusé la connexion ou n’a pas pu être \
                 joint. Vérifiez l’adresse du serveur dans Paramètres > Destinations et que le \
                 serveur fonctionne, puis appuyez sur Réessayer sur la ligne de la chaîne."
            )
        );
        let past = super::link_line(&dropping(1, 6_150, 9_966, 34, false, 725_000), false, fr);
        assert_eq!(
            past.reason.as_deref(),
            Some("34 images vidéo perdues jusqu’ici (0,3\u{a0}%).")
        );
        let all_live = super::summary(
            &[
                status(1, live(6_000), Some(65)),
                status(2, live(2_500), Some(64)),
            ],
            &[DestinationId::from_raw(2)],
            fr,
        )
        .unwrap();
        assert_eq!(all_live.text, "En direct · 8,5 Mbit/s");
        assert_eq!(
            all_live.label,
            "En direct · 8,5 Mbit/s, 2 sur 2 chaînes, saturé sur 1 chaîne"
        );
        let connecting =
            super::summary(&[status(1, LinkStatus::Connecting, None)], &[], fr).unwrap();
        assert_eq!(connecting.text, "Connexion…");
    }

    #[test]
    fn bitrates_read_in_kilobits_then_megabits() {
        assert_eq!(bitrate(0, EN), "0 kbps");
        assert_eq!(bitrate(850, EN), "850 kbps");
        assert_eq!(bitrate(999, EN), "999 kbps");
        assert_eq!(bitrate(1_000, EN), "1.0 Mbps");
        assert_eq!(bitrate(6_149, EN), "6.1 Mbps");
        assert_eq!(bitrate(6_150, EN), "6.2 Mbps");
        assert_eq!(bitrate(50_000, EN), "50.0 Mbps");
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
            Some("Failed: the server refused the connection or could not be reached. Check the server address in Settings > Destinations and that the server is running, then press Retry on the channel's row.")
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

        // One turned off alone is not waited for: nothing is wrong.
        let one_off = summary(&[
            status(1, live(6_000), Some(65)),
            status(2, LinkStatus::Stopped, None),
        ])
        .unwrap();
        assert_eq!(one_off.label, "Live · 6.0 Mbps, on 1 of 1 channel");
        assert_eq!(one_off.tone, StatusTone::Accent);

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

    #[test]
    fn a_congested_row_leads_with_it_and_counts_the_drops() {
        // Past drops, not congested now: the usual line, the count after it.
        let past = super::link_line(&dropping(1, 6_150, 9_966, 34, false, 725_000), false, EN);
        assert_eq!(
            past.text.as_deref(),
            Some("Live 12:05 · 6.2 Mbps · 34 dropped")
        );
        assert_eq!(
            past.reason.as_deref(),
            Some("34 video frames dropped so far (0.3%).")
        );
        assert!(!past.congested && !past.failed);

        // Congested: it leads, the time gives way, the bitrate stays.
        let now = super::link_line(&dropping(1, 1_200, 9_966, 34, true, 725_000), true, EN);
        assert_eq!(
            now.text.as_deref(),
            Some("Congested · 1.2 Mbps · 34 dropped")
        );
        assert_eq!(
            now.reason.as_deref(),
            Some(
                "Congested: the connection is not keeping up, so video frames are being \
                 dropped. 34 video frames dropped so far (0.3%)."
            )
        );
        assert!(now.congested);

        // Congested before anything was dropped or measured.
        let early = super::link_line(&dropping(1, 0, 10, 0, true, 500), true, EN);
        assert_eq!(early.text.as_deref(), Some("Congested"));
        assert_eq!(early.reason.as_deref(), Some(text(CONGESTED_SENTENCE, EN)));

        // A healthy channel has no description.
        assert_eq!(
            super::link_line(&dropping(1, 6_150, 99, 0, false, 1_000), false, EN).reason,
            None
        );
    }

    #[test]
    fn dropped_shares_round_to_a_tenth_and_never_read_as_zero() {
        assert_eq!(
            dropped_sentence(1, 0, EN),
            "1 video frame dropped so far (100.0%)."
        );
        assert_eq!(
            dropped_sentence(1, 99, EN),
            "1 video frame dropped so far (1.0%)."
        );
        assert_eq!(
            dropped_sentence(5, 995, EN),
            "5 video frames dropped so far (0.5%)."
        );
        assert_eq!(
            dropped_sentence(1, 1_999, EN),
            "1 video frame dropped so far (0.1%)."
        );
        assert_eq!(
            dropped_sentence(1, 100_000, EN),
            "1 video frame dropped so far (under 0.1%)."
        );
        assert_eq!(
            dropped_sentence(u64::MAX, u64::MAX, EN),
            format!("{} video frames dropped so far (50.0%).", u64::MAX)
        );
    }

    #[test]
    fn a_reconnecting_row_says_why_in_its_description() {
        let line = link_line(&status(
            1,
            LinkStatus::Reconnecting {
                attempt: 2,
                next_delay: Duration::from_secs(2),
                reason: StreamFailure::Stalled,
            },
            None,
        ));
        assert_eq!(line.text.as_deref(), Some("Reconnecting (attempt 2)"));
        assert_eq!(
            line.reason.as_deref(),
            Some("Reconnecting (attempt 2): the network stopped accepting data.")
        );
        assert!(!line.failed && !line.congested);
    }

    #[test]
    fn the_watch_counts_a_rise_between_reads_as_congestion() {
        let id = DestinationId::from_raw(1);
        let mut watch = CongestionWatch::default();
        // The first read: only the port's flag counts.
        assert_eq!(
            watch.observe(&[dropping(1, 6_000, 300, 0, false, 10_000)]),
            []
        );
        // Frames dropped since, the flag already cleared again.
        assert_eq!(
            watch.observe(&[dropping(1, 6_000, 330, 15, false, 11_000)]),
            [id]
        );
        // Nothing more dropped: clear.
        assert_eq!(
            watch.observe(&[dropping(1, 6_000, 360, 15, false, 12_000)]),
            []
        );
        // The flag alone.
        assert_eq!(
            watch.observe(&[dropping(1, 6_000, 390, 15, true, 13_000)]),
            [id]
        );
        // A rise across a gap longer than RECENT_DROPS is old news.
        assert_eq!(
            watch.observe(&[dropping(1, 6_000, 990, 40, false, 33_000)]),
            []
        );
        // A rise across a reconnection (time live went back) is too.
        assert_eq!(
            watch.observe(&[dropping(1, 6_000, 1_000, 55, false, 1_000)]),
            []
        );
        // A channel that was not live at the last read starts afresh.
        let reconnecting = status(1, reconnecting(1), None);
        assert_eq!(watch.observe(&[reconnecting]), []);
        assert_eq!(
            watch.observe(&[dropping(1, 6_000, 1_030, 70, false, 500)]),
            []
        );
        // Each channel is watched on its own, in the given order.
        let mut watch = CongestionWatch::default();
        watch.observe(&[
            dropping(1, 6_000, 300, 0, false, 10_000),
            dropping(2, 6_000, 300, 0, false, 10_000),
            dropping(3, 6_000, 300, 0, false, 10_000),
        ]);
        assert_eq!(
            watch.observe(&[
                dropping(3, 6_000, 330, 4, false, 11_000),
                dropping(1, 6_000, 330, 0, false, 11_000),
                dropping(2, 6_000, 330, 0, true, 11_000),
            ]),
            [DestinationId::from_raw(3), DestinationId::from_raw(2)]
        );
    }

    #[test]
    fn a_congested_channel_turns_the_summary_amber_and_is_counted() {
        let statuses = [
            dropping(1, 6_000, 300, 0, false, 65_000),
            dropping(2, 1_200, 300, 45, true, 64_000),
            dropping(3, 2_500, 300, 0, false, 63_000),
        ];
        let calm = super::summary(&statuses, &[], EN).unwrap();
        assert_eq!(calm.tone, StatusTone::Accent);
        assert_eq!(calm.label, "Live · 9.7 Mbps, on 3 of 3 channels");
        let one = super::summary(&statuses, &[DestinationId::from_raw(2)], EN).unwrap();
        assert_eq!(one.text, "Live · 9.7 Mbps", "the chip keeps its width");
        assert_eq!(
            one.label,
            "Live · 9.7 Mbps, on 3 of 3 channels, congested on 1 channel"
        );
        assert_eq!(one.tone, StatusTone::Warning);
        let two = super::summary(
            &statuses,
            &[DestinationId::from_raw(1), DestinationId::from_raw(2)],
            EN,
        )
        .unwrap();
        assert!(
            two.label.ends_with(", congested on 2 channels"),
            "{}",
            two.label
        );
        // A failed channel still wins the colour.
        let mut with_failure = statuses.to_vec();
        with_failure.push(status(4, failed(StreamFailure::Stalled), None));
        let red = super::summary(&with_failure, &[DestinationId::from_raw(2)], EN).unwrap();
        assert_eq!(red.tone, StatusTone::Danger);
        // An id that is not live is not counted.
        let stray = super::summary(&statuses, &[DestinationId::from_raw(9)], EN).unwrap();
        assert_eq!(stray.tone, StatusTone::Accent);
    }
}
