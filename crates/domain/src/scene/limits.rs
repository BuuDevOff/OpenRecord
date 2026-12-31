//! Limits of a scene collection (ADR-0026).
//!
//! They bound memory and work for anything a file or an import can hold,
//! and keep every float finite and in a range where `f32` still resolves
//! a pixel.

/// Most scenes in a collection.
pub const MAX_SCENES: usize = 1000;

/// Most sources in a collection.
pub const MAX_SOURCES: usize = 5000;

/// Most items of one scene on each canvas, members of groups included.
pub const MAX_ITEMS_PER_SCENE: usize = 1000;

/// Most items in a collection, on both canvases, members of groups
/// included.
pub const MAX_ITEMS: usize = 20_000;

/// Longest chain of scenes nested in one another: a scene that places a
/// scene is one level deep.
pub const MAX_NESTING_DEPTH: usize = 8;

/// Longest name, in characters.
pub const MAX_NAME_CHARS: usize = 100;

/// Longest text of a text source, in characters.
pub const MAX_TEXT_CHARS: usize = 4096;

/// Largest font size of a text source, in pixels.
pub const MAX_TEXT_SIZE_PX: u32 = 1024;

/// Widest outline of a text source, in pixels.
pub const MAX_TEXT_OUTLINE_PX: u32 = 64;

/// Longest image path, in UTF-8 bytes.
pub const MAX_PATH_BYTES: usize = 4096;

/// Most image files a slideshow source lists, or reads from its folder
/// (ADR-0165).
pub const MAX_SLIDES: usize = 1000;

/// Most video files a media playlist source lists (ADR-0274).
pub const MAX_PLAYLIST_FILES: usize = 1000;

/// Shortest time a slideshow shows each image, in milliseconds.
pub const MIN_SLIDE_MS: u32 = 500;

/// Longest time a slideshow shows each image, in milliseconds: one hour.
pub const MAX_SLIDE_MS: u32 = 3_600_000;

/// Longest fade between two images of a slideshow, in milliseconds.
pub const MAX_FADE_MS: u32 = 10_000;

/// Longest capture key, in UTF-8 bytes.
pub const MAX_CAPTURE_KEY_BYTES: usize = 512;

/// Longest capture label, in UTF-8 bytes.
pub const MAX_CAPTURE_LABEL_BYTES: usize = 256;

/// Largest distance of a position from the origin on each axis, in pixels.
pub const MAX_POSITION: f32 = 100_000.0;

/// Largest magnitude of a scale component.
pub const MAX_SCALE: f32 = 1000.0;

/// Largest magnitude of a rotation, in degrees (ten turns).
pub const MAX_ROTATION_DEG: f32 = 3600.0;

/// Largest edge, in pixels: of a crop, of bounds, of a colour source and
/// of a video device's chosen size.
pub const MAX_EDGE: u32 = 16_384;

/// Highest frame rate a video device source may ask for (ADR-0164).
pub const MAX_DEVICE_FPS: u32 = 1000;

/// Most layers in a render list; the rest is dropped and the list is
/// marked truncated.
pub const MAX_RENDER_LAYERS: usize = 4096;

/// Most items a render list visits, drawn or not. A scene nested twice at
/// every level multiplies the work, so this bounds it even when nothing
/// is drawn.
pub const MAX_RENDER_VISITS: usize = 65_536;

/// Most filters in the chain of one item (ADR-0127).
pub const MAX_FILTERS: usize = 16;

/// Most keys in the timeline of one item (ADR-0463).
pub const MAX_KEYFRAMES: usize = 64;

/// How long the timeline of an item may last, in milliseconds.
pub const TIMELINE_MS: std::ops::RangeInclusive<u32> = 100..=600_000;
