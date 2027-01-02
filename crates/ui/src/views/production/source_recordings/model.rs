//! What can be chosen for a recording of a source, as values: no drawing and
//! no port.

use gpui::SharedString;
use openrecord_application::ports::recorder::{RecordedTracks, RecordingContainer};
use openrecord_application::ports::source_recordings::{named_after, SourceRecording};
use openrecord_domain::canvas::{CanvasSet, ConfiguredCanvas, FrameRate, Size};
use openrecord_domain::ids::AudioTrackId;
use openrecord_domain::scene::{ItemContent, Scene, SceneCollection, SceneItem};
use openrecord_domain::source_recording::{EncoderPlace, SourceRate, SourceTarget};
use openrecord_domain::stream::profile::StreamCodec;

use crate::locale::{fill, text, Key, Language};

/// The sizes offered, besides those of the canvases.
const SIZES: [(u32, u32); 7] = [
    (3840, 2160),
    (2560, 1440),
    (1920, 1080),
    (1280, 720),
    (1080, 1920),
    (720, 1280),
    (1080, 1080),
];
/// The rates offered, in pictures a second.
const RATES: [u32; 6] = [24, 25, 30, 50, 60, 120];
/// The bitrates offered, in kbit/s.
const KBPS: [u32; 7] = [2_500, 5_000, 10_000, 20_000, 40_000, 80_000, 150_000];

/// Values that can be chosen, as they are said, and which one is.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Offer<T> {
    pub(super) values: Vec<T>,
    pub(super) labels: Vec<SharedString>,
    pub(super) chosen: usize,
}

impl<T: Copy + PartialEq> Offer<T> {
    /// `values`, with `chosen` among them, put first when it is not.
    fn of(mut values: Vec<T>, chosen: T, label: impl Fn(T) -> String) -> Self {
        let at = values.iter().position(|value| *value == chosen);
        if at.is_none() {
            values.insert(0, chosen);
        }
        Self {
            labels: values.iter().map(|value| label(*value).into()).collect(),
            values,
            chosen: at.unwrap_or(0),
        }
    }
}

/// What can be recorded: each canvas that is on, each scene, each group and
/// each source, once as it is and once for each place where it has filters.
/// The one of `recording` is said to be gone when it is not among them.
pub(super) fn targets(
    collection: &SceneCollection,
    canvases: &CanvasSet,
    chosen: Option<SourceTarget>,
    language: Language,
) -> Offer<SourceTarget> {
    let mut offers: Vec<(SourceTarget, String)> = Vec::new();
    let say = |key, slots: &[(&str, &str)]| fill(key, language, slots);
    for canvas in canvases.enabled() {
        let name = [("name", canvas.name())];
        let target = SourceTarget::Canvas(canvas.id());
        offers.push((target, say(Key::SourceRecTargetCanvas, &name)));
    }
    for source in collection.sources() {
        let name = [("name", source.name.as_str())];
        let target = SourceTarget::Source(source.id);
        offers.push((target, say(Key::SourceRecTargetSource, &name)));
    }
    for scene in collection.scenes() {
        let items = scene.walk();
        offers.extend(items.filter_map(|item| of_item(collection, scene, item, language)));
    }
    for scene in collection.scenes() {
        let name = [("name", scene.name.as_str())];
        let target = SourceTarget::Scene(scene.id);
        offers.push((target, say(Key::SourceRecTargetScene, &name)));
    }
    let at = chosen.and_then(|chosen| offers.iter().position(|(target, _)| *target == chosen));
    if let (None, Some(gone)) = (at, chosen) {
        let label = text(Key::SourceRecTargetGone, language).to_owned();
        offers.insert(0, (gone, label));
    }
    let (values, labels): (Vec<_>, Vec<String>) = offers.into_iter().unzip();
    Offer {
        values,
        labels: labels.into_iter().map(SharedString::from).collect(),
        chosen: at.unwrap_or(0),
    }
}

/// `item` of `scene` as a target: a group, or a source with its filters.
fn of_item(
    collection: &SceneCollection,
    scene: &Scene,
    item: &SceneItem,
    language: Language,
) -> Option<(SourceTarget, String)> {
    let (id, of) = (item.id, scene.name.as_str());
    match &item.content {
        ItemContent::Group(_) => {
            let target = SourceTarget::Group {
                scene: scene.id,
                item: id,
            };
            let label = match &item.name {
                Some(name) => {
                    let slots = [("name", name.as_str()), ("scene", of)];
                    fill(Key::SourceRecTargetGroup, language, &slots)
                }
                None => fill(Key::SourceRecTargetGroupUnnamed, language, &[("scene", of)]),
            };
            Some((target, label))
        }
        ItemContent::Source(source) if !item.filters.is_empty() => {
            let target = SourceTarget::FilteredSource {
                scene: scene.id,
                item: id,
            };
            let name = collection.source(*source)?.name.as_str();
            let slots = [("name", name), ("scene", of)];
            let label = fill(Key::SourceRecTargetFiltered, language, &slots);
            Some((target, label))
        }
        ItemContent::Source(_) | ItemContent::Scene(_) => None,
    }
}

/// The name a recording of `target` starts with: that of what it shows.
pub(super) fn name_of(
    target: SourceTarget,
    collection: &SceneCollection,
    canvases: &CanvasSet,
    language: Language,
) -> String {
    let name = match target {
        SourceTarget::Canvas(id) => canvases.get(id).map(ConfiguredCanvas::name),
        target => target.name_in(collection),
    };
    match name {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => text(Key::SourceRecTitle, language).to_owned(),
    }
}

