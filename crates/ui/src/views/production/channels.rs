//! Channels panel: the user's configured destinations, each with a
//! go-live switch and its live status (TASK.md 9.5a, ADR-0072).
//!
//! The list comes from the destination repository and is written back
//! through it; Production never shows an ingest URL or anything from the
//! credential store. While a stream runs, each channel it was started for
//! reads its own status from the stream status port: connecting, live
//! with the time and the bitrate, congested with the frames it dropped,
//! reconnecting with the attempt, failed with a short reason and a Retry
//! (a Tab stop), stopped. A Retry connects that channel again and nothing
//! else.
//!
//! With channels of several platforms on and no stream running, a note
//! under the rows says which of these platforms forbid streaming elsewhere
//! at the same time, set conditions, or have no rule Open Record knows
//! (ADR-0341). Go Live starts all the same.
//!
//! The rows, with every text they show, are worked out when the list, a
//! switch, a retry or the stream's statuses change, not while drawing.

use std::fmt;

use gpui::{
    div, prelude::*, Context, Div, FocusHandle, FontWeight, Hsla, Role, SharedString, Stateful,
    Toggled, Window,
};
use openrecord_application::ports::live::upload::RELAY_DESTINATION;
use openrecord_application::ports::panel_windows::PanelKind;
use openrecord_application::ports::streaming::{DestinationStatus, LinkStatus};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::{self, PlatformInfo};
use openrecord_domain::plugin::PluginId;
use openrecord_domain::stream::{
    addressed_plugin, simultaneous, Destination, DestinationState, Protocol,
};

use super::layout::{header_count, panel_header};
use super::stream_status::{link_line, CongestionWatch};
use super::transport::reachable;
use super::{ProductionEvent, ProductionView};
use crate::components::{
    button, empty_state, ghost_button, glass_panel, platform_badge, status_dot, tab_stop, toggle,
    ButtonKind, StatusTone,
};
use crate::locale::{fill, platform_name, say, text, Key, Language, Reason, Sentence};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Height of a channel row, in logical pixels.
const ROW_HEIGHT: f32 = 44.0;
/// Size of the platform badge in a row.
const BADGE: f32 = 28.0;
/// Most of the rail the channel list takes while a drawer is open.
const SHARE_WITH_DRAWER: f32 = 0.45;
/// Corner radius of a switch, for its focus ring.
const SWITCH_RADIUS: f32 = 11.0;

/// The label of a failed channel's Retry.
pub const RETRY: Key = Key::PanelRetry;
/// What a Retry in flight says.
pub const RETRYING: Key = Key::PanelRetrying;

/// Shown for a channel the user left unnamed.
const UNNAMED: Key = Key::ChannelUnnamed;
/// Shown for a platform missing from the catalog. The raw identifier is
/// never shown (`PlatformId`).
const UNKNOWN_PLATFORM: Key = Key::PlatformUnknown;

/// User-facing name of `protocol`.
pub fn protocol_label(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Rtmp => "RTMP",
        Protocol::Rtmps => "RTMPS",
        Protocol::Srt => "SRT",
        Protocol::Whip => "WHIP",
        Protocol::Plugin => say(Key::DestPluginName),
    }
}

/// How a channel's connection state reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelStatus {
    /// One word for the state.
    pub label: &'static str,
    /// Its tone.
    pub tone: StatusTone,
}

/// What a live channel that drops video reads as, in `language`.
fn congested(language: Language) -> ChannelStatus {
    ChannelStatus {
        label: text(Key::StreamCongested, language),
        tone: StatusTone::Warning,
    }
}

/// The status of a channel whose connection state is `state`, in
/// `language`; `None` while the stream reports none for it, which reads
/// as offline.
pub fn channel_status(state: Option<DestinationState>, language: Language) -> ChannelStatus {
    let (key, tone) = match state {
        None | Some(DestinationState::Idle) => (Key::ChannelOffline, StatusTone::Neutral),
        Some(DestinationState::Stopped) => (Key::ChannelStopped, StatusTone::Neutral),
        Some(DestinationState::Connecting) => (Key::ChannelConnecting, StatusTone::Warning),
        Some(DestinationState::Live) => (Key::StreamLive, StatusTone::Accent),
        Some(DestinationState::Reconnecting { .. }) => {
            (Key::ChannelReconnecting, StatusTone::Warning)
        }
        Some(DestinationState::Stopping) => (Key::ChannelStopping, StatusTone::Neutral),
        Some(DestinationState::Failed) => (Key::ChannelFailed, StatusTone::Danger),
    };
    ChannelStatus {
        label: text(key, language),
        tone,
    }
}

/// A channel's Retry, while its destination failed and the stream runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetryControl {
    /// Its accessible name, naming the channel.
    pub label: SharedString,
    /// A retry of it is in flight: the control waits.
    pub pending: bool,
}

/// One row of the Channels panel, as displayed.
#[derive(Debug, Clone, PartialEq)]
pub struct ChannelRow {
    /// The destination.
    pub id: DestinationId,
    /// Channel name or handle.
    pub channel: SharedString,
    /// Catalog entry of its platform, if the catalog knows it.
    pub platform: Option<&'static PlatformInfo>,
    /// Platform name, or a neutral stand-in.
    pub platform_name: &'static str,
    /// Transport protocol.
    pub protocol: &'static str,
    /// Whether it goes live with the next stream.
    pub enabled: bool,
    /// Whether a change to it is being saved.
    pub pending: bool,
    /// Connection status.
    pub status: ChannelStatus,
    /// Second line of the row: the status, then the platform and the
    /// protocol, or what the stream reports (time live and bitrate, the
    /// congestion and the frames dropped, the attempt, the failure).
    pub detail: SharedString,
    /// The row's accessible description: the full failure sentence, why
    /// it reconnects, or the congestion and the frames it dropped.
    pub reason: Option<SharedString>,
    /// Its Retry, while it failed and the stream runs.
    pub retry: Option<RetryControl>,
    /// The switch's accessible name.
    pub switch_label: SharedString,
}

