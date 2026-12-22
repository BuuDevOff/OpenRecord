//! Where what plays goes on when its settings are edited (ADR-0295).
//!
//! A slideshow or a media playlist on air is edited while it plays. An
//! edit that keeps the image or the file shown must not start the show
//! again, so these functions say where the edited settings show the same
//! one: for a playlist its new position ([`MediaPlaylist::place_in`]), for
//! a slideshow the time since its start ([`Slideshow::carried_to`]). When
//! the entry shown was removed, the next one still listed takes its
//! place. They are pure, like the plays they follow.

use super::media_playlist::MediaPlaylist;
use super::slideshow::{shuffled, SlideTransition, Slideshow, SlideshowEnd};

/// The index in `new` of the entry `item` of `old`. Of several equal
/// entries, the one as far among its equals, or their last.
fn kept_entry<T: PartialEq>(old: &[T], new: &[T], item: usize) -> Option<usize> {
    let entry = old.get(item)?;
    let before = old[..item].iter().filter(|other| *other == entry).count();
    new.iter()
        .enumerate()
        .filter(|(_, other)| *other == entry)
        .take(before + 1)
        .last()
        .map(|(index, _)| index)
}

/// Where an edited playlist goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaylistPlace {
    /// The position of the edited play order.
    pub position: u64,
    /// Whether it plays the file that was playing, which so goes on from
    /// where it was; otherwise that file was removed.
    pub same_file: bool,
}

impl MediaPlaylist {
    /// Where `new`, an edit of this playlist, goes on when `position` was
    /// playing: at the same file, or at the next one of this play order
    /// that `new` still lists, or at its start when it lists none.
    #[must_use]
    pub fn place_in(&self, position: u64, new: &Self) -> PlaylistPlace {
        let count = self.files.len() as u64;
        let new_count = new.files.len() as u64;
        let start = PlaylistPlace {
            position: 0,
            same_file: false,
        };
        if count == 0 || new_count == 0 {
            return start;
        }
        // The order goes on past the end, as if it looped.
        let endless = Self {
            looping: true,
            ..self.clone()
        };
        (0..count)
            .find_map(|step| {
                let at = position.saturating_add(step);
                let kept = kept_entry(&self.files, &new.files, endless.item_at(at)?)?;
                let pass = if new.looping { at / count } else { 0 };
                let first = pass.saturating_mul(new_count);
                (first..first.saturating_add(new_count))
                    .find(|&position| new.item_at(position) == Some(kept))
                    .map(|position| PlaylistPlace {
                        position,
                        same_file: step == 0,
                    })
            })
            .unwrap_or(start)
    }
}

impl Slideshow {
    /// How long before the end of an image's time its fade starts, and
    /// the time it starts at, in milliseconds.
    fn fade_span(&self) -> (u64, u64) {
        let span = u64::from(self.slide_ms.max(1));
        let fade = match self.transition {
            SlideTransition::Cut => 0,
            SlideTransition::Fade { ms } => u64::from(ms).min(span),
        };
        (fade, span - fade)
    }

