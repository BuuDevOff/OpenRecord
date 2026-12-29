//! Virtual camera port: exposes the program output as a webcam other
//! applications can open.
//!
//! The platform mechanisms differ (Media Foundation virtual cameras on
//! Windows 11, Camera Extensions on macOS, v4l2loopback on Linux) and some
//! need a component installed with administrator rights. The port reports
//! that honestly through [`VirtualCameraStatus`] instead of failing late,
//! and [`VirtualCameraSetup`] installs and removes that component where
//! the app can do it itself (ADR-0033).

use std::fmt;

use openrecord_media_core::FrameRate;
/// The frames a camera is given, for those who implement the port.
pub use openrecord_media_core::VideoFrame;
use thiserror::Error;

use crate::errors::ApplicationError;

/// Whether the virtual camera can run here, and whether it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VirtualCameraStatus {
    /// This platform or OS version has no supported mechanism.
    Unsupported {
        /// Why, in one sentence for the user.
        reason: String,
    },
    /// Supported, but a component must be installed first, or this
    /// account added to it.
    NotInstalled {
        /// What is missing, in one sentence for the user.
        reason: String,
    },
    /// Ready to start.
    Ready,
    /// Running: other applications can open the camera.
    Running,
}

/// The name other applications show for the camera, validated: trimmed,
/// 1 to [`CameraName::MAX_CHARS`] characters, no control characters and
/// no bidirectional formatting characters (which could make the name read
/// differently from what it is). Windows appends "Windows Virtual Camera"
/// to it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CameraName(String);

/// Why a camera name was refused, in plain words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum CameraNameError {
    /// Nothing but spaces.
    #[error("Enter a name.")]
    Empty,
    /// Longer than [`CameraName::MAX_CHARS`] characters.
    #[error("Use at most 64 characters.")]
    TooLong,
    /// A control or bidirectional formatting character.
    #[error("Remove control characters.")]
    ControlCharacters,
}

impl CameraName {
    /// Longest name, in characters.
    pub const MAX_CHARS: usize = 64;
    /// The name used until the user picks one.
    pub const DEFAULT: &'static str = "Open Record";

    /// `text` trimmed, if it is a valid name.
    pub fn parse(text: &str) -> Result<Self, CameraNameError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(CameraNameError::Empty);
        }
        if text.chars().count() > Self::MAX_CHARS {
            return Err(CameraNameError::TooLong);
        }
        if text
            .chars()
            .any(|ch| ch.is_control() || is_bidi_control(ch))
        {
            return Err(CameraNameError::ControlCharacters);
        }
        Ok(Self(text.to_owned()))
    }

    /// The name as typed, trimmed.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for CameraName {
    fn default() -> Self {
        Self(Self::DEFAULT.to_owned())
    }
}

impl fmt::Display for CameraName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Characters that reorder the text around them.
fn is_bidi_control(ch: char) -> bool {
    matches!(
        ch,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

/// The picture an application watching the camera streams: the size and
/// rate program frames are composed at for it (ADR-0180).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CameraFeedFormat {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Frames per second.
    pub frame_rate: FrameRate,
}

impl CameraFeedFormat {
    /// 1920 × 1080 at 30 frames per second: the camera's default type.
    pub const DEFAULT: Self = Self {
        width: 1920,
        height: 1080,
        frame_rate: FrameRate::FPS_30,
    };
}

/// The virtual camera.
pub trait VirtualCameraPort: Send + Sync {
    /// Current status.
    fn status(&self) -> VirtualCameraStatus;

    /// Start publishing frames under `name`. The name is given to the
    /// camera when it is created: starting a camera that already runs does
    /// nothing, so a new name needs a stop and a start.
    fn start(&self, name: &CameraName) -> Result<(), ApplicationError>;

    /// Stop publishing. Stopping a stopped camera is not an error. Where
    /// the system keeps cameras, this one stays in its list, with a picture
    /// that stands for the program.
    fn stop(&self) -> Result<(), ApplicationError>;

    /// Put the camera `name` in the system's list without starting it, so
    /// that applications opened before it starts know it already: they see
    /// a picture that stands for the program. Whether it is listed. Nothing
    /// is done where the camera cannot start. By default a camera is listed
    /// only while it runs.
    fn list(&self, _name: &CameraName) -> Result<bool, ApplicationError> {
        Ok(false)
    }

    /// Stop publishing and take every camera Open Record made out of the
    /// system's list. Whether there was one. By default a camera is listed
    /// only while it runs.
    fn forget(&self) -> Result<bool, ApplicationError> {
        self.stop()?;
        Ok(false)
    }

    /// Publish one program frame. Frames sent while stopped are dropped.
    fn push_frame(&self, frame: &VideoFrame) -> Result<(), ApplicationError>;

    /// The size and rate program frames are wanted at now: those of the
    /// application watching the camera, or `None` while none watches (or
    /// the camera is stopped), so that nothing is composed for it. Cheap
    /// and never waits for a `start` or `stop`. By default
    /// [`CameraFeedFormat::DEFAULT`] while the camera runs.
    fn feed_format(&self) -> Option<CameraFeedFormat> {
        (self.status() == VirtualCameraStatus::Running).then_some(CameraFeedFormat::DEFAULT)
    }

    /// Why an application watching the running camera gets no program
    /// picture now, in one sentence for the user; `None` while it does, or
    /// while nobody watches. Cheap and never waits. `None` by default: a
    /// camera alone does not compose the program.
    fn problem(&self) -> Option<String> {
        None
    }
}

/// Whether the app can install the camera component here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupAvailability {
    /// Installing and removing are possible; the operating system asks
    /// for permission.
    Available,
    /// This build of Open Record has no camera component next to it.
    ComponentMissing,
    /// Nothing the app can install here.
    NotApplicable {
        /// Why, in one sentence for the user.
        reason: String,
    },
}

