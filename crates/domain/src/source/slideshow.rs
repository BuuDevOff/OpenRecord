//! Slideshow sources (ADR-0165): still images shown one after the other.
//!
//! A slideshow names its images, either as a list of files or as a
//! folder whose image files an adapter lists; the domain never opens
//! either. Which image shows, and how far a fade between two images has
//! gone, is a pure function of the time since the slideshow started
//! ([`Slideshow::at`]), so the preview and the program canvas agree on it
//! for the same clock, and a test needs no clock at all.

use crate::scene::limits::{MAX_FADE_MS, MAX_SLIDE_MS, MIN_SLIDE_MS};

/// The images a slideshow shows.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Slides {
    /// These files, in this order: UTF-8 paths, at most
    /// [`MAX_SLIDES`](crate::scene::limits::MAX_SLIDES) of them. The list
    /// may be empty until the user chooses images.
    Files(Vec<String>),
    /// The image files of this folder (UTF-8 path), in the natural order
    /// of their names, as an adapter lists them when the slideshow starts.
    Folder(String),
}

/// How one image gives way to the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SlideTransition {
    /// The next image replaces the previous one at once.
    Cut,
    /// The next image fades in over the previous one during the last
    /// `ms` milliseconds of the previous one, 1 to
    /// [`MAX_FADE_MS`](crate::scene::limits::MAX_FADE_MS) and at most the
    /// slide duration.
    Fade {
        /// Length of the fade, in milliseconds.
        ms: u32,
    },
}

/// What a slideshow does after its last image.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum SlideshowEnd {
    /// Start again from the first image.
    #[default]
    Loop,
    /// Keep showing the last image.
    Stop,
}

/// Settings of a slideshow source.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Slideshow {
    /// The images.
    pub slides: Slides,
    /// How long each image shows, fade included, in milliseconds:
    /// [`MIN_SLIDE_MS`] to [`MAX_SLIDE_MS`].
    pub slide_ms: u32,
    /// How one image gives way to the next.
    pub transition: SlideTransition,
    /// What happens after the last image.
    pub end: SlideshowEnd,
    /// Whether the images show in a shuffled order, a new one on every
    /// loop.
    pub shuffle: bool,
}

/// Default time each image shows: 5 seconds.
pub const DEFAULT_SLIDE_MS: u32 = 5_000;

/// Default fade between two images: half a second.
pub const DEFAULT_FADE_MS: u32 = 500;

impl Default for Slideshow {
    fn default() -> Self {
        Self {
            slides: Slides::Files(Vec::new()),
            slide_ms: DEFAULT_SLIDE_MS,
            transition: SlideTransition::Fade {
                ms: DEFAULT_FADE_MS,
            },
            end: SlideshowEnd::Loop,
            shuffle: false,
        }
    }
}

/// What a slideshow shows at one moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlideAt {
    /// The image shown, as an index into the listed images.
    pub slide: usize,
    /// The image fading in over it, if a fade is under way.
    pub next: Option<usize>,
    /// How far the fade has gone, 0 (only `slide`) to 1000 (only `next`,
    /// never reached: the next image then shows on its own). 0 when
    /// `next` is `None`.
    pub mix_per_mille: u16,
    /// Whether a slideshow that stops at its end has reached it.
    pub finished: bool,
}

impl Slideshow {
    /// Whether the duration and the fade are within the limits.
    #[must_use]
    pub fn timing_is_valid(&self) -> bool {
        let slide = (MIN_SLIDE_MS..=MAX_SLIDE_MS).contains(&self.slide_ms);
        let fade = match self.transition {
            SlideTransition::Cut => true,
            SlideTransition::Fade { ms } => (1..=MAX_FADE_MS).contains(&ms) && ms <= self.slide_ms,
        };
        slide && fade
    }

