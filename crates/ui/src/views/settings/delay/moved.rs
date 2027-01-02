//! The channels a delay takes off their canvas, for the Instant Delay page
//! (ADR-0276 section 5): the program alone can hold the stream back, so
//! with a delay every channel streams the canvas the program composes, the
//! first one turned on, whatever its profile asks for.

use std::collections::HashMap;

use openrecord_application::ports::destinations::DestinationRepository;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_domain::canvas::{CanvasSet, ConfiguredCanvas};
use openrecord_domain::ids::{CanvasId, DestinationId};
use openrecord_domain::platform;
use openrecord_domain::stream::profile::{automatic_canvas, CanvasChoice};
use openrecord_domain::stream::Destination;

use crate::locale::{canvas_name, current, fill, Key, Language};

/// A channel whose own canvas is not the program's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Moved {
    /// The canvas its profile takes.
    canvas: String,
    /// The program's.
    program: String,
}

impl Moved {
    /// That the channel `name` streams the program's canvas while a delay
    /// is set, and how to keep its own.
    pub(super) fn line(&self, name: &str, language: Language) -> String {
        fill(
            Key::DelayPlanOtherCanvas,
            language,
            &[
                ("name", name),
                ("program", self.program.as_str()),
                ("canvas", self.canvas.as_str()),
            ],
        )
    }
}

/// The channels of `channels` that are on and whose canvas is not the
/// program's, by the profiles and the canvases saved. Blocks on both. What
/// cannot be read moves nothing: its own page says so.
pub(super) fn moved(
    channels: &[Destination],
    destinations: &dyn DestinationRepository,
    preferences: &dyn PreferencesStore,
) -> HashMap<DestinationId, Moved> {
    let Ok(set) = preferences.canvas_set() else {
        return HashMap::new();
    };
    let set = set.unwrap_or_else(CanvasSet::standard);
    let Some(program) = set.enabled().next() else {
        return HashMap::new();
    };
    channels
        .iter()
        .filter(|channel| channel.enabled)
        .filter_map(|channel| {
            let profile = destinations.profile(channel.id).ok()?.unwrap_or_default();
            let own = own_canvas(channel, profile.canvas, &set)?;
            // One that is turned off is not streamed at all.
            let own = set.get(own).filter(|canvas| canvas.enabled())?;
            (own.id() != program.id()).then(|| {
                let name =
                    |canvas: &ConfiguredCanvas| canvas_name(canvas.name(), current()).to_owned();
                let moved = Moved {
                    canvas: name(own),
                    program: name(program),
                };
                (channel.id, moved)
            })
        })
        .collect()
}

/// The canvas `channel` takes by `choice` on `set`.
fn own_canvas(channel: &Destination, choice: CanvasChoice, set: &CanvasSet) -> Option<CanvasId> {
    match choice {
        CanvasChoice::Canvas(id) => Some(id),
        CanvasChoice::Automatic => {
            platform::find(&channel.platform).map(|platform| automatic_canvas(platform, set))
        }
    }
}

#[cfg(test)]
#[path = "moved_tests.rs"]
mod tests;
