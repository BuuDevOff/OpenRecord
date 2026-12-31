//! Small line icons, drawn in the colour of the text around them.
//!
//! The drawings are hand-written 16-unit SVGs compiled into the binary
//! (`assets/icons/`, served by [`crate::assets`]).

use gpui::{prelude::*, radians, svg, Hsla, Svg, Transformation};

use crate::assets::icon_path;
use crate::tokens::px;

/// The icons of the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconName {
    /// An item that is shown.
    Eye,
    /// An item that is hidden.
    EyeOff,
    /// A locked item.
    Lock,
    /// An unlocked item.
    LockOpen,
    /// A collapsed group, pointing right.
    Chevron,
    /// Back along a row, pointing left.
    ChevronBack,
    /// A menu of more actions.
    More,
    /// Start recording: a filled dot.
    Record,
    /// Stop recording or streaming: a filled square.
    Stop,
    /// Pause a recording: two filled bars.
    Pause,
    /// Resume a paused recording: a filled triangle.
    Play,
    /// Go live, or a channel that is live: a dot sending waves.
    Live,
    /// Save the replay buffer: an arrow turning back.
    Replay,
    /// Take a screenshot: a frame's corners around a lens.
    Screenshot,
    /// A microphone.
    Mic,
    /// A muted microphone.
    MicOff,
    /// A source the user listens to.
    Headphones,
    /// An output, or desktop audio.
    Speaker,
    /// A muted output.
    SpeakerOff,
    /// Settings: a gear.
    Settings,
    /// Add an item.
    Plus,
    /// Zoom out: a line.
    Minus,
    /// Place boxes in columns: two boxes joined to a third.
    Tidy,
    /// Close or remove.
    Close,
    /// Done, or a chosen option.
    Check,
    /// A warning: a triangle with an exclamation mark.
    Warning,
    /// Information: an "i" in a circle.
    Info,
    /// Show full screen: corners pointing out.
    Fullscreen,
    /// Leave full screen: corners pointing in.
    ExitFullscreen,
    /// Show or hide the left rail.
    SidebarLeft,
    /// Show or hide the right rail.
    SidebarRight,
    /// The audio mixer: three faders.
    Mixer,
    /// A handle to drag a row or a panel.
    Grip,
    /// The workspace layout: a window split into panels.
    Layout,
    /// Open a panel in its own window: an arrow leaving a frame.
    Detach,
    /// Bring a panel back: an arrow entering a frame.
    Attach,
    /// Search: a magnifying glass.
    Search,
    /// Colours and themes: a painter's palette.
    Palette,
    /// Keyboard shortcuts: a keyboard.
    Keyboard,
    /// An account: a person.
    User,
    /// The encoder: a chip.
    Chip,
    /// A delay: a clock.
    Clock,
    /// Video: a screen on its foot.
    Monitor,
    /// The virtual camera: a video camera.
    Camera,
    /// Plugins: a puzzle piece.
    Puzzle,
    /// Recovery: a lifebuoy.
    Lifebuoy,
    /// Advanced settings: a console.
    Terminal,
    /// Privacy: a shield with a check mark.
    Shield,
    /// Updates: an arrow going down to a line.
    Download,
    /// A favourite: a star.
    Star,
    /// The chat: a speech bubble with two lines.
    Chat,
    /// Send a message: a paper plane.
    Send,
    /// Choose an emoji: a smiling face.
    Smile,
    /// Filters: three lines, each shorter.
    Filter,
    /// Keep a panel open: a drawing pin.
    Pin,
    /// Rules: one way that becomes two.
    Branch,
}

