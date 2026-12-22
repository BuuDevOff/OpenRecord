//! Video devices: mode negotiation, hotplug and reconnect (ADR-0108).
//!
//! Pure logic over the [`crate::ports::video_devices`] types; nothing here
//! talks to a device.
//!
//! - [`negotiate_mode`] picks the mode of a device that best fits a
//!   [`ModeRequest`], or says plainly why none does.
//! - [`diff_device_lists`] turns two device lists into added and removed
//!   events, for a backend that polls instead of being notified.
//! - [`VideoDeviceLink`] follows one chosen device through unplug and
//!   replug: it closes the session when the device goes, and reopens it
//!   with the last mode when the device with the same stable id is back.
//! - [`mode_choices`] and [`resolve_mode`] are what a video device
//!   source's settings offer: Automatic or a size and frame rate, the
//!   format negotiated (ADR-0164).
//! - [`VideoDeviceWatch`] polls the device list and [`follow_poll`] drives
//!   a link from each poll (ADR-0164).
//! - [`VideoDeviceFeeds`] runs the capture session of each device a scene
//!   shows, shared by every subscriber, and follows it through unplug and
//!   replug (ADR-0271). Asked for one device in two formats, it opens
//!   it once and lends the second view the picture of the first
//!   (ADR-0296).

#[cfg(test)]
pub(crate) mod fakes;
mod feed;
mod feeds;
mod holders;
mod link;
mod negotiation;
mod picker;
mod watch;

pub use feed::DeviceFeed;
pub use feeds::{DeviceProblem, VideoDeviceFeeds};
pub use link::{LinkAction, LinkProblem, LinkState, VideoDeviceLink};
pub use negotiation::{
    negotiate_mode, FormatRequest, ModeRequest, NegotiatedMode, NegotiationError,
    NegotiationPriority, RateRequest, SizeRequest,
};
pub use picker::{mode_choices, request_for, resolve_mode, ModeChoice, ResolvedMode};
pub use watch::{follow_poll, DevicePoll, VideoDeviceWatch};

use std::collections::HashSet;

use crate::ports::video_devices::{VideoDeviceEvent, VideoDeviceId, VideoDeviceInfo};

/// Events that turn the device list `before` into `after`: removals first,
/// then additions, each in list order. A device listed twice counts once.
#[must_use]
pub fn diff_device_lists(
    before: &[VideoDeviceInfo],
    after: &[VideoDeviceInfo],
) -> Vec<VideoDeviceEvent> {
    let old: HashSet<&VideoDeviceId> = before.iter().map(|d| &d.id).collect();
    let new: HashSet<&VideoDeviceId> = after.iter().map(|d| &d.id).collect();
    let mut seen = HashSet::new();
    let removed = before
        .iter()
        .filter(|d| !new.contains(&d.id))
        .filter(|d| seen.insert(&d.id))
        .map(|d| VideoDeviceEvent::Removed(d.id.clone()));
    let removed: Vec<_> = removed.collect();
    let added = after
        .iter()
        .filter(|d| !old.contains(&d.id))
        .filter(|d| seen.insert(&d.id))
        .map(|d| VideoDeviceEvent::Added(d.id.clone()));
    removed.into_iter().chain(added).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str) -> VideoDeviceInfo {
        VideoDeviceInfo {
            id: VideoDeviceId::new(id),
            name: "Webcam".to_owned(),
        }
    }

    #[test]
    fn same_lists_give_no_events() {
        let list = [device("a"), device("b")];
        assert_eq!(diff_device_lists(&list, &list), Vec::new());
    }

    #[test]
    fn removals_come_before_additions() {
        let before = [device("a"), device("b")];
        let after = [device("b"), device("c"), device("d")];
        assert_eq!(
            diff_device_lists(&before, &after),
            vec![
                VideoDeviceEvent::Removed(VideoDeviceId::new("a")),
                VideoDeviceEvent::Added(VideoDeviceId::new("c")),
                VideoDeviceEvent::Added(VideoDeviceId::new("d")),
            ]
        );
    }

    #[test]
    fn devices_with_the_same_name_are_told_apart_by_id() {
        let before = [device("usb-1")];
        let after = [device("usb-2")];
        assert_eq!(
            diff_device_lists(&before, &after),
            vec![
                VideoDeviceEvent::Removed(VideoDeviceId::new("usb-1")),
                VideoDeviceEvent::Added(VideoDeviceId::new("usb-2")),
            ]
        );
    }

    #[test]
    fn a_device_listed_twice_gives_one_event() {
        let after = [device("a"), device("a")];
        assert_eq!(
            diff_device_lists(&[], &after),
            vec![VideoDeviceEvent::Added(VideoDeviceId::new("a"))]
        );
    }
}
