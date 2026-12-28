//! The Go Live control's state in the view, its start and stop, and the
//! retry of a channel that failed (ADR-0072).
//!
//! The status, and the stream's status per destination (TASK.md 9.5a),
//! are read with each resource sample, beside the recorder's (see
//! [`super::sampling`]); the first read probes the hardware, on the
//! background executor like every call of the port. Start, stop and
//! retry block (opening the encoder, connecting, draining the
//! destinations, reading a key) and run there too; the control is
//! disabled until they return. Stopping asks first (see [`super::end_live`]).
//!
//! The control, and the summary beside it, are worked out when the
//! status, the statuses or the action in flight change, for both "some
//! channel on" and "every channel off", not on every frame: the
//! Production view renders with every preview frame.
//!
//! The time on air (TASK.md 11.6) leads the summary: it counts from the
//! first read that found the stream live, on the view's clock, and goes
//! on through every channel's reconnections, which start a channel's own
//! time again. A stream found live when the view opens counts at least
//! from the start of its longest connection. Its text is made at each
//! sample, when the shown second changes.
//!
//! The summary, the rows and the time on air are said in the language
//! the interface speaks at each sample ([`locale::current`], ADR-0158),
//! so a change of language shows within a sample.
//!
//! While live, a channel's switch, once saved, also stops that channel
//! alone, or starts it again, in the running stream
//! ([`GoLive::stop_destination`], [`GoLive::start_destination`],
//! ADR-0234).
//!
//! Go Live first asks whether the stream fits the upload
//! ([`GoLive::upload_check`], ADR-0179). When it does not, nothing starts:
//! the control says how much the stream needs and how much it should use,
//! and the next press goes live without asking again.
//!

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Context, SharedString};
use openrecord_application::ports::instant_delay::{DelayedStop, InstantDelayControl};
use openrecord_application::ports::live::upload::UploadWarning;
use openrecord_application::ports::live::{GoLive, LiveError, LiveHealth, LiveStatus};
use openrecord_application::ports::streaming::DestinationStatus;
use openrecord_domain::ids::DestinationId;

use super::controls::{elapsed, whole_seconds, GoLiveControl, LiveAction};
use super::stream_health::{with_health, HealthWatch};
use super::stream_status::{summary, CongestionWatch, LiveSummary};
use super::ProductionView;
use crate::locale::{self, fill, Key, Language, Reason, Sentence};
use crate::services::UiServices;

/// The Go Live control as the view knows it.
#[derive(Debug)]
pub(super) struct LiveState {
    /// Last status read; `None` until the first answer.
    status: Option<LiveStatus>,
    /// A start or stop in flight.
    pending: Option<LiveAction>,
    /// Bumped when a start or stop is issued and when it completes. A
    /// status read remembers this count, so a read made before or during a
    /// start or stop never replaces the status read after it.
    pub actions: u64,
    /// Whether there is a scene to stream (ADR-0411).
    scene: bool,
    /// How far behind the viewers are, and when a stream that plays out
    /// what it holds ends (ADR-0413).
    delay: LiveDelay,
    /// The control with some channel on.
    shown_on: GoLiveControl,
    /// The control with every channel off.
    shown_off: GoLiveControl,
    /// The stream summed up from the last statuses, while it runs.
    summary: Option<LiveSummary>,
    /// Which channels the reads of the statuses count as congested.
    watch: CongestionWatch,
    /// The program side of the stream at the last read (ADR-0100,
    /// ADR-0132), and whether it got worse since the read before.
    health: Option<LiveHealth>,
    health_watch: HealthWatch,
    worsening: bool,
    /// The time on air, while the stream runs.
    on_air: Option<OnAir>,
    /// The last statuses and the channels counted congested in them, to
    /// say the summary again in another language.
    last: (Vec<DestinationStatus>, Vec<DestinationId>),
    /// The language of the summary and of the time on air (ADR-0158).
    language: Language,
    /// The last press warned that the stream needs more upload than it
    /// should use (ADR-0179): the next press goes live without asking.
    upload_warned: bool,
}

