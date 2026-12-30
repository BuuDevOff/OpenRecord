//! Sources that scenes place (ADR-0026).
//!
//! A [`Source`] is a shared definition: what to show, never where. Scenes
//! place sources through items ([`crate::scene::SceneItem`]), which carry
//! the position, visibility and lock flag, so one source can appear in
//! several scenes and be edited once.
//!
//! The kinds are data. Version 1 has six of them, each with a render path
//! planned for the first compositor; other kinds are added with their
//! render path and a schema version bump: the slideshow (ADR-0165) and
//! the video file (ADR-0193), the chat widget (ADR-0232) and the alert
//! widget (ADR-0239), the media playlist and the audio file (ADR-0274),
//! the browser source (ADR-0313), the plugin (ADR-0306) and the network
//! source (ADR-0304) came that way. A game is followed by a window source
//! (ADR-0076).
//! Kinds that capture something only name their target: the domain never
//! opens a display, window, device or file.

use crate::canvas::{FrameRate, Size};
use crate::ids::SourceId;
use crate::plugin::settings::SettingValues;

pub mod alert_widget;
pub mod audio_file;
pub mod browser;
pub mod chat_widget;
pub mod edited;
pub mod media_playlist;
pub mod network;
pub mod region;
pub mod slideshow;
pub mod video_file;

pub use alert_widget::{AlertAnimation, AlertLook, AlertWidget, AlertWidgetProblem};
pub use audio_file::AudioFile;
pub use browser::{BrowserPage, BrowserProblem, BrowserSource};
pub use chat_widget::{
    ChatAnimation, ChatFont, ChatLineLook, ChatWidget, ChatWidgetFilter, ChatWidgetProblem,
    PortraitPlace, WidgetRect,
};
pub use edited::PlaylistPlace;
pub use media_playlist::{MediaPlaylist, PlaylistCue, PlaylistOrder};
pub use network::{network_address, NetworkProblem, NetworkSource};
pub use region::{RegionProblem, SourceRegion};
pub use slideshow::{SlideAt, SlideTransition, Slides, Slideshow, SlideshowEnd};
pub use video_file::{Playhead, VideoFile};

/// What a capture source points at: an opaque key chosen by the capture
/// adapter that enumerated it, and a label to show the user.
///
/// The label can be a window title, so it is user content: never log it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CaptureTarget {
    /// Opaque key the capture adapter understands, 1 to
    /// [`MAX_CAPTURE_KEY_BYTES`](crate::scene::limits::MAX_CAPTURE_KEY_BYTES)
    /// bytes.
    pub key: String,
    /// Label shown to the user, at most
    /// [`MAX_CAPTURE_LABEL_BYTES`](crate::scene::limits::MAX_CAPTURE_LABEL_BYTES)
    /// bytes.
    pub label: String,
}