    /// The time since its start at which `new`, an edit of this
    /// slideshow, shows what this one shows `elapsed_ms` after its own,
    /// `images` being the images listed before and after the edit; `None`
    /// when `new` lists none of the former images.
    ///
    /// The image shown keeps the time it has been shown, or gives way at
    /// once when that is already longer than `new` gives it; a fade under
    /// way goes on from where it is. When the image was removed, the next
    /// one still listed starts, or the one before it after the last.
    #[must_use]
    pub fn carried_to<T: PartialEq>(
        &self,
        elapsed_ms: u64,
        new: &Self,
        (old, now): (&[T], &[T]),
        seed: u64,
    ) -> Option<u64> {
        let count = old.len() as u64;
        let at = self.at(old.len(), elapsed_ms, seed)?;
        let span = u64::from(self.slide_ms.max(1));
        let step = match self.end {
            SlideshowEnd::Loop => elapsed_ms / span,
            SlideshowEnd::Stop => (elapsed_ms / span).min(count - 1),
        };
        let (fade, fade_from) = self.fade_span();
        let (new_fade, new_fade_from) = new.fade_span();
        if let Some(slide) = kept_entry(old, now, at.slide) {
            let shown = elapsed_ms - step * span;
            let within = if at.finished || shown < fade_from || fade == 0 {
                shown.min(new_fade_from)
            } else {
                new_fade_from + new_fade * (shown - fade_from) / fade
            };
            return new.start_of(step / count, slide, now.len(), seed, self.end, within);
        }
        let shown_at = |step: u64| self.at(old.len(), step.checked_mul(span)?, seed);
        let later = (1..count).filter_map(|by| Some((step.checked_add(by)?, 0)));
        let earlier = (1..count).filter_map(|by| Some((step.checked_sub(by)?, new_fade_from)));
        later.chain(earlier).find_map(|(step, within)| {
            let slide = kept_entry(old, now, shown_at(step)?.slide)?;
            new.start_of(step / count, slide, now.len(), seed, self.end, within)
        })
    }

