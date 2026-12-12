//! What each transport control can do right now, and why not.
//!
//! A control without a pipeline behind it stays disabled and names what is
//! missing; the status line shows that reason when the pointer is over the
//! control. Everything here is pure so each case is unit-tested.

use gpui::SharedString;
use openrecord_application::ports::virtual_camera::VirtualCameraStatus;

use super::actions::{shortcut_label, CHAT_KEYS, PERFORMANCE_KEYS};
use crate::components::ButtonKind;

/// Whether the stream and recording pipeline is wired to the app. It is
/// not on this branch; it flips when the streaming service lands
/// (TASK.md section 9), and the Go Live rules below already cover both
/// cases.
pub const PIPELINE_WIRED: bool = false;

/// What the status line shows when nothing is hovered.
pub const IDLE_STATUS: &str = "Live, recording, replay and screenshots are not wired yet.";

/// Why Go Live is unavailable before the pipeline is wired.
pub const GO_LIVE_UNWIRED: &str = "Streaming is not wired to the app yet.";
/// Why Go Live is unavailable with every channel switched off.
pub const GO_LIVE_NO_CHANNEL: &str = "Turn on at least one channel.";
/// Why Record is unavailable.
pub const RECORD_UNWIRED: &str = "Recording from the app is not wired yet.";
/// Why Replay is unavailable.
pub const REPLAY_UNWIRED: &str = "Needs the replay buffer, not built yet.";
/// Why Screenshot is unavailable.
pub const SCREENSHOT_UNWIRED: &str = "Needs the scene compositor, not built yet.";
/// What starting the virtual camera does.
const CAMERA_START: &str = "Start the virtual camera, a webcam other apps can use.";

/// Whether a control can be used, and if not, why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Availability {
    /// Why the control is disabled; `None` when it can be used.
    pub reason: Option<SharedString>,
}

impl Availability {
    /// Usable.
    pub fn ready() -> Self {
        Self { reason: None }
    }

    /// Disabled because of `reason`.
    pub fn blocked(reason: impl Into<SharedString>) -> Self {
        Self {
            reason: Some(reason.into()),
        }
    }

    /// Whether the control is disabled.
    pub fn is_blocked(&self) -> bool {
        self.reason.is_some()
    }
}

/// Go Live, with `channels_on` channels switched on.
pub fn go_live(wired: bool, channels_on: usize) -> Availability {
    if !wired {
        Availability::blocked(GO_LIVE_UNWIRED)
    } else if channels_on == 0 {
        Availability::blocked(GO_LIVE_NO_CHANNEL)
    } else {
        Availability::ready()
    }
}

/// Record.
pub fn record(wired: bool) -> Availability {
    if wired {
        Availability::ready()
    } else {
        Availability::blocked(RECORD_UNWIRED)
    }
}

/// What pressing the virtual camera control does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraAction {
    /// Start the virtual camera.
    Start,
    /// Stop it.
    Stop,
}

/// The virtual camera control, derived from the port's status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VirtualCameraControl {
    /// Button label.
    pub label: &'static str,
    /// Lit when the camera runs.
    pub kind: ButtonKind,
    /// What a press does; `None` when the control is disabled.
    pub action: Option<CameraAction>,
    /// Why it is disabled, or what it is doing.
    pub reason: Option<SharedString>,
}

impl VirtualCameraControl {
    /// The control for `status` (`None` until the first status arrives)
    /// while `pending` is in flight.
    pub fn from_status(
        status: Option<&VirtualCameraStatus>,
        pending: Option<CameraAction>,
    ) -> Self {
        let disabled = |label, reason: SharedString| Self {
            label,
            kind: ButtonKind::Secondary,
            action: None,
            reason: Some(reason),
        };
        match (pending, status) {
            (Some(CameraAction::Start), _) => {
                disabled("Starting…", "Starting the virtual camera…".into())
            }
            (Some(CameraAction::Stop), _) => {
                disabled("Stopping…", "Stopping the virtual camera…".into())
            }
            (None, None) => disabled("Virtual camera", "Checking the virtual camera…".into()),
            (
                None,
                Some(
                    VirtualCameraStatus::Unsupported { reason }
                    | VirtualCameraStatus::NotInstalled { reason },
                ),
            ) => disabled("Virtual camera", reason.clone().into()),
            (None, Some(VirtualCameraStatus::Ready)) => Self {
                label: "Virtual camera",
                kind: ButtonKind::Secondary,
                action: Some(CameraAction::Start),
                reason: None,
            },
            (None, Some(VirtualCameraStatus::Running)) => Self {
                label: "Virtual camera on",
                kind: ButtonKind::Primary,
                action: Some(CameraAction::Stop),
                reason: None,
            },
        }
    }

