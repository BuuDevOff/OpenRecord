//! What a device backend knows about one endpoint beyond its listing:
//! the buffer sizes it accepts and the physical device it belongs to
//! (ADR-0113).
//!
//! A buffer size here is what a device hands over or takes at once, its
//! period: the delay it adds. It is not the capacity of the endpoint's
//! shared buffer (`StreamFormat::buffer_frames`), which may be much
//! longer without adding latency.
//!
//! Both are read without opening a stream. A backend that cannot tell
//! leaves them unknown; callers then refuse an explicit buffer size and
//! cannot match endpoints of one physical device.

use std::time::Duration;

use thiserror::Error;

/// Identifier of the physical device an endpoint belongs to, shared by
/// every endpoint of that device (the speakers and the microphone of one
/// USB headset, of one laptop). On Windows it would be the endpoint's
/// container id.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PhysicalDeviceId(pub String);

impl PhysicalDeviceId {
    /// Build an identifier.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }
}

/// A buffer size: frames per device period, at the endpoint's rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BufferSize {
    /// Frames per period.
    pub frames: u32,
    /// Frames per second of the endpoint.
    pub sample_rate: u32,
}

impl BufferSize {
    /// How long one period lasts.
    #[must_use]
    pub fn duration(&self) -> Duration {
        frames_to_duration(self.frames, self.sample_rate)
    }
}

/// `frames` at `sample_rate`, rounded down to the nanosecond. Zero when
/// the rate is zero.
#[must_use]
pub fn frames_to_duration(frames: u32, sample_rate: u32) -> Duration {
    if sample_rate == 0 {
        return Duration::ZERO;
    }
    let nanos = u64::from(frames) * 1_000_000_000 / u64::from(sample_rate);
    Duration::from_nanos(nanos)
}

/// The buffer sizes (periods) an endpoint accepts: every size from
/// `min_frames` to `max_frames` in steps of `step_frames`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BufferSizeRange {
    /// Frames per second of the endpoint.
    pub sample_rate: u32,
    /// Shortest buffer, in frames.
    pub min_frames: u32,
    /// Longest buffer, in frames.
    pub max_frames: u32,
    /// Accepted sizes are `min_frames + k * step_frames`; 1 accepts any
    /// size in the range.
    pub step_frames: u32,
    /// The size the device uses when none is asked for.
    pub default_frames: u32,
}

impl BufferSizeRange {
    /// Whether the range can be used: a rate, `0 < min <= max`, a step,
    /// and a default that the range accepts.
    #[must_use]
    pub fn is_well_formed(&self) -> bool {
        self.sample_rate > 0
            && self.min_frames > 0
            && self.min_frames <= self.max_frames
            && self.step_frames > 0
            && self.accepts(self.default_frames)
    }

    fn accepts(&self, frames: u32) -> bool {
        (self.min_frames..=self.max_frames).contains(&frames)
            && (frames - self.min_frames).is_multiple_of(self.step_frames.max(1))
    }

    /// The device's default size.
    #[must_use]
    pub fn default_size(&self) -> BufferSize {
        self.size(self.default_frames)
    }

    fn size(&self, frames: u32) -> BufferSize {
        BufferSize {
            frames,
            sample_rate: self.sample_rate,
        }
    }

    /// The accepted size closest to `frames` (the shorter one on a tie),
    /// or `None` when the range is not well formed.
    #[must_use]
    pub fn nearest(&self, frames: u32) -> Option<BufferSize> {
        if !self.is_well_formed() {
            return None;
        }
        let step = self.step_frames.max(1);
        let clamped = frames.clamp(self.min_frames, self.max_frames);
        let offset = clamped - self.min_frames;
        let below = self.min_frames + offset / step * step;
        let above = below.saturating_add(step);
        let frames = if above <= self.max_frames && above - clamped < clamped - below {
            above
        } else {
            below
        };
        Some(self.size(frames))
    }

