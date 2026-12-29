//! The line of the mixer's header that says who the user hears and where,
//! with the one button that stops it all, and the button that adds a
//! source (ADR-0427).
//!
//! It is a view of its own, told by the strips when what is heard changes
//! ([`MixerEvent::Listening`]) and never by their meters, so it is drawn
//! again only then. It stays when the mixer is folded or shows the patch
//! bay: whoever hears themself can always stop it there.

use gpui::{
    div, prelude::*, ClickEvent, Context, Div, Entity, FocusHandle, KeyDownEvent, Render, Role,
    SharedString, Stateful, Window,
};
use openrecord_application::ports::audio_inputs::{InputOffer, InputOffers};
use openrecord_domain::audio_routing::{NodeRef, RoutingDocument};

use super::devices::{
    all_devices, listening_devices, listening_lines, DeviceWatch, Listed, StripAction,
};
use super::draw::{keep_focus, reachable};
use super::panel::{MixerEvent, MixerPanel};
use super::pick::{note_bounds, ButtonBounds, Did, Line, PickMenu};
use super::rows::StripRow;
use crate::components::{chevron, ghost_button, icon, pointer_tooltip, IconName, GHOST_HEIGHT};
use crate::locale::{self, fill, text, Key, Language};
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, icon_size, line_height, px, spacing};
use crate::views::settings::audio_choices::{missing, offer_name, InputEdit};

/// Names said before the others are counted.
const NAMES: usize = 2;
/// The widest a device's name is said beside who is heard.
const PLACE: f32 = 240.0;

/// Who the user hears, in words.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Listening {
    /// Whether anything is listened to.
    pub(super) on: bool,
    /// Whether nothing can be heard: the device is not there.
    pub(super) trouble: bool,
    /// The whole sentence, for the tooltip and the menu.
    pub(super) said: SharedString,
    /// The sentence in two parts, who and where: the first is cut before
    /// the second when room is short.
    parts: [SharedString; 2],
    /// The same in the fewest words, one above the other.
    short: [SharedString; 2],
}

/// `names`, the first ones said and the others counted.
fn names_said(names: &[&str], language: Language) -> String {
    let shown = names.len().min(if names.len() > NAMES { 1 } else { NAMES });
    let first = names[..shown].join(", ");
    let more = names.len() - shown;
    if more == 0 {
        return first;
    }
    let slots = [("names", first.as_str()), ("count", &more.to_string())];
    fill(Key::ListenMore, language, &slots)
}

/// Who is heard among `strips`, in `language`.
pub(super) fn listening(
    document: &RoutingDocument,
    strips: &[StripRow],
    watch: &DeviceWatch,
    language: Language,
) -> Listening {
    let listed = |wanted: &dyn Fn(&StripRow) -> bool| -> Vec<&str> {
        let rows = strips.iter().filter(|row| wanted(row));
        rows.map(|row| row.name.as_ref()).collect()
    };
    let is_input = |row: &StripRow| matches!(row.node, NodeRef::Input(_));
    // The sources, or what is soloed or drawn when none feeds it.
    let mut heard = listed(&|row| is_input(row) && row.routes.heard);
    if heard.is_empty() {
        heard = listed(&|row| row.routes.heard);
    }
    let silent = listed(&|row| row.listened);
    if heard.is_empty() && silent.is_empty() {
        let said = SharedString::from(text(Key::ListenOff, language));
        return Listening {
            parts: [said.clone(), SharedString::default()],
            short: [said.clone(), SharedString::default()],
            said,
            ..Listening::default()
        };
    }
    let (device, gone) = listening_devices(document, watch, language);
    let whole = |said: String| {
        let said = SharedString::from(said);
        (said.clone(), [said, SharedString::default()])
    };
    let (said, parts, short) = if gone {
        let (said, parts) = whole(fill(Key::ListenGone, language, &[("device", &device)]));
        (
            said,
            parts,
            [device, text(Key::ListenGoneShort, language).into()],
        )
    } else if heard.is_empty() {
        let names = names_said(&silent, language);
        let (said, parts) = whole(fill(Key::ListenMuted, language, &[("names", &names)]));
        (
            said,
            parts,
            [names, text(Key::SimpleMuted, language).into()],
        )
    } else {
        let names = names_said(&heard, language);
        let who = fill(Key::ListenWho, language, &[("names", &names)]);
        let place = fill(Key::ListenWhere, language, &[("device", &device)]);
        let said = format!("{who} {place}").into();
        (said, [who.into(), place.into()], [names, device])
    };
    Listening {
        on: true,
        trouble: gone,
        said,
        parts,
        short: short.map(SharedString::from),
    }
}

