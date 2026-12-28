//! H.264 pictures, described to the card.

use std::sync::Arc;

use super::super::nal::h264::{OrderCount, Pps, Scaling, Sps};
use super::super::nal::h264_refs::{Kept, Refs};
use super::super::nal::h264_slice::{set_of, Kind, Slice, Weights};
use super::super::video::Fault;
use super::card::{Buffer, Card, Format, Slot};
use super::sys::{self, Plain, VAEnum};
use super::{Decoded, Sets, Syntax};

const HIGH: &[VAEnum] = &[sys::VAProfileH264High];
const MAIN: &[VAEnum] = &[sys::VAProfileH264Main, sys::VAProfileH264High];
const BASELINE: &[VAEnum] = &[
    sys::VAProfileH264ConstrainedBaseline,
    sys::VAProfileH264Main,
    sys::VAProfileH264High,
];

type Picture = Kept<Arc<Slot>>;

/// The state of an H.264 stream.
#[derive(Default)]
pub(super) struct H264 {
    sps: Sets<32>,
    pps: Sets<256>,
    refs: Refs<Arc<Slot>>,
    /// Decoding did not start at an IDR picture: those shown before this
    /// one lean on what is not here.
    start: Option<i32>,
    /// Nothing was decoded yet.
    fresh: bool,
}

/// The picture being put together.
struct Current {
    card: Arc<Card>,
    sps: Sps,
    pps: Pps,
    slot: Arc<Slot>,
    picture: Picture,
    first: Slice,
    slices: Vec<Buffer>,
    /// It cannot be decoded.
    lost: bool,
}

fn format(sps: &Sps) -> Result<Format, Fault> {
    if sps.chroma != 1 || sps.depth_luma != 8 || sps.depth_chroma != 8 {
        return Err("H.264 of more than 8 bits or 4:2:0");
    }
    Ok(Format {
        profiles: match sps.profile {
            66 => BASELINE,
            77 => MAIN,
            _ => HIGH,
        },
        ten: false,
        size: (u32::from(sps.width) * 16, u32::from(sps.height) * 16),
    })
}

impl Syntax for H264 {
    const ANY: Format = Format {
        profiles: &[
            sys::VAProfileH264High,
            sys::VAProfileH264Main,
            sys::VAProfileH264ConstrainedBaseline,
        ],
        ten: false,
        size: (0, 0),
    };

    fn new() -> Self {
        Self {
            fresh: true,
            ..Self::default()
        }
    }

