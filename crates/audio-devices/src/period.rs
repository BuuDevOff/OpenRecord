//! How a shared-mode stream is initialised for the device period it was
//! asked for, free of platform code so it is unit-tested everywhere
//! (ADR-0201).
//!
//! A buffer size chosen in Settings is a device period: how many frames
//! the device hands over at once (ADR-0113). WASAPI has two ways to
//! initialise a shared-mode stream:
//!
//! - `IAudioClient::Initialize` with periodicity 0 takes a buffer
//!   duration, which is the capacity of the endpoint buffer, not its
//!   period: the stream runs at the period the engine already uses.
//! - `IAudioClient3::InitializeSharedAudioStream` takes a period in
//!   frames, a multiple of the fundamental period between the shortest
//!   and the longest one `GetSharedModeEnginePeriod` reports. Microsoft
//!   documents `AUDCLNT_STREAMFLAGS_EVENTCALLBACK` as the only stream
//!   flag it supports, so a loopback stream cannot ask for a period there.
//!
//! [`plan_shared_init`] picks one: the engine period closest to the one
//! asked when the endpoint is a capture endpoint that reports its engine
//! periods, the classic initialisation (with the 100 ms buffer every
//! stream used before) otherwise. [`falls_back`] says which failures of
//! the first are retried with the second on a fresh client.
//!
//! References:
//! <https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclient3-initializesharedaudiostream>,
//! <https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclient3-getsharedmodeengineperiod>,
//! <https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclient-initialize>.

use openrecord_application::ports::audio::{BufferSize, StreamMode};

use crate::details::{shared_mode_range, EnginePeriods};

/// Buffer duration of the classic initialisation, in 100 ns units
/// (100 ms). In event-driven shared mode packets still arrive every
/// device period; a larger buffer only gives the device thread more room
/// before data is lost.
pub const CLASSIC_BUFFER_HNS: i64 = 1_000_000;

/// How a shared-mode stream is initialised.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharedInit {
    /// `IAudioClient::Initialize` with this buffer duration (100 ns
    /// units) and periodicity 0: the stream runs at the period the
    /// engine uses now.
    Classic {
        /// Buffer duration, in 100 ns units.
        buffer_hns: i64,
    },
    /// `IAudioClient3::InitializeSharedAudioStream` with this period,
    /// in frames at the endpoint's mix rate.
    EnginePeriod {
        /// Period in frames.
        frames: u32,
    },
}

impl SharedInit {
    /// The classic initialisation every stream used before a period
    /// could be asked for.
    pub const CLASSIC: Self = Self::Classic {
        buffer_hns: CLASSIC_BUFFER_HNS,
    };
}

/// `frames` at `from_rate` expressed at `to_rate`, rounded to the
/// nearest frame. Unchanged when either rate is zero or they are equal.
#[must_use]
pub fn rescale_frames(frames: u32, from_rate: u32, to_rate: u32) -> u32 {
    if from_rate == 0 || to_rate == 0 || from_rate == to_rate {
        return frames;
    }
    let scaled =
        (u64::from(frames) * u64::from(to_rate) + u64::from(from_rate) / 2) / u64::from(from_rate);
    u32::try_from(scaled).unwrap_or(u32::MAX)
}

/// How to initialise a `mode` stream asked for `requested` (`None` for
/// the device's default) on an endpoint whose mix format runs at
/// `mix_rate` and whose engine periods are `engine` (`None` without
/// `IAudioClient3`, or when they cannot be read).
///
/// The asked period is moved to the mix rate, then to the closest period
/// the engine takes ([`BufferSizeRange::nearest`]). Without a request,
/// for a loopback stream, without engine periods or with periods that do
/// not make a usable range, the stream keeps the classic initialisation.
///
/// [`BufferSizeRange::nearest`]: openrecord_application::ports::audio::BufferSizeRange::nearest
#[must_use]
pub fn plan_shared_init(
    mode: StreamMode,
    requested: Option<BufferSize>,
    mix_rate: u32,
    engine: Option<EnginePeriods>,
) -> SharedInit {
    let (Some(requested), Some(engine)) = (requested, engine) else {
        return SharedInit::CLASSIC;
    };
    if mode == StreamMode::Loopback {
        return SharedInit::CLASSIC;
    }
    let Some(range) = shared_mode_range(mix_rate, engine) else {
        return SharedInit::CLASSIC;
    };
    let frames = rescale_frames(requested.frames, requested.sample_rate, mix_rate);
    range
        .nearest(frames)
        .map_or(SharedInit::CLASSIC, |size| SharedInit::EnginePeriod {
            frames: size.frames,
        })
}

/// `AUDCLNT_E_DEVICE_INVALIDATED`.
pub const AUDCLNT_E_DEVICE_INVALIDATED: u32 = 0x8889_0004;

