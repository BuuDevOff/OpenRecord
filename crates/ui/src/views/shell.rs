//! Root view: the title bar with the tabs, and the active tab.

use std::fmt;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    div, prelude::*, AnyElement, App, BoxShadow, Context, Div, Entity, FocusHandle, Hsla, Image,
    ImageFormat, Render, SharedString, StyleRefinement, Task, WeakEntity, Window,
    WindowBackgroundAppearance,
};

use openrecord_application::ports::window_backdrop::CORNER_RADIUS;

use super::import_report::{ImportReportEvent, ImportReportView};
use super::input_sign::{sign, InputSign};
use super::kept::{follows, Kept};
use super::leave_question::LeaveQuestion;
use super::library::LibraryTab;
use super::marketplace::{MarketplaceEvent, MarketplaceView};
use super::production::ProductionEvent;
use super::recovery::RecoveryView;
use super::screen_reader;
use super::settings::SettingsCategory;
use super::title_bar::{title_bar, with_system_areas};
use super::update::{UpdateHandle, UpdateView};
use super::update_question::UpdateQuestion;
use super::welcome::{Welcome, WelcomeClosed};
use super::{ProductionView, SettingsView};
use crate::backdrop;
use crate::components::{motion, tab_bar, OnChange};
use crate::locale::{self, fill, text, Key, Language, Reason};
use crate::native::background;
use crate::native::notifications::{centre_button, on_shortcut, Notifications};
use crate::services::UiServices;
use crate::theme::{Appearance, Contrast, Palette, ThemeSettings, Transparency};
use crate::tokens::{font_size, px, radius, spacing};

pub(super) const LOGO_PNG: &[u8] = include_bytes!("../../assets/logo-96.png");

/// How long the settings must stay unchanged before they are saved, so
/// that dragging a slider writes the file once, not at every step.
const SAVE_DELAY: Duration = Duration::from_millis(400);

/// Top-level tabs (TASK.md 11.1). The appearance settings, once a tab of
/// their own, are a page of Settings (owner request, 2026-12-13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tab {
    /// The production workspace.
    Production,
    /// What Open Record made: recordings, replays and screenshots.
    Library,
    /// Configuration, appearance included.
    Settings,
    /// Plugins.
    Marketplace,
}

impl Tab {
    /// Every tab, in display order.
    pub const ALL: [Self; 4] = [
        Self::Production,
        Self::Library,
        Self::Settings,
        Self::Marketplace,
    ];

    /// User-facing name, in English.
    #[must_use]
    pub fn label(self) -> &'static str {
        self.label_in(Language::English)
    }

    /// User-facing name, in `language`.
    pub(crate) fn label_in(self, language: Language) -> &'static str {
        let key = match self {
            Self::Production => Key::ShellTabProduction,
            Self::Library => Key::ShellTabLibrary,
            Self::Settings => Key::ShellTabSettings,
            Self::Marketplace => Key::ShellTabMarketplace,
        };
        text(key, language)
    }

    /// The labels of [`Tab::ALL`] in `language`, for the tab bar: no
    /// allocation.
    fn labels(language: Language) -> [SharedString; 4] {
        Self::ALL.map(|tab| SharedString::new_static(tab.label_in(language)))
    }

    /// Position in [`Tab::ALL`].
    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|tab| *tab == self)
            .unwrap_or_default()
    }
}

/// The name a screen reader gives the tab bar.
const TABS_NAME: Key = Key::ShellTabs;

/// Why the appearance settings could not be read or saved.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PreferencesError {
    /// What the composition root reported, as it wrote it.
    Reported(String),
    /// Saving failed: the store's cause, said in the language of the page
    /// that shows it.
    NotSaved(String),
}

