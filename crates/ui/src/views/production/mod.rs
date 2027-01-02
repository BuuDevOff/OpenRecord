//! Production tab: the live workspace (TASK.md 11.4 to 11.6, ADR-0041).
//!
//! [`ProductionView`] is its own GPUI entity so that it can hold its own
//! state (open drawers, sampled figures, the channel list) without
//! touching the shell. It reads the appearance and the services from GPUI
//! globals, and asks the shell for anything outside the tab through
//! [`ProductionEvent`].
//!
//! Port calls are synchronous, so every one of them runs on the
//! background executor; the UI thread never waits on them
//! (`docs/architecture/threading.md`). The view redraws only when what it
//! shows changes: no animation, no continuous repaint.

pub(super) mod actions;
#[cfg(all(test, debug_assertions))]
mod anatomy_tests;
mod arrange;
mod camera_setup;
mod capture;
#[cfg(test)]
mod capture_tests;
mod channels;
mod chat;
mod controls;
mod delay_control;
#[cfg(debug_assertions)]
mod demo;
mod drawers;
mod end_live;
mod held_shortcut;
pub(super) mod hotkeys;
mod indicators;
mod inspector;
#[cfg(test)]
mod keyboard_flow_tests;
mod layer_shortcuts;
mod layout;
pub(super) mod library;
mod light;
mod live;
mod measures;
#[cfg(test)]
pub(super) mod media_fakes;
mod mixer;
mod panels;
mod readout;
mod record;
mod replay_menu;
#[cfg(test)]
mod replay_menu_tests;
mod sampling;
mod scene_shortcuts;
#[cfg(test)]
mod scene_shortcuts_tests;
mod scenes;
mod selection;
pub(in crate::views) mod source_recordings;
mod stage;
mod stats;
mod stream_health;
mod stream_status;
mod studio;
#[cfg(test)]
mod studio_tests;
mod surfaces;
mod transform;
mod transport;
#[cfg(test)]
mod transport_tests;
#[cfg(test)]
mod upload_warning_tests;
mod workspace;

pub(in crate::views) use self::end_live::yet_to_see;
use self::hotkeys::{ask_plugin, AskPlugin};
pub(crate) use self::scenes::alert_phrases;
pub(in crate::views) use self::scenes::collections::add_from_file;

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use gpui::{
    div, prelude::*, Action, App, Context, Div, Entity, EventEmitter, FocusHandle, Focusable,
    KeyDownEvent, MouseButton, Pixels, Point, Render, Subscription, Task, Window,
};
use openrecord_application::ports::panel_windows::PanelKind;
use openrecord_application::ports::preferences::ClipLength;
use openrecord_application::ports::resources::{OutputSnapshot, ResourceSnapshot};
use openrecord_application::ports::virtual_camera::{SetupAvailability, VirtualCameraStatus};
use openrecord_application::services::destinations::DestinationError;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::source_recording::SourceRecordingId;

use self::actions::{
    CloseDrawer, HideInputs, SaveClip, SaveClip1, SaveClip2, SaveClip3, StudioCanvas, StudioSwap,
    StudioTransition, ToggleChat, ToggleLibrary, ToggleMixer, TogglePerformance, TogglePreviewOnly,
    ToggleRecord, ToggleSourceRecording, ToggleStudioMode, KEY_CONTEXT,
};
use self::camera_setup::CameraSetup;
use self::capture::CaptureState;
use self::channels::ChannelList;
use self::chat::{ChatPanel, OpenDestinations};
use self::controls::{CameraAction, Hint};
use self::delay_control::{AddChannel, QuickDelay};
use self::held_shortcut::HeldShortcut;
use self::indicators::{IndicatorState, Sampling};
use self::inspector::SourceInspector;
use self::library::LibraryView;
use self::light::PointerLight;
use self::live::{LiveDelay, LiveState};
use self::mixer::{MixerEvent, MixerPanel};
use self::panels::Panels;
use self::readout::ResourceReadout;
use self::record::RecordState;
use self::sampling::{SamplerGate, Tick, SAMPLE_PERIOD};
use self::scenes::{GoesOnInRail, ScenePicked, ScenesRail};
use self::source_recordings::SourceRecordingsView;
use self::stage::PreviewStage;
use self::stats::StatsPanel;
use self::studio::StudioBar;
use self::surfaces::{Drawer, Surfaces};
use self::transform::TransformEditor;
use self::transport::TransportFocus;
use self::workspace::{StageHost, Workspace};
use super::input_sign;
use super::on_air_switch::switch_alone;
use super::settings::telemetry_consent::access_closed;
use super::settings::AudioDevicesDialog;
use super::shell::Shell;
use crate::exposure::Exposed;
use crate::locale::{Key, Locale, Reason, Sentence};
use crate::services::UiServices;
use crate::theme::Appearance;

/// What the Production tab asks of the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProductionEvent {
    /// Show the settings where channels are added and edited.
    OpenDestinationSettings,
    /// Show the settings where the recordings folder is chosen.
    OpenRecordingSettings,
    /// A choice of the Recording settings was saved from this tab: a page
    /// that shows it reads it again.
    RecordingChoicesChanged,
    /// Show this tab: a panel in its own window opens something over it.
    ShowProduction,
}

/// The virtual camera as the view knows it.
#[derive(Debug, Default)]
struct CameraState {
    /// Last status read from the port; `None` until the first answer.
    status: Option<VirtualCameraStatus>,
    /// Whether the app can install what a camera not installed lacks
    /// (ADR-0033), read with the status.
    setup_offered: bool,
    /// A start, a stop or an install in flight.
    pending: Option<CameraAction>,
    /// The last failure, shown until the next camera action.
    error: Option<Sentence>,
    /// Why the application watching the camera gets no picture, as last
    /// read (ADR-0180).
    problem: Option<String>,
    /// Bumped when a start or stop is issued and when it completes. A
    /// status refresh remembers this count, so a status read before or
    /// during a start or stop never replaces the one it returned.
    actions: u64,
}