impl MixerPanel {
    /// Say again who is heard, and tell the header when it changed.
    pub(super) fn show_listening(&mut self, cx: &mut Context<'_, Self>) {
        let Some(document) = &self.document else {
            return;
        };
        let now = listening(document, &self.strips, &self.devices, locale::language(cx));
        if now != self.listening {
            self.listening = now;
            cx.emit(MixerEvent::Listening);
        }
    }
}

/// Which menu of the line is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Menu {
    /// Where the user listens.
    Devices,
    /// The sources to add.
    Add,
}

/// How much room the header gives the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Room {
    /// Every word.
    #[default]
    Wide,
    /// Who and where one above the other, and shorter buttons: a mixer
    /// that is narrow, or in the rail.
    Short,
    /// Headphones alone, whose menu says who is heard and stops it.
    Icon,
}

/// The listening line and the Add button.
pub(in crate::views::production) struct ListenBar {
    mixer: Entity<MixerPanel>,
    room: Room,
    shown: Listening,
    menu: Option<(Menu, PickMenu<StripAction>)>,
    state_focus: FocusHandle,
    stop_focus: FocusHandle,
    add_focus: FocusHandle,
    state_button: ButtonBounds,
    add_button: ButtonBounds,
    pending_focus: Option<FocusHandle>,
}

impl std::fmt::Debug for ListenBar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListenBar")
            .field("shown", &self.shown)
            .finish_non_exhaustive()
    }
}

/// The sources that can be added, by what they are.
fn add_lines(
    document: &RoutingDocument,
    listed: Option<&Result<InputOffers, String>>,
    language: Language,
) -> Vec<Line<StripAction>> {
    let said = |key| SharedString::from(text(key, language));
    let mut lines = Vec::new();
    match listed {
        None => lines.push(Line::Note(said(Key::StripDeviceReading))),
        Some(Err(error)) => lines.push(Line::Note(error.clone().into())),
        Some(Ok(offers)) => {
            let mut group = |title, offers: &[InputOffer]| {
                let mut offers = missing(offers, document).peekable();
                if offers.peek().is_some() {
                    lines.push(Line::Section(said(title)));
                }
                for offer in offers {
                    let name = offer_name(offer, language);
                    let edit = InputEdit::Add(name.clone(), offer.kind.clone());
                    lines.push(Line::act(name, StripAction::Edit(edit)));
                }
            };
            group(Key::MixerAddDevices, &offers.devices);
            group(Key::MixerAddApplications, &offers.applications);
            group(Key::MixerAddPlugins, &offers.plugins);
        }
    }
    if !lines.is_empty() {
        lines.push(Line::Separator);
    }
    lines.push(Line::act(
        text(Key::MixerAddMore, language),
        StripAction::AllDevices,
    ));
    lines
}

impl ListenBar {
    /// The line over the strips of `mixer`.
    pub(in crate::views::production) fn new(
        mixer: Entity<MixerPanel>,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        cx.subscribe(&mixer, |bar, mixer, event: &MixerEvent, cx| {
            if *event == MixerEvent::Listening {
                bar.shown = mixer.read(cx).listening.clone();
                cx.notify();
            }
        })
        .detach();
        let stop = || cx.focus_handle().tab_stop(true);
        Self {
            room: Room::default(),
            shown: mixer.read(cx).listening.clone(),
            menu: None,
            state_focus: stop(),
            stop_focus: stop(),
            add_focus: stop(),
            state_button: ButtonBounds::default(),
            add_button: ButtonBounds::default(),
            pending_focus: None,
            mixer,
        }
    }

    /// How much room the line has.
    pub(super) fn set_room(&mut self, room: Room, cx: &mut Context<'_, Self>) {
        if self.room != room {
            self.room = room;
            cx.notify();
        }
    }

    /// What the line says.
    #[cfg(test)]
    pub(super) fn shown(&self) -> &Listening {
        &self.shown
    }