    /// What the status line says while the pointer is over the control.
    pub fn hint(&self) -> SharedString {
        if let Some(reason) = &self.reason {
            return reason.clone();
        }
        match self.action {
            Some(CameraAction::Stop) => "Stop the virtual camera.".into(),
            _ => CAMERA_START.into(),
        }
    }
}

/// A control of the transport bar the pointer can rest on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Hint {
    /// Go Live.
    GoLive,
    /// Record.
    Record,
    /// Virtual camera.
    VirtualCamera,
    /// Replay.
    Replay,
    /// Screenshot.
    Screenshot,
    /// The compact resource readout.
    Readout,
    /// The chat toggle.
    Chat,
}

/// What the transport bar's status line says.
#[derive(Debug)]
pub struct StatusLine<'a> {
    /// The control under the pointer, if any.
    pub hovered: Option<Hint>,
    /// The last virtual camera error, shown until the next camera action.
    pub camera_error: Option<&'a SharedString>,
    /// Go Live as it stands.
    pub go_live: &'a Availability,
    /// Record as it stands.
    pub record: &'a Availability,
    /// The virtual camera control as it stands.
    pub camera: &'a VirtualCameraControl,
}

impl StatusLine<'_> {
    /// The text of the status line.
    pub fn text(&self) -> SharedString {
        let Some(hovered) = self.hovered else {
            return self
                .camera_error
                .cloned()
                .unwrap_or_else(|| IDLE_STATUS.into());
        };
        match hovered {
            Hint::GoLive => reason_or(self.go_live, "Go live on every channel switched on."),
            Hint::Record => reason_or(self.record, "Record the program to disk."),
            Hint::VirtualCamera => self.camera.hint(),
            Hint::Replay => REPLAY_UNWIRED.into(),
            Hint::Screenshot => SCREENSHOT_UNWIRED.into(),
            Hint::Readout => format!(
                "Resource use. Click for details ({}).",
                shortcut_label(PERFORMANCE_KEYS)
            )
            .into(),
            Hint::Chat => {
                format!("Chat from your channels ({}).", shortcut_label(CHAT_KEYS)).into()
            }
        }
    }
}

