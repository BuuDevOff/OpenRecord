//! One TCP connection, plain or TLS, that never blocks indefinitely.
//!
//! The socket is non-blocking for its whole life, behind [`PacedSocket`]:
//! a write that would block sleeps a few milliseconds and tries again,
//! checking the abort signal and a deadline each time. Reads never wait
//! inside the socket; [`Link::poll_read`] returns what is available and
//! [`Link::read_more`] waits the same paced way.
//!
//! Why not blocking sockets with `SO_SNDTIMEO`, as first designed
//! (ADR-0023): on Windows, shutting down a socket from another thread did
//! not wake a `send` blocked on it. A probe on the development machine
//! (Windows 11, loopback, server not reading, `SO_SNDTIMEO` 10 s) saw the
//! write return only at the 10 s timeout, 7 s after `shutdown(Both)` on a
//! `try_clone`d handle. With paced non-blocking writes the same abort
//! returned in 6 to 7 ms. Microsoft also documents that after an
//! `SO_SNDTIMEO` timeout the connection is in an indeterminate state
//! (<https://learn.microsoft.com/en-us/windows/win32/winsock/sol-socket-socket-options>).
//!
//! A write that makes no progress for the stall timeout fails with
//! [`StreamFailure::Stalled`]; during connection setup, reads and writes
//! fail with [`StreamFailure::TimedOut`] at the setup deadline. Socket
//! error texts are never kept: they are localised and could name a host.

use std::fmt;
use std::io::{self, ErrorKind, IoSlice, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::streaming::{
    AbortSignal, Interrupt, InterruptRegistration, PublishError, StreamFailure,
};
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection};

use crate::endpoint::Endpoint;
use crate::tls;

/// First pause after a would-block result.
const MIN_PAUSE: Duration = Duration::from_millis(1);

/// Longest pause between two attempts, which bounds abort latency.
const MAX_PAUSE: Duration = Duration::from_millis(8);

/// Size of the read buffer, and about how much one poll reads at most.
const READ_CHUNK: usize = 16 * 1024;

/// Most bytes one [`Link::poll_read`] call appends.
const MAX_POLL_BYTES: usize = 256 * 1024;

/// The error returned once the abort signal fired. The caller asked for
/// it, so it is never retried.
pub(crate) fn aborted() -> PublishError {
    PublishError::fatal(StreamFailure::ConnectionLost)
}

/// `result`, or [`aborted`] when it failed after the abort signal fired:
/// the interrupt shuts the socket down, so the operation may fail with a
/// socket error before it sees the signal.
fn unless_aborted<T>(
    abort: &AbortSignal,
    result: Result<T, PublishError>,
) -> Result<T, PublishError> {
    match result {
        Err(_) if abort.is_aborted() => Err(aborted()),
        other => other,
    }
}

/// The failure behind a socket error, by kind only.
pub(crate) fn io_failure(error: &io::Error) -> PublishError {
    let failure = match error.kind() {
        ErrorKind::ConnectionRefused
        | ErrorKind::HostUnreachable
        | ErrorKind::NetworkUnreachable
        | ErrorKind::NetworkDown
        | ErrorKind::AddrNotAvailable => StreamFailure::ConnectionRefused,
        ErrorKind::TimedOut | ErrorKind::WouldBlock => StreamFailure::TimedOut,
        _ => StreamFailure::ConnectionLost,
    };
    PublishError::retryable(failure)
}

/// Sleeps between attempts, doubling from [`MIN_PAUSE`] to [`MAX_PAUSE`].
struct Pacer {
    pause: Duration,
}

impl Pacer {
    fn new() -> Self {
        Self { pause: MIN_PAUSE }
    }

    /// Wait a little, unless aborted or past `deadline`, in which case
    /// fail with [`aborted`] or `on_deadline`.
    fn pause(
        &mut self,
        abort: &AbortSignal,
        deadline: Instant,
        on_deadline: StreamFailure,
    ) -> Result<(), PublishError> {
        if abort.is_aborted() {
            return Err(aborted());
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(PublishError::retryable(on_deadline));
        }
        std::thread::sleep(self.pause.min(deadline - now));
        self.pause = (self.pause * 2).min(MAX_PAUSE);
        Ok(())
    }
}

