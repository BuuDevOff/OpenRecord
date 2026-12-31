//! Settings tab: configuration, away from the production view (TASK.md
//! 11.7), with the appearance settings on their own page (11.8).
//!
//! [`SettingsView`] is its own GPUI entity so that it can hold its own
//! state (selected category, forms) without touching the shell. It reads
//! the appearance and the services from GPUI globals, and edits the
//! appearance through the shell, which owns it.
//!
//! A search field and a rail of [`SettingsCategory`] entries run down the
//! left; the page of the selected category fills the rest and scrolls on
//! its own. While something is typed in the field, its results take the
//! rail's place (`search_bar.rs`). Other views open a category with
//! [`SettingsView::select`].
//! [`SettingsView::leave`] closes an open form and wipes the key typed
//! into it; the shell calls it when it hides the tab. Tab and Shift+Tab
//! move between the controls of the tab once focus is inside it.

mod account_channels;
mod account_links;
mod accounts;
mod adaptive;
mod appearance;
mod audio_channels;
pub(in crate::views) mod audio_choices;
mod audio_codecs;
mod audio_devices;
mod audio_inputs;
mod audio_network;
mod audio_outputs;
mod audio_plugins;
mod audio_settings;
mod audio_tracks;
mod automation;
mod backup;
mod category;
#[cfg(debug_assertions)]
mod debug_start;
mod delay;
mod destinations;
mod devices_dialog;
mod encoder_why;
mod hotkeys;
mod info_pages;
mod language;
#[cfg(test)]
mod language_tests;
mod monitor_device;
mod notice_permission;
mod other_programs;
mod output_encoder;
#[cfg(test)]
mod overflow_tests;
mod page;
mod page_grid;
mod plugins;
mod processing;
mod program_facts;
mod rail;
mod recording;
mod recording_names;
pub(in crate::views) use self::recording::routed_tracks;
pub(in crate::views) use self::recording_names::template_error_key;
use crate::views::production::source_recordings::SourceRecordingsView;
mod recording_space;
mod recovery_settings;
#[cfg(test)]
mod recovery_settings_tests;
#[cfg(test)]
mod save_order_tests;
mod search;
mod search_bar;
#[cfg(test)]
mod search_tests;
mod service_notice;
mod service_status;
pub(crate) mod statistics_choices;
mod status_pages;
mod system_report;
pub(in crate::views) mod telemetry_consent;
#[cfg(any(test, debug_assertions))]
mod test_catalog;
mod updates;
#[cfg(test)]
mod updates_tests;
mod upkeep;
mod video;
#[cfg(test)]
mod video_tests;
mod virtual_camera;

use std::rc::Rc;

use gpui::{
    div, prelude::*, Context, Entity, FocusHandle, KeyDownEvent, Render, SharedString, WeakEntity,
    Window,
};
use openrecord_domain::platform::{PlatformInfo, PLATFORMS};

pub(crate) use audio_settings::outputs_run;
pub use category::SettingsCategory;
pub(super) use delay::slider::{delay_slider, DelayScale, STOPS, THUMB};
pub(crate) use delay::DelaySettingsSaved;
pub(super) use devices_dialog::{AudioDevicesDialog, CloseDevices};
pub(in crate::views) use page::{error_note, note, page_note, row, section_title, settings_panel};
pub(super) use plugins::{asked_text, news_text, state_text as plugin_state_text};

use self::destinations::DestinationsPage;
use self::page::FocusPool;
use self::recording::RecordingPage;
use super::save_order::SaveOrder;
use super::{RoutingModesView, Shell};
use crate::components::{marking, motion, OnChange, RING_ROOM};
use crate::theme::Appearance;
use crate::tokens::{px, radius, spacing};