impl Default for LiveState {
    fn default() -> Self {
        Self {
            status: None,
            pending: None,
            actions: 0,
            scene: true,
            delay: LiveDelay::default(),
            shown_on: GoLiveControl::from_status(None, None, 1),
            shown_off: GoLiveControl::from_status(None, None, 0),
            summary: None,
            watch: CongestionWatch::default(),
            health: None,
            health_watch: HealthWatch::default(),
            worsening: false,
            on_air: None,
            last: (Vec::new(), Vec::new()),
            language: Language::English,
            upload_warned: false,
        }
    }
}

/// What Instant Delay does to the end of the stream, in whole seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct LiveDelay {
    /// How far behind the viewers are, when they are.
    pub behind: Option<Duration>,
    /// Time left before the stream ends, once it plays out what it holds.
    pub finishing: Option<Duration>,
}

impl LiveDelay {
    /// Read `control`. What an emergency protection holds back is never
    /// shown, so nothing waits then.
    pub fn read(control: Option<&dyn InstantDelayControl>) -> Self {
        let Some(control) = control else {
            return Self::default();
        };
        let behind = Some(control.readout().current)
            .filter(|current| *current >= Duration::from_secs(1) && !control.holds_back());
        Self {
            behind: behind.map(whole_seconds),
            finishing: control.finishing().map(whole_seconds),
        }
    }
}

/// The warning shown on Go Live when the stream needs more upload than it
/// should use, in `language` (ADR-0179).
pub(super) fn upload_warning_text(warning: &UploadWarning, language: Language) -> String {
    fill(
        Key::GoLiveUploadWarning,
        language,
        &[
            ("need", &warning.need.total_kbps().to_string()),
            ("usable", &warning.usable_kbps.to_string()),
            ("capacity", &warning.capacity.kbps.to_string()),
            ("margin", &warning.margin_percent.to_string()),
        ],
    )
}

/// How long the stream has been on air, as the transport bar shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct OnAir {
    /// When the stream went on air, on the view's clock.
    since: Instant,
    /// The whole seconds shown.
    seconds: u64,
    /// The time, "12:04" or "1:02:05", in tabular figures.
    pub text: SharedString,
    /// Its accessible name: "On air for 12:04".
    pub label: SharedString,
    /// The language of the name.
    language: Language,
}

impl OnAir {
    fn new(since: Instant, now: Instant, language: Language) -> Self {
        let mut on_air = Self {
            since,
            seconds: u64::MAX,
            text: SharedString::default(),
            label: SharedString::default(),
            language,
        };
        on_air.show(now);
        on_air
    }

    /// Name the time shown in `language`.
    fn relabel(&mut self, language: Language) {
        self.language = language;
        self.label = fill(Key::StreamOnAir, language, &[("time", &self.text)]).into();
    }

    /// Show the time at `now`. Returns whether the shown second changed.
    fn show(&mut self, now: Instant) -> bool {
        let on_air = now.saturating_duration_since(self.since);
        let seconds = on_air.as_secs();
        if seconds == self.seconds {
            return false;
        }
        self.seconds = seconds;
        self.text = elapsed(on_air).into();
        self.relabel(self.language);
        true
    }
}

impl LiveState {
    /// Begin `action`. Returns `false` when a start or stop is already in
    /// flight.
    pub fn begin(&mut self, action: LiveAction) -> bool {
        if self.pending.is_some() {
            return false;
        }
        self.actions += 1;
        self.pending = Some(action);
        self.reshow();
        true
    }

    /// The start or stop in flight returned; `status` was read after it,
    /// and holds the failure's sentence if it failed.
    pub fn finish(&mut self, status: LiveStatus) {
        self.actions += 1;
        self.pending = None;
        self.status = Some(status);
        self.reshow();
    }

    /// The start in flight was held back: the stream needs more upload
    /// than it should use. `text` stays on the control until the next
    /// press, which goes live without asking.
    pub fn warn_upload(&mut self, text: String) {
        self.actions += 1;
        self.pending = None;
        self.upload_warned = true;
        self.status = Some(LiveStatus::Ready {
            problem: Some(text),
        });
        self.reshow();
    }

