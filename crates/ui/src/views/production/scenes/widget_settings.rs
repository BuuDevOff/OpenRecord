//! The editor of the chat widget (ADR-0232) and of the alert widget
//! (ADR-0239) in their item's menu: font, colours, opacity, background,
//! spacing, inner margin, badges, animation, how long a message or an alert stays,
//! filters (links, and platforms in [`platforms`]), and a size for a
//! landscape or a portrait canvas; a chat widget may also have a place of
//! its own on canvases taller than wide (ADR-0305). Like a text
//! source's settings, each entry shows the setting in use and moves to
//! the next value offered, so that the menu stays short; each change is
//! one undo step of the scene service.
//!
//! The alert widget's menu also sends test alerts: they go to the alert
//! service and to this widget only, on every canvas that draws it
//! (ADR-0331): a recording or a stream that runs shows them, as the menu
//! says.

mod platforms;

use std::time::{SystemTime, UNIX_EPOCH};

use gpui::Context;
use openrecord_application::services::alerts::TestAlertRefused;
use openrecord_application::services::program_preview::PreviewConfig;
use openrecord_domain::alert::{AlertKindTag, AlertPhrases};
use openrecord_domain::canvas::Size;
use openrecord_domain::chat::{LinkFilter, UnixMillis};
use openrecord_domain::ids::SourceId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::scene::SceneCollection;
use openrecord_domain::source::{
    AlertAnimation, AlertWidget, ChatAnimation, ChatFont, ChatWidget, PortraitPlace, SourceKind,
    DEFAULT_COLOR_RGBA,
};

use super::menus::{entry, entry_unless, hinted, Command, MenuLine};
use super::{Pane, ScenesRail};
use crate::locale::{current, fill, text, Key, Language};
use crate::services::UiServices;

/// The platform a test alert shows when the widget names none.
const TEST_PLATFORM: &str = "twitch";

/// The text of `key` in the language of the moment.
fn say(key: Key) -> &'static str {
    text(key, current())
}

/// Font families, in the order the entry steps through them.
const FONTS: [(ChatFont, Key); 3] = [
    (ChatFont::Sans, Key::WidgetFontSans),
    (ChatFont::Serif, Key::WidgetFontSerif),
    (ChatFont::Monospace, Key::WidgetFontMonospace),
];

/// Font sizes of a chat widget, in pixels.
const CHAT_FONT_SIZES: [u32; 8] = [12, 16, 20, 24, 32, 40, 48, 64];

/// Font sizes of an alert widget's sentence, in pixels.
const ALERT_FONT_SIZES: [u32; 8] = [24, 32, 40, 48, 64, 80, 96, 128];

/// Text colours, `0xRRGGBBAA`: white first, the default.
const TEXT_COLORS: [(u32, Key); 5] = [
    (0xFF_FF_FF_FF, Key::WidgetColorWhite),
    (0x00_00_00_FF, Key::WidgetColorBlack),
    (DEFAULT_COLOR_RGBA, Key::WidgetColorViolet),
    (0xFA_CC_15_FF, Key::WidgetColorYellow),
    (0x80_80_80_FF, Key::WidgetColorGrey),
];

/// Backgrounds, `0xRRGGBBAA`.
const BACKGROUNDS: [(u32, Key); 4] = [
    (0x00_00_00_00, Key::WidgetBackgroundNone),
    (0x00_00_00_99, Key::WidgetBackgroundDim),
    (0x00_00_00_CC, Key::WidgetBackgroundDark),
    (0x7C_3A_ED_CC, Key::WidgetColorViolet),
];

/// Accent colours of an alert, `0xRRGGBBAA`.
const ACCENTS: [(u32, Key); 4] = [
    (DEFAULT_COLOR_RGBA, Key::WidgetColorViolet),
    (0xFA_CC_15_FF, Key::WidgetColorYellow),
    (0xFF_FF_FF_FF, Key::WidgetColorWhite),
    (0x00_00_00_00, Key::WidgetBackgroundNone),
];

/// Opacities, in percent.
const OPACITIES: [u8; 4] = [100, 85, 70, 50];

/// Spaces between two messages, in pixels.
const SPACINGS: [u32; 4] = [0, 4, 8, 16];

/// Margins between a widget's edges and what it draws, in pixels.
const MARGINS: [u32; 6] = [0, 8, 16, 24, 32, 48];

/// How long a message stays: until pushed out, or seconds.
const LIFETIMES: [Option<u32>; 5] = [None, Some(10), Some(30), Some(60), Some(300)];

/// How many messages a chat widget draws.
const MESSAGE_COUNTS: [u32; 4] = [5, 10, 20, 50];

/// The links filter, with its name.
const LINKS: [(LinkFilter, Key); 3] = [
    (LinkFilter::Any, Key::ChatLinksAny),
    (LinkFilter::OnlyLinks, Key::ChatLinksOnly),
    (LinkFilter::NoLinks, Key::ChatLinksNone),
];

