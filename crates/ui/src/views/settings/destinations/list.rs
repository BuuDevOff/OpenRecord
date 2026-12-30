//! The list of configured destinations: one row per destination with its
//! platform, protocol and server, an on/off switch, Edit, and Remove with
//! an inline confirmation.

use crate::views::settings::page::{section_title, settings_panel};
use gpui::{
    div, prelude::*, AnyElement, Context, Div, FontWeight, Hsla, KeyDownEvent, Role, SharedString,
    Stateful, Toggled,
};
use openrecord_domain::platform::PlatformInfo;
use openrecord_domain::stream::{addressed_plugin, Destination};

use super::catalog::{find_in, name_of, UNKNOWN_PLATFORM};
use super::form::{automatic_endpoint, protocol_label};
use super::{current_persistence_note, services, Flow, NO_STORAGE};
use crate::components::{button, platform_badge, toggle, ButtonKind, SWITCH_RADIUS};
use crate::locale::{current, say, say_with, Key};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::settings::page::{
    column, error_note, header_with_action, page_header, page_note, Page,
};
use crate::views::settings::{SettingsCategory, SettingsView};

/// Height of a destination row.
const ROW_HEIGHT: f32 = 56.0;
/// Side of the platform badge in a row.
const BADGE: f32 = 32.0;

/// The server a destination streams to, as the list shows it.
fn server_text(platform: &PlatformInfo, destination: &Destination) -> String {
    match &destination.ingest_url {
        Some(url) => url.clone(),
        None => automatic_endpoint(platform, destination.protocol).map_or_else(
            || say(Key::DestNoServer).to_owned(),
            |endpoint| say_with(Key::DestAutomaticServer, &[("url", endpoint.url)]),
        ),
    }
}

impl SettingsView {
    /// The Destinations page in its current state.
    pub(in crate::views::settings) fn render_destinations(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        self.refresh_listing(cx);
        match self.destinations.flow {
            Flow::List => self.render_list(palette, cx).into_any_element(),
            Flow::Picker(_) => self.render_picker(palette, cx).into_any_element(),
            Flow::Form(_) => self.render_form(palette, cx).into_any_element(),
        }
    }

    /// The Add a destination button, the page's main action.
    fn add_button(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Stateful<Div> {
        let focus = self.focus.get("add-destination", 0, cx);
        self.focusable(
            button(
                "add-destination",
                say(Key::DestAdd),
                ButtonKind::Primary,
                false,
                palette,
            ),
            &focus,
            radius::MD,
            palette,
        )
        .on_click(cx.listener(|view, _, _, cx| view.open_picker(cx)))
    }

    fn render_list(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Page {
        let category = SettingsCategory::Destinations;
        let header = page_header(
            category.label_in(current()),
            category.summary_in(current()),
            palette,
        );
        let mut page = column();
        if services(cx).is_none() {
            return page.child(header).child(error_note(
                "destinations-error",
                say(NO_STORAGE),
                palette,
            ));
        }
        let destinations = match &self.destinations.listing.read {
            // The first read has not answered yet, for a frame or so.
            None => {
                return page
                    .child(header)
                    .child(page_note(current_persistence_note(cx), palette));
            }
            Some(Err(error)) => {
                return page.child(header).child(error_note(
                    "destinations-error",
                    say_with(Key::DestUnreadable, &[("error", &error.to_string())]),
                    palette,
                ));
            }
            Some(Ok(destinations)) => destinations.clone(),
        };
        // One Add button: in the header, or in the empty list.
        page = if destinations.is_empty() {
            page.child(header)
        } else {
            page.child(header_with_action(header, self.add_button(palette, cx)))
        };
        page = page.wide(page_note(current_persistence_note(cx), palette));
        if let Some(notice) = &self.destinations.notice {
            page = page.wide(error_note("destinations-notice", notice.said(), palette));
        }
        let panel = if destinations.is_empty() {
            settings_panel(palette)
                .child(section_title(say(Key::DestYours), None, palette))
                .child(
                    div()
                        .text_color(palette.text_muted)
                        .child(say(Key::DestNone)),
                )
                .child(div().flex().child(self.add_button(palette, cx)))
        } else {
            let enabled = destinations.iter().filter(|d| d.enabled).count();
            let meta = say_with(
                Key::DestCount,
                &[
                    ("count", &destinations.len().to_string()),
                    ("enabled", &enabled.to_string()),
                ],
            );
            let mut rows = div()
                .id("destination-list")
                .role(Role::List)
                .aria_label(say(Key::DestYours))
                .flex()
                .flex_col()
                .gap(px(2.0));
            for destination in &destinations {
                rows = rows.child(self.destination_row(destination, palette, cx));
            }
            settings_panel(palette)
                .child(section_title(
                    say(Key::DestYours),
                    Some(meta.into()),
                    palette,
                ))
                .child(rows)
        };
        page.child(panel).child(self.upload_panel(palette, cx))
    }

    fn destination_row(
        &mut self,
        destination: &Destination,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let platform = find_in(self.catalog, &destination.platform)
            .copied()
            .unwrap_or(UNKNOWN_PLATFORM);
        let id = destination.id;
        let raw = id.get();
        let channel: SharedString = destination.channel.clone().into();
        let address = destination.ingest_url.as_deref();
        let detail = match address.and_then(addressed_plugin) {
            Some(plugin) => format!("{} · {plugin}", name_of(&platform)),
            None => format!(
                "{} · {} · {}",
                name_of(&platform),
                protocol_label(destination.protocol),
                server_text(&platform, destination)
            ),
        };
        let edit_focus = self.focus.get("edit-destination", raw, cx);
        let remove_focus = self.focus.get("remove-destination", raw, cx);
        let confirming = self.destinations.confirm_remove == Some(id);
        let switch = self.destination_switch(destination, &channel, palette, cx);
        let edit = self
            .focusable(
                button(
                    ("edit-destination", raw),
                    say(Key::DestEdit),
                    ButtonKind::Secondary,
                    false,
                    palette,
                ),
                &edit_focus,
                radius::MD,
                palette,
            )
            .aria_label(say_with(Key::DestEditName, &[("channel", &channel)]))
            .on_click(cx.listener(move |view, _, _, cx| view.open_edit(id, cx)));
        let remove = self
            .focusable(
                button(
                    ("remove-destination", raw),
                    say(Key::DestRemove),
                    ButtonKind::Secondary,
                    false,
                    palette,
                ),
                &remove_focus,
                radius::MD,
                palette,
            )
            .aria_label(say_with(Key::DestRemoveName, &[("channel", &channel)]))
            .on_click(cx.listener(move |view, _, _, cx| view.ask_remove(id, cx)));
        let main = div()
            .flex()
            .items_center()
            .gap(px(spacing::M))
            .h(px(ROW_HEIGHT))
            .px(px(spacing::M))
            .child(platform_badge(&platform, BADGE))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(channel.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(font_size::CAPTION))
                            // Faint text is too light on the selected fill.
                            .text_color(if confirming {
                                palette.text_muted
                            } else {
                                palette.text_faint
                            })
                            .truncate()
                            .child(detail),
                    ),
            )
            .child(switch)
            .child(edit)
            .child(remove);
        let row = div()
            .id(("destination", raw))
            .role(Role::ListItem)
            .aria_label(channel.clone())
            .flex()
            .flex_col()
            .rounded(px(radius::MD))
            .child(main);
        if confirming {
            let confirmation = self.remove_confirmation(destination, &platform, palette, cx);
            row.bg(palette.selected).child(confirmation)
        } else {
            let hover = palette.raised;
            row.hover(move |style| style.bg(hover))
        }
    }

