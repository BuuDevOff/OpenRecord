//! What the outputs report while they run, for the transport bar's
//! indicators (`TASK.md` 11.6, ADR-0162): the video encoder's load, the
//! frames the program pipeline lost, and the free space the recorder's
//! watch last read.
//!
//! Like [`ResourceSnapshot`](super::ResourceSnapshot), every figure is
//! optional: an adapter reports only what it measured, and the UI shows
//! a dash, or leaves the indicator out, for the rest.

use crate::ports::volume_space::SpaceLevel;

/// Frames the program pipeline lost since the outputs started.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct DroppedFrames {
    /// Frames lost between the capture and the encoder.
    pub lost: u64,
    /// Frames the pipeline handled over the same span, the lost ones
    /// included: the share lost is `lost / frames`.
    pub frames: u64,
}

/// Free space on the volume a recording is written to, as the recorder's
/// space watch last read it (ADR-0063, ADR-0084).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FreeSpace {
    /// Bytes this user can still write.
    pub available: u64,
    /// Size of the volume as this user sees it.
    pub total: u64,
    /// The level of that space for the recording's write rate, under the
    /// limits set in Settings.
    pub level: SpaceLevel,
}

/// One reading of the outputs.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct OutputSnapshot {
    /// Load of the video encoder the outputs use since the previous
    /// sample, as a percentage (0 to 100): a hardware encoder's engine
    /// load. `None` when the adapter cannot read it. Never a GPU's
    /// overall load passed off as the encoder's. Readers then take the
    /// resource monitor's
    /// [`video_encode_percent`](super::ResourceSnapshot::video_encode_percent).
    pub encoder_load_percent: Option<f32>,
    /// Frames the program pipeline lost since the outputs started;
    /// `None` while no output runs or when the pipeline does not count
    /// them.
    pub dropped: Option<DroppedFrames>,
    /// Free space where the recording is written; `None` while no
    /// recording is watched (none runs, or its folder's space cannot be
    /// read).
    pub free_space: Option<FreeSpace>,
}

/// Reads what the outputs report. Called about once a second on a
/// background thread; it must never wait on a start or a stop.
pub trait OutputMeters: Send + Sync {
    /// The figures now.
    fn sample(&self) -> OutputSnapshot;
}

/// Outputs that report nothing: every indicator is a dash or left out.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoOutputMeters;

impl OutputMeters for NoOutputMeters {
    fn sample(&self) -> OutputSnapshot {
        OutputSnapshot::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outputs_that_report_nothing_give_no_figure() {
        let snapshot = NoOutputMeters.sample();
        assert_eq!(snapshot, OutputSnapshot::default());
        assert_eq!(snapshot.encoder_load_percent, None);
        assert_eq!(snapshot.dropped, None);
        assert_eq!(snapshot.free_space, None);
    }
}
