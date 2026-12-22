//! The virtual camera's setup dialog (ADR-0033).
//!
//! Pressing Virtual camera while its component is not installed, or while
//! this Windows account is not allowed to use it, opens a small dialog
//! above the control: the camera's name, prefilled with the saved one
//! ("Open Record" at first), one line saying Windows will ask for
//! permission once, and Install and Cancel. Install saves the name, runs
//! the elevated step on the background executor (the operating system's
//! prompt blocks it) and starts the camera under that name. A declined
//! prompt is a calm sentence in the dialog, not an error.

use gpui::{
    anchored, deferred, div, point, prelude::*, Anchor, App, BoxShadow, Context, Div, Entity,
    FocusHandle, Focusable, FontWeight, MouseButton, Role, Subscription, Window,
};
use openrecord_application::ports::virtual_camera::{
    CameraName, SetupAvailability, SetupError, VirtualCameraStatus,
};
use openrecord_application::services::virtual_camera::CameraServiceError;

use super::controls::CameraAction;
use super::ProductionView;
use crate::components::{
    button, field, menu_fill, rim, ButtonKind, FieldMessage, FieldState, TextInput, TextInputEvent,
};
use crate::locale::{say, Key, Locale, Reason, Sentence};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Width of the dialog.
const WIDTH: f32 = 320.0;
/// Gap between the control and the dialog above it.
const OFFSET: f32 = 8.0;
/// Closest the dialog comes to the window's edges.
const WINDOW_MARGIN: f32 = 8.0;
/// Room in the field: more than the longest valid name, so that an
/// over-long paste is reported rather than cut to a name that passes.
const NAME_FIELD_BYTES: usize = CameraName::MAX_CHARS * 4 + 64;

/// The dialog's title.
pub(super) const TITLE: Key = Key::PanelSetupTitle;
/// The line under the field before anything happened.
pub(super) const PERMISSION_LINE: Key = Key::PanelSetupPermission;
/// Under the field, when the build has no component next to it.
pub(super) const NO_COMPONENT: Key = Key::PanelSetupNoComponent;
/// Under the name field.
const NAME_HELP: Key = Key::PanelSetupNameHelp;

/// The line above the buttons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Notice {
    /// Guidance, or a calm sentence such as a declined prompt.
    Calm(Said),
    /// Something went wrong.
    Problem(Said),
}

/// The words of a line, worded each time it is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Said {
    /// The dialog's own.
    Line(Key),
    /// Why a service refused or failed.
    Reason(Reason),
}

impl Said {
    /// The words in the language of the moment.
    pub(super) fn words(&self) -> String {
        match self {
            Self::Line(key) => say(*key).to_owned(),
            Self::Reason(reason) => reason.to_string(),
        }
    }
}

/// The line for `availability`, after the last attempt's `outcome`.
pub(super) fn notice_for(availability: &SetupAvailability, outcome: Option<&Notice>) -> Notice {
    match availability {
        SetupAvailability::ComponentMissing => Notice::Problem(Said::Line(NO_COMPONENT)),
        SetupAvailability::NotApplicable { reason } => {
            Notice::Problem(Said::Reason(reason.clone().into()))
        }
        SetupAvailability::Available => outcome
            .cloned()
            .unwrap_or(Notice::Calm(Said::Line(PERMISSION_LINE))),
    }
}

/// What a failed install says. Saying no to the prompt is a choice, not a
/// failure.
pub(super) fn outcome_notice(error: &CameraServiceError) -> Notice {
    match error {
        CameraServiceError::Setup(SetupError::Declined) => {
            Notice::Calm(Said::Reason(Reason::of(error)))
        }
        CameraServiceError::Setup(SetupError::ComponentMissing) => {
            Notice::Problem(Said::Line(NO_COMPONENT))
        }
        other => Notice::Problem(Said::Reason(Reason::of(other))),
    }
}

