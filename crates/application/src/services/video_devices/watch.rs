//! Polling the device list and driving links from it (ADR-0108,
//! ADR-0164).
//!
//! No backend notifies Open Record of hotplug yet, so the device list is
//! polled: [`VideoDeviceWatch::poll`] lists the devices (attributes only,
//! no device is activated) and turns the change since the last poll into
//! events. [`follow_poll`] feeds a poll to one [`VideoDeviceLink`] and
//! carries out the mode reads it asks for, which are catalog work, so the
//! caller only opens and closes sessions. A notification source can later
//! produce the same events without changing the links.

use crate::ports::video_devices::{
    VideoDeviceCatalog, VideoDeviceError, VideoDeviceEvent, VideoDeviceInfo,
};

use super::diff_device_lists;
use super::link::{LinkAction, VideoDeviceLink};

/// Mode reads one [`follow_poll`] carries out at most. A link asks for one
/// read per poll; the bound only guards against a link that would ask
/// forever.
const MAX_READS_PER_POLL: usize = 4;

/// One poll of the device list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevicePoll {
    /// The devices listed now, in the backend's order.
    pub devices: Vec<VideoDeviceInfo>,
    /// What changed since the previous successful poll: removals first.
    /// Empty on the first poll, which is the baseline.
    pub events: Vec<VideoDeviceEvent>,
}

/// The device list as last polled.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VideoDeviceWatch {
    last: Option<Vec<VideoDeviceInfo>>,
}

impl VideoDeviceWatch {
    /// A watch that has not polled yet.
    #[must_use]
    pub const fn new() -> Self {
        Self { last: None }
    }

    /// The devices of the last successful poll, if any.
    #[must_use]
    pub fn devices(&self) -> Option<&[VideoDeviceInfo]> {
        self.last.as_deref()
    }

    /// List the devices and the change since the last successful poll.
    ///
    /// # Errors
    ///
    /// The catalog's error; the last list is kept, so the next successful
    /// poll reports everything that changed meanwhile.
    pub fn poll(
        &mut self,
        catalog: &dyn VideoDeviceCatalog,
    ) -> Result<DevicePoll, VideoDeviceError> {
        let devices = catalog.devices()?;
        let events = self
            .last
            .as_deref()
            .map_or_else(Vec::new, |before| diff_device_lists(before, &devices));
        self.last = Some(devices.clone());
        Ok(DevicePoll { devices, events })
    }
}

/// Feed `poll` to `link`: its events first, then its list (which notices
/// a session lost while the device stays listed). Mode reads the link asks
/// for are carried out through `catalog`; the session actions left
/// ([`LinkAction::Close`] and [`LinkAction::Open`]) are returned in order
/// for the caller.
pub fn follow_poll(
    link: &mut VideoDeviceLink,
    poll: &DevicePoll,
    catalog: &dyn VideoDeviceCatalog,
) -> Vec<LinkAction> {
    let mut actions = Vec::new();
    let mut reads = 0;
    let steps = poll
        .events
        .iter()
        .map(Step::Event)
        .chain(std::iter::once(Step::List));
    for step in steps {
        let mut action = match step {
            Step::Event(event) => link.on_device_event(event),
            Step::List => link.on_device_list(&poll.devices),
        };
        while let LinkAction::ReadModes(id) = &action {
            if reads == MAX_READS_PER_POLL {
                break;
            }
            reads += 1;
            let id = id.clone();
            action = match catalog.modes(&id) {
                Ok(modes) => link.on_modes(&id, &modes),
                Err(error) => link.on_modes_failed(&id, &error),
            };
        }
        if matches!(action, LinkAction::Close | LinkAction::Open { .. }) {
            actions.push(action);
        }
    }
    actions
}

