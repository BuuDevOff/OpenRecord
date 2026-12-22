//! Following one video device through unplug and replug (ADR-0108).
//!
//! [`VideoDeviceLink`] is a state machine without I/O or timers. The
//! caller feeds it what happens (device events, a polled device list, the
//! outcome of reading modes and of opening a session) and carries out the
//! [`LinkAction`] each call returns.
//!
//! A device is followed by its stable id only: a different device with the
//! same name is never taken in its place. When the device is back, the link
//! reopens it with the mode it last ran in if the device still offers it,
//! and otherwise negotiates again from the original request. Opening is
//! tried a bounded number of times; the caller's poll interval paces the
//! tries. A refusal by the system's privacy settings stops at once, since
//! trying again cannot help.
//!
//! An open only counts as a success once the session has proved itself
//! ([`VideoDeviceLink::on_session_stable`], after its first frames): a
//! device that opens and loses its session at once counts as a failed
//! attempt, so it is not retried without bound (ADR-0164). Losing the
//! device itself (an unplug) is never counted.

use crate::ports::video_devices::{
    VideoDeviceError, VideoDeviceEvent, VideoDeviceId, VideoDeviceInfo, VideoDeviceMode,
};

use super::negotiation::{negotiate_mode, ModeRequest, NegotiationError};

/// Default number of failed opens in a row before the link stops trying.
const DEFAULT_MAX_ATTEMPTS: u32 = 5;

/// Why a link stopped trying on its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkProblem {
    /// The device came back without any mode that fits the request.
    NoCompatibleMode(NegotiationError),
    /// The system's privacy settings refuse camera access.
    AccessDenied,
    /// Opening failed this many times in a row.
    TooManyFailures {
        /// Failed attempts.
        attempts: u32,
    },
}

/// Where a link stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkState {
    /// No device chosen.
    Idle,
    /// A session is being opened on `device` in `mode`.
    Opening {
        /// The device.
        device: VideoDeviceInfo,
        /// The mode asked for.
        mode: VideoDeviceMode,
    },
    /// A session runs on `device` in `mode`.
    Active {
        /// The device.
        device: VideoDeviceInfo,
        /// The mode it runs in.
        mode: VideoDeviceMode,
    },
    /// The device is gone or its session failed; the link waits for it.
    Lost {
        /// The device, as last seen.
        device: VideoDeviceInfo,
        /// The mode it last ran in, or was last asked to open in.
        last_mode: VideoDeviceMode,
    },
    /// The link stopped trying; [`VideoDeviceLink::retry`] or an
    /// [`VideoDeviceEvent::Added`] for the device (a replug) starts again.
    /// A poll that still lists the device does not.
    Stopped {
        /// The device, as last seen.
        device: VideoDeviceInfo,
        /// The mode it last ran in, or was last asked to open in.
        last_mode: VideoDeviceMode,
        /// Why it stopped.
        problem: LinkProblem,
    },
}

/// What the caller must do after a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkAction {
    /// Nothing.
    Nothing,
    /// Close the running session (or the one being opened).
    Close,
    /// Read the modes of this device and pass them to
    /// [`VideoDeviceLink::on_modes`].
    ReadModes(VideoDeviceId),
    /// Open a session on `id` in `mode`, then report the outcome with
    /// [`VideoDeviceLink::on_opened`] or [`VideoDeviceLink::on_open_failed`].
    Open {
        /// The device.
        id: VideoDeviceId,
        /// The mode.
        mode: VideoDeviceMode,
        /// Whether `mode` differs from the mode the device last ran in
        /// (the user should be told). False on a first open.
        mode_changed: bool,
        /// Whether a session on the previous device must be closed first.
        close_current: bool,
    },
}

/// Follows one chosen video device. See the module documentation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoDeviceLink {
    request: ModeRequest,
    state: LinkState,
    failures: u32,
    max_attempts: u32,
    /// Whether the running session has proved itself since it opened.
    stable: bool,
}

impl VideoDeviceLink {
    /// A link with no device, which negotiates with `request`.
    #[must_use]
    pub fn new(request: ModeRequest) -> Self {
        Self {
            request,
            state: LinkState::Idle,
            failures: 0,
            max_attempts: DEFAULT_MAX_ATTEMPTS,
            stable: false,
        }
    }

