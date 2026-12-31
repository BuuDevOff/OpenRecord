//! The images of the image mask filters the preview draws (ADR-0127).
//!
//! A mask names its image by path. Each path the shown scene's masks use
//! is decoded once, on a helper thread, by the still image loader image
//! sources use, so the preview thread never waits on a file; the preview
//! is woken when it is ready. Until then, and when it cannot be read, the
//! layer is drawn unmasked, as ADR-0127 does for a missing mask file.
//! Masks no longer used are forgotten. Paths are the user's: never
//! logged, and the loader's errors never repeat them.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::task::Waker;

use crossbeam_channel::Receiver;
use openrecord_domain::scene::{LayerEffects, SourceFilter};
use openrecord_media_core::VideoFrame;
use tracing::warn;

use crate::ports::program::StillImageLoader;
use crate::services::card_effects::EffectsNow;

enum Entry {
    Loading(Receiver<Result<VideoFrame, String>>),
    Ready(VideoFrame),
    Failed,
}

/// The mask images of the preview, by path.
pub(super) struct Masks {
    images: Arc<dyn StillImageLoader>,
    waker: Waker,
    /// Whether masks are drawn at all; when not, none is loaded.
    enabled: bool,
    entries: HashMap<String, Entry>,
    /// Grows whenever a mask is loaded or found unreadable.
    generation: u64,
}

impl Masks {
    /// No mask yet; images are decoded by `images`, and `waker` is woken
    /// when one is done. Unless `enabled`, no image is ever loaded.
    pub(super) fn new(images: Arc<dyn StillImageLoader>, waker: Waker, enabled: bool) -> Self {
        Self {
            images,
            waker,
            enabled,
            entries: HashMap::new(),
            generation: 0,
        }
    }

    /// Grows whenever what the masks would draw changes.
    pub(super) fn generation(&self) -> u64 {
        self.generation
    }

    /// Take the masks the helper threads finished.
    pub(super) fn poll(&mut self) {
        for entry in self.entries.values_mut() {
            let Entry::Loading(done) = entry else {
                continue;
            };
            let result = match done.try_recv() {
                Ok(result) => result,
                Err(crossbeam_channel::TryRecvError::Empty) => continue,
                Err(crossbeam_channel::TryRecvError::Disconnected) => {
                    Err("The mask image could not be read.".to_owned())
                }
            };
            *entry = match result {
                Ok(frame) => Entry::Ready(frame),
                Err(error) => {
                    warn!(%error, "a mask image could not be loaded");
                    Entry::Failed
                }
            };
            self.generation += 1;
        }
    }

    /// Load the mask images `effects` use, and the pictures of the effects
    /// among `card`, if not loaded yet, and forget those they no longer
    /// use.
    pub(super) fn want(&mut self, effects: &[LayerEffects], card: &EffectsNow) {
        let effects = if self.enabled { effects } else { &[] };
        let wanted: Vec<&String> = effects
            .iter()
            .flat_map(|effects| &effects.filters)
            .filter_map(|filter| match filter {
                SourceFilter::ImageMask(mask) => mask.file.as_ref(),
                SourceFilter::Plugin(made) => card.picture_of(made),
                _ => None,
            })
            .collect();
        self.entries.retain(|path, _| wanted.contains(&path));
        for path in wanted {
            if !self.entries.contains_key(path) {
                let entry = self.load(PathBuf::from(path));
                self.entries.insert(path.clone(), entry);
            }
        }
    }

    /// Decode the image at `path` on a helper thread.
    fn load(&self, path: PathBuf) -> Entry {
        let (done, result) = crossbeam_channel::bounded(1);
        let images = Arc::clone(&self.images);
        let waker = self.waker.clone();
        let spawned = std::thread::Builder::new()
            .name("openrecord-preview-mask".into())
            .spawn(move || {
                let _ = done.send(images.load_shown(&path));
                waker.wake();
            });
        match spawned {
            Ok(_) => Entry::Loading(result),
            Err(error) => {
                warn!(%error, "could not start loading a mask image");
                Entry::Failed
            }
        }
    }

    /// The loaded masks appended to `sources`, and the index of each by
    /// path.
    pub(super) fn append(&self, sources: &mut Vec<VideoFrame>) -> HashMap<String, usize> {
        let mut indices = HashMap::new();
        for (path, entry) in &self.entries {
            if let Entry::Ready(frame) = entry {
                indices.insert(path.clone(), sources.len());
                sources.push(frame.clone());
            }
        }
        indices
    }
}