/// The open dialog.
pub(super) struct CameraSetup {
    input: Entity<TextInput>,
    availability: SetupAvailability,
    /// The install in flight.
    installing: bool,
    /// Why the name typed was refused.
    name_error: Option<Reason>,
    /// What the last attempt said.
    outcome: Option<Notice>,
    /// The field, focused once the dialog is drawn.
    pending_focus: Option<FocusHandle>,
    _events: Subscription,
}

impl CameraSetup {
    /// Whether Install can be pressed.
    fn can_install(&self) -> bool {
        !self.installing && self.availability == SetupAvailability::Available
    }

    /// The field's focus, once, right after the dialog opened.
    pub(super) fn take_pending_focus(&mut self) -> Option<FocusHandle> {
        self.pending_focus.take()
    }

    /// Whether the name field holds the focus.
    #[cfg(test)]
    pub(super) fn field_is_focused(&self, window: &Window, cx: &App) -> bool {
        self.input.read(cx).focus_handle(cx).is_focused(window)
    }
}

impl ProductionView {
    /// Open the setup dialog, or close it when it is open: the control
    /// toggles it. The saved name and whether a component is at hand are
    /// read on the background executor first.
    pub(super) fn toggle_camera_setup(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.camera_setup.is_some() {
            self.close_camera_setup(cx);
            return;
        }
        if self.camera_setup_opening {
            return;
        }
        self.camera_setup_opening = true;
        let service = cx.global::<UiServices>().camera();
        cx.spawn_in(window, async move |this, cx| {
            let (name, availability) = cx
                .background_executor()
                .spawn(async move { (service.name(), service.availability()) })
                .await;
            this.update_in(cx, |view, window, cx| {
                view.camera_setup_opening = false;
                view.open_camera_setup(&name, availability, window, cx);
            })
            .ok();
        })
        .detach();
    }

    fn open_camera_setup(
        &mut self,
        name: &CameraName,
        availability: SetupAvailability,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let input = cx.new(|cx| {
            cx.observe_global::<Locale>(|input: &mut TextInput, cx| {
                input.set_labels(CameraName::DEFAULT, say(Key::PanelSetupName), cx);
            })
            .detach();
            TextInput::plain(
                CameraName::DEFAULT,
                say(Key::PanelSetupName),
                NAME_FIELD_BYTES,
                cx,
            )
            .with_text(name.as_str())
            .with_all_selected()
        });
        let events =
            cx.subscribe_in(
                &input,
                window,
                |view, _, event: &TextInputEvent, _, cx| match event {
                    TextInputEvent::Submitted => view.install_camera(cx),
                    TextInputEvent::Cancelled => view.close_camera_setup(cx),
                    TextInputEvent::Changed => view.clear_camera_name_error(cx),
                },
            );
        let focus = input.read(cx).focus_handle(cx);
        self.camera_setup = Some(CameraSetup {
            input,
            availability,
            installing: false,
            name_error: None,
            outcome: None,
            pending_focus: Some(focus),
            _events: events,
        });
        self.request_redraw(cx);
    }

    /// Close the dialog, unless it is installing: the prompt cannot be
    /// taken back.
    pub(super) fn close_camera_setup(&mut self, cx: &mut Context<'_, Self>) {
        if self
            .camera_setup
            .as_ref()
            .is_some_and(|setup| setup.installing)
        {
            return;
        }
        if self.drop_camera_setup(cx) {
            self.request_redraw(cx);
        }
    }

    /// Drop the dialog, keeping its field's focus handle until the next
    /// draw, where [`ProductionView::claim_focus`] gives the focus back to
    /// the view if the field held it.
    fn drop_camera_setup(&mut self, cx: &App) -> bool {
        let Some(setup) = self.camera_setup.take() else {
            return false;
        };
        self.closed_setup_field = Some(setup.input.read(cx).focus_handle(cx));
        true
    }