#[cfg(test)]
impl IconName {
    /// Every icon.
    pub const ALL: [Self; 56] = [
        Self::Eye,
        Self::EyeOff,
        Self::Lock,
        Self::LockOpen,
        Self::Chevron,
        Self::ChevronBack,
        Self::More,
        Self::Record,
        Self::Stop,
        Self::Pause,
        Self::Play,
        Self::Live,
        Self::Replay,
        Self::Screenshot,
        Self::Mic,
        Self::MicOff,
        Self::Headphones,
        Self::Speaker,
        Self::SpeakerOff,
        Self::Settings,
        Self::Plus,
        Self::Minus,
        Self::Tidy,
        Self::Close,
        Self::Check,
        Self::Warning,
        Self::Info,
        Self::Fullscreen,
        Self::ExitFullscreen,
        Self::SidebarLeft,
        Self::SidebarRight,
        Self::Mixer,
        Self::Grip,
        Self::Layout,
        Self::Detach,
        Self::Attach,
        Self::Search,
        Self::Palette,
        Self::Keyboard,
        Self::User,
        Self::Chip,
        Self::Clock,
        Self::Monitor,
        Self::Camera,
        Self::Puzzle,
        Self::Lifebuoy,
        Self::Terminal,
        Self::Shield,
        Self::Download,
        Self::Star,
        Self::Chat,
        Self::Send,
        Self::Smile,
        Self::Filter,
        Self::Pin,
        Self::Branch,
    ];

    /// File name of the drawing, without the folder.
    pub const fn file(self) -> &'static str {
        match self {
            Self::Eye => "eye.svg",
            Self::EyeOff => "eye-off.svg",
            Self::Lock => "lock.svg",
            Self::LockOpen => "lock-open.svg",
            Self::Chevron => "chevron.svg",
            Self::ChevronBack => "chevron-back.svg",
            Self::More => "more.svg",
            Self::Record => "record.svg",
            Self::Stop => "stop.svg",
            Self::Pause => "pause.svg",
            Self::Play => "play.svg",
            Self::Live => "live.svg",
            Self::Replay => "replay.svg",
            Self::Screenshot => "screenshot.svg",
            Self::Mic => "mic.svg",
            Self::MicOff => "mic-off.svg",
            Self::Headphones => "headphones.svg",
            Self::Speaker => "speaker.svg",
            Self::SpeakerOff => "speaker-off.svg",
            Self::Settings => "settings.svg",
            Self::Plus => "plus.svg",
            Self::Minus => "minus.svg",
            Self::Tidy => "tidy.svg",
            Self::Close => "close.svg",
            Self::Check => "check.svg",
            Self::Warning => "warning.svg",
            Self::Info => "info.svg",
            Self::Fullscreen => "fullscreen.svg",
            Self::ExitFullscreen => "exit-fullscreen.svg",
            Self::SidebarLeft => "sidebar-left.svg",
            Self::SidebarRight => "sidebar-right.svg",
            Self::Mixer => "mixer.svg",
            Self::Grip => "grip.svg",
            Self::Layout => "layout.svg",
            Self::Detach => "detach.svg",
            Self::Attach => "attach.svg",
            Self::Search => "search.svg",
            Self::Palette => "palette.svg",
            Self::Keyboard => "keyboard.svg",
            Self::User => "user.svg",
            Self::Chip => "chip.svg",
            Self::Clock => "clock.svg",
            Self::Monitor => "monitor.svg",
            Self::Camera => "camera.svg",
            Self::Puzzle => "puzzle.svg",
            Self::Lifebuoy => "lifebuoy.svg",
            Self::Terminal => "terminal.svg",
            Self::Shield => "shield.svg",
            Self::Download => "download.svg",
            Self::Star => "star.svg",
            Self::Chat => "chat.svg",
            Self::Send => "send.svg",
            Self::Smile => "smile.svg",
            Self::Filter => "filter.svg",
            Self::Pin => "pin.svg",
            Self::Branch => "branch.svg",
        }
    }
}

/// `name` drawn `size` px square in `color`.
pub fn icon(name: IconName, size: f32, color: Hsla) -> Svg {
    svg()
        .path(icon_path(name))
        .flex_none()
        .size(px(size))
        .text_color(color)
}

/// The chevron of a group: pointing right while collapsed, down while
/// expanded.
pub fn chevron(expanded: bool, size: f32, color: Hsla) -> Svg {
    let chevron = icon(IconName::Chevron, size, color);
    if expanded {
        chevron.with_transformation(Transformation::rotate(radians(std::f32::consts::FRAC_PI_2)))
    } else {
        chevron
    }
}