impl ChannelRow {
    /// The row for `destination`, with nothing from a stream.
    #[cfg(test)]
    pub fn from_destination(destination: &Destination, pending: bool, language: Language) -> Self {
        Self::new(destination, pending, None, false, None, language)
    }

    /// The row for `destination`, whose stream status is `live`;
    /// `congested` when the last reads count it as congested; `retry` says
    /// whether a failure can be retried now, and whether a retry of it is
    /// in flight. Its text is in `language`.
    fn new(
        destination: &Destination,
        pending: bool,
        live: Option<&DestinationStatus>,
        congested_now: bool,
        retry: Option<bool>,
        language: Language,
    ) -> Self {
        let platform = platform::find(&destination.platform);
        let channel = destination.channel.trim();
        let channel: SharedString = if channel.is_empty() {
            text(UNNAMED, language).into()
        } else {
            SharedString::from(channel.to_owned())
        };
        let platform_name = platform.map_or(text(UNKNOWN_PLATFORM, language), |platform| {
            platform_name(platform, language)
        });
        let protocol = protocol_label(destination.protocol);
        // A plugin has no protocol to say: which one it is instead.
        let address = destination.ingest_url.as_deref();
        let plugin = address.and_then(addressed_plugin);
        let reached = plugin.as_ref().map_or(protocol, PluginId::as_str);
        let report = live.map(|live| link_line(live, congested_now, language));
        let status = if report.as_ref().is_some_and(|line| line.congested) {
            congested(language)
        } else {
            channel_status(live.map(|live| live.status.state()), language)
        };
        let detail = report
            .as_ref()
            .and_then(|line| line.text.clone())
            .unwrap_or_else(|| {
                fill(
                    Key::ChannelDetail,
                    language,
                    &[
                        ("status", status.label),
                        ("platform", platform_name),
                        ("protocol", reached),
                    ],
                )
                .into()
            });
        let failed = report.as_ref().is_some_and(|line| line.failed);
        let name = [("channel", channel.as_ref())];
        let retry = retry.filter(|_| failed).map(|pending| RetryControl {
            label: fill(Key::ChannelRetryName, language, &name).into(),
            pending,
        });
        let switch_label = fill(Key::ChannelSwitchName, language, &name).into();
        Self {
            id: destination.id,
            switch_label,
            channel,
            platform,
            platform_name,
            protocol,
            enabled: destination.enabled,
            pending,
            status,
            detail,
            reason: report.and_then(|line| line.reason),
            retry,
        }
    }
}

/// The channel list held by the view: the repository's last answer, plus
/// the switches being saved, the stream's statuses and the retries in
/// flight.
///
/// Reloads are numbered so a slow, older answer never replaces a newer
/// one, and a channel whose switch is being saved keeps its local value
/// until the save completes and the next reload reports the truth.
#[derive(Default)]
pub struct ChannelList {
    destinations: Vec<Destination>,
    loaded: bool,
    pending: Vec<DestinationId>,
    load_error: Option<Sentence>,
    save_error: Option<Sentence>,
    issued: u64,
    applied: u64,
    /// The stream's last statuses, one per destination it was started for.
    live: Vec<DestinationStatus>,
    /// Which of them are congested, by the reads so far.
    watch: CongestionWatch,
    /// The congested ones at the last read.
    congested: Vec<DestinationId>,
    /// Whether a failed destination can be retried: the stream runs.
    retry_offered: bool,
    /// Destinations whose retry is in flight.
    retrying: Vec<DestinationId>,
    /// The rows, kept up to date with everything above.
    shown: Vec<ChannelRow>,
    /// "2 of 3 on", kept up to date with the list.
    meta: SharedString,
    /// What the platforms say about going live together, one line each.
    terms: Vec<SharedString>,
    /// The language of the rows (ADR-0158).
    language: Language,
}

impl fmt::Debug for ChannelList {
    // Destinations are not printed: a custom ingest URL may embed a key.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChannelList")
            .field("count", &self.destinations.len())
            .field("loaded", &self.loaded)
            .field("pending", &self.pending.len())
            .field("live", &self.live.len())
            .field("retrying", &self.retrying.len())
            .finish_non_exhaustive()
    }
}

impl ChannelList {
    /// The rows to display, in the user's order.
    pub fn rows(&self) -> &[ChannelRow] {
        &self.shown
    }

    /// "2 of 3 on", for the panel's header.
    pub fn meta(&self) -> &SharedString {
        &self.meta
    }

    /// What to know before going live on these platforms together; empty
    /// while the stream runs, or with nothing to say.
    pub fn terms(&self) -> &[SharedString] {
        &self.terms
    }

    /// How many channels are switched on.
    pub fn enabled_count(&self) -> usize {
        self.destinations.iter().filter(|d| d.enabled).count()
    }

