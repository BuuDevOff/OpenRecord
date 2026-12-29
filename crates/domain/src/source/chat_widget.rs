//! Chat widget sources (ADR-0232): the chat drawn on a canvas, for the
//! audience, apart from the chat panel the streamer reads.
//!
//! A [`ChatWidget`] holds how the widget looks (font, colours, opacity,
//! background, spacing, platform badges), how long a message stays
//! ([`ChatWidget::lifetime_secs`]) and which messages it shows
//! ([`ChatWidgetFilter`]). It is saved with the scene like any other
//! source settings. Which messages are drawn at one moment is a pure
//! function of the messages and the time ([`ChatWidget::shows`]), and so
//! is how a message comes in and goes ([`ChatAnimation::at`]), so a test
//! needs no clock.
//!
//! A canvas taller than wide may have a layout of its own
//! ([`ChatWidget::portrait`]): there the widget takes that place, whatever
//! the scene item's transform, which places it on the other canvases.
//! Where the Mobile canvas has items of its own, the layout gives only the
//! widget's size, and the item its place (ADR-0419).
//!
//! A message a moderator removed is never drawn: the widget is seen by
//! the audience, and a removed message has nothing left to show.

use std::collections::BTreeSet;
use std::time::Duration;

use crate::canvas::Size;
use crate::chat::{ChatEntry, ChatFilter, ChatMessage, LinkFilter, UnixMillis};
use crate::platform::PlatformId;
use crate::studio::StudioCanvas;

/// Smallest font size of a chat widget, in pixels.
pub const MIN_CHAT_FONT_PX: u32 = 8;
/// Largest font size of a chat widget, in pixels.
pub const MAX_CHAT_FONT_PX: u32 = 128;
/// Largest space between two messages, in pixels.
pub const MAX_CHAT_SPACING_PX: u32 = 128;
/// Largest space between the widget's edge and its messages, in pixels.
pub const MAX_CHAT_PADDING_PX: u32 = 256;
/// Longest time a message may stay, in seconds: one hour.
pub const MAX_CHAT_LIFETIME_SECS: u32 = 3600;
/// Most messages a widget draws at once.
pub const MAX_CHAT_WIDGET_MESSAGES: u32 = 100;
/// Most platforms a widget's filter lists.
pub const MAX_CHAT_WIDGET_PLATFORMS: usize = 64;
/// Longest platform identifier a widget's filter keeps, in bytes.
pub const MAX_CHAT_PLATFORM_ID_BYTES: usize = 64;
/// Largest side of a chat widget, in pixels.
pub const MAX_CHAT_WIDGET_SIDE: u32 = 4096;

/// The family of the widget's font.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ChatFont {
    /// A sans-serif face, such as Segoe UI.
    #[default]
    Sans,
    /// A serif face, such as Georgia.
    Serif,
    /// A monospaced face, such as Consolas.
    Monospace,
}

impl ChatFont {
    /// Every family, in the order menus list them.
    pub const ALL: [Self; 3] = [Self::Sans, Self::Serif, Self::Monospace];
}

/// How long a message takes to come in, and to go, at most.
const TRANSITION: Duration = Duration::from_millis(300);

/// How a message comes in, and goes when its lifetime ends.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ChatAnimation {
    /// It appears and disappears at once.
    #[default]
    None,
    /// It fades in and out.
    Fade,
    /// It slides in from the left edge, and back out.
    Slide,
}

/// How a message is drawn at one moment of its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChatLineLook {
    /// Its opacity, in thousandths, 0 to 1000, on top of the widget's.
    pub opacity_permille: u16,
    /// How far left of its place it is drawn, in thousandths of the
    /// widget's width, 0 to 1000.
    pub shift_permille: u16,
}

impl ChatLineLook {
    /// Drawn in full, in its place.
    pub const FULL: Self = Self {
        opacity_permille: 1000,
        shift_permille: 0,
    };
}

impl Default for ChatLineLook {
    fn default() -> Self {
        Self::FULL
    }
}

