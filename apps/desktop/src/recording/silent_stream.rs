//! Whether the stream of the program was started without sound, which its
//! log alone said.

use super::Program;

impl Program {
    /// Whether a stream runs on the program and its pipeline has no sound.
    #[cfg(windows)]
    pub fn silent_stream(&self) -> Box<dyn Fn() -> bool + Send> {
        let (outputs, program) = (
            std::sync::Arc::clone(&self.outputs),
            std::sync::Arc::clone(&self.windows),
        );
        Box::new(move || program.no_sound().is_some() && outputs.is_streaming())
    }

    /// Nothing streams from a program here.
    #[cfg(not(windows))]
    #[allow(clippy::unused_self)] // same signature as on Windows
    pub fn silent_stream(&self) -> Box<dyn Fn() -> bool + Send> {
        Box::new(|| false)
    }
}