    /// Whether the last press was warned about the upload, so this one
    /// goes live without asking again. Forgets it.
    pub fn take_upload_confirmation(&mut self) -> bool {
        std::mem::take(&mut self.upload_warned)
    }

    /// The channels, or their settings, may have changed since the last
    /// press was warned about the upload: the warning goes, and the next
    /// press checks the upload again.
    pub fn forget_upload_warning(&mut self) {
        if std::mem::take(&mut self.upload_warned) {
            self.actions += 1;
            self.status = Some(LiveStatus::Ready { problem: None });
            self.reshow();
        }
    }

    /// Apply `status`, read when the count was `actions`. Returns whether
    /// what is shown changed. While an upload warning is shown, a read
    /// that finds the stream ready does not clear it, even with the
    /// sentence of an earlier failure: the start it held back never ran.
    pub fn apply_refresh(&mut self, actions: u64, status: LiveStatus) -> bool {
        if actions != self.actions || self.status.as_ref() == Some(&status) {
            return false;
        }
        if self.upload_warned {
            if matches!(status, LiveStatus::Ready { .. }) {
                return false;
            }
            self.upload_warned = false;
        }
        self.status = Some(status);
        self.reshow();
        true
    }

    /// Whether a read made when the count was `actions` is still current.
    pub fn is_current(&self, actions: u64) -> bool {
        actions == self.actions
    }

    /// A retry was issued or returned: reads made before it are stale.
    pub fn touch(&mut self) {
        self.actions += 1;
    }

    /// A retry returned; `status` was read after it.
    pub fn finish_retry(&mut self, status: LiveStatus) {
        self.touch();
        if self.pending.is_none() && self.status.as_ref() != Some(&status) {
            self.status = Some(status);
            self.reshow();
        }
    }

    /// Keep the program side of the stream, read just before the
    /// statuses; the next [`Self::apply_destinations`] shows it.
    pub fn apply_health(&mut self, health: Option<LiveHealth>) {
        self.worsening = self.health_watch.observe(health);
        self.health = health;
    }

    /// Sum up `statuses`, with the program side of the stream last kept.
    /// Returns whether the summary changed.
    pub fn apply_destinations(&mut self, statuses: &[DestinationStatus]) -> bool {
        let congested = self.watch.observe(statuses);
        self.last = (statuses.to_vec(), congested);
        self.resummarize()
    }

    /// Say the summary and the time on air in `language` from now on.
    /// Returns whether what is shown changed.
    pub fn set_language(&mut self, language: Language) -> bool {
        if language == self.language {
            return false;
        }
        self.language = language;
        if let Some(on_air) = &mut self.on_air {
            on_air.relabel(language);
        }
        self.reshow();
        self.resummarize();
        true
    }

    /// Sum up the last statuses again. Returns whether the summary
    /// changed.
    fn resummarize(&mut self) -> bool {
        let (statuses, congested) = &self.last;
        let fresh = with_health(
            summary(statuses, congested, self.language),
            self.health.as_ref(),
            self.worsening,
            self.language,
        );
        if fresh == self.summary {
            return false;
        }
        self.summary = fresh;
        true
    }

    /// Whether the stream runs with nothing in flight, so a failed
    /// channel can be retried.
    pub fn retry_offered(&self) -> bool {
        self.pending.is_none() && matches!(self.status, Some(LiveStatus::Live { .. }))
    }

    /// Whether the stream runs or starts, so a channel's switch moves the
    /// channel too.
    fn takes_switches(&self) -> bool {
        self.pending == Some(LiveAction::Start)
            || self.pending.is_none()
                && matches!(
                    self.status,
                    Some(LiveStatus::Live { .. } | LiveStatus::Starting)
                )
    }

    /// The summary beside Go Live, while the stream runs or ends.
    pub fn summary(&self) -> Option<&LiveSummary> {
        self.summary.as_ref().filter(|_| self.is_running())
    }