    /// The switch turning the destination on or off.
    fn destination_switch(
        &mut self,
        destination: &Destination,
        channel: &str,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let id = destination.id;
        let raw = id.get();
        let focus = self.focus.get("destination-switch", raw, cx);
        self.focusable(
            toggle(("destination-switch", raw), destination.enabled, palette)
                .role(Role::Switch)
                .aria_label(say_with(Key::ChannelSwitchName, &[("channel", channel)]))
                .aria_toggled(if destination.enabled {
                    Toggled::True
                } else {
                    Toggled::False
                }),
            &focus,
            SWITCH_RADIUS,
            palette,
        )
        .on_click(cx.listener(move |view, _, _, cx| view.toggle_destination(id, cx)))
    }

    /// The strip under a row asking to confirm its removal. Keep comes
    /// first and takes the focus; Escape keeps too.
    fn remove_confirmation(
        &mut self,
        destination: &Destination,
        platform: &PlatformInfo,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let id = destination.id;
        let raw = id.get();
        let keep_focus = self.focus.get("keep-destination", raw, cx);
        let confirm_focus = self.focus.get("confirm-remove-destination", raw, cx);
        let keep = self
            .focusable(
                button(
                    ("keep-destination", raw),
                    say(Key::DestKeep),
                    ButtonKind::Secondary,
                    false,
                    palette,
                ),
                &keep_focus,
                radius::MD,
                palette,
            )
            .on_click(cx.listener(|view, _, _, cx| view.keep_destination(cx)));
        let confirm = self
            .focusable(
                button(
                    ("confirm-remove-destination", raw),
                    say(Key::DestRemove),
                    ButtonKind::Danger,
                    false,
                    palette,
                ),
                &confirm_focus,
                radius::MD,
                palette,
            )
            .on_click(cx.listener(move |view, _, _, cx| view.remove_destination(id, cx)));
        div()
            .id(("remove-confirmation", raw))
            .flex()
            .items_center()
            .gap(px(spacing::M))
            .px(px(spacing::M))
            .pb(px(spacing::M))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    view.keep_destination(cx);
                }
            }))
            .child(
                div()
                    .id(("remove-question", raw))
                    .role(Role::Alert)
                    .flex_1()
                    .min_w_0()
                    .child(say_with(
                        Key::DestRemoveQuestion,
                        &[
                            ("channel", &destination.channel),
                            ("platform", name_of(platform)),
                        ],
                    )),
            )
            .child(keep)
            .child(confirm)
    }
}

/// A transparent version of `color`, for borders that only show on focus.
pub(super) fn transparent(color: Hsla) -> Hsla {
    Hsla { a: 0.0, ..color }
}