    /// `within` after the start of `slide` in loop `cycle` of `count`
    /// images; the first loop when either this slideshow or the one
    /// before it, which ended as `former`, does not loop.
    fn start_of(
        &self,
        cycle: u64,
        slide: usize,
        count: usize,
        seed: u64,
        former: SlideshowEnd,
        within: u64,
    ) -> Option<u64> {
        let loops = self.end == SlideshowEnd::Loop && former == SlideshowEnd::Loop;
        let cycle = if loops { cycle } else { 0 };
        let position = if self.shuffle && count > 1 {
            shuffled(seed, cycle, count)
                .iter()
                .position(|&shown| shown == slide)?
        } else {
            slide
        };
        (cycle * count as u64 + position as u64)
            .checked_mul(u64::from(self.slide_ms.max(1)))?
            .checked_add(within)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::PlaylistOrder;

    fn list(files: &[&str]) -> MediaPlaylist {
        MediaPlaylist {
            files: files.iter().map(|&file| file.to_owned()).collect(),
            ..MediaPlaylist::default()
        }
    }

    fn place(position: u64, same_file: bool) -> PlaylistPlace {
        PlaylistPlace {
            position,
            same_file,
        }
    }

    #[test]
    fn an_edited_playlist_goes_on_at_the_file_playing() {
        let old = list(&["a", "b", "c"]);
        // Position 4 is `b` in the second pass.
        assert_eq!(
            old.place_in(4, &list(&["a", "b", "c", "d"])),
            place(5, true)
        );
        assert_eq!(old.place_in(4, &list(&["b", "a", "c"])), place(3, true));
        let once = MediaPlaylist {
            looping: false,
            ..old.clone()
        };
        assert_eq!(old.place_in(4, &once), place(1, true));
        let shuffled = MediaPlaylist {
            order: PlaylistOrder::Shuffled { seed: 7 },
            ..old.clone()
        };
        let there = old.place_in(4, &shuffled);
        assert!(there.same_file && (3..6).contains(&there.position));
        assert_eq!(shuffled.item_at(there.position), Some(1));
        assert_eq!(shuffled.place_in(there.position, &old), place(4, true));
    }

    #[test]
    fn a_removed_file_gives_way_to_the_next_one_still_listed() {
        let old = list(&["a", "b", "c", "d"]);
        assert_eq!(old.place_in(1, &list(&["a", "c", "d"])), place(1, false));
        assert_eq!(old.place_in(1, &list(&["a", "d"])), place(1, false));
        // After the last file, the first one, of the next pass.
        assert_eq!(old.place_in(3, &list(&["a", "b", "c"])), place(3, false));
        assert_eq!(old.place_in(2, &list(&["x", "y"])), place(0, false));
        assert_eq!(old.place_in(2, &list(&[])), place(0, false));
        assert_eq!(list(&[]).place_in(0, &old), place(0, false));
    }

    #[test]
    fn a_file_listed_twice_keeps_its_own_entry() {
        let old = list(&["a", "b", "a"]);
        assert_eq!(
            old.place_in(2, &list(&["a", "b", "a", "c"])),
            place(2, true)
        );
        assert_eq!(old.place_in(2, &list(&["b", "a"])), place(1, true));
    }

    fn show(slide_ms: u32, fade_ms: u32) -> Slideshow {
        Slideshow {
            slide_ms,
            transition: match fade_ms {
                0 => SlideTransition::Cut,
                ms => SlideTransition::Fade { ms },
            },
            ..Slideshow::default()
        }
    }

    const FOUR: [&str; 4] = ["a", "b", "c", "d"];

    #[test]
    fn an_edited_slideshow_keeps_its_image_and_the_time_it_was_shown() {
        let old = show(1_000, 0);
        // 300 ms into `b` of the second loop.
        let elapsed = 5_300;
        let slower = show(4_000, 500);
        let there = old.carried_to(elapsed, &slower, (&FOUR, &FOUR), 9).unwrap();
        assert_eq!(there, 5 * 4_000 + 300);
        assert_eq!(slower.at(4, there, 9).unwrap().slide, 1);
        // Shown for longer than the new time: the next one comes at once.
        let faster = show(200, 0);
        let there = old.carried_to(elapsed, &faster, (&FOUR, &FOUR), 9).unwrap();
        assert_eq!(faster.at(4, there, 9).unwrap().slide, 2);
    }

    #[test]
    fn a_fade_under_way_goes_on_from_where_it_is() {
        let old = show(1_000, 400);
        let new = show(3_000, 1_000);
        let there = old.carried_to(1_800, &new, (&FOUR, &FOUR), 0).unwrap();
        let (before, after) = (old.at(4, 1_800, 0).unwrap(), new.at(4, there, 0).unwrap());
        assert_eq!(before.mix_per_mille, 500);
        assert_eq!(before, after);
    }

    #[test]
    fn shuffling_or_reordering_keeps_the_image_shown() {
        let old = show(1_000, 0);
        let shuffled = Slideshow {
            shuffle: true,
            ..old.clone()
        };
        for elapsed in (100..8_000).step_by(1_000) {
            let slide = old.at(4, elapsed, 5).unwrap().slide;
            let there = old
                .carried_to(elapsed, &shuffled, (&FOUR, &FOUR), 5)
                .unwrap();
            assert_eq!(shuffled.at(4, there, 5).unwrap().slide, slide);
        }
        let there = old
            .carried_to(1_100, &old, (&FOUR, &["b", "d", "a"]), 5)
            .unwrap();
        assert_eq!(there, 100);
    }

    #[test]
    fn a_removed_image_gives_way_to_the_next_one_still_listed() {
        let old = show(1_000, 0);
        let there = old.carried_to(1_700, &old, (&FOUR, &["a", "d"]), 0);
        assert_eq!(there, Some(1_000));
        assert_eq!(old.carried_to(1_700, &old, (&FOUR, &["x"]), 0), None);
        // After the last image of a slideshow that stops, the one before.
        let stops = Slideshow {
            end: SlideshowEnd::Stop,
            ..old
        };
        let there = stops
            .carried_to(90_000, &stops, (&FOUR, &["a", "b"]), 0)
            .unwrap();
        assert_eq!(stops.at(2, there, 0).unwrap().slide, 1);
    }

    #[test]
    fn a_slideshow_that_stopped_goes_on_with_what_is_added() {
        let stops = Slideshow {
            end: SlideshowEnd::Stop,
            ..show(1_000, 0)
        };
        let there = stops
            .carried_to(90_000, &stops, (&["a", "b"], &["a", "b", "c"]), 0)
            .unwrap();
        assert_eq!(stops.at(3, there, 0).unwrap().slide, 2);
        let there = stops
            .carried_to(90_000, &show(1_000, 0), (&["a", "b"], &["a", "b"]), 0)
            .unwrap();
        assert_eq!(show(1_000, 0).at(2, there, 0).unwrap().slide, 0);
    }
}
