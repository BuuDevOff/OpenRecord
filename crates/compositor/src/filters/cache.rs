//! Filtered copies kept from one call to the next (ADR-0198).
//!
//! The program preview filters its layers on every frame it draws, but a
//! still image, a mask or a capture between two of its frames hands the
//! preview the same CPU frame again: the same shared pixel buffer. A
//! filter chain is a pure function of its source's pixels, its own
//! parameters and the pixels of its mask images, so the copy filtered
//! from the same buffers by the same chain is the copy filtering would
//! give again. [`FilterCache`] keeps, for each chain it ran, the frames it
//! read and the copy it made, and returns that copy (stamped with the
//! source's timestamp) when the same chain meets the same buffers.
//!
//! The same buffer is told by its address: an entry holds a clone of the
//! frames it read, so their buffers cannot be freed and their addresses
//! reused while it lives, and a shared buffer is never written. An entry
//! lives until [`KEPT_CALLS`] calls have passed without it.
//!
//! When a chain meets a new source, the copy of the same chain that has
//! gone unused longest gives its buffer to the new copy, if nothing else
//! (a renderer still drawing it) holds that buffer and the source it was
//! made from is not among the call's sources (a still image the other
//! scene of a transition, or a later layer, still shows). The buffer is
//! written only if its size fits.
//!
//! Textures of the graphics card filtered elsewhere are kept the same way: a
//! window that stands still beside a camera is filtered once. A texture is
//! told by its shared handle, and goes back to its pool only when the last
//! clone drops (ADR-0017). As pools are small, an entry whose textures are
//! not among a call's sources goes before that call filters anything.

use std::fmt;
use std::sync::Arc;

use openrecord_application::ports::compositor::{CompositorError, LayerFilter, Scene};
use openrecord_media_core::VideoFrame;

use super::layer::{apply_chain, filter_scene_chains};

/// Calls an entry outlives its last use: a transition filters both of its
/// scenes on every frame, one call each.
const KEPT_CALLS: u64 = 2;

/// Filtered copies of the last calls' sources (see the module).
#[derive(Default)]
pub(crate) struct FilterCache {
    /// Calls so far.
    call: u64,
    entries: Vec<Entry>,
}

/// One chain run on one source.
struct Entry {
    /// The source the chain read, held so that its buffer stays alive.
    source: VideoFrame,
    /// The image of each image mask of the chain, in order, held likewise.
    masks: Vec<VideoFrame>,
    chain: Vec<LayerFilter>,
    /// The filtered copy.
    output: VideoFrame,
    /// The call that last returned or made it.
    used: u64,
}

impl fmt::Debug for FilterCache {
    // Frames would print their pixels: counts only.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FilterCache")
            .field("call", &self.call)
            .field("entries", &self.entries.len())
            .finish()
    }
}

impl FilterCache {
    /// [`super::filter_scene`], returning the copies kept from the last
    /// calls where the same chains meet the same buffers.
    pub(crate) fn filter_scene(
        &mut self,
        scene: &Scene,
        filters: &[Vec<LayerFilter>],
        sources: &[VideoFrame],
    ) -> Result<(Scene, Vec<VideoFrame>), CompositorError> {
        self.filter_scene_with(scene, filters, sources, |_, _, _| Ok(None))
    }