/// The application shell. Owns the appearance settings and the active tab.
pub struct Shell {
    settings: ThemeSettings,
    tab: Tab,
    /// The tab bar's place in the Tab order.
    tabs_focus: FocusHandle,
    logo: Arc<Image>,
    production: Entity<ProductionView>,
    library: Entity<LibraryTab>,
    settings_view: Entity<SettingsView>,
    /// The first steps, in place of the tabs while they are open
    /// (ADR-0373).
    welcome: Entity<Welcome>,
    /// Whether the compositor rounds the window (ADR-0374).
    rounded: bool,
    marketplace: Entity<MarketplaceView>,
    /// The notice of earlier recordings that need attention, above every
    /// tab (ADR-0025).
    recovery: Entity<RecoveryView>,
    /// The notice of a newer version, above every tab (ADR-0036).
    update: Entity<UpdateView>,
    /// The question it asks at the start, over every tab (ADR-0363).
    update_question: Entity<UpdateQuestion>,
    /// The report of an import, over every tab (ADR-0457).
    import_report: Entity<ImportReportView>,
    /// The question before it closes on air, over every tab (ADR-0489).
    leave_question: Entity<LeaveQuestion>,
    /// Changes made to the settings, counted.
    edits: u64,
    /// The count of changes last saved.
    saved_edits: u64,
    /// The delayed save of the latest change; a new change replaces it.
    save_task: Option<Task<()>>,
    /// Why the settings could not be read or saved, for the Appearance page.
    preferences_error: Option<PreferencesError>,
    /// Whether the compositor animates the window's size changes, as it
    /// last took it (ADR-0032).
    resize_animation: Option<bool>,
    /// The content settling after a maximize or a restore.
    settle: motion::ResizeSettle,
    /// The window's size, place and maximized state, saved for the next
    /// start (ADR-0206).
    placement: placement::Keeper,
    /// The toasts and the notification centre (ADR-0206).
    notifications: Entity<Notifications>,
    /// The sign that a plugin sees the inputs (ADR-0461).
    inputs: Entity<InputSign>,
    /// The bar over the tabs, kept between preview frames.
    title_bar: Entity<Kept<Self>>,
}

impl fmt::Debug for Shell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Shell")
            .field("settings", &self.settings)
            .field("tab", &self.tab)
            .finish_non_exhaustive()
    }
}

impl Shell {
    /// A change made just before closing is saved then rather than lost
    /// with its delayed save. Closing the last window drops the shell
    /// before GPUI runs its quit handlers (Windows and Linux), so the
    /// release is the hook that always sees it; the quit handler covers
    /// an explicit quit while the window is still open.
    fn save_on_leaving(cx: &mut Context<'_, Self>) {
        cx.on_release(|shell, cx| {
            shell.save_pending_now(cx);
            shell.placement.save_now(cx);
        })
        .detach();
        cx.on_app_quit(|shell, cx| {
            shell.save_pending_now(cx);
            shell.placement.save_now(cx);
            async {}
        })
        .detach();
    }

