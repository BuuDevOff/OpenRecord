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
    (Key::ProcessingApplies, "A change is used by the next recording or stream that starts. What is running keeps its card and its threads."),
    (Key::ProcessingAutomatic, "Automatic"),
    (Key::ProcessingCard, "Graphics card for recording and streaming"),
    (Key::ProcessingCardHelp, "Composes the scene and encodes it. Automatic takes the first card whose encoder opens. If the chosen card has no encoder that opens, Microsoft's software encoder is used. The preview and the virtual camera stay on the card of the main display."),
    (Key::ProcessingCardNumbered, "{name} (no. {number})"),
    (Key::ProcessingCardGone, "The chosen card, not there"),
    (Key::ProcessingCardGoneHelp, "The graphics card you chose is not in this computer now. The automatic choice is used until it is back."),
    (Key::ProcessingOneCard, "This computer has one graphics card: {name}. There is nothing to choose."),
    (Key::ProcessingNoCard, "Windows lists no graphics card: the scene is composed on the processor."),
    (Key::ProcessingCardsNotListed, "Could not list the graphics cards: {reason}"),
    (Key::ProcessingThreads, "Threads of the software encoder"),
    (Key::ProcessingThreadsHelp, "Only when the processor encodes: a graphics card's encoder does not use it. Fewer threads leave more of the processor to your game, and may drop frames. Microsoft's encoder takes 16 at most."),
];
