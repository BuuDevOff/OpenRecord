//! What the outputs are made with (`TASK.md` 11.7, ADR-0345): the graphics
//! card that composes and encodes them, and how many threads a software
//! encoder may use. Both are automatic until the user chooses.

use std::num::NonZeroU8;

use crate::ports::graphics_cards::GraphicsCardId;

/// The most threads a software encoder is given.
pub const MAX_SOFTWARE_THREADS: u8 = 64;

/// The choices of Settings > Advanced about the graphics card and the
/// threads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProcessingPreferences {
    /// The graphics card that composes and encodes; `None` for the first
    /// whose encoder is used.
    pub graphics_card: Option<GraphicsCardId>,
    /// How many threads a software encoder may use; `None` as many as the
    /// encoder chooses.
    pub software_threads: Option<NonZeroU8>,
}

impl ProcessingPreferences {
    /// Whether these can be kept.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.graphics_card.is_none_or(GraphicsCardId::is_valid)
            && self
                .software_threads
                .is_none_or(|threads| threads.get() <= MAX_SOFTWARE_THREADS)
    }

    /// The threads to give a software encoder on a computer that runs
    /// `processors` at once: never more than that, whatever another
    /// computer had when the choice was made.
    #[must_use]
    pub fn threads_on(&self, processors: usize) -> Option<NonZeroU8> {
        let most = u8::try_from(processors).unwrap_or(u8::MAX);
        let most = NonZeroU8::new(most).unwrap_or(NonZeroU8::MIN);
        self.software_threads.map(|chosen| chosen.min(most))
    }
}

/// The thread counts to offer on a computer that runs `processors` at
/// once: the powers of two up to it, then all of them.
#[must_use]
pub fn thread_choices(processors: usize) -> Vec<NonZeroU8> {
    let most = u8::try_from(processors)
        .unwrap_or(u8::MAX)
        .clamp(1, MAX_SOFTWARE_THREADS);
    let mut choices: Vec<NonZeroU8> =
        std::iter::successors(Some(1_u8), |count| count.checked_mul(2))
            .take_while(|count| *count < most)
            .chain([most])
            .filter_map(NonZeroU8::new)
            .collect();
    choices.dedup();
    choices
}

#[cfg(test)]
mod tests {
    use super::*;

    fn threads(count: u8) -> ProcessingPreferences {
        ProcessingPreferences {
            graphics_card: None,
            software_threads: NonZeroU8::new(count),
        }
    }

    #[test]
    fn the_choices_go_up_to_the_processors_there_are() {
        let counts = |processors| -> Vec<u8> {
            thread_choices(processors)
                .into_iter()
                .map(NonZeroU8::get)
                .collect()
        };
        assert_eq!(counts(0), [1]);
        assert_eq!(counts(1), [1]);
        assert_eq!(counts(4), [1, 2, 4]);
        assert_eq!(counts(12), [1, 2, 4, 8, 12]);
        assert_eq!(counts(256), [1, 2, 4, 8, 16, 32, 64]);
        for processors in [1, 6, 24, 4096] {
            for choice in thread_choices(processors) {
                assert!(threads(choice.get()).is_valid());
            }
        }
    }

    #[test]
    fn a_choice_is_held_within_the_computer_it_runs_on() {
        assert_eq!(threads(16).threads_on(8).map(NonZeroU8::get), Some(8));
        assert_eq!(threads(4).threads_on(8).map(NonZeroU8::get), Some(4));
        assert_eq!(threads(4).threads_on(0).map(NonZeroU8::get), Some(1));
        assert_eq!(ProcessingPreferences::default().threads_on(8), None);
        assert!(!threads(65).is_valid());
        let card = ProcessingPreferences {
            graphics_card: Some(GraphicsCardId {
                vendor_id: 1,
                device_id: 2,
                copy: 16,
            }),
            software_threads: None,
        };
        assert!(!card.is_valid());
    }
}