impl CameraState {
    /// Begin `action`. Returns `false` when a start or stop is already in
    /// flight.
    fn begin(&mut self, action: CameraAction) -> bool {
        if self.pending.is_some() {
            return false;
        }
        self.actions += 1;
        self.pending = Some(action);
        self.error = None;
        true
    }

    /// The start or stop in flight completed with `error`; `status` was
    /// read after it.
    fn finish(&mut self, status: VirtualCameraStatus, error: Option<Sentence>) {
        self.actions += 1;
        self.pending = None;
        self.status = Some(status);
        self.error = error;
    }

    /// Apply `status`, read by a refresh issued when the count was
    /// `actions`. Returns whether what is shown changed.
    fn apply_refresh(&mut self, actions: u64, status: VirtualCameraStatus) -> bool {
        if actions != self.actions || self.status.as_ref() == Some(&status) {
            return false;
        }
        self.status = Some(status);
        true
    }

    /// Take the `problem` just read. Returns whether what is shown changed.
    fn apply_problem(&mut self, problem: Option<String>) -> bool {
        let before = self.trouble();
        self.problem = problem;
        self.trouble() != before
    }

    /// What the status line says is wrong: the last failed action, else why
    /// the running camera shows no picture.
    fn trouble(&self) -> Option<Sentence> {
        self.error.clone().or_else(|| {
            let problem = self.problem.clone().filter(|_| self.pending.is_none())?;
            Some(Sentence::new(Key::PanelCameraNoPicture).with_reason("error", problem))
        })
    }
}

/// The tab in the main window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TabView {
    /// Another tab is shown.
    Hidden,
    /// Shown, but out of sight: the window is minimised or covered.
    Covered,
    /// Shown and seen, as far as the exposure tracker can tell.
    Seen,
}

impl TabView {
    /// The tab, shown, whose probe `seen` is about.
    fn shown(seen: bool) -> Self {
        if seen {
            Self::Seen
        } else {
            Self::Covered
        }
    }
}

/// Whether a view outside the tab holds the focus.
type HoldsFocus = Box<dyn Fn(&Window, &App) -> bool>;

/// The Production tab.
pub struct ProductionView {
    focus: FocusHandle,
    /// Holds back the repeats of a shortcut kept down.
    held: HeldShortcut,
    surfaces: Surfaces,
    /// The scenes and sources rail on the left.
    scenes: Entity<ScenesRail>,
    /// The preview stage in the centre.
    stage: Entity<PreviewStage>,
    /// The studio mode controls of the stage (TASK.md 5.7a, ADR-0416).
    studio: Entity<StudioBar>,
    /// The strips of the audio mixer (ADR-0074).
    mixer: Entity<MixerPanel>,
    /// Who the user hears, in the mixer's header (ADR-0427).
    listen_bar: Entity<mixer::ListenBar>,
    /// The mixer dock's tab and its patchbay (ADR-0151).
    mixer_dock: mixer::DockTabs,
    /// The blend mode and filters of the selected item (ADR-0144).
    inspector: Entity<SourceInspector>,
    /// The numbers of the selected items' transforms (ADR-0272).
    transform: Entity<TransformEditor>,
    /// The layout of the tab: splits, folded panels, the mixer's dock,
    /// preview only and saved layouts (ADR-0041).
    workspace: Workspace,
    /// The panels in windows of their own (ADR-0315).
    panels: Panels,
    channels: ChannelList,
    /// The Tab stop of each channel's Retry, made as the list loads.
    channel_focus: HashMap<DestinationId, FocusHandle>,
    readout: ResourceReadout,
    /// The transport bar's indicators, with their levels and tooltips
    /// (ADR-0162).
    indicators: IndicatorState,
    gate: SamplerGate,
    /// The sampling loop; dropping it cancels the loop.
    sampler: Option<Task<()>>,
    /// Whether the tab can be seen at all (ADR-0034): sampling also stops
    /// while other windows cover all of it.
    exposed: Entity<Exposed>,
    /// The tab in the main window, as last known: sampling can also run
    /// for a panel's own window.
    tab: TabView,
    camera: CameraState,
    /// The virtual camera's setup dialog, when open (ADR-0033).
    camera_setup: Option<CameraSetup>,
    /// The dialog is reading what it opens with.
    camera_setup_opening: bool,
    /// The field of the dialog that just closed, until the next draw: if
    /// it still holds the focus, the view takes it back.
    closed_setup_field: Option<FocusHandle>,
    /// The audio devices over the tab, while the mixer has them open.
    pub(in crate::views) devices: Option<Entity<AudioDevicesDialog>>,
    /// The Record control's recorder (ADR-0027).
    record: RecordState,
    /// The Go Live control's stream (ADR-0072).
    live: LiveState,
    /// Replay and Screenshot (`TASK.md` 8.7).
    capture: CaptureState,
    /// The Instant Delay quick control (ADR-0236).
    delay: Entity<QuickDelay>,
    /// The recordings library, in the right rail's dock when open.
    library: Entity<LibraryView>,
    /// The recordings of sources, above the library (ADR-0465).
    sources: Entity<SourceRecordingsView>,
    /// The chat panel, in the right rail's dock or pinned above it
    /// (ADR-0232).
    chat: Entity<ChatPanel>,
    /// The media figures of the Performance panel (ADR-0240).
    stats: Entity<StatsPanel>,
    /// The transport control under the pointer.
    hint: Option<Hint>,
    /// The transport bar's Tab stops.
    transport: TransportFocus,
    /// The menu of the clips' length, while it is open.
    replay_menu: Option<replay_menu::ReplayMenu>,
    /// The question a press on End Live asks, while it is open.
    end_live: Option<end_live::EndLive>,
    /// The pointer light on the glass panels, when it is on.
    light: PointerLight,
    /// Whether the window-dependent observers are installed.
    window_wired: bool,
    /// The parts a preview frame leaves as they are.
    kept: layout::KeptParts,
    subscriptions: Vec<Subscription>,
    /// Tab stops outside the view (the shell's tab bar): when Tab moves
    /// the focus to one, the view leaves it there.
    outside_stops: Vec<FocusHandle>,
    /// Whether a view above the tab (a notice) holds the focus: the view
    /// leaves it there too.
    outside_views: Vec<HoldsFocus>,
    /// Debug builds: seed the demo channels with the first reload.
    #[cfg(debug_assertions)]
    seed_demo_channels: bool,
}

