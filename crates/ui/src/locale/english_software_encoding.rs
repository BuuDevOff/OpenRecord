//! The English table of encoding on the processor (ADR-0349): the memory
//! it needs, said in Settings > Video, and the notification of an encoder
//! that does not keep up.

use super::Key;

/// The keys of encoding on the processor with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::SoftwareLargeMemory,
        "This computer encodes on its processor, and recording and streaming these canvases \
         may take up to {needed} GB of memory, of which {free} GB is free now. Before you \
         start, close other programs, turn off a canvas or make it smaller.",
    ),
    (
        Key::SoftwareLargeMemorySmall,
        "This computer encodes on its processor, and recording and streaming these canvases \
         may take up to {needed} GB of memory, of which {free} GB is free now. Before you \
         start, close other programs or turn off a canvas.",
    ),
    (
        Key::SoftwareBehind,
        "This computer does not encode fast enough: {percent}% of the pictures are left out.",
    ),
    (
        Key::SoftwareBehindFasterPreset,
        "The sound is complete, and a recording plays as usual. For the next start, choose \
         a faster preset in Settings > Output, or a smaller canvas or a lower frame rate in \
         Settings > Video.",
    ),
    (
        Key::SoftwareBehindSmallerPicture,
        "The sound is complete, and a recording plays as usual. For the next start, choose \
         a smaller canvas or a lower frame rate in Settings > Video.",
    ),
    (
        Key::SoftwareBehindLessWork,
        "The sound is complete, and a recording plays as usual. For the next start, choose \
         a lower frame rate or turn off a canvas in Settings > Video, or close other \
         programs. Settings > Output says why a faster encoder is not used.",
    ),
];
