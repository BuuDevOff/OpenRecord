//! The monitoring buses that feed what leaves the program, as the
//! routing matrix says them under its grid (TASK.md 6.1i, ADR-0136).
//!
//! A monitoring bus that feeds a recorded track, the stream mix, the VOD
//! track or a channel's own mix is a valid routing, so it loads and runs;
//! but solo and the monitor's fader would then change what is recorded
//! or streamed. [`separation_issues`] finds them; this names each bus and
//! output so the matrix can say it in the reader's language.

use gpui::SharedString;
use openrecord_domain::audio_routing::{separation_issues, Output, RoutingDocument, RoutingIssue};

use crate::locale::{fill, Key, Language};

/// What a monitoring bus feeds besides monitoring.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Fed {
    /// A recorded track, by name.
    Track(SharedString),
    /// The stream mix.
    Stream,
    /// The VOD track.
    Vod,
    /// A channel's own mix.
    Channel,
}

/// One monitoring bus feeding one output that leaves the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Leak {
    /// The bus, by name.
    pub bus: SharedString,
    /// What it feeds.
    pub fed: Fed,
}

impl Leak {
    /// The leak in one sentence of `language`.
    pub(super) fn sentence(&self, language: Language) -> String {
        let bus = ("bus", self.bus.as_ref());
        match &self.fed {
            Fed::Track(track) => fill(
                Key::AudioMonitorFeedsNamedTrack,
                language,
                &[bus, ("track", track.as_ref())],
            ),
            Fed::Stream => fill(Key::AudioMonitorFeedsStream, language, &[bus]),
            Fed::Vod => fill(Key::AudioMonitorFeedsVod, language, &[bus]),
            Fed::Channel => fill(Key::AudioMonitorFeedsChannel, language, &[bus]),
        }
    }
}

/// Every monitoring bus of `document` that feeds an output other than
/// monitoring, in the order of the outputs.
pub(super) fn leaks(document: &RoutingDocument) -> Vec<Leak> {
    separation_issues(document)
        .iter()
        .filter_map(|issue| {
            let RoutingIssue::MonitorFeedsOutput { bus, output } = issue else {
                return None;
            };
            let fed = match output {
                Output::Recording(track) => Fed::Track(
                    document
                        .track(*track)
                        .map_or_else(|| track.get().to_string(), |t| t.name.clone())
                        .into(),
                ),
                Output::Streaming => Fed::Stream,
                Output::Vod => Fed::Vod,
                Output::Destination(_) => Fed::Channel,
                Output::Monitor => return None,
            };
            let bus = document
                .bus(*bus)
                .map_or_else(|| bus.to_string(), |b| b.name.clone())
                .into();
            Some(Leak { bus, fed })
        })
        .collect()
}