impl fmt::Debug for ProductionView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProductionView")
            .field("surfaces", &self.surfaces)
            .field("layout", &self.workspace.layout())
            .field("channels", &self.channels)
            .field("gate", &self.gate)
            .field("hint", &self.hint)
            .finish_non_exhaustive()
    }
}

impl EventEmitter<ProductionEvent> for ProductionView {}

/// Whether a scene is active in [`UiServices`]: one is, as soon as the
/// collection holds one.
fn has_scene(cx: &App) -> bool {
    cx.global::<UiServices>().scenes.service.active().is_some()
}

/// Go Live and Record as they open, with a scene to send or without.
fn outputs(scene: bool) -> (LiveState, RecordState) {
    let (mut live, mut record) = (LiveState::default(), RecordState::default());
    live.set_scene(scene);
    record.set_scene(scene);
    (live, record)
}

#[cfg(test)]
impl ProductionView {
    /// How often the channels, the mixer's header and the transport bar
    /// were drawn.
    pub(in crate::views) fn kept_draws(&self, cx: &gpui::App) -> [usize; 3] {
        self.kept.draws(cx)
    }

    /// Draw again what moves by itself: the preview and the meters.
    pub(in crate::views) fn redraw_moving(&self, cx: &mut gpui::App) {
        self.stage.update(cx, |_, cx| cx.notify());
        self.mixer.update(cx, |_, cx| cx.notify());
    }
}

impl ProductionView {
    /// A change that has not been saved yet is saved as the view goes away
    /// and as the application quits.
    fn save_as_it_goes(cx: &mut Context<'_, Self>) {
        cx.on_release(|view, cx| {
            view.save_workspace_now(cx);
            view.save_panels_now(cx);
        })
        .detach();
        cx.on_app_quit(|view, cx| {
            view.save_workspace_now(cx);
            view.save_panels_now(cx);
            async {}
        })
        .detach();
    }

    /// The mixer's strips and its listening line, whose menus may ask for
    /// every device.
    fn mixer(cx: &mut Context<'_, Self>) -> (Entity<MixerPanel>, Entity<mixer::ListenBar>) {
        let mixer = cx.new(MixerPanel::new);
        cx.subscribe(&mixer, |view: &mut Self, _, event: &MixerEvent, cx| {
            if *event == MixerEvent::AllDevices {
                view.open_devices(cx);
            }
        })
        .detach();
        let listen_bar = cx.new(|cx| mixer::ListenBar::new(mixer.clone(), cx));
        (mixer, listen_bar)
    }

    /// A Production view that redraws when the appearance changes. Window
    /// observers are installed by the first render.
    pub fn new(cx: &mut Context<'_, Self>) -> Self {
        actions::bind_keys(cx);
        mixer::bind_keys(cx);
        // Presses of the shortcuts switched on to work while Open Record
        // is in the background (ADR-0248).
        hotkeys::attach_background_shortcuts(cx);
        // The scenes rail and the layout buttons read the appearance
        // without observing it, and are drawn from their cache unless they
        // are notified.
        let appearance = cx.observe_global::<Appearance>(|view: &mut Self, cx| {
            view.scenes.update(cx, |_, cx| cx.notify());
            view.redraw_workspace(cx);
        });
        // What the view keeps worded is said again at once in the new
        // language, not at the next sample; the views it draws from their
        // cache are drawn again.
        let language = cx.observe_global::<Locale>(|view: &mut Self, cx| {
            view.follow_language();
            view.scenes.update(cx, |_, cx| cx.notify());
            view.redraw_workspace(cx);
            cx.notify();
        });
        let scenes = cx.new(ScenesRail::new);
        let stage = cx.new(|cx| PreviewStage::new(scenes.clone(), cx));
        let (mixer, listen_bar) = Self::mixer(cx);
        let inspector = cx.new(SourceInspector::new);
        let transform = cx.new(|cx| TransformEditor::new(scenes.clone(), cx));
        let studio = cx.new(StudioBar::new);
        let picks = cx.subscribe(&scenes, |view: &mut Self, _, picked: &ScenePicked, cx| {
            view.studio.update(cx, |bar, cx| bar.picked(picked.0, cx));
        });
        let asks = cx.subscribe(&scenes, |view: &mut Self, _, asked: &GoesOnInRail, cx| {
            view.go_on_in_rail(*asked, cx);
        });
        // Go Live and Record wait for a scene of the rail (ADR-0411).
        let first_scene = cx.observe(&scenes, |view: &mut Self, _, cx| {
            view.follow_first_scene(cx);
        });
        let (live, record) = outputs(has_scene(cx));
        let library = cx.new(LibraryView::new);
        let delay = cx.new(QuickDelay::new);
        let chat = cx.new(ChatPanel::new);
        let (adds_channel, first_chat) = Self::ways_to_settings(&delay, &chat, cx);
        let stats = cx.new(StatsPanel::new);
        let workspace = Self::workspace(&stage, &studio, cx);
        Self::save_as_it_goes(cx);
        // A change redraws the tab, which restarts sampling if it is seen.
        let exposed = cx.new(Exposed::new);
        let exposure = cx.observe(&exposed, |view: &mut Self, _, cx| view.request_redraw(cx));
        let panels = Panels::new(cx);
        let detach = panels.button_view(PanelKind::Scenes).into();
        scenes.update(cx, |rail, _| rail.set_detach_button(detach));
        Self {
            kept: layout::KeptParts::new(&delay, &chat, cx),
            focus: cx.focus_handle(),
            held: HeldShortcut::default(),
            surfaces: Surfaces::default(),
            scenes,
            stage,
            studio,
            mixer,
            listen_bar,
            mixer_dock: mixer::DockTabs::default(),
            inspector,
            transform,
            workspace,
            panels,
            channels: ChannelList::default(),
            channel_focus: HashMap::new(),
            readout: ResourceReadout::default(),
            indicators: IndicatorState::default(),
            gate: SamplerGate::default(),
            sampler: None,
            exposed,
            tab: TabView::Hidden,
            camera: CameraState::default(),
            camera_setup: None,
            camera_setup_opening: false,
            closed_setup_field: None,
            devices: None,
            record,
            live,
            capture: CaptureState::default(),
            delay,
            library,
            sources: cx.new(SourceRecordingsView::new),
            chat,
            stats,
            hint: None,
            transport: TransportFocus::new(cx),
            replay_menu: None,
            end_live: None,
            light: PointerLight::default(),
            window_wired: false,
            subscriptions: vec![
                appearance,
                language,
                exposure,
                picks,
                asks,
                first_scene,
                adds_channel,
                first_chat,
            ],
            outside_stops: Vec::new(),
            outside_views: Vec::new(),
            #[cfg(debug_assertions)]
            seed_demo_channels: false,
        }
        .with_demo(cx)
    }