impl ChatAnimation {
    /// Every animation, in the order menus list them.
    pub const ALL: [Self; 3] = [Self::None, Self::Fade, Self::Slide];

    /// How a message is drawn `age` after it arrived, with `left` before
    /// its lifetime ends (`None` when it stays until pushed out): coming
    /// in during the first 300 ms, going during the last ones, in full in
    /// between.
    #[must_use]
    pub fn at(self, age: Duration, left: Option<Duration>) -> ChatLineLook {
        let edge = left.map_or(age, |left| age.min(left)).min(TRANSITION);
        // At most 1000: edge is at most the transition.
        let progress =
            u16::try_from(edge.as_micros() * 1000 / TRANSITION.as_micros()).unwrap_or(1000);
        match self {
            Self::None => ChatLineLook::FULL,
            Self::Fade => ChatLineLook {
                opacity_permille: progress,
                ..ChatLineLook::FULL
            },
            Self::Slide => ChatLineLook {
                opacity_permille: progress,
                shift_permille: 1000 - progress,
            },
        }
    }
}

/// Where a chat widget sits on a canvas taller than wide: a band nine
/// tenths of the canvas's width and a third of its height, centred across.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PortraitPlace {
    /// Under the top edge.
    Top,
    /// In the middle.
    Middle,
    /// Above the bottom edge.
    Bottom,
}

/// A widget's rectangle on a canvas, in the canvas's pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WidgetRect {
    /// Its left edge.
    pub x: u32,
    /// Its top edge.
    pub y: u32,
    /// Its size.
    pub size: Size,
}

impl PortraitPlace {
    /// Every place, from the top down.
    pub const ALL: [Self; 3] = [Self::Top, Self::Middle, Self::Bottom];

    /// The place on a canvas of `canvas` pixels, its sides from 1 to
    /// [`MAX_CHAT_WIDGET_SIDE`].
    #[must_use]
    pub fn on(self, canvas: Size) -> WidgetRect {
        let side = |pixels: u32| pixels.clamp(1, MAX_CHAT_WIDGET_SIDE);
        let width = side(canvas.width / 10 * 9);
        let height = side(canvas.height / 3);
        let below = canvas.height.saturating_sub(height);
        // The same margin above and below as on the sides.
        let margin = (canvas.width.saturating_sub(width) / 2).min(below / 2);
        WidgetRect {
            x: canvas.width.saturating_sub(width) / 2,
            y: match self {
                Self::Top => margin,
                Self::Middle => below / 2,
                Self::Bottom => below - margin,
            },
            size: Size::new(width, height),
        }
    }
}

/// Which messages a chat widget shows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct ChatWidgetFilter {
    /// Show only these platforms; empty shows every platform.
    pub platforms: BTreeSet<PlatformId>,
    /// Show every message, only those with a link, or only those without.
    pub links: LinkFilter,
}

impl ChatWidgetFilter {
    /// Whether `message` passes the filter.
    #[must_use]
    pub fn accepts(&self, message: &ChatMessage) -> bool {
        ChatFilter::default()
            .with_platforms(self.platforms.iter().cloned())
            .with_links(self.links)
            .accepts(message)
    }
}

