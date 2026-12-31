//! The pictures a plugin draws, one for each set of settings its sources
//! have (ADR-0450).
//!
//! A plugin built for host API 0.1.4 keeps the picture of a source while the
//! user changes its settings, and is told them again (ADR-0468).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use openrecord_application::ports::plugin_pictures::PluginPlace;
use openrecord_media_core::VideoFrame;

use super::{MediaError, Shown, Wire};
use crate::protocol::HostMessage;

/// How long a picture is kept once nobody asks for it: a source hidden for
/// a moment, or shown by a view that opens, finds it again.
const KEPT: Duration = Duration::from_secs(10);

/// Most pictures at once. A source past it shows the last one made.
const MAX_PICTURES: usize = 64;

/// Most bytes of drawn pictures kept for one plugin: 256 MiB, 8 pictures of
/// 3840 x 2160. Whoever shows one holds it on its own.
const MAX_DRAWN_BYTES: usize = 256 * 1024 * 1024;

/// The settings of a picture are told again at most this often: 30 times a
/// second.
const TELL_EVERY: Duration = Duration::from_nanos(1_000_000_000 / 30);

/// How long the view that led the settings of a source leads them while it
/// asks for nothing.
const LEADS: Duration = Duration::from_millis(250);

#[derive(Debug, Default)]
struct Picture {
    settings: BTreeMap<String, String>,
    drawn: Option<VideoFrame>,
    revision: u64,
    /// Asked for and not drawn yet.
    drawing: Option<(u64, Instant)>,
    /// When it was made or last asked for.
    wanted: Option<Instant>,
    /// The process that runs was told its settings.
    told: bool,
    /// When a process was last told some.
    told_at: Option<Instant>,
}

/// A source, as every view that follows the same copy of its settings shows
/// it: its number is that of the collection, its own, and the copy's.
type Followed = (u64, u64, u32);

/// The picture of such a source.
#[derive(Debug, Clone, Copy)]
struct Shows {
    picture: u32,
    /// The view whose settings are taken. The others read the same ones a
    /// moment before or after: theirs never bring an older value back.
    leader: u64,
    /// When the leader last asked, and when any did.
    led: Instant,
    asked: Instant,
}

impl Picture {
    fn bytes(&self) -> usize {
        match &self.drawn {
            Some(VideoFrame::Cpu { data, .. }) => data.len(),
            _ => 0,
        }
    }
}

/// Every picture of one plugin. Number 0 has no settings and stays.
#[derive(Debug, Default)]
pub(super) struct Pictures {
    all: BTreeMap<u32, Picture>,
    /// The pictures of the sources that keep theirs.
    sources: BTreeMap<Followed, Shows>,
    last: u32,
    /// Never the same twice, so whoever holds one sees any change.
    revision: u64,
    /// The text shown in place of every picture.
    text: Option<std::sync::Arc<str>>,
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

    /// The picture with `settings`, made at `now` if there is none.
    pub(super) fn with(&mut self, settings: &BTreeMap<String, String>, now: Instant) -> u32 {
        let same = |(number, picture): (&u32, &Picture)| {
            (*number != 0 && picture.settings == *settings).then_some(*number)
        };
        if let Some(number) = self.all.iter().find_map(same) {
            return number;
        }
        if self.all.len() >= MAX_PICTURES {
            return self.all.keys().next_back().copied().unwrap_or(0);
        }
        self.last += 1;
        self.revision += 1;
        let picture = Picture {
            settings: settings.clone(),
            revision: self.revision,
            wanted: Some(now),
            ..Picture::default()
        };
        self.all.insert(self.last, picture);
        self.last
    }

    /// The picture of the source at `place` with `settings`: the one it had,
    /// whose settings change, unless another source shows it too.
    pub(super) fn of(
        &mut self,
        place: PluginPlace,
        settings: &BTreeMap<String, String>,
        now: Instant,
    ) -> u32 {
        let source = (place.collection, place.source.get(), place.copy);
        let found = self.sources.get(&source).copied();
        let Some(mut shows) = found.filter(|shows| self.all.contains_key(&shows.picture)) else {
            let picture = self.with(settings, now);
            let shows = Shows {
                picture,
                leader: place.view,
                led: now,
                asked: now,
            };
            self.sources.insert(source, shows);
            return picture;
        };
        shows.asked = now;
        let leads = shows.leader == place.view || now.saturating_duration_since(shows.led) > LEADS;
        if leads {
            (shows.leader, shows.led) = (place.view, now);
            let same = |picture: &Picture| picture.settings == *settings;
            if !self.all.get(&shows.picture).is_some_and(same) {
                shows.picture = self.change(source, shows.picture, settings, now);
            }
        }
        self.sources.insert(source, shows);
        shows.picture
    }

    /// Give `settings` to `picture`, the one `source` shows, or to one of its
    /// own when others show it, which starts as what is shown.
    fn change(
        &mut self,
        source: Followed,
        picture: u32,
        settings: &BTreeMap<String, String>,
        now: Instant,
    ) -> u32 {
        let mut others = self.sources.iter().filter(|(of, _)| **of != source);
        if others.any(|(_, shows)| shows.picture == picture) {
            let drawn = self.all.get(&picture).and_then(|one| one.drawn.clone());
            let new = self.with(settings, now);
            if let Some(new) = self.all.get_mut(&new).filter(|new| new.drawn.is_none()) {
                new.drawn = drawn;
            }
            return new;
        }
        if let Some(entry) = self.all.get_mut(&picture) {
            entry.settings.clone_from(settings);
            entry.told = false;
        }
        picture
    }