    /// The panels that lead to the page of the destinations: the delay with
    /// no channel, and the chat with none connected.
    fn ways_to_settings(
        delay: &Entity<QuickDelay>,
        chat: &Entity<ChatPanel>,
        cx: &mut Context<'_, Self>,
    ) -> (Subscription, Subscription) {
        (
            cx.subscribe(delay, |_, _, _: &AddChannel, cx| {
                cx.emit(ProductionEvent::OpenDestinationSettings);
            }),
            cx.subscribe(chat, |_, _, _: &OpenDestinations, cx| {
                cx.emit(ProductionEvent::OpenDestinationSettings);
            }),
        )
    }

    /// The panes, around `stage` and the studio's bar.
    fn workspace(
        stage: &Entity<PreviewStage>,
        studio: &Entity<StudioBar>,
        cx: &mut Context<'_, Self>,
    ) -> Workspace {
        stage.update(cx, |stage, _| stage.set_studio_bar(studio.clone()));
        let stage_host = cx.new(|_| StageHost::new(stage.clone(), studio.clone()));
        Workspace::new(stage_host, cx)
    }

    /// Go Live and Record open with the first scene and close with the last.
    fn follow_first_scene(&mut self, cx: &mut Context<'_, Self>) {
        let scene = has_scene(cx);
        let (live, record) = (self.live.set_scene(scene), self.record.set_scene(scene));
        if live || record {
            self.request_redraw(cx);
        }
    }

    /// Debug builds: apply the `OPENRECORD_UI_DEMO` switch (see [`demo`]).
    #[cfg(debug_assertions)]
    fn with_demo(mut self, cx: &gpui::App) -> Self {
        let flags = demo::from_env();
        self.seed_demo_channels = flags.seed_channels;
        if flags.messages {
            demo::seed_messages(&cx.global::<UiServices>().chat);
        }
        if let Some(drawer) = flags.drawer {
            self.surfaces.toggle(drawer);
        }
        if flags.mixer_collapsed {
            // For screenshots only: not saved.
            self.workspace.state.layout.collapsed.mixer = true;
        }
        self
    }

    /// Release builds have no demo switch.
    #[cfg(not(debug_assertions))]
    fn with_demo(self, _: &gpui::App) -> Self {
        self
    }

    /// Every redraw request goes through here, so the sampler can tell
    /// whether the view is still on screen (see [`sampling`]).
    fn request_redraw(&mut self, cx: &mut Context<'_, Self>) {
        self.gate.redraw_requested();
        cx.notify();
    }

    /// The pointer moved to `at`, or left the window (`None`), while the
    /// pointer light is on.
    fn follow_pointer(&mut self, at: Option<Point<Pixels>>, cx: &mut Context<'_, Self>) {
        if !self.panels.is_out(PanelKind::Scenes) {
            self.scenes.update(cx, |rail, cx| rail.catch_light(at, cx));
        }
        if self.light.follow(at) {
            self.request_redraw(cx);
        }
    }

    /// Install the observers that need the window: the shell, whose every
    /// change may hide or show this tab, and the window's visibility.
    fn wire_window(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.window_wired {
            return;
        }
        self.window_wired = true;
        // A shell change (a tab switch, a setting) redraws this view next
        // frame if it is shown; if no render follows, it is hidden. In any
        // other window only the view's own requests feed the gate.
        // The stage is drawn from its cache unless it is notified, so it
        // hears of the change too: its own shell observer only feeds its
        // gate, which then expects a frame.
        if let Some(Some(shell)) = window.root::<Shell>() {
            let shell = cx.observe_in(&shell, window, |view, _, _, cx| {
                view.gate.redraw_requested();
                view.stage.update(cx, |_, cx| cx.notify());
            });
            self.subscriptions.push(shell);
        }
        // Restart sampling when the window comes back from being
        // minimised.
        let visibility = cx.observe_window_visibility(window, |_, visibility, _, cx| {
            if visibility.is_visible() {
                cx.notify();
            }
        });
        self.subscriptions.push(visibility);
        // What held the focus is gone (a notice hidden, a question
        // answered): the shortcuts follow the focus, so the view takes it.
        let lost = cx.on_focus_lost(window, |view, window, cx| {
            if view.tab != TabView::Hidden && view.gate.is_running() {
                window.focus(&view.focus, cx);
            }
        });
        self.subscriptions.push(lost);
        self.wire_panels(window, cx);
        self.follow_recordings(cx);
    }

    /// The view became active: start sampling and refresh what the ports
    /// may have changed while it was hidden.
    fn activate(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        self.sampler = Some(Self::spawn_sampler(window, cx));
        self.reload_channels(cx);
        // Settings may have changed the channels or their bitrate.
        self.live.forget_upload_warning();
        self.refresh_camera(cx);
        self.mixer.update(cx, MixerPanel::reload);
        self.delay.update(cx, QuickDelay::load_settings);
        // So may the recordings folder have changed.
        self.recordings_changed(cx);
    }

