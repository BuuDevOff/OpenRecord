//! The PC canvas's preview switch on the stage (TASK.md 5.7, ADR-0166,
//! ADR-0291).
//!
//! The switch is kept by the shared studio and drawn in the stage's
//! header. Off, the stage counts as unseen (`PreviewStage::shows`): its
//! polling loop ends and stops the preview, whose thread ends and whose
//! captures close, and nothing starts it again until the switch is back
//! on. The Mobile canvas's switch stands beside it out of studio mode, and
//! turns off the Mobile canvas of the stage. Without a shared studio there is no switch and the preview is on.

use std::sync::Arc;

use gpui::{prelude::*, Context, Div, FocusHandle, Task, Window};
use openrecord_application::services::studio::StudioService;
use openrecord_domain::studio::StudioCanvas;

use super::super::layout::header_meta;
use super::super::studio::preview_switch::preview_switch;
use super::PreviewStage;
use crate::locale::{language, text, Key};
use crate::services::UiServices;
use crate::theme::Palette;

/// The switch of the stage's preview.
pub(super) struct Power {
    studio: Option<Arc<StudioService>>,
    /// Whether it was on at the last change.
    on: bool,
    /// Studio mode and the Mobile switch at the last change.
    shown: (bool, bool),
    /// The switch's Tab stop.
    pub(super) focus: FocusHandle,
    /// The Tab stop of the Mobile canvas's switch, out of studio mode.
    mobile: FocusHandle,
    /// Redraws the stage when the switch changes.
    _watch: Option<Task<()>>,
}

impl Power {
    /// The PC switch of the shared studio of [`UiServices`], if any.
    pub(super) fn new(cx: &Context<'_, PreviewStage>) -> Self {
        let services = cx.global::<UiServices>();
        let studio = services.studio.shared(&services.scenes.service).cloned();
        let watch = studio.as_ref().map(|studio| {
            let mut changes = studio.subscribe();
            cx.spawn(async move |this, cx| {
                while changes.changed().await.is_some() {
                    if this.update(cx, PreviewStage::power_changed).is_err() {
                        break;
                    }
                }
            })
        });
        let mut power = Self {
            studio,
            on: true,
            shown: (false, true),
            focus: cx.focus_handle().tab_stop(true),
            mobile: cx.focus_handle().tab_stop(true),
            _watch: watch,
        };
        power.on = power.is_on();
        power.shown = power.studio_state();
        power
    }

    /// Whether studio mode is on, and the Mobile canvas's previews.
    fn studio_state(&self) -> (bool, bool) {
        self.studio.as_ref().map_or((false, true), |studio| {
            (
                studio.is_enabled(),
                studio.is_preview_on(StudioCanvas::Mobile),
            )
        })
    }

    /// Whether the stage's preview is drawn.
    pub(super) fn is_on(&self) -> bool {
        self.studio
            .as_ref()
            .is_none_or(|studio| studio.is_preview_on(StudioCanvas::Pc))
    }
}

impl PreviewStage {
    /// The studio changed: redraw when the switch did, which starts the
    /// preview again once it is on.
    fn power_changed(&mut self, cx: &mut Context<'_, Self>) {
        let on = self.power.is_on();
        let studio = self.power.studio_state();
        if self.power.on != on || self.power.shown != studio {
            self.power.on = on;
            self.power.shown = studio;
            self.request_redraw(cx);
        }
    }

    /// `header` with the switch, and that the preview is off.
    pub(super) fn with_power(
        &self,
        mut header: Div,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let Some(studio) = &self.power.studio else {
            return header;
        };
        if !self.power.is_on() {
            header = header.child(header_meta(
                text(Key::StudioPreviewOff, language(cx)),
                palette,
            ));
        }
        let header = header.child(preview_switch(
            studio,
            StudioCanvas::Pc,
            &self.power.focus,
            palette,
            window,
            cx,
        ));
        // In studio mode it stands in the header of the Mobile Program,
        // which it turns off too.
        if self.mobile.is_none() || studio.is_enabled() {
            return header;
        }
        header.child(preview_switch(
            studio,
            StudioCanvas::Mobile,
            &self.power.mobile,
            palette,
            window,
            cx,
        ))
    }
}