    /// Stop trying after `attempts` failed opens in a row (at least one).
    #[must_use]
    pub fn with_max_attempts(mut self, attempts: u32) -> Self {
        self.max_attempts = attempts.max(1);
        self
    }

    /// The request modes are negotiated from.
    #[must_use]
    pub const fn request(&self) -> &ModeRequest {
        &self.request
    }

    /// Where the link stands.
    #[must_use]
    pub const fn state(&self) -> &LinkState {
        &self.state
    }

    /// Failed attempts in a row since the last stable session.
    #[must_use]
    pub const fn failures(&self) -> u32 {
        self.failures
    }

    /// The followed device, if any.
    #[must_use]
    pub fn device(&self) -> Option<&VideoDeviceInfo> {
        match &self.state {
            LinkState::Idle => None,
            LinkState::Opening { device, .. }
            | LinkState::Active { device, .. }
            | LinkState::Lost { device, .. }
            | LinkState::Stopped { device, .. } => Some(device),
        }
    }

    /// Choose `device`, whose modes are `modes`, and negotiate its mode.
    ///
    /// # Errors
    ///
    /// The negotiation's refusal; the link is then unchanged.
    pub fn select(
        &mut self,
        device: VideoDeviceInfo,
        modes: &[VideoDeviceMode],
    ) -> Result<LinkAction, NegotiationError> {
        let chosen = negotiate_mode(modes, &self.request)?;
        let close_current = self.has_session();
        let id = device.id.clone();
        self.failures = 0;
        self.stable = false;
        self.state = LinkState::Opening {
            device,
            mode: chosen.mode,
        };
        Ok(LinkAction::Open {
            id,
            mode: chosen.mode,
            mode_changed: false,
            close_current,
        })
    }

    /// Forget the device.
    pub fn clear(&mut self) -> LinkAction {
        let close = self.has_session();
        self.state = LinkState::Idle;
        self.failures = 0;
        self.stable = false;
        if close {
            LinkAction::Close
        } else {
            LinkAction::Nothing
        }
    }

    /// The session asked for by the last [`LinkAction::Open`] runs. The
    /// failure count stays until [`VideoDeviceLink::on_session_stable`].
    pub fn on_opened(&mut self) -> LinkAction {
        if let LinkState::Opening { device, mode } = &self.state {
            self.state = LinkState::Active {
                device: device.clone(),
                mode: *mode,
            };
            self.stable = false;
        }
        LinkAction::Nothing
    }

    /// The running session delivers frames: the open was a success, and
    /// the failure count starts again from zero. The caller says so after
    /// the session's first frames.
    pub fn on_session_stable(&mut self) -> LinkAction {
        if matches!(self.state, LinkState::Active { .. }) {
            self.stable = true;
            self.failures = 0;
        }
        LinkAction::Nothing
    }

    /// The session asked for by the last [`LinkAction::Open`] failed.
    pub fn on_open_failed(&mut self, error: &VideoDeviceError) -> LinkAction {
        if let LinkState::Opening { device, mode } = &self.state {
            let (device, mode) = (device.clone(), *mode);
            self.fail(device, mode, error);
        }
        LinkAction::Nothing
    }

    /// The running session reported the device lost or the source closed.
    /// A session lost before it was stable counts as a failed attempt.
    pub fn on_session_lost(&mut self) -> LinkAction {
        if let LinkState::Active { device, mode } = &self.state {
            if !self.stable {
                let (device, mode) = (device.clone(), *mode);
                self.fail(device, mode, &VideoDeviceError::NotFound);
                return LinkAction::Close;
            }
        }
        self.lose()
    }

    /// The session ends because the device went away; never counted.
    fn lose(&mut self) -> LinkAction {
        match &self.state {
            LinkState::Opening { device, mode } | LinkState::Active { device, mode } => {
                self.state = LinkState::Lost {
                    device: device.clone(),
                    last_mode: *mode,
                };
                LinkAction::Close
            }
            _ => LinkAction::Nothing,
        }
    }

    /// A device appeared or disappeared.
    pub fn on_device_event(&mut self, event: &VideoDeviceEvent) -> LinkAction {
        match event {
            VideoDeviceEvent::Removed(id) if self.follows(id) => self.lose(),
            VideoDeviceEvent::Added(id) if self.follows(id) => self.on_device_back(),
            _ => LinkAction::Nothing,
        }
    }

