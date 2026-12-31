//! What the program was doing last, in fixed words (ADR-0470).
//!
//! A [`Breadcrumb`] is a coarse step and one detail, both chosen from the
//! lists below: never a name, a title or a path. [`leave`] keeps the last
//! one in an atomic, which a crash handler may read whatever state the
//! process is in, and tells whoever [listens](listen): the run file on the
//! disk, so that a run that ends without a word still says what it did.
//!
//! One store per step: leave one where something is opened or started,
//! not in a loop.

use std::sync::atomic::{AtomicU16, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use openrecord_domain::audio_routing::InputKind;
use openrecord_domain::source::SourceKindTag;

use crate::ports::fault_reports::FaultPart;

/// The step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Step {
    /// From the first line of `main` on.
    #[default]
    Starting,
    /// The saved scenes, routing and layout are read and opened.
    OpeningSavedSources,
    /// The window is open and nothing below was asked since.
    Ready,
    /// A source is added to a scene.
    AddingSource,
    /// An input is added to the mixer.
    AddingAudioInput,
    /// A video encoder is opened.
    OpeningEncoder,
    /// A recording starts.
    StartingRecording,
    /// A stream starts.
    StartingStream,
    /// The window closed and the run ends.
    Exiting,
}

impl Step {
    /// Every step, in the order of their numbers.
    pub const ALL: [Self; 9] = [
        Self::Starting,
        Self::OpeningSavedSources,
        Self::Ready,
        Self::AddingSource,
        Self::AddingAudioInput,
        Self::OpeningEncoder,
        Self::StartingRecording,
        Self::StartingStream,
        Self::Exiting,
    ];

    /// The word written for it.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::OpeningSavedSources => "opening-saved-sources",
            Self::Ready => "ready",
            Self::AddingSource => "adding-source",
            Self::AddingAudioInput => "adding-audio-input",
            Self::OpeningEncoder => "opening-encoder",
            Self::StartingRecording => "starting-recording",
            Self::StartingStream => "starting-stream",
            Self::Exiting => "exiting",
        }
    }
}

/// What the step was about: a kind, never a thing of the user's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Detail {
    /// Nothing to add.
    #[default]
    None,
    /// A display.
    Display,
    /// A window.
    Window,
    /// A camera or a capture card.
    VideoDevice,
    /// A picture, a colour, a text or a slideshow.
    Still,
    /// A video, a sound file or a playlist.
    MediaFile,
    /// The chat or the alerts.
    Widget,
    /// A stream from the network.
    Network,
    /// A source of a plugin.
    Plugin,
    /// A web page.
    Browser,
    /// What the computer plays.
    Loopback,
    /// A microphone or another capture device.
    Capture,
    /// The sound of one application.
    ApplicationSound,
    /// The sound of a source of a scene.
    SceneSound,
    /// An encoder on the processor.
    Software,
    /// NVENC.
    Nvenc,
    /// AMF.
    Amf,
    /// Quick Sync.
    QuickSync,
    /// VideoToolbox.
    VideoToolbox,
    /// VA-API.
    VaApi,
    /// A kind this list does not know.
    Other,
}

impl Detail {
    /// Every detail, in the order of their numbers.
    pub const ALL: [Self; 21] = [
        Self::None,
        Self::Display,
        Self::Window,
        Self::VideoDevice,
        Self::Still,
        Self::MediaFile,
        Self::Widget,
        Self::Network,
        Self::Plugin,
        Self::Browser,
        Self::Loopback,
        Self::Capture,
        Self::ApplicationSound,
        Self::SceneSound,
        Self::Software,
        Self::Nvenc,
        Self::Amf,
        Self::QuickSync,
        Self::VideoToolbox,
        Self::VaApi,
        Self::Other,
    ];

    /// The word written for it; empty for [`Self::None`].
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Display => "display",
            Self::Window => "window",
            Self::VideoDevice => "video-device",
            Self::Still => "still",
            Self::MediaFile => "media-file",
            Self::Widget => "widget",
            Self::Network => "network",
            Self::Plugin => "plugin",
            Self::Browser => "browser",
            Self::Loopback => "loopback",
            Self::Capture => "capture",
            Self::ApplicationSound => "application-sound",
            Self::SceneSound => "scene-sound",
            Self::Software => "software",
            Self::Nvenc => "nvenc",
            Self::Amf => "amf",
            Self::QuickSync => "quick-sync",
            Self::VideoToolbox => "video-toolbox",
            Self::VaApi => "va-api",
            Self::Other => "other",
        }
    }
}