    /// Check `frames` against the range.
    ///
    /// # Errors
    ///
    /// [`BufferSizeError::InvalidRange`] when the range is not well
    /// formed, [`BufferSizeError::TooShort`],
    /// [`BufferSizeError::TooLong`] or [`BufferSizeError::NotAStep`]
    /// otherwise, each with the size the device would accept.
    pub fn check(&self, frames: u32) -> Result<BufferSize, BufferSizeError> {
        if !self.is_well_formed() {
            return Err(BufferSizeError::InvalidRange);
        }
        if frames < self.min_frames {
            return Err(BufferSizeError::TooShort {
                frames,
                min: self.min_frames,
            });
        }
        if frames > self.max_frames {
            return Err(BufferSizeError::TooLong {
                frames,
                max: self.max_frames,
            });
        }
        if !self.accepts(frames) {
            return Err(BufferSizeError::NotAStep {
                frames,
                step: self.step_frames,
                min: self.min_frames,
                nearest: self.nearest(frames).map_or(self.min_frames, |s| s.frames),
            });
        }
        Ok(self.size(frames))
    }
}

/// Why a buffer size was refused.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BufferSizeError {
    /// Shorter than the device allows.
    #[error("{frames} frames is shorter than this device allows ({min} frames at least)")]
    TooShort {
        /// Asked size.
        frames: u32,
        /// Shortest accepted size.
        min: u32,
    },
    /// Longer than the device allows.
    #[error("{frames} frames is longer than this device allows ({max} frames at most)")]
    TooLong {
        /// Asked size.
        frames: u32,
        /// Longest accepted size.
        max: u32,
    },
    /// Between two sizes the device accepts.
    #[error(
        "this device takes buffers of {min} frames plus steps of {step}; \
         {frames} frames is not one of them, {nearest} frames is the closest"
    )]
    NotAStep {
        /// Asked size.
        frames: u32,
        /// Step between accepted sizes.
        step: u32,
        /// Shortest accepted size.
        min: u32,
        /// The accepted size closest to the one asked.
        nearest: u32,
    },
    /// The device does not say which sizes it accepts, so only its
    /// default can be used.
    #[error("this device does not report the buffer sizes it accepts; its default is used")]
    RangeUnknown,
    /// The device reported a range that cannot be used.
    #[error("this device reports buffer sizes that cannot be used")]
    InvalidRange,
    /// An input period longer than the engine's fixed latency: the mixer
    /// would render blocks before the input's packets arrive.
    #[error(
        "an input buffer of {period:?} is longer than the audio engine's latency of {latency:?}; \
         the mixer would play silence instead of this input"
    )]
    LongerThanEngineLatency {
        /// Duration of the asked period.
        period: Duration,
        /// The engine's fixed latency.
        latency: Duration,
    },
}

