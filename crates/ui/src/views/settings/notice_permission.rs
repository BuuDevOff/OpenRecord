//! What the system says of Open Record's notifications, on the General
//! page (ADR-0065, ADR-0247): when the user or a policy turned them off
//! in the system's own settings, the switch of the page alone would do
//! nothing, so the section says it and offers the page of the system
//! settings that turns them on again.
//!
//! The permission is read on the background executor each time the page
//! is opened, never at launch and never on the UI thread: the system may
//! take a moment. A state the system does not know says nothing.

use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, Context, Role};
use openrecord_application::ports::system_permissions::{SystemPermission, SystemPermissionState};

use super::SettingsView;
use crate::components::{button, ButtonKind};
use crate::locale::{self, text, Key};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Focus name of the button that opens the system's settings.
pub(super) const OPEN_FOCUS: &str = "system-notices-open-settings";

/// Where the notifications permission stands on the General page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) enum NoticePermission {
    /// Not read since the page was opened.
    #[default]
    Unread,
    /// Being read.
    Reading,
    /// Refused, with the page of the system settings where it is
    /// changed, when the system names one.
    Refused(Option<String>),
    /// Allowed, or not known.
    NotRefused,
}

impl SettingsView {
    /// Read the permission on the background executor, once per opening
    /// of the page.
    pub(super) fn read_notice_permission(&mut self, cx: &mut Context<'_, Self>) {
        if self.notice_permission != NoticePermission::Unread {
            return;
        }
        let Some(permissions) = cx
            .try_global::<UiServices>()
            .map(|services| Arc::clone(&services.system_permissions))
        else {
            return;
        };
        self.notice_permission = NoticePermission::Reading;
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    match permissions.state(SystemPermission::Notifications) {
                        SystemPermissionState::Denied => NoticePermission::Refused(
                            permissions.settings_page(SystemPermission::Notifications),
                        ),
                        _ => NoticePermission::NotRefused,
                    }
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.notice_permission = read;
                cx.notify();
            });
        })
        .detach();
    }

    /// What the Notifications section says when the system refuses them:
    /// a sentence, and the button to its settings.
    pub(super) fn notice_permission_line(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        self.read_notice_permission(cx);
        let NoticePermission::Refused(page) = self.notice_permission.clone() else {
            return None;
        };
        let language = locale::language(cx);
        let mut line = div()
            .id("system-notices-refused")
            .role(Role::Status)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(spacing::L))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(font_size::CAPTION))
                    .child(text(Key::GeneralSystemNoticesRefused, language)),
            );
        if let Some(page) = page {
            let focus = self.focus.get(OPEN_FOCUS, 0, cx);
            let label = text(Key::GeneralSystemNoticesOpen, language);
            line = line.child(
                self.focusable(
                    button(OPEN_FOCUS, label, ButtonKind::Secondary, false, palette),
                    &focus,
                    radius::MD,
                    palette,
                )
                .on_click(cx.listener(move |view, _, _, cx| {
                    // Read again the next time the page is opened: the
                    // user is about to change it.
                    view.notice_permission = NoticePermission::NotRefused;
                    cx.open_url(&page);
                    cx.notify();
                })),
            );
        }
        Some(line.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use gpui::{size, Entity, TestAppContext, VisualTestContext, WeakEntity, Window};
    use openrecord_application::stand_ins::InMemorySystemPermissions;

    use super::*;
    use crate::theme::{Appearance, ThemeSettings};
    use crate::views::settings::SettingsCategory;

    const PAGE: &str = "ms-settings:notifications";

    fn permissions(state: SystemPermissionState) -> Arc<InMemorySystemPermissions> {
        let permissions = Arc::new(InMemorySystemPermissions::default());
        permissions.set_state(SystemPermission::Notifications, state);
        permissions.set_settings_page(SystemPermission::Notifications, Some(PAGE.to_owned()));
        permissions
    }

    /// The General page in a headless window, over `permissions`.
    fn general(
        permissions: &Arc<InMemorySystemPermissions>,
    ) -> (Entity<SettingsView>, VisualTestContext) {
        let mut app = TestAppContext::single();
        app.set_global(UiServices {
            system_permissions: Arc::clone(permissions) as _,
            ..UiServices::in_memory()
        });
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        let window = app.open_window(size(px(960.0), px(600.0)), |_, cx| {
            let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
            view.select(SettingsCategory::General, cx);
            view
        });
        let view = window.root(&mut app).expect("the root is the view");
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        draw(&mut cx);
        (view, cx)
    }

    fn draw(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }

    #[test]
    fn notifications_refused_by_the_system_are_said_and_its_settings_offered() {
        let permissions = permissions(SystemPermissionState::Denied);
        let (view, mut cx) = general(&permissions);
        view.read_with(&cx, |view, _| {
            assert_eq!(
                view.notice_permission,
                NoticePermission::Refused(Some(PAGE.to_owned()))
            );
        });
        assert_eq!(permissions.requests(), 0, "nothing is ever asked for");
        let open = view
            .read_with(&cx, |view, _| view.focus.existing(OPEN_FOCUS, 0))
            .expect("the button is drawn");
        cx.update(|window, cx| window.focus(&open, cx));
        cx.run_until_parked();
        let keystroke = gpui::Keystroke::parse("space").expect("a key name");
        cx.simulate_event(gpui::KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(gpui::KeyUpEvent { keystroke });
        cx.run_until_parked();
        assert_eq!(cx.opened_url().as_deref(), Some(PAGE));
    }

    #[test]
    fn the_permission_is_read_again_when_the_page_is_opened_again() {
        let permissions = permissions(SystemPermissionState::Denied);
        let (view, mut cx) = general(&permissions);
        permissions.set_state(
            SystemPermission::Notifications,
            SystemPermissionState::Granted,
        );
        draw(&mut cx);
        view.read_with(&cx, |view, _| {
            assert!(
                matches!(view.notice_permission, NoticePermission::Refused(_)),
                "read once per opening"
            );
        });
        view.update(&mut cx, |view, cx| {
            view.select(SettingsCategory::Privacy, cx);
        });
        draw(&mut cx);
        view.update(&mut cx, |view, cx| {
            view.select(SettingsCategory::General, cx);
        });
        draw(&mut cx);
        view.read_with(&cx, |view, _| {
            assert_eq!(view.notice_permission, NoticePermission::NotRefused);
        });
    }

    #[test]
    fn a_state_the_system_does_not_know_says_nothing() {
        for state in [
            SystemPermissionState::Unknown,
            SystemPermissionState::NotDetermined,
            SystemPermissionState::Granted,
        ] {
            let (view, cx) = general(&permissions(state));
            view.read_with(&cx, |view, _| {
                assert_eq!(view.notice_permission, NoticePermission::NotRefused);
                assert!(view.focus.existing(OPEN_FOCUS, 0).is_none(), "{state:?}");
            });
        }
    }
}