    /// Whether the repository has answered at least once.
    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    /// Errors to show, most recent action first.
    pub fn errors(&self) -> impl Iterator<Item = SharedString> + '_ {
        self.save_error
            .iter()
            .chain(self.load_error.iter())
            .map(|error| error.said_in(self.language).into())
    }

    /// Whether any row offers its Retry: a failed channel that is switched
    /// on, while the stream runs.
    pub fn offers_retry(&self) -> bool {
        self.shown.iter().any(|row| row.retry.is_some())
    }

    /// Whether a retry is in flight.
    pub fn is_retrying(&self) -> bool {
        !self.retrying.is_empty()
    }

    /// Number the next reload.
    pub fn begin_reload(&mut self) -> u64 {
        self.issued += 1;
        self.issued
    }

    /// Apply the answer to reload `sequence`. Returns whether anything
    /// shown changed.
    pub fn apply_reload(
        &mut self,
        sequence: u64,
        result: Result<Vec<Destination>, Reason>,
    ) -> bool {
        if sequence <= self.applied {
            return false;
        }
        self.applied = sequence;
        let changed = match result {
            Ok(mut fresh) => {
                for destination in &mut fresh {
                    if self.pending.contains(&destination.id) {
                        if let Some(local) =
                            self.destinations.iter().find(|d| d.id == destination.id)
                        {
                            destination.enabled = local.enabled;
                        }
                    }
                }
                let changed =
                    !self.loaded || self.load_error.is_some() || fresh != self.destinations;
                self.destinations = fresh;
                self.loaded = true;
                self.load_error = None;
                changed
            }
            Err(error) => {
                let message = Sentence::new(Key::PanelChannelsUnread).with_reason("error", error);
                let changed = self.load_error.as_ref() != Some(&message);
                self.load_error = Some(message);
                changed
            }
        };
        if changed {
            self.reshow();
        }
        changed
    }

    /// Flip the switch of `id` locally and return the record to save, or
    /// `None` when it is unknown or a save of it is already in flight.
    pub fn begin_toggle(&mut self, id: DestinationId) -> Option<Destination> {
        if self.pending.contains(&id) {
            return None;
        }
        let destination = self.destinations.iter_mut().find(|d| d.id == id)?;
        destination.enabled = !destination.enabled;
        let saved = destination.clone();
        self.pending.push(id);
        self.save_error = None;
        self.reshow();
        Some(saved)
    }

    /// The save of `id` completed with `result`. The caller reloads next.
    ///
    /// Answers to reloads issued before now are dropped: they may have
    /// read the repository before the save landed, and the caller's reload
    /// reports the truth. A failed save puts the switch back as it was, so
    /// it never shows a value that was not saved, even if that reload
    /// fails too.
    pub fn finish_toggle(&mut self, id: DestinationId, result: Result<(), Reason>) {
        self.pending.retain(|pending| *pending != id);
        self.applied = self.issued;
        if let Err(error) = result {
            if let Some(destination) = self.destinations.iter_mut().find(|d| d.id == id) {
                destination.enabled = !destination.enabled;
            }
            self.save_error =
                Some(Sentence::new(Key::PanelSwitchNotSaved).with_clause("error", error));
        }
        self.reshow();
    }

    /// The switch was saved and the running stream did not follow it, or a
    /// Retry was refused, for the reason `refused` says; it is shown until
    /// the next switch or Retry.
    pub fn not_followed(&mut self, refused: Option<Sentence>) {
        if refused.is_some() {
            self.save_error = refused;
        }
    }

    /// Show the stream's `statuses`; `retry_offered` while the stream
    /// runs. Returns whether anything shown changed.
    pub fn apply_live(&mut self, statuses: Vec<DestinationStatus>, retry_offered: bool) -> bool {
        if statuses == self.live && retry_offered == self.retry_offered {
            return false;
        }
        self.congested = self.watch.observe(&statuses);
        self.live = statuses;
        self.retry_offered = retry_offered;
        let before = self.shown.clone();
        self.reshow();
        before != self.shown
    }

    /// The upload of each channel the stream reports live, in the
    /// user's order: its name and the bitrate measured over the last
    /// update, in kb/s (the Performance panel, ADR-0240).
    pub fn uploads(&self) -> Vec<(SharedString, u32)> {
        self.live
            .iter()
            .filter_map(|status| {
                let LinkStatus::Live { bitrate_kbps, .. } = status.status else {
                    return None;
                };
                let row = self.shown.iter().find(|row| row.id == status.destination)?;
                Some((row.channel.clone(), bitrate_kbps))
            })
            .collect()
    }

    /// Say the rows in `language` from now on. Returns whether anything
    /// shown changed.
    pub fn set_language(&mut self, language: Language) -> bool {
        if language == self.language {
            return false;
        }
        self.language = language;
        let before = self.shown.clone();
        self.reshow();
        before != self.shown
    }

    /// Offer Retry or not, as the stream's state now says, keeping the
    /// statuses shown: a stream that is ending offers none.
    pub fn set_retry_offered(&mut self, retry_offered: bool) {
        if retry_offered != self.retry_offered {
            self.retry_offered = retry_offered;
            self.reshow();
        }
    }

    /// The destinations among `ids` whose Retry is shown and not already
    /// in flight, now marked in flight.
    pub fn begin_retry(&mut self, ids: &[DestinationId]) -> Vec<DestinationId> {
        let mut ready: Vec<DestinationId> = self
            .shown
            .iter()
            .filter(|row| ids.contains(&row.id))
            .filter(|row| row.retry.as_ref().is_some_and(|retry| !retry.pending))
            .map(|row| row.id)
            .collect();
        // The relay has no row of its own: its failure is retried from the
        // summary beside Go Live alone (ADR-0179).
        if ids.contains(&RELAY_DESTINATION)
            && self.retry_offered
            && !self.retrying.contains(&RELAY_DESTINATION)
            && self.live.iter().any(|status| {
                status.destination == RELAY_DESTINATION
                    && matches!(status.status, LinkStatus::Failed { .. })
            })
        {
            ready.push(RELAY_DESTINATION);
        }
        if !ready.is_empty() {
            self.save_error = None;
            self.retrying.extend_from_slice(&ready);
            self.reshow();
        }
        ready
    }

    /// The retries of `ids` returned; `statuses` were read after them.
    pub fn finish_retry(
        &mut self,
        ids: &[DestinationId],
        statuses: Vec<DestinationStatus>,
        retry_offered: bool,
    ) {
        self.retrying.retain(|id| !ids.contains(id));
        self.congested = self.watch.observe(&statuses);
        self.live = statuses;
        self.retry_offered = retry_offered;
        self.reshow();
    }

    fn reshow(&mut self) {
        let live = &self.live;
        let offered = self.retry_offered;
        let retrying = &self.retrying;
        self.shown = self
            .destinations
            .iter()
            .map(|destination| {
                let status = live
                    .iter()
                    .find(|status| status.destination == destination.id);
                // A channel switched off is not connected again, even if it
                // failed before it was switched off.
                let retry =
                    (offered && destination.enabled).then(|| retrying.contains(&destination.id));
                ChannelRow::new(
                    destination,
                    self.pending.contains(&destination.id),
                    status,
                    self.congested.contains(&destination.id),
                    retry,
                    self.language,
                )
            })
            .collect();
        self.meta = fill(
            Key::PanelChannelsOn,
            self.language,
            &[
                ("on", &self.enabled_count().to_string()),
                ("count", &self.destinations.len().to_string()),
            ],
        )
        .into();
        // The statuses of the last stream stay after it, so they alone do
        // not say that one runs.
        let on_air = self.retry_offered
            || self.live.iter().any(|status| {
                !matches!(
                    status.status,
                    LinkStatus::Idle | LinkStatus::Stopped | LinkStatus::Failed { .. }
                )
            });
        self.terms = if on_air {
            Vec::new()
        } else {
            let on = self.destinations.iter().filter(|d| d.enabled);
            let platforms: Vec<_> = on.map(|d| d.platform.clone()).collect();
            terms_lines(&simultaneous::notes(&platforms), self.language)
        };
    }
}