/// Kind of a source, with its settings.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SourceKind {
    /// A whole display.
    Display {
        /// The display, or `None` until one is chosen.
        target: Option<CaptureTarget>,
        /// Whether the mouse cursor is drawn.
        cursor: bool,
    },
    /// One window.
    Window {
        /// The window, or `None` until one is chosen.
        target: Option<CaptureTarget>,
        /// Whether the mouse cursor is drawn.
        cursor: bool,
    },
    /// A video input device: a webcam or a capture card. Both are the same
    /// device class on Media Foundation, V4L2 and AVFoundation.
    VideoDevice {
        /// The device, or `None` until one is chosen.
        device: Option<CaptureTarget>,
        /// The size and frame rate chosen, or `None` for Automatic (near
        /// 1920×1080 at near 30 frames per second). The pixel format is
        /// negotiated when the device opens (ADR-0164).
        mode: Option<VideoModeChoice>,
    },
    /// A still image file.
    Image {
        /// UTF-8 path of the file, or `None` until one is chosen. The
        /// domain never opens it.
        file: Option<String>,
    },
    /// A solid colour.
    Color {
        /// Colour as `0xRRGGBBAA`.
        rgba: u32,
        /// Size in pixels.
        size: Size,
    },
    /// A line or block of text.
    Text {
        /// The text; may contain line breaks (`\n`).
        text: String,
        /// Font size in pixels.
        size_px: u32,
        /// Colour as `0xRRGGBBAA`.
        rgba: u32,
        /// How the lines line up.
        align: TextAlign,
        /// The line around the glyphs, if any.
        outline: Option<TextOutline>,
    },
    /// Still images shown one after the other (ADR-0165).
    Slideshow(Slideshow),
    /// A video file played on the canvas (ADR-0193).
    VideoFile(VideoFile),
    /// The chat of the linked channels, drawn for the audience
    /// (ADR-0232).
    ChatWidget(ChatWidget),
    /// The alerts of the linked channels (follows, subscriptions, raids,
    /// cheers, donations), drawn for the audience one at a time
    /// (ADR-0239).
    AlertWidget(AlertWidget),
    /// Video files played one after the other (ADR-0274).
    MediaPlaylist(MediaPlaylist),
    /// A sound file played by the audio engine while its scene is shown;
    /// it has no picture (ADR-0274).
    AudioFile(AudioFile),
    /// A video read from an address of the network (ADR-0304).
    Network(NetworkSource),
    /// What an installed plugin shows: the pictures it draws, or a text
    /// (ADR-0306).
    Plugin {
        /// The plugin, or `None` until one is chosen: its identifier as
        /// the key, its name as the label.
        plugin: Option<CaptureTarget>,
        /// What the user set of what the plugin lets them set (ADR-0450).
        settings: SettingValues,
    },
    /// A web page, drawn by a process of its own (ADR-0313).
    Browser(BrowserSource),
}

/// The size and frame rate chosen for a video device source (ADR-0164).
/// The device may no longer offer it: the closest mode is then used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VideoModeChoice {
    /// Width in pixels, 1 to
    /// [`MAX_EDGE`](crate::scene::limits::MAX_EDGE).
    pub width: u32,
    /// Height in pixels, 1 to
    /// [`MAX_EDGE`](crate::scene::limits::MAX_EDGE).
    pub height: u32,
    /// Frame rate, valid and at most
    /// [`MAX_DEVICE_FPS`](crate::scene::limits::MAX_DEVICE_FPS).
    pub frame_rate: FrameRate,
}

/// A source kind without its settings, for menus and labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SourceKindTag {
    /// [`SourceKind::Display`].
    Display,
    /// [`SourceKind::Window`].
    Window,
    /// [`SourceKind::VideoDevice`].
    VideoDevice,
    /// [`SourceKind::Image`].
    Image,
    /// [`SourceKind::Color`].
    Color,
    /// [`SourceKind::Text`].
    Text,
    /// [`SourceKind::Slideshow`].
    Slideshow,
    /// [`SourceKind::VideoFile`].
    VideoFile,
    /// [`SourceKind::ChatWidget`].
    ChatWidget,
    /// [`SourceKind::AlertWidget`].
    AlertWidget,
    /// [`SourceKind::MediaPlaylist`].
    MediaPlaylist,
    /// [`SourceKind::AudioFile`].
    AudioFile,
    /// [`SourceKind::Network`].
    Network,
    /// [`SourceKind::Plugin`].
    Plugin,
    /// [`SourceKind::Browser`].
    Browser,
}

/// How the lines of a text source line up with each other.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TextAlign {
    /// Every line starts at the left edge.
    #[default]
    Left,
    /// Every line is centred on the widest one.
    Center,
    /// Every line ends at the right edge.
    Right,
}

impl TextAlign {
    /// Every alignment, in the order menus list them.
    pub const ALL: [Self; 3] = [Self::Left, Self::Center, Self::Right];

    /// Name of the alignment for the user.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Center => "Center",
            Self::Right => "Right",
        }
    }
}

/// A line drawn around every glyph of a text source, outside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextOutline {
    /// Width in pixels, 1 to
    /// [`MAX_TEXT_OUTLINE_PX`](crate::scene::limits::MAX_TEXT_OUTLINE_PX).
    pub width_px: u32,
    /// Colour as `0xRRGGBBAA`.
    pub rgba: u32,
}

/// Default size of a new colour source.
pub const DEFAULT_COLOR_SIZE: Size = Size::new(1920, 1080);

/// Default colour of a new colour source: the violet of the logo, opaque.
pub const DEFAULT_COLOR_RGBA: u32 = 0x7C_3A_ED_FF;