    fn lines(&self, which: Menu, listed: &Listed, cx: &gpui::App) -> Vec<Line<StripAction>> {
        let language = locale::language(cx);
        let Some(document) = &self.mixer.read(cx).document else {
            return Vec::new();
        };
        match which {
            Menu::Add => add_lines(document, listed.offers.as_ref(), language),
            Menu::Devices => {
                let mut lines = if self.shown.on {
                    let stop = text(Key::ListenStop, language);
                    vec![
                        Line::Note(self.shown.said.clone()),
                        Line::act(stop, StripAction::StopListening),
                        Line::Separator,
                    ]
                } else {
                    vec![Line::Note(text(Key::ListenHelp, language).into())]
                };
                lines.extend(listening_lines(document, listed, language));
                lines.push(Line::Separator);
                lines.push(all_devices(language));
                lines
            }
        }
    }

    fn toggle(&mut self, which: Menu, cx: &mut Context<'_, Self>) {
        if self.menu.as_ref().is_some_and(|(open, _)| *open == which) {
            self.close(true, cx);
            return;
        }
        let lines = self.lines(which, &Listed::default(), cx);
        if lines.is_empty() {
            return;
        }
        let menu = PickMenu::new(lines, cx);
        self.pending_focus = Some(menu.focus.clone());
        self.menu = Some((which, menu));
        let add = which == Menu::Add;
        let read = self.mixer.read(cx).list_devices(add, !add, cx);
        cx.spawn(async move |this, cx| {
            let listed = read.await;
            this.update(cx, |bar, cx| {
                let lines = bar.lines(which, &listed, cx);
                if let Some((_, menu)) = bar.menu.as_mut().filter(|(open, _)| *open == which) {
                    menu.set(lines);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn close(&mut self, refocus: bool, cx: &mut Context<'_, Self>) {
        if let Some((which, _)) = self.menu.take() {
            if refocus {
                self.pending_focus = Some(match which {
                    Menu::Devices => self.state_focus.clone(),
                    Menu::Add => self.add_focus.clone(),
                });
            }
            cx.notify();
        }
    }

    fn did(&mut self, did: Option<Did<StripAction>>, _: &mut Window, cx: &mut Context<'_, Self>) {
        match did {
            Some(Did::Stayed) => cx.notify(),
            Some(Did::Closed) => self.close(true, cx),
            None => self.close(false, cx),
            Some(Did::Chose(action)) => {
                self.close(true, cx);
                self.mixer
                    .update(cx, |mixer, cx| mixer.do_device_action(action, cx));
            }
        }
    }

    fn menu_view(
        &self,
        which: Menu,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let (_, menu) = self.menu.as_ref().filter(|(open, _)| *open == which)?;
        let (selector, name, button) = match which {
            Menu::Devices => ("mixer-listen-menu", Key::ListenMenu, &self.state_button),
            Menu::Add => ("mixer-add-menu", Key::MixerAddSourceName, &self.add_button),
        };
        Some(menu.render(
            selector,
            text(name, locale::language(cx)),
            button,
            palette,
            window,
            cx,
            |bar| bar.menu.as_mut().map(|(_, menu)| menu),
            Self::did,
        ))
    }

    /// The words of the line, for the room there is.
    fn words(&self, palette: &Palette) -> Option<Div> {
        let shown = &self.shown;
        let place = |words: &SharedString| {
            div()
                .debug_selector(|| "mixer-listen-where".to_owned())
                .min_w(px(0.0))
                .truncate()
                .child(words.clone())
        };
        match self.room {
            Room::Icon => None,
            Room::Wide => {
                let [who, device] = &shown.parts;
                let who = div().min_w(px(0.0)).truncate().child(who.clone());
                let line = div().flex().min_w(px(0.0)).gap(px(spacing::XS));
                Some(if device.is_empty() {
                    line.child(who)
                } else {
                    // Who is heard is cut before the device.
                    line.child(who)
                        .child(place(device).flex_none().max_w(px(PLACE)))
                })
            }
            Room::Short => {
                let [who, device] = &shown.short;
                let color = if shown.trouble {
                    palette.error_text
                } else {
                    palette.text_muted
                };
                let lines = div()
                    .flex()
                    .flex_col()
                    .min_w(px(0.0))
                    .text_size(px(font_size::CAPTION))
                    .line_height(px(line_height::CAPTION))
                    .child(div().truncate().child(who.clone()));
                Some(if device.is_empty() {
                    lines
                } else {
                    lines.child(place(device).text_color(color))
                })
            }
        }
    }

    /// Who is heard, a button that opens where.
    fn state(
        &self,
        keyboard: bool,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let language = locale::language(cx);
        let shown = &self.shown;
        let menu = self.menu_view(Menu::Devices, palette, window, cx);
        let (name, color) = if shown.trouble {
            (IconName::Warning, palette.error_text)
        } else if shown.on {
            (IconName::Headphones, palette.accent_text)
        } else {
            (IconName::Headphones, palette.text_muted)
        };
        let slots = [("state", shown.said.as_ref())];
        let button = ghost_button("mixer-listen", false, false, palette)
            .debug_selector(|| "mixer-listen".to_owned())
            .role(Role::Button)
            .aria_label(fill(Key::ListenMenuName, language, &slots))
            .aria_expanded(menu.is_some())
            .flex_shrink(1.0)
            .min_w(px(0.0))
            .justify_start()
            // Two lines of words, one above the other.
            .when(self.room == Room::Short, |button| button.h_auto().min_h(px(GHOST_HEIGHT)))
            .when(shown.on, |button| button.text_color(palette.text))
            .on_click(cx.listener(|bar, _: &ClickEvent, _, cx| bar.toggle(Menu::Devices, cx)))
            .on_key_down(cx.listener(|bar, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "down" && bar.menu.is_none() {
                    bar.toggle(Menu::Devices, cx);
                    cx.stop_propagation();
                }
            }))
            .child(note_bounds(&self.state_button))
            .child(icon(name, icon_size::MD, color))
            .children(self.words(palette))
            .when(self.room == Room::Wide, |button| {
                button.child(chevron(true, icon_size::SM, palette.text_muted))
            });
        let button = reachable(
            keep_focus(button),
            &self.state_focus,
            keyboard,
            palette,
            window,
        );
        match menu {
            Some(menu) => button.child(menu),
            // The words may be cut in a narrow mixer.
            None => pointer_tooltip(
                button,
                "mixer-listen-tip",
                shown.said.clone(),
                palette,
                window,
                cx,
            ),
        }
    }
}

impl Render for ListenBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        if let Some(focus) = self.pending_focus.take() {
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        let palette = cx.global::<Appearance>().settings.palette();
        let language = locale::language(cx);
        let row = div()
            .flex()
            .flex_1()
            .min_w(px(0.0))
            .items_center()
            .gap(px(spacing::S));
        // Nothing to hear before the routing was read, or without one.
        if self.mixer.read(cx).document.is_none() {
            return row;
        }
        let keyboard = window.last_input_was_keyboard();
        let state = self.state(keyboard, &palette, window, cx);
        let stop = (self.shown.on && self.room != Room::Icon).then(|| {
            let button = ghost_button("mixer-listen-stop", true, false, &palette)
                .debug_selector(|| "mixer-listen-stop".to_owned())
                .aria_label(text(Key::ListenStopName, language))
                .on_click(cx.listener(|bar, _: &ClickEvent, _, cx| {
                    // The button goes with what it stops.
                    bar.pending_focus = Some(bar.state_focus.clone());
                    bar.mixer.update(cx, MixerPanel::stop_listening);
                }))
                .child(text(
                    if self.room == Room::Wide {
                        Key::ListenStop
                    } else {
                        Key::ListenStopShort
                    },
                    language,
                ));
            reachable(
                keep_focus(button),
                &self.stop_focus,
                keyboard,
                &palette,
                window,
            )
        });
        let menu = self.menu_view(Menu::Add, &palette, window, cx);
        let add = ghost_button("mixer-add", menu.is_some(), false, &palette)
            .debug_selector(|| "mixer-add".to_owned())
            .aria_label(text(Key::MixerAddSourceName, language))
            .aria_expanded(menu.is_some())
            .on_click(cx.listener(|bar, _: &ClickEvent, _, cx| bar.toggle(Menu::Add, cx)))
            .child(note_bounds(&self.add_button))
            .child(icon(IconName::Plus, icon_size::SM, palette.text_muted))
            .when(self.room == Room::Wide, |add| {
                add.child(text(Key::MixerAddSource, language))
            });
        let add =
            reachable(keep_focus(add), &self.add_focus, keyboard, &palette, window).children(menu);
        row.child(
            div()
                .flex()
                .flex_1()
                .min_w(px(0.0))
                .items_center()
                .gap(px(spacing::XS))
                .child(state)
                .children(stop),
        )
        .child(add)
    }
}
