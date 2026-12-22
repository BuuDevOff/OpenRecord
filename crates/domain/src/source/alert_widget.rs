//! Alert widget sources (ADR-0239): the alerts of the linked channels
//! (follows, subscriptions, raids, cheers, donations) drawn on a canvas
//! for the audience, one at a time.
//!
//! An [`AlertWidget`] holds how an alert looks (font, colours, opacity,
//! background, padding), how it comes and goes ([`AlertAnimation`]), how
//! alerts follow one another ([`AlertWidget::pacing`]) and which alerts
//! it shows ([`AlertWidget::accepts`]). It is saved with the scene like
//! any other source settings. How an alert looks at one moment of its
//! life is a pure function of its age ([`AlertAnimation::at`]), so a test
//! needs no clock.

use std::collections::BTreeSet;
use std::num::NonZeroU32;
use std::time::Duration;

use super::chat_widget::{platform_id_is_valid, ChatFont, MAX_CHAT_WIDGET_PLATFORMS};
use crate::alert::{AlertEvent, AlertKindTag, AlertPacing};
use crate::canvas::Size;
use crate::chat::RateLimit;
use crate::platform::PlatformId;

/// Smallest font size of an alert widget, in pixels.
pub const MIN_ALERT_FONT_PX: u32 = 8;
/// Largest font size of an alert widget, in pixels.
pub const MAX_ALERT_FONT_PX: u32 = 160;
/// Largest space between the widget's edge and its text, in pixels.
pub const MAX_ALERT_PADDING_PX: u32 = 256;
/// Longest time one alert is shown, in seconds.
pub const MAX_ALERT_SHOWN_SECS: u32 = 60;
/// Longest gap between two alerts, in seconds.
pub const MAX_ALERT_GAP_SECS: u32 = 60;
/// Most alerts a widget starts in one minute.
pub const MAX_ALERTS_PER_MINUTE: u32 = 60;
/// Largest side of an alert widget, in pixels.
pub const MAX_ALERT_WIDGET_SIDE: u32 = 4096;

/// How long an alert takes to come in, and to go, at most.
const TRANSITION: Duration = Duration::from_millis(300);

/// How an alert comes in and goes away.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum AlertAnimation {
    /// It appears and disappears at once.
    None,
    /// It fades in and out.
    #[default]
    Fade,
    /// It slides up from below the widget, and back down.
    Slide,
    /// It grows from a smaller size, and shrinks away.
    Pop,
}

/// How an alert is drawn at one moment of its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlertLook {
    /// Its opacity, in thousandths, 0 to 1000, on top of the widget's.
    pub opacity_permille: u16,
    /// How far below its place it is drawn, in thousandths of the
    /// widget's height, 0 to 1000.
    pub drop_permille: u16,
    /// Its size, in thousandths of its full size, about its centre, 0 to
    /// 1000.
    pub scale_permille: u16,
}

impl AlertLook {
    /// Drawn in full, in its place.
    pub const FULL: Self = Self {
        opacity_permille: 1000,
        drop_permille: 0,
        scale_permille: 1000,
    };

    /// Not drawn.
    pub const GONE: Self = Self {
        opacity_permille: 0,
        drop_permille: 0,
        scale_permille: 1000,
    };
}

impl AlertAnimation {
    /// Every animation, in the order menus list them.
    pub const ALL: [Self; 4] = [Self::None, Self::Fade, Self::Slide, Self::Pop];

    /// How an alert shown for `shown_for` is drawn `age` after it started:
    /// coming in during the first 300 ms (or the first half of a shorter
    /// alert), going during the last ones, in full in between, and gone
    /// from `shown_for` on.
    #[must_use]
    pub fn at(self, age: Duration, shown_for: Duration) -> AlertLook {
        if age >= shown_for {
            return AlertLook::GONE;
        }
        let transition = TRANSITION.min(shown_for / 2);
        let left = shown_for.saturating_sub(age);
        // How far in, in thousandths: 0 at either end, 1000 in between.
        let progress = if transition.is_zero() {
            1000
        } else {
            let edge = age.min(left);
            if edge >= transition {
                1000
            } else {
                // At most 1000: edge < transition.
                u16::try_from(edge.as_micros() * 1000 / transition.as_micros()).unwrap_or(1000)
            }
        };
        match self {
            Self::None => AlertLook::FULL,
            Self::Fade => AlertLook {
                opacity_permille: progress,
                ..AlertLook::FULL
            },
            Self::Slide => AlertLook {
                drop_permille: 1000 - progress,
                ..AlertLook::FULL
            },
            Self::Pop => AlertLook {
                opacity_permille: progress,
                // From 60 % to full size.
                scale_permille: 600 + progress * 2 / 5,
                ..AlertLook::FULL
            },
        }
    }
}

