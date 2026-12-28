//! The pictures an HEVC stream keeps to predict others from (8.3.1 to
//! 8.3.4). `S` is where a picture is decoded.

use super::h264_slice::Kind;
use super::hevc::Sps;
use super::hevc_slice::Slice;

/// A picture kept, or the one being decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Kept<S> {
    pub(crate) surface: S,
    pub(crate) count: i32,
    pub(crate) long: bool,
}

/// What a picture predicts from: pictures before it, after it and
/// long-term ones, `None` for one that is not there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Set<S> {
    pub(crate) before: Vec<Option<Kept<S>>>,
    pub(crate) after: Vec<Option<Kept<S>>>,
    pub(crate) long: Vec<Option<Kept<S>>>,
}

impl<S: Clone + PartialEq> Set<S> {
    /// The two lists of `slice` (8.3.4).
    pub(crate) fn lists(&self, slice: &Slice) -> [Vec<Option<Kept<S>>>; 2] {
        let lists = match slice.kind {
            Kind::I => 0,
            Kind::P => 1,
            Kind::B => 2,
        };
        std::array::from_fn(|list| {
            let (first, second) = if list == 0 {
                (&self.before, &self.after)
            } else {
                (&self.after, &self.before)
            };
            let all: Vec<_> = first.iter().chain(second).chain(&self.long).collect();
            if list >= lists || all.is_empty() {
                return Vec::new();
            }
            let entry = |place: usize| match &slice.entries[list] {
                Some(entries) => usize::from(entries[place]),
                None => place % all.len(),
            };
            (0..usize::from(slice.active[list]))
                .map(|place| all.get(entry(place)).copied().cloned().flatten())
                .collect()
        })
    }
}

/// What the pictures of a stream leave behind.
#[derive(Debug)]
pub(crate) struct Refs<S> {
    pub(crate) kept: Vec<Kept<S>>,
    /// The count of the last picture of the lowest layer.
    last: i32,
    /// Pictures that lean on what is before the last start are left out.
    skips: bool,
    fresh: bool,
}

impl<S> Default for Refs<S> {
    fn default() -> Self {
        Self {
            kept: Vec::new(),
            last: 0,
            skips: true,
            fresh: true,
        }
    }
}

/// The unit types nothing before them is needed for.
pub(crate) const fn starts(unit: u8) -> bool {
    matches!(unit, 16..=23)
}

impl<S: Clone + PartialEq> Refs<S> {
    /// Start the picture `slice` is the first of, `layer` its temporal
    /// layer: its order count and what it predicts from. `None` for one
    /// that cannot be decoded, which leans on pictures before the start.
    pub(crate) fn start(&mut self, slice: &Slice, layer: u8, sps: &Sps) -> Option<(i32, Set<S>)> {
        let start = starts(slice.unit);
        // IDR and BLA pictures, and a CRA one with nothing before it.
        let anew = start && (slice.unit != 21 || self.fresh);
        if start {
            self.skips = anew;
        }
        if !start && self.fresh {
            return None;
        }
        self.fresh = false;
        // RASL pictures.
        if matches!(slice.unit, 8 | 9) && self.skips {
            return None;
        }
        let whole = 1_i32 << sps.lsb_bits;
        let lsb = i32::try_from(slice.lsb).ok()?;
        let msb = if anew {
            0
        } else {
            let last_lsb = self.last & (whole - 1);
            let msb = self.last - last_lsb;
            if lsb < last_lsb && last_lsb - lsb >= whole / 2 {
                msb.saturating_add(whole)
            } else if lsb > last_lsb && lsb - last_lsb > whole / 2 {
                msb.saturating_sub(whole)
            } else {
                msb
            }
        };
        let count = msb.saturating_add(lsb);
        // Not RADL, RASL nor a picture nothing of its layer refers to.
        if layer == 0 && !matches!(slice.unit, 6..=9 | 0 | 2 | 4 | 10 | 12 | 14) {
            self.last = count;
        }
        if anew {
            self.kept.clear();
        }
        Some((count, self.choose(slice, count, whole)))
    }

    /// Let go of the pictures `slice` does not name, and sort the others.
    fn choose(&mut self, slice: &Slice, count: i32, whole: i32) -> Set<S> {
        let mut named = Vec::new();
        let mut long = Vec::new();
        for &(lsb, cycles, used) in &slice.long {
            let lsb = i32::try_from(lsb).unwrap_or(0);
            let found = self.kept.iter().position(|kept| match cycles {
                None => kept.count & (whole - 1) == lsb,
                Some(cycles) => {
                    let back = i64::from(cycles) * i64::from(whole);
                    let base = i64::from(count - (count & (whole - 1)));
                    i64::from(kept.count) == base - back + i64::from(lsb)
                }
            });
            if let Some(found) = found {
                self.kept[found].long = true;
                named.push(self.kept[found].count);
            }
            if used {
                long.push(found.map(|found| self.kept[found].clone()));
            }
        }
        let mut side = |set: &[(i32, bool)]| {
            let mut out = Vec::new();
            for &(delta, used) in set {
                let wanted = count.saturating_add(delta);
                let found = self.kept.iter().find(|k| !k.long && k.count == wanted);
                named.extend(found.map(|found| found.count));
                if used {
                    out.push(found.cloned());
                }
            }
            out
        };
        let (before, after) = (side(&slice.short.before), side(&slice.short.after));
        self.kept.retain(|kept| named.contains(&kept.count));
        Set {
            before,
            after,
            long,
        }
    }

    /// Keep the picture that was decoded in `surface`.
    pub(crate) fn finish(&mut self, surface: S, count: i32) {
        // A damaged stream could keep more than there is room for.
        if self.kept.len() >= 15 {
            self.kept.remove(0);
        }
        self.kept.push(Kept {
            surface,
            count,
            long: false,
        });
    }
}