/// The Settings tab.
#[derive(Debug)]
pub struct SettingsView {
    category: SettingsCategory,
    /// Whether the page shown is above the one before in the rail: it
    /// then comes in from above.
    from_above: bool,
    /// The shell, which owns the appearance settings.
    shell: WeakEntity<Shell>,
    /// Focus of the category rail, a tab stop.
    rail_focus: FocusHandle,
    /// The platform catalog the pages offer.
    catalog: &'static [PlatformInfo],
    /// The Destinations page and its add and edit flow.
    destinations: DestinationsPage,
    /// The Updates page's switch and its observer (ADR-0036).
    updates: updates::UpdatesPage,
    several_tracks: audio_tracks::SeveralTracks,
    /// The Hotkeys page: the shortcut being recorded (ADR-0160).
    hotkeys: hotkeys::HotkeysPage,
    /// The Recording page: the recordings folder.
    recording: RecordingPage,
    /// The Recording page: the recordings of sources (ADR-0465).
    sources: Entity<SourceRecordingsView>,
    /// The Recording page: the file name pattern.
    names: recording_names::NamesSection,
    /// The Recording page: the disk space levels.
    space: recording_space::SpaceSection,
    /// The Output page: the video encoder's settings (ADR-0245).
    encoder: output_encoder::EncoderSection,
    /// The Video page: the canvases (ADR-0130).
    canvases: video::CanvasSection,
    /// The Virtual camera page (ADR-0033).
    camera: virtual_camera::CameraPage,
    /// The Advanced page: the capability report (ADR-0167).
    system: system_report::SystemSection,
    /// The Advanced page: the settings backup (ADR-0159).
    backup: backup::BackupSection,
    /// The Advanced page: what other programs keep here (ADR-0428).
    other_programs: other_programs::OtherProgramsSection,
    /// The Advanced page: the adaptive resource policy (ADR-0266).
    adaptive: adaptive::AdaptiveSection,
    /// The Advanced page: the graphics card and the threads (ADR-0345).
    processing: processing::ProcessingSection,
    /// The Accounts page: the accounts linked to destinations
    /// (ADR-0253).
    accounts: account_links::AccountLinksState,
    /// The Audio page: the applied audio routing, once read.
    audio_summary: status_pages::AudioSummary,
    /// The Audio page: the edit being applied and why the last one was
    /// not.
    audio_edits: audio_settings::AudioEdits,
    /// The Audio page: the channels whose mixes it sets, once read.
    audio_channels: audio_channels::ChannelsSection,
    /// The Audio page: what can be added as a source, once asked.
    audio_inputs: audio_inputs::InputsSection,
    /// The Audio page: the routing in Simple or Advanced mode, made when
    /// the page is first drawn.
    routing_modes: Option<Entity<RoutingModesView>>,
    /// The Audio page: the devices of the inputs and the monitor
    /// (TASK.md 6.10b).
    audio_devices: audio_devices::DeviceSection,
    /// The Automation page, once shown (ADR-0466).
    automation: automation::AutomationPage,
    /// The Instant Delay page (ADR-0225).
    delay: delay::DelayPage,
    /// The Plugins page: the installed plugins, once read (ADR-0233).
    plugins: plugins::PluginsPage,
    /// The Recovery page: the startup scan switch and Scan now
    /// (ADR-0249).
    recovery: recovery_settings::RecoveryPage,
    /// The Recovery page's folder and reserve, and the Privacy page's
    /// crash logs and days (ADR-0344).
    upkeep: upkeep::UpkeepSections,
    /// The General page: the save of the language choice (ADR-0249).
    language_save: language::LanguageSave,
    /// The General page: the saves of the system notifications' switch.
    notice_saves: SaveOrder,
    /// The Privacy page: the saves of each telemetry answer.
    consent_saves: SaveOrder,
    statistics_saves: SaveOrder,
    usage_saves: SaveOrder,
    /// The saves of how much the statistics measure, and the last summary
    /// (ADR-0369).
    level_saves: SaveOrder,
    summary: statistics_choices::Summary,
    /// The General page: whether the system refuses the notifications.
    notice_permission: notice_permission::NoticePermission,
    /// The search field, its results and the mark it leaves (ADR-0208).
    search: search_bar::SearchState,
    /// Focus handles of the page controls.
    focus: FocusPool,
    /// Where to move keyboard focus once the frame is drawn: state changes
    /// that open a field often happen where no window is at hand.
    pending_focus: Option<FocusHandle>,
    /// The control the keyboard moved focus to, which shows a ring, as
    /// with `:focus-visible` in CSS. Updated on every draw.
    visible_focus: Option<FocusHandle>,
    /// The start state of a debug build (`debug_start.rs`).
    #[cfg(debug_assertions)]
    debug: debug_start::DebugStart,
}