    /// The current device list, from a poll or after missed events.
    pub fn on_device_list(&mut self, devices: &[VideoDeviceInfo]) -> LinkAction {
        let Some(followed) = self.device().map(|d| d.id.clone()) else {
            return LinkAction::Nothing;
        };
        match devices.iter().find(|d| d.id == followed) {
            None => match self.state {
                LinkState::Opening { .. } | LinkState::Active { .. } => self.lose(),
                _ => LinkAction::Nothing,
            },
            Some(seen) => {
                self.rename(&seen.name);
                match self.state {
                    LinkState::Lost { .. } => LinkAction::ReadModes(followed),
                    _ => LinkAction::Nothing,
                }
            }
        }
    }

    /// The modes of `id`, read after a [`LinkAction::ReadModes`].
    pub fn on_modes(&mut self, id: &VideoDeviceId, modes: &[VideoDeviceMode]) -> LinkAction {
        let LinkState::Lost { device, last_mode } = &self.state else {
            return LinkAction::Nothing;
        };
        if device.id != *id {
            return LinkAction::Nothing;
        }
        let (device, last_mode) = (device.clone(), *last_mode);
        let (mode, mode_changed) = if modes.contains(&last_mode) {
            (last_mode, false)
        } else {
            match negotiate_mode(modes, &self.request) {
                Ok(chosen) => (chosen.mode, chosen.mode != last_mode),
                Err(error) => {
                    self.state = LinkState::Stopped {
                        device,
                        last_mode,
                        problem: LinkProblem::NoCompatibleMode(error),
                    };
                    return LinkAction::Nothing;
                }
            }
        };
        self.stable = false;
        self.state = LinkState::Opening {
            device: device.clone(),
            mode,
        };
        LinkAction::Open {
            id: device.id,
            mode,
            mode_changed,
            close_current: false,
        }
    }

    /// Reading the modes of `id` failed.
    pub fn on_modes_failed(&mut self, id: &VideoDeviceId, error: &VideoDeviceError) -> LinkAction {
        if let LinkState::Lost { device, last_mode } = &self.state {
            if device.id == *id {
                let (device, last_mode) = (device.clone(), *last_mode);
                self.fail(device, last_mode, error);
            }
        }
        LinkAction::Nothing
    }

    /// Start trying again after the link stopped.
    pub fn retry(&mut self) -> LinkAction {
        let LinkState::Stopped {
            device, last_mode, ..
        } = &self.state
        else {
            return LinkAction::Nothing;
        };
        let id = device.id.clone();
        self.state = LinkState::Lost {
            device: device.clone(),
            last_mode: *last_mode,
        };
        self.failures = 0;
        LinkAction::ReadModes(id)
    }

    fn follows(&self, id: &VideoDeviceId) -> bool {
        self.device().is_some_and(|d| d.id == *id)
    }

    fn has_session(&self) -> bool {
        matches!(
            self.state,
            LinkState::Opening { .. } | LinkState::Active { .. }
        )
    }

    /// The followed device was plugged back in.
    fn on_device_back(&mut self) -> LinkAction {
        match &self.state {
            LinkState::Lost { device, .. } => LinkAction::ReadModes(device.id.clone()),
            // A replug is the user's way of trying again, except against
            // the privacy settings.
            LinkState::Stopped { problem, .. } if *problem != LinkProblem::AccessDenied => {
                self.retry()
            }
            _ => LinkAction::Nothing,
        }
    }

    fn rename(&mut self, name: &str) {
        match &mut self.state {
            LinkState::Idle => {}
            LinkState::Opening { device, .. }
            | LinkState::Active { device, .. }
            | LinkState::Lost { device, .. }
            | LinkState::Stopped { device, .. } => {
                if device.name != name {
                    name.clone_into(&mut device.name);
                }
            }
        }
    }

    fn fail(
        &mut self,
        device: VideoDeviceInfo,
        last_mode: VideoDeviceMode,
        error: &VideoDeviceError,
    ) {
        self.stable = false;
        if *error == VideoDeviceError::AccessDenied {
            self.state = LinkState::Stopped {
                device,
                last_mode,
                problem: LinkProblem::AccessDenied,
            };
            return;
        }
        self.failures = self.failures.saturating_add(1);
        self.state = if self.failures >= self.max_attempts {
            LinkState::Stopped {
                device,
                last_mode,
                problem: LinkProblem::TooManyFailures {
                    attempts: self.failures,
                },
            }
        } else {
            LinkState::Lost { device, last_mode }
        };
    }
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::FrameRate;

