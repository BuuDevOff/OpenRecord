//! What each source is doing, in the source tree (ADR-0197).
//!
//! A source that is not simply open gets an icon on its row, with its
//! status in a tooltip and in the row's accessible description; the
//! item's menu starts with the same sentence and, for a lost source,
//! Reconnect. The rail reads the statuses from
//! [`statuses_port`] about once a second and is drawn again
//! only when they changed. The words and the icons are shared with the
//! inspector.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use gpui::{div, prelude::*, App, Context, Div, Hsla, Role, SharedString, Stateful, Task, Window};
#[cfg(test)]
use openrecord_application::ports::source_status::ContentProtectionProbe;
use openrecord_application::ports::source_status::{SourceStatus, SourceStatusPort};
use openrecord_application::services::source_status::PreviewSourceStatus;
#[cfg(test)]
use openrecord_application::services::source_status::SourceReconnects;
use openrecord_application::services::video_devices::ModeChoice;
use openrecord_domain::ids::SourceId;
use openrecord_domain::scene::ItemContent;
use openrecord_domain::studio::StudioCanvas;

use super::browser_settings::page_reason;
use super::menus::{entry_unless, Command, MenuLine};
use super::model::SourceRow;
use super::plugin_settings::plugin_reason;
use super::source_tree::with_instances;
use super::widgets::{ICON, ROW_BUTTON};
use super::ScenesRail;
use crate::components::{icon, pointer_tooltip, IconName};
use crate::locale::{current, fill, say, say_with, service_words, Key};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, radius};
use crate::views::production::selection::ItemOn;

/// How often the statuses are read again.
pub(in crate::views::production) const STATUS_INTERVAL: Duration = Duration::from_secs(1);

/// Why Reconnect is greyed out when the build cannot reconnect.
const NO_RECONNECT: Key = Key::RailNoReconnect;

/// The statuses of the sources, read from the preview and the scenes of
/// [`UiServices`] (ADR-0197), and from the Mobile canvas's preview for what
/// only that canvas shows (ADR-0419), a window that hides itself from capture
/// told by its content protection probe, and Reconnect sent where the
/// services say; without that, Reconnect is greyed out with the reason.
/// The tests may give both through [`TestWiring`] instead.
pub(in crate::views::production) fn statuses_port(cx: &App) -> Arc<dyn SourceStatusPort> {
    let services = cx.global::<UiServices>();
    // The Mobile canvas's preview draws the scenes of the shared studio.
    let mobile = services
        .studio
        .shared(&services.scenes.service)
        .and(services.studio.mobile_preview.clone());
    let port = PreviewSourceStatus::new(
        Arc::clone(&services.scenes.service),
        Arc::clone(&services.preview),
    )
    .with_mobile(mobile)
    .with_protection(Arc::clone(&services.content_protection))
    .with_reconnects(services.source_reconnects.clone());
    #[cfg(test)]
    let port = match cx.try_global::<TestWiring>() {
        Some(wiring) => port
            .with_reconnects(wiring.reconnects.clone())
            .with_protection(Arc::clone(&wiring.protection)),
        None => port,
    };
    Arc::new(port)
}

/// What the tests hand the statuses: where Reconnect goes and how
/// windows are shown to capture.
#[cfg(test)]
pub(in crate::views::production) struct TestWiring {
    /// Where Reconnect goes; `None`: greyed out.
    pub reconnects: Option<Arc<SourceReconnects>>,
    /// How windows are shown to capture.
    pub protection: Arc<dyn ContentProtectionProbe>,
}

#[cfg(test)]
impl gpui::Global for TestWiring {}

/// The words of a status: a short label and a sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::views::production) struct StatusWords {
    /// One or two words.
    pub label: &'static str,
    /// What it means, in one or two sentences.
    pub sentence: SharedString,
}

impl StatusWords {
    /// The label and the sentence, for a tooltip or a description.
    pub(in crate::views::production) fn line(&self) -> SharedString {
        say_with(
            Key::RailStatusLine,
            &[("label", self.label), ("sentence", &self.sentence)],
        )
        .into()
    }
}

/// The words of `status`. Reasons come from the application, which keeps
/// user content out of them.
pub(in crate::views::production) fn words(status: &SourceStatus) -> StatusWords {
    let (label, sentence): (Key, SharedString) = match status {
        SourceStatus::Open => (Key::RailStatusOpen, say(Key::RailStatusOpenBody).into()),
        SourceStatus::Waiting => (
            Key::RailStatusWaiting,
            say(Key::RailStatusWaitingBody).into(),
        ),
        SourceStatus::Protected => (
            Key::RailStatusProtected,
            say(Key::RailStatusProtectedBody).into(),
        ),
        SourceStatus::Excluded => (
            Key::RailStatusExcluded,
            say(Key::RailStatusExcludedBody).into(),
        ),
        SourceStatus::AwaitingDevice => (
            Key::RailStatusUnplugged,
            say(Key::RailStatusUnpluggedBody).into(),
        ),
        SourceStatus::OtherFormat { running } => (
            Key::DeviceOtherFormat,
            fill(
                Key::DeviceOtherFormatSentence,
                current(),
                &[("mode", &ModeChoice::from(*running).label())],
            )
            .into(),
        ),
        SourceStatus::Lost { reason } => (Key::RailStatusLost, service_words(reason).into()),
        SourceStatus::NotDrawn { reason } => (
            Key::RailStatusNotShown,
            plugin_reason(reason)
                .or_else(|| page_reason(reason))
                .map_or_else(|| service_words(reason).into(), Into::into),
        ),
    };
    StatusWords {
        label: say(label),
        sentence,
    }
}