/// One thing [`follow_poll`] feeds to the link.
enum Step<'a> {
    Event(&'a VideoDeviceEvent),
    List,
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use openrecord_media_core::FrameRate;

    use super::*;
    use crate::ports::video_devices::{DevicePixelFormat, VideoDeviceId, VideoDeviceMode};
    use crate::services::video_devices::{LinkProblem, LinkState, ModeRequest};

    /// A catalog whose devices and modes the test sets, counting reads.
    #[derive(Debug)]
    struct FakeCatalog {
        devices: Mutex<Result<Vec<VideoDeviceInfo>, VideoDeviceError>>,
        modes: Mutex<Result<Vec<VideoDeviceMode>, VideoDeviceError>>,
        reads: Mutex<usize>,
    }

    impl VideoDeviceCatalog for FakeCatalog {
        fn backend_id(&self) -> &'static str {
            "fake"
        }

        fn devices(&self) -> Result<Vec<VideoDeviceInfo>, VideoDeviceError> {
            self.devices.lock().unwrap().clone()
        }

        fn modes(&self, _: &VideoDeviceId) -> Result<Vec<VideoDeviceMode>, VideoDeviceError> {
            *self.reads.lock().unwrap() += 1;
            self.modes.lock().unwrap().clone()
        }
    }

    fn cam(id: &str) -> VideoDeviceInfo {
        VideoDeviceInfo {
            id: VideoDeviceId::new(id),
            name: "Webcam".to_owned(),
        }
    }

    fn hd() -> VideoDeviceMode {
        VideoDeviceMode {
            width: 1280,
            height: 720,
            frame_rate: FrameRate::FPS_30,
            format: DevicePixelFormat::Nv12,
        }
    }

    fn catalog(devices: &[&str]) -> FakeCatalog {
        FakeCatalog {
            devices: Mutex::new(Ok(devices.iter().map(|id| cam(id)).collect())),
            modes: Mutex::new(Ok(vec![hd()])),
            reads: Mutex::new(0),
        }
    }

    fn plug(catalog: &FakeCatalog, devices: &[&str]) {
        *catalog.devices.lock().unwrap() = Ok(devices.iter().map(|id| cam(id)).collect());
    }

    fn open_action() -> LinkAction {
        LinkAction::Open {
            id: VideoDeviceId::new("a"),
            mode: hd(),
            mode_changed: false,
            close_current: false,
        }
    }

    /// A link running `a`, stable.
    fn running() -> VideoDeviceLink {
        let mut link = VideoDeviceLink::new(ModeRequest::default());
        link.select(cam("a"), &[hd()]).unwrap();
        link.on_opened();
        link.on_session_stable();
        link
    }

    #[test]
    fn the_first_poll_is_the_baseline_and_later_ones_give_changes() {
        let fake = catalog(&["a", "b"]);
        let mut watch = VideoDeviceWatch::new();
        assert_eq!(watch.devices(), None);
        let first = watch.poll(&fake).unwrap();
        assert_eq!(first.events, Vec::new());
        assert_eq!(first.devices, vec![cam("a"), cam("b")]);
        plug(&fake, &["b", "c"]);
        assert_eq!(
            watch.poll(&fake).unwrap().events,
            vec![
                VideoDeviceEvent::Removed(VideoDeviceId::new("a")),
                VideoDeviceEvent::Added(VideoDeviceId::new("c")),
            ]
        );
        assert_eq!(watch.devices(), Some(&[cam("b"), cam("c")][..]));
    }

    #[test]
    fn a_failed_poll_keeps_the_last_list() {
        let fake = catalog(&["a"]);
        let mut watch = VideoDeviceWatch::new();
        watch.poll(&fake).unwrap();
        *fake.devices.lock().unwrap() = Err(VideoDeviceError::Unsupported);
        assert_eq!(watch.poll(&fake), Err(VideoDeviceError::Unsupported));
        assert_eq!(watch.devices(), Some(&[cam("a")][..]));
        plug(&fake, &[]);
        assert_eq!(
            watch.poll(&fake).unwrap().events,
            vec![VideoDeviceEvent::Removed(VideoDeviceId::new("a"))]
        );
    }

    #[test]
    fn unplug_and_replug_close_then_reopen_through_polls() {
        let fake = catalog(&["a"]);
        let mut watch = VideoDeviceWatch::new();
        let mut link = running();
        let poll = watch.poll(&fake).unwrap();
        assert_eq!(follow_poll(&mut link, &poll, &fake), Vec::new());

        plug(&fake, &[]);
        let poll = watch.poll(&fake).unwrap();
        assert_eq!(
            follow_poll(&mut link, &poll, &fake),
            vec![LinkAction::Close]
        );
        assert!(matches!(link.state(), LinkState::Lost { .. }));
        // Still gone: nothing to do, nothing read.
        let poll = watch.poll(&fake).unwrap();
        assert_eq!(follow_poll(&mut link, &poll, &fake), Vec::new());
        assert_eq!(*fake.reads.lock().unwrap(), 0);

        plug(&fake, &["a"]);
        let poll = watch.poll(&fake).unwrap();
        // The replug and the list both see it back; the modes are read once.
        assert_eq!(follow_poll(&mut link, &poll, &fake), vec![open_action()]);
        assert_eq!(*fake.reads.lock().unwrap(), 1);
        link.on_opened();
        assert!(matches!(link.state(), LinkState::Active { .. }));
    }

    #[test]
    fn a_session_that_keeps_dying_stops_after_the_bound() {
        let fake = catalog(&["a"]);
        let mut watch = VideoDeviceWatch::new();
        let mut link = VideoDeviceLink::new(ModeRequest::default()).with_max_attempts(2);
        link.select(cam("a"), &[hd()]).unwrap();
        watch.poll(&fake).unwrap();
        for _ in 0..2 {
            link.on_opened();
            link.on_session_lost();
            let poll = watch.poll(&fake).unwrap();
            let actions = follow_poll(&mut link, &poll, &fake);
            if matches!(link.state(), LinkState::Stopped { .. }) {
                assert_eq!(actions, Vec::new());
            } else {
                assert_eq!(actions, vec![open_action()]);
            }
        }
        assert!(matches!(
            link.state(),
            LinkState::Stopped {
                problem: LinkProblem::TooManyFailures { attempts: 2 },
                ..
            }
        ));
        // Polls go on, the link stays stopped and reads nothing more.
        let reads = *fake.reads.lock().unwrap();
        let poll = watch.poll(&fake).unwrap();
        assert_eq!(follow_poll(&mut link, &poll, &fake), Vec::new());
        assert_eq!(*fake.reads.lock().unwrap(), reads);
        // A replug starts again.
        plug(&fake, &[]);
        let poll = watch.poll(&fake).unwrap();
        follow_poll(&mut link, &poll, &fake);
        plug(&fake, &["a"]);
        let poll = watch.poll(&fake).unwrap();
        assert_eq!(follow_poll(&mut link, &poll, &fake), vec![open_action()]);
    }

    #[test]
    fn a_failed_mode_read_counts_and_returns_no_action() {
        let fake = catalog(&["a"]);
        *fake.modes.lock().unwrap() = Err(VideoDeviceError::Busy);
        let mut watch = VideoDeviceWatch::new();
        let mut link = running().with_max_attempts(1);
        link.on_session_lost();
        let poll = watch.poll(&fake).unwrap();
        assert_eq!(follow_poll(&mut link, &poll, &fake), Vec::new());
        assert!(matches!(
            link.state(),
            LinkState::Stopped {
                problem: LinkProblem::TooManyFailures { attempts: 1 },
                ..
            }
        ));
    }

    #[test]
    fn a_link_without_a_device_ignores_polls() {
        let fake = catalog(&["a"]);
        let mut watch = VideoDeviceWatch::new();
        let mut link = VideoDeviceLink::new(ModeRequest::default());
        watch.poll(&fake).unwrap();
        plug(&fake, &["a", "b"]);
        let poll = watch.poll(&fake).unwrap();
        assert_eq!(follow_poll(&mut link, &poll, &fake), Vec::new());
        assert_eq!(*fake.reads.lock().unwrap(), 0);
    }
}