/// Default text of a new text source.
pub const DEFAULT_TEXT: &str = "Text";

/// Default font size of a new text source, in pixels.
pub const DEFAULT_TEXT_SIZE_PX: u32 = 64;

/// Default colour of a new text source: opaque white.
pub const DEFAULT_TEXT_RGBA: u32 = 0xFF_FF_FF_FF;

impl SourceKindTag {
    /// Every kind, in the order menus list them.
    pub const ALL: [Self; 15] = [
        Self::Display,
        Self::Window,
        Self::VideoDevice,
        Self::Image,
        Self::Slideshow,
        Self::VideoFile,
        Self::MediaPlaylist,
        Self::AudioFile,
        Self::Network,
        Self::Color,
        Self::Text,
        Self::Browser,
        Self::ChatWidget,
        Self::AlertWidget,
        Self::Plugin,
    ];

    /// Name of the kind for the user, also the default name of a new
    /// source.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Display => "Display",
            Self::Window => "Window",
            Self::VideoDevice => "Video device",
            Self::Image => "Image",
            Self::Color => "Color",
            Self::Text => "Text",
            Self::Slideshow => "Slideshow",
            Self::VideoFile => "Video file",
            Self::ChatWidget => "Chat widget",
            Self::AlertWidget => "Alert widget",
            Self::MediaPlaylist => "Media playlist",
            Self::AudioFile => "Audio file",
            Self::Network => "Network stream",
            Self::Plugin => "Plugin",
            Self::Browser => "Browser",
        }
    }

    /// Whether the kind captures something the user must choose (a
    /// display, a window or a device).
    #[must_use]
    pub const fn captures(self) -> bool {
        matches!(self, Self::Display | Self::Window | Self::VideoDevice)
    }

    /// A new source of this kind with default settings. Capture kinds are
    /// created with no target, and an image or a video with no file.
    #[must_use]
    pub fn default_kind(self) -> SourceKind {
        match self {
            Self::Display => SourceKind::Display {
                target: None,
                cursor: true,
            },
            Self::Window => SourceKind::Window {
                target: None,
                cursor: true,
            },
            Self::VideoDevice => SourceKind::VideoDevice {
                device: None,
                mode: None,
            },
            Self::Image => SourceKind::Image { file: None },
            Self::Color => SourceKind::Color {
                rgba: DEFAULT_COLOR_RGBA,
                size: DEFAULT_COLOR_SIZE,
            },
            Self::Text => SourceKind::Text {
                text: DEFAULT_TEXT.to_owned(),
                size_px: DEFAULT_TEXT_SIZE_PX,
                rgba: DEFAULT_TEXT_RGBA,
                align: TextAlign::Left,
                outline: None,
            },
            Self::Slideshow => SourceKind::Slideshow(Slideshow::default()),
            Self::VideoFile => SourceKind::VideoFile(VideoFile::default()),
            Self::ChatWidget => SourceKind::ChatWidget(ChatWidget::default()),
            Self::AlertWidget => SourceKind::AlertWidget(AlertWidget::default()),
            Self::MediaPlaylist => SourceKind::MediaPlaylist(MediaPlaylist::default()),
            Self::AudioFile => SourceKind::AudioFile(AudioFile::default()),
            Self::Network => SourceKind::Network(NetworkSource::default()),
            Self::Plugin => SourceKind::Plugin {
                plugin: None,
                settings: SettingValues::new(),
            },
            Self::Browser => SourceKind::Browser(BrowserSource::default()),
        }
    }
}

impl SourceKind {
    /// The kind without its settings.
    #[must_use]
    pub const fn tag(&self) -> SourceKindTag {
        match self {
            Self::Display { .. } => SourceKindTag::Display,
            Self::Window { .. } => SourceKindTag::Window,
            Self::VideoDevice { .. } => SourceKindTag::VideoDevice,
            Self::Image { .. } => SourceKindTag::Image,
            Self::Color { .. } => SourceKindTag::Color,
            Self::Text { .. } => SourceKindTag::Text,
            Self::Slideshow(_) => SourceKindTag::Slideshow,
            Self::VideoFile(_) => SourceKindTag::VideoFile,
            Self::ChatWidget(_) => SourceKindTag::ChatWidget,
            Self::AlertWidget(_) => SourceKindTag::AlertWidget,
            Self::MediaPlaylist(_) => SourceKindTag::MediaPlaylist,
            Self::AudioFile(_) => SourceKindTag::AudioFile,
            Self::Network(_) => SourceKindTag::Network,
            Self::Plugin { .. } => SourceKindTag::Plugin,
            Self::Browser(_) => SourceKindTag::Browser,
        }
    }