    /// [`filter_scene`](Self::filter_scene), `elsewhere` filtering the
    /// sources that are not on the CPU: given a chain, a layer's source and
    /// the sources of the call, it returns the filtered frame, or `None`
    /// to have the chain run here. It is asked on every call for a CPU
    /// source, and for a texture or a chain with an effect unless its
    /// filtered copy is kept.
    pub(crate) fn filter_scene_with(
        &mut self,
        scene: &Scene,
        filters: &[Vec<LayerFilter>],
        sources: &[VideoFrame],
        mut elsewhere: impl FnMut(
            &[LayerFilter],
            &VideoFrame,
            &[VideoFrame],
        ) -> Result<Option<VideoFrame>, CompositorError>,
    ) -> Result<(Scene, Vec<VideoFrame>), CompositorError> {
        self.call += 1;
        self.entries.retain(|entry| {
            // A picture of another moment is never asked for again.
            entry.textures_among(sources)
                && (entry.chain.iter().all(timeless) || filters.contains(&entry.chain))
        });
        let mut all = sources.to_vec();
        let filtered = filter_scene_chains(scene, filters, &mut all, |chain, source, originals| {
            // The rest is kept by `Self::chain`, whose buffers serve again.
            let texture = matches!(source, VideoFrame::Gpu { .. }) || has_effect(chain);
            let masks = masks_of(chain, originals).filter(|_| texture);
            if let Some(kept) = masks
                .as_ref()
                .and_then(|masks| self.kept(chain, source, masks))
            {
                return Ok(kept);
            }
            match elsewhere(chain, source, originals)? {
                Some(frame) => {
                    if let Some(masks) = masks {
                        self.keep(chain, source, masks, &frame);
                    }
                    Ok(frame)
                }
                None => self.chain(chain, source, originals),
            }
        });
        let call = self.call;
        self.entries.retain(|entry| call - entry.used < KEPT_CALLS);
        Ok((filtered?, all))
    }

    /// Entries kept, for tests.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    /// `source` through `chain`: the kept copy if there is one.
    fn chain(
        &mut self,
        chain: &[LayerFilter],
        source: &VideoFrame,
        originals: &[VideoFrame],
    ) -> Result<VideoFrame, CompositorError> {
        let call = self.call;
        let masks = masks_of(chain, originals).filter(|_| matches!(source, VideoFrame::Cpu { .. }));
        let Some(masks) = masks else {
            return apply_chain(chain, source, originals, None);
        };
        if let Some(kept) = self.kept(chain, source, &masks) {
            return Ok(kept);
        }
        let spare = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                entry.used != call
                    && entry.chain == chain
                    && free(&entry.output)
                    && !originals
                        .iter()
                        .any(|frame| same_buffer(frame, &entry.source))
            })
            .min_by_key(|(_, entry)| entry.used)
            .map(|(index, _)| index)
            .and_then(|index| match self.entries.swap_remove(index).output {
                VideoFrame::Cpu { data, .. } => Some(data),
                VideoFrame::Gpu { .. } => None,
            });
        let output = apply_chain(chain, source, originals, spare)?;
        self.keep(chain, source, masks, &output);
        Ok(output)
    }

    /// The copy kept of `source` through `chain` with `masks`, if any.
    fn kept(
        &mut self,
        chain: &[LayerFilter],
        source: &VideoFrame,
        masks: &[VideoFrame],
    ) -> Option<VideoFrame> {
        let entry = self.entries.iter_mut().find(|entry| {
            entry.chain == chain
                && same_buffer(&entry.source, source)
                && entry.masks.len() == masks.len()
                && entry
                    .masks
                    .iter()
                    .zip(masks)
                    .all(|(a, b)| same_buffer(a, b))
        })?;
        entry.used = self.call;
        Some(stamped(&entry.output, source))
    }

    fn keep(
        &mut self,
        chain: &[LayerFilter],
        source: &VideoFrame,
        masks: Vec<VideoFrame>,
        output: &VideoFrame,
    ) {
        self.entries.push(Entry {
            source: source.clone(),
            masks,
            chain: chain.to_vec(),
            output: output.clone(),
            used: self.call,
        });
    }
}

impl Entry {
    /// Whether every texture it holds is among `sources`; true for one that
    /// holds none.
    fn textures_among(&self, sources: &[VideoFrame]) -> bool {
        std::iter::once(&self.source)
            .chain(&self.masks)
            .filter(|frame| matches!(frame, VideoFrame::Gpu { .. }))
            .all(|frame| sources.iter().any(|source| same_buffer(source, frame)))
    }
}

