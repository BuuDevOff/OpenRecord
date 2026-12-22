//! How finely the preview stage draws the program (`TASK.md` 11.8,
//! ADR-0095).
//!
//! The stage asks the program preview for frames the size of the PC
//! canvas well in physical pixels (ADR-0028). A lower quality asks for a
//! share of that size on each side, and GPUI scales the frame up to fill
//! the well: fewer pixels are composited, converted and uploaded for each
//! preview frame. Recordings, streams and the program output do not
//! depend on the preview, so they keep their own size.
//!
//! The choice lives in a GPUI global that the display settings set
//! (`views::shell::display_settings`, ADR-0161), which keep it in the
//! preferences. The opt-in adaptive policy (ADR-0220) may cap it while
//! the machine is loaded: the cap lives in a global of its own, so the
//! user's choice, shown and kept by the display settings, never changes.
//! Views draw at [`PreviewQuality::drawn`].

use gpui::{App, Global};
use openrecord_application::services::adaptive_policy::PreviewLevel;

use crate::locale::{text, Key, Language};

/// How finely the preview stage draws the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PreviewQuality {
    /// Every physical pixel of the well.
    #[default]
    Full,
    /// Three quarters of the well's size on each side: about 56 % of its
    /// pixels.
    Balanced,
    /// Half of the well's size on each side: a quarter of its pixels.
    Low,
}

impl Global for PreviewQuality {}

/// The adaptive policy's cap on the preview quality; Full is no cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct PreviewCap(PreviewQuality);

impl Global for PreviewCap {}

impl PreviewQuality {
    /// Every choice, finest first, in the order the Appearance page shows
    /// them.
    pub const ALL: [Self; 3] = [Self::Full, Self::Balanced, Self::Low];