    fn clear_camera_name_error(&mut self, cx: &mut Context<'_, Self>) {
        let Some(setup) = self.camera_setup.as_mut() else {
            return;
        };
        if setup.name_error.take().is_some() {
            setup
                .input
                .update(cx, |input, cx| input.set_state(FieldState::Normal, cx));
            self.request_redraw(cx);
        }
    }

    /// Check the name, then install and start on the background executor.
    fn install_camera(&mut self, cx: &mut Context<'_, Self>) {
        let Some(setup) = self.camera_setup.as_mut() else {
            return;
        };
        if !setup.can_install() {
            return;
        }
        let name = match CameraName::parse(setup.input.read(cx).text()) {
            Ok(name) => name,
            Err(error) => {
                setup.name_error = Some(Reason::of(&error));
                setup
                    .input
                    .update(cx, |input, cx| input.set_state(FieldState::Invalid, cx));
                self.request_redraw(cx);
                return;
            }
        };
        if !self.camera.begin(CameraAction::Setup) {
            return;
        }
        if let Some(setup) = self.camera_setup.as_mut() {
            setup.installing = true;
            setup.outcome = None;
        }
        self.request_redraw(cx);
        let service = cx.global::<UiServices>().camera();
        cx.spawn(async move |this, cx| {
            let (result, status) = cx
                .background_executor()
                .spawn(async move {
                    let result = service.install_and_start(&name);
                    (result, service.status())
                })
                .await;
            this.update(cx, |view, cx| view.finish_camera_setup(result, status, cx))
                .ok();
        })
        .detach();
    }

    fn finish_camera_setup(
        &mut self,
        result: Result<(), CameraServiceError>,
        status: VirtualCameraStatus,
        cx: &mut Context<'_, Self>,
    ) {
        match result {
            Ok(()) => {
                self.camera.finish(status, None);
                self.drop_camera_setup(cx);
            }
            // Installed, but the camera did not start: the dialog's job is
            // done, and the status line says what went wrong, as for a
            // start from the control.
            Err(CameraServiceError::Camera(error)) => {
                let error = Sentence::new(Key::PanelCameraNotStarted).with_reason("error", error);
                self.camera.finish(status, Some(error));
                self.drop_camera_setup(cx);
            }
            Err(error) => {
                self.camera.finish(status, None);
                if let Some(setup) = self.camera_setup.as_mut() {
                    setup.installing = false;
                    if matches!(
                        error,
                        CameraServiceError::Setup(SetupError::ComponentMissing)
                    ) {
                        setup.availability = SetupAvailability::ComponentMissing;
                    }
                    setup.outcome = Some(outcome_notice(&error));
                }
            }
        }
        self.request_redraw(cx);
    }
}

