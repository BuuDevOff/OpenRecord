//! A slideshow edited while it plays (ADR-0295): the image shown stays
//! and keeps its time, and the images decoded stay decoded.

use std::collections::HashMap;
use std::path::PathBuf;

use openrecord_domain::source::{Slides, Slideshow};
use openrecord_media_core::Timestamp;

use super::{elapsed_ms, Files, Player};

impl Player {
    /// Follow `new` settings in place, at clock time `now`. `false` when
    /// they list none of the images there were, or when none could be
    /// shown: the slideshow must open again.
    pub(in super::super) fn follow(&mut self, new: &Slideshow, now: Timestamp) -> bool {
        let same_folder = matches!(new.slides, Slides::Folder(_)) && new.slides == self.show.slides;
        let old = match &self.files {
            // The folder is still being listed: nothing shows yet.
            Files::Listing(_) if same_folder => {
                self.show = new.clone();
                return true;
            }
            Files::Listed(files) if self.problem().is_none() => files,
            _ => return false,
        };
        let listed: Vec<PathBuf> = match &new.slides {
            Slides::Folder(_) if same_folder => old.clone(),
            Slides::Files(files) if matches!(self.show.slides, Slides::Files(_)) => {
                files.iter().map(PathBuf::from).collect()
            }
            _ => return false,
        };
        let shown_for = elapsed_ms(self.started, now);
        let carried = self
            .show
            .carried_to(shown_for, new, (old, &listed), self.seed);
        let Some(started) = carried.and_then(|carried| before(now, carried)) else {
            return false;
        };
        if listed != *old {
            self.keep_images_of(&listed);
            self.files = Files::Listed(listed);
        }
        self.started = started;
        self.show = new.clone();
        self.showing = None;
        true
    }

    /// Keep what was decoded, or could not be, for the images `listed`
    /// still names, under their new places.
    fn keep_images_of(&mut self, listed: &[PathBuf]) {
        let Files::Listed(old) = &self.files else {
            return;
        };
        let place = |index: usize| {
            let path = old.get(index)?;
            listed.iter().position(|other| other == path)
        };
        self.decoded = moved(std::mem::take(&mut self.decoded), &place);
        // Why they failed names their former place: they are tried again.
        self.failed.clear();
        self.decoding = self.decoding.take().and_then(|mut decoding| {
            decoding.index = place(decoding.index)?;
            Some(decoding)
        });
    }
}

fn moved<T>(
    entries: HashMap<usize, T>,
    place: &dyn Fn(usize) -> Option<usize>,
) -> HashMap<usize, T> {
    entries
        .into_iter()
        .filter_map(|(index, entry)| Some((place(index)?, entry)))
        .collect()
}

/// The time `ms` milliseconds before `now`.
fn before(now: Timestamp, ms: u64) -> Option<Timestamp> {
    let nanos = i64::try_from(ms).ok()?.checked_mul(1_000_000)?;
    Some(Timestamp::from_nanos(
        now.as_nanos().ok()?.checked_sub(nanos)?,
    ))
}