/// The instant `timeout` from now, saturating: a timeout too long to add
/// to the current instant (`Duration::MAX` in an [`RtmpConfig`]) gives
/// the latest instant that can be represented, within a factor of two,
/// instead of a panic.
///
/// [`RtmpConfig`]: crate::RtmpConfig
pub(crate) fn deadline_after(timeout: Duration) -> Instant {
    let now = Instant::now();
    let mut timeout = timeout;
    loop {
        // Ends at the latest with a zero timeout, which always fits.
        if let Some(deadline) = now.checked_add(timeout) {
            return deadline;
        }
        timeout /= 2;
    }
}

/// How long a write may make no progress.
#[derive(Debug, Clone, Copy)]
enum WriteLimit {
    /// Until this instant (connection setup and closing).
    Until(Instant),
    /// For this long per write call (live).
    Stall(Duration),
}

/// A non-blocking socket whose writes wait in short pauses.
struct PacedSocket {
    tcp: TcpStream,
    abort: AbortSignal,
    limit: WriteLimit,
    /// Why the last write gave up; read by [`PacedSocket::failure`].
    failure: Option<PublishError>,
    /// Calls that wrote something.
    #[cfg(test)]
    writes: u64,
}

impl PacedSocket {
    /// The failure behind `error`: the one this socket recorded, or the
    /// error's kind.
    fn failure(&mut self, error: &io::Error) -> PublishError {
        self.failure.take().unwrap_or_else(|| io_failure(error))
    }

    /// Call `send` until it writes something, in short pauses while the
    /// socket takes nothing, unless aborted or past the limit.
    fn paced(
        &mut self,
        mut send: impl FnMut(&mut TcpStream) -> io::Result<usize>,
    ) -> io::Result<usize> {
        let (deadline, on_deadline) = match self.limit {
            WriteLimit::Until(deadline) => (deadline, StreamFailure::TimedOut),
            WriteLimit::Stall(stall) => (deadline_after(stall), StreamFailure::Stalled),
        };
        let mut pacer = Pacer::new();
        loop {
            match send(&mut self.tcp) {
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    if let Err(failure) = pacer.pause(&self.abort, deadline, on_deadline) {
                        self.failure = Some(failure);
                        return Err(ErrorKind::TimedOut.into());
                    }
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                other => {
                    #[cfg(test)]
                    {
                        self.writes += u64::from(other.is_ok());
                    }
                    return other;
                }
            }
        }
    }
}

impl Read for PacedSocket {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.tcp.read(buf) {
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                other => return other,
            }
        }
    }
}

