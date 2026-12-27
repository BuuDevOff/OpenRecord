//! The welcome (ADR-0373): the first steps in Open Record, in place of the
//! tabs. The theme, a short tour of the studio, then the channels. It shows
//! by itself once on a computer, and again from Settings > General.
//!
//! Before them comes one question: may reports and statistics be sent
//! (ADR-0377). It has two buttons alike, and nothing else leaves it: neither
//! Enter nor Escape answers. It comes back until it is answered, alone where
//! the steps were seen, and never again after.
//!
//! An alpha or a beta opens only while the three are allowed (ADR-0380).
//! After a no, and whenever one is turned off, a page in place of the tabs
//! says so, with the same yes and a button that quits.
//!
//! Every page after it can be passed, and all of them at once. It keeps
//! nothing of its own: the theme is the shell's, the answer that of the
//! Privacy page, and the channels are those of the Accounts page, whose view
//! draws their rows.

use gpui::{
    div, prelude::*, AnyElement, App, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight,
    KeyDownEvent, Render, Role, SharedString, Toggled, WeakEntity, Window,
};

use openrecord_application::ports::telemetry_consent::TelemetryConsent;

use super::settings::statistics_choices::PRIVACY_PAGE;
use super::settings::telemetry_consent::{access_closed, needs_telemetry};
use super::settings::SettingsView;
use super::shell::Shell;
use crate::components::{
    button, glass_panel, icon, mini_studio, motion, steps, tab_stop, ButtonKind, IconName,
    StudioPart,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::{Appearance, Palette, ThemeKind, ThemeSettings};
use crate::tokens::{font_size, icon_size, line_height, px, radius, spacing};

/// Widest the pages are drawn.
const WIDTH: f32 = 880.0;
/// Tallest they are, so that the buttons stay near what they act on.
const HEIGHT: f32 = 580.0;
/// Width of the studio in small on a theme's card.
const CARD_STUDIO: f32 = 372.0;
/// Its width on a page of the tour, and the width of the words beside it.
const TOUR_STUDIO: f32 = 520.0;
const WORDS: f32 = 300.0;
/// Width of the names of what may be sent, and of each answer.
const NAMES: f32 = 230.0;
const ANSWER: f32 = 220.0;

/// A page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    /// May reports and statistics be sent?
    Question,
    Theme,
    /// A part of the studio, with its name and what is done there.
    Tour(StudioPart, Key, Key),
    Channels,
}

/// The pages in their order. The channels are last: pasting a key goes on in
/// Settings.
const PAGES: [Page; 7] = [
    Page::Question,
    Page::Theme,
    Page::Tour(
        StudioPart::Scenes,
        Key::WelcomeScenes,
        Key::WelcomeScenesHelp,
    ),
    Page::Tour(StudioPart::Mixer, Key::WelcomeSound, Key::WelcomeSoundHelp),
    Page::Tour(
        StudioPart::Transport,
        Key::WelcomeRecord,
        Key::WelcomeRecordHelp,
    ),
    Page::Tour(StudioPart::Channels, Key::WelcomeLive, Key::WelcomeLiveHelp),
    Page::Channels,
];

/// Where the steps start, past the question.
const THEME: usize = 1;

/// The three steps the pages make.
const STEPS: [Key; 3] = [
    Key::WelcomeStepTheme,
    Key::WelcomeStepTour,
    Key::WelcomeStepChannels,
];

impl Page {
    /// Its place in [`STEPS`].
    const fn step(self) -> usize {
        match self {
            Self::Question | Self::Theme => 0,
            Self::Tour(..) => 1,
            Self::Channels => 2,
        }
    }
}

/// The welcome closed: finished, or passed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct WelcomeClosed;

/// The welcome.
pub(super) struct Welcome {
    shell: WeakEntity<Shell>,
    /// Draws the rows of the channels, and signs in.
    settings: Entity<SettingsView>,
    /// The page shown, a place in [`PAGES`]; none while it is closed.
    at: Option<usize>,
    /// The steps were seen: the question shows alone.
    alone: bool,
    focus: FocusHandle,
}

impl EventEmitter<WelcomeClosed> for Welcome {}

