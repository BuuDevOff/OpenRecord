//! The pictures an H.264 stream keeps to predict others from: their order
//! count (8.2.1), the lists of each slice (8.2.4) and their marking
//! (8.2.5), of whole frames. `S` is where a picture is decoded.

use super::h264::{OrderCount, Sps};
use super::h264_slice::{Kind, Mark, Marking, Slice};

/// A picture kept, or the one being decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Kept<S> {
    /// `None` for one the stream left out.
    pub(crate) surface: Option<S>,
    pub(crate) frame_num: u32,
    /// Its long-term index.
    pub(crate) long: Option<u32>,
    /// The counts of its two fields.
    pub(crate) counts: [i32; 2],
}

impl<S> Kept<S> {
    fn count(&self) -> i32 {
        self.counts[0].min(self.counts[1])
    }
}

/// What the pictures of a stream leave behind.
#[derive(Debug)]
pub(crate) struct Refs<S> {
    pub(crate) kept: Vec<Kept<S>>,
    /// Of the last reference picture (8.2.1.1).
    msb: i32,
    lsb: i32,
    /// Of the last picture (8.2.1.2).
    offset: i64,
    last_num: u32,
    /// `frame_num` of the last reference picture.
    last_ref: u32,
    /// The last picture dropped all of them.
    dropped_all: bool,
}

impl<S> Default for Refs<S> {
    fn default() -> Self {
        Self {
            kept: Vec::new(),
            msb: 0,
            lsb: 0,
            offset: 0,
            last_num: 0,
            last_ref: 0,
            dropped_all: false,
        }
    }
}

impl<S: Clone + PartialEq> Refs<S> {
    /// Start the picture `slice` is the first of, decoded in `surface`.
    pub(crate) fn start(&mut self, slice: &Slice, sps: &Sps, surface: S) -> Kept<S> {
        let most = 1_u32 << sps.frame_num_bits;
        if slice.idr {
            self.kept.clear();
        } else if slice.frame_num != self.last_ref && slice.frame_num != (self.last_ref + 1) % most
        {
            // Pictures left out, on purpose or lost (8.2.5.2). Only the
            // last ones can matter.
            let missing = (slice.frame_num + most - self.last_ref - 1) % most;
            for back in (1..=missing.min(u32::from(sps.max_refs.max(1)))).rev() {
                let frame_num = (slice.frame_num + most - back) % most;
                self.slide(sps, frame_num, most);
                self.kept.push(Kept {
                    surface: None,
                    frame_num,
                    long: None,
                    counts: [i32::MIN; 2],
                });
                self.last_num = frame_num;
            }
        }
        let counts = self.counts(slice, sps, most);
        Kept {
            surface: Some(surface),
            frame_num: slice.frame_num,
            long: None,
            counts,
        }
    }

    fn counts(&mut self, slice: &Slice, sps: &Sps, most: u32) -> [i32; 2] {
        let clamp = |count: i64| i32::try_from(count.clamp(-(1 << 30), 1 << 30)).unwrap_or(0);
        if let OrderCount::Lsb(bits) = sps.count {
            if slice.idr {
                (self.msb, self.lsb) = (0, 0);
            }
            let whole = 1_i32 << bits;
            let lsb = i32::try_from(slice.lsb).unwrap_or(0);
            let msb = if lsb < self.lsb && self.lsb - lsb >= whole / 2 {
                self.msb.saturating_add(whole)
            } else if lsb > self.lsb && lsb - self.lsb > whole / 2 {
                self.msb.saturating_sub(whole)
            } else {
                self.msb
            };
            if slice.reference {
                (self.msb, self.lsb) = (msb, lsb);
            }
            let top = clamp(i64::from(msb) + i64::from(lsb));
            return [top, clamp(i64::from(top) + i64::from(slice.delta_bottom))];
        }
        let before = if self.dropped_all { 0 } else { self.offset };
        let last = if self.dropped_all { 0 } else { self.last_num };
        let offset = if slice.idr {
            0
        } else if last > slice.frame_num {
            before + i64::from(most)
        } else {
            before
        };
        self.offset = offset;
        let place = offset + i64::from(slice.frame_num);
        match &sps.count {
            OrderCount::Cycle {
                non_ref,
                bottom,
                refs,
                ..
            } => {
                let mut place = if refs.is_empty() { 0 } else { place };
                if !slice.reference && place > 0 {
                    place -= 1;
                }
                let mut expected = 0;
                if place > 0 {
                    let count = i64::try_from(refs.len()).unwrap_or(1);
                    let cycle: i64 = refs.iter().copied().map(i64::from).sum();
                    let within = usize::try_from((place - 1) % count).unwrap_or(0);
                    expected = (place - 1) / count * cycle;
                    expected += refs[..=within].iter().copied().map(i64::from).sum::<i64>();
                }
                if !slice.reference {
                    expected += i64::from(*non_ref);
                }
                let top = expected + i64::from(slice.deltas[0]);
                let below = top + i64::from(*bottom) + i64::from(slice.deltas[1]);
                [clamp(top), clamp(below)]
            }
            _ => [clamp(place * 2 - i64::from(!slice.reference)); 2],
        }
    }

    /// `PicNum` of a short-term picture, from `current`'s.
    fn number(kept: &Kept<S>, current: u32, most: u32) -> i64 {
        let number = i64::from(kept.frame_num);
        if kept.frame_num > current {
            number - i64::from(most)
        } else {
            number
        }
    }