    /// What the slideshow shows `elapsed_ms` milliseconds after it
    /// started, among `count` listed images; `None` when there is none.
    ///
    /// Image `i` of the play order shows from `i * slide_ms` for
    /// `slide_ms`; with a fade, the next image fades in during the last
    /// milliseconds of that span. A shuffled slideshow plays a new order
    /// on every loop, drawn from `seed` and the loop's number, and never
    /// shows the same image twice in a row across loops.
    #[must_use]
    pub fn at(&self, count: usize, elapsed_ms: u64, seed: u64) -> Option<SlideAt> {
        if count == 0 {
            return None;
        }
        let span = u64::from(self.slide_ms.max(1));
        let step = elapsed_ms / span;
        let within = elapsed_ms % span;
        let count_u64 = count as u64;
        let order = |cycle: u64, position: usize| -> usize {
            if self.shuffle && count > 1 {
                shuffled(seed, cycle, count)[position]
            } else {
                position
            }
        };
        let (cycle, position) = match self.end {
            SlideshowEnd::Stop if step >= count_u64 => {
                return Some(SlideAt {
                    slide: order(0, count - 1),
                    next: None,
                    mix_per_mille: 0,
                    finished: true,
                });
            }
            SlideshowEnd::Stop => (0, step),
            SlideshowEnd::Loop => (step / count_u64, step % count_u64),
        };
        // Below `count` either way, so it fits.
        let position = usize::try_from(position).unwrap_or(count - 1);
        let slide = order(cycle, position);
        let mut at = SlideAt {
            slide,
            next: None,
            mix_per_mille: 0,
            finished: false,
        };
        let SlideTransition::Fade { ms } = self.transition else {
            return Some(at);
        };
        let fade = u64::from(ms).min(span);
        let fade_from = span - fade;
        if fade == 0 || within < fade_from {
            return Some(at);
        }
        let next = if position + 1 < count {
            Some(order(cycle, position + 1))
        } else if self.end == SlideshowEnd::Loop {
            Some(order(cycle + 1, 0))
        } else {
            None
        };
        if let Some(next) = next.filter(|&next| next != slide) {
            at.next = Some(next);
            // Below 1000, since `within - fade_from < fade`.
            at.mix_per_mille = u16::try_from((within - fade_from) * 1000 / fade).unwrap_or(999);
        }
        Some(at)
    }
}

/// The play order of loop `cycle` of a shuffled slideshow of `count`
/// images: a permutation of `0..count` drawn from `seed` and `cycle`. A
/// loop never starts with the image the previous loop ended with.
pub(crate) fn shuffled(seed: u64, cycle: u64, count: usize) -> Vec<usize> {
    if count == 2 {
        // Two images that never repeat across loops alternate: every loop
        // plays the first loop's order.
        return permutation(seed, 0, count);
    }
    let mut order = permutation(seed, cycle, count);
    // With more than two images, the swap below never moves the last one,
    // so the previous loop's last image is its permutation's last.
    if cycle > 0 && count > 2 {
        let previous_last = permutation(seed, cycle - 1, count)[count - 1];
        if order[0] == previous_last {
            order.swap(0, 1);
        }
    }
    order
}