/// Settings of a chat widget source.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ChatWidget {
    /// The size of the widget on the canvas, in pixels.
    pub size: Size,
    /// The font family.
    pub font: ChatFont,
    /// The font size, [`MIN_CHAT_FONT_PX`] to [`MAX_CHAT_FONT_PX`].
    pub font_px: u32,
    /// The colour of the messages' text, `0xRRGGBBAA`.
    pub text_rgba: u32,
    /// Whether author names take the colour their platform gives them;
    /// otherwise, and for authors without one, they take
    /// [`ChatWidget::text_rgba`].
    pub author_colors: bool,
    /// The colour behind the messages, `0xRRGGBBAA`; a zero alpha draws
    /// no background.
    pub background_rgba: u32,
    /// The opacity of the whole widget, in percent, 0 to 100.
    pub opacity_percent: u8,
    /// The space between two messages, in pixels.
    pub spacing_px: u32,
    /// The space between the widget's edge and its messages, in pixels.
    pub padding_px: u32,
    /// Whether each message starts with its platform's badge.
    pub badges: bool,
    /// How long a message stays, in seconds, 1 to
    /// [`MAX_CHAT_LIFETIME_SECS`]; `None` keeps it until newer messages
    /// push it out.
    pub lifetime_secs: Option<u32>,
    /// The most messages drawn at once, 1 to [`MAX_CHAT_WIDGET_MESSAGES`].
    pub max_messages: u32,
    /// Which messages are shown.
    pub filter: ChatWidgetFilter,
    /// How a message comes in, and goes when its lifetime ends.
    pub animation: ChatAnimation,
    /// Where the widget sits on a canvas taller than wide, such as the
    /// mobile one; `None` places it there as everywhere else, by its item.
    pub portrait: Option<PortraitPlace>,
}

/// Default size of a new chat widget: a column beside a 1080p game.
pub const DEFAULT_CHAT_WIDGET_SIZE: Size = Size::new(480, 720);

impl Default for ChatWidget {
    /// White sans-serif text at 24 pixels on a black background at 60 %
    /// alpha, badges on, messages kept until pushed out, at most 20.
    fn default() -> Self {
        Self {
            size: DEFAULT_CHAT_WIDGET_SIZE,
            font: ChatFont::Sans,
            font_px: 24,
            text_rgba: 0xFF_FF_FF_FF,
            author_colors: true,
            background_rgba: 0x00_00_00_99,
            opacity_percent: 100,
            spacing_px: 8,
            padding_px: 16,
            badges: true,
            lifetime_secs: None,
            max_messages: 20,
            filter: ChatWidgetFilter::default(),
            animation: ChatAnimation::None,
            portrait: None,
        }
    }
}

/// Why chat widget settings were refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatWidgetProblem {
    /// A side is 0 or larger than [`MAX_CHAT_WIDGET_SIDE`].
    Size,
    /// The font size is out of range.
    FontSize,
    /// The opacity is above 100 %.
    Opacity,
    /// The spacing or the padding is out of range.
    Spacing,
    /// The lifetime is 0 or longer than an hour.
    Lifetime,
    /// The message count is 0 or above [`MAX_CHAT_WIDGET_MESSAGES`].
    MessageCount,
    /// The filter lists too many platforms, or a platform identifier that
    /// is empty, too long, or not lower-case ASCII, digits and `-`.
    Platforms,
}

impl ChatWidget {
    /// Whether the settings are in range, and if not, the first problem.
    #[must_use]
    pub fn problem(&self) -> Option<ChatWidgetProblem> {
        let side = 1..=MAX_CHAT_WIDGET_SIDE;
        if !side.contains(&self.size.width) || !side.contains(&self.size.height) {
            Some(ChatWidgetProblem::Size)
        } else if !(MIN_CHAT_FONT_PX..=MAX_CHAT_FONT_PX).contains(&self.font_px) {
            Some(ChatWidgetProblem::FontSize)
        } else if self.opacity_percent > 100 {
            Some(ChatWidgetProblem::Opacity)
        } else if self.spacing_px > MAX_CHAT_SPACING_PX || self.padding_px > MAX_CHAT_PADDING_PX {
            Some(ChatWidgetProblem::Spacing)
        } else if self
            .lifetime_secs
            .is_some_and(|secs| !(1..=MAX_CHAT_LIFETIME_SECS).contains(&secs))
        {
            Some(ChatWidgetProblem::Lifetime)
        } else if !(1..=MAX_CHAT_WIDGET_MESSAGES).contains(&self.max_messages) {
            Some(ChatWidgetProblem::MessageCount)
        } else if self.filter.platforms.len() > MAX_CHAT_WIDGET_PLATFORMS
            || !self.filter.platforms.iter().all(platform_id_is_valid)
        {
            Some(ChatWidgetProblem::Platforms)
        } else {
            None
        }
    }