/// The icon of `status` and its colour.
pub(in crate::views::production) fn status_icon(
    status: &SourceStatus,
    palette: &Palette,
) -> (IconName, Hsla) {
    match status {
        SourceStatus::Open | SourceStatus::Waiting => (IconName::Info, palette.text_faint),
        SourceStatus::OtherFormat { .. } => (IconName::Info, palette.text_muted),
        SourceStatus::Lost { .. } => (IconName::Warning, palette.error_text),
        SourceStatus::Protected
        | SourceStatus::Excluded
        | SourceStatus::AwaitingDevice
        | SourceStatus::NotDrawn { .. } => (IconName::Warning, palette.text_muted),
    }
}

/// Call `refresh` on the view every [`STATUS_INTERVAL`] while it lives.
pub(in crate::views::production) fn poll<T: 'static>(
    cx: &mut Context<'_, T>,
    refresh: fn(&mut T, &mut Context<'_, T>),
) -> Task<()> {
    cx.spawn(async move |this, cx| loop {
        cx.background_executor().timer(STATUS_INTERVAL).await;
        if this.update(cx, refresh).is_err() {
            break;
        }
    })
}

/// The statuses the rail last read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Statuses {
    by_source: HashMap<SourceId, SourceStatus>,
    can_reconnect: bool,
}

impl ScenesRail {
    /// Read the statuses again; draw the rail again when they changed.
    pub(super) fn refresh_statuses(&mut self, cx: &mut Context<'_, Self>) {
        self.refresh_canvases(cx);
        let port = statuses_port(cx);
        let read = Statuses {
            by_source: port.statuses(),
            can_reconnect: port.can_reconnect(),
        };
        if read != self.statuses {
            self.statuses = read;
            cx.notify();
        }
    }

    /// The source `item` shows, and its status.
    pub(super) fn item_status(&self, item: ItemOn) -> Option<(SourceId, &SourceStatus)> {
        let found = self.item_on(item)?;
        let ItemContent::Source(source) = found.content else {
            return None;
        };
        self.statuses
            .by_source
            .get(&source)
            .map(|status| (source, status))
    }

    /// The row's accessible description: the canvases that show it when each
    /// has a list, its caption, then its status when it is not simply open.
    pub(super) fn row_description(&self, row: &SourceRow) -> SharedString {
        let caption = self.places(row).map_or_else(
            || row.caption.clone(),
            |places| format!("{places}. {}", row.caption),
        );
        let caption = with_instances(caption, row);
        match self.item_status(row.on()) {
            Some((_, status)) if status.is_notable() => {
                format!("{caption}. {}", words(status).line()).into()
            }
            _ => caption.into(),
        }
    }

    /// The icon of `row`'s status, with its tooltip, when the status is
    /// not simply open.
    pub(super) fn status_badge(
        &self,
        row: &SourceRow,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Stateful<Div>> {
        let (_, status) = self.item_status(row.on())?;
        if !status.is_notable() {
            return None;
        }
        let raw = row.item.get();
        let line = words(status).line();
        let (icon_name, color) = status_icon(status, palette);
        let (id, tip) = match row.canvas {
            StudioCanvas::Pc => ("source-status", "source-status-tip"),
            StudioCanvas::Mobile => ("mobile-source-status", "mobile-source-status-tip"),
        };
        let badge = div()
            .id((id, raw))
            .role(Role::Image)
            .aria_label(line.clone())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(ROW_BUTTON))
            .rounded(px(radius::SM))
            .child(icon(icon_name, ICON, color));
        #[cfg(test)]
        let badge = badge.debug_selector(move || format!("{id}-{raw}"));
        Some(pointer_tooltip(
            badge,
            (tip, raw),
            line,
            palette,
            window,
            cx,
        ))
    }

    /// The first lines of `item`'s menu: its status and, for a lost
    /// source, Reconnect. None while it is simply open.
    pub(super) fn status_lines(&self, item: ItemOn) -> Vec<MenuLine> {
        let Some((source, status)) = self.item_status(item) else {
            return Vec::new();
        };
        if !status.is_notable() {
            return Vec::new();
        }
        let mut lines = vec![MenuLine::Caption(words(status).line().to_string())];
        if status.can_reconnect() {
            let blocked = (!self.statuses.can_reconnect).then(|| say(NO_RECONNECT).to_owned());
            lines.push(entry_unless(
                say(Key::RailReconnect),
                &[],
                Command::Reconnect(source),
                blocked,
            ));
        }
        lines.push(MenuLine::Separator);
        lines
    }

    /// Ask for `source` to be opened again, and read the statuses at once.
    pub(super) fn reconnect_source(&mut self, source: SourceId, cx: &mut Context<'_, Self>) {
        let port = statuses_port(cx);
        if port.reconnect(source) {
            self.refresh_statuses(cx);
        }
    }
}
