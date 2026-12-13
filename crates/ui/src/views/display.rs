//! Display tab: theme and glass settings, applied live (TASK.md 11.2, 11.8).

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, AnyElement, App, BoxShadow, Context, Div,
    ElementId, FontWeight, SharedString,
};

use super::shell::Shell;
use crate::components::{
    glass_panel, rim, section_header, segmented, sheen, slider, toggle, OnChange,
};
use crate::services::{Persistence, UiServices};
use crate::theme::{BlurMaterial, Palette, ThemeKind, ThemeSettings};
use crate::tokens::{self, font_size, px, radius, spacing, with_alpha};

/// Render the Display tab.
pub fn render(shell: &Shell, palette: &Palette, cx: &mut Context<'_, Shell>) -> AnyElement {
    let settings = *shell.settings();

    let mut cards = div().flex().gap(px(spacing::M));
    for kind in ThemeKind::ALL {
        cards = cards.child(theme_card(kind, settings, palette).on_click(cx.listener(
            move |shell, _, window, cx| {
                shell.update_settings(|settings| settings.theme = kind, window, cx);
            },
        )));
    }

    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(spacing::XL))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(spacing::XS))
                .child(
                    div()
                        .text_size(px(font_size::HEADING))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Display"),
                )
                .child(
                    div()
                        .text_color(palette.text_muted)
                        .child(saving_note(preferences_persistence(cx))),
                )
                .children(shell.preferences_error().map(|error| {
                    div()
                        .id("display-preferences-error")
                        .text_color(palette.error_text)
                        .child(SharedString::from(error.to_owned()))
                })),
        )
        .child(
            glass_panel(palette)
                .child(section_header("Theme", None, palette))
                .child(cards),
        )
        .child(glass_section(shell, palette, cx))
        .into_any_element()
}

/// Where the composition root keeps the appearance settings.
pub(super) fn preferences_persistence(cx: &App) -> Persistence {
    cx.try_global::<UiServices>()
        .map_or(Persistence::Memory, |services| {
            services.preferences_persistence
        })
}

/// What happens to the settings once changed, said under the title and on
/// the General settings page.
pub(super) fn saving_note(persistence: Persistence) -> &'static str {
    match persistence {
        Persistence::Saved => {
            "Changes apply live and are saved for the next time Open Record starts."
        }
        Persistence::Memory => {
            "Changes apply live. In this session they are kept in memory and return to \
             their defaults when Open Record closes."
        }
    }
}

/// The glass settings: opacity, blur, glow and the opaque fallback.
fn glass_section(shell: &Shell, palette: &Palette, cx: &mut Context<'_, Shell>) -> Div {
    let settings = *shell.settings();
    let on_opacity = Shell::settings_callback(cx, |settings, value| {
        settings.window_opacity = value;
    });
    let on_glow = Shell::settings_callback(cx, |settings, value| settings.glow = value);
    let on_light = Shell::settings_callback(cx, |settings, value| settings.light = value);
    let on_blur = Shell::settings_callback(cx, |settings, value| settings.blur = value);
    let on_material: OnChange<usize> = Shell::settings_callback(cx, |settings, index: usize| {
        settings.material = BlurMaterial::ALL[index];
    });
    let material_labels: Vec<SharedString> = BlurMaterial::ALL
        .iter()
        .map(|material| material.label().into())
        .collect();
    let material_index = BlurMaterial::ALL
        .iter()
        .position(|material| *material == settings.material)
        .unwrap_or_default();

    glass_panel(palette)
        .child(section_header("Glass", None, palette))
        .child(setting_row(
            "Window opacity",
            "How much of the desktop shows through the window background.",
            slider(
                "opacity",
                settings.window_opacity,
                &shell.opacity_focus,
                palette,
                &on_opacity,
            ),
            palette,
        ))
        .child(setting_row(
            "Background blur",
            "0 = crisp transparency. Above 0 the system blurs what is behind; \
             Windows fixes that blur radius. Higher values add a frost veil \
             that evens out the light and dark of the backdrop.",
            slider("blur", settings.blur, &shell.blur_focus, palette, &on_blur),
            palette,
        ))
        .child(setting_row(
            "Blur material",
            "Acrylic blurs the windows behind; Mica takes its tint from the \
             wallpaper only (Windows 11; Acrylic elsewhere).",
            segmented(
                "material",
                &material_labels,
                material_index,
                palette,
                &on_material,
            )
            .into_any_element(),
            palette,
        ))
        .child(setting_row(
            "Ambient light",
            "Coloured light behind the glass and the reflections along its \
             edges. 0 turns both off; a faint rim stays.",
            slider(
                "light",
                settings.light,
                &shell.light_focus,
                palette,
                &on_light,
            ),
            palette,
        ))
        .child(setting_row(
            "Glow intensity",
            "Violet halo around active controls. Light and steady by default.",
            slider("glow", settings.glow, &shell.glow_focus, palette, &on_glow),
            palette,
        ))
        .child(switch_row(
            ("Opaque mode", "opaque"),
            "Solid surfaces instead of glass. Automatic detection of the system \
             transparency setting is not wired yet.",
            settings.opaque,
            |settings| settings.opaque = !settings.opaque,
            palette,
            cx,
        ))
        .child(switch_row(
            ("Opaque canvases", "opaque-canvases"),
            "The preview canvases stay solid, so the desktop never shows \
             through them. Turn off to see through them like the rest.",
            settings.opaque_canvases,
            |settings| settings.opaque_canvases = !settings.opaque_canvases,
            palette,
            cx,
        ))
}

/// A setting row with a switch, `(title, id)`, that is `on` and calls
/// `flip` on the settings when pressed.
fn switch_row(
    (title, id): (&'static str, &'static str),
    description: &str,
    on: bool,
    flip: fn(&mut ThemeSettings),
    palette: &Palette,
    cx: &mut Context<'_, Shell>,
) -> Div {
    setting_row(
        title,
        description,
        toggle(id, on, palette)
            .on_click(cx.listener(move |shell, _, window, cx| {
                shell.update_settings(flip, window, cx);
            }))
            .into_any_element(),
        palette,
    )
}

fn setting_row(title: &str, description: &str, control: AnyElement, palette: &Palette) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(spacing::L))
        .py(px(spacing::XS))
        .child(
            div()
                .w(px(320.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .child(title.to_owned()),
                )
                .child(
                    div()
                        .text_size(px(font_size::CAPTION))
                        .text_color(palette.text_faint)
                        .child(description.to_owned()),
                ),
        )
        .child(div().flex_1().max_w(px(460.0)).child(control))
}

/// A clickable preview of `kind` rendered with the current glass settings.
fn theme_card(kind: ThemeKind, current: ThemeSettings, palette: &Palette) -> gpui::Stateful<Div> {
    let preview = ThemeSettings {
        theme: kind,
        ..current
    }
    .palette();
    let selected = current.theme == kind;
    let swatch =
        div()
            .w(px(220.0))
            .h(px(110.0))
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
                            .w(px(130.0))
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
        card.border_color(palette.border)
    }
}