impl Welcome {
    /// The welcome, open on a computer that never saw it, but in a safe
    /// start.
    pub(super) fn new(
        shell: WeakEntity<Shell>,
        settings: Entity<SettingsView>,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        cx.observe(&settings, |_, _, cx| cx.notify()).detach();
        let startup = cx
            .try_global::<UiServices>()
            .map(|services| &services.startup);
        let kept = startup
            .filter(|startup| !startup.mode.is_safe())
            .and_then(|startup| Some((startup.welcome.as_ref()?.seen(), startup.ask_telemetry)));
        let (first, alone) = match kept {
            Some((seen, true)) => (Some(0), seen),
            Some((false, false)) => (Some(THEME), false),
            Some((true, false)) | None => (None, false),
        };
        Self {
            shell,
            settings,
            at: first.or_else(asked_page),
            alone,
            focus: cx.focus_handle(),
        }
    }

    /// Whether it is in place of the tabs.
    pub(super) fn is_open(&self, cx: &App) -> bool {
        self.at.is_some() || access_closed(cx)
    }

    /// Whether it is open and holds the focus.
    pub(super) fn holds_focus(&self, window: &Window, cx: &App) -> bool {
        self.is_open(cx) && self.focus.contains_focused(window, cx)
    }

    /// Show the steps from the first one.
    pub(super) fn open(&mut self, cx: &mut Context<'_, Self>) {
        self.at = Some(THEME);
        cx.notify();
    }

    /// Close it, for good unless it is asked for.
    pub(super) fn close(&mut self, cx: &mut Context<'_, Self>) {
        if self.at.take().is_none() {
            return;
        }
        let kept = cx
            .try_global::<UiServices>()
            .and_then(|services| services.startup.welcome.clone());
        if let Some(kept) = kept {
            cx.background_executor()
                .spawn(async move {
                    if let Err(error) = kept.set_seen() {
                        tracing::warn!(%error, "the welcome will show again");
                    }
                })
                .detach();
        }
        cx.emit(WelcomeClosed);
        cx.notify();
    }

    /// Whether it shows the question, or the page that says that the app
    /// stays closed without a yes.
    fn asks(&self, cx: &App) -> bool {
        self.at.is_some_and(|at| PAGES[at] == Page::Question) || self.closed(cx)
    }

    /// Whether the app stays closed, past the question.
    fn closed(&self, cx: &App) -> bool {
        self.at.is_none_or(|at| PAGES[at] != Page::Question) && access_closed(cx)
    }

    /// Keep the answer to the question, then go on.
    fn answer(
        &mut self,
        consent: TelemetryConsent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let asked = self.at.is_some_and(|at| PAGES[at] == Page::Question);
        self.settings.update(cx, |settings, cx| {
            settings.answer_all_telemetry(consent, cx);
        });
        if asked && !self.alone {
            self.go(THEME, window, cx);
        } else if asked {
            self.close(cx);
        } else if self.at.is_none() {
            // What it hid is shown again as it was.
            cx.emit(WelcomeClosed);
        }
        cx.notify();
    }

