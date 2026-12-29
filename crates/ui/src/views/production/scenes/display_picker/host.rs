//! The scenes rail hosting the display picker (ADR-0196): opened from a
//! display source's menu, floating beside the rail at its top, closed by
//! Escape, Close or the loss of its source, the focus going back to the
//! sources.

use gpui::{anchored, deferred, div, point, prelude::*, AnyElement, Context, Focusable as _};
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::SourceKindTag;

use super::{DisplayPicker, PickerEvent};
use crate::tokens::{px, spacing};
use crate::views::production::scenes::ScenesRail;

impl ScenesRail {
    /// Open the display picker of the display source `source`, or bring
    /// the open one to it.
    pub(in crate::views::production::scenes) fn open_picker(
        &mut self,
        source: SourceId,
        cx: &mut Context<'_, Self>,
    ) {
        let is_display = self
            .snapshot
            .source(source)
            .is_some_and(|found| found.kind.tag() == SourceKindTag::Display);
        if !is_display {
            return;
        }
        if let Some((open, _)) = &self.picker {
            if open.read(cx).source() == source {
                self.pending_focus = Some(open.focus_handle(cx));
                return;
            }
        }
        let picker = cx.new(|cx| DisplayPicker::new(source, cx));
        let events = cx.subscribe(&picker, |rail, _, event: &PickerEvent, cx| match event {
            PickerEvent::Closed => rail.close_picker(cx),
        });
        self.pending_focus = Some(picker.focus_handle(cx));
        self.picker = Some((picker, events));
        cx.notify();
    }

    /// Close the display picker, giving the focus back to the sources.
    pub(in crate::views::production::scenes) fn close_picker(
        &mut self,
        cx: &mut Context<'_, Self>,
    ) {
        if self.picker.take().is_some() {
            self.pending_focus = Some(self.focus.list(self.selection.canvas()).clone());
            cx.notify();
        }
    }

    /// The display picker floating beside the rail, at its top, when it
    /// is open.
    pub(in crate::views::production::scenes) fn picker_overlay(&self) -> Option<AnyElement> {
        let (picker, _) = self.picker.as_ref()?;
        Some(
            div()
                .absolute()
                .top_0()
                .left(gpui::relative(1.0))
                .child(
                    deferred(
                        anchored()
                            .offset(point(px(spacing::S), px(0.0)))
                            .snap_to_window_with_margin(px(spacing::S))
                            .child(picker.clone()),
                    )
                    .with_priority(1),
                )
                .into_any_element(),
        )
    }
}
