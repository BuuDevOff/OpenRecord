//! Lock-free level meters (ADR-0019).
//!
//! The mixer thread is the only writer of each slot. Per channel it
//! raises the peak with `fetch_max` on the bits of a non-negative `f32`
//! (their integer order matches the float order), and adds the block
//! energy and sample count to monotonic fixed-point counters. A reader
//! swaps the peak to zero and differences the counters against its own
//! baseline, so a reader never resets what another reader needs and the
//! writer never waits. Readers may lock their own baseline; the mixer
//! never touches it.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use openrecord_application::ports::audio_engine::{
    AudioMeterSource, MeterReading, MeterTarget, SourceKey, MAX_METER_CHANNELS,
};

/// Fixed-point scale of the energy counters (2^32).
const ENERGY_SCALE: f64 = 4_294_967_296.0;

/// One meter.
#[derive(Debug, Default)]
pub struct MeterSlot {
    active: AtomicBool,
    master: AtomicBool,
    key: AtomicU64,
    channels: AtomicU32,
    peak_bits: [AtomicU32; MAX_METER_CHANNELS],
    energy: [AtomicU64; MAX_METER_CHANNELS],
    samples: AtomicU64,
    clipped: AtomicU64,
    blocks: AtomicU64,
}

/// Every meter of an engine: one per source slot, then the master.
#[derive(Debug)]
pub struct MeterBank {
    slots: Vec<MeterSlot>,
}

impl MeterBank {
    /// A bank with `source_slots` source meters and one master meter.
    #[must_use]
    pub fn new(source_slots: usize, master_channels: usize) -> Self {
        let slots: Vec<MeterSlot> = (0..=source_slots).map(|_| MeterSlot::default()).collect();
        let master = &slots[source_slots];
        master.active.store(true, Ordering::Relaxed);
        master.master.store(true, Ordering::Relaxed);
        master
            .channels
            .store(channel_count(master_channels), Ordering::Relaxed);
        Self { slots }
    }

    /// Index of the master meter.
    #[must_use]
    pub fn master_slot(&self) -> usize {
        self.slots.len() - 1
    }

    /// Attach source slot `slot` to `key` (control thread).
    pub fn activate_source(&self, slot: usize, key: SourceKey, channels: usize) {
        let meter = &self.slots[slot];
        meter.key.store(key.0, Ordering::Relaxed);
        meter
            .channels
            .store(channel_count(channels), Ordering::Relaxed);
        meter.active.store(true, Ordering::Release);
    }

    /// Detach source slot `slot` (control thread).
    pub fn deactivate_source(&self, slot: usize) {
        self.slots[slot].active.store(false, Ordering::Release);
    }

    /// Measure one planar block into `slot` (mixer thread). Does not
    /// allocate.
    pub fn write(&self, slot: usize, planar: &[Vec<f32>], frames: usize) {
        let meter = &self.slots[slot];
        let mut clipped = 0_u64;
        for (channel, samples) in planar.iter().take(MAX_METER_CHANNELS).enumerate() {
            let mut peak = 0.0_f32;
            let mut energy = 0.0_f64;
            for &sample in &samples[..frames] {
                let magnitude = sample.abs();
                if magnitude.is_nan() {
                    continue;
                }
                if magnitude >= 1.0 {
                    clipped += 1;
                }
                peak = peak.max(magnitude);
                energy += f64::from(sample) * f64::from(sample);
            }
            if peak.is_finite() {
                meter.peak_bits[channel].fetch_max(peak.to_bits(), Ordering::Relaxed);
            }
            if energy.is_finite() {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let fixed = (energy * ENERGY_SCALE).min(1.8e19) as u64;
                meter.energy[channel].fetch_add(fixed, Ordering::Relaxed);
            }
        }
        meter.samples.fetch_add(frames as u64, Ordering::Relaxed);
        meter.clipped.fetch_add(clipped, Ordering::Relaxed);
        meter.blocks.fetch_add(1, Ordering::Release);
    }
}

fn channel_count(channels: usize) -> u32 {
    u32::try_from(channels.min(MAX_METER_CHANNELS)).unwrap_or(0)
}

#[derive(Debug, Clone, Copy, Default)]
struct Baseline {
    energy: [u64; MAX_METER_CHANNELS],
    samples: u64,
    clipped: u64,
    blocks: u64,
}

/// A reader of a [`MeterBank`] with its own baseline.
#[derive(Debug)]
pub struct MeterReader {
    bank: Arc<MeterBank>,
    baselines: Mutex<Vec<Baseline>>,
}

impl MeterReader {
    /// A reader whose first read covers everything measured so far.
    #[must_use]
    pub fn new(bank: Arc<MeterBank>) -> Self {
        let baselines = Mutex::new(vec![Baseline::default(); bank.slots.len()]);
        Self { bank, baselines }
    }
}