/// Animations, with their names.
const ANIMATIONS: [(AlertAnimation, Key); 4] = [
    (AlertAnimation::None, Key::AlertAnimationNone),
    (AlertAnimation::Fade, Key::AlertAnimationFade),
    (AlertAnimation::Slide, Key::AlertAnimationSlide),
    (AlertAnimation::Pop, Key::AlertAnimationPop),
];

/// How a chat widget's messages come in and go, with the same names.
const CHAT_ANIMATIONS: [(ChatAnimation, Key); 3] = [
    (ChatAnimation::None, Key::AlertAnimationNone),
    (ChatAnimation::Fade, Key::AlertAnimationFade),
    (ChatAnimation::Slide, Key::AlertAnimationSlide),
];

/// Where a chat widget sits on a canvas taller than wide.
const PORTRAIT_PLACES: [(Option<PortraitPlace>, Key); 4] = [
    (None, Key::ChatWidgetPortraitItem),
    (Some(PortraitPlace::Top), Key::ChatWidgetPortraitTop),
    (Some(PortraitPlace::Middle), Key::ChatWidgetPortraitMiddle),
    (Some(PortraitPlace::Bottom), Key::ChatWidgetPortraitBottom),
];

/// How long an alert stays, in seconds.
const SHOWN_SECS: [u32; 4] = [3, 5, 8, 12];

/// Gaps between two alerts, in seconds.
const GAP_SECS: [u32; 4] = [0, 1, 3, 5];

/// Most alerts started in a minute.
const PER_MINUTE: [u32; 4] = [6, 12, 20, 30];

/// The name of each kind of alert.
pub(super) fn kind_name(tag: AlertKindTag) -> &'static str {
    say(match tag {
        AlertKindTag::Follow => Key::AlertKindFollow,
        AlertKindTag::Subscription => Key::AlertKindSubscription,
        AlertKindTag::GiftedSubscriptions => Key::AlertKindGifted,
        AlertKindTag::Raid => Key::AlertKindRaid,
        AlertKindTag::Cheer => Key::AlertKindCheer,
        AlertKindTag::Donation => Key::AlertKindDonation,
    })
}

/// Which canvas a size is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Orientation {
    /// The PC canvas, wider than tall.
    Landscape,
    /// The mobile canvas, taller than wide.
    Portrait,
}

/// The size a widget takes on a canvas of `canvas`'s orientation turned
/// to `orientation`: a column on a fourth of a landscape canvas's width
/// and two thirds of its height for the chat; a band across most of the
/// width for alerts, and for the chat on a portrait canvas. Never below 1
/// nor above 4096 pixels.
pub(super) fn layout_size(canvas: Size, orientation: Orientation, alert: bool) -> Size {
    let (long, short) = (
        canvas.width.max(canvas.height),
        canvas.width.min(canvas.height),
    );
    let (width, height) = match orientation {
        Orientation::Landscape => (long, short),
        Orientation::Portrait => (short, long),
    };
    let size = match (alert, orientation) {
        (false, Orientation::Landscape) => (width / 4, height * 2 / 3),
        (false, Orientation::Portrait) => (width * 9 / 10, height / 3),
        (true, Orientation::Landscape) => (width / 2, height / 5),
        (true, Orientation::Portrait) => (width * 9 / 10, height / 8),
    };
    Size::new(size.0.clamp(1, 4096), size.1.clamp(1, 4096))
}

/// A change to one setting of a chat widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ChatWidgetEdit {
    Font(ChatFont),
    FontPx(u32),
    TextColor(u32),
    AuthorColors(bool),
    Background(u32),
    Opacity(u8),
    Spacing(u32),
    Margin(u32),
    Badges(bool),
    Animation(ChatAnimation),
    Lifetime(Option<u32>),
    MaxMessages(u32),
    Links(LinkFilter),
    /// Show this platform among the only ones shown, or stop.
    Platform(&'static str, bool),
    /// Show every platform again.
    EveryPlatform,
    Size(Size),
    /// The place on a canvas taller than wide; `None` by the item.
    Portrait(Option<PortraitPlace>),
}

/// A change to one setting of an alert widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AlertWidgetEdit {
    Font(ChatFont),
    FontPx(u32),
    TextColor(u32),
    Accent(u32),
    Background(u32),
    Opacity(u8),
    Margin(u32),
    Animation(AlertAnimation),
    ShownSecs(u32),
    GapSecs(u32),
    PerMinute(u32),
    /// Show alerts of this kind, or leave them out.
    Kind(AlertKindTag, bool),
    ShowMessage(bool),
    Size(Size),
}

/// The place of `now` among `options`, and the option after it (the
/// first when `now` is not offered).
fn step<T: Copy + PartialEq>(options: &[T], now: T) -> (Option<usize>, T) {
    let at = options.iter().position(|&each| each == now);
    (at, options[at.map_or(0, |at| (at + 1) % options.len())])
}

