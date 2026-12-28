//! HEVC pictures, described to the card.

use std::sync::Arc;

use super::super::nal::h264_slice::{Kind, Weights};
use super::super::nal::hevc::{Pps, Scaling, Sps};
use super::super::nal::hevc_refs::{starts, Kept, Refs, Set};
use super::super::nal::hevc_slice::{set_of, unit_type, Slice};
use super::super::video::Fault;
use super::card::{Card, Format, Slot};
use super::sys::{self, Plain};
use super::{Decoded, Sets, Syntax};

/// The state of an HEVC stream.
#[derive(Default)]
pub(super) struct Hevc {
    sps: Sets<16>,
    pps: Sets<64>,
    refs: Refs<Arc<Slot>>,
}

/// The picture being put together.
struct Current {
    card: Arc<Card>,
    sps: Sps,
    pps: Pps,
    slot: Arc<Slot>,
    count: i32,
    set: Set<Arc<Slot>>,
    first: Slice,
    /// The last slice, for those that depend on it.
    last: Slice,
    slices: Vec<(sys::VASliceParameterBufferHEVC, Vec<u8>)>,
    lost: bool,
}

fn format(sps: &Sps) -> Result<Format, Fault> {
    let ten = match (sps.depth_luma, sps.depth_chroma) {
        (8, 8) => false,
        (10, 10) => true,
        _ => return Err("HEVC of a depth nothing here decodes"),
    };
    if sps.chroma != 1 {
        return Err("HEVC that is not 4:2:0");
    }
    Ok(Format {
        profiles: if ten {
            &[sys::VAProfileHEVCMain10]
        } else {
            &[sys::VAProfileHEVCMain]
        },
        ten,
        size: (sps.size.0.into(), sps.size.1.into()),
    })
}

impl Syntax for Hevc {
    const ANY: Format = Format {
        profiles: &[sys::VAProfileHEVCMain],
        ten: false,
        size: (0, 0),
    };

    fn new() -> Self {
        Self::default()
    }

    fn set(&mut self, unit: &[u8]) {
        match unit_type(unit) {
            33 => {
                if let Some(sps) = Sps::read(unit) {
                    self.sps.put(sps.id, unit);
                }
            }
            34 => {
                if let Some((id, _)) = Pps::ids(unit) {
                    self.pps.put(id, unit);
                }
            }
            _ => {}
        }
    }

    fn format(&self) -> Option<Result<Format, Fault>> {
        self.sps.any().and_then(Sps::read).map(|sps| format(&sps))
    }

    fn decode(&mut self, units: &[&[u8]], card: &mut Arc<Card>) -> Result<Vec<Decoded>, Fault> {
        let mut out = Vec::new();
        let mut current: Option<Current> = None;
        // The slices of a picture that is left out.
        let mut skipping = false;
        for unit in units {
            let (Some(&layer), kind) = (unit.get(1), unit_type(unit)) else {
                continue;
            };
            // Other layers hold other views or details.
            if unit[0] & 1 != 0 || layer >> 3 != 0 {
                continue;
            }
            if !matches!(kind, 0..=9 | 16..=21) {
                self.set(unit);
                continue;
            }
            let set = set_of(unit).ok_or("a damaged slice")?;
            let raw = self.pps.get(set).ok_or("a slice without its settings")?;
            let (_, id) = Pps::ids(raw).ok_or("damaged settings")?;
            let sps = self.sps.get(id).and_then(Sps::read);
            let sps = sps.ok_or("a slice without its settings")?;
            let pps = Pps::read(raw, &sps).ok_or("damaged settings")?;
            let last = current.as_ref().map(|current| &current.last);
            let first = unit.get(2).is_some_and(|byte| byte & 0x80 != 0);
            if skipping && !first {
                continue;
            }
            let slice = Slice::read(unit, &sps, &pps, last).ok_or("a damaged slice")?;
            if slice.first {
                if let Some(whole) = current.take() {
                    out.extend(self.finish(whole)?);
                }
                super::renew(card, format(&sps)?)?;
                let layer = (layer & 7).saturating_sub(1);
                let started = self.refs.start(&slice, layer, &sps);
                skipping = started.is_none();
                current = match started {
                    None => None,
                    Some((count, set)) => Some(Current {
                        card: Arc::clone(card),
                        sps,
                        pps: pps.clone(),
                        slot: card.slot()?,
                        count,
                        set,
                        first: slice.clone(),
                        last: slice.clone(),
                        slices: Vec::new(),
                        lost: false,
                    }),
                };
            }
            if let Some(current) = current.as_mut() {
                self.slice(current, &slice, unit)?;
                current.last = slice;
            }
        }
        if let Some(whole) = current {
            out.extend(self.finish(whole)?);
        }
        Ok(out)
    }
}

