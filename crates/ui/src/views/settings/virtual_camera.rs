//! The Virtual camera page (ADR-0033): the name other apps list the
//! camera under, whether its component is installed, and its removal.
//!
//! The name is saved in the preferences; saving it while the camera runs
//! restarts the camera under the new name. Removing the component asks
//! for confirmation first, then for the operating system's permission.
//! Installing is not offered here: pressing Virtual camera in Production
//! does it. Every call to the camera runs on the background executor.

use crate::views::settings::page::{category_header, section_title, settings_panel};
use gpui::{
    div, prelude::*, AnyElement, Context, Entity, KeyDownEvent, Role, SharedString, Subscription,
};
use openrecord_application::ports::virtual_camera::{
    CameraName, SetupAvailability, SetupError, VirtualCameraStatus,
};
use openrecord_application::services::virtual_camera::{CameraServiceError, Renamed};

use super::page::{column, error_note, note};
use super::{SettingsCategory, SettingsView};
use crate::components::{
    button, field, ButtonKind, FieldMessage, FieldState, TextInput, TextInputEvent,
};
use crate::locale::{self, text, Key, Language, Reason};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};

/// Room in the field: more than the longest valid name, so that an
/// over-long paste is reported rather than cut to a name that passes.
const NAME_FIELD_BYTES: usize = CameraName::MAX_CHARS * 4 + 64;
/// Under the name field.
const NAME_HELP: Key = Key::CameraNameHelp;
/// Before the first read.
const CHECKING: Key = Key::CameraChecking;
/// The component is installed and the camera is off.
const INSTALLED: Key = Key::CameraInstalled;
/// The component is installed and the camera is on.
const INSTALLED_ON: Key = Key::CameraInstalledOn;
/// Where installing happens.
const INSTALL_HINT: Key = Key::CameraInstallHint;
/// The build has no component next to it.
const NO_COMPONENT: Key = Key::CameraNoComponent;
/// The question before removing.
const REMOVE_QUESTION: Key = Key::CameraRemoveQuestion;
/// After removing.
const REMOVED: Key = Key::CameraRemoved;

/// What a line says: a sentence of the catalog, said in the language of
/// the frame, or the service's own words (ADR-0118).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Said {
    Key(Key),
    Reason(Reason),
}

impl Said {
    fn text(&self, language: Language) -> SharedString {
        match self {
            Self::Key(key) => text(*key, language).into(),
            Self::Reason(reason) => reason.said_in(language).into(),
        }
    }
}

/// A line under a panel: guidance, or something that went wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Notice {
    Calm(Said),
    Problem(Said),
}

/// What the page last read.
#[derive(Debug, Clone)]
struct Facts {
    name: CameraName,
    status: VirtualCameraStatus,
    availability: SetupAvailability,
}

/// A save or a removal in flight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Busy {
    Saving,
    Removing,
}

/// The name field and its subscription, which lives and dies with it.
#[derive(Debug)]
struct NameField {
    input: Entity<TextInput>,
    _events: Subscription,
}

/// The page's state.
#[derive(Debug, Default)]
pub(super) struct CameraPage {
    facts: Option<Facts>,
    /// A read in flight.
    loading: bool,
    /// The name field, made once the saved name is read.
    field: Option<NameField>,
    /// The language the field was last named in.
    field_language: Language,
    name_error: Option<Reason>,
    name_notice: Option<Notice>,
    component_notice: Option<Notice>,
    busy: Option<Busy>,
    /// The removal waits for Keep or Remove.
    confirming: bool,
}

impl CameraPage {
    /// Forget what was typed and read: the page reads again when shown.
    pub(super) fn leave(&mut self) {
        if self.busy.is_some() {
            return;
        }
        *self = Self::default();
    }
}

/// The line saying whether the component is installed, in `language`.
fn install_state(status: Option<&VirtualCameraStatus>, language: Language) -> SharedString {
    match status {
        None => text(CHECKING, language).into(),
        Some(VirtualCameraStatus::Ready) => text(INSTALLED, language).into(),
        Some(VirtualCameraStatus::Running) => text(INSTALLED_ON, language).into(),
        Some(
            VirtualCameraStatus::NotInstalled { reason }
            | VirtualCameraStatus::Unsupported { reason },
        ) => Reason::from(reason.clone()).said_in(language).into(),
    }
}

