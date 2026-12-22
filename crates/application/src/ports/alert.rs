//! Alert widget sources drawn into frames (ADR-0239).
//!
//! An [`AlertWidgetRenderer`] turns a widget's settings, the card of the
//! alert shown (if any) and how far it has come in or gone into one RGBA8
//! frame of the widget's size: the compositors then place it like a still
//! image. The card holds viewers' names and messages: an adapter never
//! logs them and never repeats them in an error.

use openrecord_domain::alert::AlertCard;
use openrecord_domain::source::{AlertLook, AlertWidget};
use openrecord_media_core::VideoFrame;

/// Draws alert widget sources.
pub trait AlertWidgetRenderer: Send + Sync {
    /// Draw `card` with `widget`'s look, as `look` says at this moment of
    /// its life, into an RGBA8 frame with straight alpha, exactly
    /// `widget.size`. Without a card, or with a look of no opacity, the
    /// frame is transparent.
    ///
    /// # Errors
    ///
    /// Why the widget cannot be drawn (settings out of range, no font), in
    /// one sentence for the user that never quotes a card.
    fn render(
        &self,
        widget: &AlertWidget,
        card: Option<&AlertCard>,
        look: AlertLook,
    ) -> Result<VideoFrame, String>;
}
