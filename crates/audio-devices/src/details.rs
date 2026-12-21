//! Endpoint details from the raw values a device system reports, free of
//! platform code so they are unit-tested everywhere (ADR-0113,
//! ADR-0137).
//!
//! WASAPI gives the physical device as the endpoint's container id (a
//! GUID shared by every endpoint of one device) and the shared-mode
//! periods through `IAudioClient3::GetSharedModeEnginePeriod`: a default,
//! a fundamental period, and the shortest and longest period, in frames
//! at the format passed in. Valid periods are multiples of the
//! fundamental one between the shortest and the longest. Without
//! `IAudioClient3` only the default device period is known, in 100 ns
//! units, and a shared-mode stream cannot ask for anything else.
//!
//! References:
//! <https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclient3-getsharedmodeengineperiod>,
//! <https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclient-getdeviceperiod>,
//! <https://learn.microsoft.com/en-us/windows-hardware/drivers/install/container-ids>.

use openrecord_application::ports::audio::{BufferSizeRange, PhysicalDeviceId};

/// The physical device of a container id given as a `u128` in the
/// `GUID::from_u128` layout (`data1` in the top 32 bits). The nil GUID
/// means the device system did not group the endpoint: `None`.
///
/// The id is written in braces and lowercase, so one device always gives
/// the same string. Endpoints of hardware built into the computer may all
/// share the computer's own container, and then count as one physical
/// device.
#[must_use]
pub fn physical_device_from_container(container: u128) -> Option<PhysicalDeviceId> {
    if container == 0 {
        return None;
    }
    let data1 = container >> 96;
    let data2 = (container >> 80) & 0xFFFF;
    let data3 = (container >> 64) & 0xFFFF;
    let data4_high = (container >> 48) & 0xFFFF;
    let data4_low = container & 0xFFFF_FFFF_FFFF;
    Some(PhysicalDeviceId::new(format!(
        "{{{data1:08x}-{data2:04x}-{data3:04x}-{data4_high:04x}-{data4_low:012x}}}"
    )))
}

/// The four periods `IAudioClient3::GetSharedModeEnginePeriod` reports,
/// in frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EnginePeriods {
    /// The period a stream gets when it asks for none.
    pub default_frames: u32,
    /// Every valid period is a multiple of this one.
    pub fundamental_frames: u32,
    /// Shortest period.
    pub min_frames: u32,
    /// Longest period.
    pub max_frames: u32,
}

/// The buffer sizes a shared-mode endpoint accepts, from its engine
/// periods at `sample_rate`. The shortest and longest periods are moved
/// onto multiples of the fundamental period; the fundamental period is
/// the step. `None` when the result is not a usable range (no rate, no
/// fundamental period, an empty range, or a default off the steps).
#[must_use]
pub fn shared_mode_range(sample_rate: u32, periods: EnginePeriods) -> Option<BufferSizeRange> {
    let step = periods.fundamental_frames;
    if step == 0 {
        return None;
    }
    let min = periods.min_frames.max(1).div_ceil(step).checked_mul(step)?;
    let max = periods.max_frames / step * step;
    let range = BufferSizeRange {
        sample_rate,
        min_frames: min,
        max_frames: max,
        step_frames: step,
        default_frames: periods.default_frames,
    };
    range.is_well_formed().then_some(range)
}