/// The line under the install state, if any.
fn availability_line(facts: &Facts) -> Option<Notice> {
    match (&facts.availability, &facts.status) {
        // The state says it already.
        (
            SetupAvailability::NotApplicable { reason },
            VirtualCameraStatus::Unsupported { reason: said },
        ) if reason == said => None,
        (SetupAvailability::NotApplicable { reason }, _) => {
            Some(Notice::Calm(Said::Reason(reason.clone().into())))
        }
        (SetupAvailability::ComponentMissing, _) => Some(Notice::Problem(Said::Key(NO_COMPONENT))),
        (SetupAvailability::Available, VirtualCameraStatus::NotInstalled { .. }) => {
            Some(Notice::Calm(Said::Key(INSTALL_HINT)))
        }
        (SetupAvailability::Available, _) => None,
    }
}

/// Whether Remove is offered: the app can run the removal, and the camera
/// is not unsupported here. A component that is only partly installed
/// (missing file, another account's allow-list) can be removed too.
fn can_remove(facts: &Facts) -> bool {
    !matches!(facts.availability, SetupAvailability::NotApplicable { .. })
        && !matches!(facts.status, VirtualCameraStatus::Unsupported { .. })
}

/// What a saved name says.
fn renamed_notice(renamed: Renamed) -> Notice {
    match renamed {
        Renamed::Saved => Notice::Calm(Said::Key(Key::CameraSaved)),
        Renamed::Restarted => Notice::Calm(Said::Key(Key::CameraRestarted)),
    }
}

/// What a removal says. Saying no to the prompt is a choice, not a
/// failure.
fn removal_notice(result: &Result<(), CameraServiceError>) -> Notice {
    match result {
        Ok(()) => Notice::Calm(Said::Key(REMOVED)),
        Err(error @ CameraServiceError::Setup(SetupError::Declined)) => {
            Notice::Calm(Said::Reason(Reason::of(error)))
        }
        Err(error) => Notice::Problem(Said::Reason(Reason::of(error))),
    }
}

fn notice_line(
    id: &'static str,
    notice: &Notice,
    language: Language,
    palette: &Palette,
) -> AnyElement {
    match notice {
        Notice::Calm(said) => note(said.text(language), palette).into_any_element(),
        Notice::Problem(said) => error_note(id, said.text(language), palette).into_any_element(),
    }
}