impl Hevc {
    fn slice(&self, current: &mut Current, slice: &Slice, unit: &[u8]) -> Result<(), Fault> {
        let mut out = sys::VASliceParameterBufferHEVC::zeroed();
        out.slice_data_size = u32::try_from(unit.len()).map_err(|_| "a slice too large")?;
        out.slice_data_byte_offset =
            u32::try_from(slice.start).map_err(|_| "a header too large")?;
        out.slice_segment_address = slice.address;
        out.RefPicList = [[0xFF; 15]; 2];
        let lists = current.set.lists(slice);
        for (out, list) in out.RefPicList.iter_mut().zip(&lists) {
            for (out, entry) in out.iter_mut().zip(list) {
                let place = match entry {
                    Some(entry) => self.refs.kept.iter().position(|kept| kept == entry),
                    // One that is not there is replaced by the nearest.
                    None => self.nearest(current.count),
                };
                match place.and_then(|place| u8::try_from(place).ok()) {
                    Some(place) => *out = place,
                    None => current.lost = true,
                }
            }
        }
        // A stream that says it predicts from nothing.
        current.lost |= slice.kind != Kind::I && lists[0].is_empty();
        out.LongSliceFlags = u32::from(slice.dependent) << 1
            | match slice.kind {
                Kind::B => 0,
                Kind::P => 1,
                Kind::I => 2,
            } << 2
            | u32::from(slice.plane) << 4
            | u32::from(slice.offsets.0) << 6
            | u32::from(slice.offsets.1) << 7
            | u32::from(slice.no_second_motion) << 8
            | u32::from(slice.cabac_init) << 9
            | u32::from(slice.temporal) << 10
            | u32::from(slice.no_deblocking) << 11
            | u32::from(slice.collocated.0) << 12
            | u32::from(slice.across) << 13;
        out.collocated_ref_idx = if slice.temporal {
            slice.collocated.1
        } else {
            0xFF
        };
        out.num_ref_idx_l0_active_minus1 = slice.active[0].saturating_sub(1);
        out.num_ref_idx_l1_active_minus1 = slice.active[1].saturating_sub(1);
        out.slice_qp_delta = slice.qp;
        [out.slice_cb_qp_offset, out.slice_cr_qp_offset] = slice.chroma_qp;
        (out.slice_beta_offset_div2, out.slice_tc_offset_div2) = slice.deblocking;
        (
            out.luma_log2_weight_denom,
            out.delta_chroma_log2_weight_denom,
        ) = slice.denominators;
        let [first, second] = &slice.weights;
        (out.delta_luma_weight_l0, out.luma_offset_l0) = luma(first);
        (out.delta_chroma_weight_l0, out.ChromaOffsetL0) = chroma(first);
        (out.delta_luma_weight_l1, out.luma_offset_l1) = luma(second);
        (out.delta_chroma_weight_l1, out.ChromaOffsetL1) = chroma(second);
        out.five_minus_max_num_merge_cand = slice.merge;
        current.slices.push((out, unit.to_vec()));
        Ok(())
    }

    fn nearest(&self, count: i32) -> Option<usize> {
        let kept = self.refs.kept.iter().enumerate();
        kept.min_by_key(|(_, kept)| kept.count.abs_diff(count))
            .map(|(place, _)| place)
    }

    /// Decode the picture and keep it.
    fn finish(&mut self, current: Current) -> Result<Option<Decoded>, Fault> {
        let decoded = if current.lost {
            Err("a picture whose references are not here")
        } else {
            self.submit(&current)
        };
        let Current {
            sps,
            slot,
            count,
            first,
            ..
        } = current;
        if decoded.is_ok() {
            self.refs.finish(Arc::clone(&slot), count);
        }
        decoded?;
        Ok(first.shown.then(|| Decoded {
            slot,
            area: sps.shown,
            colour: sps.colour,
            starts: starts(first.unit) && first.unit != 21,
            ahead: usize::from(sps.ahead),
        }))
    }

