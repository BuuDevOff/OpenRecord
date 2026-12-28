//! The list of cameras and capture cards, and their modes.
//!
//! The list comes from sysfs and from what udev noted about each device:
//! neither opens the device, so it can be asked for again and again to
//! notice what is plugged in. Without udev's notes the node is opened to
//! ask what it is, which starts nothing.
//!
//! Names and identifiers are never logged or put in errors.

use std::fs;
use std::path::{Path, PathBuf};

use openrecord_application::ports::video_devices::{
    VideoDeviceError, VideoDeviceId, VideoDeviceInfo, VideoDeviceMode,
};
use openrecord_media_core::FrameRate;

use super::convert::format_of;
use super::device_error;
use super::sys::{Device, Offer};

const DEVICES: &str = "/sys/class/video4linux";
const UDEV: &str = "/run/udev/data";

/// Sizes proposed for a device that takes any in a range.
const SIZES: [(u32, u32); 9] = [
    (3840, 2160),
    (2560, 1440),
    (1920, 1080),
    (1600, 900),
    (1280, 720),
    (1024, 768),
    (800, 600),
    (640, 480),
    (320, 240),
];

/// Rates proposed for a device that takes any in a range.
const RATES: [u32; 7] = [120, 60, 50, 30, 25, 15, 10];

/// A device and the node it is opened by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Found {
    pub info: VideoDeviceInfo,
    pub node: PathBuf,
}

/// Every connected camera and capture card, in the order the system
/// numbered them.
pub(super) fn list() -> Vec<Found> {
    let Ok(entries) = fs::read_dir(DEVICES) else {
        // No video device was ever there.
        return Vec::new();
    };
    let mut nodes: Vec<(u32, String)> = entries
        .flatten()
        .filter_map(|entry| {
            let node = entry.file_name().into_string().ok()?;
            let number = node.strip_prefix("video")?.parse().ok()?;
            Some((number, node))
        })
        .collect();
    nodes.sort_unstable();
    nodes.iter().filter_map(|(_, node)| found(node)).collect()
}

fn found(node: &str) -> Option<Found> {
    let about = Path::new(DEVICES).join(node);
    let path = Path::new("/dev").join(node);
    let read = |name| {
        let text = fs::read_to_string(about.join(name)).ok()?;
        Some(text.trim().to_owned())
    };
    let notes = read("dev")
        .and_then(|number| fs::read_to_string(format!("{UDEV}/c{number}")).ok())
        .map_or_default(|text| Notes::of(&text));
    let captures = match notes.captures {
        Some(captures) => captures,
        None => Device::open(&path)
            .and_then(|device| device.captures_video())
            .unwrap_or(false),
    };
    captures.then(|| Found {
        info: VideoDeviceInfo {
            id: VideoDeviceId(notes.id(node)),
            name: read("name").unwrap_or_default(),
        },
        node: path,
    })
}

/// What udev noted about a device.
#[derive(Debug, Default, PartialEq, Eq)]
struct Notes {
    captures: Option<bool>,
    /// Its name by maker, model and serial number.
    by_id: Option<String>,
    /// Its name by the port it is plugged in.
    by_path: Option<String>,
    has_serial: bool,
}

impl Notes {
    fn of(text: &str) -> Self {
        let mut notes = Self::default();
        for line in text.lines() {
            if let Some(link) = line.strip_prefix("S:v4l/") {
                if link.starts_with("by-id/") {
                    notes.by_id = Some(link.to_owned());
                } else if link.starts_with("by-path/") {
                    notes.by_path = Some(link.to_owned());
                }
            } else if let Some(kinds) = line.strip_prefix("E:ID_V4L_CAPABILITIES=") {
                notes.captures = Some(kinds.split(':').any(|kind| kind == "capture"));
            } else if line.starts_with("E:ID_SERIAL_SHORT=") {
                notes.has_serial = true;
            }
        }
        notes
    }

    /// The identifier of the device at `node`: by its serial number, or
    /// else by its port, since two cameras of one model share the rest.
    fn id(self, node: &str) -> String {
        let (first, second) = if self.has_serial {
            (self.by_id, self.by_path)
        } else {
            (self.by_path, self.by_id)
        };
        let name = first.or(second).unwrap_or_else(|| node.to_owned());
        format!("v4l2:{name}")
    }
}

/// The node of the device `id`.
pub(super) fn node_of(id: &VideoDeviceId) -> Result<PathBuf, VideoDeviceError> {
    list()
        .into_iter()
        .find(|found| found.info.id == *id)
        .map(|found| found.node)
        .ok_or(VideoDeviceError::NotFound)
}

/// Every mode of `device`, without duplicates, in its own order.
pub(super) fn modes(device: &Device) -> Result<Vec<VideoDeviceMode>, VideoDeviceError> {
    let failed = |error| device_error("listing the modes", &error);
    let now = device.layout().ok().map(|now| (now.width, now.height));
    let rate_now = device.interval().ok().and_then(rate_of);
    let mut modes = Vec::new();
    for fourcc in device.formats().map_err(failed)? {
        let format = format_of(fourcc);
        for (width, height) in sizes(&device.sizes(fourcc).map_err(failed)?, now) {
            let intervals = device.intervals(fourcc, (width, height)).map_err(failed)?;
            for frame_rate in rates(&intervals, rate_now) {
                let mode = VideoDeviceMode {
                    width,
                    height,
                    frame_rate,
                    format,
                };
                if mode.is_valid() && !modes.contains(&mode) {
                    modes.push(mode);
                }
            }
        }
    }
    Ok(modes)
}