/// Whether `chain` runs on the card alone: the processor leaves an effect
/// out (ADR-0455).
pub(crate) fn has_effect(chain: &[LayerFilter]) -> bool {
    chain
        .iter()
        .any(|filter| matches!(filter, LayerFilter::Effect(_)))
}

/// Whether `filter` gives the same picture whatever the moment.
fn timeless(filter: &LayerFilter) -> bool {
    match filter {
        LayerFilter::Effect(run) => run.timeless(),
        _ => true,
    }
}

/// The image of each image mask and effect of `chain`, in order. None when a mask names
/// no source: the chain then fails as it would without the cache.
fn masks_of(chain: &[LayerFilter], originals: &[VideoFrame]) -> Option<Vec<VideoFrame>> {
    chain
        .iter()
        .filter_map(|filter| match filter {
            LayerFilter::ImageMask { mask, .. } => Some(originals.get(*mask).cloned()),
            LayerFilter::Effect(run) => run.picture.map(|at| originals.get(at).cloned()),
            _ => None,
        })
        .collect()
}

/// Whether `a` and `b` are frames of the same CPU buffer or of the same
/// texture, read the same way.
fn same_buffer(a: &VideoFrame, b: &VideoFrame) -> bool {
    match (a, b) {
        (
            VideoFrame::Cpu {
                format,
                width,
                height,
                stride,
                data,
                ..
            },
            VideoFrame::Cpu {
                format: other_format,
                width: other_width,
                height: other_height,
                stride: other_stride,
                data: other_data,
                ..
            },
        ) => {
            (format, width, height, stride)
                == (other_format, other_width, other_height, other_stride)
                && Arc::ptr_eq(data, other_data)
        }
        (
            VideoFrame::Gpu {
                format,
                width,
                height,
                handle,
                ..
            },
            VideoFrame::Gpu {
                format: other_format,
                width: other_width,
                height: other_height,
                handle: other_handle,
                ..
            },
        ) => {
            (format, width, height, handle.backend)
                == (
                    other_format,
                    other_width,
                    other_height,
                    other_handle.backend,
                )
                && std::ptr::addr_eq(
                    Arc::as_ptr(&handle.resource),
                    Arc::as_ptr(&other_handle.resource),
                )
        }
        _ => false,
    }
}

/// Whether nothing but the cache holds the pixels of `frame`.
fn free(frame: &VideoFrame) -> bool {
    match frame {
        VideoFrame::Cpu { data, .. } => Arc::strong_count(data) == 1,
        VideoFrame::Gpu { .. } => false,
    }
}