/// `notes` as the panel says them in `language`: what they are about, a
/// line per kind of rule, then where the details are. Empty for no note.
fn terms_lines(notes: &simultaneous::TermsNotes, language: Language) -> Vec<SharedString> {
    if notes.is_empty() {
        return Vec::new();
    }
    let rules = [
        (Key::GoLiveTermsForbidden, &notes.forbidden),
        (Key::GoLiveTermsConditions, &notes.conditions),
        (Key::GoLiveTermsUnknown, &notes.unknown),
    ]
    .into_iter()
    .filter(|(_, platforms)| !platforms.is_empty())
    .map(|(key, platforms)| {
        let names: Vec<&str> = platforms
            .iter()
            .map(|id| {
                platform::find(id).map_or_else(|| text(UNKNOWN_PLATFORM, language), |p| p.name)
            })
            .collect();
        fill(key, language, &[("platforms", &names.join(", "))]).into()
    });
    std::iter::once(text(Key::GoLiveTermsTitle, language).into())
        .chain(rules)
        .chain([text(Key::GoLiveTermsMore, language).into()])
        .collect()
}

/// Render the Channels panel. `shares_rail` is set while a drawer sits
/// below it.
pub(super) fn render(
    view: &ProductionView,
    palette: &Palette,
    shares_rail: bool,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    let list = &view.channels;
    let rows = list.rows();
    let mut header = panel_header(say(Key::PanelChannels), palette);
    if !rows.is_empty() {
        header = header.child(header_count(list.meta().clone(), palette));
    }
    let manage = ghost_button("channels-manage", false, false, palette)
        .role(Role::Button)
        .aria_label(say(Key::PanelManageName))
        .on_click(cx.listener(|_, _, _, cx| cx.emit(ProductionEvent::OpenDestinationSettings)))
        .child(say(Key::PanelManage));
    header = header.child(tab_stop(
        manage,
        "channels-manage",
        radius::SM,
        palette,
        window,
        cx,
    ));
    header = header.children(view.panels.button(PanelKind::Channels, cx));

    let mut panel = glass_panel(palette)
        .children(view.light.overlay("channels", palette))
        .min_h(px(0.0))
        .child(header);
    #[cfg(test)]
    {
        panel = panel.debug_selector(|| "channels-panel".to_owned());
    }
    panel = if shares_rail {
        panel
            .flex_shrink(1.0)
            .max_h(gpui::relative(SHARE_WITH_DRAWER))
    } else {
        panel.flex_1()
    };
    for error in list.errors() {
        panel = panel.child(error_line(error, palette));
    }

    if !list.is_loaded() {
        if list.errors().next().is_none() {
            panel = panel.child(caption(say(Key::PanelLoadingChannels), palette));
        }
        return panel;
    }
    if rows.is_empty() {
        return panel.child(empty(palette, window, cx));
    }

    // 4 px between rows: two channels switched on keep their rims apart,
    // and rows step on the 4 px grid (48 px).
    let mut scroller = div()
        .id("channel-list")
        .flex()
        .flex_col()
        .gap(px(spacing::XS))
        .min_h(px(0.0))
        .overflow_y_scroll();
    for row in rows {
        let focus = view.channel_focus.get(&row.id);
        scroller = scroller
            .child(channel_row(row, focus, palette, window, cx))
            .children(failure_note(row, palette));
    }
    // Under the rows, in what scrolls: it takes no room from them.
    if !list.terms().is_empty() {
        scroller = scroller.child(terms_note(list.terms(), palette));
    }
    panel
        .child(caption(say(Key::PanelChannelsNote), palette))
        .child(scroller)
}

/// The panel without any channel: an invitation to add one.
fn empty(palette: &Palette, window: &mut Window, cx: &mut Context<'_, ProductionView>) -> Div {
    let add = button(
        "channels-add",
        say(Key::DestAdd),
        ButtonKind::Primary,
        false,
        palette,
    )
    .role(Role::Button)
    .aria_label(say(Key::PanelAddDestination))
    .on_click(cx.listener(|_, _, _, cx| cx.emit(ProductionEvent::OpenDestinationSettings)));
    empty_state(
        say(Key::PanelNoChannels),
        say(Key::PanelNoChannelsBody),
        palette,
    )
    .child(div().pt(px(spacing::S)).child(tab_stop(
        add,
        "channels-add",
        radius::MD,
        palette,
        window,
        cx,
    )))
}

