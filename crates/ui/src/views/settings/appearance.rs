//! The Appearance page of the Settings tab: theme and glass, applied live
//! (TASK.md 11.2, 11.8). The shell owns the settings; the page reads them
//! from the [`Appearance`] global and edits them through the shell. The
//! Display section's motion setting is kept by Production with the
//! layout (`workspace.json`), and reached through the shell too; its
//! preview quality lives in a global for the session (ADR-0095).

use std::rc::Rc;

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, AnyElement, App, BoxShadow, Context, Div,
    ElementId, FontWeight, Role, SharedString, Stateful, Toggled,
};

use super::page::{column, error_note, page_header};
use super::{SettingsCategory, SettingsView};
use crate::components::{
    button, glass_panel, rim, section_header, segmented, sheen, slider, toggle, ButtonKind,
    OnChange, SWITCH_RADIUS,
};
use crate::preview_quality::PreviewQuality;
use crate::services::{Persistence, UiServices};
use crate::theme::{Appearance, BlurMaterial, Palette, Percent, ThemeKind, ThemeSettings};
use crate::tokens::{self, font_size, line_height, px, radius, spacing, with_alpha};
use crate::views::Shell;
use openrecord_application::ports::workspace::{Motion, LAYOUT_PRESETS};

/// Narrowest the label column of a row gets before the control wraps
/// under it.
const LABEL_MIN: f32 = 180.0;
/// Narrowest a slider or a segmented control gets.
const CONTROL_MIN: f32 = 240.0;
/// Widest a slider or a segmented control gets.
const CONTROL_MAX: f32 = 420.0;

/// Where the composition root keeps the appearance settings.
pub(super) fn preferences_persistence(cx: &App) -> Persistence {
    cx.try_global::<UiServices>()
        .map_or(Persistence::Memory, |services| {
            services.preferences_persistence
        })
}

/// What happens to a change, said under the page title and on the
/// General page.
pub(super) fn saving_note(persistence: Persistence) -> &'static str {
    match persistence {
        Persistence::Saved => "Changes apply live and are saved.",
        Persistence::Memory => "Changes apply live and reset when Open Record closes.",
    }
}

/// A slider of the page: its focus name, label, caption and the setting
/// it edits.
struct SliderRow {
    id: &'static str,
    title: &'static str,
    caption: &'static str,
    get: fn(&ThemeSettings) -> Percent,
    set: fn(&mut ThemeSettings, Percent),
}

/// The sliders, in page order.
const SLIDERS: [SliderRow; 4] = [
    SliderRow {
        id: "opacity",
        title: "Window opacity",
        caption: "How much of the desktop shows through.",
        get: |settings| settings.window_opacity,
        set: |settings, value| settings.window_opacity = value,
    },
    SliderRow {
        id: "blur",
        title: "Background blur",
        caption: "Blurs what is behind the window.",
        get: |settings| settings.blur,
        set: |settings, value| settings.blur = value,
    },
    SliderRow {
        id: "light",
        title: "Ambient light",
        caption: "Coloured light and edge reflections.",
        get: |settings| settings.light,
        set: |settings, value| settings.light = value,
    },
    SliderRow {
        id: "glow",
        title: "Glow",
        caption: "Halo around active controls.",
        get: |settings| settings.glow,
        set: |settings, value| settings.glow = value,
    },
];

/// A switch of the page: its focus name, label, caption and the setting
/// it flips.
struct SwitchRow {
    id: &'static str,
    title: &'static str,
    caption: &'static str,
    get: fn(&ThemeSettings) -> bool,
    flip: fn(&mut ThemeSettings),
}

/// The choices of the Motion row, in their order.
const MOTIONS: [Motion; 2] = [Motion::Full, Motion::Reduced];

/// What the Motion row says under its title.
/// GPUI reads no system setting for motion, so the row says so.
const MOTION_CAPTION: &str = "Reduced skips movement; the system setting is not read.";

/// What the Layout row says under its title.
const LAYOUT_CAPTION: &str = "Arranges the Production tab at once.";

/// What the Preview quality row says under its title. No preferences
/// field holds the choice yet (ADR-0095), so the row says it is not kept.
const PREVIEW_QUALITY_CAPTION: &str = "Lower draws fewer preview pixels; resets on restart.";

/// The name of `motion` in the Motion row.
fn motion_label(motion: Motion) -> &'static str {
    match motion {
        Motion::Full => "Full",
        Motion::Reduced => "Reduced",
    }
}

