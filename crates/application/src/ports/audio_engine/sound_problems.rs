//! Why the sound of a file is not heard (ADR-0333, proposed).
//!
//! The engine keeps, for each source that plays a file, the problem of
//! the file it last tried ([`SoundTrouble`]), so the scene item that
//! shows the file can say it: a video without a sound track, a format the
//! system has no decoder for, a file that is gone.
//!
//! A decoder refuses a file with a sentence
//! ([`AudioFileDecoder::open`](super::AudioFileDecoder::open)).
//! [`SoundProblem::reason`] is the sentence of each problem and
//! [`SoundProblem::of_reason`] the way back.

use std::fmt;

/// Why the sound of a file is not heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SoundProblem {
    /// The file holds no sound: a silent video.
    NoSound,
    /// The system cannot read the file, or decode its sound.
    Format,
    /// The file is not there.
    Missing,
    /// The file is there and its sound could not be read: access denied,
    /// another program's lock, damaged data.
    Unreadable,
}

/// What a decoder says of a sound it does not know: on Windows, then on
/// the other systems.
const FORMAT: [&str; 2] = [
    "This system has no decoder for the sound of this file.",
    "This computer has no decoder for the sound of this file.",
];

impl SoundProblem {
    /// The sentence a decoder refuses a file with for this problem.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::NoSound => "This file has no sound.",
            Self::Format if cfg!(windows) => FORMAT[0],
            Self::Format => FORMAT[1],
            Self::Missing => "The audio file is missing.",
            Self::Unreadable => "The sound of the file could not be read.",
        }
    }

    /// The problem a decoder's refusal stands for: [`Self::Unreadable`]
    /// for a sentence that names no other.
    #[must_use]
    pub fn of_reason(reason: &str) -> Self {
        /// What a decoder says of a container the system does not know.
        const UNKNOWN_KIND: [&str; 2] = [
            "This system cannot read this kind of file.",
            "This computer cannot read this kind of file.",
        ];
        if UNKNOWN_KIND.contains(&reason) || FORMAT.contains(&reason) {
            return Self::Format;
        }
        [Self::NoSound, Self::Missing]
            .into_iter()
            .find(|problem| problem.reason() == reason)
            .unwrap_or(Self::Unreadable)
    }
}

/// The problem of the file a source last tried to play.
#[derive(Clone, PartialEq, Eq)]
pub struct SoundTrouble {
    /// The file. Never logged.
    pub path: String,
    /// Why it is not heard.
    pub problem: SoundProblem,
}

impl fmt::Debug for SoundTrouble {
    // The path is user data: left out.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SoundTrouble")
            .field("problem", &self.problem)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_says_which_problem_it_is() {
        for problem in [
            SoundProblem::NoSound,
            SoundProblem::Format,
            SoundProblem::Missing,
            SoundProblem::Unreadable,
        ] {
            assert_eq!(SoundProblem::of_reason(problem.reason()), problem);
        }
        for reason in [
            "This system cannot read this kind of file.",
            "This computer cannot read this kind of file.",
            FORMAT[0],
            FORMAT[1],
        ] {
            assert_eq!(SoundProblem::of_reason(reason), SoundProblem::Format);
        }
        assert_eq!(
            SoundProblem::of_reason("The audio file is in use by another program."),
            SoundProblem::Unreadable
        );
    }

    #[test]
    fn a_trouble_never_shows_its_path() {
        let trouble = SoundTrouble {
            path: "/home/me/secret.mp4".to_owned(),
            problem: SoundProblem::NoSound,
        };
        assert!(!format!("{trouble:?}").contains("secret"));
    }
}