    /// A shell showing the Production tab with `settings`, in `window`,
    /// in the contrast and transparency the system asks for (ADR-0157).
    pub fn new(settings: ThemeSettings, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let settings = as_the_system_asks(settings, cx);
        cx.set_global(Appearance { settings });
        // The language: the system's, read once through the services.
        crate::locale::init(cx);
        let resize_animation = backdrop::sync(
            backdrop::native_window(window),
            &*backdrop::port(cx),
            None,
            backdrop::animate_resizes(settings),
        );
        // Before the stage, whose header has the projector menu (ADR-0334).
        super::projector::control::install(window, cx);
        let production = cx.new(ProductionView::new);
        super::projector::control::share_shortcuts(&production, cx);
        // The display settings (ADR-0161): the interface scale, the motion
        // and the preview detail. Without saved ones, the motion an older
        // build kept with the layout.
        let motion = production.read(cx).motion();
        display_settings::init(motion, cx);
        // Tab reaches the tab bar from the Production tab and stays there.
        let tabs_focus = cx.focus_handle().tab_stop(true);
        production.update(cx, |production, _| {
            production.keep_focus_on(tabs_focus.clone());
        });
        cx.subscribe(&production, |shell, _, event, cx| {
            shell.asked_by_production(*event, cx);
        })
        .detach();
        // Debug builds only: `OPENRECORD_UI_START=settings/...` opens the
        // Settings tab at start, for captures (`settings/debug_start.rs`).
        let tab = if cfg!(debug_assertions)
            && std::env::var("OPENRECORD_UI_START").is_ok_and(|v| v.starts_with("settings"))
        {
            Tab::Settings
        } else {
            Tab::Production
        };
        Self::save_on_leaving(cx);
        // Where the window is, noted at each move and size change and saved
        // once it rests (ADR-0206).
        cx.observe_window_bounds(window, |shell, window, cx| {
            shell
                .placement
                .note(window, |shell: &mut Self| &mut shell.placement, cx);
        })
        .detach();
        follow_system_settings(window, cx);
        // Before the Settings view, whose Updates page reads it.
        let update = cx.new(UpdateView::new);
        cx.set_global(UpdateHandle(update.clone()));
        // What code off the UI thread posts, and the channels that drop,
        // as the composition root wired them (ADR-0206).
        let notifications = cx.new(Notifications::from_services);
        // What brings this window forward: another start (ADR-0314), and
        // the icon it hides behind (ADR-0391).
        let leave_question = cx.new(LeaveQuestion::new);
        background::watch(&production, &leave_question, window, cx);
        // The adaptive policy's preview cap and steps (ADR-0266).
        crate::adaptive::follow(cx);
        // A software encoder that does not keep up (ADR-0349).
        crate::keep_up::follow(cx);
        // Background events are told to the system too while the window
        // is not in front (ADR-0247).
        notifications.update(cx, |notifications, cx| {
            notifications.follow_window(window, cx);
        });
        // Production does not take the focus back from their buttons.
        let inputs = cx.new(InputSign::new);
        let stops = notifications.read(cx).focus_stops();
        let stops: Vec<_> = stops.chain([inputs.read(cx).focus_stop()]).collect();
        production.update(cx, |production, _| {
            for stop in stops {
                production.keep_focus_on(stop);
            }
        });
        let recovery = cx.new(RecoveryView::new);
        let update_question = cx.new(|cx| UpdateQuestion::new(update.clone(), cx));
        let shell = cx.weak_entity();
        let settings_view = cx.new(|cx| SettingsView::new(shell.clone(), cx));
        let welcome = first_steps(&settings_view, window, cx);
        let import_report = import_report(window, cx);
        leave_focus_in_notices(
            &production,
            &recovery,
            &update,
            &update_question,
            &import_report,
            (&welcome, &leave_question),
            cx,
        );
        let rounded = backdrop::native_window(window)
            .is_some_and(|window| backdrop::port(cx).round_corners(window));
        Self {
            title_bar: Self::kept_title_bar(&welcome, &notifications, &inputs, cx),
            placement: placement::Keeper::new(cx),
            notifications,
            inputs,
            production,
            library: cx.new(|cx| LibraryTab::new(window, cx)),
            marketplace: marketplace_tab(cx),
            update,
            update_question,
            import_report,
            leave_question,
            settings_view,
            welcome,
            rounded,
            recovery,
            settings,
            tab,
            tabs_focus,
            logo: Arc::new(Image::from_bytes(ImageFormat::Png, LOGO_PNG.to_vec())),
            edits: 0,
            saved_edits: 0,
            save_task: None,
            preferences_error: None,
            resize_animation,
            settle: motion::ResizeSettle::default(),
        }
    }

    /// [`Self::title_bar`] as a view of its own, which also reads the
    /// first steps and the notifications.
    fn kept_title_bar(
        welcome: &Entity<Welcome>,
        notifications: &Entity<Notifications>,
        inputs: &Entity<InputSign>,
        cx: &mut Context<'_, Self>,
    ) -> Entity<Kept<Self>> {
        let bar = Kept::new(Self::title_bar, cx);
        follows(&bar, welcome, cx);
        follows(&bar, notifications, cx);
        follows(&bar, inputs, cx);
        bar
    }

    /// Where the main window opens (ADR-0206): the bounds and the display
    /// of the placement saved at the last run, fitted to the displays
    /// there are now, at least `min_width` by `min_height` where there is
    /// room. `None` when nothing was saved or there is no display: the
    /// window then opens where it opens by default. Pass the display
    /// with the bounds in the window's options.
    pub fn restored_window(
        min_width: f32,
        min_height: f32,
        cx: &App,
    ) -> Option<(gpui::WindowBounds, gpui::DisplayId)> {
        placement::restored_window(min_width, min_height, cx)
    }