/// The same with named options: the name in use ("Other" when it is not
/// offered) and the value after it.
fn step_named<T: Copy + PartialEq>(options: &[(T, Key)], now: T) -> (&'static str, T) {
    let at = options.iter().position(|&(each, _)| each == now);
    let next = options[at.map_or(0, |at| (at + 1) % options.len())].0;
    (
        at.map_or_else(|| say(Key::WidgetColorOther), |at| say(options[at].1)),
        next,
    )
}

/// An entry that shows the setting in use as its hint.
fn setting(label: Key, hint: &'static str, command: Command) -> MenuLine {
    hinted(entry(say(label), &[], command), Some(hint))
}

/// An entry whose label says the value in use.
fn valued(label: Key, slots: &[(&str, &str)], command: Command) -> MenuLine {
    entry(fill(label, current(), slots), &[], command)
}

/// The two entries stepping the font size through `sizes`.
fn size_lines(font_px: u32, sizes: &[u32], command: impl Fn(u32) -> Command) -> [MenuLine; 3] {
    let larger = sizes.iter().copied().find(|&each| each > font_px);
    let smaller = sizes.iter().rev().copied().find(|&each| each < font_px);
    [
        MenuLine::Caption(fill(
            Key::WidgetTextSize,
            current(),
            &[("size", &font_px.to_string())],
        )),
        entry_unless(
            say(Key::WidgetLarger),
            &[],
            command(larger.unwrap_or(font_px)),
            larger.is_none().then(|| say(Key::WidgetLargest).to_owned()),
        ),
        entry_unless(
            say(Key::WidgetSmaller),
            &[],
            command(smaller.unwrap_or(font_px)),
            smaller
                .is_none()
                .then(|| say(Key::WidgetSmallest).to_owned()),
        ),
    ]
}

/// The caption of a widget's size and the entries sizing it for each
/// canvas.
fn layout_lines(size: Size, alert: bool, command: impl Fn(Size) -> Command) -> [MenuLine; 3] {
    let canvas = PreviewConfig::DEFAULT.canvas;
    [
        MenuLine::Caption(fill(
            Key::WidgetSizeCaption,
            current(),
            &[
                ("width", &size.width.to_string()),
                ("height", &size.height.to_string()),
            ],
        )),
        entry(
            say(Key::WidgetLayoutLandscape),
            &[],
            command(layout_size(canvas, Orientation::Landscape, alert)),
        ),
        entry(
            say(Key::WidgetLayoutPortrait),
            &[],
            command(layout_size(canvas, Orientation::Portrait, alert)),
        ),
    ]
}

fn on_off(value: bool) -> &'static str {
    say(if value { Key::WidgetOn } else { Key::WidgetOff })
}

fn shown_hidden(value: bool) -> &'static str {
    say(if value {
        Key::WidgetShown
    } else {
        Key::WidgetHidden
    })
}

/// The settings lines of the chat widget `source`.
pub(super) fn chat_widget_lines(source: SourceId, widget: &ChatWidget) -> Vec<MenuLine> {
    let command = |edit| Command::ChatWidget(source, edit);
    let (font, next_font) = step_named(&FONTS, widget.font);
    let (color, next_color) = step_named(&TEXT_COLORS, widget.text_rgba);
    let (background, next_background) = step_named(&BACKGROUNDS, widget.background_rgba);
    let (_, next_opacity) = step(&OPACITIES, widget.opacity_percent);
    let (_, next_spacing) = step(&SPACINGS, widget.spacing_px);
    let (_, next_margin) = step(&MARGINS, widget.padding_px);
    let (animation, next_animation) = step_named(&CHAT_ANIMATIONS, widget.animation);
    let (portrait, next_portrait) = step_named(&PORTRAIT_PLACES, widget.portrait);
    let (_, next_lifetime) = step(&LIFETIMES, widget.lifetime_secs);
    let (_, next_count) = step(&MESSAGE_COUNTS, widget.max_messages);
    let (links_in_use, next_links) = step_named(&LINKS, widget.filter.links);
    let mut lines = vec![
        MenuLine::Caption(say(Key::WidgetNeedsChat).to_owned()),
        setting(
            Key::WidgetFont,
            font,
            command(ChatWidgetEdit::Font(next_font)),
        ),
    ];
    lines.extend(size_lines(widget.font_px, &CHAT_FONT_SIZES, |px| {
        command(ChatWidgetEdit::FontPx(px))
    }));
    lines.extend([
        setting(
            Key::WidgetTextColor,
            color,
            command(ChatWidgetEdit::TextColor(next_color)),
        ),
        setting(
            Key::ChatWidgetAuthorColors,
            on_off(widget.author_colors),
            command(ChatWidgetEdit::AuthorColors(!widget.author_colors)),
        ),
        setting(
            Key::WidgetBackground,
            background,
            command(ChatWidgetEdit::Background(next_background)),
        ),
        valued(
            Key::WidgetOpacityValue,
            &[("percent", &widget.opacity_percent.to_string())],
            command(ChatWidgetEdit::Opacity(next_opacity)),
        ),
        valued(
            Key::ChatWidgetSpacingValue,
            &[("px", &widget.spacing_px.to_string())],
            command(ChatWidgetEdit::Spacing(next_spacing)),
        ),
        valued(
            Key::WidgetMarginValue,
            &[("px", &widget.padding_px.to_string())],
            command(ChatWidgetEdit::Margin(next_margin)),
        ),
        setting(
            Key::ChatWidgetBadges,
            shown_hidden(widget.badges),
            command(ChatWidgetEdit::Badges(!widget.badges)),
        ),
        setting(
            Key::AlertWidgetAnimation,
            animation,
            command(ChatWidgetEdit::Animation(next_animation)),
        ),
        match widget.lifetime_secs {
            Some(secs) => valued(
                Key::ChatWidgetLifetimeValue,
                &[("secs", &secs.to_string())],
                command(ChatWidgetEdit::Lifetime(next_lifetime)),
            ),
            None => valued(
                Key::ChatWidgetLifetimeForever,
                &[],
                command(ChatWidgetEdit::Lifetime(next_lifetime)),
            ),
        },
        valued(
            Key::ChatWidgetCountValue,
            &[("count", &widget.max_messages.to_string())],
            command(ChatWidgetEdit::MaxMessages(next_count)),
        ),
        setting(
            Key::ChatWidgetLinks,
            links_in_use,
            command(ChatWidgetEdit::Links(next_links)),
        ),
    ]);
    lines.extend(platforms::lines(widget, command));
    lines.extend(layout_lines(widget.size, false, |size| {
        command(ChatWidgetEdit::Size(size))
    }));
    lines.push(setting(
        Key::ChatWidgetPortrait,
        portrait,
        command(ChatWidgetEdit::Portrait(next_portrait)),
    ));
    lines
}