/// The switches, in page order.
const SWITCHES: [SwitchRow; 3] = [
    SwitchRow {
        id: "opaque",
        title: "Opaque mode",
        caption: "Solid surfaces instead of glass.",
        get: |settings| settings.opaque,
        flip: |settings| settings.opaque = !settings.opaque,
    },
    SwitchRow {
        id: "opaque-canvases",
        title: "Opaque canvases",
        caption: "Previews never show the desktop.",
        get: |settings| settings.opaque_canvases,
        flip: |settings| settings.opaque_canvases = !settings.opaque_canvases,
    },
    SwitchRow {
        id: "pointer-sheen",
        title: "Pointer light",
        caption: "Glass catches light from the pointer.",
        get: |settings| settings.pointer_sheen,
        flip: |settings| settings.pointer_sheen = !settings.pointer_sheen,
    },
];

impl SettingsView {
    /// The Appearance page.
    pub(super) fn render_appearance(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let settings = cx.global::<Appearance>().settings;
        let category = SettingsCategory::Appearance;
        let error = self
            .shell
            .upgrade()
            .and_then(|shell| shell.read(cx).preferences_error().map(str::to_owned));
        column()
            .child(page_header(
                category.label(),
                saving_note(preferences_persistence(cx)),
                palette,
            ))
            .children(
                error.map(|error| {
                    error_note("appearance-error", SharedString::from(error), palette)
                }),
            )
            .child(self.theme_section(settings, palette, cx))
            .child(self.glass_section(settings, palette, cx))
            .child(self.display_section(palette, cx))
            .child(self.language_section(palette, cx))
            .into_any_element()
    }