    /// The shell shows another tab: stop sampling now, so that coming back
    /// always activates the view, however short the visit. What Settings
    /// changed (a destination switched on, a delay preset) is then read
    /// again.
    pub(crate) fn hide(&mut self, cx: &mut Context<'_, Self>) {
        self.sampler = None;
        self.gate = SamplerGate::default();
        self.tab = TabView::Hidden;
        self.stop_sampling(cx);
        // A panel in its own window is still seen: drawn again, it starts
        // the sampling it needs.
        cx.notify();
    }

    /// What follows the end of sampling: the meters and the figures that
    /// are rates stop too.
    fn stop_sampling(&mut self, cx: &mut Context<'_, Self>) {
        self.sync_metering(cx);
        self.readout = self.readout.without_rates();
        self.indicators.stop();
    }

    /// Run the mixer's meters while the tab is seen and the mixer is open
    /// in it, and stop them otherwise.
    fn sync_metering(&self, cx: &mut Context<'_, Self>) {
        let layout = self.workspace.layout();
        let placed = self
            .workspace
            .arranged
            .get()
            .is_none_or(|arranged| arranged.mixer != workspace::model::MixerPlace::Hidden);
        let open = if self.panels.is_out(PanelKind::Mixer) {
            self.panels.is_seen(PanelKind::Mixer)
        } else {
            self.gate.is_running()
                && self.tab == TabView::Seen
                && !layout.preview_only
                && !layout.collapsed.mixer
                && placed
        };
        self.mixer_dock.sync_metering(&self.mixer, open, cx);
    }

    /// Leave the focus on `stop`, a Tab stop outside the view, when Tab
    /// moves it there: the view would otherwise take it back as it draws.
    pub(crate) fn keep_focus_on(&mut self, stop: FocusHandle) {
        self.outside_stops.push(stop);
    }

    /// How many channels are shown switched on.
    #[cfg(test)]
    pub(crate) fn channels_on(&self) -> usize {
        self.channels.enabled_count()
    }

    /// Leave the focus where it is while `holds` says that a view above
    /// the tab has it.
    pub(crate) fn leave_focus_while(&mut self, holds: impl Fn(&Window, &App) -> bool + 'static) {
        self.outside_views.push(Box::new(holds));
    }