    /// The time on air, while the stream runs or ends.
    pub fn on_air(&self) -> Option<&OnAir> {
        self.on_air.as_ref().filter(|_| self.is_running())
    }

    /// Count the time on air at `now`: from the first call that finds the
    /// stream running, or earlier when a channel has been live longer.
    /// Forgotten once the stream ended. Returns whether what is shown
    /// changed.
    pub fn count_on_air(&mut self, now: Instant) -> bool {
        if !self.is_running() {
            return self.on_air.take().is_some();
        }
        let longest = self
            .summary
            .as_ref()
            .and_then(|summary| summary.longest_live)
            .unwrap_or(Duration::ZERO);
        let earliest = now.checked_sub(longest).unwrap_or(now);
        match &mut self.on_air {
            Some(on_air) if on_air.since <= earliest => on_air.show(now),
            on_air => {
                *on_air = Some(OnAir::new(earliest, now, self.language));
                true
            }
        }
    }

    /// Whether the stream runs or ends: live, stopping, or a stop in
    /// flight.
    fn is_running(&self) -> bool {
        matches!(
            self.status,
            Some(LiveStatus::Live { .. } | LiveStatus::Stopping)
        ) || matches!(self.pending, Some(LiveAction::Stop | LiveAction::Finish))
    }

    /// The failed channels the summary's Retry connects again, when it is
    /// offered.
    pub fn retry_all(&self) -> Option<&[DestinationId]> {
        self.summary()
            .filter(|summary| !summary.failed.is_empty() && self.retry_offered())
            .map(|summary| summary.failed.as_slice())
    }

    /// The control, with `channels_on` channels switched on.
    pub fn shown(&self, channels_on: usize) -> &GoLiveControl {
        if channels_on == 0 {
            &self.shown_off
        } else {
            &self.shown_on
        }
    }

    fn reshow(&mut self) {
        let (status, pending) = (self.status.as_ref(), self.pending);
        let shown = |channels| {
            let control = GoLiveControl::from_status_in(status, pending, channels, self.language);
            let control = control.ending_in(self.delay.finishing);
            if self.scene {
                control
            } else {
                control.without_a_scene()
            }
        };
        let (on, off) = (shown(1), shown(0));
        (self.shown_on, self.shown_off) = (on, off);
    }

    /// Keep what Instant Delay does to the stream's end. Returns whether
    /// that changed.
    pub fn apply_delay(&mut self, delay: LiveDelay) -> bool {
        let changed = self.delay != delay;
        if changed {
            self.delay = delay;
            self.reshow();
        }
        changed
    }

    /// What Instant Delay does to the stream's end.
    pub fn delay(&self) -> LiveDelay {
        self.delay
    }

    /// Whether there is a `scene` to stream. Returns whether that changed.
    pub fn set_scene(&mut self, scene: bool) -> bool {
        let changed = self.scene != scene;
        if changed {
            self.scene = scene;
            self.reshow();
        }
        changed
    }
}