    /// Show what the Production tab, or one of its panels in a window of
    /// its own, asks for.
    fn asked_by_production(&mut self, event: ProductionEvent, cx: &mut Context<'_, Self>) {
        let category = match event {
            ProductionEvent::OpenDestinationSettings => SettingsCategory::Destinations,
            ProductionEvent::OpenRecordingSettings => SettingsCategory::Recording,
            ProductionEvent::RecordingChoicesChanged => {
                return self
                    .settings_view
                    .update(cx, SettingsView::recording_choices_changed);
            }
            ProductionEvent::ShowProduction => return self.select_tab(Tab::Production, cx),
        };
        self.settings_view.update(cx, |settings, cx| {
            settings.select(category, cx);
        });
        self.select_tab(Tab::Settings, cx);
    }

    /// The first steps.
    #[cfg(test)]
    pub(super) fn welcome(&self) -> &Entity<Welcome> {
        &self.welcome
    }

    /// The Production tab.
    #[cfg(test)]
    pub(super) fn production(&self) -> &Entity<ProductionView> {
        &self.production
    }

    /// Current appearance settings.
    pub fn settings(&self) -> &ThemeSettings {
        &self.settings
    }

    /// Why the appearance settings could not be read or saved, if they
    /// could not, in `language`.
    pub(super) fn preferences_error(&self, language: Language) -> Option<String> {
        self.preferences_error.as_ref().map(|error| match error {
            PreferencesError::Reported(message) => Reason::from(message.clone()).said_in(language),
            PreferencesError::NotSaved(cause) => {
                fill(Key::ShellAppearanceNotSaved, language, &[("error", cause)])
            }
        })
    }

    /// Show `message` on the Appearance page until the next successful save.
    pub(crate) fn report_preferences_error(&mut self, message: String) {
        self.preferences_error = Some(PreferencesError::Reported(message));
    }

    /// Save on this thread a change whose delayed save has not finished, as
    /// the shell closes. A failure has nowhere left to be shown.
    fn save_pending_now(&mut self, cx: &App) {
        if self.saved_edits == self.edits {
            return;
        }
        self.save_task = None;
        if let Some(services) = cx.try_global::<UiServices>() {
            let _ = services
                .preferences
                .save_appearance(self.settings.to_preferences());
        }
        self.saved_edits = self.edits;
    }