/// The settings lines of the alert widget `source`, then its test
/// alerts.
pub(super) fn alert_widget_lines(source: SourceId, widget: &AlertWidget) -> Vec<MenuLine> {
    let command = |edit| Command::AlertWidget(source, edit);
    let (font, next_font) = step_named(&FONTS, widget.font);
    let (color, next_color) = step_named(&TEXT_COLORS, widget.text_rgba);
    let (accent, next_accent) = step_named(&ACCENTS, widget.accent_rgba);
    let (background, next_background) = step_named(&BACKGROUNDS, widget.background_rgba);
    let (_, next_opacity) = step(&OPACITIES, widget.opacity_percent);
    let (_, next_margin) = step(&MARGINS, widget.padding_px);
    let (animation, next_animation) = step_named(&ANIMATIONS, widget.animation);
    let (_, next_shown) = step(&SHOWN_SECS, widget.shown_secs);
    let (_, next_gap) = step(&GAP_SECS, widget.gap_secs);
    let (_, next_rate) = step(&PER_MINUTE, widget.max_per_minute);
    let mut lines = vec![setting(
        Key::WidgetFont,
        font,
        command(AlertWidgetEdit::Font(next_font)),
    )];
    lines.extend(size_lines(widget.font_px, &ALERT_FONT_SIZES, |px| {
        command(AlertWidgetEdit::FontPx(px))
    }));
    lines.extend([
        setting(
            Key::WidgetTextColor,
            color,
            command(AlertWidgetEdit::TextColor(next_color)),
        ),
        setting(
            Key::AlertWidgetAccent,
            accent,
            command(AlertWidgetEdit::Accent(next_accent)),
        ),
        setting(
            Key::WidgetBackground,
            background,
            command(AlertWidgetEdit::Background(next_background)),
        ),
        valued(
            Key::WidgetOpacityValue,
            &[("percent", &widget.opacity_percent.to_string())],
            command(AlertWidgetEdit::Opacity(next_opacity)),
        ),
        valued(
            Key::WidgetMarginValue,
            &[("px", &widget.padding_px.to_string())],
            command(AlertWidgetEdit::Margin(next_margin)),
        ),
        setting(
            Key::AlertWidgetAnimation,
            animation,
            command(AlertWidgetEdit::Animation(next_animation)),
        ),
        valued(
            Key::AlertWidgetShownValue,
            &[("secs", &widget.shown_secs.to_string())],
            command(AlertWidgetEdit::ShownSecs(next_shown)),
        ),
        valued(
            Key::AlertWidgetGapValue,
            &[("secs", &widget.gap_secs.to_string())],
            command(AlertWidgetEdit::GapSecs(next_gap)),
        ),
        valued(
            Key::AlertWidgetPerMinuteValue,
            &[("count", &widget.max_per_minute.to_string())],
            command(AlertWidgetEdit::PerMinute(next_rate)),
        ),
        setting(
            Key::AlertWidgetMessages,
            shown_hidden(widget.show_message),
            command(AlertWidgetEdit::ShowMessage(!widget.show_message)),
        ),
        MenuLine::Caption(say(Key::WidgetNeedsChat).to_owned()),
        MenuLine::Caption(say(Key::AlertWidgetFrom).to_owned()),
        MenuLine::Caption(say(Key::AlertWidgetNotFrom).to_owned()),
        MenuLine::Caption(say(Key::AlertWidgetKinds).to_owned()),
    ]);
    lines.extend(AlertKindTag::ALL.into_iter().map(|tag| {
        let shown = widget.kinds.contains(&tag);
        hinted(
            entry(
                kind_name(tag),
                &[],
                command(AlertWidgetEdit::Kind(tag, !shown)),
            ),
            Some(shown_hidden(shown)),
        )
    }));
    lines.extend(layout_lines(widget.size, true, |size| {
        command(AlertWidgetEdit::Size(size))
    }));
    lines.extend(alert_test_lines(source));
    lines
}