    use super::*;
    use crate::ports::video_devices::DevicePixelFormat;
    use crate::ports::video_devices::DevicePixelFormat::{Mjpeg, Nv12, Yuy2};

    fn mode(width: u32, height: u32, fps: u32, format: DevicePixelFormat) -> VideoDeviceMode {
        VideoDeviceMode {
            width,
            height,
            frame_rate: FrameRate { num: fps, den: 1 },
            format,
        }
    }

    fn cam(id: &str) -> VideoDeviceInfo {
        VideoDeviceInfo {
            id: VideoDeviceId::new(id),
            name: "Webcam".to_owned(),
        }
    }

    fn id(id: &str) -> VideoDeviceId {
        VideoDeviceId::new(id)
    }

    fn modes() -> Vec<VideoDeviceMode> {
        vec![
            mode(1280, 720, 30, Nv12),
            mode(1920, 1080, 30, Mjpeg),
            mode(1920, 1080, 5, Yuy2),
        ]
    }

    /// A link running `cam("a")` in 1080p30 Motion JPEG, stable.
    fn active() -> VideoDeviceLink {
        let mut link = VideoDeviceLink::new(ModeRequest::default());
        link.select(cam("a"), &modes()).unwrap();
        link.on_opened();
        link.on_session_stable();
        link
    }

    #[test]
    fn selecting_negotiates_and_asks_to_open() {
        let mut link = VideoDeviceLink::new(ModeRequest::default());
        let action = link.select(cam("a"), &modes()).unwrap();
        assert_eq!(
            action,
            LinkAction::Open {
                id: id("a"),
                mode: mode(1920, 1080, 30, Mjpeg),
                mode_changed: false,
                close_current: false,
            }
        );
        assert!(matches!(link.state(), LinkState::Opening { .. }));
        assert_eq!(link.on_opened(), LinkAction::Nothing);
        assert!(matches!(link.state(), LinkState::Active { .. }));
    }

    #[test]
    fn a_refused_selection_leaves_the_link_alone() {
        let mut link = active();
        let before = link.clone();
        assert_eq!(link.select(cam("b"), &[]), Err(NegotiationError::NoModes));
        assert_eq!(link, before);
    }

    #[test]
    fn switching_devices_closes_the_current_session_first() {
        let mut link = active();
        let action = link.select(cam("b"), &modes()).unwrap();
        assert!(matches!(
            action,
            LinkAction::Open {
                close_current: true,
                ..
            }
        ));
        assert_eq!(link.device().unwrap().id, id("b"));
    }

    #[test]
    fn unplug_then_replug_reopens_in_the_last_mode() {
        let mut link = active();
        assert_eq!(
            link.on_device_event(&VideoDeviceEvent::Removed(id("a"))),
            LinkAction::Close
        );
        assert!(matches!(link.state(), LinkState::Lost { .. }));
        // Another device coming and going changes nothing.
        assert_eq!(
            link.on_device_event(&VideoDeviceEvent::Added(id("b"))),
            LinkAction::Nothing
        );
        assert_eq!(
            link.on_device_event(&VideoDeviceEvent::Added(id("a"))),
            LinkAction::ReadModes(id("a"))
        );
        // The modes come back in another order: the last mode is kept.
        let mut reordered = modes();
        reordered.reverse();
        assert_eq!(
            link.on_modes(&id("a"), &reordered),
            LinkAction::Open {
                id: id("a"),
                mode: mode(1920, 1080, 30, Mjpeg),
                mode_changed: false,
                close_current: false,
            }
        );
        link.on_opened();
        assert!(matches!(link.state(), LinkState::Active { .. }));
    }

    #[test]
    fn a_device_back_without_its_last_mode_is_renegotiated() {
        let mut link = active();
        link.on_device_event(&VideoDeviceEvent::Removed(id("a")));
        link.on_device_event(&VideoDeviceEvent::Added(id("a")));
        let fewer = [mode(1280, 720, 30, Nv12)];
        assert_eq!(
            link.on_modes(&id("a"), &fewer),
            LinkAction::Open {
                id: id("a"),
                mode: mode(1280, 720, 30, Nv12),
                mode_changed: true,
                close_current: false,
            }
        );
    }