    /// Save the settings once they stay unchanged for [`SAVE_DELAY`], on a
    /// background thread: the store syncs the disk.
    fn schedule_save(&mut self, cx: &mut Context<'_, Self>) {
        let Some(store) = cx
            .try_global::<UiServices>()
            .map(|services| Arc::clone(&services.preferences))
        else {
            return;
        };
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            let Ok((edit, appearance)) = this.update(cx, |shell, _| {
                (shell.edits, shell.settings.to_preferences())
            }) else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move { store.save_appearance(appearance) })
                .await;
            let _ = this.update(cx, |shell, cx| {
                match result {
                    Ok(()) => {
                        shell.saved_edits = shell.saved_edits.max(edit);
                        shell.preferences_error = None;
                    }
                    Err(error) => {
                        shell.preferences_error =
                            Some(PreferencesError::NotSaved(error.to_string()));
                    }
                }
                cx.notify();
            });
        }));
    }

    /// How much the interface moves, as Production keeps it with the
    /// layout. The display settings decide it now ([`display_settings`]);
    /// the layout keeps an override for builds before them.
    #[cfg(test)]
    pub(super) fn motion(&self, cx: &App) -> openrecord_application::ports::workspace::Motion {
        self.production.read(cx).motion()
    }

    /// Set how much the interface moves.
    pub(super) fn set_motion(
        &mut self,
        motion: openrecord_application::ports::workspace::Motion,
        cx: &mut Context<'_, Self>,
    ) {
        self.production
            .update(cx, |production, cx| production.set_motion(motion, cx));
        cx.notify();
    }

    /// Arrange the Production tab as `layout` (a preset of Settings).
    pub(super) fn apply_layout(
        &mut self,
        layout: openrecord_application::ports::workspace::WorkspaceLayout,
        cx: &mut Context<'_, Self>,
    ) {
        self.production
            .update(cx, |production, cx| production.apply_layout(layout, cx));
    }

    /// Show the first steps again (ADR-0373).
    pub(super) fn show_welcome(&mut self, cx: &mut Context<'_, Self>) {
        if self.tab == Tab::Production {
            self.production.update(cx, ProductionView::hide);
        }
        self.welcome.update(cx, Welcome::open);
        cx.notify();
    }

    /// Leave the first steps for the Settings tab, if they are open.
    pub(super) fn welcome_to_settings(&mut self, cx: &mut Context<'_, Self>) {
        if self.welcome.read(cx).is_open(cx) {
            self.welcome.update(cx, Welcome::close);
            self.select_tab(Tab::Settings, cx);
        }
    }

    fn select_tab(&mut self, tab: Tab, cx: &mut Context<'_, Self>) {
        if self.tab == Tab::Settings && tab != Tab::Settings {
            // Closes an open destination form and wipes a typed stream key.
            self.settings_view.update(cx, SettingsView::leave);
        }
        if self.tab == Tab::Production && tab != Tab::Production {
            self.production.update(cx, ProductionView::hide);
        }
        if self.tab == Tab::Library && tab != Tab::Library {
            self.library.update(cx, LibraryTab::leave);
        }
        if self.tab == Tab::Marketplace && tab != Tab::Marketplace {
            self.marketplace.update(cx, MarketplaceView::leave);
        }
        if tab == Tab::Library && self.tab != Tab::Library {
            self.library.update(cx, LibraryTab::shown);
        }
        if tab == Tab::Marketplace {
            // Reads what is in memory; connects to nothing.
            self.marketplace.update(cx, MarketplaceView::shown);
        }
        self.tab = tab;
        cx.notify();
    }

    /// Take the system's contrast and transparency again, and redraw in
    /// them if they changed. Not an edit of the user's: nothing is saved.
    fn follow_system_surfaces(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let followed = as_the_system_asks(self.settings, cx);
        if followed == self.settings {
            return;
        }
        let before = self.settings.background_appearance();
        self.settings = followed;
        self.show_settings(before, window, cx);
    }

    /// Apply `change` to the settings and update the live window: the
    /// backdrop changes immediately, colors on the next frame.
    pub(super) fn update_settings(
        &mut self,
        change: impl FnOnce(&mut ThemeSettings),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let before = self.settings.background_appearance();
        let previous = self.settings;
        change(&mut self.settings);
        if self.settings != previous {
            self.edits += 1;
            self.schedule_save(cx);
        }
        self.show_settings(before, window, cx);
    }

    /// Draw the window in the current settings: the colours through the
    /// global, and the backdrop when it is no longer `before`.
    fn show_settings(
        &mut self,
        before: WindowBackgroundAppearance,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.set_global(Appearance {
            settings: self.settings,
        });
        let after = self.settings.background_appearance();
        if before != after {
            // GPUI 0.3 on Windows applies Mica through the DWM system
            // backdrop but leaves the accent policy that `Blurred` and
            // `Transparent` install, which keeps the acrylic on top. `Opaque`
            // clears that accent, so pass through it first.
            if matches!(
                after,
                WindowBackgroundAppearance::MicaBackdrop
                    | WindowBackgroundAppearance::MicaAltBackdrop
            ) {
                window.set_background_appearance(WindowBackgroundAppearance::Opaque);
            }
            window.set_background_appearance(after);
        }
        self.resize_animation = backdrop::sync(
            backdrop::native_window(window),
            &*backdrop::port(cx),
            self.resize_animation,
            backdrop::animate_resizes(self.settings),
        );
        cx.notify();
    }

    /// A component callback that applies `apply` to the settings of the
    /// shell `this`.
    pub(super) fn settings_callback<T: 'static>(
        this: WeakEntity<Self>,
        apply: impl Fn(&mut ThemeSettings, T) + 'static,
    ) -> OnChange<T> {
        let apply = Rc::new(apply);
        Rc::new(move |value: T, window: &mut Window, cx: &mut App| {
            let apply = Rc::clone(&apply);
            // The shell only goes away with its window; nothing to do then.
            let _ = this.update(cx, |shell, cx| {
                shell.update_settings(|settings| apply(settings, value), window, cx);
            });
        })
    }
}