    fn go(&mut self, to: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.at = Some(to);
        // The control that had it may be gone.
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The next page, or the end.
    fn next(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        match self.at {
            Some(at) if at + 1 < PAGES.len() => self.go(at + 1, window, cx),
            _ => self.close(cx),
        }
    }

    /// Tab goes round the controls, Enter goes on and Escape passes it all,
    /// but for the question.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        match event.keystroke.key.as_str() {
            "tab" if modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "escape" if !self.asks(cx) => self.close(cx),
            // On a control, Enter is that control's.
            "enter" if self.focus.is_focused(window) && !event.is_held && !self.asks(cx) => {
                self.next(window, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The two themes, each on the studio in small; a click wears it.
    fn themes(
        &self,
        settings: ThemeSettings,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let language = locale::language(cx);
        let mut cards = div()
            .id("welcome-themes")
            .role(Role::RadioGroup)
            .aria_label(text(Key::WelcomeTheme, language))
            .flex()
            .justify_between()
            .gap(px(spacing::L));
        for kind in ThemeKind::ALL {
            let chosen = settings.theme == kind;
            let look = ThemeSettings {
                theme: kind,
                ..settings
            }
            .palette();
            let (id, name) = match kind {
                ThemeKind::DarkGlass => ("welcome-dark", Key::WelcomeDark),
                ThemeKind::LightGlass => ("welcome-light", Key::WelcomeLight),
            };
            let shell = self.shell.clone();
            let card = div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .role(Role::RadioButton)
                .aria_label(text(name, language))
                .aria_toggled(if chosen {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(spacing::M))
                .p(px(spacing::L))
                .rounded(px(radius::LG))
                .border_1()
                .cursor_pointer()
                .map(|card| {
                    if chosen {
                        card.bg(palette.selected).border_color(palette.lit_edge)
                    } else {
                        card.bg(palette.panel)
                            .border_color(palette.border)
                            .hover(|card| card.border_color(palette.control_border))
                    }
                })
                .child(mini_studio(
                    format!("{id}-studio"),
                    &look,
                    CARD_STUDIO,
                    None,
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(spacing::S))
                        .h(px(line_height::TITLE))
                        .text_size(px(font_size::TITLE))
                        .font_weight(FontWeight::MEDIUM)
                        .children(
                            chosen
                                .then(|| icon(IconName::Check, icon_size::MD, palette.accent_text)),
                        )
                        .child(text(name, language)),
                )
                .on_click(move |_, window, cx| {
                    // The shell only goes away with its window.
                    let _ = shell.update(cx, |shell, cx| {
                        shell.update_settings(|settings| settings.theme = kind, window, cx);
                    });
                });
            cards = cards.child(tab_stop(card, id, radius::LG, palette, window, cx));
        }
        cards.into_any_element()
    }

    /// What the page `at` holds.
    fn page(
        &self,
        at: usize,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let language = locale::language(cx);
        match PAGES[at] {
            Page::Question => {
                question(false, needs_telemetry(cx), palette, language).into_any_element()
            }
            Page::Theme => {
                let settings = cx.global::<Appearance>().settings;
                div()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::XL))
                    .child(heading(
                        text(Key::WelcomeTheme, language),
                        text(Key::WelcomeThemeHelp, language),
                        palette,
                    ))
                    .child(self.themes(settings, palette, window, cx))
                    .into_any_element()
            }
            Page::Tour(part, name, help) => {
                let place = Self::tour_place(at, language);
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(spacing::XL))
                    .child(
                        div()
                            .w(px(WORDS))
                            .flex()
                            .flex_col()
                            .gap(px(spacing::M))
                            .child(
                                div()
                                    .id("welcome-place")
                                    .role(Role::Label)
                                    .aria_label(place.clone())
                                    .text_size(px(font_size::LABEL))
                                    .text_color(palette.accent_text)
                                    .child(place),
                            )
                            .child(heading(text(name, language), text(help, language), palette)),
                    )
                    .child(mini_studio(
                        "welcome-studio",
                        palette,
                        TOUR_STUDIO,
                        Some(part),
                    ))
                    .into_any_element()
            }
            Page::Channels => {
                let (signs_in, rows) = self.settings.update(cx, |settings, cx| {
                    settings.welcome_channels(palette, window, cx)
                });
                let help = if signs_in {
                    Key::WelcomeChannelsHelp
                } else {
                    Key::WelcomeKeysHelp
                };
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .gap(px(spacing::L))
                    .child(heading(
                        text(Key::WelcomeChannels, language),
                        text(help, language),
                        palette,
                    ))
                    .child(
                        div()
                            .id("welcome-channels")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(rows),
                    )
                    .into_any_element()
            }
        }
    }

    /// Which page of the tour the page `at` is.
    fn tour_place(at: usize, language: Language) -> SharedString {
        let tour = || PAGES.iter().filter(|page| page.step() == 1);
        let place = tour().position(|page| *page == PAGES[at]);
        let place = place.map_or(1, |before| before + 1);
        let count = tour().count();
        fill(
            Key::WelcomePlace,
            language,
            &[("at", &place.to_string()), ("count", &count.to_string())],
        )
        .into()
    }

    /// The two answers, and what is sent in full on the site. Once `closed`,
    /// the first one quits.
    fn answers(
        closed: bool,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let mut choice = |id: &'static str, label: Key, kind, cx: &mut Context<'_, Self>| {
            let made = button(id, text(label, language), kind, false, palette)
                .debug_selector(move || id.to_owned());
            tab_stop(made, id, radius::MD, palette, window, cx)
        };
        // The same glass and the same size: neither is the one to press.
        let first = if closed {
            choice("welcome-quit", Key::ClosedQuit, ButtonKind::Secondary, cx)
                .w(px(ANSWER))
                .on_click(|_, _, cx| cx.quit())
        } else {
            choice("welcome-no", Key::WelcomeAskNo, ButtonKind::Secondary, cx)
                .w(px(ANSWER))
                .on_click(cx.listener(|view, _, window, cx| {
                    view.answer(TelemetryConsent::Off, window, cx);
                }))
        };
        let yes = choice("welcome-yes", Key::WelcomeAskYes, ButtonKind::Secondary, cx)
            .w(px(ANSWER))
            .on_click(cx.listener(|view, _, window, cx| {
                view.answer(TelemetryConsent::On, window, cx);
            }));
        let more = choice("welcome-more", Key::PrivacyMore, ButtonKind::Quiet, cx)
            .on_click(|_, _, cx| cx.open_url(PRIVACY_PAGE));
        div()
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(spacing::S))
            .child(
                div()
                    .flex()
                    .justify_center()
                    .gap(px(spacing::L))
                    .child(first)
                    .child(yes),
            )
            .child(more)
    }