    fn set(&mut self, unit: &[u8]) {
        match unit[0] & 0x1F {
            7 => {
                if let Some(sps) = Sps::read(unit) {
                    self.sps.put(sps.id, unit);
                }
            }
            8 => {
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
        for unit in units {
            if !matches!(unit[0] & 0x1F, 1 | 5) {
                self.set(unit);
                continue;
            }
            let set = set_of(unit).ok_or("a damaged slice")?;
            let raw = self.pps.get(set).ok_or("a slice without its settings")?;
            let (_, id) = Pps::ids(raw).ok_or("damaged settings")?;
            let sps = self.sps.get(id).and_then(Sps::read);
            let sps = sps.ok_or("a slice without its settings")?;
            let pps = Pps::read(raw, &sps).ok_or("settings nothing here decodes")?;
            let slice = Slice::read(unit, &sps, &pps)?;
            if slice.redundant {
                continue;
            }
            if slice.first == 0 || current.is_none() {
                if let Some(whole) = current.take() {
                    out.extend(self.finish(whole)?);
                }
                super::renew(card, format(&sps)?)?;
                current = Some(self.start(card, sps, pps.clone(), &slice)?);
            }
            if let Some(current) = current.as_mut() {
                self.slice(current, &pps, &slice, unit)?;
            }
        }
        if let Some(whole) = current {
            out.extend(self.finish(whole)?);
        }
        Ok(out)
    }
}

impl H264 {
    fn start(
        &mut self,
        card: &Arc<Card>,
        sps: Sps,
        pps: Pps,
        slice: &Slice,
    ) -> Result<Current, Fault> {
        let slot = card.slot()?;
        let picture = self.refs.start(slice, &sps, Arc::clone(&slot));
        let count = picture.counts[0].min(picture.counts[1]);
        if slice.idr {
            self.start = None;
        } else if self.fresh {
            self.start = Some(count);
        }
        self.fresh = false;
        Ok(Current {
            card: Arc::clone(card),
            lost: self.start.is_some_and(|start| count < start),
            sps,
            pps,
            slot,
            picture,
            first: slice.clone(),
            slices: Vec::new(),
        })
    }

    fn slice(
        &self,
        current: &mut Current,
        pps: &Pps,
        slice: &Slice,
        unit: &[u8],
    ) -> Result<(), Fault> {
        let mut lists = self.refs.lists(slice, &current.sps, &current.picture);
        // One that is not there is replaced by the nearest that is.
        let count = i64::from(current.picture.counts[0]);
        let nearest = self
            .refs
            .kept
            .iter()
            .filter(|kept| kept.surface.is_some())
            .min_by_key(|kept| i64::from(kept.counts[0]).abs_diff(count));
        for entry in lists.iter_mut().flatten() {
            if entry.as_ref().is_none_or(|kept| kept.surface.is_none()) {
                *entry = nearest.cloned();
                current.lost |= entry.is_none();
            }
        }
        if current.lost {
            return Ok(());
        }
        let [first, second] = &lists;
        let mut out = sys::VASliceParameterBufferH264::zeroed();
        out.slice_data_size = u32::try_from(unit.len()).map_err(|_| "a slice too large")?;
        out.slice_data_bit_offset = u16::try_from(slice.start).map_err(|_| "a header too large")?;
        out.first_mb_in_slice = slice.first;
        out.slice_type = match slice.kind {
            Kind::P => 0,
            Kind::B => 1,
            Kind::I => 2,
        };
        out.direct_spatial_mv_pred_flag = slice.spatial.into();
        out.num_ref_idx_l0_active_minus1 = slice.active[0].saturating_sub(1);
        out.num_ref_idx_l1_active_minus1 = slice.active[1].saturating_sub(1);
        out.cabac_init_idc = slice.cabac_init;
        out.slice_qp_delta = slice.qp_delta;
        out.disable_deblocking_filter_idc = slice.deblocking.0;
        out.slice_alpha_c0_offset_div2 = slice.deblocking.1;
        out.slice_beta_offset_div2 = slice.deblocking.2;
        out.RefPicList0 = pictures(first.iter().flatten());
        out.RefPicList1 = pictures(second.iter().flatten());
        out.luma_log2_weight_denom = slice.denominators.0;
        out.chroma_log2_weight_denom = slice.denominators.1;
        let explicit =
            (slice.kind == Kind::P && pps.weighted) || (slice.kind == Kind::B && pps.bipred == 1);
        if explicit {
            let [first, second] = &slice.weights;
            out.luma_weight_l0_flag = first.any_luma.into();
            out.chroma_weight_l0_flag = first.any_chroma.into();
            (out.luma_weight_l0, out.luma_offset_l0) = luma(first);
            (out.chroma_weight_l0, out.chroma_offset_l0) = chroma(first);
            out.luma_weight_l1_flag = second.any_luma.into();
            out.chroma_weight_l1_flag = second.any_chroma.into();
            (out.luma_weight_l1, out.luma_offset_l1) = luma(second);
            (out.chroma_weight_l1, out.chroma_offset_l1) = chroma(second);
        }
        let card = &current.card;
        current
            .slices
            .push(card.buffer(sys::VASliceParameterBufferType, &out)?);
        current.slices.push(card.data(unit)?);
        Ok(())
    }

    /// Decode the picture and keep it.
    fn finish(&mut self, current: Current) -> Result<Option<Decoded>, Fault> {
        let Current {
            card,
            sps,
            pps,
            slot,
            mut picture,
            first,
            slices,
            lost,
        } = current;
        if lost {
            // Never decoded, so never predicted from either.
            picture.surface = None;
        }
        let decoded = if lost {
            Ok(())
        } else {
            let parameters = self.parameters(&sps, &pps, &picture, &first);
            card.buffer(sys::VAPictureParameterBufferType, &parameters)
                .and_then(|parameters| {
                    let matrix = matrix(&pps.scaling);
                    let matrix = card.buffer(sys::VAIQMatrixBufferType, &matrix)?;
                    card.decode(&slot, &[parameters, matrix], &slices)
                })
        };
        self.refs.finish(picture, &first, &sps);
        decoded?;
        Ok((!lost).then(|| Decoded {
            slot,
            area: sps.shown,
            colour: sps.colour,
            starts: first.idr,
            ahead: sps.ahead(),
        }))
    }

    fn parameters(
        &self,
        sps: &Sps,
        pps: &Pps,
        picture: &Picture,
        first: &Slice,
    ) -> sys::VAPictureParameterBufferH264 {
        let mut out = sys::VAPictureParameterBufferH264::zeroed();
        out.CurrPic = described(picture);
        out.CurrPic.frame_idx = first.frame_num;
        out.CurrPic.flags = 0;
        out.ReferenceFrames = pictures(self.refs.kept.iter());
        out.picture_width_in_mbs_minus1 = sps.width - 1;
        out.picture_height_in_mbs_minus1 = sps.height - 1;
        out.num_ref_frames = sps.max_refs;
        let (kind, lsb, always_zero) = match sps.count {
            OrderCount::Lsb(bits) => (0, bits - 4, false),
            OrderCount::Cycle { always_zero, .. } => (1, 0, always_zero),
            OrderCount::Decoding => (2, 0, false),
        };
        out.seq_fields = u32::from(sps.chroma)
            | u32::from(sps.gaps) << 3
            | u32::from(sps.frames_only) << 4
            | u32::from(sps.adaptive) << 5
            | u32::from(sps.direct_8x8) << 6
            | u32::from(sps.small_pairs()) << 7
            | (sps.frame_num_bits - 4) << 8
            | kind << 12
            | lsb << 14
            | u32::from(always_zero) << 18;
        out.pic_init_qp_minus26 = pps.qp;
        out.pic_init_qs_minus26 = pps.qs;
        [
            out.chroma_qp_index_offset,
            out.second_chroma_qp_index_offset,
        ] = pps.chroma_qp;
        out.pic_fields = u32::from(pps.cabac)
            | u32::from(pps.weighted) << 1
            | u32::from(pps.bipred) << 2
            | u32::from(pps.transform_8x8) << 4
            | u32::from(pps.constrained_intra) << 6
            | u32::from(pps.bottom_counts) << 7
            | u32::from(pps.deblocking) << 8
            | u32::from(pps.redundant) << 9
            | u32::from(first.reference) << 10;
        out.frame_num = u16::try_from(first.frame_num).unwrap_or(0);
        out
    }
}

fn described(kept: &Picture) -> sys::VAPictureH264 {
    let mut out = sys::VAPictureH264::zeroed();
    out.picture_id = kept
        .surface
        .as_ref()
        .map_or(sys::VA_INVALID_ID, |slot| slot.id);
    out.frame_idx = kept.long.unwrap_or(kept.frame_num);
    out.flags = if kept.long.is_some() {
        sys::VA_PICTURE_H264_LONG_TERM_REFERENCE
    } else {
        sys::VA_PICTURE_H264_SHORT_TERM_REFERENCE
    };
    [out.TopFieldOrderCnt, out.BottomFieldOrderCnt] = kept.counts;
    out
}

/// The pictures of `kept` that are there, then none.
fn pictures<'a, const N: usize>(
    kept: impl Iterator<Item = &'a Picture>,
) -> [sys::VAPictureH264; N] {
    let mut none = sys::VAPictureH264::zeroed();
    none.picture_id = sys::VA_INVALID_ID;
    none.flags = sys::VA_PICTURE_H264_INVALID;
    let mut out = [none; N];
    let there = kept.filter(|kept| kept.surface.is_some());
    for (out, kept) in out.iter_mut().zip(there) {
        *out = described(kept);
    }
    out
}

fn luma(weights: &Weights) -> ([i16; 32], [i16; 32]) {
    let mut out = ([0; 32], [0; 32]);
    for (place, &(weight, offset)) in weights.luma.iter().enumerate().take(32) {
        (out.0[place], out.1[place]) = (weight, offset);
    }
    out
}

fn chroma(weights: &Weights) -> ([[i16; 2]; 32], [[i16; 2]; 32]) {
    let mut out = ([[0; 2]; 32], [[0; 2]; 32]);
    for (place, both) in weights.chroma.iter().enumerate().take(32) {
        out.0[place] = both.map(|(weight, _)| weight);
        out.1[place] = both.map(|(_, offset)| offset);
    }
    out
}

fn matrix(scaling: &Scaling) -> sys::VAIQMatrixBufferH264 {
    let mut out = sys::VAIQMatrixBufferH264::zeroed();
    out.ScalingList4x4 = scaling.four;
    out.ScalingList8x8 = scaling.eight;
    out
}