/// The test alerts of the alert widget `source`, and what becomes of those
/// waiting.
fn alert_test_lines(source: SourceId) -> Vec<MenuLine> {
    let mut lines = vec![
        MenuLine::Section(say(Key::AlertWidgetTestSection)),
        MenuLine::Caption(say(Key::AlertWidgetTestCaption).to_owned()),
    ];
    lines.extend(AlertKindTag::ALL.into_iter().map(|tag| {
        entry(
            fill(Key::AlertWidgetTest, current(), &[("kind", kind_name(tag))]),
            &[],
            Command::TestAlert(source, tag),
        )
    }));
    lines.extend([
        entry(say(Key::AlertWidgetSkip), &[], Command::SkipAlert(source)),
        entry(
            say(Key::AlertWidgetClear),
            &[],
            Command::ClearAlerts(source),
        ),
    ]);
    lines
}

/// `kind` with `edit` applied, if it is a chat widget and `edit` changes
/// it.
pub(super) fn edited_chat_widget(kind: &SourceKind, edit: ChatWidgetEdit) -> Option<SourceKind> {
    let SourceKind::ChatWidget(widget) = kind else {
        return None;
    };
    let mut edited = widget.clone();
    match edit {
        ChatWidgetEdit::Font(font) => edited.font = font,
        ChatWidgetEdit::FontPx(px) => edited.font_px = px,
        ChatWidgetEdit::TextColor(rgba) => edited.text_rgba = rgba,
        ChatWidgetEdit::AuthorColors(on) => edited.author_colors = on,
        ChatWidgetEdit::Background(rgba) => edited.background_rgba = rgba,
        ChatWidgetEdit::Opacity(percent) => edited.opacity_percent = percent,
        ChatWidgetEdit::Spacing(px) => edited.spacing_px = px,
        ChatWidgetEdit::Margin(px) => edited.padding_px = px,
        ChatWidgetEdit::Badges(on) => edited.badges = on,
        ChatWidgetEdit::Animation(animation) => edited.animation = animation,
        ChatWidgetEdit::Lifetime(secs) => edited.lifetime_secs = secs,
        ChatWidgetEdit::MaxMessages(count) => edited.max_messages = count,
        ChatWidgetEdit::Links(links) => edited.filter.links = links,
        ChatWidgetEdit::Platform(..) | ChatWidgetEdit::EveryPlatform => {
            platforms::apply(&mut edited, edit);
        }
        ChatWidgetEdit::Size(size) => edited.size = size,
        ChatWidgetEdit::Portrait(place) => edited.portrait = place,
    }
    (edited != *widget).then_some(SourceKind::ChatWidget(edited))
}

/// `kind` with `edit` applied, if it is an alert widget and `edit`
/// changes it.
pub(super) fn edited_alert_widget(kind: &SourceKind, edit: AlertWidgetEdit) -> Option<SourceKind> {
    let SourceKind::AlertWidget(widget) = kind else {
        return None;
    };
    let mut edited = widget.clone();
    match edit {
        AlertWidgetEdit::Font(font) => edited.font = font,
        AlertWidgetEdit::FontPx(px) => edited.font_px = px,
        AlertWidgetEdit::TextColor(rgba) => edited.text_rgba = rgba,
        AlertWidgetEdit::Accent(rgba) => edited.accent_rgba = rgba,
        AlertWidgetEdit::Background(rgba) => edited.background_rgba = rgba,
        AlertWidgetEdit::Opacity(percent) => edited.opacity_percent = percent,
        AlertWidgetEdit::Margin(px) => edited.padding_px = px,
        AlertWidgetEdit::Animation(animation) => edited.animation = animation,
        AlertWidgetEdit::ShownSecs(secs) => edited.shown_secs = secs,
        AlertWidgetEdit::GapSecs(secs) => edited.gap_secs = secs,
        AlertWidgetEdit::PerMinute(count) => edited.max_per_minute = count,
        AlertWidgetEdit::Kind(tag, true) => {
            edited.kinds.insert(tag);
        }
        AlertWidgetEdit::Kind(tag, false) => {
            edited.kinds.remove(&tag);
        }
        AlertWidgetEdit::ShowMessage(on) => edited.show_message = on,
        AlertWidgetEdit::Size(size) => edited.size = size,
    }
    (edited != *widget).then_some(SourceKind::AlertWidget(edited))
}

