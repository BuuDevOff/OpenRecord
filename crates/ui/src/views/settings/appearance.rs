//! The Appearance page of the Settings tab: theme and glass, applied live
//! (TASK.md 11.2, 11.8). The shell owns the settings; the page reads them
//! from the [`Appearance`] global and edits them through the shell. The
//! Display section's interface scale, motion and preview quality are the
//! display settings (`shell::display_settings`, ADR-0161), kept in the
//! preferences; its layouts arrange Production through the shell.

use std::rc::Rc;

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, AnyElement, App, BoxShadow, Context, Div,
    ElementId, FontWeight, Role, SharedString, Stateful, Toggled,
};

use super::page::{column, error_note, note, page_header};
use super::{SettingsCategory, SettingsView};
use crate::components::{
    button, choice, glass_panel, rim, section_header, sheen, slider, toggle, ButtonKind, OnChange,
    SWITCH_RADIUS,
};
use crate::locale::{self, text, Key, Language};
use crate::preview_quality::PreviewQuality;
use crate::services::{Persistence, UiServices};
use crate::theme::{
    Appearance, BlurMaterial, Contrast, Palette, Percent, ThemeKind, ThemeSettings, Transparency,
};
use crate::tokens::{self, font_size, line_height, px, radius, spacing, with_alpha};
use crate::views::shell::display_settings as display;
use crate::views::Shell;
use openrecord_application::ports::preferences::{MotionChoice, UI_SCALE_STEPS};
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

/// What happens to a change, said under the page title, in `language`.
pub(super) fn saving_note(persistence: Persistence, language: Language) -> &'static str {
    let key = match persistence {
        Persistence::Saved => Key::AppearanceNoteSaved,
        Persistence::Memory => Key::AppearanceNoteMemory,
    };
    text(key, language)
}

/// A slider of the page: its focus name, label, caption and the setting
/// it edits.
pub(super) struct SliderRow {
    id: &'static str,
    /// Its label, which Settings search finds.
    pub(super) title: Key,
    caption: Key,
    get: fn(&ThemeSettings) -> Percent,
    set: fn(&mut ThemeSettings, Percent),
}

/// The sliders, in page order.
pub(super) const SLIDERS: [SliderRow; 4] = [
    SliderRow {
        id: "opacity",
        title: Key::AppearanceOpacity,
        caption: Key::AppearanceOpacityCaption,
        get: |settings| settings.window_opacity,
        set: |settings, value| settings.window_opacity = value,
    },
    SliderRow {
        id: "blur",
        title: Key::AppearanceBlur,
        caption: Key::AppearanceBlurCaption,
        get: |settings| settings.blur,
        set: |settings, value| settings.blur = value,
    },
    SliderRow {
        id: "light",
        title: Key::AppearanceLight,
        caption: Key::AppearanceLightCaption,
        get: |settings| settings.light,
        set: |settings, value| settings.light = value,
    },
    SliderRow {
        id: "glow",
        title: Key::AppearanceGlow,
        caption: Key::AppearanceGlowCaption,
        get: |settings| settings.glow,
        set: |settings, value| settings.glow = value,
    },
];

/// A switch of the page: its focus name, label, caption and the setting
/// it flips.
pub(super) struct SwitchRow {
    id: &'static str,
    /// Its label, which Settings search finds.
    pub(super) title: Key,
    caption: Key,
    get: fn(&ThemeSettings) -> bool,
    flip: fn(&mut ThemeSettings),
}

/// What the Motion row says under its title while the system's
/// animation setting can be read.
const MOTION_CAPTION: Key = Key::AppearanceMotionCaption;

/// What the Motion row says where the system's setting cannot be read:
/// System is then Full.
const MOTION_CAPTION_UNREAD: Key = Key::AppearanceMotionCaptionUnread;

/// What the Glass section says while the system's high contrast is on:
/// the palette then follows the system (ADR-0157), and the glass
/// settings, kept as they are, show again once it is off.
const HIGH_CONTRAST_NOTE: Key = Key::AppearanceHighContrast;

/// What the Glass section says while the system's transparency effects
/// are off: opaque surfaces, whatever the switches below say (ADR-0157).
const NO_TRANSPARENCY_NOTE: Key = Key::AppearanceNoTransparency;