    /// What the source points at, for the kinds that capture something and
    /// for a plugin.
    #[must_use]
    pub const fn capture_target(&self) -> Option<&CaptureTarget> {
        match self {
            Self::Display { target, .. } | Self::Window { target, .. } => target.as_ref(),
            Self::VideoDevice { device, .. } => device.as_ref(),
            Self::Plugin { plugin, .. } => plugin.as_ref(),
            Self::Image { .. }
            | Self::Color { .. }
            | Self::Text { .. }
            | Self::Slideshow(_)
            | Self::VideoFile(_)
            | Self::ChatWidget(_)
            | Self::AlertWidget(_)
            | Self::MediaPlaylist(_)
            | Self::AudioFile(_)
            | Self::Network(_)
            | Self::Browser(_) => None,
        }
    }

    /// Size the source has without asking an adapter: only a colour
    /// source, a browser source and the chat and alert widgets know their
    /// own size. Captures,
    /// images and text are sized by the adapter that produces their
    /// pixels.
    #[must_use]
    pub const fn intrinsic_size(&self) -> Option<Size> {
        match self {
            Self::Color { size, .. } => Some(*size),
            Self::ChatWidget(widget) => Some(widget.size),
            Self::AlertWidget(widget) => Some(widget.size),
            Self::Browser(browser) => Some(browser.size),
            _ => None,
        }
    }
}

/// A source definition shared by every item that places it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// Identifier, unique among the sources, scenes and items of a
    /// collection.
    pub id: SourceId,
    /// Name shown to the user: trimmed, 1 to 100 characters, no control
    /// characters. Several sources may share a name.
    pub name: String,
    /// Kind and settings.
    pub kind: SourceKind,
    /// The part of the display a display source keeps, or `None` for the
    /// whole display. Only display sources have one (ADR-0196).
    pub region: Option<SourceRegion>,
}

impl Source {
    /// A source of `kind` named `name`. The name is checked when the
    /// source enters a collection.
    #[must_use]
    pub fn new(id: SourceId, name: impl Into<String>, kind: SourceKind) -> Self {
        Self {
            id,
            name: name.into(),
            kind,
            region: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tag_round_trips_through_its_default_kind() {
        let labels: Vec<&str> = SourceKindTag::ALL.iter().map(|tag| tag.label()).collect();
        assert_eq!(
            labels,
            [
                "Display",
                "Window",
                "Video device",
                "Image",
                "Slideshow",
                "Video file",
                "Media playlist",
                "Audio file",
                "Network stream",
                "Color",
                "Text",
                "Browser",
                "Chat widget",
                "Alert widget",
                "Plugin"
            ]
        );
        for tag in SourceKindTag::ALL {
            assert_eq!(tag.default_kind().tag(), tag);
        }
    }

    #[test]
    fn capture_kinds_start_with_no_target() {
        for tag in SourceKindTag::ALL {
            let kind = tag.default_kind();
            assert!(kind.capture_target().is_none());
            assert_eq!(
                tag.captures(),
                matches!(
                    tag,
                    SourceKindTag::Display | SourceKindTag::Window | SourceKindTag::VideoDevice
                )
            );
        }
    }

    #[test]
    fn only_a_colour_knows_its_size() {
        assert_eq!(
            SourceKindTag::Color.default_kind().intrinsic_size(),
            Some(DEFAULT_COLOR_SIZE)
        );
        for tag in [
            SourceKindTag::Display,
            SourceKindTag::Window,
            SourceKindTag::VideoDevice,
            SourceKindTag::Image,
            SourceKindTag::Slideshow,
            SourceKindTag::VideoFile,
            SourceKindTag::MediaPlaylist,
            SourceKindTag::AudioFile,
            SourceKindTag::Text,
        ] {
            assert_eq!(tag.default_kind().intrinsic_size(), None);
        }
    }
}