/// The sentences alerts are drawn with, in `language`.
pub(crate) fn alert_phrases(language: Language) -> AlertPhrases {
    let say = |key| text(key, language).to_owned();
    AlertPhrases {
        follow: say(Key::AlertPhraseFollow),
        follows: say(Key::AlertPhraseFollows),
        follow_and_one: say(Key::AlertPhraseFollowAndOne),
        subscription: say(Key::AlertPhraseSubscription),
        resubscription: say(Key::AlertPhraseResubscription),
        gifted_subscription: say(Key::AlertPhraseGiftedSubscription),
        gifted_subscriptions: say(Key::AlertPhraseGiftedSubscriptions),
        one_subscription_given: say(Key::AlertPhraseOneSubscriptionGiven),
        raid: say(Key::AlertPhraseRaid),
        raid_of_one: say(Key::AlertPhraseRaidOfOne),
        cheer: say(Key::AlertPhraseCheer),
        cheer_of_one: say(Key::AlertPhraseCheerOfOne),
        donation: say(Key::AlertPhraseDonation),
        test_name: say(Key::AlertTestName),
        test_message: say(Key::AlertTestMessage),
    }
}

/// Every alert widget source of `collection`, with its settings.
pub(super) fn alert_widgets(collection: &SceneCollection) -> Vec<(SourceId, AlertWidget)> {
    collection
        .sources()
        .iter()
        .filter_map(|source| match &source.kind {
            SourceKind::AlertWidget(widget) => Some((source.id, widget.clone())),
            _ => None,
        })
        .collect()
}

impl ScenesRail {
    /// Queue a test alert of `tag` on the alert widget `source` only: the
    /// alert service learns the widgets of the scenes and the sentences of
    /// the interface's language first. Every canvas that draws the widget
    /// shows it, a recording or a stream that runs included.
    pub(super) fn test_alert(
        &mut self,
        source: SourceId,
        tag: AlertKindTag,
        cx: &mut Context<'_, Self>,
    ) {
        let widgets = alert_widgets(&self.snapshot);
        let platform = widgets
            .iter()
            .find(|(id, _)| *id == source)
            .and_then(|(_, widget)| widget.platforms.first().cloned())
            .unwrap_or_else(|| PlatformId::new(TEST_PLATFORM));
        let alerts = &cx.global::<UiServices>().alerts;
        let opened = self.collection.opened;
        alerts.set_phrases(alert_phrases(current()));
        alerts.set_widgets(
            widgets
                .into_iter()
                .map(|(id, widget)| ((opened, id), widget)),
        );
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| {
                i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
            });
        let key = match alerts.test(
            (opened, source),
            tag,
            platform,
            UnixMillis::from_millis(millis),
        ) {
            Ok(()) => Key::AlertTestQueued,
            Err(TestAlertRefused::QueueFull) => Key::AlertTestQueueFull,
            Err(TestAlertRefused::NoWidget) => Key::AlertTestNoWidget,
            Err(TestAlertRefused::NotDrawn) => Key::AlertTestNotDrawn,
        };
        self.pane = Pane::Sources;
        self.notice = Some((Pane::Sources, say(key).into()));
        cx.notify();
    }

    /// End the alert the widget `source` shows.
    pub(super) fn skip_alert(&mut self, source: SourceId, cx: &mut Context<'_, Self>) {
        let alerts = &cx.global::<UiServices>().alerts;
        alerts.skip((self.collection.opened, source), alerts.clock());
        self.pane = Pane::Sources;
        cx.notify();
    }

    /// Forget the alerts the widget `source` shows and keeps waiting.
    pub(super) fn clear_alerts(&mut self, source: SourceId, cx: &mut Context<'_, Self>) {
        cx.global::<UiServices>()
            .alerts
            .clear((self.collection.opened, source));
        self.pane = Pane::Sources;
        cx.notify();
    }
}

impl ScenesRail {
    /// Change one setting of a chat widget.
    pub(super) fn edit_chat_widget(
        &mut self,
        source: SourceId,
        edit: ChatWidgetEdit,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(now) = self.snapshot.source(source).map(|found| found.kind.clone()) else {
            return;
        };
        if let Some(kind) = edited_chat_widget(&now, edit) {
            self.pane = Pane::Sources;
            let result = self.service().set_source_kind(source, kind, None);
            self.apply(result, cx);
        }
    }