/// The titles of the sections and of the rows that are not sliders or
/// switches, which Settings search finds (`search.rs`).
pub(super) const THEME_TITLE: Key = Key::AppearanceThemeTitle;
pub(super) const GLASS_TITLE: Key = Key::AppearanceGlassTitle;
pub(super) const DISPLAY_TITLE: Key = Key::AppearanceDisplayTitle;
pub(super) const MATERIAL_TITLE: Key = Key::AppearanceMaterialTitle;
pub(super) const SCALE_TITLE: Key = Key::AppearanceScaleTitle;
pub(super) const MOTION_TITLE: Key = Key::AppearanceMotionTitle;
pub(super) const PREVIEW_QUALITY_TITLE: Key = Key::AppearancePreviewQualityTitle;
pub(super) const LAYOUT_TITLE: Key = Key::AppearanceLayoutTitle;

/// What the Interface scale row says under its title.
/// Above 100 %, a small window lowers the scale (`display::fit`).
const SCALE_CAPTION: Key = Key::AppearanceScaleCaption;

/// What the Layout row says under its title.
const LAYOUT_CAPTION: Key = Key::AppearanceLayoutCaption;

/// What the Preview quality row says under its title.
const PREVIEW_QUALITY_CAPTION: Key = Key::AppearancePreviewQualityCaption;

/// The names of the layouts of [`LAYOUT_PRESETS`], in their order: the
/// port names them in English, the page in the language of the
/// interface. A preset added to the port without a name here does not
/// compile.
const LAYOUT_NAMES: [Key; LAYOUT_PRESETS.len()] = [
    Key::AppearanceLayoutDefault,
    Key::AppearanceLayoutPreview,
    Key::AppearanceLayoutMixer,
];

/// The name of `motion` in the Motion row, in `language`.
fn motion_label(motion: MotionChoice, language: Language) -> &'static str {
    let key = match motion {
        MotionChoice::System => Key::AppearanceMotionSystem,
        MotionChoice::Full => Key::AppearanceMotionFull,
        MotionChoice::Reduced => Key::AppearanceMotionReduced,
    };
    text(key, language)
}

/// The name of a theme, in `language`.
fn theme_name(kind: ThemeKind, language: Language) -> &'static str {
    let key = match kind {
        ThemeKind::DarkGlass => Key::AppearanceDarkGlass,
        ThemeKind::LightGlass => Key::AppearanceLightGlass,
    };
    text(key, language)
}

/// The name of a blur material, in `language`.
fn material_name(material: BlurMaterial, language: Language) -> &'static str {
    let key = match material {
        BlurMaterial::Acrylic => Key::AppearanceAcrylic,
        BlurMaterial::Mica => Key::AppearanceMica,
    };
    text(key, language)
}

/// The name of an interface scale in percent, as the sliders write
/// percentages.
fn scale_label(percent: u16) -> &'static str {
    match percent {
        80 => "80 %",
        90 => "90 %",
        100 => "100 %",
        110 => "110 %",
        125 => "125 %",
        150 => "150 %",
        _ => "",
    }
}

