//! A canvas that shows one picture whatever is on air: a scene, a group or a
//! source alone, for the recordings of sources (ADR-0465).
//!
//! The picture is made of the live collection, so an edit of the source or
//! of its filters shows in it, and the sources keep their identifiers. It is
//! made again only when the collection changed. Identifiers are per
//! collection (ADR-0129): the picture is of the collection that was open when
//! it was made, and shows nothing once another one is open.

use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SceneId;
use openrecord_domain::scene::SceneCollection;
use openrecord_domain::source_recording::SourceTarget;

use super::lock;
use super::program::{FollowedProgram, Shot};
use crate::services::scene::playback::PlayClock;
use crate::services::scene::SceneService;
use crate::services::scene_sources::stage::Layout;
use crate::services::studio::{CollectionOnAir, StudioService};

/// The scene that shows a picture, and its collection.
type Picture = Option<(SceneId, Arc<SceneCollection>)>;

/// What a canvas that follows no Program shows.
pub(super) struct FixedPicture {
    scenes: Arc<SceneService>,
    target: SourceTarget,
    /// The size its items are placed on.
    stage: Size,
    /// The scene service's `opened` the target is of.
    opened: u64,
    /// The picture last made, with the collection it was made of.
    made: Mutex<Option<(Arc<SceneCollection>, Picture)>>,
}

impl fmt::Debug for FixedPicture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FixedPicture")
            .field("target", &self.target)
            .finish_non_exhaustive()
    }
}

impl FixedPicture {
    /// The picture as the live collection is now, and what the canvas draws it
    /// from.
    pub(super) fn now(&self) -> (Picture, CollectionOnAir) {
        let (_, live, opened) = self.scenes.on_air();
        let nothing = |scenes| {
            (
                None,
                CollectionOnAir {
                    scenes,
                    opened,
                    clock: at_rest(),
                    copy: 0,
                },
            )
        };
        if opened != self.opened {
            return nothing(live);
        }
        let mut made = lock(&self.made);
        let picture = match made.as_ref() {
            Some((of, picture)) if Arc::ptr_eq(of, &live) => picture.clone(),
            _ => {
                let picture = self
                    .target
                    .picture(&live, self.stage)
                    .map(|(scene, alone)| (scene, Arc::new(alone)));
                *made = Some((Arc::clone(&live), picture.clone()));
                picture
            }
        };
        match picture {
            Some((scene, alone)) => {
                let scenes = Arc::clone(&alone);
                let on_air = CollectionOnAir {
                    scenes,
                    opened,
                    clock: at_rest(),
                    copy: 0,
                };
                (Some((scene, alone)), on_air)
            }
            None => nothing(live),
        }
    }

    /// What a frame shows.
    pub(super) fn on_air(&self) -> (Shot, CollectionOnAir) {
        let (picture, on_air) = self.now();
        (Shot::of(picture.map(|(scene, _)| scene)), on_air)
    }
}

/// A clock on which no timeline plays: the items of a picture recorded alone
/// stay at their own places, whatever plays on air (ADR-0463).
fn at_rest() -> PlayClock {
    PlayClock::new(Instant::now(), Vec::new(), Arc::default())
}

impl FollowedProgram {
    /// `target` of the collection of `scenes` open now, alone, on a canvas of
    /// `size`, whatever is on air: it has no transition and no stinger. A
    /// canvas target shows nothing: its Program is followed instead.
    #[must_use]
    pub fn fixed(scenes: Arc<SceneService>, target: SourceTarget, size: Size) -> Self {
        let opened = scenes.opened();
        let picture = FixedPicture {
            scenes: Arc::clone(&scenes),
            target,
            stage: Layout::of_stage(size).size,
            opened,
            made: Mutex::new(None),
        };
        Self::new(
            Arc::new(StudioService::new(scenes)),
            openrecord_domain::studio::StudioCanvas::of_shape(size),
        )
        .showing(Arc::new(picture))
    }
}