/// A step and its detail.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Breadcrumb {
    /// The step.
    pub step: Step,
    /// What it was about.
    pub detail: Detail,
}

/// The longest [`Breadcrumb::write`] gives, in bytes; a test holds it.
pub const MAX_WORDS: usize = 40;

impl Breadcrumb {
    /// `step` with nothing to add.
    #[must_use]
    pub const fn of(step: Step) -> Self {
        Self {
            step,
            detail: Detail::None,
        }
    }

    /// A source of `kind` is added to a scene.
    #[must_use]
    pub fn adding_source(kind: SourceKindTag) -> Self {
        use SourceKindTag as Tag;
        let detail = match kind {
            Tag::Display => Detail::Display,
            Tag::Window => Detail::Window,
            Tag::VideoDevice => Detail::VideoDevice,
            Tag::Image | Tag::Color | Tag::Text | Tag::Slideshow => Detail::Still,
            Tag::VideoFile | Tag::MediaPlaylist | Tag::AudioFile => Detail::MediaFile,
            Tag::ChatWidget | Tag::AlertWidget => Detail::Widget,
            Tag::Network => Detail::Network,
            Tag::Plugin => Detail::Plugin,
            Tag::Browser => Detail::Browser,
        };
        Self {
            step: Step::AddingSource,
            detail,
        }
    }

    /// An input that captures `kind` is added to the mixer.
    #[must_use]
    pub fn adding_audio_input(kind: &InputKind) -> Self {
        let detail = match kind {
            InputKind::DefaultLoopback | InputKind::Loopback(_) => Detail::Loopback,
            InputKind::DefaultCapture | InputKind::Capture(_) => Detail::Capture,
            InputKind::Application { .. } => Detail::ApplicationSound,
            InputKind::SceneSource(_) => Detail::SceneSound,
            InputKind::MediaFile { .. } => Detail::MediaFile,
            _ => Detail::Other,
        };
        Self {
            step: Step::AddingAudioInput,
            detail,
        }
    }

    /// The video encoder of the backend named `backend` is opened. Only
    /// the family is kept, read from the identifiers the adapters give.
    #[must_use]
    pub fn opening_encoder(backend: &str) -> Self {
        let name = backend.to_ascii_lowercase();
        let has = |part: &str| name.contains(part);
        let detail = if has("nvenc") || has("nvidia") {
            Detail::Nvenc
        } else if has("amf") || has("amd") {
            Detail::Amf
        } else if has("qsv") || has("vpl") || has("intel") {
            Detail::QuickSync
        } else if has("toolbox") {
            Detail::VideoToolbox
        } else if has("vaapi") || has("va-api") {
            Detail::VaApi
        } else if has("software") || has("rav1e") || has("openh264") || has("x264") {
            Detail::Software
        } else {
            Detail::Other
        };
        Self {
            step: Step::OpeningEncoder,
            detail,
        }
    }

    /// Both words, as `step` or `step detail`, written to `out`.
    pub fn write(self, out: &mut impl std::fmt::Write) -> std::fmt::Result {
        out.write_str(self.step.word())?;
        if self.detail != Detail::None {
            out.write_char(' ')?;
            out.write_str(self.detail.word())?;
        }
        Ok(())
    }

    /// Read what [`Self::write`] wrote; `None` for any other text.
    #[must_use]
    pub fn read(words: &str) -> Option<Self> {
        let (step, detail) = words.split_once(' ').unwrap_or((words, ""));
        Some(Self {
            step: *Step::ALL.iter().find(|known| known.word() == step)?,
            detail: *Detail::ALL.iter().find(|known| known.word() == detail)?,
        })
    }

    /// The part of the app a fault at this step most likely comes from.
    #[must_use]
    pub fn part(self) -> FaultPart {
        match (self.step, self.detail) {
            (Step::AddingAudioInput, _) => FaultPart::Audio,
            (Step::OpeningEncoder, _) => FaultPart::Encoder,
            (Step::StartingRecording | Step::StartingStream, _) => FaultPart::Output,
            (Step::AddingSource, Detail::Display | Detail::Window | Detail::VideoDevice) => {
                FaultPart::Capture
            }
            _ => FaultPart::Other,
        }
    }