/// The single buffer size of a shared-mode endpoint that reports only its
/// default device period (`IAudioClient::GetDevicePeriod`, 100 ns units),
/// rounded to the nearest frame at `sample_rate`. `None` when the period
/// or the rate is zero or negative.
#[must_use]
pub fn default_period_range(sample_rate: u32, default_period_hns: i64) -> Option<BufferSizeRange> {
    let hns = u64::try_from(default_period_hns).ok().filter(|&h| h > 0)?;
    let frames = (u128::from(hns) * u128::from(sample_rate) + 5_000_000) / 10_000_000;
    let frames = u32::try_from(frames).ok().filter(|&f| f > 0)?;
    let range = BufferSizeRange {
        sample_rate,
        min_frames: frames,
        max_frames: frames,
        step_frames: 1,
        default_frames: frames,
    };
    range.is_well_formed().then_some(range)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_container_id_is_written_as_a_lowercase_guid_in_braces() {
        let id = physical_device_from_container(0x8c7e_d206_3f8a_4827_b3ab_ae9e_1fae_fc6c).unwrap();
        assert_eq!(id.0, "{8c7ed206-3f8a-4827-b3ab-ae9e1faefc6c}");
        let computer = physical_device_from_container(0xFFFF_FFFF_FFFF_FFFF).unwrap();
        assert_eq!(computer.0, "{00000000-0000-0000-ffff-ffffffffffff}");
        assert_eq!(physical_device_from_container(0), None);
    }

    #[test]
    fn engine_periods_give_the_range_with_the_fundamental_period_as_step() {
        // A low-latency endpoint at 48 kHz: a 10 ms default and steps of
        // 32 frames from 128 to 480 frames.
        let range = shared_mode_range(
            48_000,
            EnginePeriods {
                default_frames: 480,
                fundamental_frames: 32,
                min_frames: 128,
                max_frames: 480,
            },
        )
        .unwrap();
        assert_eq!(
            range,
            BufferSizeRange {
                sample_rate: 48_000,
                min_frames: 128,
                max_frames: 480,
                step_frames: 32,
                default_frames: 480,
            }
        );
        assert_eq!(range.check(160).unwrap().frames, 160);
        assert!(range.check(150).is_err());
    }

    #[test]
    fn a_driver_without_low_latency_reports_one_period() {
        let range = shared_mode_range(
            44_100,
            EnginePeriods {
                default_frames: 441,
                fundamental_frames: 441,
                min_frames: 441,
                max_frames: 441,
            },
        )
        .unwrap();
        assert_eq!((range.min_frames, range.max_frames), (441, 441));
        assert_eq!(range.default_size().frames, 441);
        assert!(range.check(440).is_err());
    }

    #[test]
    fn edges_off_the_fundamental_period_are_moved_onto_it() {
        let range = shared_mode_range(
            48_000,
            EnginePeriods {
                default_frames: 480,
                fundamental_frames: 48,
                min_frames: 100,
                max_frames: 1000,
            },
        )
        .unwrap();
        assert_eq!((range.min_frames, range.max_frames), (144, 960));
    }

    #[test]
    fn unusable_periods_give_no_range() {
        let good = EnginePeriods {
            default_frames: 480,
            fundamental_frames: 32,
            min_frames: 128,
            max_frames: 480,
        };
        for broken in [
            EnginePeriods::default(),
            EnginePeriods {
                fundamental_frames: 0,
                ..good
            },
            EnginePeriods {
                default_frames: 500,
                ..good
            },
            EnginePeriods {
                min_frames: 600,
                ..good
            },
            EnginePeriods {
                max_frames: 31,
                ..good
            },
            EnginePeriods {
                min_frames: u32::MAX,
                ..good
            },
        ] {
            assert_eq!(shared_mode_range(48_000, broken), None, "{broken:?}");
        }
        assert_eq!(shared_mode_range(0, good), None);
    }

    #[test]
    fn the_default_device_period_alone_gives_one_size() {
        // 10 ms at 48 kHz and at 44.1 kHz.
        let range = default_period_range(48_000, 100_000).unwrap();
        assert_eq!((range.min_frames, range.max_frames), (480, 480));
        assert_eq!(range.default_frames, 480);
        assert_eq!(
            default_period_range(44_100, 100_000).unwrap().min_frames,
            441
        );
        // 3 ms at 44.1 kHz is 132.3 frames, rounded to 132.
        assert_eq!(
            default_period_range(44_100, 30_000).unwrap().min_frames,
            132
        );
        assert_eq!(default_period_range(48_000, 0), None);
        assert_eq!(default_period_range(48_000, -1), None);
        assert_eq!(default_period_range(0, 100_000), None);
    }
}