/// The sizes to propose of those offered; the present one when the device
/// lists none, as a capture card that follows its input.
fn sizes(offered: &Offer<(u32, u32)>, now: Option<(u32, u32)>) -> Vec<(u32, u32)> {
    match offered {
        Offer::These(sizes) if sizes.is_empty() => now.into_iter().collect(),
        Offer::These(sizes) => sizes.clone(),
        Offer::Range(least, most, step) => {
            let fits = |size: u32, least: u32, most: u32, step: u32| {
                (least..=most).contains(&size) && (size - least).is_multiple_of(step.max(1))
            };
            let mut sizes = vec![*most];
            sizes.extend(now);
            sizes.extend(SIZES);
            let mut proposed = Vec::new();
            for size in sizes {
                if fits(size.0, least.0, most.0, step.0)
                    && fits(size.1, least.1, most.1, step.1)
                    && !proposed.contains(&size)
                {
                    proposed.push(size);
                }
            }
            proposed
        }
    }
}

/// The rates to propose for the times between pictures that are offered;
/// the present one, or 30 a second, when the device lists none.
fn rates(offered: &Offer<(u32, u32)>, now: Option<FrameRate>) -> Vec<FrameRate> {
    match offered {
        Offer::These(intervals) if intervals.is_empty() => {
            vec![now.unwrap_or(FrameRate::FPS_30)]
        }
        Offer::These(intervals) => intervals.iter().copied().filter_map(rate_of).collect(),
        Offer::Range(least, most, _) => {
            // a/b <= 1/rate <= c/d, without dividing.
            let fits = |rate: u32| {
                let of = |(seconds, parts): (u32, u32)| {
                    (u64::from(seconds) * u64::from(rate), u64::from(parts))
                };
                let (least, most) = (of(*least), of(*most));
                least.0 <= least.1 && most.0 >= most.1
            };
            RATES
                .into_iter()
                .filter(|&rate| fits(rate))
                .map(|num| FrameRate { num, den: 1 })
                .collect()
        }
    }
}

/// The rate of one picture every `interval`, a fraction of a second.
fn rate_of((seconds, parts): (u32, u32)) -> Option<FrameRate> {
    let rate = FrameRate {
        num: parts,
        den: seconds,
    };
    (seconds != 0 && rate.is_valid()).then_some(rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEBCAM: &str = "S:v4l/by-path/pci-0000:00:14.0-usb-0:1:1.0-video-index0\n\
        S:v4l/by-id/usb-Maker_Model_1234-video-index0\n\
        I:1234\n\
        E:ID_V4L_VERSION=2\n\
        E:ID_V4L_CAPABILITIES=:capture:\n\
        E:ID_SERIAL_SHORT=1234\n";

    #[test]
    fn a_device_is_named_by_its_serial_number_or_its_port() {
        let notes = Notes::of(WEBCAM);
        assert_eq!(notes.captures, Some(true));
        assert_eq!(
            notes.id("video0"),
            "v4l2:by-id/usb-Maker_Model_1234-video-index0"
        );
        let twin = WEBCAM.replace("E:ID_SERIAL_SHORT=1234\n", "");
        assert_eq!(
            Notes::of(&twin).id("video0"),
            "v4l2:by-path/pci-0000:00:14.0-usb-0:1:1.0-video-index0"
        );
        assert_eq!(Notes::default().id("video3"), "v4l2:video3");
    }

    #[test]
    fn a_node_of_metadata_is_no_camera() {
        assert_eq!(Notes::of("E:ID_V4L_CAPABILITIES=:\n").captures, Some(false));
        assert_eq!(
            Notes::of("E:ID_V4L_CAPABILITIES=:video_output:\n").captures,
            Some(false)
        );
        assert_eq!(Notes::of("I:1\n").captures, None);
    }

    #[test]
    fn a_range_of_sizes_gives_the_usual_ones_that_fit() {
        let range = Offer::Range((160, 120), (1920, 1200), (16, 8));
        assert_eq!(
            sizes(&range, Some((1280, 800))),
            [
                (1920, 1200),
                (1280, 800),
                (1920, 1080),
                (1280, 720),
                (1024, 768),
                (800, 600),
                (640, 480),
                (320, 240)
            ]
        );
        assert_eq!(
            sizes(&Offer::These(Vec::new()), Some((1920, 1080))),
            [(1920, 1080)]
        );
        assert_eq!(sizes(&Offer::These(vec![(1, 2)]), None), [(1, 2)]);
    }

    #[test]
    fn a_rate_is_the_inverse_of_a_time() {
        let rate = |num, den| FrameRate { num, den };
        assert_eq!(
            rates(&Offer::These(vec![(1, 30), (1001, 60_000), (0, 5)]), None),
            [rate(30, 1), rate(60_000, 1001)]
        );
        // From a hundredth to a fifteenth of a second.
        assert_eq!(
            rates(&Offer::Range((1, 100), (1, 15), (1, 1)), None),
            [
                rate(60, 1),
                rate(50, 1),
                rate(30, 1),
                rate(25, 1),
                rate(15, 1)
            ]
        );
        assert_eq!(
            rates(&Offer::These(Vec::new()), Some(rate(50, 1))),
            [rate(50, 1)]
        );
        assert_eq!(rates(&Offer::These(Vec::new()), None), [FrameRate::FPS_30]);
    }
}