fn to_db(linear: f64) -> f32 {
    if linear > 0.0 {
        #[allow(clippy::cast_possible_truncation)]
        let db = (20.0 * linear.log10()) as f32;
        db
    } else {
        f32::NEG_INFINITY
    }
}

impl AudioMeterSource for MeterReader {
    fn read(&self, out: &mut Vec<MeterReading>) {
        out.clear();
        let mut baselines = self
            .baselines
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        for (meter, baseline) in self.bank.slots.iter().zip(baselines.iter_mut()) {
            if !meter.active.load(Ordering::Acquire) {
                continue;
            }
            let blocks = meter.blocks.load(Ordering::Acquire);
            let samples = meter.samples.load(Ordering::Relaxed);
            let clipped = meter.clipped.load(Ordering::Relaxed);
            let channels = meter.channels.load(Ordering::Relaxed) as usize;
            let new_samples = samples.wrapping_sub(baseline.samples);
            let mut reading = MeterReading {
                target: if meter.master.load(Ordering::Relaxed) {
                    MeterTarget::Master
                } else {
                    MeterTarget::Source(SourceKey(meter.key.load(Ordering::Relaxed)))
                },
                channels: u8::try_from(channels).unwrap_or(0),
                peak_dbfs: [f32::NEG_INFINITY; MAX_METER_CHANNELS],
                rms_dbfs: [f32::NEG_INFINITY; MAX_METER_CHANNELS],
                clipped_samples: clipped.wrapping_sub(baseline.clipped),
                blocks: blocks.wrapping_sub(baseline.blocks),
            };
            for channel in 0..channels {
                let peak = f32::from_bits(meter.peak_bits[channel].swap(0, Ordering::Relaxed));
                reading.peak_dbfs[channel] = to_db(f64::from(peak));
                let energy = meter.energy[channel].load(Ordering::Relaxed);
                let delta = energy.wrapping_sub(baseline.energy[channel]);
                baseline.energy[channel] = energy;
                if new_samples > 0 {
                    #[allow(clippy::cast_precision_loss)]
                    let mean_square = delta as f64 / ENERGY_SCALE / new_samples as f64;
                    reading.rms_dbfs[channel] = to_db(mean_square.sqrt());
                }
            }
            baseline.samples = samples;
            baseline.clipped = clipped;
            baseline.blocks = blocks;
            out.push(reading);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::signal::sine;

    #[test]
    fn full_scale_sine_reads_minus_3_db_rms_and_0_db_peak() {
        let bank = Arc::new(MeterBank::new(1, 2));
        let reader = MeterReader::new(Arc::clone(&bank));
        let tone = sine(1000.0, 1.0, 48_000, 48_000);
        for block in tone.as_chunks::<480>().0 {
            let planar = vec![block.to_vec(), block.to_vec()];
            bank.write(bank.master_slot(), &planar, 480);
        }
        let mut readings = Vec::new();
        reader.read(&mut readings);
        assert_eq!(readings.len(), 1);
        let master = readings[0];
        assert_eq!(master.target, MeterTarget::Master);
        assert_eq!(master.blocks, 100);
        assert!(
            (master.rms_dbfs[0] + 3.0103).abs() < 0.1,
            "{}",
            master.rms_dbfs[0]
        );
        assert!(master.peak_dbfs[0].abs() < 0.01, "{}", master.peak_dbfs[0]);
        // Samples at exactly ±1.0 count as clipped.
        assert!(master.clipped_samples > 0);

        // A second read only covers what came after the first.
        reader.read(&mut readings);
        assert_eq!(readings[0].blocks, 0);
        assert_eq!(readings[0].peak_dbfs[0], f32::NEG_INFINITY);
    }

    #[test]
    fn hot_signals_are_measured_not_clipped() {
        let bank = Arc::new(MeterBank::new(2, 2));
        bank.activate_source(1, SourceKey(7), 2);
        let reader = MeterReader::new(Arc::clone(&bank));
        let block = vec![vec![2.0_f32; 480], vec![-0.5_f32; 480]];
        bank.write(1, &block, 480);
        let mut readings = Vec::new();
        reader.read(&mut readings);
        let source = readings
            .iter()
            .find(|r| r.target == MeterTarget::Source(SourceKey(7)))
            .unwrap();
        assert!((source.peak_dbfs[0] - 6.0206).abs() < 0.01);
        assert!((source.peak_dbfs[1] + 6.0206).abs() < 0.01);
        assert_eq!(source.clipped_samples, 480);
        bank.deactivate_source(1);
        reader.read(&mut readings);
        assert_eq!(readings.len(), 1);
    }
}