/// A Fisher-Yates shuffle of `0..count` driven by SplitMix64.
fn permutation(seed: u64, cycle: u64, count: usize) -> Vec<usize> {
    let mut state = seed ^ cycle.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut next = move || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };
    let mut order: Vec<usize> = (0..count).collect();
    for last in (1..count).rev() {
        // The remainder is at most `last`, so it fits.
        let pick = usize::try_from(next() % (last as u64 + 1)).unwrap_or(last);
        order.swap(last, pick);
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(slide_ms: u32, transition: SlideTransition, end: SlideshowEnd) -> Slideshow {
        Slideshow {
            slides: Slides::Files(Vec::new()),
            slide_ms,
            transition,
            end,
            shuffle: false,
        }
    }

    fn slide(at: Option<SlideAt>) -> (usize, Option<usize>, u16, bool) {
        let at = at.expect("a slide");
        (at.slide, at.next, at.mix_per_mille, at.finished)
    }

    #[test]
    fn nothing_shows_without_an_image() {
        assert_eq!(Slideshow::default().at(0, 0, 0), None);
    }

    #[test]
    fn a_cut_changes_the_image_on_each_span() {
        let cut = show(1_000, SlideTransition::Cut, SlideshowEnd::Loop);
        assert_eq!(slide(cut.at(3, 0, 0)), (0, None, 0, false));
        assert_eq!(slide(cut.at(3, 999, 0)), (0, None, 0, false));
        assert_eq!(slide(cut.at(3, 1_000, 0)), (1, None, 0, false));
        assert_eq!(slide(cut.at(3, 2_500, 0)), (2, None, 0, false));
        // The loop starts again.
        assert_eq!(slide(cut.at(3, 3_000, 0)), (0, None, 0, false));
        assert_eq!(slide(cut.at(3, 7_100, 0)), (1, None, 0, false));
    }

    #[test]
    fn a_fade_mixes_in_the_next_image_at_the_end_of_each_span() {
        let fade = show(1_000, SlideTransition::Fade { ms: 200 }, SlideshowEnd::Loop);
        assert_eq!(slide(fade.at(2, 799, 0)), (0, None, 0, false));
        assert_eq!(slide(fade.at(2, 800, 0)), (0, Some(1), 0, false));
        assert_eq!(slide(fade.at(2, 900, 0)), (0, Some(1), 500, false));
        assert_eq!(slide(fade.at(2, 999, 0)), (0, Some(1), 995, false));
        assert_eq!(slide(fade.at(2, 1_000, 0)), (1, None, 0, false));
        // The last image fades into the first when the slideshow loops.
        assert_eq!(slide(fade.at(2, 1_950, 0)), (1, Some(0), 750, false));
    }

    #[test]
    fn a_stopping_slideshow_keeps_its_last_image() {
        let fade = show(1_000, SlideTransition::Fade { ms: 500 }, SlideshowEnd::Stop);
        // No fade out of the last image.
        assert_eq!(slide(fade.at(3, 2_900, 0)), (2, None, 0, false));
        assert_eq!(slide(fade.at(3, 3_000, 0)), (2, None, 0, true));
        assert_eq!(slide(fade.at(3, u64::MAX, 0)), (2, None, 0, true));
    }

    #[test]
    fn one_image_never_fades_into_itself() {
        let fade = show(1_000, SlideTransition::Fade { ms: 500 }, SlideshowEnd::Loop);
        assert_eq!(slide(fade.at(1, 900, 0)), (0, None, 0, false));
        assert_eq!(slide(fade.at(1, 5_900, 0)), (0, None, 0, false));
    }

    #[test]
    fn a_fade_as_long_as_the_span_runs_through_it() {
        let fade = show(
            1_000,
            SlideTransition::Fade { ms: 1_000 },
            SlideshowEnd::Loop,
        );
        assert_eq!(slide(fade.at(2, 0, 0)), (0, Some(1), 0, false));
        assert_eq!(slide(fade.at(2, 250, 0)), (0, Some(1), 250, false));
    }

    #[test]
    fn a_shuffled_loop_shows_every_image_once_per_loop() {
        let mut shuffled = show(1_000, SlideTransition::Cut, SlideshowEnd::Loop);
        shuffled.shuffle = true;
        let count = 7;
        let mut orders = Vec::new();
        for cycle in 0..20_u64 {
            let order: Vec<usize> = (0..count as u64)
                .map(|position| {
                    let at = shuffled.at(count, (cycle * count as u64 + position) * 1_000, 42);
                    at.expect("a slide").slide
                })
                .collect();
            let mut sorted = order.clone();
            sorted.sort_unstable();
            assert_eq!(sorted, (0..count).collect::<Vec<_>>(), "loop {cycle}");
            if let Some(previous) = orders.last() {
                let previous: &Vec<usize> = previous;
                assert_ne!(previous[count - 1], order[0], "repeat across loop {cycle}");
            }
            orders.push(order);
        }
        // Loops are not all the same order, nor all in file order.
        assert!(orders.iter().any(|order| *order != orders[0]));
        assert!(orders
            .iter()
            .any(|order| *order != (0..count).collect::<Vec<_>>()));
        // Same seed, same order: the function is pure.
        assert_eq!(
            shuffled.at(count, 12_345, 42),
            shuffled.at(count, 12_345, 42)
        );
    }

    #[test]
    fn a_shuffled_slideshow_that_stops_ends_on_the_last_of_its_order() {
        let mut shuffled = show(1_000, SlideTransition::Cut, SlideshowEnd::Stop);
        shuffled.shuffle = true;
        let last = shuffled.at(5, 4_500, 9).expect("a slide").slide;
        let after = shuffled.at(5, 60_000, 9).expect("a slide");
        assert_eq!(after.slide, last);
        assert!(after.finished);
    }

    #[test]
    fn timing_limits() {
        let mut show = Slideshow::default();
        assert!(show.timing_is_valid());
        show.slide_ms = MIN_SLIDE_MS - 1;
        assert!(!show.timing_is_valid());
        show.slide_ms = MAX_SLIDE_MS + 1;
        assert!(!show.timing_is_valid());
        show.slide_ms = 1_000;
        show.transition = SlideTransition::Fade { ms: 1_001 };
        assert!(!show.timing_is_valid());
        show.transition = SlideTransition::Fade { ms: 0 };
        assert!(!show.timing_is_valid());
        show.transition = SlideTransition::Cut;
        assert!(show.timing_is_valid());
    }
}