    /// Back on the left; pass the tour and go on, on the right.
    fn buttons(
        at: usize,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let last = PAGES.len() - 1;
        let mut choice = |id: &'static str, label: Key, kind, cx: &mut Context<'_, Self>| {
            let made = button(id, text(label, language), kind, false, palette)
                .debug_selector(move || id.to_owned());
            tab_stop(made, id, radius::MD, palette, window, cx)
        };
        if PAGES[at] == Page::Question {
            return Self::answers(false, palette, window, cx);
        }
        let back = (at > THEME).then(|| {
            // Its label, which has no edge, lines up with the page.
            choice("welcome-back", Key::WelcomeBack, ButtonKind::Quiet, cx)
                .ml(px(-spacing::L))
                .on_click(cx.listener(move |view, _, window, cx| view.go(at - 1, window, cx)))
        });
        let pass = (PAGES[at].step() == 1).then(|| {
            choice(
                "welcome-pass-tour",
                Key::WelcomePassTour,
                ButtonKind::Quiet,
                cx,
            )
            .on_click(cx.listener(move |view, _, window, cx| view.go(last, window, cx)))
        });
        let label = if at == last {
            Key::WelcomeFinish
        } else {
            Key::WelcomeNext
        };
        let next = choice("welcome-next", label, ButtonKind::Primary, cx)
            .on_click(cx.listener(|view, _, window, cx| view.next(window, cx)));
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(spacing::S))
            .children(back)
            .child(div().flex_1())
            .children(pass)
            .child(next)
    }
}

/// The page a debug build is asked to open at the start, for pictures:
/// `OPENRECORD_UI_START=welcome/<n>`.
fn asked_page() -> Option<usize> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let asked = std::env::var("OPENRECORD_UI_START").ok()?;
    let page = asked.strip_prefix("welcome/")?.parse().ok()?;
    (page < PAGES.len()).then_some(page)
}