fn reason_or(availability: &Availability, ready: &'static str) -> SharedString {
    availability
        .reason
        .clone()
        .unwrap_or_else(|| SharedString::new_static(ready))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Longest fixed text the status line may show, in characters, a proxy
    /// for its width. In the smallest window checked, 1280×720, the status
    /// line is 288 px wide; the idle text, 58 characters, takes 274 px in
    /// Segoe UI at 11 px (both measured on Windows at 100 %). Longer texts
    /// were cut off there, and the status line is the only place a
    /// disabled control's reason is visible. Reasons that come from a port
    /// or an error are not covered.
    const STATUS_BUDGET: usize = 58;

    #[test]
    fn go_live_waits_for_the_pipeline_then_for_a_channel() {
        assert_eq!(go_live(false, 0).reason.as_deref(), Some(GO_LIVE_UNWIRED));
        assert_eq!(go_live(false, 3).reason.as_deref(), Some(GO_LIVE_UNWIRED));
        assert_eq!(go_live(true, 0).reason.as_deref(), Some(GO_LIVE_NO_CHANNEL));
        assert!(!go_live(true, 2).is_blocked());
    }

    #[test]
    fn record_waits_for_the_pipeline() {
        assert_eq!(record(false).reason.as_deref(), Some(RECORD_UNWIRED));
        assert!(!record(true).is_blocked());
    }

    #[test]
    fn this_branch_has_no_pipeline() {
        assert!(go_live(PIPELINE_WIRED, 4).is_blocked());
        assert!(record(PIPELINE_WIRED).is_blocked());
    }

    #[test]
    fn the_camera_is_checked_before_its_status_arrives() {
        let control = VirtualCameraControl::from_status(None, None);
        assert_eq!(control.action, None);
        assert_eq!(
            control.reason.as_deref(),
            Some("Checking the virtual camera…")
        );
    }

    #[test]
    fn an_unavailable_camera_shows_the_ports_reason() {
        let unsupported = VirtualCameraStatus::Unsupported {
            reason: "Needs Windows 11.".into(),
        };
        let control = VirtualCameraControl::from_status(Some(&unsupported), None);
        assert_eq!(control.action, None);
        assert_eq!(control.reason.as_deref(), Some("Needs Windows 11."));

        let missing = VirtualCameraStatus::NotInstalled {
            reason: "Install the camera component from Settings.".into(),
        };
        let control = VirtualCameraControl::from_status(Some(&missing), None);
        assert_eq!(control.action, None);
        assert_eq!(
            control.hint(),
            "Install the camera component from Settings."
        );
    }

    #[test]
    fn a_ready_camera_starts_and_a_running_one_stops() {
        let ready = VirtualCameraControl::from_status(Some(&VirtualCameraStatus::Ready), None);
        assert_eq!(ready.action, Some(CameraAction::Start));
        assert_eq!(ready.kind, ButtonKind::Secondary);
        assert_eq!(ready.reason, None);

        let running = VirtualCameraControl::from_status(Some(&VirtualCameraStatus::Running), None);
        assert_eq!(running.action, Some(CameraAction::Stop));
        assert_eq!(running.kind, ButtonKind::Primary);
        assert_eq!(running.label, "Virtual camera on");
    }

    #[test]
    fn a_pending_action_disables_the_camera() {
        let starting = VirtualCameraControl::from_status(
            Some(&VirtualCameraStatus::Ready),
            Some(CameraAction::Start),
        );
        assert_eq!(starting.label, "Starting…");
        assert_eq!(starting.action, None);
        let stopping = VirtualCameraControl::from_status(
            Some(&VirtualCameraStatus::Running),
            Some(CameraAction::Stop),
        );
        assert_eq!(stopping.label, "Stopping…");
        assert_eq!(stopping.action, None);
    }

    #[test]
    fn the_status_line_names_the_hovered_controls_reason() {
        let go_live = go_live(false, 0);
        let record = record(false);
        let camera = VirtualCameraControl::from_status(
            Some(&VirtualCameraStatus::Unsupported {
                reason: "Not in this build.".into(),
            }),
            None,
        );
        let line = |hovered, camera_error| StatusLine {
            hovered,
            camera_error,
            go_live: &go_live,
            record: &record,
            camera: &camera,
        };
        assert_eq!(line(None, None).text(), IDLE_STATUS);
        assert_eq!(line(Some(Hint::GoLive), None).text(), GO_LIVE_UNWIRED);
        assert_eq!(line(Some(Hint::Record), None).text(), RECORD_UNWIRED);
        assert_eq!(line(Some(Hint::Replay), None).text(), REPLAY_UNWIRED);
        assert_eq!(
            line(Some(Hint::Screenshot), None).text(),
            SCREENSHOT_UNWIRED
        );
        assert_eq!(
            line(Some(Hint::VirtualCamera), None).text(),
            "Not in this build."
        );
        assert!(line(Some(Hint::Chat), None).text().contains("+Shift+C"));
        assert!(line(Some(Hint::Readout), None).text().contains("+Shift+P"));

        let error: SharedString = "Could not start the virtual camera.".into();
        assert_eq!(line(None, Some(&error)).text(), error);
        // Hovering a control still explains that control.
        assert_eq!(
            line(Some(Hint::Record), Some(&error)).text(),
            RECORD_UNWIRED
        );
    }

    #[test]
    fn every_fixed_status_text_fits_the_smallest_window() {
        let hints = [
            None,
            Some(Hint::GoLive),
            Some(Hint::Record),
            Some(Hint::VirtualCamera),
            Some(Hint::Replay),
            Some(Hint::Screenshot),
            Some(Hint::Readout),
            Some(Hint::Chat),
        ];
        let cameras = [
            (None, None),
            (Some(VirtualCameraStatus::Ready), None),
            (Some(VirtualCameraStatus::Running), None),
            (Some(VirtualCameraStatus::Ready), Some(CameraAction::Start)),
            (Some(VirtualCameraStatus::Running), Some(CameraAction::Stop)),
        ];
        for wired in [false, true] {
            for channels_on in [0, 2] {
                let go_live = go_live(wired, channels_on);
                let record = record(wired);
                for (status, pending) in &cameras {
                    let camera = VirtualCameraControl::from_status(status.as_ref(), *pending);
                    for hovered in hints {
                        let text = StatusLine {
                            hovered,
                            camera_error: None,
                            go_live: &go_live,
                            record: &record,
                            camera: &camera,
                        }
                        .text();
                        assert!(
                            text.chars().count() <= STATUS_BUDGET,
                            "{text:?} is longer than {STATUS_BUDGET} characters"
                        );
                    }
                }
            }
        }
    }
}
