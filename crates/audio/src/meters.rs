//! Lock-free level meters (ADR-0019, ADR-0021).
//!
//! The mixer thread is the only writer of each slot. Per channel it
//! raises the peak with `fetch_max` on the bits of a non-negative `f32`
//! (their integer order matches the float order), and adds the block
//! energy and sample count to monotonic fixed-point counters. A reader
//! swaps the peak to zero and differences the counters against its own
//! baseline, so a reader never resets what another reader needs and the
//! writer never waits. Readers may lock their own baseline; the mixer
//! never touches it.
//!
//! The graph compiler gives a slot to every node of a graph (inputs,
//! buses, tracks, destination mixes and processors). A slot changes target only while no graph
//! the mixer may still run writes to it; the control thread then resets
//! its counters and bumps its epoch, and each reader starts a new
//! baseline when it sees the epoch change.
//!
//! The same writes also advance each channel's ballistics (falling
//! peak, peak hold, RMS window) and latch a clip flag per channel, in
//! sample time; [`MeterLevelsReader`] publishes them as
//! [`AudioMeterLevels`](openrecord_application::ports::audio_meters::AudioMeterLevels)
//! (TASK.md 6.1q, 6.5).

mod levels;

pub use levels::MeterLevelsReader;

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use openrecord_application::ports::audio_engine::{
    AudioMeterSource, MeterReading, MeterTarget, SourceKey, MAX_METER_CHANNELS,
};
use openrecord_domain::audio_routing::{BusId, ProcessorId};
use openrecord_domain::ids::{AudioTrackId, DestinationId};

/// Fixed-point scale of the energy counters (2^32).
const ENERGY_SCALE: f64 = 4_294_967_296.0;

/// One meter.
#[derive(Debug, Default)]
pub struct MeterSlot {
    active: AtomicBool,
    epoch: AtomicU64,
    kind: AtomicU8,
    id: AtomicU64,
    channels: AtomicU32,
    peak_bits: [AtomicU32; MAX_METER_CHANNELS],
    energy: [AtomicU64; MAX_METER_CHANNELS],
    samples: AtomicU64,
    clipped: AtomicU64,
    blocks: AtomicU64,
    ballistics: [levels::Ballistics; MAX_METER_CHANNELS],
    /// One bit per channel that reached full scale; cleared by readers.
    clip_latch: AtomicU8,
}

fn encode(target: MeterTarget) -> (u8, u64) {
    match target {
        MeterTarget::Source(key) => (1, key.0),
        MeterTarget::Bus(id) => (3, id.get()),
        MeterTarget::Track(id) => (4, id.get()),
        MeterTarget::Destination(id) => (5, id.get()),
        MeterTarget::Processor(id) => (6, id.get()),
        // `Master` and any later target.
        _ => (2, 0),
    }
}

fn decode(kind: u8, id: u64) -> MeterTarget {
    match kind {
        1 => MeterTarget::Source(SourceKey(id)),
        3 => MeterTarget::Bus(BusId::from_raw(id)),
        4 => MeterTarget::Track(AudioTrackId::from_raw(id)),
        5 => MeterTarget::Destination(DestinationId::from_raw(id)),
        6 => MeterTarget::Processor(ProcessorId::from_raw(id)),
        _ => MeterTarget::Master,
    }
}

/// Every meter of an engine.
#[derive(Debug)]
pub struct MeterBank {
    slots: Vec<MeterSlot>,
}

impl MeterBank {
    /// A bank of `slots` inactive meters.
    #[must_use]
    pub fn new(slots: usize) -> Self {
        Self {
            slots: (0..slots).map(|_| MeterSlot::default()).collect(),
        }
    }