    /// `picture` is asked for at `now`; whether there is such a one. It may
    /// have been let go since its number was given: the next one asks anew.
    pub(super) fn wanted(&mut self, picture: u32, now: Instant) -> bool {
        if picture == 0 {
            let revision = self.revision;
            self.all.entry(0).or_insert_with(|| Picture {
                revision,
                ..Picture::default()
            });
        }
        let Some(entry) = self.all.get_mut(&picture) else {
            return false;
        };
        entry.wanted = Some(now);
        true
    }

    /// Tell the process of `wire` the settings of `picture`, unless it was
    /// or takes none. Settings that change faster than [`TELL_EVERY`] wait
    /// for the next time it is asked for.
    pub(super) fn tell(
        &mut self,
        picture: u32,
        wire: &Wire,
        now: Instant,
    ) -> Result<(), MediaError> {
        let entry = self.all.get_mut(&picture).filter(|_| picture != 0);
        let Some(entry) = entry.filter(|entry| wire.roles.sets && !entry.told) else {
            return Ok(());
        };
        let early = |at| now.saturating_duration_since(at) < TELL_EVERY;
        if entry.told_at.is_some_and(early) {
            return Ok(());
        }
        let settings = entry.settings.clone();
        let message = HostMessage::PictureSettings { picture, settings };
        super::send(&wire.outbound, message.into())?;
        entry.told = true;
        entry.told_at = Some(now);
        Ok(())
    }

    /// Tell the process of `wire` the settings of every picture.
    pub(super) fn tell_all(&mut self, wire: &Wire, now: Instant) {
        let all: Vec<u32> = self.all.keys().copied().collect();
        for picture in all {
            // What does not fit is told before it is first asked for.
            let _ = self.tell(picture, wire, now);
        }
    }

    /// Let go of the pictures nobody asked for in a while. One whose end
    /// cannot be told yet stays until it can.
    pub(super) fn tidy(&mut self, wire: Option<&Wire>, now: Instant) {
        self.all.retain(|number, picture| {
            let asked = |at| now.saturating_duration_since(at) <= KEPT;
            if *number == 0 || picture.drawing.is_some() || picture.wanted.is_none_or(asked) {
                return true;
            }
            let told = wire.filter(|_| picture.told);
            told.is_some_and(|wire| {
                let message = HostMessage::EndPicture { picture: *number };
                super::send(&wire.outbound, message.into()).is_err()
            })
        });
        let all = &self.all;
        self.sources.retain(|_, shows| {
            all.contains_key(&shows.picture) && now.saturating_duration_since(shows.asked) <= KEPT
        });
    }

    /// Drop drawn pictures until the others fit in `most` bytes, the ones
    /// asked for the longest ago first and `new` last. Their settings and
    /// revisions stay: whoever shows one keeps it until the next is drawn.
    fn fit(&mut self, new: u64, most: usize) {
        let mut total: usize = self.all.values().map(Picture::bytes).sum();
        while total > most {
            let drawn = self.all.values_mut().filter(|one| one.bytes() > 0);
            let Some(oldest) = drawn.min_by_key(|one| (one.revision == new, one.wanted)) else {
                return;
            };
            total -= oldest.bytes();
            oldest.drawn = None;
        }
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
            self.fit(self.revision, MAX_DRAWN_BYTES);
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
            picture.told = false;
            picture.told_at = None;
        }
        self.changed();
    }

    fn changed(&mut self) {
        self.revision += 1;
        for picture in self.all.values_mut() {
            picture.revision = self.revision;
        }
    }
}

#[cfg(test)]
#[path = "picture_settings_tests.rs"]
mod settings_tests;

#[cfg(test)]
mod tests {
    use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp};

    use super::*;

    fn drawn(bytes: usize) -> VideoFrame {
        VideoFrame::Cpu {
            format: PixelFormat::Rgba8,
            width: 1,
            height: 1,
            stride: 4,
            data: vec![0; bytes].into(),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(0),
        }
    }

    #[test]
    fn the_pictures_kept_fit_in_their_bytes_the_least_asked_for_going_first() {
        let start = Instant::now();
        let mut pictures = Pictures::default();
        for number in 1..=4_u32 {
            let settings = [("n".to_owned(), number.to_string())].into();
            assert_eq!(pictures.with(&settings, start), number);
            let at = start + Duration::from_millis(number.into());
            assert!(pictures.wanted(number, at));
            pictures.asked(number, number.into(), at);
            pictures.answered(number.into(), Some(drawn(10)));
        }
        // The first one was asked for again since.
        pictures.wanted(1, start + Duration::from_millis(9));
        let before = pictures.shown(2).0;
        pictures.fit(0, 25);
        let kept = [1, 2, 3, 4].map(|n| matches!(pictures.shown(n).1, Shown::Picture(_)));
        assert_eq!(kept, [true, false, false, true]);
        assert_eq!(pictures.shown(2).0, before, "a view keeps what it shows");
        // One just drawn stays, however large.
        let new = pictures.shown(4).0;
        pictures.fit(new, 10);
        assert!(matches!(pictures.shown(4).1, Shown::Picture(_)));
        assert!(matches!(pictures.shown(1).1, Shown::Nothing));
    }

    #[test]
    fn a_picture_nobody_asks_for_goes_without_another_being_asked_for() {
        let start = Instant::now();
        let mut pictures = Pictures::default();
        let one = pictures.with(&[("n".to_owned(), "1".to_owned())].into(), start);
        pictures.tidy(None, start + KEPT);
        assert!(pictures.wanted(one, start));
        pictures.tidy(None, start + KEPT + Duration::from_millis(1));
        assert!(!pictures.wanted(one, start), "let go");
    }
}