    /// The two lists of `slice`, a slice of `current`.
    pub(crate) fn lists(
        &self,
        slice: &Slice,
        sps: &Sps,
        current: &Kept<S>,
    ) -> [Vec<Option<Kept<S>>>; 2] {
        if slice.kind == Kind::I {
            return [Vec::new(), Vec::new()];
        }
        let most = 1_u32 << sps.frame_num_bits;
        let number = |kept: &Kept<S>| Self::number(kept, slice.frame_num, most);
        let mut short: Vec<&Kept<S>> = self.kept.iter().filter(|k| k.long.is_none()).collect();
        let mut long: Vec<&Kept<S>> = self.kept.iter().filter(|k| k.long.is_some()).collect();
        long.sort_by_key(|kept| kept.long);
        let mut lists: [Vec<&Kept<S>>; 2] = if slice.kind == Kind::P {
            short.sort_by_key(|kept| std::cmp::Reverse(number(kept)));
            [[short, long].concat(), Vec::new()]
        } else {
            short.retain(|kept| kept.surface.is_some());
            short.sort_by_key(|kept| kept.count());
            let split = short.partition_point(|kept| kept.count() < current.count());
            let (before, after) = short.split_at(split);
            let before: Vec<_> = before.iter().rev().copied().collect();
            [
                [&before, after, &long].concat(),
                [after, &before, &long].concat(),
            ]
        };
        if lists[1].len() > 1 && lists[0] == lists[1] {
            lists[1].swap(0, 1);
        }
        let mut lists = lists.map(|list| list.into_iter().cloned().map(Some).collect::<Vec<_>>());
        for (list, (changes, &active)) in lists
            .iter_mut()
            .zip(slice.changes.iter().zip(&slice.active))
        {
            let active = usize::from(active);
            list.resize(active, None);
            let mut predicted = i64::from(slice.frame_num);
            for (place, &(operation, value)) in changes.iter().enumerate().take(active) {
                let found = if operation == 2 {
                    self.kept.iter().find(|kept| kept.long == Some(value))
                } else {
                    let step = i64::from(value) + 1;
                    predicted += if operation == 0 { -step } else { step };
                    predicted = predicted.rem_euclid(i64::from(most));
                    let wanted = if predicted > i64::from(slice.frame_num) {
                        predicted - i64::from(most)
                    } else {
                        predicted
                    };
                    let short = |kept: &&Kept<S>| kept.long.is_none() && number(kept) == wanted;
                    self.kept.iter().find(short)
                };
                let Some(found) = found.cloned() else {
                    continue;
                };
                // Put there, and taken from where it was after it.
                list.insert(place, Some(found.clone()));
                let again = list
                    .iter()
                    .enumerate()
                    .skip(place + 1)
                    .find(|(_, other)| other.as_ref() == Some(&found))
                    .map(|(again, _)| again);
                list.remove(again.unwrap_or(list.len() - 1));
            }
        }
        lists
    }

    /// Make room for one more by letting the oldest short-term one go
    /// (8.2.5.3).
    fn slide(&mut self, sps: &Sps, current: u32, most: u32) {
        while self.kept.len() >= usize::from(sps.max_refs.max(1)) {
            let oldest = self
                .kept
                .iter()
                .enumerate()
                .filter(|(_, kept)| kept.long.is_none())
                .min_by_key(|(_, kept)| Self::number(kept, current, most));
            let place = oldest.map_or(0, |(place, _)| place);
            self.kept.remove(place);
        }
    }

    /// Keep `current`, which is decoded, as its slices ask.
    pub(crate) fn finish(&mut self, mut current: Kept<S>, slice: &Slice, sps: &Sps) {
        self.dropped_all = false;
        self.last_num = slice.frame_num;
        if !slice.reference {
            return;
        }
        self.last_ref = slice.frame_num;
        let most = 1_u32 << sps.frame_num_bits;
        match &slice.marking {
            Marking::Idr { long } => current.long = long.then_some(0),
            Marking::Sliding => self.slide(sps, slice.frame_num, most),
            Marking::Marks(marks) => {
                for mark in marks {
                    self.mark(*mark, &mut current, most);
                }
                // A damaged stream could keep more than it says.
                self.slide(sps, slice.frame_num, most);
            }
        }
        self.kept.push(current);
    }

    fn mark(&mut self, mark: Mark, current: &mut Kept<S>, most: u32) {
        let frame_num = current.frame_num;
        let short = |back: u32| {
            let number = i64::from(frame_num) - i64::from(back) - 1;
            move |kept: &Kept<S>| {
                kept.long.is_none() && Self::number(kept, frame_num, most) == number
            }
        };
        match mark {
            Mark::DropShort(back) => {
                let drop = short(back);
                self.kept.retain(|kept| !drop(kept));
            }
            Mark::DropLong(number) => self.kept.retain(|kept| kept.long != Some(number)),
            Mark::MakeLong(back, index) => {
                let wanted = short(back);
                self.kept.retain(|kept| kept.long != Some(index));
                if let Some(kept) = self.kept.iter_mut().find(|kept| wanted(kept)) {
                    kept.long = Some(index);
                }
            }
            Mark::MostLong(count) => {
                self.kept
                    .retain(|kept| kept.long.is_none_or(|index| index < count));
            }
            Mark::DropAll => {
                self.kept.clear();
                // As if it were an IDR picture from now on.
                let first = current.count();
                current.counts = current.counts.map(|count| count.saturating_sub(first));
                current.frame_num = 0;
                (self.msb, self.lsb) = (0, current.counts[0]);
                (self.last_num, self.last_ref) = (0, 0);
                self.dropped_all = true;
            }
            Mark::CurrentLong(index) => {
                self.kept.retain(|kept| kept.long != Some(index));
                current.long = Some(index);
            }
        }
    }
}