/// Why installing or removing the camera component did not happen.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SetupError {
    /// The user said no to the operating system's permission prompt.
    #[error("Windows did not get permission, so nothing changed.")]
    Declined,
    /// This build has no camera component next to it.
    #[error("This build of Open Record has no camera component.")]
    ComponentMissing,
    /// An application still uses the camera component's file.
    #[error("An app is using the camera. Close camera apps and try again.")]
    InUse,
    /// Anything else, in one sentence for the user.
    #[error("{0}")]
    Failed(String),
}

/// Installs and removes the camera component. Both calls block until the
/// operating system's permission prompt is answered and the work is done:
/// call them from a background executor, never from the UI thread.
pub trait VirtualCameraSetup: Send + Sync {
    /// Whether installing is possible. No side effect.
    fn availability(&self) -> SetupAvailability;

    /// Install the component, or add this account to it.
    fn install(&self) -> Result<(), SetupError>;

    /// Remove the component.
    fn uninstall(&self) -> Result<(), SetupError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_trimmed_and_kept_as_typed() {
        let name = CameraName::parse("  Studio cam  ").unwrap();
        assert_eq!(name.as_str(), "Studio cam");
        assert_eq!(CameraName::default().as_str(), "Open Record");
        assert_eq!(
            CameraName::parse(CameraName::DEFAULT).unwrap(),
            CameraName::default()
        );
        // Emoji sequences keep their joiners.
        assert!(CameraName::parse("cam 👨\u{200D}👩\u{200D}👧").is_ok());
    }

    #[test]
    fn a_name_has_one_to_sixty_four_characters() {
        assert_eq!(CameraName::parse(""), Err(CameraNameError::Empty));
        assert_eq!(CameraName::parse(" \t "), Err(CameraNameError::Empty));
        let longest = "é".repeat(CameraName::MAX_CHARS);
        assert_eq!(CameraName::parse(&longest).unwrap().as_str(), longest);
        assert_eq!(
            CameraName::parse(&format!("{longest}a")),
            Err(CameraNameError::TooLong)
        );
    }

    #[test]
    fn a_name_has_no_control_or_bidi_characters() {
        for bad in [
            "a\u{0007}b",
            "tab\tbed",
            "line\nbreak",
            "evil\u{202E}gpj",
            "x\u{2066}y",
        ] {
            assert_eq!(
                CameraName::parse(bad),
                Err(CameraNameError::ControlCharacters),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn refusals_are_plain_sentences() {
        for error in [
            CameraNameError::Empty,
            CameraNameError::TooLong,
            CameraNameError::ControlCharacters,
        ] {
            let text = error.to_string();
            assert!(text.ends_with('.') && text.starts_with(char::is_uppercase));
        }
        assert!(CameraNameError::TooLong
            .to_string()
            .contains(&CameraName::MAX_CHARS.to_string()));
        for error in [
            SetupError::Declined,
            SetupError::ComponentMissing,
            SetupError::InUse,
        ] {
            let text = error.to_string();
            assert!(text.ends_with('.') && !text.contains("ps1"), "{text}");
        }
    }
}
