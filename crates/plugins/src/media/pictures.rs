//! The pictures a plugin draws, one for each set of settings its sources
//! have (ADR-0450).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use openrecord_media_core::VideoFrame;

use super::{Outbound, Shown};
use crate::protocol::HostMessage;

/// How long a picture is kept once nobody asks for it: a source hidden for
/// a moment, or shown by a view that opens, finds it again.
const KEPT: Duration = Duration::from_secs(10);

/// Most pictures at once. A source past it shows the last one made.
const MAX_PICTURES: usize = 64;

#[derive(Debug, Default)]
struct Picture {
    settings: BTreeMap<String, String>,
    drawn: Option<VideoFrame>,
    revision: u64,
    /// Asked for and not drawn yet.
    drawing: Option<(u64, Instant)>,
    /// `None` until asked for.
    wanted: Option<Instant>,
}

/// Every picture of one plugin. Number 0 has no settings and stays.
#[derive(Debug, Default)]
pub(super) struct Pictures {
    all: BTreeMap<u32, Picture>,
    last: u32,
    /// Never the same twice, so whoever holds one sees any change.
    revision: u64,
    /// The text shown in place of every picture.
    text: Option<std::sync::Arc<str>>,
}

/// The message that tells the settings of `picture`.
pub(super) fn told(picture: u32, settings: &BTreeMap<String, String>) -> Outbound {
    HostMessage::PictureSettings {
        picture,
        settings: settings.clone(),
    }
    .into()
}

impl Pictures {
    pub(super) fn shown(&self, picture: u32) -> (u64, Shown) {
        let found = self.all.get(&picture);
        let revision = found.map_or(self.revision, |found| found.revision);
        let shown = match (&self.text, found.and_then(|found| found.drawn.clone())) {
            (Some(text), _) => Shown::Text(std::sync::Arc::clone(text)),
            (None, Some(drawn)) => Shown::Picture(drawn),
            (None, None) => Shown::Nothing,
        };
        (revision, shown)
    }

    /// The picture with `settings`, and whether it is a new one.
    pub(super) fn with(&mut self, settings: &BTreeMap<String, String>) -> (u32, bool) {
        let same = |(number, picture): (&u32, &Picture)| {
            (*number != 0 && picture.settings == *settings).then_some(*number)
        };
        if let Some(number) = self.all.iter().find_map(same) {
            return (number, false);
        }
        if self.all.len() >= MAX_PICTURES {
            return (self.last, false);
        }
        self.last += 1;
        self.revision += 1;
        let picture = Picture {
            settings: settings.clone(),
            revision: self.revision,
            ..Picture::default()
        };
        self.all.insert(self.last, picture);
        (self.last, true)
    }

    /// `picture` is asked for at `now`. The ones forgotten, not asked for
    /// in a while.
    pub(super) fn wanted(&mut self, picture: u32, now: Instant) -> Vec<u32> {
        let revision = self.revision;
        let entry = self.all.entry(picture).or_insert_with(|| Picture {
            revision,
            ..Picture::default()
        });
        entry.wanted = Some(now);
        let old = |(number, picture): (&u32, &Picture)| {
            let idle = picture.wanted.is_some_and(|at| now - at > KEPT);
            (*number != 0 && idle && picture.drawing.is_none()).then_some(*number)
        };
        let gone: Vec<u32> = self.all.iter().filter_map(old).collect();
        for number in &gone {
            self.all.remove(number);
        }
        gone
    }

    /// Whether `picture` may be asked for: not while it is being drawn, nor
    /// while a text is shown in its place.
    pub(super) fn may_ask(&self, picture: u32) -> bool {
        let drawing = |picture: &Picture| picture.drawing.is_some();
        self.text.is_none() && !self.all.get(&picture).is_some_and(drawing)
    }

    pub(super) fn asked(&mut self, picture: u32, seq: u64, now: Instant) {
        if let Some(picture) = self.all.get_mut(&picture) {
            picture.drawing = Some((seq, now));
        }
    }

    /// Whether the picture asked for as `seq` is still to come.
    pub(super) fn awaits(&self, seq: u64) -> bool {
        let mut drawing = self.all.values().filter_map(|picture| picture.drawing);
        drawing.any(|(asked, _)| asked == seq)
    }

    /// The one asked for as `seq` came, or stays as it was.
    pub(super) fn answered(&mut self, seq: u64, drawn: Option<VideoFrame>) {
        let mut all = self.all.values_mut();
        let asked = all.find(|picture| picture.drawing.is_some_and(|(asked, _)| asked == seq));
        let Some(picture) = asked else {
            return;
        };
        picture.drawing = None;
        if let Some(drawn) = drawn {
            self.revision += 1;
            picture.revision = self.revision;
            picture.drawn = Some(drawn);
        }
    }

    pub(super) fn show_text(&mut self, text: &str) {
        self.text = (!text.is_empty()).then(|| text.into());
        self.changed();
    }

    /// Since when the oldest one asked for is waited for.
    pub(super) fn waiting_since(&self) -> Option<Instant> {
        let drawing = self.all.values().filter_map(|picture| picture.drawing);
        drawing.map(|(_, at)| at).min()
    }

    /// The process changed: nothing is drawn or awaited. The settings stay,
    /// for those who still ask.
    pub(super) fn clear(&mut self) {
        self.text = None;
        for picture in self.all.values_mut() {
            picture.drawn = None;
            picture.drawing = None;
        }
        self.changed();
    }

    /// The settings of every picture that has some, for a new process.
    pub(super) fn settings(&self) -> impl Iterator<Item = Outbound> + '_ {
        let set = self.all.iter().filter(|(number, _)| **number != 0);
        set.map(|(number, picture)| told(*number, &picture.settings))
    }

    fn changed(&mut self) {
        self.revision += 1;
        for picture in self.all.values_mut() {
            picture.revision = self.revision;
        }
    }
}