    /// A callback applying `apply` to the appearance settings.
    fn edit<T: 'static>(&self, apply: impl Fn(&mut ThemeSettings, T) + 'static) -> OnChange<T> {
        Shell::settings_callback(self.shell.clone(), apply)
    }

    /// The theme cards, side by side while they fit.
    fn theme_section(
        &mut self,
        settings: ThemeSettings,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let mut cards = div().flex().flex_wrap().gap(px(spacing::M));
        for kind in ThemeKind::ALL {
            let focus = self.focus.get(
                "appearance-theme",
                u64::try_from(kind.index()).unwrap_or(u64::MAX),
                cx,
            );
            let pick = self.edit(move |settings, ()| settings.theme = kind);
            let card = self
                .focusable(
                    theme_card(kind, settings, palette),
                    &focus,
                    radius::LG,
                    palette,
                )
                .role(Role::RadioButton)
                .aria_label(kind.label())
                .aria_toggled(if settings.theme == kind {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .on_click(move |_, window, cx| pick((), window, cx));
            cards = cards.child(card);
        }
        glass_panel(palette)
            .child(section_header("Theme", None, palette))
            .child(cards)
    }

    /// The glass settings: sliders, the blur material and the switches.
    fn glass_section(
        &mut self,
        settings: ThemeSettings,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let mut section = glass_panel(palette).child(section_header("Glass", None, palette));
        for (index, row) in SLIDERS.iter().enumerate() {
            let focus = self.focus.get(
                "appearance-slider",
                u64::try_from(index).unwrap_or(u64::MAX),
                cx,
            );
            let on_change = self.edit(row.set);
            let ringed = self.visible_focus.as_ref() == Some(&focus);
            let control = slider(
                row.id,
                (row.get)(&settings),
                &focus,
                ringed,
                palette,
                &on_change,
                cx,
            );
            section = section.child(setting_row(row.title, row.caption, control, palette));
            if row.id == "blur" {
                section = section.child(self.material_row(settings, palette, cx));
            }
        }
        for (index, row) in SWITCHES.iter().enumerate() {
            section = section.child(self.switch_row(row, index, settings, palette, cx));
        }
        section
    }

    /// The blur material, a choice between Acrylic and Mica.
    fn material_row(
        &mut self,
        settings: ThemeSettings,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let labels: Vec<SharedString> = BlurMaterial::ALL
            .iter()
            .map(|material| material.label().into())
            .collect();
        let selected = BlurMaterial::ALL
            .iter()
            .position(|material| *material == settings.material)
            .unwrap_or_default();
        let on_select: OnChange<usize> = self.edit(|settings, index: usize| {
            if let Some(material) = BlurMaterial::ALL.get(index) {
                settings.material = *material;
            }
        });
        let focus = self.focus.get("appearance-material", 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let choices = segmented(
            "material", &labels, selected, &focus, ringed, palette, &on_select,
        );
        setting_row(
            "Blur material",
            "Acrylic blurs windows; Mica tints from the wallpaper.",
            choices.into_any_element(),
            palette,
        )
    }

    /// The display settings: how much the interface moves, and layouts of
    /// the Production tab to start from.
    fn display_section(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let current = self
            .shell
            .upgrade()
            .map_or_default(|shell| shell.read(cx).motion(cx));
        let labels: Vec<SharedString> = MOTIONS
            .iter()
            .map(|motion| SharedString::new_static(motion_label(*motion)))
            .collect();
        let selected = MOTIONS
            .iter()
            .position(|motion| *motion == current)
            .unwrap_or_default();
        let shell = self.shell.clone();
        let on_select: OnChange<usize> = Rc::new(move |index: usize, _, cx| {
            if let Some(motion) = MOTIONS.get(index).copied() {
                // The shell only goes away with its window.
                let _ = shell.update(cx, |shell, cx| shell.set_motion(motion, cx));
            }
        });
        let focus = self.focus.get("appearance-motion", 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let choices = segmented(
            "motion", &labels, selected, &focus, ringed, palette, &on_select,
        );
        let mut presets = div().flex().flex_wrap().gap(px(spacing::S));
        for (index, preset) in LAYOUT_PRESETS.iter().enumerate() {
            let focus = self.focus.get(
                "appearance-layout",
                u64::try_from(index).unwrap_or(u64::MAX),
                cx,
            );
            let layout = preset.layout;
            let shell = self.shell.clone();
            presets = presets.child(
                self.focusable(
                    button(
                        ("layout-preset", index),
                        preset.name,
                        ButtonKind::Secondary,
                        false,
                        palette,
                    ),
                    &focus,
                    radius::MD,
                    palette,
                )
                .aria_label(preset.name)
                .on_click(move |_, _, cx| {
                    // The shell only goes away with its window.
                    let _ = shell.update(cx, |shell, cx| shell.apply_layout(layout, cx));
                }),
            );
        }
        glass_panel(palette)
            .child(section_header("Display", None, palette))
            .child(setting_row(
                "Motion",
                MOTION_CAPTION,
                choices.into_any_element(),
                palette,
            ))
            .child(self.preview_quality_row(palette, cx))
            .child(setting_row(
                "Layout",
                LAYOUT_CAPTION,
                presets.into_any_element(),
                palette,
            ))
    }

    /// The preview quality, a choice between Full, Balanced and Low,
    /// applied to the preview stage at its next poll.
    fn preview_quality_row(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let current = PreviewQuality::current(cx);
        let labels: Vec<SharedString> = PreviewQuality::ALL
            .iter()
            .map(|quality| SharedString::new_static(quality.label()))
            .collect();
        let selected = PreviewQuality::ALL
            .iter()
            .position(|quality| *quality == current)
            .unwrap_or_default();
        let view = cx.entity().downgrade();
        let on_select: OnChange<usize> = Rc::new(move |index: usize, _, cx| {
            if let Some(quality) = PreviewQuality::ALL.get(index).copied() {
                PreviewQuality::choose(quality, cx);
                // The view only goes away with its window.
                let _ = view.update(cx, |_, cx| cx.notify());
            }
        });
        let focus = self.focus.get("appearance-preview-quality", 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let choices = segmented(
            "preview-quality",
            &labels,
            selected,
            &focus,
            ringed,
            palette,
            &on_select,
        );
        setting_row(
            "Preview quality",
            PREVIEW_QUALITY_CAPTION,
            choices.into_any_element(),
            palette,
        )
    }

    /// One switch row.
    fn switch_row(
        &mut self,
        row: &SwitchRow,
        index: usize,
        settings: ThemeSettings,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let on = (row.get)(&settings);
        let focus = self.focus.get(
            "appearance-switch",
            u64::try_from(index).unwrap_or(u64::MAX),
            cx,
        );
        let flip = row.flip;
        let on_flip = self.edit(move |settings, ()| flip(settings));
        let switch = self
            .focusable(
                toggle(row.id, on, palette)
                    .role(Role::Switch)
                    .aria_label(row.title)
                    .aria_toggled(if on { Toggled::True } else { Toggled::False }),
                &focus,
                SWITCH_RADIUS,
                palette,
            )
            .on_click(move |_, window, cx| on_flip((), window, cx));
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(spacing::L))
            .py(px(spacing::XS))
            .child(label(row.title, row.caption, palette).flex_1().min_w_0())
            .child(switch)
    }
}

/// A row with a label on the left and `control` on its right, which moves
/// under the label when the page is too narrow for both.
fn setting_row(
    title: &'static str,
    caption: &'static str,
    control: AnyElement,
    palette: &Palette,
) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(spacing::L))
        .gap_y(px(spacing::S))
        .py(px(spacing::XS))
        .child(label(title, caption, palette).flex_1().min_w(px(LABEL_MIN)))
        .child(
            div()
                .flex_1()
                .min_w(px(CONTROL_MIN))
                .max_w(px(CONTROL_MAX))
                .child(control),
        )
}

/// The title of a setting and its one-line caption. Both are static, so
/// drawing them allocates no text.
fn label(title: &'static str, caption: &'static str, palette: &Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .line_height(px(line_height::BODY))
                .child(SharedString::new_static(title)),
        )
        .child(
            div()
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .text_color(palette.text_faint)
                .child(SharedString::new_static(caption)),
        )
}