#[cfg(test)]
mod appearance_tests;
#[cfg(test)]
mod background_tests;
#[cfg(test)]
mod display_tests;
#[cfg(test)]
mod import_report_tests;
#[cfg(test)]
mod kept_tests;
#[cfg(test)]
mod keyboard_tests;
#[cfg(test)]
mod marketplace_tests;
pub(crate) mod placement;
#[cfg(test)]
mod placement_tests;
#[cfg(test)]
mod registry_tests;
#[cfg(test)]
mod second_start_tests;
#[cfg(test)]
mod ui_scale_tests;

pub(super) mod display_settings;

impl Shell {
    /// What is drawn over the tab: the toasts and the open notification
    /// centre (ADR-0206), then the report of an import (ADR-0457), the
    /// question of an update (ADR-0363) and the one before it closes on air
    /// (ADR-0489).
    fn over_the_tab(&self) -> [gpui::AnyElement; 4] {
        [
            self.notifications.clone().into_any_element(),
            self.import_report.clone().into_any_element(),
            self.update_question.clone().into_any_element(),
            self.leave_question.clone().into_any_element(),
        ]
    }

    /// The scale and the opacity the surface is drawn at now: whole, but
    /// while it settles after a maximize or a restore.
    fn settled(&mut self, window: &Window, cx: &App) -> (f32, f32) {
        let large = window.is_maximized() || window.is_fullscreen();
        // Nothing settles where the compositor animates the change itself:
        // on Windows while the backdrop is opaque or clear.
        let hold = cx.reduce_motion() || self.resize_animation == Some(true);
        let settle = self.settle.note(large, Instant::now(), hold);
        if settle.is_some() {
            window.request_animation_frame();
        }
        settle.unwrap_or((1.0, 1.0))
    }