fn channel_row(
    row: &ChannelRow,
    focus: Option<&FocusHandle>,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    let badge = match row.platform {
        Some(platform) => platform_badge(platform, BADGE),
        None => unknown_badge(palette),
    };
    let rim = if row.enabled {
        Hsla {
            a: palette.shared.accent_edge.a * 0.6,
            ..palette.shared.accent_edge
        }
    } else {
        Hsla {
            a: 0.0,
            ..palette.border
        }
    };
    let text = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            div()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.text)
                .child(row.channel.clone()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .min_w(px(0.0))
                .child(status_dot(row.status.tone, palette))
                .child(status_text(row, palette)),
        );

    let base = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(spacing::S))
        .h(px(ROW_HEIGHT))
        .px(px(spacing::S))
        .rounded(px(radius::MD))
        .border_1()
        .border_color(rim)
        .child(badge)
        .child(text)
        .children(
            row.retry
                .as_ref()
                .zip(focus)
                .map(|(retry, focus)| retry_button(row.id, retry, focus, palette, window, cx)),
        )
        .child(switch(row, palette, window, cx));
    #[cfg(test)]
    let base = {
        let id = row.id.get();
        base.debug_selector(move || format!("channel-row-{id}"))
    };
    let base = if row.enabled {
        base.bg(palette.raised)
    } else {
        base
    };
    if row.pending {
        base.opacity(0.6)
    } else {
        base
    }
}

/// Why a channel failed and what to do about it, whole under its row while
/// it can be retried: the row's own line is short of room.
fn failure_note(row: &ChannelRow, palette: &Palette) -> Option<Div> {
    row.retry.as_ref()?;
    let note = caption(row.reason.clone()?, palette)
        .px(px(spacing::S))
        .pb(px(spacing::XS))
        .text_color(palette.text_muted);
    #[cfg(test)]
    let note = {
        let id = row.id.get();
        note.debug_selector(move || format!("channel-why-{id}"))
    };
    Some(note)
}

fn switch(
    row: &ChannelRow,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    let switch = toggle(("channel-switch", row.id.get()), row.enabled, palette)
        .role(Role::Switch)
        .aria_label(row.switch_label.clone())
        .aria_toggled(Toggled::from(row.enabled));
    let key = ("channel-switch", row.id.get());
    let switch = tab_stop(switch, key, SWITCH_RADIUS, palette, window, cx);
    if row.pending {
        // Saving: no handler, so a second press cannot overtake the first.
        switch.aria_description(say(Key::PanelSaving))
    } else {
        let id = row.id;
        switch.on_click(cx.listener(move |view, _, _, cx| view.toggle_channel(id, cx)))
    }
}

/// The row's second line: what the stream reports, read out as a status
/// with the full failure sentence as its description.
fn status_text(row: &ChannelRow, palette: &Palette) -> Stateful<Div> {
    let text = div()
        .id(("channel-status", row.id.get()))
        .min_w(px(0.0))
        .truncate()
        .text_size(px(font_size::CAPTION))
        .text_color(palette.text_faint)
        .role(Role::Status)
        .aria_label(row.detail.clone())
        .child(row.detail.clone());
    match &row.reason {
        Some(reason) => text.aria_description(reason.clone()),
        None => text,
    }
}

/// Retry, on a channel that failed while the stream runs: it connects
/// that channel again and nothing else. A Tab stop with the focus ring;
/// a press keeps the focus where it is.
fn retry_button(
    id: DestinationId,
    retry: &RetryControl,
    focus: &FocusHandle,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    let element = ghost_button(("channel-retry", id.get()), false, retry.pending, palette)
        .role(Role::Button)
        .aria_label(retry.label.clone())
        .child(say(RETRY));
    #[cfg(test)]
    let element = element.debug_selector(move || format!("channel-retry-{}", id.get()));
    let element = reachable(element, focus, radius::SM, palette, window);
    if retry.pending {
        // In flight: no handler, so a second press cannot start another.
        element.aria_description(say(RETRYING))
    } else {
        element.on_click(cx.listener(move |view, _, _, cx| view.run_retry(&[id], cx)))
    }
}

/// A neutral tile for a platform the catalog does not know.
fn unknown_badge(palette: &Palette) -> Div {
    div()
        .flex_none()
        .size(px(BADGE))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px((BADGE * 0.28).round()))
        .bg(palette.panel_strong)
        .border_1()
        .border_color(palette.border)
        .text_size(px((BADGE * 0.5).round()))
        .font_weight(FontWeight::BOLD)
        .text_color(palette.text_muted)
        .child("?")
}

fn caption(text: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .flex_none()
        .text_size(px(font_size::CAPTION))
        .text_color(palette.text_faint)
        .child(text.into())
}

/// What the platforms say about going live together, as one note.
fn terms_note(lines: &[SharedString], palette: &Palette) -> Div {
    let note = div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(px(spacing::XS))
        .pt(px(spacing::XS))
        .children(lines.iter().map(|line| caption(line.clone(), palette)));
    #[cfg(test)]
    let note = note.debug_selector(|| "channels-terms".to_owned());
    note
}

fn error_line(text: SharedString, palette: &Palette) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(6.0))
        .text_size(px(font_size::CAPTION))
        .text_color(palette.text_muted)
        .child(
            div()
                .pt(px(3.0))
                .child(status_dot(StatusTone::Danger, palette)),
        )
        .child(div().flex_1().min_w(px(0.0)).child(text))
}

#[cfg(test)]
mod tests {
    use openrecord_domain::platform::PlatformId;

    use super::*;

    fn destination(id: u64, platform: PlatformId, channel: &str, enabled: bool) -> Destination {
        Destination {
            id: DestinationId::from_raw(id),
            platform,
            channel: channel.to_owned(),
            protocol: Protocol::Rtmps,
            ingest_url: None,
            enabled,
        }
    }

    fn loaded(destinations: Vec<Destination>) -> ChannelList {
        let mut list = ChannelList::default();
        let sequence = list.begin_reload();
        assert!(list.apply_reload(sequence, Ok(destinations)));
        list
    }