    fn submit(&self, current: &Current) -> Result<(), Fault> {
        let card = &current.card;
        let parameters = self.parameters(current);
        let mut buffers = vec![card.buffer(sys::VAPictureParameterBufferType, &parameters)?];
        // The settings of the picture say it only where the sequence does.
        let scaling = current.sps.scaling.and(current.pps.scaling);
        if let Some(scaling) = &scaling {
            buffers.push(card.buffer(sys::VAIQMatrixBufferType, &matrix(scaling))?);
        }
        let count = current.slices.len();
        let mut slices = Vec::with_capacity(count * 2);
        for (number, (parameters, unit)) in current.slices.iter().enumerate() {
            let mut parameters = *parameters;
            parameters.LongSliceFlags |= u32::from(number + 1 == count);
            slices.push(card.buffer(sys::VASliceParameterBufferType, &parameters)?);
            slices.push(card.data(unit)?);
        }
        card.decode(&current.slot, &buffers, &slices)
    }

    #[allow(clippy::too_many_lines)] // One for each field.
    fn parameters(&self, current: &Current) -> sys::VAPictureParameterBufferHEVC {
        let Current {
            sps,
            pps,
            first,
            set,
            ..
        } = current;
        let mut out = sys::VAPictureParameterBufferHEVC::zeroed();
        out.CurrPic.picture_id = current.slot.id;
        out.CurrPic.pic_order_cnt = current.count;
        for (place, out) in out.ReferenceFrames.iter_mut().enumerate() {
            let Some(kept) = self.refs.kept.get(place) else {
                out.picture_id = sys::VA_INVALID_ID;
                out.flags = sys::VA_PICTURE_HEVC_INVALID;
                continue;
            };
            out.picture_id = kept.surface.id;
            out.pic_order_cnt = kept.count;
            let is_in = |side: &[Option<Kept<Arc<Slot>>>]| {
                side.iter().flatten().any(|entry| entry.count == kept.count)
            };
            if kept.long {
                out.flags |= sys::VA_PICTURE_HEVC_LONG_TERM_REFERENCE;
            }
            if is_in(&set.before) {
                out.flags |= sys::VA_PICTURE_HEVC_RPS_ST_CURR_BEFORE;
            } else if is_in(&set.after) {
                out.flags |= sys::VA_PICTURE_HEVC_RPS_ST_CURR_AFTER;
            } else if is_in(&set.long) {
                out.flags |= sys::VA_PICTURE_HEVC_RPS_LT_CURR;
            }
        }
        out.pic_width_in_luma_samples = sps.size.0;
        out.pic_height_in_luma_samples = sps.size.1;
        out.pic_fields = u32::from(sps.chroma)
            | u32::from(sps.separate) << 2
            | u32::from(sps.pcm.is_some()) << 3
            | u32::from(sps.scaling.is_some()) << 4
            | u32::from(pps.skip_transform) << 5
            | u32::from(sps.asymmetric) << 6
            | u32::from(sps.strong_intra) << 7
            | u32::from(pps.hide_signs) << 8
            | u32::from(pps.constrained_intra) << 9
            | u32::from(pps.qp_depth.is_some()) << 10
            | u32::from(pps.weighted) << 11
            | u32::from(pps.biweighted) << 12
            | u32::from(pps.bypass) << 13
            | u32::from(pps.tiles.is_some()) << 14
            | u32::from(pps.wavefront) << 15
            | u32::from(pps.across_slices) << 16
            | u32::from(pps.tiles.as_ref().is_some_and(|tiles| tiles.2)) << 17
            | u32::from(sps.pcm.is_some_and(|pcm| pcm.unfiltered)) << 18;
        out.sps_max_dec_pic_buffering_minus1 = sps.stored - 1;
        out.bit_depth_luma_minus8 = sps.depth_luma - 8;
        out.bit_depth_chroma_minus8 = sps.depth_chroma - 8;
        if let Some(pcm) = sps.pcm {
            out.pcm_sample_bit_depth_luma_minus1 = pcm.luma - 1;
            out.pcm_sample_bit_depth_chroma_minus1 = pcm.chroma - 1;
            out.log2_min_pcm_luma_coding_block_size_minus3 = pcm.smallest;
            out.log2_diff_max_min_pcm_luma_coding_block_size = pcm.range;
        }
        out.log2_min_luma_coding_block_size_minus3 = sps.smallest_block;
        out.log2_diff_max_min_luma_coding_block_size = sps.block_range;
        out.log2_min_transform_block_size_minus2 = sps.smallest_transform;
        out.log2_diff_max_min_transform_block_size = sps.transform_range;
        out.max_transform_hierarchy_depth_intra = sps.depth_intra;
        out.max_transform_hierarchy_depth_inter = sps.depth_inter;
        out.init_qp_minus26 = pps.qp;
        out.diff_cu_qp_delta_depth = pps.qp_depth.unwrap_or(0);
        [out.pps_cb_qp_offset, out.pps_cr_qp_offset] = pps.chroma_qp;
        out.log2_parallel_merge_level_minus2 = pps.merge_level;
        if let Some((columns, rows, _)) = &pps.tiles {
            out.num_tile_columns_minus1 = u8::try_from(columns.len() - 1).unwrap_or(0);
            out.num_tile_rows_minus1 = u8::try_from(rows.len() - 1).unwrap_or(0);
            for (out, column) in out.column_width_minus1.iter_mut().zip(columns) {
                *out = *column;
            }
            for (out, row) in out.row_height_minus1.iter_mut().zip(rows) {
                *out = *row;
            }
        }
        let start = starts(first.unit);
        out.slice_parsing_fields = u32::from(pps.list_changes)
            | u32::from(sps.long.is_some()) << 1
            | u32::from(sps.temporal) << 2
            | u32::from(pps.cabac_init) << 3
            | u32::from(pps.output_flag) << 4
            | u32::from(pps.dependent) << 5
            | u32::from(pps.slice_chroma_qp) << 6
            | u32::from(sps.offsets) << 7
            | u32::from(pps.override_deblocking) << 8
            | u32::from(pps.no_deblocking) << 9
            | u32::from(pps.header_extension) << 10
            | u32::from(start) << 11
            | u32::from(matches!(first.unit, 19 | 20)) << 12
            | u32::from(start) << 13;
        out.log2_max_pic_order_cnt_lsb_minus4 = u8::try_from(sps.lsb_bits - 4).unwrap_or(0);
        out.num_short_term_ref_pic_sets = u8::try_from(sps.sets.len()).unwrap_or(0);
        let long = sps.long.as_ref().map_or(0, Vec::len);
        out.num_long_term_ref_pic_sps = u8::try_from(long).unwrap_or(0);
        out.num_ref_idx_l0_default_active_minus1 = pps.active[0] - 1;
        out.num_ref_idx_l1_default_active_minus1 = pps.active[1] - 1;
        (out.pps_beta_offset_div2, out.pps_tc_offset_div2) = pps.deblocking;
        out.num_extra_slice_header_bits = pps.extra_bits;
        out.st_rps_bits = first.set_bits;
        out
    }
}