    /// The bar over the tabs' content, drawn again when the shell, the first
    /// steps or the notifications change and not with each preview frame.
    fn title_bar(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> AnyElement {
        let palette = self.settings.palette();
        let first_steps = self.welcome.read(cx).is_open(cx);
        let this = cx.entity().downgrade();
        let on_tab: OnChange<usize> = Rc::new(move |index, _window, cx| {
            let _ = this.update(cx, |shell, cx| shell.select_tab(Tab::ALL[index], cx));
        });
        let language = locale::language(cx);
        let tabs = tab_bar(
            &Tab::labels(language),
            self.tab.index(),
            &self.tabs_focus,
            &palette,
            &on_tab,
            window,
            cx,
        )
        // What a screen reader says before the tab: the tab list's name.
        .aria_label(text(TABS_NAME, language));
        let tools = div()
            .flex()
            .items_center()
            .gap(px(spacing::S))
            .children(sign(&self.inputs, &palette, window, cx))
            .child(centre_button(&self.notifications, &palette, window, cx));
        // The first steps are in their place.
        let tabs = (!first_steps).then_some(tabs);
        title_bar(
            &self.logo,
            div().children(tabs),
            tools,
            &palette,
            window,
            cx,
        )
        .into_any_element()
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        // Before any size is drawn: the interface scale this window has
        // room for (ADR-0161).
        display_settings::fit(window.viewport_size(), cx);
        let _probe = crate::probe::enter(crate::probe::View::Shell);
        let palette = self.settings.palette();
        let first_steps = self.welcome.read(cx).is_open(cx);
        let content = match self.tab {
            _ if first_steps => self.welcome.clone().into_any_element(),
            Tab::Production => self.production.clone().into_any_element(),
            Tab::Library => self.library.clone().into_any_element(),
            Tab::Settings => self.settings_view.clone().into_any_element(),
            // Its title and its categories sit straight on it.
            Tab::Marketplace => div()
                .size_full()
                .rounded(px(radius::LG))
                .bg(palette.window_plate)
                .child(self.marketplace.clone())
                .into_any_element(),
        };
        let (scale, opacity) = self.settled(window, cx);
        let viewport = window.viewport_size();

        let surface = div()
            .relative()
            .overflow_hidden()
            .size_full()
            .flex()
            .flex_col()
            .bg(palette.window)
            .when(
                self.rounded && !window.is_maximized() && !window.is_fullscreen(),
                |surface| surface.rounded(px(CORNER_RADIUS)),
            )
            .border_1()
            .border_color(palette.edge)
            .text_color(palette.text)
            .text_size(px(font_size::BODY))
            .children(lights(&palette))
            .child(with_system_areas(screen_reader::cached(
                self.title_bar.clone(),
                StyleRefinement::default()
                    .w_full()
                    .h(px(super::title_bar::HEIGHT))
                    .flex_none(),
                window.is_a11y_active(),
            )))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .px(px(spacing::L))
                    .pb(px(spacing::L))
                    .pt(px(spacing::S))
                    // Docked above the tab, so it never covers the preview.
                    .child(super::safe_mode::above(self.recovery.clone(), &palette, cx))
                    .child(self.update.clone())
                    // A tab fades in as it rises into place when picked.
                    .child(motion::enter(
                        div()
                            .w_full()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .child(content),
                        ("tab-content", if first_steps { Tab::ALL.len() } else { self.tab.index() }),
                    ))
                    .children(self.over_the_tab()),
            );
        // The surface settles, scaled up into place, after a maximize or a
        // restore. The wrapper stays when settled, so the tree never changes.
        // Around a blurred surface the margin is the bare glass; around an
        // opaque one it takes the window's colour, as the system would
        // otherwise show the desktop through pixels the app does not paint.
        let margin = (self.settings.background_appearance() == WindowBackgroundAppearance::Opaque)
            .then_some(palette.window);
        let notifications = self.notifications.clone();
        div()
            .size_full()
            // Ctrl+Shift+N (Cmd+Shift+N on macOS) opens and closes the
            // notification centre from anywhere in the window (ADR-0206).
            .on_key_down(move |event, window, cx| {
                if on_shortcut(&notifications, event, window, cx) {
                    cx.stop_propagation();
                }
            })
            .when_some(margin, Styled::bg)
            .px(viewport.width * ((1.0 - scale) / 2.0))
            .py(viewport.height * ((1.0 - scale) / 2.0))
            .child(surface.opacity(opacity))
    }
}

/// Let the notices above the tab keep the focus that `production` would
/// otherwise take back: every control of theirs is a Tab stop (ADR-0031).
fn leave_focus_in_notices(
    production: &Entity<ProductionView>,
    recovery: &Entity<RecoveryView>,
    update: &Entity<UpdateView>,
    question: &Entity<UpdateQuestion>,
    report: &Entity<ImportReportView>,
    (welcome, leave): (&Entity<Welcome>, &Entity<LeaveQuestion>),
    cx: &mut App,
) {
    let (recovery, update, question) = (recovery.clone(), update.clone(), question.clone());
    let (report, welcome, leave) = (report.clone(), welcome.clone(), leave.clone());
    production.update(cx, |production, _| {
        production.leave_focus_while(move |window, cx| {
            recovery.read(cx).holds_focus(window)
                || update.read(cx).holds_focus(window)
                || question.read(cx).holds_focus(window, cx)
                || report.read(cx).holds_focus(window, cx)
                || welcome.read(cx).holds_focus(window, cx)
                || leave.read(cx).holds_focus(window, cx)
        });
    });
}

/// Two coloured lights behind the glass, under every panel. They are static,
/// so they cost nothing between frames.
fn lights(palette: &Palette) -> [impl IntoElement; 2] {
    let [violet, indigo] = palette.lights;
    [
        light(violet, 640.0, 420.0, 200.0)
            .top(px(-180.0))
            .left(px(-160.0)),
        light(indigo, 720.0, 440.0, 220.0)
            .bottom(px(-220.0))
            .right(px(-180.0)),
    ]
}

