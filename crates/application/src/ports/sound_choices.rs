//! The sounds of the mixer a plugin may be given to analyse, and how a
//! setting of the type `sound` names one (ADR-0459).
//!
//! The value of the setting is a text that lasts across launches:
//!
//! | Text | Sound |
//! |---|---|
//! | empty | the whole mix, the Master bus |
//! | `input-3` | the source of the mixer whose identifier is 3 |
//! | `bus-7` | the bus whose identifier is 7 |
//! | `track-1` | the track whose identifier is 1 |
//!
//! The numbers are those of the saved routing document, which never hands
//! the same one out twice: a sound renamed or moved keeps its text, and the
//! text of one that was removed names nothing ever after. They are not
//! names: nothing of what the user wrote reaches a plugin.

use std::fmt;

use openrecord_domain::audio_routing::{BusId, InputId, NodeRef, RoutingDocument};
use openrecord_domain::ids::AudioTrackId;

use super::audio_engine::{SourceKey, TapId};

/// One sound of the mixer, heard after its fader: a muted one is silent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum SoundChoice {
    /// The whole mix.
    #[default]
    Mix,
    /// A source.
    Input(InputId),
    /// A bus.
    Bus(BusId),
    /// A track.
    Track(AudioTrackId),
}

impl SoundChoice {
    /// The sound `value` names, `None` when it is not one [`fmt::Display`]
    /// writes. It may name a sound the mixer has no more: see
    /// [`Self::name_in`].
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        if value.is_empty() {
            return Some(Self::Mix);
        }
        let (kind, digits) = value.split_once('-')?;
        // One text for each sound: no sign, no leading zero.
        let number: u64 = digits.parse().ok()?;
        let sound = match kind {
            "input" => Self::Input(InputId::from_raw(number)),
            "bus" => Self::Bus(BusId::from_raw(number)),
            "track" => Self::Track(AudioTrackId::from_raw(number)),
            _ => return None,
        };
        (sound.to_string() == value).then_some(sound)
    }

    /// The point of the mix it is read at.
    #[must_use]
    pub const fn tap(self) -> TapId {
        match self {
            Self::Mix => TapId::Master,
            Self::Input(id) => TapId::Input(SourceKey(id.get())),
            Self::Bus(id) => TapId::Bus(id),
            Self::Track(id) => TapId::Track(id),
        }
    }

    /// Its name in the mixer, as the user wrote it. `None` for the whole
    /// mix, which the interface names itself, and for a sound `document`
    /// has not.
    #[must_use]
    pub fn name_in(self, document: &RoutingDocument) -> Option<&str> {
        document.name_of(match self {
            Self::Mix => return None,
            Self::Input(id) => NodeRef::Input(id),
            Self::Bus(id) => NodeRef::Bus(id),
            Self::Track(id) => NodeRef::Track(id),
        })
    }
}

/// The value of the setting.
impl fmt::Display for SoundChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Mix => Ok(()),
            Self::Input(id) => write!(f, "input-{}", id.get()),
            Self::Bus(id) => write!(f, "bus-{}", id.get()),
            Self::Track(id) => write!(f, "track-{}", id.get()),
        }
    }
}

/// Every sound the user may pick, in the order of the mixer: the whole mix,
/// the sources, the buses, then the tracks. [`SoundChoice::name_in`] names
/// them.
#[must_use]
pub fn sound_choices(document: &RoutingDocument) -> Vec<SoundChoice> {
    let nodes = document.nodes().filter_map(|node| match node {
        NodeRef::Input(id) => Some(SoundChoice::Input(id)),
        NodeRef::Bus(id) => Some(SoundChoice::Bus(id)),
        NodeRef::Track(id) => Some(SoundChoice::Track(id)),
        NodeRef::Processor(_) => None,
    });
    std::iter::once(SoundChoice::Mix).chain(nodes).collect()
}

#[cfg(test)]
mod tests {
    use openrecord_domain::audio_routing::defaults::default_document;

    use super::*;

    #[test]
    fn every_sound_of_the_mixer_is_named_by_a_text_that_reads_back() {
        let document = default_document();
        let choices = sound_choices(&document);
        assert_eq!(choices[0], SoundChoice::Mix);
        let nodes = document.inputs.len() + document.buses.len() + document.tracks.len();
        assert_eq!(choices.len(), 1 + nodes);
        for choice in choices {
            assert_eq!(SoundChoice::parse(&choice.to_string()), Some(choice));
            let named = choice.name_in(&document).is_some();
            assert_eq!(named, choice != SoundChoice::Mix);
        }
    }

    #[test]
    fn the_text_is_the_identifier_of_the_document_and_nothing_else() {
        let microphone = SoundChoice::Input(InputId::from_raw(3));
        assert_eq!(microphone.to_string(), "input-3");
        assert_eq!(microphone.tap(), TapId::Input(SourceKey(3)));
        assert_eq!(SoundChoice::parse(""), Some(SoundChoice::Mix));
        for bad in [
            "input",
            "input-",
            "input-03",
            "input-+3",
            "input--3",
            "input-3 ",
            "Input-3",
            "destination-1",
            "3",
            "mix",
            "bus-99999999999999999999999",
        ] {
            assert_eq!(SoundChoice::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_sound_renamed_keeps_its_text_and_one_removed_has_no_name() {
        let mut document = default_document();
        let sound = SoundChoice::Input(document.inputs[0].id);
        let text = sound.to_string();
        document.inputs[0].name = "Something else".into();
        let read = SoundChoice::parse(&text).unwrap();
        assert_eq!(read.name_in(&document), Some("Something else"));
        document.inputs.clear();
        assert_eq!(read.name_in(&document), None);
        assert!(!sound_choices(&document).contains(&read));
    }
}