    #[test]
    fn a_known_platform_shows_its_name_and_badge() {
        let row = ChannelRow::from_destination(
            &destination(1, PlatformId::custom(), "studio-main", true),
            false,
            Language::English,
        );
        assert_eq!(row.platform.map(|p| p.id), Some(platform::CUSTOM_ID));
        assert_eq!(row.platform_name, "Custom server");
        assert_eq!(row.channel, "studio-main");
        assert_eq!(row.detail, "Offline · Custom server · RTMPS");
    }

    #[test]
    fn a_plugin_shows_which_one_it_is_in_the_language_of_the_row() {
        let mut relay = destination(1, PlatformId::new("plugin"), "My relay", true);
        relay.protocol = Protocol::Plugin;
        relay.ingest_url = Some("plugin://org.example.relay".into());
        for (language, detail) in [
            (Language::English, "Offline · Plugin · org.example.relay"),
            (
                Language::French,
                "Hors ligne · Extension · org.example.relay",
            ),
        ] {
            let row = ChannelRow::from_destination(&relay, false, language);
            assert_eq!(row.detail, detail);
        }
    }

    #[test]
    fn an_unknown_platform_never_shows_its_identifier() {
        let row = ChannelRow::from_destination(
            &destination(1, PlatformId::new("no-such-platform"), "nova", false),
            false,
            Language::English,
        );
        assert!(row.platform.is_none());
        assert_eq!(row.platform_name, text(UNKNOWN_PLATFORM, Language::English));
        assert!(!row.detail.contains("no-such-platform"));
    }

    #[test]
    fn an_empty_channel_name_reads_as_unnamed() {
        let row = ChannelRow::from_destination(
            &destination(1, PlatformId::custom(), "  ", false),
            false,
            Language::English,
        );
        assert_eq!(row.channel, text(UNNAMED, Language::English));
    }

    #[test]
    fn protocols_have_user_facing_labels() {
        assert_eq!(protocol_label(Protocol::Rtmp), "RTMP");
        assert_eq!(protocol_label(Protocol::Rtmps), "RTMPS");
        assert_eq!(protocol_label(Protocol::Srt), "SRT");
        assert_eq!(protocol_label(Protocol::Whip), "WHIP");
    }

    #[test]
    fn statuses_map_to_tones() {
        use DestinationState as S;
        let tone = |state| channel_status(state, Language::English).tone;
        assert_eq!(channel_status(None, Language::English).label, "Offline");
        assert_eq!(tone(None), StatusTone::Neutral);
        assert_eq!(tone(Some(S::Idle)), StatusTone::Neutral);
        assert_eq!(tone(Some(S::Connecting)), StatusTone::Warning);
        assert_eq!(tone(Some(S::Live)), StatusTone::Accent);
        assert_eq!(
            tone(Some(S::Reconnecting { attempt: 2 })),
            StatusTone::Warning
        );
        assert_eq!(tone(Some(S::Stopping)), StatusTone::Neutral);
        assert_eq!(tone(Some(S::Stopped)), StatusTone::Neutral);
        assert_eq!(
            channel_status(Some(S::Stopped), Language::English).label,
            "Stopped"
        );
        assert_eq!(tone(Some(S::Failed)), StatusTone::Danger);
    }

    #[test]
    fn rows_keep_the_users_order_and_count_the_switches_on() {
        let list = loaded(vec![
            destination(3, PlatformId::custom(), "c", true),
            destination(1, PlatformId::custom(), "a", false),
            destination(2, PlatformId::custom(), "b", true),
        ]);
        let channels: Vec<_> = list.rows().iter().map(|row| row.channel.clone()).collect();
        assert_eq!(channels, ["c", "a", "b"]);
        assert_eq!(list.enabled_count(), 2);
    }

    #[test]
    fn several_platforms_on_say_their_rules_before_a_stream_only() {
        let id = |name: &str| PlatformId::new(name);
        let on = |number, name: &str| destination(number, id(name), "main", true);
        let mut list = loaded(vec![
            on(1, "twitch"),
            on(2, "youtube"),
            on(3, "douyu"),
            on(4, "facebook"),
            on(5, "kick"),
            destination(6, id("tiktok"), "off", false),
        ]);
        assert_eq!(
            list.terms(),
            [
                "On several platforms at the same time:",
                "Forbidden by Douyu.",
                "Allowed under conditions by Twitch, Kick.",
                "Rule not known for Facebook.",
                "This stops nothing. The details are in Settings > Destinations.",
            ]
        );
        assert!(list.set_language(Language::French));
        assert_eq!(list.terms()[1], "Interdit par Douyu.");
        // On air, the panel is for the channels' status.
        list.apply_live(vec![live_status(1, 0, false, 1)], true);
        assert_eq!(list.terms().len(), 0);
        // The next evening, in the same session: the last stream's statuses
        // are still there, and what the platforms say is told again.
        let ended = DestinationStatus {
            status: LinkStatus::Stopped,
            ..live_status(1, 0, false, 1)
        };
        list.apply_live(vec![ended], false);
        assert_eq!(list.terms().len(), 5);

        // Alone, or with platforms that allow it, there is nothing to say.
        assert_eq!(loaded(vec![on(1, "douyu")]).terms().len(), 0);
        let quiet = loaded(vec![on(1, "youtube"), on(2, "custom")]);
        assert_eq!(quiet.terms().len(), 0);
    }

    #[test]
    fn nothing_is_loaded_until_the_repository_answers() {
        let mut list = ChannelList::default();
        assert!(!list.is_loaded());
        let sequence = list.begin_reload();
        assert!(list.apply_reload(sequence, Ok(Vec::new())));
        assert!(list.is_loaded());
        assert_eq!(list.rows().len(), 0);
        // The same answer again changes nothing.
        let sequence = list.begin_reload();
        assert!(!list.apply_reload(sequence, Ok(Vec::new())));
    }