impl SettingsView {
    /// Read the saved name, the status and whether the component can be
    /// installed, on the background executor.
    fn load_camera(&mut self, cx: &mut Context<'_, Self>) {
        if self.camera.loading {
            return;
        }
        self.camera.loading = true;
        let service = cx.global::<UiServices>().camera();
        cx.spawn(async move |this, cx| {
            let facts = cx
                .background_executor()
                .spawn(async move {
                    Facts {
                        name: service.name(),
                        status: service.status(),
                        availability: service.availability(),
                    }
                })
                .await;
            this.update(cx, |view, cx| {
                view.camera.loading = false;
                if view.camera.field.is_none() {
                    view.make_camera_input(&facts.name, cx);
                }
                view.camera.facts = Some(facts);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn make_camera_input(&mut self, name: &CameraName, cx: &mut Context<'_, Self>) {
        let language = locale::language(cx);
        self.camera.field_language = language;
        let input = cx.new(|cx| {
            TextInput::plain(
                CameraName::DEFAULT,
                text(Key::CameraNameField, language),
                NAME_FIELD_BYTES,
                cx,
            )
            .with_text(name.as_str())
        });
        let events = cx.subscribe(&input, |view, _, event: &TextInputEvent, cx| match event {
            TextInputEvent::Submitted => view.save_camera_name(cx),
            TextInputEvent::Changed => {
                if view.camera.name_error.take().is_some() {
                    if let Some(field) = &view.camera.field {
                        field
                            .input
                            .update(cx, |input, cx| input.set_state(FieldState::Normal, cx));
                    }
                }
                view.camera.name_notice = None;
                cx.notify();
            }
            TextInputEvent::Cancelled => {}
        });
        self.camera.field = Some(NameField {
            input,
            _events: events,
        });
    }

    /// The text of the name field, when it differs from the saved name.
    fn edited_camera_name(&self, cx: &Context<'_, Self>) -> Option<String> {
        let input = &self.camera.field.as_ref()?.input;
        let saved = self.camera.facts.as_ref()?.name.as_str();
        let text = input.read(cx).text();
        (text.trim() != saved).then(|| text.to_owned())
    }

    fn save_camera_name(&mut self, cx: &mut Context<'_, Self>) {
        if self.camera.busy.is_some() {
            return;
        }
        let Some(text) = self.edited_camera_name(cx) else {
            return;
        };
        let name = match CameraName::parse(&text) {
            Ok(name) => name,
            Err(error) => {
                self.camera.name_error = Some(Reason::of(&error));
                if let Some(field) = &self.camera.field {
                    field
                        .input
                        .update(cx, |input, cx| input.set_state(FieldState::Invalid, cx));
                }
                cx.notify();
                return;
            }
        };
        self.camera.busy = Some(Busy::Saving);
        self.camera.name_notice = None;
        cx.notify();
        let service = cx.global::<UiServices>().camera();
        cx.spawn(async move |this, cx| {
            let (result, status) = cx
                .background_executor()
                .spawn(async move {
                    let result = service.rename(&name).map(|renamed| (renamed, name));
                    (result, service.status())
                })
                .await;
            this.update(cx, |view, cx| {
                view.camera.busy = None;
                view.camera.name_notice = Some(match result {
                    Ok((renamed, name)) => {
                        if let Some(facts) = view.camera.facts.as_mut() {
                            facts.name = name;
                        }
                        renamed_notice(renamed)
                    }
                    Err(error) => Notice::Problem(Said::Reason(Reason::of(&error))),
                });
                if let Some(facts) = view.camera.facts.as_mut() {
                    facts.status = status;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn ask_remove_camera(&mut self, cx: &mut Context<'_, Self>) {
        if self.camera.busy.is_some() {
            return;
        }
        self.camera.confirming = true;
        self.camera.component_notice = None;
        self.pending_focus = Some(self.focus.get("keep-camera", 0, cx));
        cx.notify();
    }

    fn keep_camera(&mut self, cx: &mut Context<'_, Self>) {
        self.camera.confirming = false;
        self.pending_focus = Some(self.focus.get("remove-camera", 0, cx));
        cx.notify();
    }

    fn remove_camera(&mut self, cx: &mut Context<'_, Self>) {
        if self.camera.busy.is_some() {
            return;
        }
        self.camera.confirming = false;
        self.camera.busy = Some(Busy::Removing);
        cx.notify();
        let service = cx.global::<UiServices>().camera();
        cx.spawn(async move |this, cx| {
            let (result, status) = cx
                .background_executor()
                .spawn(async move {
                    let result = service.uninstall();
                    (result, service.status())
                })
                .await;
            this.update(cx, |view, cx| {
                view.camera.busy = None;
                view.camera.component_notice = Some(removal_notice(&result));
                if let Some(facts) = view.camera.facts.as_mut() {
                    facts.status = status;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn render_virtual_camera(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        if self.camera.facts.is_none() {
            self.load_camera(cx);
        }
        let category = SettingsCategory::VirtualCamera;
        let language = locale::language(cx);
        column()
            .child(category_header(category, language, palette))
            .child(self.camera_name_panel(palette, cx))
            .child(self.camera_component_panel(palette, cx))
            .into_any_element()
    }

    fn camera_name_panel(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> AnyElement {
        let language = locale::language(cx);
        let mut panel = settings_panel(palette).child(section_title(
            text(Key::CameraNameSection, language),
            None,
            palette,
        ));
        let Some(input) = self.camera.field.as_ref().map(|field| field.input.clone()) else {
            return panel
                .child(note(text(CHECKING, language), palette))
                .into_any_element();
        };
        if self.camera.field_language != language {
            // The language changed since the field was made: rename it.
            self.camera.field_language = language;
            input.update(cx, |input, cx| {
                input.set_labels(
                    CameraName::DEFAULT,
                    text(Key::CameraNameField, language),
                    cx,
                );
            });
        }
        let saving = self.camera.busy == Some(Busy::Saving);
        let can_save = self.camera.busy.is_none() && self.edited_camera_name(cx).is_some();
        let focus = self.focus.get("save-camera-name", 0, cx);
        let save = self.focusable(
            button(
                "save-camera-name",
                text(
                    if saving {
                        Key::CameraSaving
                    } else {
                        Key::CommonSave
                    },
                    language,
                ),
                ButtonKind::Secondary,
                !can_save,
                palette,
            ),
            &focus,
            radius::MD,
            palette,
        );
        let save = if can_save {
            save.on_click(cx.listener(|view, _, _, cx| view.save_camera_name(cx)))
        } else {
            save
        };
        panel = panel
            .child(field(
                text(Key::CameraNameField, language),
                input,
                FieldMessage::error_or_help(
                    self.camera.name_error.as_ref().map(ToString::to_string),
                    text(NAME_HELP, language),
                ),
                palette,
            ))
            .child(div().flex().justify_end().child(save));
        if let Some(notice) = &self.camera.name_notice {
            panel = panel.child(notice_line("camera-name-notice", notice, language, palette));
        }
        panel.into_any_element()
    }

    fn camera_component_panel(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let facts = self.camera.facts.clone();
        let language = locale::language(cx);
        let mut panel = settings_panel(palette)
            .child(section_title(
                text(Key::CameraComponent, language),
                None,
                palette,
            ))
            .child(
                div()
                    .id("camera-install-state")
                    .role(Role::Status)
                    .child(install_state(
                        facts.as_ref().map(|facts| &facts.status),
                        language,
                    )),
            );
        let Some(facts) = facts else {
            return panel.into_any_element();
        };
        if let Some(line) = availability_line(&facts) {
            panel = panel.child(notice_line("camera-availability", &line, language, palette));
        }
        if can_remove(&facts) {
            panel = panel.child(if self.camera.confirming {
                self.remove_camera_confirmation(palette, cx)
                    .into_any_element()
            } else {
                self.remove_camera_button(palette, cx).into_any_element()
            });
        }
        if let Some(notice) = &self.camera.component_notice {
            panel = panel.child(notice_line(
                "camera-component-notice",
                notice,
                language,
                palette,
            ));
        }
        panel.into_any_element()
    }

    fn remove_camera_button(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let language = locale::language(cx);
        let removing = self.camera.busy == Some(Busy::Removing);
        let enabled = self.camera.busy.is_none();
        let focus = self.focus.get("remove-camera", 0, cx);
        let remove = self.focusable(
            button(
                "remove-camera",
                text(
                    if removing {
                        Key::CameraRemoving
                    } else {
                        Key::CameraRemove
                    },
                    language,
                ),
                ButtonKind::Secondary,
                !enabled,
                palette,
            ),
            &focus,
            radius::MD,
            palette,
        );
        let remove = if enabled {
            remove.on_click(cx.listener(|view, _, _, cx| view.ask_remove_camera(cx)))
        } else {
            remove
        };
        div().flex().child(remove).into_any_element()
    }

    fn remove_camera_confirmation(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let language = locale::language(cx);
        let keep_focus = self.focus.get("keep-camera", 0, cx);
        let confirm_focus = self.focus.get("confirm-remove-camera", 0, cx);
        let keep = self
            .focusable(
                button(
                    "keep-camera",
                    text(Key::CameraKeep, language),
                    ButtonKind::Secondary,
                    false,
                    palette,
                ),
                &keep_focus,
                radius::MD,
                palette,
            )
            .on_click(cx.listener(|view, _, _, cx| view.keep_camera(cx)));
        let confirm = self
            .focusable(
                button(
                    "confirm-remove-camera",
                    text(Key::CameraRemoveConfirm, language),
                    ButtonKind::Secondary,
                    false,
                    palette,
                ),
                &confirm_focus,
                radius::MD,
                palette,
            )
            .on_click(cx.listener(|view, _, _, cx| view.remove_camera(cx)));
        div()
            .id("remove-camera-confirmation")
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(spacing::M))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    view.keep_camera(cx);
                }
            }))
            .child(
                div()
                    .id("remove-camera-question")
                    .role(Role::Alert)
                    .flex_1()
                    .min_w_0()
                    .child(text(REMOVE_QUESTION, language)),
            )
            .child(keep)
            .child(confirm)
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ApplicationError;

    use super::*;

    fn facts(status: VirtualCameraStatus, availability: SetupAvailability) -> Facts {
        Facts {
            name: CameraName::default(),
            status,
            availability,
        }
    }

    fn not_installed() -> VirtualCameraStatus {
        VirtualCameraStatus::NotInstalled {
            reason: "The camera is not installed yet.".into(),
        }
    }

    #[test]
    fn the_install_state_follows_the_status() {
        let en = Language::English;
        assert_eq!(install_state(None, en), text(CHECKING, en));
        assert_eq!(
            install_state(Some(&VirtualCameraStatus::Ready), en),
            text(INSTALLED, en)
        );
        assert_eq!(
            install_state(Some(&VirtualCameraStatus::Running), Language::French),
            "Installée. La caméra est allumée."
        );
        assert_eq!(
            install_state(Some(&not_installed()), Language::French),
            "La caméra n’est pas encore installée."
        );
        let unknown = VirtualCameraStatus::NotInstalled {
            reason: "Nobody translated this.".into(),
        };
        assert_eq!(
            install_state(Some(&unknown), Language::French),
            "Nobody translated this.",
            "the service's own words"
        );
    }

    #[test]
    fn a_camera_not_installed_points_at_the_production_control() {
        let available = facts(not_installed(), SetupAvailability::Available);
        assert_eq!(
            availability_line(&available),
            Some(Notice::Calm(Said::Key(INSTALL_HINT)))
        );
        let missing = facts(not_installed(), SetupAvailability::ComponentMissing);
        assert_eq!(
            availability_line(&missing),
            Some(Notice::Problem(Said::Key(NO_COMPONENT)))
        );
        let ready = facts(VirtualCameraStatus::Ready, SetupAvailability::Available);
        assert_eq!(availability_line(&ready), None);
    }

    #[test]
    fn remove_is_offered_only_where_the_app_can_run_it() {
        assert!(can_remove(&facts(
            VirtualCameraStatus::Ready,
            SetupAvailability::Available
        )));
        // A build without its component can still remove an installed one.
        assert!(can_remove(&facts(
            VirtualCameraStatus::Running,
            SetupAvailability::ComponentMissing
        )));
        assert!(can_remove(&facts(
            not_installed(),
            SetupAvailability::Available
        )));
        assert!(!can_remove(&facts(
            VirtualCameraStatus::Unsupported {
                reason: "Needs Windows 11.".into()
            },
            SetupAvailability::Available
        )));
        assert!(!can_remove(&facts(
            not_installed(),
            SetupAvailability::NotApplicable {
                reason: "Loaded outside Open Record.".into()
            }
        )));
    }

    #[test]
    fn a_declined_removal_is_calm_and_a_failed_one_is_a_problem() {
        assert_eq!(removal_notice(&Ok(())), Notice::Calm(Said::Key(REMOVED)));
        assert!(matches!(
            removal_notice(&Err(CameraServiceError::Setup(SetupError::Declined))),
            Notice::Calm(_)
        ));
        assert!(matches!(
            removal_notice(&Err(CameraServiceError::Setup(SetupError::InUse))),
            Notice::Problem(_)
        ));
        assert!(matches!(
            removal_notice(&Err(CameraServiceError::Camera(ApplicationError::Adapter(
                "busy".into()
            )))),
            Notice::Problem(_)
        ));
    }

    #[test]
    fn a_rename_says_whether_the_camera_restarted() {
        assert_eq!(
            renamed_notice(Renamed::Saved),
            Notice::Calm(Said::Key(Key::CameraSaved))
        );
        let Notice::Calm(said) = renamed_notice(Renamed::Restarted) else {
            panic!("a restart is not a problem");
        };
        let said = said.text(Language::English);
        assert!(said.contains("restarted"), "{said}");
    }

    #[test]
    fn the_copy_names_no_script_and_starts_with_a_capital() {
        for language in Language::ALL {
            for key in [
                NAME_HELP,
                CHECKING,
                INSTALLED,
                INSTALLED_ON,
                INSTALL_HINT,
                NO_COMPONENT,
                REMOVE_QUESTION,
                REMOVED,
            ] {
                let text = text(key, language);
                assert!(crate::locale::starts_a_sentence(text), "{text}");
                assert!(!text.contains("ps1") && !text.contains("script"), "{text}");
            }
        }
    }
}
