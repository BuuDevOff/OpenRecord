//! The videos of the network, over HTTP (ADR-0304): a live MPEG transport
//! stream, fragmented MP4 or Matroska read as it is sent, or a whole file.
//!
//! Adaptive playlists (HLS, DASH) are not read, as on Windows. Nothing is
//! sent but the request itself, and an address is never logged.

use std::io::{self, BufReader, Read};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::network_video::NetworkVideoReader;
use openrecord_application::ports::program::VideoFileStream;
use openrecord_domain::source::network_address;
use tracing::warn;
use ureq::http::Response;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, Body};

use super::containers;
use super::media::Trouble;
use super::source::{Forward, Source};
use super::video::stream;

/// Shown for an address whose answer is no video read here.
const NOT_READ: &str = "This computer cannot read what this address sends.";

/// Shown for an address that does not answer, or answers no.
const NOT_OPENED: &str = "The address could not be opened.";

/// Longest silence of a server before it is given up.
const SILENCE: Duration = Duration::from_secs(20);

/// What is read ahead: this many pieces of this many bytes at most.
const PIECES: usize = 32;
const PIECE: usize = 64 << 10;

/// A gap this short is read through rather than asked around.
const SHORT: u64 = 256 << 10;

/// Opens addresses with the HTTP client of this app.
#[derive(Debug, Clone)]
pub(super) struct HttpVideos {
    agent: Agent,
}

impl HttpVideos {
    /// The *ring* provider is used as in `openrecord-updates`: it builds
    /// with a C compiler alone on every system.
    #[allow(deprecated)]
    pub(super) fn new() -> Self {
        let tls = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .root_certs(RootCerts::PlatformVerifier)
            .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .build();
        let config = Agent::config_builder()
            .tls_config(tls)
            .user_agent("OpenRecord")
            .max_redirects(5)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_recv_response(Some(Duration::from_secs(20)))
            .build();
        Self {
            agent: Agent::new_with_config(config),
        }
    }

    /// Ask for `address` from the byte `from`.
    fn ask(&self, address: &str, from: u64) -> io::Result<Response<Body>> {
        let mut request = self.agent.get(address);
        if from > 0 {
            request = request.header("Range", format!("bytes={from}-"));
        }
        let response = request.call().map_err(|error| match error {
            ureq::Error::Io(error) => error,
            ureq::Error::Timeout(_) => io::ErrorKind::TimedOut.into(),
            _ => io::ErrorKind::ConnectionRefused.into(),
        })?;
        if from > 0 && response.status().as_u16() != 206 {
            return Err(io::ErrorKind::Unsupported.into());
        }
        Ok(response)
    }
}

impl NetworkVideoReader for HttpVideos {
    fn open(&self, address: &str) -> Result<Box<dyn VideoFileStream>, String> {
        let address = network_address(address).map_err(|_| NOT_OPENED.to_owned())?;
        let refused = |error: io::Error| {
            // Its kind alone: an address can hold a token.
            warn!(kind = %error.kind(), "a network address could not be opened");
            NOT_OPENED.to_owned()
        };
        let response = self.ask(address, 0).map_err(refused)?;
        let header = |name| response.headers().get(name)?.to_str().ok();
        let whole = header("accept-ranges").is_some_and(|ranges| ranges.contains("bytes"));
        let length = header("content-length").and_then(|length| length.parse::<u64>().ok());
        let body = Forward::new(Ahead::start(response.into_body().into_reader()));
        let container = match containers::open(Box::new(body)) {
            // A file whose header is at its end: it is gone to.
            Err(Trouble::Unknown | Trouble::Damaged(_)) if whole && length.is_some() => {
                containers::open(Box::new(Parts {
                    client: self.clone(),
                    address: address.to_owned(),
                    length: length.unwrap_or(0),
                    open: None,
                }))
            }
            other => other,
        };
        let container = container.map_err(|trouble| match trouble {
            Trouble::Io(error) => refused(error),
            Trouble::Unknown | Trouble::Damaged(_) => NOT_READ.to_owned(),
        })?;
        Ok(Box::new(stream::open(container, true)?))
    }
}

/// What a server sends, read ahead on a thread of its own, so a server
/// that falls silent does not hold the reader for ever.
struct Ahead {
    pieces: Receiver<io::Result<Vec<u8>>>,
    piece: Vec<u8>,
    taken: usize,
    ended: bool,
}

impl Ahead {
    fn start(mut body: impl Read + Send + 'static) -> Self {
        let (sender, pieces) = sync_channel(PIECES);
        let read = move || loop {
            let mut piece = vec![0; PIECE];
            let read = match body.read(&mut piece) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                read => read,
            };
            let last = !matches!(read, Ok(1..));
            let sent = sender.send(read.map(|read| {
                piece.truncate(read);
                piece
            }));
            if last || sent.is_err() {
                break;
            }
        };
        // Without its thread nothing comes, which is an end.
        let _ = std::thread::Builder::new()
            .name("network-video".to_owned())
            .spawn(read);
        Self {
            pieces,
            piece: Vec::new(),
            taken: 0,
            ended: false,
        }
    }
}

impl Read for Ahead {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while self.taken >= self.piece.len() {
            if self.ended {
                return Ok(0);
            }
            self.piece = match self.pieces.recv_timeout(SILENCE) {
                Ok(piece) => piece?,
                Err(RecvTimeoutError::Timeout) => return Err(io::ErrorKind::TimedOut.into()),
                Err(RecvTimeoutError::Disconnected) => Vec::new(),
            };
            self.taken = 0;
            self.ended = self.piece.is_empty();
        }
        let ready = &self.piece[self.taken..];
        let read = ready.len().min(out.len());
        out[..read].copy_from_slice(&ready[..read]);
        self.taken += read;
        Ok(read)
    }
}

/// A file of a server that sends any part of it.
struct Parts {
    client: HttpVideos,
    address: String,
    length: u64,
    /// What is being sent, and where it is.
    open: Option<(u64, BufReader<Ahead>)>,
}

impl Source for Parts {
    fn read_at(&mut self, at: u64, out: &mut [u8]) -> io::Result<usize> {
        if at >= self.length {
            return Ok(0);
        }
        let near = self
            .open
            .take()
            .filter(|(place, _)| at >= *place && at - *place <= SHORT);
        let (place, mut body) = if let Some(open) = near {
            open
        } else {
            let response = self.client.ask(&self.address, at)?;
            (
                at,
                BufReader::new(Ahead::start(response.into_body().into_reader())),
            )
        };
        io::copy(&mut body.by_ref().take(at - place), &mut io::sink())?;
        let read = body.read(out)?;
        self.open = Some((at + read as u64, body));
        Ok(read)
    }

    fn length(&self) -> Option<u64> {
        Some(self.length)
    }

    fn goes_back(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests;