impl SettingsView {
    /// A Settings view on its first category that redraws when the
    /// appearance changes. It edits the appearance through `shell`.
    pub fn new(shell: WeakEntity<Shell>, cx: &mut Context<'_, Self>) -> Self {
        cx.observe_global::<Appearance>(|_, cx| cx.notify())
            .detach();
        let view = Self {
            category: SettingsCategory::default(),
            from_above: false,
            shell,
            rail_focus: cx.focus_handle().tab_stop(true),
            catalog: PLATFORMS,
            destinations: DestinationsPage::default(),
            updates: updates::UpdatesPage::default(),
            several_tracks: audio_tracks::SeveralTracks::default(),
            hotkeys: hotkeys::HotkeysPage::default(),
            recording: RecordingPage::default(),
            sources: cx.new(SourceRecordingsView::new),
            names: recording_names::NamesSection::default(),
            space: recording_space::SpaceSection::default(),
            encoder: output_encoder::EncoderSection::default(),
            canvases: video::CanvasSection::default(),
            camera: virtual_camera::CameraPage::default(),
            system: system_report::SystemSection::default(),
            backup: backup::BackupSection::default(),
            other_programs: other_programs::OtherProgramsSection::default(),
            adaptive: adaptive::AdaptiveSection::default(),
            processing: processing::ProcessingSection::default(),
            accounts: account_links::AccountLinksState::default(),
            audio_summary: status_pages::AudioSummary::default(),
            audio_edits: audio_settings::AudioEdits::default(),
            audio_channels: audio_channels::ChannelsSection::default(),
            audio_inputs: audio_inputs::InputsSection::default(),
            routing_modes: None,
            audio_devices: audio_devices::DeviceSection::default(),
            automation: automation::AutomationPage::default(),
            delay: delay::DelayPage::default(),
            plugins: plugins::PluginsPage::default(),
            recovery: recovery_settings::RecoveryPage::default(),
            upkeep: upkeep::UpkeepSections::default(),
            language_save: language::LanguageSave::default(),
            notice_saves: SaveOrder::default(),
            consent_saves: SaveOrder::default(),
            statistics_saves: SaveOrder::default(),
            usage_saves: SaveOrder::default(),
            level_saves: SaveOrder::default(),
            summary: statistics_choices::Summary::default(),
            notice_permission: notice_permission::NoticePermission::default(),
            search: search_bar::SearchState::new(cx),
            focus: FocusPool::default(),
            pending_focus: None,
            visible_focus: None,
            #[cfg(debug_assertions)]
            debug: debug_start::DebugStart::default(),
        };
        #[cfg(debug_assertions)]
        let view = debug_start::started(view, cx);
        view
    }

    /// The category shown.
    pub fn category(&self) -> SettingsCategory {
        self.category
    }

    /// Show the page of `category`. Leaving the Destinations page closes
    /// its form, wiping the key typed into it; selecting Destinations
    /// again keeps the form open. Selecting Recording reads the folder
    /// again, and the canvases and tracks once it was left; selecting Audio
    /// reads the audio routing again, and leaving Virtual camera resets
    /// that page.
    pub fn select(&mut self, category: SettingsCategory, cx: &mut Context<'_, Self>) {
        if self.category == category {
            return;
        }
        // The mark of a search result stays on its page.
        self.search.forget();
        if category != SettingsCategory::Destinations {
            self.destinations.close(cx);
        }
        if category == SettingsCategory::Recording {
            self.read_recording_folder(cx);
        }
        if self.category == SettingsCategory::Recording {
            self.recording.leave();
        }
        if self.category == SettingsCategory::Audio {
            self.audio_devices.stop();
        }
        if category == SettingsCategory::Audio {
            self.read_audio_routing(cx);
            // A channel may have been added since, or a device.
            self.audio_channels.forget();
            self.audio_inputs.forget();
            // The mixer may have changed the routing since.
            if let Some(modes) = &self.routing_modes {
                modes.update(cx, RoutingModesView::reload);
            }
        }
        // The system's notification settings may have changed since.
        if category == SettingsCategory::General {
            self.notice_permission = notice_permission::NoticePermission::default();
        }
        // The graphics cards are listed again each time the page opens.
        self.processing.forget();
        if self.category == SettingsCategory::Hotkeys {
            self.hotkeys.leave();
        }
        if self.category == SettingsCategory::Accounts {
            self.accounts.leave();
        }
        // The installed plugins are read again each time the page opens.
        if category == SettingsCategory::Plugins {
            self.read_plugins(cx);
        }
        if self.category == SettingsCategory::InstantDelay {
            self.delay.leave();
        }
        if self.category == SettingsCategory::Automation {
            self.automation.leave(cx);
        }
        if self.category == SettingsCategory::Recovery {
            self.recovery.leave();
        }
        // The camera page reads its state again each time it is shown.
        if self.category == SettingsCategory::VirtualCamera {
            self.camera.leave();
        }
        self.from_above = category.index() < self.category.index();
        // The disk is read again each time these pages open.
        self.upkeep.forget();
        self.other_programs.forget();
        self.category = category;
        // A page opens at its top.
        self.search.scroll.set_offset(gpui::point(px(0.0), px(0.0)));
        cx.notify();
    }