/// The sizes offered: the usual ones and those of `canvases`.
pub(super) fn sizes(canvases: &CanvasSet, chosen: Size) -> Offer<Size> {
    let mut values: Vec<Size> = SIZES.map(|(width, height)| Size::new(width, height)).into();
    for canvas in canvases.canvases() {
        let size = canvas.settings().size;
        if !values.contains(&size) {
            values.push(size);
        }
    }
    Offer::of(values, chosen, |size| {
        format!("{} × {}", size.width, size.height)
    })
}

/// The rates offered.
pub(super) fn rates(chosen: FrameRate) -> Offer<FrameRate> {
    let values = RATES.map(|num| FrameRate { num, den: 1 }).into();
    Offer::of(values, chosen, |rate| {
        if rate.den == 1 {
            return rate.num.to_string();
        }
        format!("{:.2}", f64::from(rate.num) / f64::from(rate.den))
    })
}

/// The codecs offered.
pub(super) fn codecs(chosen: StreamCodec) -> Offer<StreamCodec> {
    Offer::of(StreamCodec::ALL.into(), chosen, |codec| {
        codec.name().to_owned()
    })
}

/// The encoders offered for `codec`: the processor makes no HEVC.
pub(super) fn encoders(
    codec: StreamCodec,
    chosen: EncoderPlace,
    language: Language,
) -> Offer<EncoderPlace> {
    let made =
        |place: &EncoderPlace| codec != StreamCodec::Hevc || *place == EncoderPlace::Automatic;
    let values = EncoderPlace::ALL.into_iter().filter(made).collect();
    Offer::of(values, chosen, |place| {
        let key = match place {
            EncoderPlace::Automatic => Key::SourceRecEncoderAutomatic,
            EncoderPlace::Processor => Key::SourceRecEncoderProcessor,
        };
        text(key, language).to_owned()
    })
}

/// The bitrates offered.
pub(super) fn bitrates(chosen: SourceRate, language: Language) -> Offer<SourceRate> {
    let averages = KBPS.map(SourceRate::Kbps);
    let values = std::iter::once(SourceRate::Quality)
        .chain(averages)
        .collect();
    Offer::of(values, chosen, |rate| match rate {
        SourceRate::Quality => text(Key::SourceRecBitrateQuality, language).to_owned(),
        SourceRate::Kbps(kbps) => {
            let (whole, tenth) = (kbps / 1_000, kbps % 1_000 / 100);
            let mut count = whole.to_string();
            if tenth > 0 {
                count.push(if language == Language::English {
                    '.'
                } else {
                    ','
                });
                count.push_str(&tenth.to_string());
            }
            fill(Key::SourceRecBitrateMbps, language, &[("count", &count)])
        }
    })
}

/// The containers that hold the codec of `recording`.
pub(super) fn containers(recording: &SourceRecording) -> Offer<RecordingContainer> {
    let codec = recording.codec();
    let values = RecordingContainer::ALL
        .into_iter()
        .filter(|container| container.check(codec, &[]).is_ok())
        .collect();
    Offer::of(values, recording.container, |container| {
        container.choice_name().to_owned()
    })
}

/// Which tracks a recording holds, by the choice made of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Sound {
    All,
    None,
    Some,
}

impl Sound {
    pub(super) const ALL: [Self; 3] = [Self::All, Self::None, Self::Some];

    pub(super) const fn key(self) -> Key {
        match self {
            Self::All => Key::SourceRecSoundAll,
            Self::None => Key::SourceRecSoundNone,
            Self::Some => Key::SourceRecSoundSome,
        }
    }

    pub(super) fn of(tracks: &RecordedTracks) -> Self {
        match tracks {
            RecordedTracks::All => Self::All,
            RecordedTracks::Only(ids) if ids.is_empty() => Self::None,
            RecordedTracks::Only(_) => Self::Some,
        }
    }

    /// The tracks this choice starts with, among the `recorded` ones: the
    /// first of them for some.
    pub(super) fn tracks(self, recorded: &[(AudioTrackId, String)]) -> RecordedTracks {
        match self {
            Self::All => RecordedTracks::All,
            Self::None => RecordedTracks::only([]),
            Self::Some => RecordedTracks::only(recorded.first().map(|(id, _)| *id)),
        }
    }
}

/// `tracks` with `id` in or out.
pub(super) fn with_track(tracks: &RecordedTracks, id: AudioTrackId, on: bool) -> RecordedTracks {
    let kept = match tracks {
        RecordedTracks::All => Vec::new(),
        RecordedTracks::Only(ids) => ids.clone(),
    };
    let others = kept.into_iter().filter(|kept| *kept != id);
    RecordedTracks::only(others.chain(on.then_some(id)))
}

/// `recording` with `codec`, its encoder and its container changed when they
/// do not go with it.
pub(super) fn with_codec(mut recording: SourceRecording, codec: StreamCodec) -> SourceRecording {
    recording.video.codec = codec;
    if codec == StreamCodec::Hevc {
        recording.video.encoder = EncoderPlace::Automatic;
    }
    if !recording.takes_its_codec() {
        recording.container = RecordingContainer::FragmentedMp4;
    }
    recording
}

/// The pattern that goes with the name `now`: the one typed, unless it is
/// the one the name `before` gave.
pub(super) fn pattern_after(typed: &str, before: &str, now: &str) -> String {
    if typed == named_after(before).as_str() {
        named_after(now).as_str().to_owned()
    } else {
        typed.to_owned()
    }
}
