//! The PC canvas's preview switch on the stage (TASK.md 5.7, ADR-0166,
//! ADR-0291).
//!
//! The switch is kept by the shared studio and drawn in the stage's
//! header. Off, the stage counts as unseen (`PreviewStage::shows`): its
//! polling loop ends and stops the preview, whose thread ends and whose
//! captures close, and nothing starts it again until the switch is back
//! on. The Mobile canvas's switch stands beside it out of studio mode, and
//! turns off the Mobile canvas of the stage. Without a shared studio there
//! is no switch and the preview is on.

use std::sync::Arc;

use gpui::{div, prelude::*, App, Context, Div, Entity, FocusHandle, Task, Window};
use openrecord_application::services::studio::StudioService;
use openrecord_domain::studio::StudioCanvas;

use super::super::layout::header_meta;
use super::super::studio::preview_switch::preview_switch;
use super::super::studio::{HeaderRoom, StudioBar};
use super::hint::Hint;
use super::PreviewStage;
use crate::locale::{language, text, Key};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::px;
use crate::views::projector::menu::ProjectorButton;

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

    /// The controls at the end of the header, less written the narrower
    /// it is: that the preview is off or else the `hint`, the canvases'
    /// switches, the studio mode controls and the projectors.
    pub(super) fn header_controls(&self, hint: Option<Hint>) -> HeaderControls {
        let studio = self.power.studio.clone();
        let enabled = studio.as_ref().is_some_and(|studio| studio.is_enabled());
        HeaderControls {
            hint,
            enabled,
            // In studio mode it stands in the header of the Mobile Program,
            // which it turns off too.
            mobile: (self.mobile.is_some() && !enabled).then(|| self.power.mobile.clone()),
            pc: self.power.focus.clone(),
            studio,
            bar: self.bar.clone(),
            projector: self.projector.clone(),
        }
    }
}

/// The controls at the end of the stage's header.
pub(super) struct HeaderControls {
    /// What the pointer can do on the canvases, shown where there is room.
    hint: Option<Hint>,
    studio: Option<Arc<StudioService>>,
    enabled: bool,
    pc: FocusHandle,
    mobile: Option<FocusHandle>,
    bar: Option<Entity<StudioBar>>,
    projector: Option<Entity<ProjectorButton>>,
}

impl HeaderControls {
    /// `header`, `width` design pixels wide, with the controls.
    pub(super) fn on(
        self,
        mut header: Div,
        width: f32,
        palette: &Palette,
        window: &mut Window,
        cx: &mut App,
    ) -> Div {
        let room = HeaderRoom::of(width, self.enabled);
        let labelled = room == HeaderRoom::Full;
        let off = self
            .studio
            .as_ref()
            .is_some_and(|studio| !studio.is_preview_on(StudioCanvas::Pc));
        if let Some(hint) = self.hint.filter(|_| labelled && !off) {
            header = header.child(
                header_meta(hint.fitting(width, self.enabled, window), palette)
                    .debug_selector(|| "stage-hint".to_owned())
                    .flex_shrink(1.0)
                    .min_w(px(0.0))
                    .truncate(),
            );
        }
        if let Some(studio) = &self.studio {
            if labelled && off {
                header = header.child(header_meta(
                    text(Key::StudioPreviewOff, language(cx)),
                    palette,
                ));
            }
            let mut switches = div().flex().flex_none().items_center();
            let canvases = [
                (StudioCanvas::Pc, Some(&self.pc)),
                (StudioCanvas::Mobile, self.mobile.as_ref()),
            ];
            for (canvas, focus) in canvases {
                if let Some(focus) = focus {
                    switches = switches.child(preview_switch(
                        studio, canvas, labelled, focus, palette, window, cx,
                    ));
                }
            }
            header = header.child(switches);
        }
        if let Some(bar) = &self.bar {
            bar.update(cx, |bar, _| bar.set_room(room));
        }
        header.children(self.bar).children(self.projector)
    }
}
