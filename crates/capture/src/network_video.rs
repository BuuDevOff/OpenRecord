//! Videos of the network read through Media Foundation, for network
//! sources (ADR-0304).
//!
//! Media Foundation's own HTTP client reads the address; its source reader
//! then decodes it as it does a file (`video_file`): a live MPEG
//! transport stream or fragmented MP4, sent as it is made, or a whole
//! file. Adaptive playlists (HLS, DASH) are not read. Nothing is sent but
//! the request itself, and an address is never logged.

use openrecord_application::ports::network_video::NetworkVideoReader;
use openrecord_application::ports::program::VideoFileStream;
use openrecord_domain::source::network_address;
use tracing::warn;
use windows::core::HRESULT;
use windows::Win32::Media::MediaFoundation::{
    MF_E_UNSUPPORTED_BYTESTREAM_TYPE, MF_E_UNSUPPORTED_FORMAT,
};

use crate::video_file::open_address;

/// Shown for an address whose answer is no video Windows knows.
const NOT_READ: &str = "This system cannot read what this address sends.";

/// Shown for an address that does not answer, or answers no.
const NOT_OPENED: &str = "The address could not be opened.";

/// Opens addresses with Media Foundation's HTTP client.
#[derive(Debug, Default, Clone, Copy)]
pub struct MediaFoundationNetworkVideos;

impl MediaFoundationNetworkVideos {
    /// A reader. It connects to nothing until asked.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

/// The sentence for an address that does not open.
fn refusal(code: HRESULT) -> String {
    if code == MF_E_UNSUPPORTED_BYTESTREAM_TYPE || code == MF_E_UNSUPPORTED_FORMAT {
        NOT_READ.to_owned()
    } else {
        // The code alone: an address can hold a token.
        warn!(%code, "Media Foundation could not open a network address");
        NOT_OPENED.to_owned()
    }
}

impl NetworkVideoReader for MediaFoundationNetworkVideos {
    fn open(&self, address: &str) -> Result<Box<dyn VideoFileStream>, String> {
        // Only http and https reach Media Foundation, which would open a
        // file of this computer or another scheme too.
        let address = network_address(address).map_err(|_| NOT_OPENED.to_owned())?;
        open_address(address, refusal)
    }
}