/// The dialog, floated above the Virtual camera control, when it is open.
/// The caller places this inside a relatively positioned wrapper of the
/// control.
pub(super) fn render(
    view: &ProductionView,
    palette: &Palette,
    cx: &mut Context<'_, ProductionView>,
) -> Option<Div> {
    let setup = view.camera_setup.as_ref()?;
    let can_install = setup.can_install();
    let install_label = if setup.installing {
        say(Key::PanelInstalling)
    } else {
        say(Key::PanelInstall)
    };
    let install = button(
        "camera-setup-install",
        install_label,
        ButtonKind::Primary,
        !can_install,
        palette,
    )
    .role(Role::Button)
    .aria_label(install_label);
    let install = if can_install {
        install.on_click(cx.listener(|view, _, _, cx| view.install_camera(cx)))
    } else {
        install
    };
    let cancel = button(
        "camera-setup-cancel",
        say(Key::PanelCancel),
        ButtonKind::Secondary,
        setup.installing,
        palette,
    )
    .role(Role::Button)
    .aria_label(say(Key::PanelCancel));
    let cancel = if setup.installing {
        cancel
    } else {
        cancel.on_click(cx.listener(|view, _, _, cx| view.close_camera_setup(cx)))
    };
    let notice = notice_for(&setup.availability, setup.outcome.as_ref());
    let lift = BoxShadow::new(px(0.0), px(8.0), palette.shared.drop).blur_radius(px(24.0));
    let panel = div()
        .id("camera-setup")
        .role(Role::Dialog)
        .aria_label(say(TITLE))
        .occlude()
        .w(px(WIDTH))
        .flex()
        .flex_col()
        .gap(px(spacing::M))
        .p(px(spacing::L))
        .rounded(px(radius::LG))
        .bg(menu_fill(palette))
        .border_1()
        .border_color(palette.border)
        .shadow(vec![rim(palette.specular), lift])
        .text_size(px(font_size::BODY))
        // The view takes the focus on any click inside it; a click in the
        // dialog leaves the focus where the dialog put it.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(div().font_weight(FontWeight::SEMIBOLD).child(say(TITLE)))
        .child(field(
            say(Key::PanelSetupName),
            setup.input.clone(),
            FieldMessage::error_or_help(
                setup.name_error.as_ref().map(ToString::to_string),
                say(NAME_HELP),
            ),
            palette,
        ))
        .child(notice_line(&notice, palette))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(spacing::S))
                .child(cancel)
                .child(install),
        );
    Some(
        div().absolute().top_0().left_0().child(
            deferred(
                anchored()
                    .anchor(Anchor::BottomLeft)
                    .offset(point(px(0.0), px(-OFFSET)))
                    .snap_to_window_with_margin(px(WINDOW_MARGIN))
                    .child(panel),
            )
            .with_priority(1),
        ),
    )
}

fn notice_line(notice: &Notice, palette: &Palette) -> impl IntoElement {
    let line = div()
        .id("camera-setup-notice")
        .text_size(px(font_size::CAPTION));
    match notice {
        Notice::Calm(said) => line
            .role(Role::Status)
            .text_color(palette.text_muted)
            .child(said.words()),
        Notice::Problem(said) => line
            .role(Role::Alert)
            .text_color(palette.error_text)
            .child(said.words()),
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ApplicationError;

    use super::*;

    #[test]
    fn the_dialog_says_windows_will_ask_once() {
        assert_eq!(
            notice_for(&SetupAvailability::Available, None),
            Notice::Calm(Said::Line(PERMISSION_LINE))
        );
    }

    #[test]
    fn a_build_without_the_component_says_so() {
        assert_eq!(
            notice_for(&SetupAvailability::ComponentMissing, None),
            Notice::Problem(Said::Line(NO_COMPONENT))
        );
        let missing = CameraServiceError::Setup(SetupError::ComponentMissing);
        assert_eq!(
            outcome_notice(&missing),
            Notice::Problem(Said::Line(NO_COMPONENT))
        );
    }

    #[test]
    fn a_declined_prompt_is_calm_and_other_failures_are_problems() {
        let declined = outcome_notice(&CameraServiceError::Setup(SetupError::Declined));
        let Notice::Calm(text) = &declined else {
            panic!("{declined:?}");
        };
        assert_eq!(
            text.words(),
            "Windows did not get permission, so nothing changed."
        );
        // It replaces the permission line until the next attempt.
        assert_eq!(
            notice_for(&SetupAvailability::Available, Some(&declined)),
            declined
        );
        for error in [
            CameraServiceError::Setup(SetupError::InUse),
            CameraServiceError::Setup(SetupError::Failed("Windows could not finish.".into())),
            CameraServiceError::SaveName(ApplicationError::Adapter("disk full".into())),
        ] {
            assert!(
                matches!(outcome_notice(&error), Notice::Problem(_)),
                "{error}"
            );
        }
    }

    #[test]
    fn the_copy_is_short_sentence_case_and_names_no_script() {
        for text in [TITLE, PERMISSION_LINE, NO_COMPONENT, NAME_HELP].map(say) {
            assert!(text.starts_with(char::is_uppercase), "{text}");
            assert!(!text.contains("ps1") && !text.contains("script"), "{text}");
            assert!(text.chars().count() <= 58, "{text}");
        }
    }
}
