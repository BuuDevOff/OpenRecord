//! Audio files as routing inputs (ADR-0173, proposed).
//!
//! An input of the routing that plays a WAV file reaches the engine as a
//! stream behind the device port, so the engine mixes it with the code
//! it runs for every device: the sink's lock-free ring, the resampler
//! (any file rate to 48 kHz), the channel map (mono, stereo, 5.1 and
//! more to the input's stereo), the trim, the sync offset, the strip.
//!
//! - [`wav`]: the WAV header and sample formats, read here;
//! - [`reader`]: the reader thread, which reads the file ahead into a
//!   bounded ring, off every real-time thread;
//! - [`stream`]: the pacer, which hands the ring's samples to the
//!   engine as 10 ms packets stamped on the media clock;
//! - [`backend`]: [`AudioFileBackend`], the device backend wrapper that
//!   resolves and opens file pseudo-endpoints and passes everything else
//!   to the device backend. The engine wraps its backend in one.
//!
//! - [`follow`]: the reader thread of a followed sound, which plays the
//!   file a video or playlist source shows in step with its picture
//!   (ADR-0304).
//!
//! Files that are not WAV are read through the
//! [`AudioFileDecoder`](openrecord_application::ports::audio_engine::AudioFileDecoder)
//! the engine is given, when it has one (ADR-0304).
//!
//! A file loops or goes silent at its end, and starts over on
//! [`AudioFileBackend::restart`] (a scene becoming active). Nothing
//! here logs: a file's path is user data, and its endpoint carries only
//! a hash of it.

pub mod backend;
pub mod follow;
pub mod problems;
pub mod reader;
pub mod stream;
pub mod wav;

pub use backend::AudioFileBackend;
pub use stream::Pacing;