    /// The name the Appearance page shows, in `language`.
    #[must_use]
    pub(crate) fn label(self, language: Language) -> &'static str {
        let key = match self {
            Self::Full => Key::PreviewQualityFull,
            Self::Balanced => Key::PreviewQualityBalanced,
            Self::Low => Key::PreviewQualityLow,
        };
        text(key, language)
    }

    /// The share of the well's size, on each side, the preview is drawn
    /// at.
    #[must_use]
    pub const fn factor(self) -> f32 {
        match self {
            Self::Full => 1.0,
            Self::Balanced => 0.75,
            Self::Low => 0.5,
        }
    }

    /// Physical pixels of preview frame per logical pixel of the well, on
    /// a display of `display_scale` physical pixels per logical pixel.
    #[must_use]
    pub fn frame_scale(self, display_scale: f32) -> f32 {
        display_scale * self.factor()
    }

    /// The quality in force; Full until the display settings choose one.
    #[must_use]
    pub fn current(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }

    /// The quality the preview is drawn at: the user's choice, or the
    /// adaptive policy's cap when that is coarser.
    #[must_use]
    pub fn drawn(cx: &App) -> Self {
        let chosen = Self::current(cx);
        let cap = cx.try_global::<PreviewCap>().copied().unwrap_or_default().0;
        if cap.factor() < chosen.factor() {
            cap
        } else {
            chosen
        }
    }

    /// The cap the adaptive policy's `level` stands for.
    #[must_use]
    pub const fn for_level(level: PreviewLevel) -> Self {
        match level {
            PreviewLevel::Full => Self::Full,
            PreviewLevel::Reduced => Self::Balanced,
            PreviewLevel::Lowest => Self::Low,
        }
    }

    /// Cap the drawn quality at `cap` for the adaptive policy; Full lifts
    /// the cap. The user's choice stays as it is. The observers of the
    /// quality are told, so the preview asks for frames of the new size
    /// at its next poll.
    pub fn cap(cap: Self, cx: &mut App) {
        if cx.try_global::<PreviewCap>().copied().unwrap_or_default() == PreviewCap(cap) {
            return;
        }
        cx.set_global(PreviewCap(cap));
        let chosen = Self::current(cx);
        cx.set_global(chosen);
    }

    /// Put `quality` in force. The preview stage observes the global and
    /// asks for frames of the new size at its next poll. The display
    /// settings call it; to keep a choice, change them instead.
    pub fn choose(quality: Self, cx: &mut App) {
        if cx.try_global::<Self>() != Some(&quality) {
            cx.set_global(quality);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_is_the_default_and_each_choice_draws_fewer_pixels_than_the_last() {
        assert_eq!(PreviewQuality::default(), PreviewQuality::Full);
        assert_eq!(PreviewQuality::ALL[0], PreviewQuality::Full);
        let mut last = f32::INFINITY;
        for quality in PreviewQuality::ALL {
            let factor = quality.factor();
            assert!(factor > 0.0 && factor <= 1.0, "{quality:?}");
            assert!(factor < last, "{quality:?} draws fewer pixels");
            last = factor;
        }
        assert!((PreviewQuality::Full.factor() - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn labels_are_short_distinct_words_in_sentence_case() {
        for language in Language::ALL {
            let labels: Vec<&str> = PreviewQuality::ALL
                .iter()
                .map(|q| q.label(language))
                .collect();
            for label in &labels {
                assert!(!label.is_empty() && label.chars().count() <= 12, "{label}");
                assert!(label.chars().next().is_some_and(char::is_uppercase));
                assert!(label.chars().skip(1).all(char::is_lowercase), "{label}");
            }
            for (index, label) in labels.iter().enumerate() {
                assert!(!labels[index + 1..].contains(label), "{label} twice");
            }
        }
        assert_eq!(
            PreviewQuality::Balanced.label(Language::French),
            "Équilibrée"
        );
    }

    #[test]
    fn the_frame_scale_is_the_display_scale_times_the_share() {
        let close = |a: f32, b: f32| (a - b).abs() < 1e-6;
        assert!(close(PreviewQuality::Full.frame_scale(1.5), 1.5));
        assert!(close(PreviewQuality::Balanced.frame_scale(2.0), 1.5));
        assert!(close(PreviewQuality::Low.frame_scale(1.25), 0.625));
    }

    #[test]
    fn a_cap_lowers_what_is_drawn_and_never_the_choice() {
        let app = gpui::TestAppContext::single();
        let told = std::rc::Rc::new(std::cell::Cell::new(0_u32));
        let counter = std::rc::Rc::clone(&told);
        let _watch = app.update(|cx| {
            cx.observe_global::<PreviewQuality>(move |_| counter.set(counter.get() + 1))
        });
        app.update(|cx| PreviewQuality::choose(PreviewQuality::Balanced, cx));
        let before = told.get();

        app.update(|cx| PreviewQuality::cap(PreviewQuality::Low, cx));
        assert!(told.get() > before, "the observers are told");
        app.update(|cx| {
            assert_eq!(PreviewQuality::current(cx), PreviewQuality::Balanced);
            assert_eq!(PreviewQuality::drawn(cx), PreviewQuality::Low);
            // A cap finer than the choice draws the choice.
            PreviewQuality::choose(PreviewQuality::Low, cx);
            PreviewQuality::cap(PreviewQuality::Balanced, cx);
            assert_eq!(PreviewQuality::drawn(cx), PreviewQuality::Low);
        });

        // The same cap again tells nobody.
        let settled = told.get();
        app.update(|cx| PreviewQuality::cap(PreviewQuality::Balanced, cx));
        assert_eq!(told.get(), settled);

        app.update(|cx| {
            PreviewQuality::choose(PreviewQuality::Full, cx);
            PreviewQuality::cap(PreviewQuality::Full, cx);
            assert_eq!(PreviewQuality::drawn(cx), PreviewQuality::Full);
            assert_eq!(PreviewQuality::current(cx), PreviewQuality::Full);
        });
    }

    #[test]
    fn each_policy_level_caps_at_its_quality() {
        assert_eq!(
            PreviewQuality::for_level(PreviewLevel::Full),
            PreviewQuality::Full
        );
        assert_eq!(
            PreviewQuality::for_level(PreviewLevel::Reduced),
            PreviewQuality::Balanced
        );
        assert_eq!(
            PreviewQuality::for_level(PreviewLevel::Lowest),
            PreviewQuality::Low
        );
    }

    #[test]
    fn the_choice_is_kept_in_a_global_for_the_session() {
        let app = gpui::TestAppContext::single();
        app.update(|cx| {
            assert_eq!(PreviewQuality::current(cx), PreviewQuality::Full);
            PreviewQuality::choose(PreviewQuality::Low, cx);
            assert_eq!(PreviewQuality::current(cx), PreviewQuality::Low);
            PreviewQuality::choose(PreviewQuality::Full, cx);
            assert_eq!(PreviewQuality::current(cx), PreviewQuality::Full);
        });
    }
}