    #[test]
    fn an_older_answer_never_replaces_a_newer_one() {
        let mut list = ChannelList::default();
        let older = list.begin_reload();
        let newer = list.begin_reload();
        assert!(list.apply_reload(
            newer,
            Ok(vec![destination(1, PlatformId::custom(), "new", true)])
        ));
        assert!(!list.apply_reload(
            older,
            Ok(vec![destination(1, PlatformId::custom(), "old", false)])
        ));
        assert_eq!(list.rows()[0].channel, "new");
    }

    #[test]
    fn a_switch_flips_at_once_and_saves_one_at_a_time() {
        let id = DestinationId::from_raw(1);
        let mut list = loaded(vec![destination(1, PlatformId::custom(), "a", false)]);
        let saved = list.begin_toggle(id).expect("a known channel");
        assert!(saved.enabled);
        assert!(list.rows()[0].enabled);
        assert!(list.rows()[0].pending);
        assert!(list.begin_toggle(id).is_none(), "single flight");
        assert!(list.begin_toggle(DestinationId::from_raw(9)).is_none());

        // A reload issued before the save lands keeps the local value.
        let sequence = list.begin_reload();
        list.apply_reload(
            sequence,
            Ok(vec![destination(1, PlatformId::custom(), "a", false)]),
        );
        assert!(list.rows()[0].enabled);

        list.finish_toggle(id, Ok(()));
        assert!(!list.rows()[0].pending);
        assert_eq!(list.errors().count(), 0);
    }

    #[test]
    fn a_failed_save_is_reported_and_puts_the_switch_back() {
        let id = DestinationId::from_raw(1);
        let mut list = loaded(vec![destination(1, PlatformId::custom(), "a", false)]);
        list.begin_toggle(id);
        list.finish_toggle(id, Err("disk full".into()));
        let errors: Vec<_> = list.errors().collect();
        assert_eq!(
            errors,
            ["The channel's switch was not saved: disk full. It is back as it was."]
        );
        assert!(!list.rows()[0].enabled);
        assert_eq!(list.enabled_count(), 0);
        // The reload agrees, so nothing shown changes.
        let sequence = list.begin_reload();
        assert!(!list.apply_reload(
            sequence,
            Ok(vec![destination(1, PlatformId::custom(), "a", false)])
        ));
        assert!(!list.rows()[0].enabled);
        // The save error stays until the next switch.
        assert_eq!(list.errors().count(), 1);
        list.begin_toggle(id);
        assert_eq!(list.errors().count(), 0);
    }

    #[test]
    fn a_failed_save_then_a_failed_reload_never_shows_the_unsaved_value() {
        let id = DestinationId::from_raw(1);
        let mut list = loaded(vec![destination(1, PlatformId::custom(), "a", false)]);
        list.begin_toggle(id);
        list.finish_toggle(id, Err("disk full".into()));
        let sequence = list.begin_reload();
        assert!(list.apply_reload(sequence, Err("locked".into())));
        assert!(!list.rows()[0].enabled);
        assert_eq!(list.enabled_count(), 0);
        assert_eq!(list.errors().count(), 2);
    }

    #[test]
    fn a_reload_issued_before_a_save_landed_is_dropped() {
        let id = DestinationId::from_raw(1);
        let mut list = loaded(vec![destination(1, PlatformId::custom(), "a", false)]);
        // Issued, say, when the tab was shown; it read the old value.
        let stale = list.begin_reload();
        list.begin_toggle(id);
        list.finish_toggle(id, Ok(()));
        assert!(!list.apply_reload(
            stale,
            Ok(vec![destination(1, PlatformId::custom(), "a", false)])
        ));
        assert!(list.rows()[0].enabled, "the saved value stays on screen");
        // The reload issued after the save is applied.
        let fresh = list.begin_reload();
        list.apply_reload(
            fresh,
            Ok(vec![destination(1, PlatformId::custom(), "a", true)]),
        );
        assert!(list.rows()[0].enabled);
    }

    #[test]
    fn a_failed_load_is_reported_and_cleared_by_the_next_one() {
        let mut list = ChannelList::default();
        let sequence = list.begin_reload();
        assert!(list.apply_reload(sequence, Err("locked".into())));
        assert!(!list.is_loaded());
        let errors: Vec<_> = list.errors().collect();
        assert_eq!(errors, ["Could not load channels: locked"]);
        let sequence = list.begin_reload();
        assert!(list.apply_reload(sequence, Ok(Vec::new())));
        assert_eq!(list.errors().count(), 0);
    }

    #[test]
    fn the_debug_output_never_prints_a_destination() {
        let mut secret = destination(1, PlatformId::custom(), "studio", true);
        secret.ingest_url = Some("rtmp://example.invalid/app/live_key".into());
        let list = loaded(vec![secret]);
        let printed = format!("{list:?}");
        assert!(!printed.contains("live_key"));
        assert!(!printed.contains("studio"));
    }

    /// The switch saves through the shared destination service, which
    /// changes only whether the destination is enabled, on the destination
    /// as stored: a rename made after the tab read the list is kept.
    #[test]
    fn a_switch_keeps_a_rename_made_since_the_list_was_read() {
        use gpui::{px, size, TestAppContext, VisualTestContext};
        use openrecord_application::services::destinations::{DestinationDraft, StreamKeyChange};

        use crate::services::UiServices;
        use crate::theme::{Appearance, ThemeSettings};
        use crate::views::ProductionView;

        let services = UiServices::in_memory();
        let draft = DestinationDraft {
            platform: PlatformId::custom(),
            channel: "Before".to_owned(),
            protocol: Protocol::Rtmps,
            ingest_url: Some("rtmps://live.example.invalid/app".to_owned()),
            enabled: true,
        };
        let id = services.destination_service.add(&draft, None).unwrap();
        let mut app = TestAppContext::single();
        app.set_global(services.clone());
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
        let view = window
            .root(&mut app)
            .expect("the window's root is the view");
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.run_until_parked();
        assert_eq!(
            view.read_with(&cx, |view, _| view.channels.enabled_count()),
            1
        );

        let renamed = DestinationDraft {
            channel: "After".to_owned(),
            ..draft
        };
        services
            .destination_service
            .edit(id, &renamed, StreamKeyChange::Keep)
            .unwrap();
        view.update(&mut cx, |view, cx| view.toggle_channel(id, cx));
        cx.run_until_parked();

        let stored = services.destination_service.list().unwrap();
        assert_eq!(stored[0].channel, "After");
        assert!(!stored[0].enabled);
        let rows = view.read_with(&cx, |view, _| view.channels.rows().to_vec());
        assert_eq!(rows[0].channel, "After");
        assert_eq!(
            view.read_with(&cx, |view, _| view.channels.errors().count()),
            0
        );
    }