/// What a backend knows about one endpoint beyond
/// [`AudioEndpointInfo`](crate::ports::audio::AudioEndpointInfo). Each
/// part is `None` when the backend cannot tell.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EndpointDetails {
    /// The buffer sizes the endpoint accepts.
    pub buffer: Option<BufferSizeRange>,
    /// The physical device the endpoint belongs to.
    pub physical_device: Option<PhysicalDeviceId>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range() -> BufferSizeRange {
        BufferSizeRange {
            sample_rate: 48_000,
            min_frames: 128,
            max_frames: 2048,
            step_frames: 32,
            default_frames: 480,
        }
    }

    #[test]
    fn sizes_inside_the_range_on_a_step_are_accepted() {
        let range = range();
        assert!(range.is_well_formed());
        for frames in [128, 160, 480, 2048] {
            let size = range.check(frames).unwrap();
            assert_eq!(size.frames, frames);
            assert_eq!(size.sample_rate, 48_000);
        }
        assert_eq!(
            range.check(480).unwrap().duration(),
            Duration::from_millis(10)
        );
        assert_eq!(range.default_size().frames, 480);
    }

    #[test]
    fn sizes_outside_the_range_or_between_steps_are_refused_with_the_reason() {
        let range = range();
        assert_eq!(
            range.check(127),
            Err(BufferSizeError::TooShort {
                frames: 127,
                min: 128
            })
        );
        assert_eq!(
            range.check(2049),
            Err(BufferSizeError::TooLong {
                frames: 2049,
                max: 2048
            })
        );
        let error = range.check(500).unwrap_err();
        assert_eq!(
            error,
            BufferSizeError::NotAStep {
                frames: 500,
                step: 32,
                min: 128,
                nearest: 512
            }
        );
        assert_eq!(
            error.to_string(),
            "this device takes buffers of 128 frames plus steps of 32; \
             500 frames is not one of them, 512 frames is the closest"
        );
        assert_eq!(
            range.check(0).unwrap_err().to_string(),
            "0 frames is shorter than this device allows (128 frames at least)"
        );
    }

    #[test]
    fn the_nearest_size_is_clamped_and_on_a_step() {
        let range = range();
        assert_eq!(range.nearest(0).unwrap().frames, 128);
        assert_eq!(range.nearest(10_000).unwrap().frames, 2048);
        assert_eq!(range.nearest(143).unwrap().frames, 128);
        assert_eq!(
            range.nearest(144).unwrap().frames,
            128,
            "a tie goes to the shorter"
        );
        assert_eq!(range.nearest(145).unwrap().frames, 160);
        // The last step may be shorter than `step_frames`.
        let odd = BufferSizeRange {
            max_frames: 200,
            default_frames: 128,
            ..range
        };
        assert_eq!(odd.nearest(199).unwrap().frames, 192);
        assert_eq!(
            odd.check(200),
            Err(BufferSizeError::NotAStep {
                frames: 200,
                step: 32,
                min: 128,
                nearest: 192
            })
        );
    }

    #[test]
    fn a_malformed_range_refuses_every_size() {
        for broken in [
            BufferSizeRange {
                sample_rate: 0,
                ..range()
            },
            BufferSizeRange {
                min_frames: 0,
                ..range()
            },
            BufferSizeRange {
                min_frames: 4096,
                ..range()
            },
            BufferSizeRange {
                step_frames: 0,
                ..range()
            },
            BufferSizeRange {
                default_frames: 481,
                ..range()
            },
        ] {
            assert!(!broken.is_well_formed());
            assert_eq!(broken.check(480), Err(BufferSizeError::InvalidRange));
            assert_eq!(broken.nearest(480), None);
        }
    }

    /// A backend that only lists endpoints, to check the trait's
    /// default details.
    #[derive(Debug)]
    struct ListOnly;

    impl crate::ports::audio::AudioDeviceBackend for ListOnly {
        fn backend_id(&self) -> &'static str {
            "list-only"
        }

        fn enumerate(
            &self,
        ) -> Result<
            Vec<crate::ports::audio::AudioEndpointInfo>,
            crate::ports::audio::AudioDeviceError,
        > {
            use crate::ports::audio::{
                AudioEndpointId, AudioEndpointInfo, AudioFlow, EndpointState,
            };
            Ok(vec![AudioEndpointInfo {
                id: AudioEndpointId::new("speakers"),
                name: "Speakers".into(),
                flow: AudioFlow::Render,
                state: EndpointState::Active,
                is_default_console: true,
                is_default_communications: true,
                device_format: None,
            }])
        }

        fn open_loopback(
            &self,
            _render: &crate::ports::audio::AudioEndpointId,
        ) -> Result<
            Box<dyn crate::ports::audio::PendingAudioStream>,
            crate::ports::audio::AudioDeviceError,
        > {
            Err(crate::ports::audio::AudioDeviceError::Unsupported(
                "test".into(),
            ))
        }

        fn open_capture(
            &self,
            _capture: &crate::ports::audio::AudioEndpointId,
        ) -> Result<
            Box<dyn crate::ports::audio::PendingAudioStream>,
            crate::ports::audio::AudioDeviceError,
        > {
            Err(crate::ports::audio::AudioDeviceError::Unsupported(
                "test".into(),
            ))
        }

        fn subscribe(
            &self,
            _events: crossbeam_channel::Sender<crate::ports::audio::AudioDeviceEvent>,
        ) -> Result<
            Box<dyn crate::ports::audio::AudioDeviceSubscription>,
            crate::ports::audio::AudioDeviceError,
        > {
            Err(crate::ports::audio::AudioDeviceError::Unsupported(
                "test".into(),
            ))
        }
    }

    #[test]
    fn a_backend_that_cannot_tell_knows_nothing_of_a_listed_endpoint() {
        use crate::ports::audio::{AudioDeviceBackend, AudioDeviceError, AudioEndpointId};
        assert_eq!(
            ListOnly.endpoint_details(&AudioEndpointId::new("speakers")),
            Ok(EndpointDetails::default())
        );
        assert_eq!(
            ListOnly.endpoint_details(&AudioEndpointId::new("gone")),
            Err(AudioDeviceError::NotFound)
        );
    }

    #[test]
    fn frames_convert_to_durations() {
        assert_eq!(frames_to_duration(480, 48_000), Duration::from_millis(10));
        assert_eq!(frames_to_duration(441, 44_100), Duration::from_millis(10));
        assert_eq!(frames_to_duration(1, 48_000), Duration::from_nanos(20_833));
        assert_eq!(frames_to_duration(480, 0), Duration::ZERO);
    }
}
