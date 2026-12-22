//! The inspector's status line (ADR-0197): what the inspected source is
//! doing, in the words and with the icon of the source tree, and
//! Reconnect for a lost source when the build can reconnect. Read again
//! about once a second while the inspector is open.

use gpui::{div, prelude::*, ClickEvent, Context, Div, MouseButton, Role, Window};
use openrecord_application::ports::source_status::SourceStatus;
use openrecord_domain::ids::SourceId;
use openrecord_domain::scene::ItemContent;

use super::{SourceInspector, Stop};
use crate::components::{ghost_button, icon};
use crate::locale::{say, Key};
use crate::theme::Palette;
use crate::tokens::{font_size, line_height, px, spacing};
use crate::views::production::scenes::source_status::{status_icon, statuses_port, words};

/// Side of the status icon.
const ICON: f32 = 14.0;

/// The inspected source's status, as last read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Inspected {
    /// The source the item shows.
    pub(super) source: SourceId,
    /// What it is doing.
    pub(super) status: SourceStatus,
    /// Whether this build can reconnect.
    pub(super) can_reconnect: bool,
}

impl SourceInspector {
    /// Read the inspected source's status again; draw again when it
    /// changed.
    pub(super) fn refresh_status(&mut self, cx: &mut Context<'_, Self>) {
        let read = self.read_status(cx);
        if read != self.status {
            self.status = read;
            cx.notify();
        }
    }

    fn read_status(&self, cx: &Context<'_, Self>) -> Option<Inspected> {
        let (scene, item) = self.target?;
        let snapshot = self.service.snapshot();
        let ItemContent::Source(source) = snapshot.item(scene, item)?.content else {
            return None;
        };
        let port = statuses_port(cx);
        let status = port.statuses().remove(&source)?;
        Some(Inspected {
            source,
            status,
            can_reconnect: port.can_reconnect(),
        })
    }

    /// The status line, when the inspected source's status is known.
    pub(super) fn status_line(
        &mut self,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let inspected = self.status.clone()?;
        let said = words(&inspected.status);
        let (icon_name, color) = status_icon(&inspected.status, palette);
        let mut line = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing::XS))
            .child(icon(icon_name, ICON, color))
            .child(
                div()
                    .id("inspector-status")
                    .debug_selector(|| "inspector-status".to_owned())
                    .role(Role::Status)
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(font_size::CAPTION))
                    .line_height(px(line_height::CAPTION))
                    .text_color(palette.text_muted)
                    .child(said.line()),
            );
        if inspected.status.can_reconnect() && inspected.can_reconnect {
            let source = inspected.source;
            let button = ghost_button("inspector-reconnect", false, false, palette)
                .debug_selector(|| "inspector-reconnect".to_owned())
                .flex_none()
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .role(Role::Button)
                .aria_label(say(Key::InspectReconnectName))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |inspector, _: &ClickEvent, _, cx| {
                    inspector.reconnect(source, cx);
                }))
                .child(say(Key::RailReconnect));
            line = line.child(self.reach(button, Stop::Reconnect, order, palette, window, cx));
        }
        Some(line)
    }

    /// Ask for `source` to be opened again, and read its status at once.
    fn reconnect(&mut self, source: SourceId, cx: &mut Context<'_, Self>) {
        if statuses_port(cx).reconnect(source) {
            self.refresh_status(cx);
        }
    }
}