/// Follow the system's contrast, transparency and motion.
fn follow_system_settings(window: &mut Window, cx: &mut Context<'_, Shell>) {
    // A contrast theme is turned on, and the transparency effects off,
    // in the system's settings, away from this window: read them again
    // when the window comes back to the front, and when the system
    // tells the window its appearance changed.
    cx.observe_window_activation(window, |shell, window, cx| {
        shell.follow_system_surfaces(window, cx);
    })
    .detach();
    cx.observe_window_appearance(window, |shell, window, cx| {
        shell.follow_system_surfaces(window, cx);
    })
    .detach();
    // The system's animation setting is changed away from this window
    // too: the System motion reads it again when the window comes back.
    cx.observe_window_activation(window, |_, _, cx| display_settings::follow_system(cx))
        .detach();
}

/// The first steps (ADR-0373).
fn first_steps(
    settings: &Entity<SettingsView>,
    window: &Window,
    cx: &mut Context<'_, Shell>,
) -> Entity<Welcome> {
    let shell = cx.weak_entity();
    let welcome = cx.new(|cx| Welcome::new(shell, settings.clone(), cx));
    cx.subscribe_in(
        &welcome,
        window,
        |shell, _, _: &WelcomeClosed, window, cx| {
            window.focus(&shell.tabs_focus, cx);
            cx.notify();
        },
    )
    .detach();
    welcome
}

/// The report of an import, whose button opens the page of a plugin in the
/// Marketplace (ADR-0457): it is reviewed there before it is installed.
fn import_report(window: &Window, cx: &mut Context<'_, Shell>) -> Entity<ImportReportView> {
    let report = ImportReportView::install(cx);
    cx.subscribe_in(&report, window, |shell, _, event, window, cx| {
        let ImportReportEvent::OpenPlugin(plugin) = event;
        shell.select_tab(Tab::Marketplace, cx);
        shell.marketplace.update(cx, |marketplace, cx| {
            marketplace.open(plugin.clone(), cx);
        });
        // What had the focus is in the tab that was left.
        window.focus(&shell.tabs_focus, cx);
    })
    .detach();
    report
}

/// The Marketplace tab, whose button opens Settings > Plugins (ADR-0290).
fn marketplace_tab(cx: &mut Context<'_, Shell>) -> Entity<MarketplaceView> {
    let marketplace = cx.new(MarketplaceView::new);
    cx.subscribe(&marketplace, |shell, _, event, cx| match event {
        MarketplaceEvent::OpenPlugins => {
            shell.settings_view.update(cx, |settings, cx| {
                settings.select(SettingsCategory::Plugins, cx);
            });
            shell.select_tab(Tab::Settings, cx);
        }
        MarketplaceEvent::Review(package) => {
            shell.settings_view.update(cx, |settings, cx| {
                settings.select(SettingsCategory::Plugins, cx);
                settings.review_plugin(package.clone(), cx);
            });
            shell.select_tab(Tab::Settings, cx);
        }
    })
    .detach();
    marketplace
}

/// `settings` in the contrast and the transparency the system asks for,
/// through the services; the standard glass without them.
pub(crate) fn as_the_system_asks(settings: ThemeSettings, cx: &App) -> ThemeSettings {
    let system = cx
        .try_global::<UiServices>()
        .map(|services| &services.system_contrast);
    ThemeSettings {
        contrast: if system.is_some_and(|system| system.high_contrast()) {
            Contrast::High
        } else {
            Contrast::Standard
        },
        transparency: if system.is_some_and(|system| system.reduces_transparency()) {
            Transparency::Reduced
        } else {
            Transparency::Standard
        },
        ..settings
    }
}

/// A soft coloured light: the blurred shadow of an ellipse that draws
/// nothing itself. The caller positions it.
pub(super) fn light(color: Hsla, width: f32, height: f32, blur: f32) -> Div {
    div()
        .absolute()
        .w(px(width))
        .h(px(height))
        .rounded_full()
        .shadow(vec![
            BoxShadow::new(px(0.0), px(0.0), color).blur_radius(px(blur))
        ])
}