    /// Keyboard shortcuts follow the focus path, so the view takes focus
    /// whenever it is shown without holding it (on first show, and back
    /// from a tab where a control took it). A dialog that just opened
    /// gets it first, for its field, and gives it back as it closes: the
    /// field is no longer drawn, but it would keep the focus away from
    /// the view's shortcuts. An open menu of the layouts or of the clips'
    /// length takes the focus before it is first drawn, so it is left alone.
    fn claim_focus(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.drop_stale_end_live(window, cx);
        if let Some(focus) = self
            .camera_setup
            .as_mut()
            .and_then(CameraSetup::take_pending_focus)
        {
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
            return;
        }
        if let Some(dialog) = &self.devices {
            let focus = dialog.focus_handle(cx);
            if !focus.contains_focused(window, cx) {
                window.defer(cx, move |window, cx| window.focus(&focus, cx));
            }
            return;
        }
        if let Some(field) = self.closed_setup_field.take() {
            if field.is_focused(window) {
                let focus = self.focus.clone();
                window.defer(cx, move |window, cx| window.focus(&focus, cx));
                return;
            }
        }
        if self.workspace.menu.is_none()
            && self.replay_menu.is_none()
            && self.end_live.is_none()
            && !self.focus.contains_focused(window, cx)
            && !self
                .outside_stops
                .iter()
                .any(|stop| stop.is_focused(window))
            && !self.outside_views.iter().any(|holds| holds(window, cx))
        {
            let focus = self.focus.clone();
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
    }

    /// The sampling loop: each tick samples the resources and reads the
    /// recorder's status (the time recorded, ADR-0027), the stream's
    /// (ADR-0072), each destination's (TASK.md 9.5a) and why the virtual
    /// camera shows no picture (ADR-0180) on the background executor.
    fn spawn_sampler(window: &Window, cx: &mut Context<'_, Self>) -> Task<()> {
        let services = cx.global::<UiServices>();
        let monitor = Arc::clone(&services.resources);
        let meters = Arc::clone(&services.output_meters);
        let recorder = Arc::clone(&services.recorder);
        let live = Arc::clone(&services.live);
        let stream = Arc::clone(&services.stream_status);
        let camera = services.camera();
        let clips = services.media.clips.clone();
        let instant = services.instant_delay.clone();
        cx.spawn_in(window, async move |this, cx| {
            // The first sample after a (re)start only primes the monitor.
            let mut priming = true;
            loop {
                let tick = cx.update(|window, cx| {
                    this.update(cx, |view, cx| {
                        if view.tab != TabView::Hidden {
                            let now = TabView::shown(view.exposed.read(cx).shows(window));
                            if std::mem::replace(&mut view.tab, now) != now {
                                view.sync_metering(cx);
                            }
                        }
                        let seen = view.tab == TabView::Seen || view.panels.needs_sampling();
                        (view.tick(seen, cx), view.record.actions, view.live.actions)
                    })
                });
                let Ok(Ok((Tick::Sample, actions, live_actions))) = tick else {
                    break;
                };
                let monitor = Arc::clone(&monitor);
                let meters = Arc::clone(&meters);
                let recorder = Arc::clone(&recorder);
                let live = Arc::clone(&live);
                let stream = Arc::clone(&stream);
                let camera = camera.clone();
                let instant = instant.clone();
                let (snapshot, record, status, statuses, health, no_picture, delay) = cx
                    .background_executor()
                    .spawn(async move {
                        (
                            (monitor.sample(), meters.sample()),
                            recorder.status(),
                            live.status(),
                            stream.statuses(),
                            live.health(),
                            camera.problem(),
                            LiveDelay::read(instant.as_deref()),
                        )
                    })
                    .await;
                let applied = this.update(cx, |view, cx| {
                    view.apply_snapshot(&snapshot.0, priming, cx);
                    let record = view.apply_record(actions, record, cx);
                    // Read before a start, stop or retry returned: the
                    // read made after it is newer.
                    let current = view.live.is_current(live_actions);
                    let stream = view.live.apply_refresh(live_actions, status);
                    if current {
                        view.live.apply_health(health);
                    }
                    let delay = current && view.live.apply_delay(delay);
                    let destinations = current && view.show_destinations(statuses);
                    let on_air = view.live.count_on_air(cx.background_executor().now());
                    let indicators = view.apply_outputs(&snapshot, priming);
                    let camera = view.camera.apply_problem(no_picture);
                    // Never waits for the pipeline.
                    let clips = clips
                        .as_ref()
                        .is_some_and(|clips| view.capture.apply_clips(clips.state()));
                    if clips
                        || record
                        || stream
                        || delay
                        || destinations
                        || on_air
                        || indicators
                        || camera
                    {
                        view.request_redraw(cx);
                    }
                });
                if applied.is_err() {
                    break;
                }
                priming = false;
                cx.background_executor().timer(SAMPLE_PERIOD).await;
            }
        })
    }

    fn tick(&mut self, window_visible: bool, cx: &mut Context<'_, Self>) -> Tick {
        let tick = self.gate.tick(window_visible);
        if tick == Tick::Stop {
            self.stop_sampling(cx);
            // Redraws only if the view is still shown, which restarts
            // sampling; a hidden view ignores it.
            cx.notify();
        }
        tick
    }

    /// Take the indicators of `snapshot`, the resources and what the
    /// outputs report, once the recording's and the stream's state are
    /// read. Returns whether they changed.
    fn apply_outputs(
        &mut self,
        (resources, outputs): &(ResourceSnapshot, OutputSnapshot),
        priming: bool,
    ) -> bool {
        let sampling = if priming {
            Sampling::Priming
        } else {
            Sampling::Running
        };
        let running = self.record.shown.elapsed.is_some() || self.live.on_air().is_some();
        self.indicators.apply(resources, outputs, sampling, running)
    }

    fn apply_snapshot(
        &mut self,
        snapshot: &ResourceSnapshot,
        priming: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let readout = ResourceReadout::from_snapshot(snapshot, priming);
        if readout != self.readout {
            self.readout = readout;
            // Only the Performance panel shows them: closed, a thousandth
            // more or less draws nothing.
            if self.surfaces.is_open(Drawer::Performance) {
                self.request_redraw(cx);
            }
        }
    }

    fn reload_channels(&mut self, cx: &mut Context<'_, Self>) {
        let sequence = self.channels.begin_reload();
        let repository = Arc::clone(&cx.global::<UiServices>().destinations);
        #[cfg(debug_assertions)]
        let seed = std::mem::take(&mut self.seed_demo_channels);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    #[cfg(debug_assertions)]
                    if seed {
                        demo::seed_channels(repository.as_ref()).map_err(Reason::from)?;
                    }
                    repository.list().map_err(Reason::from)
                })
                .await;
            this.update(cx, |view, cx| {
                if view.channels.apply_reload(sequence, result) {
                    view.sync_channel_focus(cx);
                    view.request_redraw(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// A Tab stop for every channel's Retry, made once per channel, and
    /// none for a channel that is gone.
    fn sync_channel_focus(&mut self, cx: &mut Context<'_, Self>) {
        let rows = self.channels.rows();
        self.channel_focus
            .retain(|id, _| rows.iter().any(|row| row.id == *id));
        for row in rows {
            self.channel_focus
                .entry(row.id)
                .or_insert_with(|| cx.focus_handle().tab_stop(true));
        }
    }

    fn toggle_channel(&mut self, id: DestinationId, cx: &mut Context<'_, Self>) {
        let Some(updated) = self.channels.begin_toggle(id) else {
            return;
        };
        self.live.forget_upload_warning();
        self.request_redraw(cx);
        let service = Arc::clone(&cx.global::<UiServices>().destination_service);
        // While live, the channel also stops or starts alone once its
        // switch is saved, before the switch takes another press
        // (ADR-0234).
        let on_air = self.on_air_switch(cx);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let saved = match service.set_enabled(id, updated.enabled) {
                        // Removed meanwhile: the reload below drops it.
                        Ok(()) | Err(DestinationError::NotFound(_)) => Ok(()),
                        Err(error) => Err(Reason::of(&error)),
                    };
                    let live = on_air.filter(|_| saved.is_ok());
                    let refused =
                        live.and_then(|live| switch_alone(live.as_ref(), id, updated.enabled));
                    (saved, refused)
                })
                .await;
            this.update(cx, |view, cx| {
                let (saved, refused) = result;
                view.channels.finish_toggle(id, saved);
                view.channels.not_followed(refused);
                view.request_redraw(cx);
                view.reload_channels(cx);
            })
            .ok();
        })
        .detach();
    }

