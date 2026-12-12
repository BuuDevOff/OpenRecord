//! Root view: brand header, tab bar and the active tab.

use std::fmt;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    div, img, prelude::*, App, BoxShadow, Context, Div, Entity, FocusHandle, FontWeight, Hsla,
    Image, ImageFormat, Render, SharedString, Task, Window, WindowBackgroundAppearance,
};

use super::production::ProductionEvent;
use super::settings::SettingsCategory;
use super::{display, marketplace, ProductionView, SettingsView};
use crate::components::{tab_bar, OnChange};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::tokens::{font_size, px, radius, spacing};

const LOGO_PNG: &[u8] = include_bytes!("../../assets/logo-96.png");

/// How long the settings must stay unchanged before they are saved, so
/// that dragging a slider writes the file once, not at every step.
const SAVE_DELAY: Duration = Duration::from_millis(400);

/// Top-level tabs (TASK.md 11.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tab {
    /// The production workspace.
    Production,
    /// Advanced configuration.
    Settings,
    /// Themes and appearance.
    Display,
    /// Plugins.
    Marketplace,
}

impl Tab {
    /// Every tab, in display order.
    pub const ALL: [Self; 4] = [
        Self::Production,
        Self::Settings,
        Self::Display,
        Self::Marketplace,
    ];

    /// User-facing name.
    pub fn label(self) -> &'static str {
        match self {
            Self::Production => "Production",
            Self::Settings => "Settings",
            Self::Display => "Display",
            Self::Marketplace => "Marketplace",
        }
    }
}