    fn packed(self) -> u16 {
        (u16::from(self.step as u8) << 8) | u16::from(self.detail as u8)
    }

    fn unpacked(packed: u16) -> Self {
        let pick = |byte: u16| usize::from(byte & 0xff);
        Self {
            step: Step::ALL
                .get(pick(packed >> 8))
                .copied()
                .unwrap_or_default(),
            detail: Detail::ALL.get(pick(packed)).copied().unwrap_or_default(),
        }
    }
}

impl std::fmt::Display for Breadcrumb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.write(f)
    }
}

/// The last one left in this process.
static LAST: AtomicU16 = AtomicU16::new(0);

/// When the last one was left, in milliseconds since the Unix epoch.
static BEGAN: AtomicU64 = AtomicU64::new(0);

/// Whoever is told of each one.
static LISTENER: OnceLock<Box<dyn Fn(Breadcrumb) + Send + Sync>> = OnceLock::new();

/// Say what the program does from now on.
pub fn leave(breadcrumb: Breadcrumb) {
    LAST.store(breadcrumb.packed(), Ordering::Relaxed);
    BEGAN.store(now_ms(), Ordering::Relaxed);
    if let Some(told) = LISTENER.get() {
        told(breadcrumb);
    }
}

/// The last one left; [`Step::Starting`] before any. Reads one atomic:
/// safe in a signal handler.
#[must_use]
pub fn last() -> Breadcrumb {
    Breadcrumb::unpacked(LAST.load(Ordering::Relaxed))
}

/// When the last one was left, in milliseconds since the Unix epoch; zero
/// before the first. A step says what began last, not what goes on: a
/// fault long after it has little to do with it.
#[must_use]
pub fn began_ms() -> u64 {
    BEGAN.load(Ordering::Relaxed)
}

/// How many seconds before `unix_ms` the last one was left; `None`
/// before the first.
#[must_use]
pub fn seconds_before(unix_ms: u64) -> Option<u64> {
    match began_ms() {
        0 => None,
        began => Some(unix_ms.saturating_sub(began) / 1000),
    }
}

/// How many seconds ago the last one was left; `None` before the first.
#[must_use]
pub fn seconds_since() -> Option<u64> {
    seconds_before(now_ms())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| u64::try_from(since.as_millis()).ok())
        .unwrap_or_default()
}

/// Tell `told` of each breadcrumb from now on, on the thread that leaves
/// it. The first to ask is the only one told; returns whether it is.
pub fn listen(told: impl Fn(Breadcrumb) + Send + Sync + 'static) -> bool {
    LISTENER.set(Box::new(told)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_breadcrumb_is_read_back_and_fits() {
        for step in Step::ALL {
            for detail in Detail::ALL {
                let breadcrumb = Breadcrumb { step, detail };
                let words = breadcrumb.to_string();
                assert!(words.len() <= MAX_WORDS, "{words}");
                assert!(words
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b == b'-' || b == b' '));
                assert_eq!(Breadcrumb::read(&words), Some(breadcrumb));
                assert_eq!(Breadcrumb::unpacked(breadcrumb.packed()), breadcrumb);
            }
        }
        assert_eq!(Breadcrumb::read("adding-source Holiday.mp4"), None);
        assert_eq!(Breadcrumb::read(""), None);
        assert_eq!(Breadcrumb::unpacked(0xffff), Breadcrumb::default());
    }

    #[test]
    fn a_breadcrumb_keeps_a_kind_and_nothing_of_the_user() {
        let sound = Breadcrumb::adding_audio_input(&InputKind::Application {
            executable: "Private Game.exe".into(),
        });
        assert_eq!(sound.to_string(), "adding-audio-input application-sound");
        assert_eq!(sound.part(), FaultPart::Audio);
        let window = Breadcrumb::adding_source(SourceKindTag::Window);
        assert_eq!(window.to_string(), "adding-source window");
        assert_eq!(window.part(), FaultPart::Capture);
        let encoder = Breadcrumb::opening_encoder("NVENC H.264 (GeForce of Jane)");
        assert_eq!(encoder.to_string(), "opening-encoder nvenc");
        assert_eq!(
            Breadcrumb::opening_encoder("something new").detail,
            Detail::Other
        );
        assert_eq!(Breadcrumb::of(Step::Exiting).to_string(), "exiting");
    }
}