    /// The widget's own place on a canvas of `canvas` pixels, if it has one
    /// there: the canvas is taller than wide and the settings say where.
    #[must_use]
    pub fn place_on(&self, canvas: Size) -> Option<WidgetRect> {
        self.portrait
            .filter(|_| StudioCanvas::of_shape(canvas) == StudioCanvas::Mobile)
            .map(|place| place.on(canvas))
    }

    /// The widget as it is drawn on a canvas of `canvas` pixels: with the
    /// size of its own place there, if it has one.
    #[must_use]
    pub fn on_canvas(&self, canvas: Size) -> Self {
        Self {
            size: self.place_on(canvas).map_or(self.size, |place| place.size),
            ..self.clone()
        }
    }

    /// When `message` leaves, as its lifetime ends; `None` when it stays
    /// until pushed out.
    #[must_use]
    pub fn leaves_at(&self, message: &ChatMessage) -> Option<UnixMillis> {
        let lifetime = i64::from(self.lifetime_secs?) * 1000;
        Some(UnixMillis::from_millis(
            message.sent_at().as_millis().saturating_add(lifetime),
        ))
    }

    /// Whether `message`, sent at its time, is drawn at `now`: not
    /// removed, accepted by the filter, and younger than the lifetime. A
    /// message stamped in the future (a provider's clock ahead of ours) is
    /// as young as can be.
    #[must_use]
    pub fn shows(&self, message: &ChatMessage, now: UnixMillis) -> bool {
        !message.is_deleted()
            && self.filter.accepts(message)
            && self.lifetime_secs.is_none_or(|secs| {
                let age = now
                    .as_millis()
                    .saturating_sub(message.sent_at().as_millis());
                age < i64::from(secs) * 1000
            })
    }

    /// The entries of `entries` (oldest first, as a
    /// [`ChatHistory`](crate::chat::ChatHistory) lists them) drawn at
    /// `now`: the newest [`ChatWidget::max_messages`] that
    /// [`ChatWidget::shows`], oldest first.
    pub fn visible<'a, I>(&self, entries: I, now: UnixMillis) -> Vec<&'a ChatEntry>
    where
        I: IntoIterator<Item = &'a ChatEntry>,
        I::IntoIter: DoubleEndedIterator,
    {
        let max = usize::try_from(self.max_messages).unwrap_or(usize::MAX);
        let mut shown: Vec<&ChatEntry> = entries
            .into_iter()
            .rev()
            .filter(|entry| self.shows(entry.message(), now))
            .take(max)
            .collect();
        shown.reverse();
        shown
    }

    /// When the drawing of `shown` changes next on its own, as the oldest
    /// drawn message reaches the lifetime; `None` without a lifetime or a
    /// message. A renderer draws again then, or when a message arrives or
    /// is removed.
    #[must_use]
    pub fn next_expiry(&self, shown: &[&ChatEntry]) -> Option<UnixMillis> {
        shown
            .iter()
            .filter_map(|entry| self.leaves_at(entry.message()))
            .min_by_key(|at| at.as_millis())
    }
}