    #[test]
    fn a_device_back_with_no_fitting_mode_stops_the_link() {
        let mut link = active();
        link.on_device_event(&VideoDeviceEvent::Removed(id("a")));
        assert_eq!(link.on_modes(&id("a"), &[]), LinkAction::Nothing);
        assert_eq!(
            link.state(),
            &LinkState::Stopped {
                device: cam("a"),
                last_mode: mode(1920, 1080, 30, Mjpeg),
                problem: LinkProblem::NoCompatibleMode(NegotiationError::NoModes),
            }
        );
        // Plugging it in again is a retry.
        assert_eq!(
            link.on_device_event(&VideoDeviceEvent::Added(id("a"))),
            LinkAction::ReadModes(id("a"))
        );
    }

    #[test]
    fn modes_for_another_device_are_ignored() {
        let mut link = active();
        link.on_session_lost();
        assert_eq!(link.on_modes(&id("b"), &modes()), LinkAction::Nothing);
        assert!(matches!(link.state(), LinkState::Lost { .. }));
    }

    #[test]
    fn a_polled_list_notices_the_loss_and_the_return() {
        let mut link = active();
        assert_eq!(link.on_device_list(&[cam("a")]), LinkAction::Nothing);
        assert_eq!(link.on_device_list(&[cam("b")]), LinkAction::Close);
        assert_eq!(link.on_device_list(&[cam("b")]), LinkAction::Nothing);
        let renamed = VideoDeviceInfo {
            id: id("a"),
            name: "Webcam (2)".to_owned(),
        };
        assert_eq!(
            link.on_device_list(&[cam("b"), renamed]),
            LinkAction::ReadModes(id("a"))
        );
        assert_eq!(link.device().unwrap().name, "Webcam (2)");
    }

    #[test]
    fn a_device_with_the_same_name_is_not_taken_in_its_place() {
        let mut link = active();
        link.on_device_event(&VideoDeviceEvent::Removed(id("a")));
        let twin = VideoDeviceInfo {
            id: id("other-port"),
            name: "Webcam".to_owned(),
        };
        assert_eq!(link.on_device_list(&[twin]), LinkAction::Nothing);
        assert!(matches!(link.state(), LinkState::Lost { .. }));
    }

    #[test]
    fn a_lost_session_with_the_device_still_listed_is_tried_again() {
        let mut link = active();
        assert_eq!(link.on_session_lost(), LinkAction::Close);
        assert_eq!(
            link.on_device_list(&[cam("a")]),
            LinkAction::ReadModes(id("a"))
        );
    }

    #[test]
    fn failed_opens_are_bounded() {
        let mut link = VideoDeviceLink::new(ModeRequest::default()).with_max_attempts(3);
        link.select(cam("a"), &modes()).unwrap();
        for attempt in 1..=3 {
            link.on_open_failed(&VideoDeviceError::Busy);
            assert_eq!(link.failures(), attempt);
            if attempt < 3 {
                assert!(matches!(link.state(), LinkState::Lost { .. }));
                assert_eq!(
                    link.on_device_list(&[cam("a")]),
                    LinkAction::ReadModes(id("a"))
                );
                assert!(matches!(
                    link.on_modes(&id("a"), &modes()),
                    LinkAction::Open { .. }
                ));
            }
        }
        assert!(matches!(
            link.state(),
            LinkState::Stopped {
                problem: LinkProblem::TooManyFailures { attempts: 3 },
                ..
            }
        ));
        // Stopped: polling no longer retries.
        assert_eq!(link.on_device_list(&[cam("a")]), LinkAction::Nothing);
        // The user's retry starts over.
        assert_eq!(link.retry(), LinkAction::ReadModes(id("a")));
        assert_eq!(link.failures(), 0);
    }

    #[test]
    fn a_stable_session_resets_the_failure_count() {
        let mut link = active();
        link.on_session_lost();
        link.on_modes(&id("a"), &modes());
        link.on_open_failed(&VideoDeviceError::Busy);
        assert_eq!(link.failures(), 1);
        link.on_modes(&id("a"), &modes());
        link.on_opened();
        // Opening alone is not a success yet.
        assert_eq!(link.failures(), 1);
        link.on_session_stable();
        assert_eq!(link.failures(), 0);
    }

