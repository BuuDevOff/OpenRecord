//! Backend for operating systems without a resource monitor: every field
//! is `None`.

use openrecord_application::ports::resources::ResourceSnapshot;

pub(in crate::resources) struct Backend;

impl Backend {
    pub(in crate::resources) fn new() -> Self {
        Self
    }

    #[allow(clippy::unused_self)] // same signature as the real backends
    pub(in crate::resources) fn sample(&mut self) -> ResourceSnapshot {
        ResourceSnapshot::default()
    }
}