/// A number the headers were checked to have in a byte.
fn narrow(value: i16) -> i8 {
    i8::try_from(value).unwrap_or(0)
}

fn luma(weights: &Weights) -> ([i8; 15], [i8; 15]) {
    let mut out = ([0; 15], [0; 15]);
    for (place, &(weight, offset)) in weights.luma.iter().enumerate().take(15) {
        (out.0[place], out.1[place]) = (narrow(weight), narrow(offset));
    }
    out
}

fn chroma(weights: &Weights) -> ([[i8; 2]; 15], [[i8; 2]; 15]) {
    let mut out = ([[0; 2]; 15], [[0; 2]; 15]);
    for (place, both) in weights.chroma.iter().enumerate().take(15) {
        out.0[place] = both.map(|(weight, _)| narrow(weight));
        out.1[place] = both.map(|(_, offset)| narrow(offset));
    }
    out
}

/// `weights` row by row: the stream has them diagonal by diagonal, each
/// from its lowest row up (6.5.3).
fn by_rows<const N: usize>(weights: [u8; N]) -> [u8; N] {
    let side = N.isqrt();
    let mut out = [0; N];
    let diagonals = (0..2 * side - 1).flat_map(|sum| {
        (0..side)
            .rev()
            .filter_map(move |row| Some((row, sum.checked_sub(row)?)))
            .filter(|&(_, column)| column < side)
    });
    for ((row, column), weight) in diagonals.zip(weights) {
        out[row * side + column] = weight;
    }
    out
}

fn matrix(scaling: &Scaling) -> sys::VAIQMatrixBufferHEVC {
    let mut out = sys::VAIQMatrixBufferHEVC::zeroed();
    out.ScalingList4x4 = scaling.four.map(by_rows);
    let [eight, sixteen, thirty_two] = scaling.eight.map(|lists| lists.map(by_rows));
    out.ScalingList8x8 = eight;
    out.ScalingList16x16 = sixteen;
    out.ScalingList32x32 = [thirty_two[0], thirty_two[3]];
    out.ScalingListDC16x16 = scaling.first[0];
    out.ScalingListDC32x32 = [scaling.first[1][0], scaling.first[1][3]];
    out
}