/// `output` with the color space and timestamp of `source`, as the
/// filters stamp their copies.
pub(crate) fn stamped(output: &VideoFrame, source: &VideoFrame) -> VideoFrame {
    let mut frame = output.clone();
    let (VideoFrame::Cpu {
        color_space, pts, ..
    }
    | VideoFrame::Gpu {
        color_space, pts, ..
    }) = &mut frame;
    *color_space = source.color_space();
    *pts = source.pts();
    frame
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::compositor::{Layer, Rect};
    use openrecord_domain::scene::{ChromaKey, ColorCorrection, MaskChannel};
    use openrecord_media_core::{ColorSpace, GpuTextureHandle, PixelFormat, Timestamp};

    use super::super::filter_scene;
    use super::super::test_support::{frame, hash};
    use super::*;

    fn camera(salt: u32) -> VideoFrame {
        frame(PixelFormat::Bgra8, 21, 13, |x, y| {
            [hash(x, y, salt), 180 + hash(x, y, salt + 1) / 4, 20, 255]
        })
    }

    /// The texture `texture` of the graphics card, at `pts`.
    fn card(texture: &Arc<u32>, pts: i64) -> VideoFrame {
        VideoFrame::Gpu {
            format: PixelFormat::Bgra8,
            width: 21,
            height: 13,
            handle: GpuTextureHandle::new("test", Arc::clone(texture)),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(pts),
        }
    }

    #[test]
    fn a_texture_is_filtered_again_only_when_it_its_chain_or_its_mask_changes() {
        let mut cache = FilterCache::default();
        let (window, other) = (Arc::new(1), Arc::new(2));
        let masked = LayerFilter::ImageMask {
            mask: 1,
            channel: MaskChannel::Alpha,
            invert: false,
        };
        let scene = Scene {
            layers: vec![Layer::new(0, Rect::new(0.0, 0.0, 21.0, 13.0))],
            ..Scene::default()
        };
        let mut passes = 0;
        let mut run = |cache: &mut FilterCache, chain: &[LayerFilter], sources: &[VideoFrame]| {
            let before = passes;
            let (_, all) = cache
                .filter_scene_with(&scene, &[chain.to_vec()], sources, |_, _, _| {
                    passes += 1;
                    Ok(Some(card(&Arc::new(100 + passes), 0)))
                })
                .unwrap();
            (passes - before, all.last().unwrap().clone())
        };
        let still = mask();
        let at = |pts| [card(&window, pts), still.clone()];

        let (ran, first) = run(&mut cache, &[warm(), masked.clone()], &at(1));
        assert_eq!(ran, 1);
        let (ran, again) = run(&mut cache, &[warm(), masked.clone()], &at(2));
        assert_eq!(ran, 0);
        assert!(same_buffer(&first, &again));
        assert_eq!(again.pts(), Timestamp::from_nanos(2));
        // Another chain, another mask, another texture.
        assert_eq!(run(&mut cache, std::slice::from_ref(&masked), &at(3)).0, 1);
        let masks = [card(&window, 4), mask()];
        assert_eq!(run(&mut cache, std::slice::from_ref(&masked), &masks).0, 1);
        // The first has gone unused for two calls.
        assert_eq!(cache.len(), 2);
        assert_eq!(
            run(
                &mut cache,
                std::slice::from_ref(&masked),
                &[card(&other, 5), mask()]
            )
            .0,
            1
        );
        // The window's textures went before that call filtered: only the
        // one shown now is held.
        assert_eq!(cache.len(), 1);
        drop((first, again, masks));
        assert_eq!(Arc::strong_count(&window), 1);
    }

    #[test]
    fn a_texture_that_failed_to_filter_is_tried_again() {
        let mut cache = FilterCache::default();
        let scene = Scene {
            layers: vec![Layer::new(0, Rect::new(0.0, 0.0, 21.0, 13.0))],
            ..Scene::default()
        };
        for _ in 0..2 {
            let failed = cache.filter_scene_with(
                &scene,
                &[vec![warm()]],
                &[card(&Arc::new(1), 0)],
                |_, _, _| Err(CompositorError::Unsupported("not now".into())),
            );
            assert!(failed.is_err());
            assert_eq!(cache.len(), 0);
        }
    }

    fn mask() -> VideoFrame {
        frame(PixelFormat::Rgba8, 5, 4, |x, y| {
            let v = u8::try_from(x * 50 + y * 10).unwrap();
            [v, v, v, 255]
        })
    }

    fn warm() -> LayerFilter {
        LayerFilter::ColorCorrection(ColorCorrection {
            gamma: 1.8,
            hue_shift_degrees: 25.0,
            ..ColorCorrection::default()
        })
    }

    fn masked() -> LayerFilter {
        LayerFilter::ImageMask {
            mask: 1,
            channel: MaskChannel::Luma,
            invert: false,
        }
    }

    fn scene() -> Scene {
        Scene {
            background: [0, 0, 0],
            layers: vec![Layer::new(0, Rect::new(0.0, 0.0, 21.0, 13.0))],
        }
    }

    fn chains() -> Vec<Vec<LayerFilter>> {
        vec![vec![
            LayerFilter::ChromaKey(ChromaKey::default()),
            warm(),
            masked(),
        ]]
    }

    fn data(frame: &VideoFrame) -> Arc<[u8]> {
        match frame {
            VideoFrame::Cpu { data, .. } => Arc::clone(data),
            VideoFrame::Gpu { .. } => panic!("a CPU frame"),
        }
    }

    fn filtered(
        cache: &mut FilterCache,
        chains: &[Vec<LayerFilter>],
        sources: &[VideoFrame],
    ) -> VideoFrame {
        let (scene, all) = cache.filter_scene(&scene(), chains, sources).unwrap();
        assert_eq!(scene.layers[0].source, sources.len());
        all[sources.len()].clone()
    }

    #[test]
    fn the_same_buffers_return_the_kept_copy_stamped_with_the_source() {
        let mut cache = FilterCache::default();
        let sources = vec![camera(1), mask()];
        let first = filtered(&mut cache, &chains(), &sources);
        let (_, by_hand) = filter_scene(&scene(), &chains(), &sources).unwrap();
        assert_eq!(data(&first), data(&by_hand[2]));

        let later = vec![sources[0].with_pts(Timestamp::from_nanos(99)), mask()];
        // The mask is a new buffer: filtered again.
        let second = filtered(&mut cache, &chains(), &later);
        assert!(!Arc::ptr_eq(&data(&second), &data(&first)));
        assert_eq!(data(&second), data(&first));
        // Everything the same: the kept copy, at the new time.
        let third = filtered(&mut cache, &chains(), &later);
        assert!(Arc::ptr_eq(&data(&third), &data(&second)));
        assert_eq!(third.pts(), Timestamp::from_nanos(99));
    }

    #[test]
    fn a_new_source_or_chain_is_filtered_again() {
        let mut cache = FilterCache::default();
        let sources = vec![camera(1), mask()];
        let first = filtered(&mut cache, &chains(), &sources);

        // The same pixels in another buffer.
        let copy = vec![camera(1), sources[1].clone()];
        let again = filtered(&mut cache, &chains(), &copy);
        assert!(!Arc::ptr_eq(&data(&again), &data(&first)));
        assert_eq!(data(&again), data(&first));

        // Other pixels.
        let other = vec![camera(7), sources[1].clone()];
        let (_, by_hand) = filter_scene(&scene(), &chains(), &other).unwrap();
        assert_eq!(
            data(&filtered(&mut cache, &chains(), &other)),
            data(&by_hand[2])
        );

        // Another chain on the same buffers.
        let shorter = vec![vec![warm()]];
        let (_, by_hand) = filter_scene(&scene(), &shorter, &other).unwrap();
        assert_eq!(
            data(&filtered(&mut cache, &shorter, &other)),
            data(&by_hand[2])
        );
    }

    #[test]
    fn copies_unused_for_two_calls_are_dropped_and_a_transition_keeps_both() {
        let mut cache = FilterCache::default();
        let from = vec![camera(1), mask()];
        let to = vec![camera(2), mask()];
        let one = vec![vec![warm()]];
        let other = vec![vec![LayerFilter::ChromaKey(ChromaKey::default())]];
        let from_copy = filtered(&mut cache, &one, &from);
        let to_copy = filtered(&mut cache, &other, &to);
        for _ in 0..3 {
            assert!(Arc::ptr_eq(
                &data(&filtered(&mut cache, &one, &from)),
                &data(&from_copy)
            ));
            assert!(Arc::ptr_eq(
                &data(&filtered(&mut cache, &other, &to)),
                &data(&to_copy)
            ));
        }
        assert_eq!(cache.len(), 2);
        filtered(&mut cache, &other, &to);
        filtered(&mut cache, &other, &to);
        assert_eq!(cache.len(), 1);
        assert!(!Arc::ptr_eq(
            &data(&filtered(&mut cache, &one, &from)),
            &data(&from_copy)
        ));
    }

    #[test]
    fn a_new_source_reuses_the_buffer_of_the_copy_it_replaces_once_it_is_free() {
        let mut cache = FilterCache::default();
        let chain = vec![vec![warm()]];
        let first = filtered(&mut cache, &chain, &[camera(1)]);
        let address = Arc::as_ptr(&data(&first));

        // Still held by the caller: a new buffer.
        let second = filtered(&mut cache, &chain, &[camera(2)]);
        assert_ne!(Arc::as_ptr(&data(&second)), address);
        let address = Arc::as_ptr(&data(&second));
        drop(second);

        // Let go of: written over, with the right bytes.
        let next = camera(3);
        let third = filtered(&mut cache, &chain, std::slice::from_ref(&next));
        assert_eq!(Arc::as_ptr(&data(&third)), address);
        let (_, by_hand) = filter_scene(&scene(), &chain, &[next]).unwrap();
        assert_eq!(data(&third), data(&by_hand[1]));
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn a_still_source_stays_kept_beside_another_source_on_the_same_chain() {
        let mut cache = FilterCache::default();
        let chain = vec![warm()];
        let still = camera(1);
        // Two layers with the same chain: a live source first, a still one
        // after it. Each call has a new live frame.
        let two = Scene {
            background: [0, 0, 0],
            layers: vec![
                Layer::new(0, Rect::new(0.0, 0.0, 21.0, 13.0)),
                Layer::new(1, Rect::new(0.0, 0.0, 21.0, 13.0)),
            ],
        };
        let chains = vec![chain.clone(), chain.clone()];
        let mut kept = None;
        for salt in 10..16 {
            let sources = vec![camera(salt), still.clone()];
            let (_, all) = cache.filter_scene(&two, &chains, &sources).unwrap();
            let (_, by_hand) = filter_scene(&two, &chains, &sources).unwrap();
            assert_eq!(data(&all[2]), data(&by_hand[2]));
            assert_eq!(data(&all[3]), data(&by_hand[3]));
            let copy = data(&all[3]);
            if let Some(kept) = &kept {
                assert!(
                    Arc::ptr_eq(kept, &copy),
                    "the still copy was filtered again"
                );
            }
            kept = Some(copy);
        }

        // A transition between two scenes of still sources with the same
        // chain, both scenes' sources in one slice: both stay kept.
        let mut cache = FilterCache::default();
        let both = vec![camera(1), camera(2)];
        let from = scene();
        let mut to = scene();
        to.layers[0].source = 1;
        let chains = vec![chain];
        let (_, first) = cache.filter_scene(&from, &chains, &both).unwrap();
        let (_, second) = cache.filter_scene(&to, &chains, &first).unwrap();
        for _ in 0..4 {
            let (_, again) = cache.filter_scene(&from, &chains, &both).unwrap();
            assert!(Arc::ptr_eq(&data(&again[2]), &data(&first[2])));
            let (_, again) = cache.filter_scene(&to, &chains, &again).unwrap();
            assert!(Arc::ptr_eq(&data(&again[3]), &data(&second[3])));
        }
    }

    #[test]
    fn errors_are_those_of_filtering_without_the_cache() {
        let mut cache = FilterCache::default();
        let sources = vec![camera(1)];
        let expected = filter_scene(&scene(), &chains(), &sources).unwrap_err();
        let error = cache
            .filter_scene(&scene(), &chains(), &sources)
            .unwrap_err();
        assert_eq!(error.to_string(), expected.to_string());
        assert!(
            error
                .to_string()
                .contains("layer 0: the mask image is source 1 of 1"),
            "{error}"
        );
        assert_eq!(cache.len(), 0);
        assert!(format!("{cache:?}").contains("entries: 0"));
    }
}