/// The application shell. Owns the appearance settings and the active tab.
pub struct Shell {
    settings: ThemeSettings,
    tab: Tab,
    pub(super) opacity_focus: FocusHandle,
    pub(super) glow_focus: FocusHandle,
    pub(super) blur_focus: FocusHandle,
    pub(super) light_focus: FocusHandle,
    logo: Arc<Image>,
    production: Entity<ProductionView>,
    settings_view: Entity<SettingsView>,
    /// Changes made to the settings, counted.
    edits: u64,
    /// The count of changes last saved.
    saved_edits: u64,
    /// The delayed save of the latest change; a new change replaces it.
    save_task: Option<Task<()>>,
    /// Why the settings could not be read or saved, for the Display tab.
    preferences_error: Option<String>,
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
    /// A shell showing the Production tab with `settings`.
    pub fn new(settings: ThemeSettings, cx: &mut Context<'_, Self>) -> Self {
        cx.set_global(Appearance { settings });
        let production = cx.new(ProductionView::new);
        cx.subscribe(&production, |shell, _, event, cx| match event {
            ProductionEvent::OpenDestinationSettings => {
                shell.settings_view.update(cx, |settings, cx| {
                    settings.select(SettingsCategory::Destinations, cx);
                });
                shell.select_tab(Tab::Settings, cx);
            }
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
        // A change made just before closing is saved then rather than lost
        // with its delayed save. Closing the last window drops the shell
        // before GPUI runs its quit handlers (Windows and Linux), so the
        // release is the hook that always sees it; the quit handler covers
        // an explicit quit while the window is still open.
        cx.on_release(|shell, cx| shell.save_pending_now(cx))
            .detach();
        cx.on_app_quit(|shell, cx| {
            shell.save_pending_now(cx);
            async {}
        })
        .detach();
        Self {
            production,
            settings_view: cx.new(SettingsView::new),
            settings,
            tab,
            opacity_focus: cx.focus_handle(),
            glow_focus: cx.focus_handle(),
            blur_focus: cx.focus_handle(),
            light_focus: cx.focus_handle(),
            logo: Arc::new(Image::from_bytes(ImageFormat::Png, LOGO_PNG.to_vec())),
            edits: 0,
            saved_edits: 0,
            save_task: None,
            preferences_error: None,
        }
    }

    /// Current appearance settings.
    pub fn settings(&self) -> &ThemeSettings {
        &self.settings
    }

    /// Why the appearance settings could not be read or saved, if they
    /// could not.
    pub(super) fn preferences_error(&self) -> Option<&str> {
        self.preferences_error.as_deref()
    }

    /// Show `message` in the Display tab until the next successful save.
    pub(crate) fn report_preferences_error(&mut self, message: String) {
        self.preferences_error = Some(message);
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
                        shell.preferences_error = Some(format!(
                            "Open Record could not save your display settings: {error}."
                        ));
                    }
                }
                cx.notify();
            });
        }));
    }

    fn select_tab(&mut self, tab: Tab, cx: &mut Context<'_, Self>) {
        if self.tab == Tab::Settings && tab != Tab::Settings {
            // Closes an open destination form and wipes a typed stream key.
            self.settings_view.update(cx, SettingsView::leave);
        }
        self.tab = tab;
        cx.notify();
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
        cx.notify();
    }

    /// A component callback that applies `apply` to this shell's settings.
    pub(super) fn settings_callback<T: 'static>(
        cx: &mut Context<'_, Self>,
        apply: impl Fn(&mut ThemeSettings, T) + 'static,
    ) -> OnChange<T> {
        let this = cx.entity().downgrade();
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

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = self.settings.palette();
        let labels: Vec<SharedString> = Tab::ALL.iter().map(|tab| tab.label().into()).collect();
        let active = Tab::ALL
            .iter()
            .position(|tab| *tab == self.tab)
            .unwrap_or_default();
        let this = cx.entity().downgrade();
        let on_tab: OnChange<usize> = Rc::new(move |index, _window, cx| {
            let _ = this.update(cx, |shell, cx| shell.select_tab(Tab::ALL[index], cx));
        });

        let content = match self.tab {
            Tab::Production => self.production.clone().into_any_element(),
            Tab::Settings => self.settings_view.clone().into_any_element(),
            Tab::Display => display::render(self, &palette, cx),
            Tab::Marketplace => marketplace::render(&palette),
        };

        let header = div()
            .flex()
            .items_center()
            .gap(px(spacing::L))
            .px(px(spacing::L))
            .pt(px(spacing::S))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::S))
                    .child(img(Arc::clone(&self.logo)).size(px(26.0)))
                    .child(
                        div()
                            .text_size(px(font_size::TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Open Record"),
                    )
                    .child(
                        div()
                            .px(px(6.0))
                            .rounded(px(radius::SM))
                            .border_1()
                            .border_color(palette.border)
                            .text_size(px(font_size::CAPTION))
                            .text_color(palette.accent_text)
                            .child("pre-alpha"),
                    ),
            )
            .child(div().flex_1())
            .child(tab_bar(&labels, active, &palette, &on_tab));

        let [violet, indigo] = palette.lights;
        div()
            .relative()
            .overflow_hidden()
            .size_full()
            .flex()
            .flex_col()
            .bg(palette.window)
            .border_1()
            .border_color(palette.edge)
            .text_color(palette.text)
            .text_size(px(font_size::BODY))
            // Two coloured lights behind the glass, under every panel. They
            // are static, so they cost nothing between frames.
            .child(
                light(violet, 640.0, 420.0, 200.0)
                    .top(px(-180.0))
                    .left(px(-160.0)),
            )
            .child(
                light(indigo, 720.0, 440.0, 220.0)
                    .bottom(px(-220.0))
                    .right(px(-180.0)),
            )
            .child(header)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .p(px(spacing::L))
                    .child(content),
            )
    }
}

/// A soft coloured light: the blurred shadow of an ellipse that draws
/// nothing itself. The caller positions it.
fn light(color: Hsla, width: f32, height: f32, blur: f32) -> Div {
    div()
        .absolute()
        .w(px(width))
        .h(px(height))
        .rounded_full()
        .shadow(vec![
            BoxShadow::new(px(0.0), px(0.0), color).blur_radius(px(blur))
        ])
}