/// The switches, in page order.
pub(super) const SWITCHES: [SwitchRow; 3] = [
    SwitchRow {
        id: "opaque",
        title: Key::AppearanceOpaque,
        caption: Key::AppearanceOpaqueCaption,
        get: |settings| settings.opaque,
        flip: |settings| settings.opaque = !settings.opaque,
    },
    SwitchRow {
        id: "opaque-canvases",
        title: Key::AppearanceOpaqueCanvases,
        caption: Key::AppearanceOpaqueCanvasesCaption,
        get: |settings| settings.opaque_canvases,
        flip: |settings| settings.opaque_canvases = !settings.opaque_canvases,
    },
    SwitchRow {
        id: "pointer-sheen",
        title: Key::AppearancePointerLight,
        caption: Key::AppearancePointerLightCaption,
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
        let language = locale::language(cx);
        let error = self
            .shell
            .upgrade()
            .and_then(|shell| shell.read(cx).preferences_error(language));
        column()
            .child(page_header(
                category.label_in(language),
                saving_note(preferences_persistence(cx), language),
                palette,
            ))
            .wides(
                error.map(|error| {
                    error_note("appearance-error", SharedString::from(error), palette)
                }),
            )
            .wides(
                display::error(cx)
                    .map(|error| error_note("display-error", SharedString::from(error), palette)),
            )
            .child(self.theme_section(settings, palette, cx))
            .child(self.glass_section(settings, palette, cx))
            .child(self.display_section(palette, cx))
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
        let language = locale::language(cx);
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
                    theme_card(kind, settings, language, palette),
                    &focus,
                    radius::LG,
                    palette,
                )
                .role(Role::RadioButton)
                .aria_label(theme_name(kind, language))
                .aria_toggled(if settings.theme == kind {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .on_click(move |_, window, cx| pick((), window, cx));
            cards = cards.child(card);
        }
        glass_panel(palette)
            .child(section_header(text(THEME_TITLE, language), None, palette))
            .child(cards)
    }

    /// The glass settings: sliders, the blur material and the switches.
    fn glass_section(
        &mut self,
        settings: ThemeSettings,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let say = |key| text(key, language);
        let mut section =
            glass_panel(palette).child(section_header(say(GLASS_TITLE), None, palette));
        if settings.contrast == Contrast::High {
            section = section.child(
                note(say(HIGH_CONTRAST_NOTE), palette)
                    .debug_selector(|| "appearance-high-contrast".to_owned()),
            );
        }
        if settings.transparency == Transparency::Reduced {
            section = section.child(
                note(say(NO_TRANSPARENCY_NOTE), palette)
                    .debug_selector(|| "appearance-no-transparency".to_owned()),
            );
        }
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
            )
            .aria_label(say(row.title));
            section = section.child(setting_row(
                say(row.title),
                say(row.caption),
                control.into_any_element(),
                palette,
            ));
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
        let language = locale::language(cx);
        let labels: Vec<SharedString> = BlurMaterial::ALL
            .iter()
            .map(|material| SharedString::new_static(material_name(*material, language)))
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
        let choices = choice(
            "material", &labels, selected, &focus, ringed, palette, &on_select,
        )
        .aria_label(text(MATERIAL_TITLE, language));
        setting_row(
            text(MATERIAL_TITLE, language),
            text(Key::AppearanceMaterialCaption, language),
            choices.into_any_element(),
            palette,
        )
    }

    /// The display settings: the interface scale, how much the interface
    /// moves, the preview quality, and layouts of the Production tab to
    /// start from.
    fn display_section(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let language = locale::language(cx);
        let mut presets = div().flex().flex_wrap().gap(px(spacing::S));
        for (index, (preset, name)) in LAYOUT_PRESETS.iter().zip(LAYOUT_NAMES).enumerate() {
            let name = text(name, language);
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
                        name,
                        ButtonKind::Secondary,
                        false,
                        palette,
                    ),
                    &focus,
                    radius::MD,
                    palette,
                )
                .aria_label(name)
                .on_click(move |_, _, cx| {
                    // The shell only goes away with its window.
                    let _ = shell.update(cx, |shell, cx| shell.apply_layout(layout, cx));
                }),
            );
        }
        glass_panel(palette)
            .child(section_header(text(DISPLAY_TITLE, language), None, palette))
            .child(self.scale_row(palette, cx))
            .child(self.motion_row(palette, cx))
            .child(self.preview_quality_row(palette, cx))
            .child(setting_row(
                text(LAYOUT_TITLE, language),
                text(LAYOUT_CAPTION, language),
                presets.into_any_element(),
                palette,
            ))
    }

    /// The interface scale, one of [`UI_SCALE_STEPS`], applied to every
    /// window at once.
    fn scale_row(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let language = locale::language(cx);
        let current = display::settings(cx).ui_scale;
        let labels: Vec<SharedString> = UI_SCALE_STEPS
            .iter()
            .map(|percent| SharedString::new_static(scale_label(*percent)))
            .collect();
        let selected = UI_SCALE_STEPS
            .iter()
            .position(|percent| *percent == current)
            .unwrap_or_default();
        let on_select: OnChange<usize> = Rc::new(move |index: usize, _, cx| {
            if let Some(percent) = UI_SCALE_STEPS.get(index).copied() {
                display::change(cx, |settings| settings.ui_scale = percent);
            }
        });
        let focus = self.focus.get("appearance-scale", 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let choices = choice(
            "ui-scale", &labels, selected, &focus, ringed, palette, &on_select,
        )
        .aria_label(text(SCALE_TITLE, language));
        setting_row(
            text(SCALE_TITLE, language),
            text(SCALE_CAPTION, language),
            choices.into_any_element(),
            palette,
        )
    }

    /// How much the interface moves: as the system says, or always full
    /// or reduced.
    fn motion_row(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let language = locale::language(cx);
        let current = display::settings(cx).motion;
        let labels: Vec<SharedString> = MotionChoice::ALL
            .iter()
            .map(|motion| SharedString::new_static(motion_label(*motion, language)))
            .collect();
        let selected = MotionChoice::ALL
            .iter()
            .position(|motion| *motion == current)
            .unwrap_or_default();
        let shell = self.shell.clone();
        let on_select: OnChange<usize> = Rc::new(move |index: usize, _, cx| {
            let Some(choice) = MotionChoice::ALL.get(index).copied() else {
                return;
            };
            // Kept with the layout too, where builds before the display
            // settings read it: System as Full, which they read as
            // System again (`display::init`).
            let kept = match choice {
                MotionChoice::System | MotionChoice::Full => Motion::Full,
                MotionChoice::Reduced => Motion::Reduced,
            };
            // The shell only goes away with its window.
            let _ = shell.update(cx, |shell, cx| shell.set_motion(kept, cx));
            display::change(cx, |settings| settings.motion = choice);
        });
        let focus = self.focus.get("appearance-motion", 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let choices = choice(
            "motion", &labels, selected, &focus, ringed, palette, &on_select,
        )
        .aria_label(text(MOTION_TITLE, language));
        let caption = if display::system_reduces(cx).is_some() {
            MOTION_CAPTION
        } else {
            MOTION_CAPTION_UNREAD
        };
        setting_row(
            text(MOTION_TITLE, language),
            text(caption, language),
            choices.into_any_element(),
            palette,
        )
    }

    /// The preview quality, a choice between Full, Balanced and Low,
    /// applied to the preview stage at its next poll.
    fn preview_quality_row(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let language = locale::language(cx);
        let current = display::preview_quality(display::settings(cx).preview);
        let labels: Vec<SharedString> = PreviewQuality::ALL
            .iter()
            .map(|quality| SharedString::new_static(quality.label(language)))
            .collect();
        let selected = PreviewQuality::ALL
            .iter()
            .position(|quality| *quality == current)
            .unwrap_or_default();
        let on_select: OnChange<usize> = Rc::new(move |index: usize, _, cx| {
            if let Some(quality) = PreviewQuality::ALL.get(index).copied() {
                display::change(cx, |settings| {
                    settings.preview = display::preview_detail(quality);
                });
            }
        });
        let focus = self.focus.get("appearance-preview-quality", 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let choices = choice(
            "preview-quality",
            &labels,
            selected,
            &focus,
            ringed,
            palette,
            &on_select,
        )
        .aria_label(text(PREVIEW_QUALITY_TITLE, language));
        setting_row(
            text(PREVIEW_QUALITY_TITLE, language),
            text(PREVIEW_QUALITY_CAPTION, language),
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
        let language = locale::language(cx);
        let (title, caption) = (text(row.title, language), text(row.caption, language));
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
                    .aria_label(title)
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
            .child(label(title, caption, palette).flex_1().min_w_0())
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
/// drawing them allocates no text. Settings search marks the title it
/// found.
fn label(title: &'static str, caption: &'static str, palette: &Palette) -> Div {
    let name = div()
        .font_weight(FontWeight::MEDIUM)
        .line_height(px(line_height::BODY))
        .child(SharedString::new_static(title));
    div()
        .flex()
        .flex_col()
        .child(crate::components::mark(title, name))
        .child(
            div()
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .text_color(palette.text_faint)
                .child(SharedString::new_static(caption)),
        )
}

/// A clickable preview of `kind` drawn with the current glass settings.
fn theme_card(
    kind: ThemeKind,
    current: ThemeSettings,
    language: Language,
    palette: &Palette,
) -> Stateful<Div> {
    let preview = ThemeSettings {
        theme: kind,
        ..current
    }
    .palette();
    let selected = current.theme == kind;
    let swatch =
        div()
            .w_full()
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
        .flex_1()
        .min_w(px(180.0))
        .flex()
        .flex_col()
        .gap(px(spacing::S))
        .p(px(spacing::S))
        .rounded(px(radius::LG))
        .cursor_pointer()
        .border_2()
        .child(swatch)
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .child(theme_name(kind, language)),
        );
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
        let choice = |cx: &mut VisualTestContext| cx.update(|_, cx| display::settings(cx).motion);
        assert_eq!(choice(&mut cx), MotionChoice::System);

        // Motion: End moves the choice to Reduced, which the layout keeps
        // too.
        let motion = view.update(&mut cx, |view, cx| {
            view.focus.get("appearance-motion", 0, cx)
        });
        cx.update(|window, cx| window.focus(&motion, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("end");
        cx.run_until_parked();
        assert_eq!(choice(&mut cx), MotionChoice::Reduced);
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

    /// Whether the Appearance page, drawn beside a shell over a system
    /// whose high contrast is `high` and whose transparency effects are
    /// off when `opaque`, says each of the two.
    fn says(high: bool, opaque: bool) -> (bool, bool) {
        use std::sync::Arc;

        use gpui::{px, size, TestAppContext, VisualTestContext, Window};
        use openrecord_application::ports::system_contrast::FixedContrast;

        let contrast = if high {
            FixedContrast::high()
        } else {
            FixedContrast::standard()
        };
        contrast.set_reduces_transparency(opaque);
        let mut app = TestAppContext::single();
        app.set_global(UiServices {
            system_contrast: Arc::new(contrast),
            ..UiServices::in_memory()
        });
        let shell_window = app.open_window(size(px(1280.0), px(800.0)), |window, cx| {
            Shell::new(ThemeSettings::default(), window, cx)
        });
        let weak = shell_window.root(&mut app).expect("the shell").downgrade();
        let window = app.open_window(size(px(1280.0), px(800.0)), move |_, cx| {
            let mut view = SettingsView::new(weak.clone(), cx);
            view.select(SettingsCategory::Appearance, cx);
            view
        });
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
        let shown = cx.update(|_, cx| cx.global::<Appearance>().settings);
        assert_eq!(
            (
                shown.contrast == Contrast::High,
                shown.transparency == Transparency::Reduced,
            ),
            (high, opaque),
            "the shell follows the system"
        );
        (
            cx.debug_bounds("appearance-high-contrast").is_some(),
            cx.debug_bounds("appearance-no-transparency").is_some(),
        )
    }

    #[test]
    fn the_glass_section_says_when_the_system_transparency_is_off() {
        assert_eq!(says(false, true), (false, true));
        assert_eq!(says(true, true), (true, true));
        assert_eq!(says(false, false), (false, false));
        assert!(text(NO_TRANSPARENCY_NOTE, Language::English).starts_with("Transparency effects"));
        assert!(text(NO_TRANSPARENCY_NOTE, Language::French).starts_with("Les effets"));
    }

    #[test]
    fn the_glass_section_says_when_the_system_high_contrast_is_on() {
        assert!(says(true, false).0, "said under high contrast");
        assert!(!says(false, false).0, "not said otherwise");
        assert!(text(HIGH_CONTRAST_NOTE, Language::English).starts_with("High contrast is on"));
        assert!(text(HIGH_CONTRAST_NOTE, Language::French).starts_with("Le contraste élevé"));
    }

    #[test]
    fn every_interface_scale_and_motion_has_a_name() {
        for percent in UI_SCALE_STEPS {
            let label = scale_label(percent);
            assert_eq!(label, format!("{percent} %"));
        }
        let names = |language| {
            MotionChoice::ALL
                .into_iter()
                .map(|motion| motion_label(motion, language))
                .collect::<Vec<_>>()
        };
        assert_eq!(names(Language::English), ["System", "Full", "Reduced"]);
        assert_eq!(
            names(Language::French),
            ["Système", "Complètes", "Réduites"]
        );
    }

    #[test]
    fn the_scale_and_preview_rows_change_and_save_the_display_settings_from_the_keyboard() {
        use std::sync::Arc;

        use gpui::{px, size, TestAppContext, VisualTestContext, Window};
        use openrecord_application::in_memory::InMemoryPreferencesStore;
        use openrecord_application::ports::preferences::{PreferencesStore, PreviewDetail};

        let store = Arc::new(InMemoryPreferencesStore::default());
        let mut app = TestAppContext::single();
        app.set_global(UiServices {
            preferences: Arc::clone(&store) as Arc<dyn PreferencesStore>,
            ..UiServices::in_memory()
        });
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
        let settings = |cx: &mut VisualTestContext| cx.update(|_, cx| display::settings(cx));
        assert_eq!(settings(&mut cx).ui_scale, 100);

        // The scale: Right from 100 % is 110 %, End is 150 %, at once.
        let scale = view.update(&mut cx, |view, cx| {
            view.focus.get("appearance-scale", 0, cx)
        });
        cx.update(|window, cx| window.focus(&scale, cx));
        cx.run_until_parked();
        for (key, wanted) in [("right", 110), ("end", 150), ("home", 80), ("right", 90)] {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
            cx.update(Window::simulate_next_frame);
            assert_eq!(settings(&mut cx).ui_scale, wanted, "after {key}");
        }

        // The preview quality goes through the display settings too.
        let quality = view.update(&mut cx, |view, cx| {
            view.focus.get("appearance-preview-quality", 0, cx)
        });
        cx.update(|window, cx| window.focus(&quality, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("end");
        cx.run_until_parked();
        assert_eq!(settings(&mut cx).preview, PreviewDetail::Low);
        assert_eq!(
            cx.update(|_, cx| PreviewQuality::current(cx)),
            PreviewQuality::Low
        );

        // Saved once they stay unchanged.
        assert_eq!(store.display_settings().unwrap(), None);
        cx.executor().advance_clock(display::SAVE_DELAY * 2);
        cx.run_until_parked();
        let saved = store.display_settings().unwrap().expect("saved");
        assert_eq!(saved.ui_scale, 90);
        assert_eq!(saved.preview, PreviewDetail::Low);
        assert_eq!(saved.motion, MotionChoice::System);
        crate::tokens::set_ui_scale(100);
    }

    #[test]
    fn captions_are_one_short_sentence() {
        let captions = SLIDERS
            .iter()
            .map(|row| row.caption)
            .chain(SWITCHES.iter().map(|row| row.caption))
            .chain([
                MOTION_CAPTION,
                MOTION_CAPTION_UNREAD,
                SCALE_CAPTION,
                LAYOUT_CAPTION,
                PREVIEW_QUALITY_CAPTION,
            ]);
        for caption in captions {
            let english = text(caption, Language::English);
            assert!(english.len() <= 60, "{english}");
            for said in Language::ALL.map(|language| text(caption, language)) {
                assert!(said.ends_with('.'), "{said}");
                assert_eq!(said.matches(". ").count(), 0, "{said}");
            }
        }
    }

    #[test]
    fn every_layout_preset_is_named_and_english_keeps_the_port_names() {
        for (preset, name) in LAYOUT_PRESETS.iter().zip(LAYOUT_NAMES) {
            assert_eq!(text(name, Language::English), preset.name);
            assert_ne!(text(name, Language::French), preset.name);
        }
    }

    #[test]
    fn the_page_names_its_controls_in_the_language_of_the_interface() {
        use gpui::{px, size, TestAppContext, VisualTestContext, WeakEntity, Window};

        use crate::locale::Locale;

        let mut app = TestAppContext::single();
        app.set_global(UiServices::in_memory());
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        app.set_global(Locale::from_system_tags(["fr-FR"]));
        let window = app.open_window(size(px(1280.0), px(900.0)), |_, cx| {
            let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
            view.select(SettingsCategory::Appearance, cx);
            view
        });
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.simulate_accessibility_activation();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
        let tree = cx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("a screen reader is attached");
        for name in [
            "Verre sombre",
            "Opacité de la fenêtre",
            "Mode opaque",
            "Matière du flou",
            "Grand mixeur",
        ] {
            assert!(
                tree.contains(&format!("\"label\": \"{name}\"")),
                "{name} is not named: {tree}"
            );
        }
        for english in ["Dark Glass", "Window opacity", "Large mixer"] {
            assert!(
                !tree.contains(&format!("\"label\": \"{english}\"")),
                "{english} is still named in English"
            );
        }
    }
}