    #[test]
    fn a_session_lost_right_after_opening_is_bounded() {
        let mut link = VideoDeviceLink::new(ModeRequest::default()).with_max_attempts(3);
        link.select(cam("a"), &modes()).unwrap();
        for attempt in 1..=3 {
            assert_eq!(link.on_opened(), LinkAction::Nothing);
            assert_eq!(link.on_session_lost(), LinkAction::Close);
            assert_eq!(link.failures(), attempt);
            if attempt < 3 {
                assert_eq!(
                    link.on_device_list(&[cam("a")]),
                    LinkAction::ReadModes(id("a"))
                );
                assert!(matches!(
                    link.on_modes(&id("a"), &modes()),
                    LinkAction::Open { .. }
                ));
            }
        }
        assert!(matches!(
            link.state(),
            LinkState::Stopped {
                problem: LinkProblem::TooManyFailures { attempts: 3 },
                ..
            }
        ));
        assert_eq!(link.on_device_list(&[cam("a")]), LinkAction::Nothing);
    }

    #[test]
    fn a_stable_session_lost_later_is_not_a_failure() {
        let mut link = active().with_max_attempts(1);
        assert_eq!(link.on_session_lost(), LinkAction::Close);
        assert_eq!(link.failures(), 0);
        assert!(matches!(link.state(), LinkState::Lost { .. }));
    }

    #[test]
    fn an_unplug_right_after_opening_is_not_a_failure() {
        let mut link = VideoDeviceLink::new(ModeRequest::default()).with_max_attempts(1);
        link.select(cam("a"), &modes()).unwrap();
        link.on_opened();
        assert_eq!(
            link.on_device_event(&VideoDeviceEvent::Removed(id("a"))),
            LinkAction::Close
        );
        assert_eq!(link.failures(), 0);
        assert!(matches!(link.state(), LinkState::Lost { .. }));
        link.on_device_event(&VideoDeviceEvent::Added(id("a")));
        link.on_modes(&id("a"), &modes());
        link.on_opened();
        assert_eq!(link.on_device_list(&[cam("b")]), LinkAction::Close);
        assert_eq!(link.failures(), 0);
    }

    #[test]
    fn stability_before_opening_changes_nothing() {
        let mut link = VideoDeviceLink::new(ModeRequest::default());
        link.select(cam("a"), &modes()).unwrap();
        link.on_open_failed(&VideoDeviceError::Busy);
        assert_eq!(link.on_session_stable(), LinkAction::Nothing);
        assert_eq!(link.failures(), 1);
    }

    #[test]
    fn privacy_refusals_stop_at_once_and_a_replug_does_not_retry() {
        let mut link = VideoDeviceLink::new(ModeRequest::default());
        link.select(cam("a"), &modes()).unwrap();
        link.on_open_failed(&VideoDeviceError::AccessDenied);
        assert!(matches!(
            link.state(),
            LinkState::Stopped {
                problem: LinkProblem::AccessDenied,
                ..
            }
        ));
        assert_eq!(
            link.on_device_event(&VideoDeviceEvent::Added(id("a"))),
            LinkAction::Nothing
        );
        assert_eq!(link.retry(), LinkAction::ReadModes(id("a")));
    }

    #[test]
    fn failing_to_read_modes_counts_as_a_failed_attempt() {
        let mut link = active().with_max_attempts(1);
        link.on_session_lost();
        link.on_modes_failed(&id("a"), &VideoDeviceError::NotFound);
        assert!(matches!(
            link.state(),
            LinkState::Stopped {
                problem: LinkProblem::TooManyFailures { attempts: 1 },
                ..
            }
        ));
    }

    #[test]
    fn stale_reports_are_ignored() {
        let mut link = VideoDeviceLink::new(ModeRequest::default());
        assert_eq!(link.on_opened(), LinkAction::Nothing);
        assert_eq!(
            link.on_open_failed(&VideoDeviceError::Busy),
            LinkAction::Nothing
        );
        assert_eq!(link.on_session_lost(), LinkAction::Nothing);
        assert_eq!(link.on_device_list(&[cam("a")]), LinkAction::Nothing);
        assert_eq!(link.state(), &LinkState::Idle);
        let mut link = active();
        assert_eq!(
            link.on_open_failed(&VideoDeviceError::Busy),
            LinkAction::Nothing
        );
        assert!(matches!(link.state(), LinkState::Active { .. }));
    }

    #[test]
    fn clearing_closes_a_running_session() {
        let mut link = active();
        assert_eq!(link.clear(), LinkAction::Close);
        assert_eq!(link.state(), &LinkState::Idle);
        assert_eq!(link.clear(), LinkAction::Nothing);
    }
}