/// Settings of an alert widget source.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AlertWidget {
    /// The size of the widget on the canvas, in pixels.
    pub size: Size,
    /// The font family.
    pub font: ChatFont,
    /// The font size of the alert's sentence, [`MIN_ALERT_FONT_PX`] to
    /// [`MAX_ALERT_FONT_PX`]; the viewer's message is drawn smaller.
    pub font_px: u32,
    /// The colour of the text, `0xRRGGBBAA`.
    pub text_rgba: u32,
    /// The colour of the band along the alert's edge, `0xRRGGBBAA`.
    pub accent_rgba: u32,
    /// The colour behind the alert, `0xRRGGBBAA`; a zero alpha draws no
    /// background.
    pub background_rgba: u32,
    /// The opacity of the whole widget, in percent, 0 to 100.
    pub opacity_percent: u8,
    /// The space between the widget's edge and its text, in pixels.
    pub padding_px: u32,
    /// How an alert comes in and goes.
    pub animation: AlertAnimation,
    /// How long one alert is shown, 1 to [`MAX_ALERT_SHOWN_SECS`]
    /// seconds.
    pub shown_secs: u32,
    /// How long the widget stays empty between two alerts, 0 to
    /// [`MAX_ALERT_GAP_SECS`] seconds.
    pub gap_secs: u32,
    /// The most alerts started in any minute, 1 to
    /// [`MAX_ALERTS_PER_MINUTE`]; the others wait.
    pub max_per_minute: u32,
    /// The kinds of alert shown; the others are left out.
    pub kinds: BTreeSet<AlertKindTag>,
    /// Whether the viewer's message of a subscription, a cheer or a
    /// donation is drawn under the sentence.
    pub show_message: bool,
    /// Show only alerts of these platforms; empty shows every platform.
    pub platforms: BTreeSet<PlatformId>,
}

/// Default size of a new alert widget: a band across the top third of a
/// 1080p canvas.
pub const DEFAULT_ALERT_WIDGET_SIZE: Size = Size::new(960, 200);

impl Default for AlertWidget {
    /// White sans-serif text at 40 pixels on black at 80 % alpha with a
    /// violet band, fading, five seconds each, one second apart, twelve a
    /// minute at most, every kind, messages shown.
    fn default() -> Self {
        Self {
            size: DEFAULT_ALERT_WIDGET_SIZE,
            font: ChatFont::Sans,
            font_px: 40,
            text_rgba: 0xFF_FF_FF_FF,
            accent_rgba: 0x7C_3A_ED_FF,
            background_rgba: 0x00_00_00_CC,
            opacity_percent: 100,
            padding_px: 24,
            animation: AlertAnimation::Fade,
            shown_secs: 5,
            gap_secs: 1,
            max_per_minute: 12,
            kinds: AlertKindTag::ALL.into_iter().collect(),
            show_message: true,
            platforms: BTreeSet::new(),
        }
    }
}

/// Why alert widget settings were refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertWidgetProblem {
    /// A side is 0 or larger than [`MAX_ALERT_WIDGET_SIDE`].
    Size,
    /// The font size is out of range.
    FontSize,
    /// The opacity is above 100 %.
    Opacity,
    /// The padding is out of range.
    Padding,
    /// The time an alert is shown, the gap or the number per minute is
    /// out of range.
    Pacing,
    /// The filter lists too many platforms, or a platform identifier that
    /// is empty, too long, or not lower-case ASCII, digits and `-`.
    Platforms,
}

