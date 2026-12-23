//! Videos of the network, for network sources (ADR-0304).

use super::program::VideoFileStream;

/// Opens the video at an address of the network.
pub trait NetworkVideoReader: Send + Sync {
    /// Open the video at `address`, an `http` or `https` address, for
    /// reading from what is sent now. Called on the thread that reads the
    /// returned stream; it may take as long as the network does.
    ///
    /// # Errors
    ///
    /// Why it cannot be played, in one sentence for the user that does
    /// not repeat the address.
    fn open(&self, address: &str) -> Result<Box<dyn VideoFileStream>, String>;
}