/// A clickable preview of `kind` drawn with the current glass settings.
fn theme_card(kind: ThemeKind, current: ThemeSettings, palette: &Palette) -> Stateful<Div> {
    let preview = ThemeSettings {
        theme: kind,
        ..current
    }
    .palette();
    let selected = current.theme == kind;
    let swatch =
        div()
            .w(px(200.0))
            .h(px(100.0))
            .p(px(spacing::S))
            .rounded(px(radius::MD))
            .bg(linear_gradient(
                135.0,
                linear_color_stop(with_alpha(tokens::INDIGO_600, 1.0), 0.0),
                linear_color_stop(with_alpha(tokens::VIOLET_400, 1.0), 1.0),
            ))
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::XS))
                    .p(px(spacing::S))
                    .rounded(px(radius::SM))
                    .bg(preview.window)
                    .border_1()
                    .border_color(preview.border)
                    .shadow(vec![rim(preview.specular)])
                    .child(sheen(preview.sheen, radius::SM))
                    .child(div().h(px(8.0)).w(px(90.0)).rounded_full().bg(preview.text))
                    .child(
                        div()
                            .h(px(8.0))
                            .w(px(120.0))
                            .rounded_full()
                            .bg(preview.text_muted),
                    )
                    .child(div().h(px(14.0)).w(px(60.0)).rounded(px(radius::SM)).bg(
                        linear_gradient(
                            180.0,
                            linear_color_stop(preview.shared.accent_top, 0.0),
                            linear_color_stop(preview.shared.accent_bottom, 1.0),
                        ),
                    )),
            );
    let card = div()
        .id(ElementId::from(("theme", kind.index())))
        .flex()
        .flex_col()
        .gap(px(spacing::S))
        .p(px(spacing::S))
        .rounded(px(radius::LG))
        .cursor_pointer()
        .border_2()
        .child(swatch)
        .child(div().font_weight(FontWeight::MEDIUM).child(kind.label()));
    if selected {
        card.border_color(palette.shared.accent)
            .shadow(vec![BoxShadow::new(px(0.0), px(0.0), palette.shared.glow)
                .blur_radius(palette.shared.glow_radius)])
    } else {
        let hover = palette.text_faint;
        card.border_color(palette.border)
            .hover(move |style| style.border_color(hover))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_edits_its_own_setting() {
        for row in &SLIDERS {
            let mut settings = ThemeSettings::default();
            let value = Percent::new(37);
            (row.set)(&mut settings, value);
            assert_eq!((row.get)(&settings), value, "{}", row.id);
            assert_ne!(
                (row.get)(&ThemeSettings::default()),
                value,
                "{} starts elsewhere",
                row.id
            );
        }
        for row in &SWITCHES {
            let mut settings = ThemeSettings::default();
            let before = (row.get)(&settings);
            (row.flip)(&mut settings);
            assert_eq!((row.get)(&settings), !before, "{}", row.id);
        }
    }

    /// Press and release `key` on the focused element; GPUI turns Enter
    /// into a click on the key up.
    fn press(cx: &mut gpui::VisualTestContext, key: &'static str) {
        let keystroke = gpui::Keystroke::parse(key).expect("a key name");
        cx.simulate_event(gpui::KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(gpui::KeyUpEvent { keystroke });
        cx.run_until_parked();
    }

    #[test]
    fn the_display_section_sets_production_motion_and_layout_from_the_keyboard() {
        use std::sync::Arc;
        use std::time::Duration;

        use gpui::{px, size, TestAppContext, VisualTestContext, Window};
        use openrecord_application::in_memory::InMemoryWorkspaceStore;
        use openrecord_application::ports::workspace::WorkspaceStore;

        let store = Arc::new(InMemoryWorkspaceStore::default());
        let mut app = TestAppContext::single();
        app.set_global(UiServices {
            workspace: Arc::clone(&store) as Arc<dyn WorkspaceStore>,
            ..UiServices::in_memory()
        });
        // The real shell, with its Production view, in a window of its own;
        // the Settings page under test in another, editing through it.
        let shell_window = app.open_window(size(px(1280.0), px(800.0)), |window, cx| {
            Shell::new(ThemeSettings::default(), window, cx)
        });
        let shell = shell_window.root(&mut app).expect("the shell");
        let weak = shell.downgrade();
        let window = app.open_window(size(px(960.0), px(600.0)), move |_, cx| {
            let mut view = SettingsView::new(weak.clone(), cx);
            view.select(SettingsCategory::Appearance, cx);
            view
        });
        let view = window.root(&mut app).expect("the Settings view");
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        assert_eq!(shell.read_with(&cx, Shell::motion), Motion::Full);

        // Motion: Right moves the choice to Reduced.
        let motion = view.update(&mut cx, |view, cx| {
            view.focus.get("appearance-motion", 0, cx)
        });
        cx.update(|window, cx| window.focus(&motion, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("right");
        cx.run_until_parked();
        assert_eq!(shell.read_with(&cx, Shell::motion), Motion::Reduced);
        assert!(cx.update(|_, cx| cx.reduce_motion()));

        // Layout: Enter on the second preset arranges Production.
        cx.update(Window::simulate_next_frame);
        let preset = view.update(&mut cx, |view, cx| {
            view.focus.get("appearance-layout", 1, cx)
        });
        cx.update(|window, cx| window.focus(&preset, cx));
        cx.run_until_parked();
        press(&mut cx, "enter");
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        let saved = store.load().unwrap();
        assert_eq!(saved.layout, LAYOUT_PRESETS[1].layout);
        assert_eq!(saved.display.motion, Motion::Reduced);
    }

    #[test]
    fn the_preview_quality_row_chooses_the_quality_from_the_keyboard() {
        use gpui::{px, size, TestAppContext, VisualTestContext, Window};

        let mut app = TestAppContext::single();
        app.set_global(UiServices::in_memory());
        let shell_window = app.open_window(size(px(1280.0), px(800.0)), |window, cx| {
            Shell::new(ThemeSettings::default(), window, cx)
        });
        let weak = shell_window.root(&mut app).expect("the shell").downgrade();
        let window = app.open_window(size(px(960.0), px(600.0)), move |_, cx| {
            let mut view = SettingsView::new(weak.clone(), cx);
            view.select(SettingsCategory::Appearance, cx);
            view
        });
        let view = window.root(&mut app).expect("the Settings view");
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        let quality = |cx: &mut VisualTestContext| cx.update(|_, cx| PreviewQuality::current(cx));
        assert_eq!(quality(&mut cx), PreviewQuality::Full);

        let row = view.update(&mut cx, |view, cx| {
            view.focus.get("appearance-preview-quality", 0, cx)
        });
        cx.update(|window, cx| window.focus(&row, cx));
        cx.run_until_parked();
        for (key, wanted) in [
            ("right", PreviewQuality::Balanced),
            ("right", PreviewQuality::Low),
            ("home", PreviewQuality::Full),
            ("end", PreviewQuality::Low),
        ] {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
            cx.update(Window::simulate_next_frame);
            assert_eq!(quality(&mut cx), wanted, "after {key}");
        }
    }

    #[test]
    fn captions_are_one_short_sentence() {
        let captions = SLIDERS
            .iter()
            .map(|row| row.caption)
            .chain(SWITCHES.iter().map(|row| row.caption))
            .chain([MOTION_CAPTION, LAYOUT_CAPTION, PREVIEW_QUALITY_CAPTION]);
        for caption in captions {
            assert!(caption.len() <= 60, "{caption}");
            assert!(caption.ends_with('.'), "{caption}");
            assert_eq!(caption.matches(". ").count(), 0, "{caption}");
        }
    }
}