impl AlertWidget {
    /// Whether the settings are in range, and if not, the first problem.
    #[must_use]
    pub fn problem(&self) -> Option<AlertWidgetProblem> {
        let side = 1..=MAX_ALERT_WIDGET_SIDE;
        if !side.contains(&self.size.width) || !side.contains(&self.size.height) {
            Some(AlertWidgetProblem::Size)
        } else if !(MIN_ALERT_FONT_PX..=MAX_ALERT_FONT_PX).contains(&self.font_px) {
            Some(AlertWidgetProblem::FontSize)
        } else if self.opacity_percent > 100 {
            Some(AlertWidgetProblem::Opacity)
        } else if self.padding_px > MAX_ALERT_PADDING_PX {
            Some(AlertWidgetProblem::Padding)
        } else if !(1..=MAX_ALERT_SHOWN_SECS).contains(&self.shown_secs)
            || self.gap_secs > MAX_ALERT_GAP_SECS
            || !(1..=MAX_ALERTS_PER_MINUTE).contains(&self.max_per_minute)
        {
            Some(AlertWidgetProblem::Pacing)
        } else if self.platforms.len() > MAX_CHAT_WIDGET_PLATFORMS
            || !self.platforms.iter().all(platform_id_is_valid)
        {
            Some(AlertWidgetProblem::Platforms)
        } else {
            None
        }
    }

    /// How the widget's alerts follow one another. Settings out of range
    /// are brought into it.
    #[must_use]
    pub fn pacing(&self) -> AlertPacing {
        let per_minute = self.max_per_minute.clamp(1, MAX_ALERTS_PER_MINUTE);
        AlertPacing {
            shown_for: Duration::from_secs(u64::from(
                self.shown_secs.clamp(1, MAX_ALERT_SHOWN_SECS),
            )),
            gap: Duration::from_secs(u64::from(self.gap_secs.min(MAX_ALERT_GAP_SECS))),
            limit: RateLimit::new(
                NonZeroU32::new(per_minute).unwrap_or(NonZeroU32::MIN),
                Duration::from_secs(60),
            ),
        }
    }