    /// A live status of `id`: `dropped` frames so far, `dropping` by the
    /// port's flag, live for `seconds`.
    fn live_status(id: u64, dropped: u64, dropping: bool, seconds: u64) -> DestinationStatus {
        use openrecord_application::ports::streaming::OutputCounters;
        DestinationStatus {
            destination: DestinationId::from_raw(id),
            status: LinkStatus::Live {
                bitrate_kbps: 2_500,
                dropped_frames: dropped,
                congested: dropping,
            },
            counters: OutputCounters {
                video_frames_sent: 1_000,
                dropped_gop: dropped,
                ..OutputCounters::default()
            },
            live_for: Some(std::time::Duration::from_secs(seconds)),
        }
    }

    #[test]
    fn the_upload_lists_the_live_channels_by_name_in_order() {
        let mut list = loaded(vec![
            destination(1, PlatformId::custom(), "main", true),
            destination(2, PlatformId::custom(), "backup", true),
            destination(3, PlatformId::custom(), "spare", true),
        ]);
        assert!(list.uploads().is_empty(), "nothing live yet");
        let mut slower = live_status(3, 0, false, 10);
        slower.status = LinkStatus::Live {
            bitrate_kbps: 900,
            dropped_frames: 0,
            congested: false,
        };
        let connecting = DestinationStatus {
            status: LinkStatus::Connecting,
            live_for: None,
            ..live_status(2, 0, false, 0)
        };
        list.apply_live(vec![live_status(1, 0, false, 10), connecting, slower], true);
        assert_eq!(
            list.uploads(),
            vec![
                (SharedString::from("main"), 2_500),
                (SharedString::from("spare"), 900)
            ]
        );
    }

    #[test]
    fn a_failed_relay_is_retried_from_the_summary_without_a_row() {
        use openrecord_application::ports::streaming::StreamFailure;
        let relay = RELAY_DESTINATION;
        let failed = || DestinationStatus {
            status: LinkStatus::Failed {
                reason: StreamFailure::ConnectionRefused,
            },
            live_for: None,
            ..live_status(relay.get(), 0, false, 0)
        };
        let mut list = loaded(vec![destination(1, PlatformId::custom(), "main", true)]);
        list.apply_live(vec![live_status(relay.get(), 0, false, 1)], true);
        assert!(list.begin_retry(&[relay]).is_empty(), "it is live");
        list.apply_live(vec![failed()], true);
        assert_eq!(list.begin_retry(&[relay]), [relay]);
        assert!(list.begin_retry(&[relay]).is_empty(), "one at a time");
        list.finish_retry(&[relay], vec![failed()], false);
        assert!(list.begin_retry(&[relay]).is_empty(), "the stream ends");
        list.set_retry_offered(true);
        assert_eq!(list.begin_retry(&[relay]), [relay]);
    }

    #[test]
    fn a_channel_that_drops_frames_reads_congested_until_the_drops_stop() {
        let mut list = loaded(vec![
            destination(1, PlatformId::custom(), "main", true),
            destination(2, PlatformId::custom(), "backup", true),
        ]);
        assert!(list.apply_live(
            vec![live_status(1, 0, false, 10), live_status(2, 0, false, 10)],
            true
        ));
        let row = |list: &ChannelList, index: usize| list.rows()[index].clone();
        assert_eq!(
            row(&list, 0).status,
            channel_status(Some(DestinationState::Live), Language::English)
        );
        assert_eq!(row(&list, 0).reason, None);

        // The second drops 30 frames between two reads, its flag already
        // cleared: congested, amber, with the count and the description.
        assert!(list.apply_live(
            vec![live_status(1, 0, false, 11), live_status(2, 30, false, 11)],
            true
        ));
        let backup = row(&list, 1);
        assert_eq!(backup.status.label, "Congested");
        assert_eq!(backup.status.tone, StatusTone::Warning);
        assert_eq!(backup.detail, "Congested · 2.5 Mbps · 30 dropped");
        assert_eq!(
            backup.reason.as_deref(),
            Some(
                "Congested: the connection is not keeping up, so video frames are being \
                 dropped. 30 video frames dropped so far (2.9%)."
            )
        );
        assert_eq!(backup.retry, None);
        // The healthy one is untouched.
        assert_eq!(row(&list, 0).detail, "Live 0:11 · 2.5 Mbps");
        assert_eq!(row(&list, 0).status.tone, StatusTone::Accent);

        // No more drops: live again, the count kept.
        assert!(list.apply_live(
            vec![live_status(1, 0, false, 12), live_status(2, 30, false, 12)],
            true
        ));
        let backup = row(&list, 1);
        assert_eq!(
            backup.status,
            channel_status(Some(DestinationState::Live), Language::English)
        );
        assert_eq!(backup.detail, "Live 0:12 · 2.5 Mbps · 30 dropped");
        assert_eq!(
            backup.reason.as_deref(),
            Some("30 video frames dropped so far (2.9%).")
        );
    }
}