/// Whether `id` is a catalog-style platform identifier.
pub(super) fn platform_id_is_valid(id: &PlatformId) -> bool {
    let id = id.as_str();
    !id.is_empty()
        && id.len() <= MAX_CHAT_PLATFORM_ID_BYTES
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{ChatAuthor, ChatHistory, Segment};
    use std::num::NonZeroUsize;

    fn message(platform: &str, at: i64, text: &str) -> ChatMessage {
        ChatMessage::new(
            PlatformId::new(platform),
            UnixMillis::from_millis(at),
            ChatAuthor::new("viewer"),
            [Segment::Text(text.to_owned())],
        )
    }

    #[test]
    fn the_default_is_in_range() {
        assert_eq!(ChatWidget::default().problem(), None);
    }

    #[test]
    fn each_setting_out_of_range_is_named() {
        use ChatWidgetProblem as P;
        let with = |change: fn(&mut ChatWidget)| {
            let mut widget = ChatWidget::default();
            change(&mut widget);
            widget.problem()
        };
        assert_eq!(with(|w| w.size = Size::new(0, 10)), Some(P::Size));
        assert_eq!(with(|w| w.size = Size::new(10, 4097)), Some(P::Size));
        assert_eq!(with(|w| w.font_px = 7), Some(P::FontSize));
        assert_eq!(with(|w| w.font_px = 129), Some(P::FontSize));
        assert_eq!(with(|w| w.opacity_percent = 101), Some(P::Opacity));
        assert_eq!(with(|w| w.spacing_px = 129), Some(P::Spacing));
        assert_eq!(with(|w| w.padding_px = 257), Some(P::Spacing));
        assert_eq!(with(|w| w.lifetime_secs = Some(0)), Some(P::Lifetime));
        assert_eq!(with(|w| w.lifetime_secs = Some(3601)), Some(P::Lifetime));
        assert_eq!(with(|w| w.max_messages = 0), Some(P::MessageCount));
        assert_eq!(with(|w| w.max_messages = 101), Some(P::MessageCount));
        assert_eq!(
            with(|w| {
                w.filter.platforms.insert(PlatformId::new("Twitch"));
            }),
            Some(P::Platforms)
        );
        assert_eq!(
            with(|w| {
                w.filter.platforms.insert(PlatformId::new(""));
            }),
            Some(P::Platforms)
        );
        assert_eq!(
            with(|w| {
                w.filter.platforms = (0..65).map(|n| PlatformId::new(format!("p{n}"))).collect();
            }),
            Some(P::Platforms)
        );
        // The bounds themselves are in range.
        assert_eq!(
            with(|w| {
                w.size = Size::new(1, 4096);
                w.font_px = 128;
                w.opacity_percent = 0;
                w.spacing_px = 128;
                w.padding_px = 256;
                w.lifetime_secs = Some(3600);
                w.max_messages = 100;
                w.filter.platforms.insert(PlatformId::new("kick-2"));
            }),
            None
        );
    }

    #[test]
    fn removed_messages_are_never_shown() {
        let mut history = history([]);
        history.push(
            message("twitch", 0, "gone")
                .with_provider_id(crate::chat::ProviderId::new("a").unwrap()),
        );
        history.delete_message(
            &PlatformId::new("twitch"),
            &crate::chat::ProviderId::new("a").unwrap(),
        );
        let widget = ChatWidget::default();
        let entry = history.iter().next().unwrap();
        assert!(!widget.shows(entry.message(), UnixMillis::from_millis(0)));
    }

    #[test]
    fn the_filter_picks_platforms_and_links() {
        let mut widget = ChatWidget::default();
        widget.filter.platforms.insert(PlatformId::new("twitch"));
        let now = UnixMillis::from_millis(0);
        assert!(widget.shows(&message("twitch", 0, "hi"), now));
        assert!(!widget.shows(&message("youtube", 0, "hi"), now));
        widget.filter.links = LinkFilter::NoLinks;
        assert!(!widget.shows(&message("twitch", 0, "see https://x.test"), now));
    }

    fn history(messages: impl IntoIterator<Item = ChatMessage>) -> ChatHistory {
        let mut history = ChatHistory::new(NonZeroUsize::new(16).unwrap());
        for message in messages {
            history.push(message);
        }
        history
    }

    #[test]
    fn a_message_leaves_when_its_lifetime_is_over() {
        let mut widget = ChatWidget {
            lifetime_secs: Some(10),
            ..ChatWidget::default()
        };
        let sent = message("twitch", 1_000, "hi");
        assert!(widget.shows(&sent, UnixMillis::from_millis(1_000)));
        assert!(widget.shows(&sent, UnixMillis::from_millis(10_999)));
        assert!(!widget.shows(&sent, UnixMillis::from_millis(11_000)));
        // A message from a clock ahead of ours is shown.
        assert!(widget.shows(&sent, UnixMillis::from_millis(0)));
        let history = history([sent.clone(), message("twitch", 3_000, "later")]);
        let shown = widget.visible(history.iter(), UnixMillis::from_millis(2_000));
        assert_eq!(
            widget.next_expiry(&shown),
            Some(UnixMillis::from_millis(11_000))
        );
        widget.lifetime_secs = None;
        assert!(widget.shows(&sent, UnixMillis::from_millis(i64::MAX)));
        assert_eq!(widget.next_expiry(&shown), None);
    }

    #[test]
    fn a_message_comes_in_and_goes_as_its_animation_says() {
        let ms = Duration::from_millis;
        let fade = |age, left| ChatAnimation::Fade.at(ms(age), left).opacity_permille;
        assert_eq!(fade(0, None), 0);
        assert_eq!(fade(150, None), 500);
        assert_eq!(fade(300, None), 1000);
        assert_eq!(fade(3_600_000, None), 1000, "it stays until pushed out");
        assert_eq!(fade(5_000, Some(ms(150))), 500, "its lifetime ends");
        assert_eq!(fade(5_000, Some(ms(0))), 0);
        let slide = ChatAnimation::Slide.at(ms(75), None);
        assert_eq!((slide.opacity_permille, slide.shift_permille), (250, 750));
        for animation in ChatAnimation::ALL {
            assert_eq!(animation.at(ms(300), None), ChatLineLook::FULL);
        }
        assert_eq!(ChatAnimation::None.at(ms(0), None), ChatLineLook::FULL);
    }

    #[test]
    fn a_tall_canvas_has_a_layout_of_its_own() {
        let (pc, mobile) = (Size::new(1920, 1080), Size::new(1080, 1920));
        let on = |portrait| ChatWidget {
            portrait,
            ..ChatWidget::default()
        };
        assert_eq!(on(None).place_on(mobile), None);
        assert_eq!(on(None).on_canvas(mobile), on(None));
        let size = Size::new(972, 640);
        let [top, middle, bottom] =
            PortraitPlace::ALL.map(|place| on(Some(place)).place_on(mobile).unwrap());
        assert_eq!(top, WidgetRect { x: 54, y: 54, size });
        assert_eq!(
            middle,
            WidgetRect {
                x: 54,
                y: 640,
                size
            }
        );
        assert_eq!(
            bottom,
            WidgetRect {
                x: 54,
                y: 1226,
                size
            }
        );
        let widget = on(Some(PortraitPlace::Bottom));
        assert_eq!(widget.place_on(pc), None);
        assert_eq!(widget.place_on(Size::new(1080, 1080)), None, "not taller");
        assert_eq!(widget.on_canvas(mobile).size, size);
        assert_eq!(widget.on_canvas(pc).size, DEFAULT_CHAT_WIDGET_SIZE);
        // Any canvas gives a size the widget may have, inside it.
        for canvas in [Size::new(1, 2), Size::new(2, 3), Size::new(8192, 16384)] {
            for place in PortraitPlace::ALL {
                let widget = on(Some(place));
                let rect = widget.place_on(canvas).unwrap();
                assert_eq!(widget.on_canvas(canvas).problem(), None);
                assert!(rect.x + rect.size.width <= canvas.width, "{canvas:?}");
                assert!(rect.y + rect.size.height <= canvas.height, "{canvas:?}");
            }
        }
    }

    #[test]
    fn visible_keeps_the_newest_in_order() {
        let mut widget = ChatWidget {
            max_messages: 2,
            ..ChatWidget::default()
        };
        widget.filter.platforms.insert(PlatformId::new("twitch"));
        let history = history([
            message("twitch", 1, "one"),
            message("twitch", 2, "two"),
            message("youtube", 3, "elsewhere"),
            message("twitch", 4, "three"),
        ]);
        let shown = widget.visible(history.iter(), UnixMillis::from_millis(5));
        let texts: Vec<String> = shown.iter().map(|e| e.message().plain_text()).collect();
        assert_eq!(texts, ["two", "three"]);
    }
}
