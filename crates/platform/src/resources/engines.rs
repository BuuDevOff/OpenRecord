//! What a graphics card's engines do for a process, as every system tells
//! it.

#[cfg(any(windows, target_os = "linux", test))]
use openrecord_application::ports::resources::GpuEngine;

/// How busy a process keeps the GPU's engines, in percent: the busiest
/// engine of each type, as Task Manager's per-engine figures.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ProcessEngines {
    /// `3D`: drawing, and most compute and scaling work.
    pub three_d: f32,
    /// `Copy`: transfers.
    pub copy: f32,
    /// `VideoEncode`, and the `Video Codec` engines that encode and decode.
    pub video_encode: f32,
    /// `VideoDecode`.
    pub video_decode: f32,
    /// The busiest engine of any other type.
    pub other: f32,
}

impl ProcessEngines {
    /// The load of the busiest engine.
    #[cfg(target_os = "linux")]
    pub(crate) fn most(self) -> f32 {
        [
            self.three_d,
            self.copy,
            self.video_encode,
            self.video_decode,
            self.other,
        ]
        .into_iter()
        .fold(0.0, f32::max)
    }

    /// The busier of two cards, engine by engine.
    #[cfg(target_os = "linux")]
    pub(crate) fn with(self, other: Self) -> Self {
        Self {
            three_d: self.three_d.max(other.three_d),
            copy: self.copy.max(other.copy),
            video_encode: self.video_encode.max(other.video_encode),
            video_decode: self.video_decode.max(other.video_decode),
            other: self.other.max(other.other),
        }
    }

    /// The engine this process gives the most work, when it gives any and
    /// its type is a known one.
    #[cfg(any(windows, target_os = "linux", test))]
    pub(crate) fn busiest(self) -> Option<GpuEngine> {
        [
            (self.three_d, Some(GpuEngine::ThreeD)),
            (self.video_encode, Some(GpuEngine::VideoEncode)),
            (self.video_decode, Some(GpuEngine::VideoDecode)),
            (self.copy, Some(GpuEngine::Copy)),
            (self.other, None),
        ]
        .into_iter()
        .filter(|(load, _)| *load > 0.0)
        // The first of equal ones.
        .reduce(|most, next| if next.0 > most.0 { next } else { most })
        .and_then(|(_, engine)| engine)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_busiest_engine_is_named_when_it_works_and_is_known() {
        let idle = ProcessEngines::default();
        assert_eq!(idle.busiest(), None);
        let recording = ProcessEngines {
            three_d: 3.1,
            video_encode: 38.0,
            ..idle
        };
        assert_eq!(recording.busiest(), Some(GpuEngine::VideoEncode));
        let unknown = ProcessEngines {
            three_d: 3.0,
            other: 9.0,
            ..idle
        };
        assert_eq!(unknown.busiest(), None);
    }
}