    /// Whether the widget shows `event`: its kind is chosen, and its
    /// platform too when the widget names platforms.
    #[must_use]
    pub fn accepts(&self, event: &AlertEvent) -> bool {
        self.kinds.contains(&event.kind().tag())
            && (self.platforms.is_empty() || self.platforms.contains(event.platform()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alert::AlertKind;
    use crate::chat::UnixMillis;

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    #[test]
    fn the_default_is_in_range() {
        assert_eq!(AlertWidget::default().problem(), None);
    }

    #[test]
    fn each_setting_out_of_range_is_named() {
        use AlertWidgetProblem as P;
        let with = |change: fn(&mut AlertWidget)| {
            let mut widget = AlertWidget::default();
            change(&mut widget);
            widget.problem()
        };
        assert_eq!(with(|w| w.size = Size::new(0, 10)), Some(P::Size));
        assert_eq!(with(|w| w.size = Size::new(4097, 10)), Some(P::Size));
        assert_eq!(with(|w| w.font_px = 7), Some(P::FontSize));
        assert_eq!(with(|w| w.font_px = 161), Some(P::FontSize));
        assert_eq!(with(|w| w.opacity_percent = 101), Some(P::Opacity));
        assert_eq!(with(|w| w.padding_px = 257), Some(P::Padding));
        assert_eq!(with(|w| w.shown_secs = 0), Some(P::Pacing));
        assert_eq!(with(|w| w.shown_secs = 61), Some(P::Pacing));
        assert_eq!(with(|w| w.gap_secs = 61), Some(P::Pacing));
        assert_eq!(with(|w| w.max_per_minute = 0), Some(P::Pacing));
        assert_eq!(with(|w| w.max_per_minute = 61), Some(P::Pacing));
        assert_eq!(
            with(|w| {
                w.platforms.insert(PlatformId::new("Twitch"));
            }),
            Some(P::Platforms)
        );
        assert_eq!(
            with(|w| {
                w.size = Size::new(4096, 1);
                w.font_px = 160;
                w.opacity_percent = 0;
                w.padding_px = 256;
                w.shown_secs = 60;
                w.gap_secs = 60;
                w.max_per_minute = 60;
                w.kinds.clear();
                w.platforms.insert(PlatformId::new("youtube"));
            }),
            None
        );
    }

    #[test]
    fn the_pacing_follows_the_settings() {
        let widget = AlertWidget {
            shown_secs: 8,
            gap_secs: 2,
            max_per_minute: 3,
            ..AlertWidget::default()
        };
        let pacing = widget.pacing();
        assert_eq!(pacing.shown_for, Duration::from_secs(8));
        assert_eq!(pacing.gap, Duration::from_secs(2));
        assert_eq!(pacing.limit.max.get(), 3);
        assert_eq!(pacing.limit.window, Duration::from_secs(60));
        let wild = AlertWidget {
            shown_secs: 0,
            max_per_minute: 0,
            gap_secs: 1000,
            ..AlertWidget::default()
        };
        assert_eq!(wild.pacing().shown_for, Duration::from_secs(1));
        assert_eq!(wild.pacing().limit.max.get(), 1);
        assert_eq!(wild.pacing().gap, Duration::from_secs(60));
    }

    #[test]
    fn the_widget_picks_kinds_and_platforms() {
        let at = UnixMillis::from_millis(0);
        let follow =
            |platform: &str| AlertEvent::new(PlatformId::new(platform), AlertKind::Follow, "a", at);
        let mut widget = AlertWidget::default();
        assert!(widget.accepts(&follow("twitch")));
        widget.kinds.remove(&AlertKindTag::Follow);
        assert!(!widget.accepts(&follow("twitch")));
        widget.kinds.insert(AlertKindTag::Follow);
        widget.platforms.insert(PlatformId::new("youtube"));
        assert!(!widget.accepts(&follow("twitch")));
        assert!(widget.accepts(&follow("youtube")));
    }

    #[test]
    fn a_fade_comes_in_and_goes_away() {
        let shown = Duration::from_secs(5);
        let fade = |age| AlertAnimation::Fade.at(ms(age), shown).opacity_permille;
        assert_eq!(fade(0), 0);
        assert_eq!(fade(150), 500);
        assert_eq!(fade(300), 1000);
        assert_eq!(fade(2500), 1000);
        assert_eq!(fade(4850), 500);
        assert_eq!(fade(4999), 3);
        assert_eq!(fade(5000), 0);
        assert_eq!(AlertAnimation::Fade.at(ms(9000), shown), AlertLook::GONE);
    }

    #[test]
    fn a_slide_rises_and_a_pop_grows() {
        let shown = Duration::from_secs(5);
        let slide = AlertAnimation::Slide.at(ms(150), shown);
        assert_eq!(slide.drop_permille, 500);
        assert_eq!(slide.opacity_permille, 1000);
        assert_eq!(AlertAnimation::Slide.at(ms(1000), shown), AlertLook::FULL);
        let pop = AlertAnimation::Pop.at(ms(0), shown);
        assert_eq!((pop.scale_permille, pop.opacity_permille), (600, 0));
        assert_eq!(AlertAnimation::Pop.at(ms(150), shown).scale_permille, 800);
        assert_eq!(AlertAnimation::Pop.at(ms(2000), shown), AlertLook::FULL);
        assert_eq!(AlertAnimation::None.at(ms(0), shown), AlertLook::FULL);
        assert_eq!(AlertAnimation::None.at(shown, shown), AlertLook::GONE);
    }

    #[test]
    fn a_short_alert_spends_half_its_time_coming_and_going() {
        let shown = ms(400);
        let fade = |age| AlertAnimation::Fade.at(ms(age), shown).opacity_permille;
        assert_eq!(fade(100), 500);
        assert_eq!(fade(200), 1000);
        assert_eq!(fade(300), 500);
        // Too short to animate: shown in full.
        assert_eq!(
            AlertAnimation::Fade.at(Duration::ZERO, Duration::from_nanos(1)),
            AlertLook::FULL
        );
    }
}
