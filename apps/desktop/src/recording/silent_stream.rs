//! Whether the stream of the program was started without sound, which its
//! log alone said.

use super::Program;

impl Program {
    /// Whether a stream runs on the program and its pipeline has no sound.
    pub fn silent_stream(&self) -> Box<dyn Fn() -> bool + Send> {
        let (outputs, program) = (
            std::sync::Arc::clone(&self.outputs),
            std::sync::Arc::clone(&self.system),
        );
        Box::new(move || program.no_sound().is_some() && outputs.is_streaming())
    }
}