    /// Change one setting of an alert widget.
    pub(super) fn edit_alert_widget(
        &mut self,
        source: SourceId,
        edit: AlertWidgetEdit,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(now) = self.snapshot.source(source).map(|found| found.kind.clone()) else {
            return;
        };
        if let Some(kind) = edited_alert_widget(&now, edit) {
            self.pane = Pane::Sources;
            let result = self.service().set_source_kind(source, kind, None);
            self.apply(result, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::source::SourceKindTag;

    use super::*;
    use crate::views::production::scenes::menus::MenuEntry;

    fn labels(lines: &[MenuLine]) -> Vec<String> {
        lines
            .iter()
            .map(|line| match line {
                MenuLine::Entry(MenuEntry {
                    label,
                    hint: Some(hint),
                    ..
                }) => format!("{label} [{hint}]"),
                MenuLine::Entry(MenuEntry { label, .. }) => label.clone(),
                MenuLine::Caption(text) => format!("({text})"),
                MenuLine::Section(text) => format!("# {text}"),
                MenuLine::Separator => "---".to_owned(),
            })
            .collect()
    }

    fn chat() -> ChatWidget {
        match SourceKindTag::ChatWidget.default_kind() {
            SourceKind::ChatWidget(widget) => widget,
            _ => unreachable!("a chat widget"),
        }
    }

    fn alert() -> AlertWidget {
        match SourceKindTag::AlertWidget.default_kind() {
            SourceKind::AlertWidget(widget) => widget,
            _ => unreachable!("an alert widget"),
        }
    }

    #[test]
    fn a_new_chat_widget_shows_each_setting_in_use() {
        let lines = chat_widget_lines(SourceId::from_raw(7), &chat());
        assert_eq!(
            labels(&lines),
            [
                "(Fed by your chats: open the chat before you go live, or this widget stays empty.)",
                "Font [Sans-serif]",
                "(Text size: 24 px)",
                "Larger text",
                "Smaller text",
                "Text color [White]",
                "Names in platform colors [On]",
                "Background [Dim]",
                "Opacity: 100 %",
                "Spacing: 8 px",
                "Inner margin: 16 px",
                "Platform badges [Shown]",
                "Animation [None]",
                "Messages stay until newer ones push them out",
                "Messages shown: 20",
                "Links [All messages]",
                "All platforms [On]",
                "Twitch [Off]",
                "YouTube [Off]",
                "Kick [Off]",
                "TikTok [Off]",
                "Facebook [Off]",
                "(Size: 480 × 720)",
                "Size for a landscape canvas",
                "Size for a portrait canvas",
                "On a mobile canvas [Where its item is]",
            ]
        );
    }

    #[test]
    fn a_new_alert_widget_shows_its_settings_kinds_and_tests() {
        let source = SourceId::from_raw(9);
        let lines = alert_widget_lines(source, &alert());
        let shown = labels(&lines);
        assert_eq!(
            shown[..20],
            [
                "Font [Sans-serif]",
                "(Text size: 40 px)",
                "Larger text",
                "Smaller text",
                "Text color [White]",
                "Accent color [Violet]",
                "Background [Dark]",
                "Opacity: 100 %",
                "Inner margin: 24 px",
                "Animation [Fade]",
                "Each alert stays: 5 s",
                "Gap between alerts: 1 s",
                "At most 12 alerts a minute",
                "Viewer messages [Shown]",
                "(Fed by your chats: open the chat before you go live, or this widget stays empty.)",
                "(Twitch tells subscriptions, gifts, raids and cheers. YouTube tells memberships, gifts and paid messages.)",
                "(Open Record gets no follow from any platform yet, and no alert from Kick.)",
                "(Alerts shown:)",
                "Follows [Shown]",
                "Subscriptions [Shown]",
            ]
        );
        assert_eq!(shown[26], "Size for a portrait canvas");
        assert_eq!(shown[27], "# Test alerts");
        // A test alert goes on air: the menu says so before one is sent.
        assert_eq!(
            shown[28],
            "(On this widget only. A recording or a stream shows it.)"
        );
        assert!(shown.contains(&"Test: Raids".to_owned()));
        let tests: Vec<Command> = lines
            .iter()
            .filter_map(|line| match line {
                MenuLine::Entry(entry) => Some(entry.command),
                _ => None,
            })
            .filter(|command| matches!(command, Command::TestAlert(..)))
            .collect();
        assert_eq!(
            tests,
            AlertKindTag::ALL.map(|tag| Command::TestAlert(source, tag))
        );
    }

    #[test]
    fn each_chat_edit_changes_one_setting_and_a_repeat_changes_nothing() {
        let kind = SourceKind::ChatWidget(chat());
        let Some(SourceKind::ChatWidget(edited)) =
            edited_chat_widget(&kind, ChatWidgetEdit::Lifetime(Some(30)))
        else {
            panic!("an edit");
        };
        assert_eq!(
            edited,
            ChatWidget {
                lifetime_secs: Some(30),
                ..chat()
            }
        );
        assert_eq!(edited.problem(), None);
        assert_eq!(edited_chat_widget(&kind, ChatWidgetEdit::FontPx(24)), None);
        assert_eq!(
            edited_chat_widget(
                &SourceKind::AlertWidget(alert()),
                ChatWidgetEdit::Badges(false)
            ),
            None
        );
    }

    #[test]
    fn each_alert_edit_changes_one_setting() {
        let kind = SourceKind::AlertWidget(alert());
        let Some(SourceKind::AlertWidget(without)) =
            edited_alert_widget(&kind, AlertWidgetEdit::Kind(AlertKindTag::Raid, false))
        else {
            panic!("an edit");
        };
        assert!(!without.kinds.contains(&AlertKindTag::Raid));
        assert_eq!(without.kinds.len(), 5);
        assert_eq!(
            edited_alert_widget(&kind, AlertWidgetEdit::Kind(AlertKindTag::Raid, true)),
            None
        );
        assert_eq!(
            edited_alert_widget(&kind, AlertWidgetEdit::Animation(AlertAnimation::Pop)).and_then(
                |kind| match kind {
                    SourceKind::AlertWidget(widget) => Some(widget.animation),
                    _ => None,
                }
            ),
            Some(AlertAnimation::Pop)
        );
    }

    #[test]
    fn every_value_offered_is_in_range() {
        for size in CHAT_FONT_SIZES {
            let widget = ChatWidget {
                font_px: size,
                ..chat()
            };
            assert_eq!(widget.problem(), None, "{size}");
        }
        for size in ALERT_FONT_SIZES {
            let widget = AlertWidget {
                font_px: size,
                ..alert()
            };
            assert_eq!(widget.problem(), None, "{size}");
        }
        for (secs, gap, rate) in itertools(SHOWN_SECS, GAP_SECS, PER_MINUTE) {
            let widget = AlertWidget {
                shown_secs: secs,
                gap_secs: gap,
                max_per_minute: rate,
                ..alert()
            };
            assert_eq!(widget.problem(), None);
        }
        for margin in MARGINS {
            let chat = ChatWidget {
                padding_px: margin,
                ..chat()
            };
            let alert = AlertWidget {
                padding_px: margin,
                ..alert()
            };
            assert_eq!((chat.problem(), alert.problem()), (None, None), "{margin}");
        }
        for lifetime in LIFETIMES {
            for count in MESSAGE_COUNTS {
                for spacing in SPACINGS {
                    let widget = ChatWidget {
                        lifetime_secs: lifetime,
                        max_messages: count,
                        spacing_px: spacing,
                        ..chat()
                    };
                    assert_eq!(widget.problem(), None);
                }
            }
        }
    }

    /// Every combination of the three lists.
    fn itertools(a: [u32; 4], b: [u32; 4], c: [u32; 4]) -> Vec<(u32, u32, u32)> {
        let mut all = Vec::new();
        for x in a {
            for y in b {
                for z in c {
                    all.push((x, y, z));
                }
            }
        }
        all
    }

    #[test]
    fn sizes_follow_the_canvas_orientation() {
        let canvas = Size::new(1920, 1080);
        assert_eq!(
            layout_size(canvas, Orientation::Landscape, false),
            Size::new(480, 720)
        );
        assert_eq!(
            layout_size(canvas, Orientation::Portrait, false),
            Size::new(972, 640)
        );
        assert_eq!(
            layout_size(canvas, Orientation::Landscape, true),
            Size::new(960, 216)
        );
        assert_eq!(
            layout_size(canvas, Orientation::Portrait, true),
            Size::new(972, 240)
        );
        // A portrait canvas gives the same sizes.
        assert_eq!(
            layout_size(Size::new(1080, 1920), Orientation::Landscape, false),
            Size::new(480, 720)
        );
        // Never past the widget's limits.
        assert_eq!(
            layout_size(Size::new(16_384, 2), Orientation::Landscape, true),
            Size::new(4096, 1)
        );
    }

    #[test]
    fn a_chat_widgets_place_on_a_mobile_canvas_steps_through_them_all() {
        let mut widget = chat();
        let mut said = Vec::new();
        for _ in PORTRAIT_PLACES {
            let lines = chat_widget_lines(SourceId::from_raw(7), &widget);
            said.extend(labels(&lines).pop());
            let Some(MenuLine::Entry(MenuEntry {
                command: Command::ChatWidget(_, edit),
                ..
            })) = lines.last()
            else {
                panic!("an entry that edits the widget");
            };
            match edited_chat_widget(&SourceKind::ChatWidget(widget), *edit) {
                Some(SourceKind::ChatWidget(edited)) => widget = edited,
                _ => panic!("an edit"),
            }
        }
        assert_eq!(
            said,
            [
                "On a mobile canvas [Where its item is]",
                "On a mobile canvas [Top]",
                "On a mobile canvas [Middle]",
                "On a mobile canvas [Bottom]",
            ]
        );
        assert_eq!(widget, chat(), "and back to the first");
    }

    #[test]
    fn unknown_values_say_other_and_step_to_the_first() {
        let (name, next) = step_named(&TEXT_COLORS, 0x12_34_56_FF);
        assert_eq!(name, "Other");
        assert_eq!(next, 0xFF_FF_FF_FF);
        assert_eq!(step(&OPACITIES, 42), (None, 100));
        assert_eq!(step(&OPACITIES, 50), (Some(3), 100));
    }
}
