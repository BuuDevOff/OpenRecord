//! The English table of the graphics card and the threads (ADR-0345): their
//! section in Settings > Advanced.

use super::Key;

/// The keys of the section with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::ProcessingSection, "Graphics card and threads"),
    (Key::ProcessingUnavailable, "Choosing the graphics card and the threads is not available in this build."),
    (Key::ProcessingReading, "Listing the graphics cards."),
    (Key::ProcessingNotRead, "Could not read these settings: {reason}"),
    (Key::ProcessingNotSaved, "Not saved: {reason}"),
    (Key::ProcessingApplies, "Used by the next recording or stream."),
    (Key::ProcessingAutomatic, "Automatic"),
    (Key::ProcessingCard, "Graphics card for recording and streaming"),
    (Key::ProcessingCardHelp, "Composes and encodes the scene. Microsoft's software encoder takes over if the card has none that opens."),
    (Key::ProcessingCardNumbered, "{name} (no. {number})"),
    (Key::ProcessingCardGone, "The chosen card, not there"),
    (Key::ProcessingCardGoneHelp, "The graphics card you chose is not in this computer now. The automatic choice is used until it is back."),
    (Key::ProcessingOneCard, "This computer has one graphics card: {name}. There is nothing to choose."),
    (Key::ProcessingNoCard, "Windows lists no graphics card: the scene is composed on the processor."),
    (Key::ProcessingCardsNotListed, "Could not list the graphics cards: {reason}"),
    (Key::ProcessingThreads, "Threads of the software encoder"),
    (Key::ProcessingThreadsHelp, "Only when the processor encodes. Fewer threads leave more for your game, but may drop frames."),
];