/// The question, with what each of the three holds. `closed`: the app stays
/// closed without a yes, which it `needs`.
fn question(closed: bool, needs: bool, palette: &Palette, language: Language) -> impl IntoElement {
    let held = [
        (Key::PrivacyTelemetry, Key::WelcomeAskReports),
        (Key::PrivacyStatistics, Key::WelcomeAskStatistics),
        (Key::PrivacyUsage, Key::WelcomeAskUsage),
        (Key::SetupTermsDataTitle, Key::SetupTermsData),
    ]
    .map(|(name, holds)| {
        let (name, holds) = (text(name, language), text(holds, language));
        div()
            .id(name)
            .role(Role::Label)
            .aria_label(format!("{name}. {holds}"))
            .flex()
            .gap(px(spacing::L))
            .line_height(px(line_height::BODY))
            .child(
                div()
                    .flex_none()
                    .w(px(NAMES))
                    .font_weight(FontWeight::MEDIUM)
                    .child(name),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(palette.text_muted)
                    .child(holds),
            )
    });
    let (title, under, change) = if closed {
        (Key::ClosedTitle, Key::ClosedHelp, Key::ClosedStable)
    } else if needs {
        (
            Key::WelcomeAsk,
            Key::WelcomeAskNeeded,
            Key::WelcomeAskNeededChange,
        )
    } else {
        (Key::WelcomeAsk, Key::WelcomeAskHelp, Key::WelcomeAskChange)
    };
    let change = text(change, language);
    div()
        .flex()
        .flex_col()
        .gap(px(spacing::XL))
        .child(heading(
            text(title, language),
            text(under, language),
            palette,
        ))
        .child(
            glass_panel(palette)
                .debug_selector(|| "welcome-question".to_owned())
                .gap(px(spacing::L))
                .p(px(spacing::XL))
                .children(held),
        )
        .child(
            div()
                .id("welcome-change")
                .role(Role::Label)
                .aria_label(change)
                .text_color(palette.text_muted)
                .child(change),
        )
}

/// A page's heading and the sentence under it.
fn heading(title: &'static str, help: &'static str, palette: &Palette) -> impl IntoElement {
    div()
        .id("welcome-heading")
        .role(Role::Status)
        .aria_label(format!("{title}. {help}"))
        .flex()
        .flex_col()
        .gap(px(spacing::S))
        .child(
            div()
                .text_size(px(font_size::DISPLAY))
                .line_height(px(line_height::DISPLAY))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(
            div()
                .text_size(px(font_size::TITLE))
                .line_height(px(line_height::TITLE))
                .text_color(palette.text_muted)
                .child(help),
        )
}

impl Render for Welcome {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let closed = self.closed(cx);
        let Some(at) = self.at.or_else(|| closed.then_some(0)) else {
            return div().into_any_element();
        };
        if !self.focus.contains_focused(window, cx) {
            let focus = self.focus.clone();
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        let palette = cx.global::<Appearance>().settings.palette();
        let language = locale::language(cx);
        let step = PAGES[at].step();
        let names = STEPS.map(|key| text(key, language));
        let skip = button(
            "welcome-skip",
            text(Key::WelcomeSkip, language),
            ButtonKind::Quiet,
            false,
            &palette,
        )
        .debug_selector(|| "welcome-skip".to_owned())
        .on_click(cx.listener(|view, _, _, cx| view.close(cx)));
        let skip =
            tab_stop(skip, "welcome-skip", radius::MD, &palette, window, cx).mr(px(-spacing::L));
        let (page, buttons) = if closed {
            let page = question(true, true, &palette, language).into_any_element();
            (page, Self::answers(true, &palette, window, cx))
        } else {
            (
                self.page(at, &palette, window, cx),
                Self::buttons(at, &palette, window, cx),
            )
        };
        // Its own place among the pages, for the way it comes in.
        let shown = if closed { PAGES.len() } else { at };
        div()
            .id("welcome")
            .debug_selector(|| "welcome".to_owned())
            .role(Role::Group)
            .aria_label(text(Key::WelcomeName, language))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius::LG))
            .bg(palette.window_plate)
            .child(
                div()
                    .size_full()
                    .max_w(px(WIDTH))
                    .max_h(px(HEIGHT))
                    .flex()
                    .flex_col()
                    .gap(px(spacing::XL))
                    .children((!self.asks(cx)).then(|| {
                        div()
                            .flex_none()
                            .flex()
                            .items_start()
                            .gap(px(spacing::XL))
                            .child(div().flex_1().min_w_0().child(steps(
                                &names,
                                step,
                                names[step].to_owned(),
                                &palette,
                            )))
                            .child(skip)
                    }))
                    .child(div().flex_1().min_h_0().child(motion::enter(
                        div().size_full().child(page),
                        ("welcome-page", shown),
                    )))
                    .child(buttons),
            )
            .into_any_element()
    }
}

#[cfg(test)]
#[path = "welcome_tests.rs"]
mod tests;