    fn refresh_camera(&self, cx: &mut Context<'_, Self>) {
        let actions = self.camera.actions;
        let service = cx.global::<UiServices>().camera();
        cx.spawn(async move |this, cx| {
            let (status, offered) = cx
                .background_executor()
                .spawn(async move {
                    let offered = !matches!(
                        service.availability(),
                        SetupAvailability::NotApplicable { .. }
                    );
                    (service.status(), offered)
                })
                .await;
            this.update(cx, |view, cx| {
                let offered_changed = view.camera.setup_offered != offered;
                view.camera.setup_offered = offered;
                if view.camera.apply_refresh(actions, status) || offered_changed {
                    view.request_redraw(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Start (under the saved name) or stop the camera; `Setup` opens the
    /// setup dialog instead.
    fn run_camera(
        &mut self,
        action: CameraAction,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if action == CameraAction::Setup {
            self.toggle_camera_setup(window, cx);
            return;
        }
        if !self.camera.begin(action) {
            return;
        }
        self.request_redraw(cx);
        let service = cx.global::<UiServices>().camera();
        cx.spawn(async move |this, cx| {
            let (result, status) = cx
                .background_executor()
                .spawn(async move {
                    let result = match action {
                        CameraAction::Stop => service.stop(),
                        CameraAction::Start | CameraAction::Setup => service.start(),
                    };
                    (result.map_err(|error| Reason::of(&error)), service.status())
                })
                .await;
            this.update(cx, |view, cx| {
                let error = result.err().map(|error| {
                    Sentence::new(match action {
                        CameraAction::Stop => Key::PanelCameraNotStopped,
                        CameraAction::Start | CameraAction::Setup => Key::PanelCameraNotStarted,
                    })
                    .with_reason("error", error)
                });
                view.camera.finish(status, error);
                view.request_redraw(cx);
            })
            .ok();
        })
        .detach();
    }

    /// The pointer entered (`hovered`) or left the control `hint`.
    fn hover(&mut self, hint: Hint, hovered: bool, cx: &mut Context<'_, Self>) {
        let next = if hovered {
            Some(hint)
        } else if self.hint == Some(hint) {
            None
        } else {
            return;
        };
        if next != self.hint {
            self.hint = next;
            self.request_redraw(cx);
        }
    }

    fn toggle_drawer(&mut self, drawer: Drawer, cx: &mut Context<'_, Self>) {
        if self.show_panel_window(panels::panel_of(drawer), cx) {
            return;
        }
        self.surfaces.toggle(drawer);
        // The library reads the folder each time it opens.
        if drawer == Drawer::Library && self.surfaces.is_open(Drawer::Library) {
            self.library.update(cx, LibraryView::reload);
        }
        // The chat reads its messages and destinations as it opens.
        if drawer == Drawer::Chat && self.surfaces.is_open(Drawer::Chat) {
            self.panels.chat_opened();
            self.chat.update(cx, ChatPanel::opened);
        }
        self.request_redraw(cx);
    }

    fn close_drawer(&mut self, cx: &mut Context<'_, Self>) {
        if self.surfaces.close() {
            self.request_redraw(cx);
        }
    }

    /// Escape closes the question of End Live, the menu of the clips' length or of the layouts, else
    /// leaves preview only, else closes the open drawer.
    fn on_close_drawer(
        &mut self,
        _: &CloseDrawer,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.close_end_live(window, cx)
            || self.close_replay_menu(window, cx)
            || self.close_layout_menu(window, cx)
            || self.leave_preview_only(cx)
        {
            return;
        }
        if self.surfaces.close() {
            self.request_redraw(cx);
        } else {
            // Nothing to close: let Escape reach whoever else wants it.
            cx.propagate();
        }
    }

    /// `root` with the shortcuts of the tab that work in any of its
    /// windows: the panels, Record, Save clip, the studio commands, Instant Delay and
    /// the scenes. A command that switches something acts once however
    /// long its keys are held.
    pub(in crate::views) fn with_shortcuts(&self, root: Div, cx: &mut Context<'_, Self>) -> Div {
        if access_closed(cx) {
            return root;
        }
        root.capture_key_up(cx.listener(|view, _, _, _| view.held.release()))
            .on_modifiers_changed(cx.listener(|view, _, _, _| view.held.release()))
            .on_action(once(cx, |view, _: &ToggleChat, cx| {
                view.toggle_drawer(Drawer::Chat, cx);
            }))
            .on_action(once(cx, |view, _: &TogglePerformance, cx| {
                view.toggle_drawer(Drawer::Performance, cx);
            }))
            .on_action(once(cx, |view, _: &ToggleLibrary, cx| {
                view.toggle_drawer(Drawer::Library, cx);
            }))
            .on_action(once(cx, |view, _: &ToggleMixer, cx| view.toggle_mixer(cx)))
            .on_action(once(cx, |view, _: &TogglePreviewOnly, cx| {
                view.toggle_preview_only(cx);
            }))
            .on_action(once(cx, |view, _: &ToggleRecord, cx| {
                if let Some(action) = view.record.shortcut_action() {
                    view.run_record(action, cx);
                }
            }))
            .on_action(once(cx, |view, _: &SaveClip, cx| {
                view.run_clip(ClipLength::Whole, cx);
            }))
            .on_action(once(cx, |view, _: &SaveClip1, cx| {
                view.run_clip(ClipLength::Short(0), cx);
            }))
            .on_action(once(cx, |view, _: &SaveClip2, cx| {
                view.run_clip(ClipLength::Short(1), cx);
            }))
            .on_action(once(cx, |view, _: &SaveClip3, cx| {
                view.run_clip(ClipLength::Short(2), cx);
            }))
            .on_action(once(cx, |view, _: &ToggleStudioMode, cx| {
                view.studio.update(cx, StudioBar::toggle_mode);
            }))
            .on_action(once(cx, |view, _: &StudioTransition, cx| {
                view.studio.update(cx, StudioBar::transition);
            }))
            .on_action(once(cx, |view, _: &StudioSwap, cx| {
                view.studio.update(cx, StudioBar::swap);
            }))
            .on_action(once(cx, |view, _: &StudioCanvas, cx| {
                view.studio.update(cx, StudioBar::cycle_target);
            }))
            .on_action(once(cx, |_, action: &ToggleSourceRecording, cx| {
                let id = SourceRecordingId::from_raw(action.id);
                hotkeys::toggle_source_recording(id, cx);
            }))
            .on_action(cx.listener(|view, ask: &AskPlugin, _, cx| {
                let now = cx.background_executor().now();
                if view.held.is_new_of::<AskPlugin>(ask.id.clone(), now) {
                    // Nothing to say where it is not offered any more.
                    let _ = ask_plugin(&ask.id, cx);
                }
            }))
            .on_action(once(cx, |_, _: &HideInputs, cx| input_sign::toggle(cx)))
            .map(|root| delay_control::on_actions(root, &self.delay))
            .map(|root| scene_shortcuts::on_actions(root, &self.scenes))
            .map(layer_shortcuts::on_actions)
    }
}

/// The handler of a shortcut that acts on its press only, not on the
/// repeats of its keys held down ([`HeldShortcut`]).
fn once<A: Action>(
    cx: &Context<'_, ProductionView>,
    act: fn(&mut ProductionView, &A, &mut Context<'_, ProductionView>),
) -> impl Fn(&A, &mut Window, &mut App) + 'static + use<A> {
    let view = cx.weak_entity();
    move |action, _, cx| {
        let now = cx.background_executor().now();
        view.update(cx, |view, cx| {
            if view.held.is_new::<A>(now) {
                act(view, action, cx);
            }
        })
        .ok();
    }
}

/// Tab and Shift+Tab move through the tab stops of a window (the scenes
/// rail's lists and buttons); nothing else in the tab handles Tab.
fn move_by_tab(event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    let modifiers = event.keystroke.modifiers;
    if event.keystroke.key != "tab" || modifiers.control || modifiers.alt || modifiers.platform {
        return;
    }
    cx.stop_propagation();
    if modifiers.shift {
        window.focus_prev(cx);
    } else {
        window.focus_next(cx);
    }
}

impl Render for ProductionView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let _probe = crate::probe::enter(crate::probe::View::ProductionView);
        self.wire_window(window, cx);
        let seen = self.exposed.read(cx).shows(window);
        // Seen again while a panel's own window kept the sampling running:
        // the tab still reads again what changed meanwhile.
        let before = std::mem::replace(&mut self.tab, TabView::shown(seen));
        let again = seen && before != TabView::Seen;
        if self.gate.rendered(seen) || (again && self.panels.needs_sampling()) {
            self.activate(window, cx);
        }
        self.claim_focus(window, cx);
        self.sync_metering(cx);

        let settings = cx.global::<Appearance>().settings;
        let palette = settings.palette();
        let lit = self.light.begin(&settings, cx);
        // After the claim on the focus above, which the menu then takes.
        let canvas_menu = self
            .scenes
            .update(cx, |rail, cx| rail.canvas_menu(&palette, window, cx));
        self.with_shortcuts(div().size_full(), cx)
            .track_focus(&self.focus)
            .key_context(KEY_CONTEXT)
            // Alt+Enter (Cmd+I on macOS) inspects the selected item.
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if inspector::is_inspect_key(&event.keystroke, cx)
                    && inspector::inspect_selection(&view.inspector, &view.scenes, window, cx)
                {
                    view.transform.update(cx, TransformEditor::close);
                    cx.stop_propagation();
                } else if transform::is_edit_key(&event.keystroke, cx) {
                    // Ctrl+E (Cmd+E on macOS) opens the transform editor
                    // in the inspector's place, or closes it.
                    view.inspector.update(cx, SourceInspector::close);
                    view.transform
                        .update(cx, |editor, cx| editor.toggle(window, cx));
                    cx.stop_propagation();
                }
            }))
            // The item menu's "Edit transform…" (ADR-0272).
            .on_action(
                cx.listener(|view, _: &transform::EditTransform, window, cx| {
                    view.inspector.update(cx, SourceInspector::close);
                    view.transform
                        .update(cx, |editor, cx| editor.open(window, cx));
                }),
            )
            // The settings of a plugin source, from its item's menu.
            .on_action(cx.listener(|view, _: &inspector::InspectItem, window, cx| {
                if inspector::inspect_selection(&view.inspector, &view.scenes, window, cx) {
                    view.transform.update(cx, TransformEditor::close);
                }
            }))
            .on_action(cx.listener(Self::on_close_drawer))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, window, cx| view.focus.focus(window, cx)),
            )
            .on_key_down(move_by_tab)
            .child(layout::render(
                self,
                &palette,
                window,
                cx,
            ))
            .children(lit.then(|| light::tracker(cx.weak_entity())))
            .children(inspector::overlay(&self.inspector, cx))
            .children(transform::overlay(&self.transform, cx))
            .children(canvas_menu)
            .children(self.devices.clone())
            .child(Exposed::probe(&self.exposed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_camera_refresh_applies_a_new_status_once() {
        let mut camera = CameraState::default();
        assert!(camera.apply_refresh(0, VirtualCameraStatus::Ready));
        assert_eq!(camera.status, Some(VirtualCameraStatus::Ready));
        assert!(!camera.apply_refresh(0, VirtualCameraStatus::Ready));
    }

    fn ready() -> CameraState {
        CameraState {
            status: Some(VirtualCameraStatus::Ready),
            ..CameraState::default()
        }
    }

    #[test]
    fn one_camera_action_at_a_time() {
        let mut camera = ready();
        assert!(camera.begin(CameraAction::Start));
        assert!(!camera.begin(CameraAction::Stop));
        camera.finish(VirtualCameraStatus::Running, None);
        assert_eq!(camera.pending, None);
        assert!(camera.begin(CameraAction::Stop));
    }

    #[test]
    fn a_camera_refresh_issued_before_a_start_is_dropped() {
        let mut camera = ready();
        // A refresh is issued, then a start that returns first.
        let refresh = camera.actions;
        camera.begin(CameraAction::Start);
        camera.finish(VirtualCameraStatus::Running, None);
        assert!(!camera.apply_refresh(refresh, VirtualCameraStatus::Ready));
        assert_eq!(camera.status, Some(VirtualCameraStatus::Running));
    }

    #[test]
    fn a_camera_refresh_issued_during_a_start_is_dropped() {
        let mut camera = ready();
        camera.begin(CameraAction::Start);
        // The tab is shown again while the start runs.
        let refresh = camera.actions;
        camera.finish(VirtualCameraStatus::Running, None);
        assert!(!camera.apply_refresh(refresh, VirtualCameraStatus::Ready));
        assert_eq!(camera.status, Some(VirtualCameraStatus::Running));
    }

    #[test]
    fn a_camera_refresh_issued_after_a_start_applies() {
        let mut camera = ready();
        camera.begin(CameraAction::Start);
        camera.finish(VirtualCameraStatus::Running, None);
        let refresh = camera.actions;
        // Stopped by something else meanwhile.
        assert!(camera.apply_refresh(refresh, VirtualCameraStatus::Ready));
        assert_eq!(camera.status, Some(VirtualCameraStatus::Ready));
    }

    #[test]
    fn a_failed_camera_action_keeps_its_error_until_the_next_one() {
        let mut camera = ready();
        camera.begin(CameraAction::Start);
        camera.finish(
            VirtualCameraStatus::Ready,
            Some(Key::PanelCameraNotStarted.into()),
        );
        assert_eq!(camera.error, Some(Key::PanelCameraNotStarted.into()));
        camera.begin(CameraAction::Start);
        assert_eq!(camera.error, None);
    }
}