impl Write for PacedSocket {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.paced(|tcp| tcp.write(buf))
    }

    /// The TLS records that wait go out in one call, not one each.
    fn write_vectored(&mut self, bufs: &[IoSlice<'_>]) -> io::Result<usize> {
        self.paced(|tcp| tcp.write_vectored(bufs))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Shuts the socket down when the abort signal fires, so the server sees
/// the connection end at once.
struct SocketInterrupt(TcpStream);

impl Interrupt for SocketInterrupt {
    fn interrupt(&self) {
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

/// A connected TCP stream, wrapped in TLS for RTMPS.
pub(crate) struct Link {
    sock: PacedSocket,
    tls: Option<Box<ClientConnection>>,
    bytes_written: u64,
    read_buf: Box<[u8]>,
    _registration: InterruptRegistration,
}

impl Link {
    /// Resolve and connect to `endpoint`, then complete the TLS handshake
    /// when `tls` is given, all before `deadline`.
    pub(crate) fn open(
        endpoint: &Endpoint,
        tls: Option<Arc<ClientConfig>>,
        connect_timeout: Duration,
        abort: &AbortSignal,
        deadline: Instant,
    ) -> Result<Self, PublishError> {
        let (host, port) = (endpoint.host(), endpoint.port());
        Self::open_host(host, port, tls, connect_timeout, abort, deadline)
    }

    /// [`Self::open`] to a host, a name or an address without IPv6
    /// brackets, and a port.
    pub(crate) fn open_host(
        host: &str,
        port: u16,
        tls: Option<Arc<ClientConfig>>,
        connect_timeout: Duration,
        abort: &AbortSignal,
        deadline: Instant,
    ) -> Result<Self, PublishError> {
        let server_name = match tls {
            Some(_) => Some(
                ServerName::try_from(host.to_owned())
                    .map_err(|_| PublishError::fatal(StreamFailure::InvalidServerUrl))?,
            ),
            None => None,
        };
        let tcp = unless_aborted(
            abort,
            connect_tcp(host, port, connect_timeout, abort, deadline),
        )?;
        tcp.set_nodelay(true).map_err(|e| io_failure(&e))?;
        tcp.set_nonblocking(true).map_err(|e| io_failure(&e))?;
        let interrupt = tcp.try_clone().map_err(|e| io_failure(&e))?;
        let registration = abort.register(Arc::new(SocketInterrupt(interrupt)));
        let mut link = Self {
            sock: PacedSocket {
                tcp,
                abort: abort.clone(),
                limit: WriteLimit::Until(deadline),
                failure: None,
                #[cfg(test)]
                writes: 0,
            },
            tls: None,
            bytes_written: 0,
            read_buf: vec![0; READ_CHUNK].into_boxed_slice(),
            _registration: registration,
        };
        if let (Some(config), Some(name)) = (tls, server_name) {
            let connection = ClientConnection::new(config, name).map_err(|e| tls::classify(&e))?;
            link.tls = Some(Box::new(connection));
            let result = link.tls_handshake(deadline);
            unless_aborted(abort, result)?;
        }
        Ok(link)
    }

    /// Writes wait at most until `deadline`.
    pub(crate) fn limit_writes_until(&mut self, deadline: Instant) {
        self.sock.limit = WriteLimit::Until(deadline);
    }

    /// Each write may make no progress for at most `stall`.
    pub(crate) fn limit_write_stalls(&mut self, stall: Duration) {
        self.sock.limit = WriteLimit::Stall(stall);
    }

    /// Bytes handed to the connection, TLS overhead excluded.
    pub(crate) fn bytes_written(&self) -> u64 {
        self.bytes_written
    }

    fn tls_handshake(&mut self, deadline: Instant) -> Result<(), PublishError> {
        let Some(conn) = self.tls.as_deref_mut() else {
            return Ok(());
        };
        let mut pacer = Pacer::new();
        while conn.is_handshaking() {
            flush_tls(conn, &mut self.sock)?;
            if !conn.is_handshaking() {
                break;
            }
            match conn.read_tls(&mut self.sock) {
                Ok(0) => return Err(PublishError::retryable(StreamFailure::ConnectionLost)),
                Ok(_) => {
                    if let Err(error) = conn.process_new_packets() {
                        // Tell the server why (a bad_certificate alert).
                        let _ = flush_tls(conn, &mut self.sock);
                        return Err(tls::classify(&error));
                    }
                    pacer = Pacer::new();
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    pacer.pause(&self.sock.abort, deadline, StreamFailure::TimedOut)?;
                }
                Err(error) => return Err(self.sock.failure(&error)),
            }
        }
        flush_tls(conn, &mut self.sock)
    }

    /// Write all of `data`.
    pub(crate) fn write_all(&mut self, data: &[u8]) -> Result<(), PublishError> {
        let result = self.write_all_inner(data);
        unless_aborted(&self.sock.abort, result)
    }

    fn write_all_inner(&mut self, data: &[u8]) -> Result<(), PublishError> {
        let mut rest = data;
        match self.tls.as_deref_mut() {
            None => {
                while !rest.is_empty() {
                    match self.sock.write(rest) {
                        Ok(0) => {
                            return Err(PublishError::retryable(StreamFailure::ConnectionLost))
                        }
                        Ok(written) => {
                            rest = &rest[written..];
                            self.bytes_written += written as u64;
                        }
                        Err(error) => return Err(self.sock.failure(&error)),
                    }
                }
            }
            Some(conn) => {
                while !rest.is_empty() {
                    let accepted = conn
                        .writer()
                        .write(rest)
                        .map_err(|_| PublishError::retryable(StreamFailure::ConnectionLost))?;
                    if accepted == 0 && !conn.wants_write() {
                        return Err(PublishError::retryable(StreamFailure::ConnectionLost));
                    }
                    rest = &rest[accepted..];
                    self.bytes_written += accepted as u64;
                    flush_tls(conn, &mut self.sock)?;
                }
            }
        }
        Ok(())
    }

    /// Append what the server sent and is available now to `out`,
    /// without waiting. Returns whether the server closed the connection.
    pub(crate) fn poll_read(&mut self, out: &mut Vec<u8>) -> Result<bool, PublishError> {
        let result = self.poll_read_inner(out);
        unless_aborted(&self.sock.abort, result)
    }

    fn poll_read_inner(&mut self, out: &mut Vec<u8>) -> Result<bool, PublishError> {
        let start = out.len();
        match self.tls.as_deref_mut() {
            None => loop {
                match self.sock.read(&mut self.read_buf) {
                    Ok(0) => return Ok(true),
                    Ok(read) => {
                        out.extend_from_slice(&self.read_buf[..read]);
                        if out.len() - start >= MAX_POLL_BYTES {
                            return Ok(false);
                        }
                    }
                    Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(false),
                    Err(error) => return Err(io_failure(&error)),
                }
            },
            Some(conn) => {
                let mut eof = false;
                loop {
                    match conn.reader().read(&mut self.read_buf) {
                        Ok(0) => return Ok(true),
                        Ok(read) => {
                            out.extend_from_slice(&self.read_buf[..read]);
                            if out.len() - start >= MAX_POLL_BYTES {
                                return Ok(false);
                            }
                            continue;
                        }
                        Err(error) if error.kind() == ErrorKind::WouldBlock => {
                            if eof {
                                return Ok(true);
                            }
                        }
                        Err(error) if error.kind() == ErrorKind::UnexpectedEof => return Ok(true),
                        Err(_) => {
                            return Err(PublishError::retryable(StreamFailure::ConnectionLost))
                        }
                    }
                    match conn.read_tls(&mut self.sock) {
                        Ok(read) => {
                            eof |= read == 0;
                            if let Err(error) = conn.process_new_packets() {
                                let _ = flush_tls(conn, &mut self.sock);
                                return Err(tls::classify(&error));
                            }
                        }
                        Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                        Err(error) => return Err(io_failure(&error)),
                    }
                }
                // Alerts or key updates the records asked for.
                flush_tls(conn, &mut self.sock)?;
                Ok(false)
            }
        }
    }

    /// Append at least one byte from the server to `out`, waiting until
    /// `deadline`; past it nothing more is read, whatever has arrived, so
    /// a server that never stops talking does not hold its caller. A
    /// closed connection fails with [`StreamFailure::ConnectionLost`].
    pub(crate) fn read_more(
        &mut self,
        out: &mut Vec<u8>,
        deadline: Instant,
    ) -> Result<(), PublishError> {
        if Instant::now() >= deadline {
            let late = Err(PublishError::retryable(StreamFailure::TimedOut));
            return unless_aborted(&self.sock.abort, late);
        }
        let mut pacer = Pacer::new();
        loop {
            let before = out.len();
            let closed = self.poll_read(out)?;
            if out.len() > before {
                return Ok(());
            }
            if closed {
                let lost = Err(PublishError::retryable(StreamFailure::ConnectionLost));
                return unless_aborted(&self.sock.abort, lost);
            }
            pacer.pause(&self.sock.abort, deadline, StreamFailure::TimedOut)?;
        }
    }

    /// Close cleanly: TLS `close_notify`, then a TCP half-close, then read
    /// until the server closes too or `deadline` passes, so the server
    /// reads everything before the socket is released.
    pub(crate) fn close(&mut self, deadline: Instant) {
        self.limit_writes_until(deadline);
        if let Some(conn) = self.tls.as_deref_mut() {
            conn.send_close_notify();
            let _ = flush_tls(conn, &mut self.sock);
        }
        let _ = self.sock.tcp.shutdown(Shutdown::Write);
        let mut sink = Vec::new();
        let mut pacer = Pacer::new();
        loop {
            sink.clear();
            match self.poll_read(&mut sink) {
                Ok(false) => {}
                Ok(true) | Err(_) => return,
            }
            if !sink.is_empty() {
                pacer = Pacer::new();
            }
            if pacer
                .pause(&self.sock.abort, deadline, StreamFailure::TimedOut)
                .is_err()
            {
                return;
            }
        }
    }
}

impl fmt::Debug for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Link")
            .field("tls", &self.tls.is_some())
            .field("bytes_written", &self.bytes_written)
            .finish_non_exhaustive()
    }
}

/// Write every pending TLS record.
fn flush_tls(conn: &mut ClientConnection, sock: &mut PacedSocket) -> Result<(), PublishError> {
    while conn.wants_write() {
        match conn.write_tls(sock) {
            Ok(0) => return Err(PublishError::retryable(StreamFailure::ConnectionLost)),
            Ok(_) => {}
            Err(error) => return Err(sock.failure(&error)),
        }
    }
    Ok(())
}

/// The addresses of `host`, never none.
///
/// Name resolution has no timeout in the standard library; the abort
/// signal is checked before and after it.
pub(crate) fn resolve(
    host: &str,
    port: u16,
    abort: &AbortSignal,
) -> Result<Vec<SocketAddr>, PublishError> {
    if abort.is_aborted() {
        return Err(aborted());
    }
    let not_found = || PublishError::retryable(StreamFailure::HostNotFound);
    let addresses: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|_| not_found())?
        .collect();
    if abort.is_aborted() {
        return Err(aborted());
    }
    if addresses.is_empty() {
        return Err(not_found());
    }
    Ok(addresses)
}

/// Resolve the host and try each address in turn.
fn connect_tcp(
    host: &str,
    port: u16,
    connect_timeout: Duration,
    abort: &AbortSignal,
    deadline: Instant,
) -> Result<TcpStream, PublishError> {
    let addresses = resolve(host, port, abort)?;
    let mut last = PublishError::retryable(StreamFailure::HostNotFound);
    for address in addresses {
        if abort.is_aborted() {
            return Err(aborted());
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(PublishError::retryable(StreamFailure::TimedOut));
        }
        match TcpStream::connect_timeout(&address, connect_timeout.min(remaining)) {
            Ok(stream) => {
                if abort.is_aborted() {
                    return Err(aborted());
                }
                return Ok(stream);
            }
            Err(error) => last = io_failure(&error),
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use openrecord_application::ports::destinations::Secret;
    use openrecord_domain::stream::Protocol;

    use super::*;

    fn endpoint(port: u16) -> Endpoint {
        Endpoint::parse(
            Protocol::Rtmp,
            &format!("rtmp://127.0.0.1:{port}/live"),
            Some(&Secret::new("k")),
        )
        .unwrap()
    }

    fn far() -> Instant {
        Instant::now() + Duration::from_secs(10)
    }

    #[test]
    fn tls_takes_a_host_name_with_an_underscore() {
        // The name a certificate is checked against, for RTMPS and WHIP.
        let name = ServerName::try_from("my_server").unwrap();
        assert!(matches!(name, ServerName::DnsName(_)));
    }

    #[test]
    fn socket_errors_map_by_kind() {
        let cases = [
            (
                ErrorKind::ConnectionRefused,
                StreamFailure::ConnectionRefused,
            ),
            (ErrorKind::HostUnreachable, StreamFailure::ConnectionRefused),
            (ErrorKind::TimedOut, StreamFailure::TimedOut),
            (ErrorKind::ConnectionReset, StreamFailure::ConnectionLost),
            (ErrorKind::ConnectionAborted, StreamFailure::ConnectionLost),
            (ErrorKind::BrokenPipe, StreamFailure::ConnectionLost),
            (ErrorKind::UnexpectedEof, StreamFailure::ConnectionLost),
        ];
        for (kind, failure) in cases {
            let error = io_failure(&io::Error::new(kind, "localised text"));
            assert_eq!(error, PublishError::retryable(failure), "{kind:?}");
        }
    }

    #[test]
    fn deadlines_saturate_instead_of_overflowing() {
        let before = Instant::now();
        let near = deadline_after(Duration::from_secs(5));
        assert!(near >= before + Duration::from_secs(5));
        assert!(near <= Instant::now() + Duration::from_secs(5));
        assert!(deadline_after(Duration::ZERO) <= Instant::now());
        // Far beyond any session (a century), without a panic.
        let far = deadline_after(Duration::MAX);
        assert!(far > Instant::now() + Duration::from_hours(100 * 365 * 24));
    }

    #[test]
    fn a_closed_port_is_refused() {
        // Bound but not listening: connections are refused, and no other
        // socket of the test binary can be given the port meanwhile. macOS
        // lets a connection to such a socket time out instead, so there
        // the port is released before connecting.
        let closed =
            socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None).unwrap();
        closed
            .bind(&SocketAddr::from(([127, 0, 0, 1], 0)).into())
            .unwrap();
        let port = closed.local_addr().unwrap().as_socket().unwrap().port();
        if cfg!(target_os = "macos") {
            drop(closed);
        }
        // Windows retries a refused SYN on loopback for about two
        // seconds before it reports the refusal.
        let error = Link::open(
            &endpoint(port),
            None,
            Duration::from_secs(5),
            &AbortSignal::new(),
            far(),
        )
        .unwrap_err();
        assert_eq!(
            error,
            PublishError::retryable(StreamFailure::ConnectionRefused)
        );
    }

    #[test]
    fn an_aborted_signal_stops_before_connecting() {
        let abort = AbortSignal::new();
        abort.abort();
        let error =
            Link::open(&endpoint(1), None, Duration::from_secs(2), &abort, far()).unwrap_err();
        assert_eq!(error, aborted());
    }

    #[test]
    fn reads_wait_until_the_deadline_or_the_abort() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let abort = AbortSignal::new();
        let mut link =
            Link::open(&endpoint(port), None, Duration::from_secs(2), &abort, far()).unwrap();
        let (_server, _) = listener.accept().unwrap();
        let mut out = Vec::new();
        let started = Instant::now();
        let error = link
            .read_more(&mut out, Instant::now() + Duration::from_millis(50))
            .unwrap_err();
        assert_eq!(error, PublishError::retryable(StreamFailure::TimedOut));
        assert!(started.elapsed() >= Duration::from_millis(50));

        let remote = abort.clone();
        let aborter = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            remote.abort();
            Instant::now()
        });
        let error = link.read_more(&mut out, far()).unwrap_err();
        let aborted_at = aborter.join().unwrap();
        assert_eq!(error, aborted());
        assert!(aborted_at.elapsed() < Duration::from_millis(500));
    }

    /// A TLS connection to a server of this process, and that server.
    #[allow(deprecated)] // *ring* is chosen, as in the client.
    fn over_tls(
        abort: &AbortSignal,
    ) -> (
        Link,
        rustls::StreamOwned<rustls::ServerConnection, TcpStream>,
    ) {
        use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};

        let made = rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_owned()]).unwrap();
        let mut roots = rustls::RootCertStore::empty();
        roots.add(made.cert.der().clone()).unwrap();
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(made.signing_key.serialize_der()));
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![made.cert.der().clone()], key)
            .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut tcp, _) = listener.accept().unwrap();
            let mut tls = rustls::ServerConnection::new(Arc::new(config)).unwrap();
            while tls.is_handshaking() {
                tls.complete_io(&mut tcp).unwrap();
            }
            rustls::StreamOwned::new(tls, tcp)
        });
        let trust = crate::TlsTrust::Roots(Arc::new(roots));
        let config = tls::client_config(&trust).unwrap();
        let limit = Duration::from_secs(5);
        let link = Link::open(&endpoint(port), Some(config), limit, abort, far()).unwrap();
        (link, server.join().unwrap())
    }

    #[test]
    fn tls_records_that_wait_go_out_in_one_call_and_arrive_as_they_were() {
        let (mut link, mut server) = over_tls(&AbortSignal::new());
        let reader = std::thread::spawn(move || {
            let mut got = Vec::new();
            // The connection may end without a word: what came counts.
            let _ = server.read_to_end(&mut got);
            got
        });
        link.limit_write_stalls(Duration::from_secs(5));
        // A picture of two records, and a keyframe of sixteen.
        let mut sent = Vec::new();
        for (length, calls) in [(25_000_u32, 1), (250_000, 6)] {
            let message: Vec<u8> = (0..length).map(|at| (at % 251).to_le_bytes()[0]).collect();
            let before = link.sock.writes;
            link.write_all(&message).unwrap();
            let writes = link.sock.writes - before;
            assert!(writes <= calls, "{writes} calls for {length} bytes");
            sent.extend_from_slice(&message);
        }
        assert_eq!(link.bytes_written(), sent.len() as u64);
        link.close(far());
        assert!(reader.join().unwrap() == sent);
    }

    #[test]
    fn a_blocked_write_stalls_then_aborts_quickly() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let abort = AbortSignal::new();
        let link =
            Link::open(&endpoint(port), None, Duration::from_secs(2), &abort, far()).unwrap();
        let (server, _) = listener.accept().unwrap();
        stalls_then_aborts(link, &abort);
        drop(server);
    }

    #[test]
    fn a_blocked_write_over_tls_stalls_then_aborts_quickly() {
        let abort = AbortSignal::new();
        let (link, server) = over_tls(&abort);
        stalls_then_aborts(link, &abort);
        drop(server);
    }

    /// The server of `link` accepted it but never reads.
    fn stalls_then_aborts(mut link: Link, abort: &AbortSignal) {
        link.limit_write_stalls(Duration::from_millis(200));
        let chunk = vec![0_u8; 64 * 1024];
        let error = loop {
            if let Err(error) = link.write_all(&chunk) {
                break error;
            }
        };
        assert_eq!(error, PublishError::retryable(StreamFailure::Stalled));
        assert!(link.bytes_written() > 0);

        link.limit_write_stalls(Duration::from_secs(30));
        let remote = abort.clone();
        let aborter = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            remote.abort();
            Instant::now()
        });
        let error = loop {
            if let Err(error) = link.write_all(&chunk) {
                break error;
            }
        };
        let aborted_at = aborter.join().unwrap();
        assert_eq!(error, aborted());
        assert!(
            aborted_at.elapsed() < Duration::from_millis(500),
            "abort took {:?}",
            aborted_at.elapsed()
        );
    }

    #[test]
    fn poll_read_reports_data_and_the_close() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut link = Link::open(
            &endpoint(port),
            None,
            Duration::from_secs(2),
            &AbortSignal::new(),
            far(),
        )
        .unwrap();
        let (mut server, _) = listener.accept().unwrap();
        let mut out = Vec::new();
        assert!(!link.poll_read(&mut out).unwrap());
        assert_eq!(out.len(), 0);
        server.write_all(b"hello").unwrap();
        link.read_more(&mut out, far()).unwrap();
        assert_eq!(out, b"hello");
        drop(server);
        let error = link.read_more(&mut out, far()).unwrap_err();
        assert_eq!(
            error,
            PublishError::retryable(StreamFailure::ConnectionLost)
        );
    }
}