    /// The tab is being hidden: close any open form and wipe the key
    /// typed into it. The category stays selected.
    pub fn leave(&mut self, cx: &mut Context<'_, Self>) {
        self.destinations.close(cx);
        self.recording.leave();
        self.camera.leave();
        self.hotkeys.leave();
        self.delay.leave();
        self.automation.leave(cx);
        self.recovery.leave();
        self.upkeep.forget();
        self.other_programs.forget();
        self.accounts.leave();
        self.sync_hotkey_capture(None, cx);
        self.search.forget();
        self.audio_inputs.forget();
        // The Marketplace may read the registry's list meanwhile.
        self.plugins.stale = true;
        // The device poll starts again when the page is next drawn.
        self.audio_devices.stop();
        cx.notify();
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let _probe = crate::probe::enter(crate::probe::View::SettingsView);
        if let Some(focus) = self.pending_focus.take() {
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        #[cfg(debug_assertions)]
        debug_start::finish(self, window, cx);
        self.sync_hotkey_capture(Some(&mut *window), cx);
        service_status::ask(cx);
        self.visible_focus = window
            .last_input_was_keyboard()
            .then(|| window.focused(cx))
            .flatten();
        let palette = cx.global::<Appearance>().settings.palette();
        let language = crate::locale::language(cx);
        let this = cx.entity().downgrade();
        let on_select: OnChange<SettingsCategory> = Rc::new(move |category, _window, cx| {
            // The view only goes away with its window; nothing to do then.
            let _ = this.update(cx, |view, cx| view.select(category, cx));
        });
        let target = self.find_target(&palette, language);
        let notice = service_notice::current(self.category, cx).map(SharedString::from);
        let (page, marked) = marking(target, || {
            page::with_notice(notice, || self.render_page(&palette, cx))
        });
        self.reveal_mark(marked, window, cx);
        // The scroller clips, so it reaches out by the room a focus ring
        // takes and pads its content back into place: a control at its
        // edge keeps a whole ring. Its height comes from stretching.
        let scroller = div()
            .id("settings-page")
            .flex_1()
            .min_w_0()
            .m(px(-RING_ROOM))
            .p(px(RING_ROOM))
            .rounded(px(radius::LG))
            // Page headers and notes sit straight on it.
            .bg(palette.window_plate)
            .overflow_y_scroll()
            .track_scroll(&self.search.scroll);
        #[cfg(debug_assertions)]
        let scroller = scroller.children(debug_start::banner(&self.debug, &palette));
        div()
            .size_full()
            .flex()
            .gap(px(spacing::L))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if search_bar::is_find_key(event) {
                    cx.stop_propagation();
                    window.focus(&view.search_focus(cx), cx);
                    return;
                }
                let keystroke = &event.keystroke;
                let modifiers = keystroke.modifiers;
                if keystroke.key != "tab"
                    || modifiers.control
                    || modifiers.alt
                    || modifiers.platform
                {
                    return;
                }
                cx.stop_propagation();
                if modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            }))
            .child(self.left_column(&palette, &on_select, language, window, cx))
            .child(scroller.child(motion::enter_from(
                div().w_full().child(page),
                ("settings-page", self.category.index()),
                self.from_above,
            )))
    }
}

impl SettingsView {
    /// The page of the selected category.
    fn render_page(
        &mut self,
        palette: &crate::theme::Palette,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        match self.category {
            SettingsCategory::Hotkeys => self.render_hotkeys(palette, cx),
            SettingsCategory::Automation => self.render_automation(palette, cx),
            SettingsCategory::Destinations => self.render_destinations(palette, cx),
            SettingsCategory::Accounts => self.render_accounts(palette, cx),
            SettingsCategory::Appearance => self.render_appearance(palette, cx),
            SettingsCategory::Updates => self.render_updates(palette, cx),
            SettingsCategory::Recording => self.render_recording(palette, cx),
            SettingsCategory::VirtualCamera => self.render_virtual_camera(palette, cx),
            SettingsCategory::Audio => self.render_audio(palette, cx),
            SettingsCategory::Video => self.render_video(palette, cx),
            SettingsCategory::InstantDelay => self.render_instant_delay(palette, cx),
            SettingsCategory::Plugins => self.render_plugins(palette, cx),
            SettingsCategory::Recovery => self.render_recovery(palette, cx),
            SettingsCategory::Output => self.render_output(palette, cx),
            category @ (SettingsCategory::General
            | SettingsCategory::Advanced
            | SettingsCategory::Privacy) => self.render_info_page(category, palette, cx),
        }
    }

    /// The search field over the category rail, or over the results of
    /// what is typed in it.
    fn left_column(
        &mut self,
        palette: &crate::theme::Palette,
        on_select: &OnChange<SettingsCategory>,
        language: crate::locale::Language,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let query = self.search_query(cx);
        let field = self.search_field(language, cx);
        let below = if query.is_empty() {
            rail::rail(
                self.category,
                window.viewport_size().height / px(1.0),
                (
                    &self.rail_focus,
                    self.visible_focus.as_ref() == Some(&self.rail_focus),
                ),
                palette,
                on_select,
                language,
            )
            .into_any_element()
        } else {
            self.search_results(&query, language, palette, cx)
                .into_any_element()
        };
        div()
            .flex_none()
            .w(px(rail::WIDTH))
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(field)
            .child(below)
    }
}