/// Whether a failed `InitializeSharedAudioStream` (HRESULT `code`, as
/// its bits) is retried with the classic initialisation on a freshly
/// activated client. Every failure is, except a device that went away:
/// that one ends the open like any other lost device.
#[must_use]
pub const fn falls_back(code: u32) -> bool {
    code != AUDCLNT_E_DEVICE_INVALIDATED
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A low-latency endpoint at 48 kHz: a 10 ms default and steps of 32
    /// frames from 128 to 480 frames.
    fn low_latency() -> EnginePeriods {
        EnginePeriods {
            default_frames: 480,
            fundamental_frames: 32,
            min_frames: 128,
            max_frames: 480,
        }
    }

    fn size(frames: u32, sample_rate: u32) -> BufferSize {
        BufferSize {
            frames,
            sample_rate,
        }
    }

    #[test]
    fn a_capture_stream_gets_the_engine_period_it_asks_for() {
        assert_eq!(
            plan_shared_init(
                StreamMode::Capture,
                Some(size(256, 48_000)),
                48_000,
                Some(low_latency())
            ),
            SharedInit::EnginePeriod { frames: 256 }
        );
        assert_eq!(
            plan_shared_init(
                StreamMode::Capture,
                Some(size(480, 48_000)),
                48_000,
                Some(low_latency())
            ),
            SharedInit::EnginePeriod { frames: 480 },
            "the default period may be asked for too"
        );
    }

    #[test]
    fn a_period_the_engine_does_not_take_becomes_the_closest_it_takes() {
        let ask = |frames| {
            plan_shared_init(
                StreamMode::Capture,
                Some(size(frames, 48_000)),
                48_000,
                Some(low_latency()),
            )
        };
        assert_eq!(ask(64), SharedInit::EnginePeriod { frames: 128 });
        assert_eq!(ask(4096), SharedInit::EnginePeriod { frames: 480 });
        assert_eq!(ask(200), SharedInit::EnginePeriod { frames: 192 });
        assert_eq!(ask(208), SharedInit::EnginePeriod { frames: 192 }, "a tie");
        assert_eq!(ask(209), SharedInit::EnginePeriod { frames: 224 });
    }

    #[test]
    fn a_period_asked_at_another_rate_is_moved_to_the_mix_rate_first() {
        // 441 frames at 44.1 kHz is 10 ms: 480 frames at 48 kHz.
        assert_eq!(
            plan_shared_init(
                StreamMode::Capture,
                Some(size(441, 44_100)),
                48_000,
                Some(low_latency())
            ),
            SharedInit::EnginePeriod { frames: 480 }
        );
        assert_eq!(rescale_frames(128, 48_000, 44_100), 118);
        assert_eq!(rescale_frames(128, 0, 44_100), 128);
        assert_eq!(rescale_frames(u32::MAX, 1, 2), u32::MAX);
    }

    #[test]
    fn without_a_request_engine_periods_or_a_usable_range_the_classic_init_stays() {
        assert_eq!(
            plan_shared_init(StreamMode::Capture, None, 48_000, Some(low_latency())),
            SharedInit::CLASSIC
        );
        assert_eq!(
            plan_shared_init(StreamMode::Capture, Some(size(256, 48_000)), 48_000, None),
            SharedInit::CLASSIC,
            "no IAudioClient3: only the engine's period"
        );
        let broken = EnginePeriods {
            fundamental_frames: 0,
            ..low_latency()
        };
        assert_eq!(
            plan_shared_init(
                StreamMode::Capture,
                Some(size(256, 48_000)),
                48_000,
                Some(broken)
            ),
            SharedInit::CLASSIC
        );
        assert_eq!(
            SharedInit::CLASSIC,
            SharedInit::Classic {
                buffer_hns: 1_000_000
            }
        );
    }

    #[test]
    fn a_loopback_stream_never_asks_for_a_period() {
        assert_eq!(
            plan_shared_init(
                StreamMode::Loopback,
                Some(size(128, 48_000)),
                48_000,
                Some(low_latency())
            ),
            SharedInit::CLASSIC
        );
    }

    #[test]
    fn every_failure_but_a_lost_device_falls_back_to_the_classic_init() {
        for code in [
            0x8889_0020_u32, // AUDCLNT_E_INVALID_DEVICE_PERIOD
            0x8889_0028,     // AUDCLNT_E_ENGINE_PERIODICITY_LOCKED
            0x8007_0057,     // E_INVALIDARG
            0x8889_0008,     // AUDCLNT_E_UNSUPPORTED_FORMAT
        ] {
            assert!(falls_back(code), "{code:#x}");
        }
        assert!(!falls_back(AUDCLNT_E_DEVICE_INVALIDATED));
    }
}