    /// Number of slots.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    /// Bytes held by the bank.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.slots.len() * std::mem::size_of::<MeterSlot>()
    }

    /// Start measuring `target` in `slot` from zero (control thread). The
    /// mixer must not be writing the slot: the graph compiler only
    /// reuses a slot once no running graph refers to it.
    pub fn activate(&self, slot: usize, target: MeterTarget, channels: usize) {
        let Some(meter) = self.slots.get(slot) else {
            return;
        };
        meter.active.store(false, Ordering::Release);
        for (peak, energy) in meter.peak_bits.iter().zip(&meter.energy) {
            peak.store(0, Ordering::Relaxed);
            energy.store(0, Ordering::Relaxed);
        }
        meter.samples.store(0, Ordering::Relaxed);
        meter.clipped.store(0, Ordering::Relaxed);
        meter.blocks.store(0, Ordering::Relaxed);
        for ballistics in &meter.ballistics {
            ballistics.reset();
        }
        meter.clip_latch.store(0, Ordering::Relaxed);
        let (kind, id) = encode(target);
        meter.kind.store(kind, Ordering::Relaxed);
        meter.id.store(id, Ordering::Relaxed);
        meter
            .channels
            .store(channel_count(channels), Ordering::Relaxed);
        meter.epoch.fetch_add(1, Ordering::Relaxed);
        meter.active.store(true, Ordering::Release);
    }

    /// Stop reporting `slot` (control thread).
    pub fn deactivate(&self, slot: usize) {
        if let Some(meter) = self.slots.get(slot) {
            meter.active.store(false, Ordering::Release);
        }
    }

    /// Measure one planar block (`channels` runs of `frames` samples)
    /// into `slot` (mixer thread). Does not allocate.
    pub fn write(&self, slot: usize, planar: &[f32], channels: usize, frames: usize) {
        let Some(meter) = self.slots.get(slot) else {
            return;
        };
        let mut clipped = 0_u64;
        for (channel, samples) in planar
            .chunks_exact(frames)
            .take(channels.min(MAX_METER_CHANNELS))
            .enumerate()
        {
            let mut peak = 0.0_f32;
            let mut energy = 0.0_f64;
            let mut channel_clipped = 0_u64;
            for &sample in samples {
                let magnitude = sample.abs();
                if magnitude.is_nan() {
                    continue;
                }
                if magnitude >= 1.0 {
                    channel_clipped += 1;
                }
                peak = peak.max(magnitude);
                energy += f64::from(sample) * f64::from(sample);
            }
            clipped += channel_clipped;
            if channel_clipped > 0 {
                meter.clip_latch.fetch_or(1 << channel, Ordering::Relaxed);
            }
            if peak.is_finite() {
                meter.peak_bits[channel].fetch_max(peak.to_bits(), Ordering::Relaxed);
            }
            if energy.is_finite() {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let fixed = (energy * ENERGY_SCALE).min(1.8e19) as u64;
                meter.energy[channel].fetch_add(fixed, Ordering::Relaxed);
            }
            #[allow(clippy::cast_precision_loss)]
            let mean_square = (energy.is_finite() && frames > 0).then(|| energy / frames as f64);
            meter.ballistics[channel].update(peak, mean_square, frames);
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
    epoch: u64,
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
            let epoch = meter.epoch.load(Ordering::Relaxed);
            if epoch != baseline.epoch {
                *baseline = Baseline {
                    epoch,
                    ..Baseline::default()
                };
            }
            let blocks = meter.blocks.load(Ordering::Acquire);
            let samples = meter.samples.load(Ordering::Relaxed);
            let clipped = meter.clipped.load(Ordering::Relaxed);
            let channels = meter.channels.load(Ordering::Relaxed) as usize;
            // A slot re-targeted while this read was running: start over.
            if samples < baseline.samples || blocks < baseline.blocks {
                *baseline = Baseline {
                    epoch,
                    ..Baseline::default()
                };
            }
            let new_samples = samples - baseline.samples;
            let mut reading = MeterReading {
                target: decode(
                    meter.kind.load(Ordering::Relaxed),
                    meter.id.load(Ordering::Relaxed),
                ),
                channels: u8::try_from(channels).unwrap_or(0),
                peak_dbfs: [f32::NEG_INFINITY; MAX_METER_CHANNELS],
                rms_dbfs: [f32::NEG_INFINITY; MAX_METER_CHANNELS],
                clipped_samples: clipped.saturating_sub(baseline.clipped),
                blocks: blocks - baseline.blocks,
            };
            for channel in 0..channels {
                let peak = f32::from_bits(meter.peak_bits[channel].swap(0, Ordering::Relaxed));
                reading.peak_dbfs[channel] = to_db(f64::from(peak));
                let energy = meter.energy[channel].load(Ordering::Relaxed);
                // The sum may wrap after hours at high levels; the
                // difference between two reads stays right.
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

    fn planar(left: &[f32], right: &[f32]) -> Vec<f32> {
        left.iter().chain(right).copied().collect()
    }

    #[test]
    fn every_target_reads_back_as_itself() {
        for target in [
            MeterTarget::Source(SourceKey(7)),
            MeterTarget::Master,
            MeterTarget::Bus(BusId::from_raw(8)),
            MeterTarget::Track(AudioTrackId::from_raw(9)),
            MeterTarget::Destination(DestinationId::from_raw(10)),
            MeterTarget::Processor(ProcessorId::from_raw(11)),
        ] {
            let (kind, id) = encode(target);
            assert_eq!(decode(kind, id), target);
        }
    }

    #[test]
    fn full_scale_sine_reads_minus_3_db_rms_and_0_db_peak() {
        let bank = Arc::new(MeterBank::new(2));
        bank.activate(1, MeterTarget::Master, 2);
        let reader = MeterReader::new(Arc::clone(&bank));
        let tone = sine(1000.0, 1.0, 48_000, 48_000);
        for block in tone.as_chunks::<480>().0 {
            bank.write(1, &planar(block, block), 2, 480);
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
        let bank = Arc::new(MeterBank::new(2));
        bank.activate(1, MeterTarget::Source(SourceKey(7)), 2);
        let reader = MeterReader::new(Arc::clone(&bank));
        bank.write(1, &planar(&[2.0_f32; 480], &[-0.5_f32; 480]), 2, 480);
        let mut readings = Vec::new();
        reader.read(&mut readings);
        let source = readings
            .iter()
            .find(|r| r.target == MeterTarget::Source(SourceKey(7)))
            .unwrap();
        assert!((source.peak_dbfs[0] - 6.0206).abs() < 0.01);
        assert!((source.peak_dbfs[1] + 6.0206).abs() < 0.01);
        assert_eq!(source.clipped_samples, 480);
        bank.deactivate(1);
        reader.read(&mut readings);
        assert_eq!(readings.len(), 0);
    }

    #[test]
    fn a_reused_slot_starts_a_new_measurement_for_every_reader() {
        let bank = Arc::new(MeterBank::new(1));
        let reader = MeterReader::new(Arc::clone(&bank));
        let mut readings = Vec::new();
        bank.activate(0, MeterTarget::Track(AudioTrackId::from_raw(1)), 2);
        for _ in 0..10 {
            bank.write(0, &[0.5_f32; 960], 2, 480);
        }
        reader.read(&mut readings);
        assert_eq!(readings[0].blocks, 10);
        bank.deactivate(0);
        bank.activate(0, MeterTarget::Bus(BusId::from_raw(3)), 1);
        bank.write(0, &[0.25_f32; 480], 1, 480);
        reader.read(&mut readings);
        assert_eq!(readings.len(), 1);
        assert_eq!(readings[0].target, MeterTarget::Bus(BusId::from_raw(3)));
        assert_eq!(readings[0].blocks, 1);
        assert_eq!(readings[0].channels, 1);
        assert!((readings[0].rms_dbfs[0] + 12.04).abs() < 0.01);
    }
}