impl ProductionView {
    /// Go live or end the stream on the background executor.
    pub(super) fn run_live(&mut self, action: LiveAction, cx: &mut Context<'_, Self>) {
        if !self.live.begin(action) {
            return;
        }
        let ask = action == LiveAction::Start && !self.live.take_upload_confirmation();
        let language = locale::current();
        // While the stream ends, no row offers Retry.
        let offered = self.live.retry_offered();
        self.channels.set_retry_offered(offered);
        self.request_redraw(cx);
        let services = cx.global::<UiServices>();
        let live = Arc::clone(&services.live);
        let stream = Arc::clone(&services.stream_status);
        let instant = services.instant_delay.clone();
        cx.spawn(async move |this, cx| {
            let (status, statuses, delay) = cx
                .background_executor()
                .spawn(async move {
                    if ask {
                        if let Some(warning) = live.upload_check().warning() {
                            let text = upload_warning_text(warning, language);
                            return (Err(text), stream.statuses(), LiveDelay::default());
                        }
                    }
                    // A failed start or stop leaves its sentence in the
                    // status read just after.
                    let result = match action {
                        LiveAction::Start => live.start().map(|_| ()),
                        LiveAction::Stop => live.stop(),
                        LiveAction::Finish => live.stop_delayed(DelayedStop::Finish, None),
                    };
                    if let Err(error) = result {
                        tracing::info!(%error, "go live: the start or stop did not complete");
                    }
                    (
                        Ok(live.status()),
                        stream.statuses(),
                        LiveDelay::read(instant.as_deref()),
                    )
                })
                .await;
            this.update(cx, |view, cx| {
                match status {
                    Ok(status) => view.live.finish(status),
                    Err(warning) => view.live.warn_upload(warning),
                }
                view.live.apply_delay(delay);
                view.show_destinations(statuses);
                view.live.count_on_air(cx.background_executor().now());
                view.request_redraw(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Connect the failed channels among `ids` again, on the background
    /// executor; the others, and a recording, go on untouched.
    pub(super) fn run_retry(&mut self, ids: &[DestinationId], cx: &mut Context<'_, Self>) {
        if !self.live.retry_offered() {
            return;
        }
        let ready = self.channels.begin_retry(ids);
        if ready.is_empty() {
            return;
        }
        self.live.touch();
        self.request_redraw(cx);
        let services = cx.global::<UiServices>();
        let live = Arc::clone(&services.live);
        let stream = Arc::clone(&services.stream_status);
        let retried = ready.clone();
        cx.spawn(async move |this, cx| {
            let (status, statuses, refused) = cx
                .background_executor()
                .spawn(async move {
                    let mut refused = None;
                    for id in &retried {
                        if let Err(error) = live.retry(*id) {
                            tracing::info!(%error, destination = id.get(), "go live: retry");
                            // The others show in the channel's status.
                            if matches!(error, LiveError::Failed(_)) {
                                refused = Some(
                                    Sentence::new(Key::PanelNotRetried)
                                        .with_reason("error", Reason::of(&error)),
                                );
                            }
                        }
                    }
                    (live.status(), stream.statuses(), refused)
                })
                .await;
            this.update(cx, |view, cx| {
                view.live.finish_retry(status);
                view.follow_language();
                view.live.apply_destinations(&statuses);
                let offered = view.live.retry_offered();
                view.channels.finish_retry(&ready, statuses, offered);
                view.channels.not_followed(refused);
                view.request_redraw(cx);
            })
            .ok();
        })
        .detach();
    }

    /// The Go Live port when a channel's switch should also stop or start
    /// that channel in the running stream (ADR-0234): while live, and while
    /// a start is in flight, which may be live before this view knows it.
    /// Go Live answers that nothing is live before that, and stops the
    /// channel itself once it is. Status reads made before it are stale.
    pub(super) fn on_air_switch(&mut self, cx: &Context<'_, Self>) -> Option<Arc<dyn GoLive>> {
        if !self.live.takes_switches() {
            return None;
        }
        self.live.touch();
        Some(Arc::clone(&cx.global::<UiServices>().live))
    }

    /// Show `statuses` in the summary and on the channels' rows, in the
    /// language of the interface. Returns whether anything shown changed.
    pub(super) fn show_destinations(&mut self, statuses: Vec<DestinationStatus>) -> bool {
        let language = self.follow_language();
        let summary = self.live.apply_destinations(&statuses);
        let offered = self.live.retry_offered();
        let rows = self.channels.apply_live(statuses, offered);
        language || summary || rows
    }

    /// Say the stream's status, and the Go Live and Record controls, in
    /// the language the interface speaks now ([`locale::current`]): a
    /// change of language comes through here at once, and every sample
    /// does. Returns whether anything shown changed.
    pub(super) fn follow_language(&mut self) -> bool {
        let language = locale::current();
        let summary = self.live.set_language(language);
        let rows = self.channels.set_language(language);
        let record = self.record.set_language(language);
        summary || rows || record
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::streaming::{LinkStatus, OutputCounters};

    use super::*;

    /// One destination live on its connection for `seconds`.
    fn live_for(seconds: u64) -> DestinationStatus {
        DestinationStatus {
            destination: DestinationId::from_raw(1),
            status: LinkStatus::Live {
                bitrate_kbps: 6_000,
                dropped_frames: 0,
                congested: false,
            },
            counters: OutputCounters::default(),
            live_for: Some(Duration::from_secs(seconds)),
        }
    }

    fn shown(live: &LiveState) -> Option<(&str, &str)> {
        live.on_air()
            .map(|on_air| (on_air.text.as_ref(), on_air.label.as_ref()))
    }

    #[test]
    fn the_time_on_air_counts_from_the_start_and_changes_once_a_second() {
        let start = Instant::now();
        let at = |millis: u64| start + Duration::from_millis(millis);
        let mut live = LiveState::default();
        live.apply_refresh(0, ready());
        assert!(!live.count_on_air(at(0)), "not on air while ready");
        assert_eq!(shown(&live), None);

        assert!(live.begin(LiveAction::Start));
        assert!(!live.count_on_air(at(0)), "not while starting");
        live.finish(LiveStatus::Live { destinations: 1 });
        assert!(live.count_on_air(at(0)));
        assert_eq!(shown(&live), Some(("0:00", "On air for 0:00")));
        assert!(!live.count_on_air(at(999)), "the same second");
        assert!(live.count_on_air(at(1_000)));
        assert_eq!(shown(&live), Some(("0:01", "On air for 0:01")));
        assert!(live.count_on_air(at(3_725_000)));
        assert_eq!(shown(&live), Some(("1:02:05", "On air for 1:02:05")));

        // A channel that reconnected has a shorter time of its own: the
        // time on air goes on.
        live.apply_destinations(&[live_for(2)]);
        assert!(live.count_on_air(at(3_726_000)));
        assert_eq!(shown(&live).map(|(text, _)| text), Some("1:02:06"));

        // It goes on while the stream ends, and goes once it ended.
        assert!(live.begin(LiveAction::Stop));
        assert!(live.count_on_air(at(3_727_000)));
        assert_eq!(shown(&live).map(|(text, _)| text), Some("1:02:07"));
        live.finish(ready());
        live.apply_destinations(&[]);
        assert_eq!(shown(&live), None);
        assert!(live.count_on_air(at(3_728_000)), "forgotten");
        assert!(!live.count_on_air(at(3_729_000)));

        // The next stream starts from nothing.
        assert!(live.begin(LiveAction::Start));
        live.finish(LiveStatus::Live { destinations: 1 });
        assert!(live.count_on_air(at(4_000_000)));
        assert_eq!(shown(&live).map(|(text, _)| text), Some("0:00"));
    }

    #[test]
    fn a_change_of_language_says_the_summary_and_the_time_again() {
        let start = Instant::now();
        let mut live = LiveState::default();
        live.finish(LiveStatus::Live { destinations: 1 });
        live.apply_destinations(&[live_for(5)]);
        assert!(live.count_on_air(start));
        let summary = |live: &LiveState| {
            live.summary()
                .map(|summary| (summary.text.to_string(), summary.label.to_string()))
        };
        assert_eq!(
            summary(&live),
            Some((
                "Live · 6.0 Mbps".to_owned(),
                "Live · 6.0 Mbps, on 1 of 1 channel".to_owned()
            ))
        );
        assert!(live.set_language(Language::French));
        assert_eq!(
            summary(&live),
            Some((
                "En direct · 6,0 Mbit/s".to_owned(),
                "En direct · 6,0 Mbit/s, 1 sur 1 chaîne".to_owned()
            ))
        );
        assert_eq!(shown(&live), Some(("0:05", "À l’antenne depuis 0:05")));
        assert!(!live.set_language(Language::French), "nothing to say again");
        // The next second, and the next sample, stay in French.
        assert!(live.count_on_air(start + Duration::from_secs(1)));
        assert_eq!(shown(&live), Some(("0:06", "À l’antenne depuis 0:06")));
        live.apply_destinations(&[live_for(6)]);
        assert_eq!(
            summary(&live).map(|(text, _)| text).as_deref(),
            Some("En direct · 6,0 Mbit/s")
        );
        assert!(live.set_language(Language::English));
        assert_eq!(shown(&live), Some(("0:06", "On air for 0:06")));
    }

    #[test]
    fn the_view_follows_the_language_set_on_its_thread() {
        let app = gpui::TestAppContext::single();
        app.update(|cx| {
            assert_eq!(locale::current(), Language::English);
            locale::choose(locale::LanguageChoice::Fixed(Language::French), cx);
            assert_eq!(locale::current(), Language::French);
        });
        let mut live = LiveState::default();
        live.finish(LiveStatus::Live { destinations: 1 });
        let mut channels = super::super::channels::ChannelList::default();
        assert!(live.set_language(locale::current()));
        assert!(
            !channels.set_language(locale::current()),
            "no row to say again"
        );
        live.apply_destinations(&[live_for(5)]);
        assert_eq!(
            live.summary().map(|summary| summary.text.as_ref()),
            Some("En direct · 6,0 Mbit/s")
        );
        // Leave the thread in English for whatever runs on it next.
        app.update(|cx| {
            locale::choose(locale::LanguageChoice::Fixed(Language::English), cx);
        });
        assert_eq!(locale::current(), Language::English);
    }

    #[test]
    fn a_stream_found_live_counts_at_least_from_its_longest_connection() {
        let start = Instant::now() + Duration::from_secs(3_600);
        let mut live = LiveState::default();
        live.apply_refresh(0, LiveStatus::Live { destinations: 1 });
        // Before any channel reports, from the first read.
        assert!(live.count_on_air(start));
        assert_eq!(shown(&live).map(|(text, _)| text), Some("0:00"));
        // A channel live for longer moves the start back.
        live.apply_destinations(&[live_for(125)]);
        assert!(live.count_on_air(start + Duration::from_secs(1)));
        assert_eq!(shown(&live).map(|(text, _)| text), Some("2:05"));
        // A later read of the same connection changes nothing but the
        // second.
        live.apply_destinations(&[live_for(126)]);
        assert!(live.count_on_air(start + Duration::from_secs(2)));
        assert_eq!(shown(&live).map(|(text, _)| text), Some("2:06"));
    }

    fn ready() -> LiveStatus {
        LiveStatus::Ready { problem: None }
    }

    #[test]
    fn a_read_applies_a_new_status_once() {
        let mut live = LiveState::default();
        assert!(live.shown(2).is_blocked(), "checking first");
        assert!(live.apply_refresh(0, ready()));
        assert!(!live.apply_refresh(0, ready()));
        assert_eq!(live.shown(2).action, Some(LiveAction::Start));
        assert_eq!(live.shown(0).action, None);
    }

    fn warning() -> UploadWarning {
        use openrecord_application::ports::live::upload::{
            CapacitySource, FanOut, UploadCapacity, UploadNeed,
        };
        UploadWarning {
            need: UploadNeed {
                media_kbps: 12_320,
                overhead_kbps: 494,
                connections: 2,
                fan_out: FanOut::Direct,
                audio_assumed: true,
            },
            capacity: UploadCapacity {
                kbps: 10_000,
                source: CapacitySource::Entered,
            },
            margin_percent: 25,
            usable_kbps: 7_500,
        }
    }

    #[test]
    fn the_upload_warning_says_the_numbers_in_each_language() {
        let english = upload_warning_text(&warning(), Language::English);
        assert_eq!(
            english,
            "The stream needs about 12814 kb/s of upload, more than the 7500 kb/s it should use \
             of 10000 kb/s (25 % kept free for peaks and other traffic). Turn a channel off or \
             lower the bitrate, or press Go Live again to start anyway."
        );
        let french = upload_warning_text(&warning(), Language::French);
        assert!(
            french.starts_with("La diffusion demande environ 12814 kb/s"),
            "{french}"
        );
        assert!(french.contains("7500") && french.contains("10000") && french.contains("25 %"));
    }

    #[test]
    fn an_upload_warning_holds_the_start_until_the_next_press() {
        let mut live = LiveState::default();
        assert!(live.apply_refresh(0, ready()));
        assert!(!live.take_upload_confirmation(), "nothing warned yet");
        assert!(live.begin(LiveAction::Start));
        let text = upload_warning_text(&warning(), Language::English);
        live.warn_upload(text.clone());
        // Nothing runs: Go Live is offered again, with the warning.
        assert_eq!(live.shown(2).action, Some(LiveAction::Start));
        assert_eq!(live.shown(2).label, "Go Live");
        assert_eq!(
            live.status,
            Some(LiveStatus::Ready {
                problem: Some(text.clone())
            })
        );
        // A read with nothing to say keeps the warning shown.
        assert!(!live.apply_refresh(live.actions, ready()));
        assert_eq!(
            live.status,
            Some(LiveStatus::Ready {
                problem: Some(text)
            })
        );
        // The next press goes live without asking, once.
        assert!(live.begin(LiveAction::Start));
        assert!(live.take_upload_confirmation());
        assert!(!live.take_upload_confirmation());
        live.finish(LiveStatus::Live { destinations: 2 });
        assert_eq!(live.shown(2).label, "End Live");
    }

    #[test]
    fn an_earlier_failure_does_not_replace_the_upload_warning() {
        let mut live = LiveState::default();
        let failed = LiveStatus::Ready {
            problem: Some("Could not go live: Resume the recording before going live.".into()),
        };
        assert!(live.apply_refresh(0, failed.clone()));
        assert!(live.begin(LiveAction::Start));
        let text = upload_warning_text(&warning(), Language::English);
        live.warn_upload(text.clone());
        // The service still reports the earlier failure: the held-back
        // start never reached it.
        assert!(!live.apply_refresh(live.actions, failed));
        assert_eq!(
            live.status,
            Some(LiveStatus::Ready {
                problem: Some(text)
            })
        );
        assert!(live.begin(LiveAction::Start));
        assert!(
            live.take_upload_confirmation(),
            "the second press goes live"
        );
    }

    /// A channel turned on after the warning needs still more: the press
    /// that follows is warned again instead of starting unchecked.
    #[test]
    fn a_change_of_the_channels_takes_the_upload_warning_back() {
        let mut live = LiveState::default();
        assert!(live.apply_refresh(0, ready()));
        live.forget_upload_warning();
        assert!(live.is_current(0), "nothing was warned");
        assert!(live.begin(LiveAction::Start));
        live.warn_upload(upload_warning_text(&warning(), Language::English));
        let read = live.actions;
        live.forget_upload_warning();
        assert_eq!(live.status, Some(ready()));
        assert!(!live.is_current(read), "an older read is stale");
        assert!(live.begin(LiveAction::Start));
        assert!(!live.take_upload_confirmation(), "checked again");
    }

    #[test]
    fn a_stream_started_elsewhere_clears_the_upload_warning() {
        let mut live = LiveState::default();
        assert!(live.apply_refresh(0, ready()));
        assert!(live.begin(LiveAction::Start));
        live.warn_upload(upload_warning_text(&warning(), Language::English));
        assert!(live.apply_refresh(live.actions, LiveStatus::Live { destinations: 1 }));
        assert!(!live.take_upload_confirmation());
    }

    #[test]
    fn one_start_or_stop_at_a_time_and_older_reads_are_ignored() {
        let mut live = LiveState::default();
        assert!(live.apply_refresh(0, ready()));
        let before = live.actions;
        assert!(live.begin(LiveAction::Start));
        assert!(!live.begin(LiveAction::Stop));
        assert_eq!(live.shown(2).label, "Starting…");
        // A read started before the press does not undo it.
        assert!(!live.apply_refresh(before, ready()));
        live.finish(LiveStatus::Live { destinations: 2 });
        assert_eq!(live.shown(2).label, "End Live");
        assert_eq!(live.shown(0).action, Some(LiveAction::Stop));
        assert!(live.begin(LiveAction::Stop));
        live.finish(ready());
        assert_eq!(live.shown(2).label, "Go Live");
    }
}
