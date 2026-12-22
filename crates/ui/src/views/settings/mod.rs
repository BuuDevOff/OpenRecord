//! Settings tab: configuration, away from the production view (TASK.md
//! 11.7), with the appearance settings on their own page (11.8).
//!
//! [`SettingsView`] is its own GPUI entity so that it can hold its own
//! state (selected category, forms) without touching the shell. It reads
//! the appearance and the services from GPUI globals, and edits the
//! appearance through the shell, which owns it.
//!
//! A rail of [`SettingsCategory`] entries runs down the left; the page of
//! the selected category fills the rest and scrolls on its own. Other
//! views open a category with [`SettingsView::select`].
//! [`SettingsView::leave`] closes an open form and wipes the key typed
//! into it; the shell calls it when it hides the tab. Tab and Shift+Tab
//! move between the controls of the tab once focus is inside it.

mod accounts;
mod appearance;
mod audio_devices;
mod audio_settings;
mod category;
#[cfg(debug_assertions)]
mod debug_start;
mod destinations;
mod hotkeys;
mod info_pages;
mod language;
#[cfg(test)]
mod language_tests;
mod page;
mod rail;
mod recording;
mod recording_names;
mod recording_space;
mod service_notice;
mod status_pages;
mod system_report;
#[cfg(any(test, debug_assertions))]
mod test_catalog;
mod updates;
#[cfg(test)]
mod updates_tests;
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

pub use category::SettingsCategory;

use self::destinations::DestinationsPage;
use self::page::FocusPool;
use self::recording::RecordingPage;
use super::{RoutingModesView, Shell};
use crate::components::{motion, OnChange, RING_ROOM};
use crate::theme::Appearance;
use crate::tokens::{px, spacing};

/// The Settings tab.
#[derive(Debug)]
pub struct SettingsView {
    category: SettingsCategory,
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
    /// The Hotkeys page: the shortcut being recorded (ADR-0160).
    hotkeys: hotkeys::HotkeysPage,
    /// The Recording page: the recordings folder.
    recording: RecordingPage,
    /// The Recording page: the file name pattern.
    names: recording_names::NamesSection,
    /// The Recording page: the disk space levels.
    space: recording_space::SpaceSection,
    /// The Video page: the canvases (ADR-0130).
    canvases: video::CanvasSection,
    /// The Virtual camera page (ADR-0033).
    camera: virtual_camera::CameraPage,
    /// The Advanced page: the capability report (ADR-0167).
    system: system_report::SystemSection,
    /// The Audio page: the applied audio routing, once read.
    audio_summary: status_pages::AudioSummary,
    /// The Audio page: the edit being applied and why the last one was
    /// not.
    audio_edits: audio_settings::AudioEdits,
    /// The Audio page: the routing in Simple or Advanced mode, made when
    /// the page is first drawn.
    routing_modes: Option<Entity<RoutingModesView>>,
    /// The Audio page: the devices of the inputs and the monitor
    /// (TASK.md 6.10b).
    audio_devices: audio_devices::DeviceSection,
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
            shell,
            rail_focus: cx.focus_handle().tab_stop(true),
            catalog: PLATFORMS,
            destinations: DestinationsPage::default(),
            updates: updates::UpdatesPage::default(),
            hotkeys: hotkeys::HotkeysPage::default(),
            recording: RecordingPage::default(),
            names: recording_names::NamesSection::default(),
            space: recording_space::SpaceSection::default(),
            canvases: video::CanvasSection::default(),
            camera: virtual_camera::CameraPage::default(),
            system: system_report::SystemSection::default(),
            audio_summary: status_pages::AudioSummary::default(),
            audio_edits: audio_settings::AudioEdits::default(),
            routing_modes: None,
            audio_devices: audio_devices::DeviceSection::default(),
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
    /// again, selecting Audio reads the audio routing again, and leaving
    /// Virtual camera resets that page.
    pub fn select(&mut self, category: SettingsCategory, cx: &mut Context<'_, Self>) {
        if self.category == category {
            return;
        }
        if category != SettingsCategory::Destinations {
            self.destinations.close(cx);
        }
        if category == SettingsCategory::Recording {
            self.read_recording_folder(cx);
        }
        if self.category == SettingsCategory::Audio {
            self.audio_devices.stop();
        }
        if category == SettingsCategory::Audio {
            self.read_audio_routing(cx);
            // The mixer may have changed the routing since.
            if let Some(modes) = &self.routing_modes {
                modes.update(cx, RoutingModesView::reload);
            }
        }
        if self.category == SettingsCategory::Hotkeys {
            self.hotkeys.leave();
        }
        // The camera page reads its state again each time it is shown.
        if self.category == SettingsCategory::VirtualCamera {
            self.camera.leave();
        }
        self.category = category;
        cx.notify();
    }

    /// The tab is being hidden: close any open form and wipe the key
    /// typed into it. The category stays selected.
    pub fn leave(&mut self, cx: &mut Context<'_, Self>) {
        self.destinations.close(cx);
        self.camera.leave();
        self.hotkeys.leave();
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
        self.visible_focus = window
            .last_input_was_keyboard()
            .then(|| window.focused(cx))
            .flatten();
        let palette = cx.global::<Appearance>().settings.palette();
        let this = cx.entity().downgrade();
        let on_select: OnChange<SettingsCategory> = Rc::new(move |category, _window, cx| {
            // The view only goes away with its window; nothing to do then.
            let _ = this.update(cx, |view, cx| view.select(category, cx));
        });
        let notice = service_notice::current(self.category, cx).map(SharedString::from);
        let page = page::with_notice(notice, || self.render_page(&palette, cx));
        // The scroller clips, so it reaches out by the room a focus ring
        // takes and pads its content back into place: a control at its
        // edge keeps a whole ring. Its height comes from stretching.
        let scroller = div()
            .id("settings-page")
            .flex_1()
            .min_w_0()
            .m(px(-RING_ROOM))
            .p(px(RING_ROOM))
            .overflow_y_scroll();
        #[cfg(debug_assertions)]
        let scroller = scroller.children(debug_start::banner(&self.debug, &palette));
        div()
            .size_full()
            .flex()
            .gap(px(spacing::L))
            .on_key_down(|event: &KeyDownEvent, window, cx| {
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
            })
            .child(rail::rail(
                self.category,
                &self.rail_focus,
                self.visible_focus.as_ref() == Some(&self.rail_focus),
                &palette,
                &on_select,
                crate::locale::language(cx),
            ))
            .child(scroller.child(motion::enter(
                div().w_full().child(page),
                ("settings-page", self.category.index()),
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
            SettingsCategory::Destinations => self.render_destinations(palette, cx),
            SettingsCategory::Accounts => self.render_accounts(palette, cx),
            SettingsCategory::Appearance => self.render_appearance(palette, cx),
            SettingsCategory::Updates => self.render_updates(palette, cx),
            SettingsCategory::Recording => self.render_recording(palette, cx),
            SettingsCategory::VirtualCamera => self.render_virtual_camera(palette, cx),
            SettingsCategory::Audio => self.render_audio(palette, cx),
            SettingsCategory::Video => self.render_video(palette, cx),
            category @ (SettingsCategory::Output | SettingsCategory::Recovery) => {
                status_pages::render_status_page(category, palette, cx)
                    .unwrap_or_else(|| div().into_any_element())
            }
            category @ (SettingsCategory::General
            | SettingsCategory::Advanced
            | SettingsCategory::Privacy) => self.render_info_page(category, palette, cx),
        }
    }
}
