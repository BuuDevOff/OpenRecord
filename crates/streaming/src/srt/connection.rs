//! One SRT connection: the socket and the clock of a
//! [`DuplexConnection`].

use std::fmt;
use std::io::{self, ErrorKind};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use bytes::Bytes;
use openrecord_application::ports::streaming::{
    AbortSignal, PublishConnection, PublishError, StreamFailure, StreamPacket,
};
use srt_protocol::connection::{Connection, ConnectionSettings, DuplexConnection};
use srt_protocol::options::{DataRate, LiveBandwidthMode, SocketOptions};
use srt_protocol::packet::{
    ControlPacket, ControlTypes, CoreRejectReason, Packet, RejectReason, SeqNumber,
    ServerRejectReason, ShakeType, SrtControlPacket, TimeStamp,
};
use srt_protocol::protocol::pending_connection::connect::Connect;
use srt_protocol::protocol::pending_connection::{
    ConnectError, ConnectionReject, ConnectionResult,
};
use srt_protocol::settings::ConnInitSettings;
use tracing::debug;

use super::address::SrtAddress;
use super::SrtConfig;
use crate::handshake;
use crate::link::{aborted, deadline_after, io_failure, resolve};
use crate::mpegts::{TsMuxer, TS_PACKET};

/// Payload of one SRT packet: seven transport packets, as every live SRT
/// sender uses and as fits an Ethernet frame.
const PAYLOAD: usize = 7 * TS_PACKET;

/// Largest datagram read. The peer never sends more than a frame.
const DATAGRAM: usize = 2048;

/// Pause between two looks at the socket.
const PAUSE: Duration = Duration::from_millis(1);

/// How often a handshake packet is repeated until it is answered.
const HANDSHAKE_INTERVAL: Duration = Duration::from_millis(250);

/// How many times the stream's own bitrate it may leave at, so a keyframe
/// is spread over a few frames instead of leaving in one burst, while a
/// link that fell behind can catch up.
const PACE: u64 = 4;
/// Slowest pace, in kilobits per second.
const MIN_PACE_KBPS: u64 = 8_000;

/// How much longer than the latency the server is given to play the end.
const PLAY_MARGIN: Duration = Duration::from_millis(100);

/// How long a refused datagram may be the last word of a peer that was
/// answering before the connection counts as lost.
const GONE_AFTER: Duration = Duration::from_secs(1);

/// A socket connected to one peer, which never blocks.
struct Datagrams {
    socket: UdpSocket,
    peer: SocketAddr,
    buffer: Box<[u8]>,
    out: Vec<u8>,
}

/// What one look at the socket found.
#[allow(clippy::large_enum_variant)] // matched where it is made, never kept
enum Received {
    Packet(Packet),
    /// The peer's system says nothing listens there.
    Refused,
    /// Not an SRT packet.
    Noise,
    Nothing,
}

/// Whether an error on a UDP socket reports an earlier datagram the peer's
/// system refused.
fn is_refusal(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::ConnectionRefused | ErrorKind::ConnectionReset
    )
}

impl Datagrams {
    fn open(peer: SocketAddr) -> io::Result<Self> {
        let any: SocketAddr = if peer.is_ipv4() {
            (Ipv4Addr::UNSPECIFIED, 0).into()
        } else {
            (Ipv6Addr::UNSPECIFIED, 0).into()
        };
        let socket = UdpSocket::bind(any)?;
        socket.connect(peer)?;
        socket.set_nonblocking(true)?;
        Ok(Self {
            socket,
            peer,
            buffer: vec![0; DATAGRAM].into_boxed_slice(),
            out: Vec::with_capacity(DATAGRAM),
        })
    }

    fn receive(&mut self) -> Result<Received, PublishError> {
        loop {
            match self.socket.recv(&mut self.buffer) {
                Ok(len) => {
                    let parsed = Packet::parse(&mut &self.buffer[..len], self.peer.is_ipv6());
                    return Ok(parsed.map_or(Received::Noise, Received::Packet));
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    return Ok(Received::Nothing)
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) if is_refusal(&error) => return Ok(Received::Refused),
                Err(error) => return Err(io_failure(&error)),
            }
        }
    }

    /// Send `packet`; `false` when the system's buffer is full.
    fn send(&mut self, packet: &Packet) -> Result<bool, PublishError> {
        self.out.clear();
        packet.serialize(&mut self.out);
        loop {
            match self.socket.send(&self.out) {
                Ok(_) => return Ok(true),
                Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(false),
                // A refusal of an earlier datagram: `receive` weighs it.
                Err(error) if is_refusal(&error) => return Ok(true),
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(io_failure(&error)),
            }
        }
    }
}

/// The failure behind a server's refusal. A server without room may have
/// some later; a wrong passphrase or stream ID stays wrong.
fn rejection(reason: RejectReason) -> PublishError {
    use CoreRejectReason as Core;
    use ServerRejectReason as Server;
    match reason {
        RejectReason::Core(
            Core::System | Core::Resource | Core::Backlog | Core::Ipe | Core::Close | Core::Timeout,
        )
        | RejectReason::Server(Server::Overload | Server::InternalServerError | Server::Gateway) => {
            PublishError::retryable(StreamFailure::ConnectionRefused)
        }
        RejectReason::Core(
            Core::Version
            | Core::RdvCookie
            | Core::MessageApi
            | Core::Congestion
            | Core::Filter
            | Core::Group,
        ) => PublishError::fatal(StreamFailure::Handshake),
        _ => PublishError::fatal(StreamFailure::Rejected),
    }
}

/// The settings of a connection to `address` for a stream of `kbps`.
fn settings(address: &SrtAddress, kbps: Option<u32>) -> ConnInitSettings {
    let mut options = SocketOptions::default();
    options.sender.peer_latency = address.latency;
    options.receiver.latency = address.latency;
    options
        .encryption
        .passphrase
        .clone_from(&address.passphrase);
    options.encryption.key_size = address.key_size;
    if let Some(kbps) = kbps {
        let kbps = (u64::from(kbps) * PACE).max(MIN_PACE_KBPS);
        // Bytes per second.
        options.sender.bandwidth = LiveBandwidthMode::Max(DataRate(kbps * 1_000 / 8));
    }
    options.into()
}

/// A number to count packets from: any will do, but not the same twice.
fn first_sequence() -> SeqNumber {
    let bytes = handshake::random_bytes();
    SeqNumber::new_truncate(u32::from_be_bytes([
        bytes[0] & 0x7F,
        bytes[1],
        bytes[2],
        bytes[3],
    ]))
}

/// A publishing SRT connection.
pub struct SrtConnection {
    link: Datagrams,
    connection: DuplexConnection,
    muxer: TsMuxer,
    abort: AbortSignal,
    server: String,
    stall_timeout: Duration,
    close_timeout: Duration,
    /// Most of the stream the receiver may still have to confirm before
    /// `send` waits.
    backlog: Duration,
    /// A packet the system had no room for.
    pending: Option<Packet>,
    last_received: Instant,
    /// When media was last handed over.
    last_sent: Instant,
    bytes: u64,
    /// Whether the server was told the stream ended.
    closed: bool,
    ts: Vec<u8>,
}

impl SrtConnection {
    /// Call `address` and complete the handshake.
    pub(super) fn open(
        address: &SrtAddress,
        muxer: TsMuxer,
        kbps: Option<u32>,
        config: &SrtConfig,
        abort: &AbortSignal,
    ) -> Result<Self, PublishError> {
        let server = address.to_string();
        debug!(%server, "srt connecting");
        let mut last = PublishError::retryable(StreamFailure::HostNotFound);
        for peer in resolve(&address.host, address.port, abort)? {
            match call(address, peer, kbps, config.connect_timeout, abort) {
                Ok((link, connection)) => {
                    let connection = DuplexConnection::new(connection);
                    let latency = connection.settings().send_tsbpd_latency;
                    debug!(%server, latency_ms = latency.as_millis(), "srt publishing");
                    return Ok(Self {
                        link,
                        connection,
                        muxer,
                        abort: abort.clone(),
                        server,
                        stall_timeout: config.stall_timeout,
                        close_timeout: config.close_timeout,
                        backlog: backlog(latency),
                        pending: None,
                        last_received: Instant::now(),
                        last_sent: Instant::now(),
                        bytes: 0,
                        closed: false,
                        ts: Vec::new(),
                    });
                }
                Err(error) if abort.is_aborted() || !error.is_retryable() => return Err(error),
                Err(error) => last = error,
            }
        }
        Err(last)
    }

    /// Read what arrived, run the timers and send what is due.
    fn pump(&mut self) -> Result<(), PublishError> {
        let now = Instant::now();
        loop {
            match self.link.receive()? {
                Received::Packet(packet) => {
                    self.last_received = now;
                    match key_answer(&packet, self.connection.settings(), now) {
                        Some(answer) => {
                            // Lost or not sent: the server asks again.
                            self.link.send(&answer)?;
                        }
                        None => self
                            .connection
                            .handle_packet_input(now, Ok((packet, self.link.peer))),
                    }
                }
                Received::Refused => {
                    if now.duration_since(self.last_received) >= GONE_AFTER {
                        return Err(PublishError::retryable(StreamFailure::ConnectionLost));
                    }
                }
                Received::Noise => {}
                Received::Nothing => break,
            }
        }
        if self.connection.should_close(now) {
            return Err(PublishError::retryable(StreamFailure::ConnectionLost));
        }
        // A server that sends media is not listened to.
        while self.connection.next_data(now).is_some() {}
        loop {
            let packet = match self.pending.take() {
                Some(packet) => packet,
                None => match self.connection.next_packet(now) {
                    Some((packet, _)) => packet,
                    None => return Ok(()),
                },
            };
            if !self.link.send(&packet)? {
                self.pending = Some(packet);
                return Ok(());
            }
        }
    }

    /// Whether everything left and the receiver confirmed enough of it.
    fn settled(&mut self) -> bool {
        self.connection.update_statistics(Instant::now());
        let stats = self.connection.statistics();
        self.pending.is_none()
            && stats.tx_buffered_data <= stats.tx_unacknowledged_data
            && stats.tx_buffered_time <= self.backlog
    }

    /// Pump until [`Self::settled`].
    fn settle(&mut self) -> Result<(), PublishError> {
        let deadline = deadline_after(self.stall_timeout);
        loop {
            if self.abort.is_aborted() {
                return Err(aborted());
            }
            self.pump()?;
            if self.settled() {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(PublishError::retryable(StreamFailure::Stalled));
            }
            std::thread::sleep(PAUSE);
        }
    }

    /// Tell the server the connection ends now, without waiting.
    fn hang_up(&mut self) {
        let now = Instant::now();
        self.connection.on_peer_idle_timeout(now);
        while let Some((packet, _)) = self.connection.next_packet(now) {
            if !matches!(self.link.send(&packet), Ok(true)) {
                break;
            }
        }
    }

    fn report(&mut self) {
        self.connection.update_statistics(Instant::now());
        let stats = self.connection.statistics();
        debug!(
            server = %self.server,
            bytes = self.bytes,
            packets = stats.tx_unique_data,
            lost = stats.tx_loss_data,
            retransmitted = stats.tx_retransmit_data,
            dropped = stats.tx_dropped_data,
            rtt_ms = stats.tx_average_rtt.as_millis(),
            "srt closed"
        );
    }
}

/// The answer to a server that announces the key it will encrypt its own
/// media with, when `packet` does: the announcement itself, as SRT has it.
///
/// Nothing the server sends is listened to, so the key is not kept. The
/// answer matters all the same: libsrt gives itself a key and a salt of
/// its own after the handshake, and closes the connection when they are
/// not confirmed within three seconds. The library refuses a new salt
/// without a word.
fn key_answer(packet: &Packet, settings: &ConnectionSettings, now: Instant) -> Option<Packet> {
    let Packet::Control(control) = packet else {
        return None;
    };
    let ControlTypes::Srt(SrtControlPacket::KeyRefreshRequest(key)) = &control.control_type else {
        return None;
    };
    if control.dest_sockid != settings.local_sockid {
        return None;
    }
    let since = now.duration_since(settings.socket_start_time).as_micros();
    // The clock of SRT wraps every 72 minutes.
    let since = u32::try_from(since % (1 << 32)).unwrap_or(0);
    Some(Packet::Control(ControlPacket {
        timestamp: TimeStamp::from_micros(since),
        dest_sockid: settings.remote_sockid,
        control_type: ControlTypes::Srt(SrtControlPacket::KeyRefreshResponse(key.clone())),
    }))
}

/// How much of the stream may be unconfirmed. The sender gives up on a
/// packet after a quarter more than the latency, a second at least; this
/// stays under that, so the queue above drops pictures before the
/// protocol drops packets.
fn backlog(latency: Duration) -> Duration {
    latency.max(Duration::from_millis(750))
}

/// Stamp a conclusion, the second handshake packet, with the time since
/// `called_at`, when the first one was made.
///
/// The library sends it with the time it read in the server's answer,
/// which is the server's clock, while the media that follows is stamped
/// from the moment the conclusion was made. A libsrt server takes the two
/// for one clock, places the media that much too early, and holds nothing
/// back: the latency is gone, and with it the time to send a lost packet
/// again.
fn stamp_conclusion(packet: &mut Packet, called_at: &mut Option<Instant>, now: Instant) {
    let Packet::Control(control) = packet else {
        return;
    };
    let ControlTypes::Handshake(shake) = &control.control_type else {
        return;
    };
    if shake.shake_type == ShakeType::Conclusion {
        let since = now.duration_since(*called_at.get_or_insert(now));
        let micros = u32::try_from(since.as_micros()).unwrap_or(0);
        control.timestamp = TimeStamp::from_micros(micros);
    }
}

/// One attempt to reach `peer`.
fn call(
    address: &SrtAddress,
    peer: SocketAddr,
    kbps: Option<u32>,
    timeout: Duration,
    abort: &AbortSignal,
) -> Result<(Datagrams, Connection), PublishError> {
    let mut link = Datagrams::open(peer).map_err(|error| io_failure(&error))?;
    let local = link
        .socket
        .local_addr()
        .map_err(|error| io_failure(&error))?;
    let mut connect = Connect::new(
        peer,
        local.ip(),
        settings(address, kbps),
        address.stream_id.as_ref().map(|id| id.expose().to_owned()),
        first_sequence(),
    );
    let deadline = deadline_after(timeout);
    let mut next_try = Instant::now();
    let mut refused = false;
    let mut called_at = None;
    loop {
        let now = Instant::now();
        if abort.is_aborted() {
            return Err(aborted());
        }
        if now >= deadline {
            return Err(PublishError::retryable(if refused {
                StreamFailure::ConnectionRefused
            } else {
                StreamFailure::TimedOut
            }));
        }
        let mut results = Vec::new();
        if now >= next_try {
            next_try = now + HANDSHAKE_INTERVAL;
            results.push(connect.handle_tick(now));
        }
        loop {
            match link.receive()? {
                Received::Packet(packet) => {
                    refused = false;
                    results.push(connect.handle_packet(Ok((packet, peer)), now));
                }
                // The server may be starting: keep trying until the
                // deadline, then say it was not there.
                Received::Refused => refused = true,
                Received::Noise => {}
                Received::Nothing => break,
            }
        }
        for result in results {
            match result {
                ConnectionResult::SendPacket((mut packet, _)) => {
                    stamp_conclusion(&mut packet, &mut called_at, now);
                    link.send(&packet)?;
                }
                ConnectionResult::Connected(answer, connection) => {
                    if let Some((packet, _)) = answer {
                        link.send(&packet)?;
                    }
                    return Ok((link, connection));
                }
                ConnectionResult::Reject(
                    _,
                    ConnectionReject::Rejecting(reason) | ConnectionReject::Rejected(reason),
                ) => return Err(rejection(reason)),
                ConnectionResult::Failure(error) => return Err(io_failure(&error)),
                ConnectionResult::NotHandled(error) => {
                    if is_final(&error) {
                        return Err(PublishError::fatal(StreamFailure::Handshake));
                    }
                }
                ConnectionResult::NoAction | ConnectionResult::RequestAccess(_) => {}
            }
        }
        std::thread::sleep(PAUSE);
    }
}

/// Whether an answer the handshake could not use says the server never
/// will give a better one: another version of the protocol, or no
/// encryption where one was asked for.
fn is_final(error: &ConnectError) -> bool {
    matches!(
        error,
        ConnectError::UnsupportedProtocolVersion(_)
            | ConnectError::ExpectedKeyMaterialResponse
            | ConnectError::UnexpectedKeyMaterial
            | ConnectError::KeyMaterialMismatch
            | ConnectError::ExpectedHsResp
            | ConnectError::ExpectedExtFlags
    )
}

impl PublishConnection for SrtConnection {
    fn send(&mut self, packet: &StreamPacket) -> Result<(), PublishError> {
        let mut ts = std::mem::take(&mut self.ts);
        ts.clear();
        let written = self.muxer.write(packet, &mut ts);
        if written.is_ok() && !ts.is_empty() {
            let now = Instant::now();
            for payload in ts.chunks(PAYLOAD) {
                let message = Some((now, Bytes::copy_from_slice(payload)));
                self.connection.handle_data_input(now, message);
            }
            self.bytes += ts.len() as u64;
            self.last_sent = now;
        }
        self.ts = ts;
        written.map_err(|_| PublishError::fatal(StreamFailure::Internal))?;
        self.settle()
    }

    fn service(&mut self) -> Result<(), PublishError> {
        if self.abort.is_aborted() {
            return Err(aborted());
        }
        self.pump()
    }

    fn finish(mut self: Box<Self>) -> Result<(), PublishError> {
        let deadline = deadline_after(self.close_timeout);
        // The server plays each packet a latency after it was sent, and a
        // libsrt one forgets those it still holds when told to close. A
        // quarter of the time is kept for the goodbye.
        let latency = self.connection.settings().send_tsbpd_latency + PLAY_MARGIN;
        let played = self.last_sent + latency;
        let until = played.min(deadline_after(self.close_timeout * 3 / 4));
        while Instant::now() < until {
            if self.abort.is_aborted() || self.pump().is_err() {
                break;
            }
            std::thread::sleep(PAUSE);
        }
        self.connection.handle_data_input(Instant::now(), None);
        while self.connection.is_open() && !self.abort.is_aborted() {
            if Instant::now() >= deadline {
                return Err(PublishError::retryable(StreamFailure::TimedOut));
            }
            // Fails once closed, by either side: that is the end.
            if self.pump().is_err() {
                break;
            }
            std::thread::sleep(PAUSE);
        }
        self.closed = !self.connection.is_open();
        Ok(())
    }

    fn bytes_sent(&self) -> u64 {
        self.bytes
    }
}

impl Drop for SrtConnection {
    fn drop(&mut self) {
        if !self.closed && self.connection.is_open() {
            self.hang_up();
        }
        self.report();
    }
}

impl fmt::Debug for SrtConnection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SrtConnection")
            .field("server", &self.server)
            .field("bytes", &self.bytes)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use srt_protocol::packet::{
        Auth, CipherType, KeyFlags, KeyingMaterialMessage, PacketType, SocketId, SrtShakeFlags,
    };

    use super::*;

    #[test]
    fn refusals_say_whether_to_try_again() {
        for reason in [
            RejectReason::Core(CoreRejectReason::BadSecret),
            RejectReason::Core(CoreRejectReason::Unsecure),
            RejectReason::Core(CoreRejectReason::Peer),
            RejectReason::Server(ServerRejectReason::Unauthorized),
            RejectReason::Server(ServerRejectReason::Conflict),
            RejectReason::User(3_001),
        ] {
            assert_eq!(
                rejection(reason),
                PublishError::fatal(StreamFailure::Rejected),
                "{reason:?}"
            );
        }
        for reason in [
            RejectReason::Core(CoreRejectReason::Backlog),
            RejectReason::Server(ServerRejectReason::Overload),
        ] {
            assert_eq!(
                rejection(reason),
                PublishError::retryable(StreamFailure::ConnectionRefused)
            );
        }
        assert_eq!(
            rejection(RejectReason::Core(CoreRejectReason::Version)),
            PublishError::fatal(StreamFailure::Handshake)
        );
    }

    /// A key the server announces is confirmed as it came, on this side's
    /// clock; one for another connection is not, nor is any other packet.
    #[test]
    fn a_key_the_server_announces_is_confirmed() {
        let start = Instant::now();
        let sizes = ConnInitSettings::default();
        let key = KeyingMaterialMessage {
            pt: PacketType::KeyingMaterial,
            key_flags: KeyFlags::EVEN,
            keki: 0,
            cipher: CipherType::Ctr,
            auth: Auth::None,
            salt: vec![7; 16],
            wrapped_keys: vec![9; 24],
        };
        let settings = ConnectionSettings {
            remote: ([127, 0, 0, 1], 9).into(),
            remote_sockid: SocketId(11),
            local_sockid: SocketId(22),
            socket_start_time: start,
            rtt: Duration::ZERO,
            init_seq_num: SeqNumber::new_truncate(0),
            max_packet_size: sizes.max_packet_size,
            max_flow_size: sizes.max_flow_size,
            send_tsbpd_latency: sizes.send_latency,
            recv_tsbpd_latency: sizes.recv_latency,
            too_late_packet_drop: true,
            nak_report: true,
            snd_drop_delay: sizes.snd_drop_delay,
            intensive_retransmission: false,
            peer_flags: SrtShakeFlags::empty(),
            peer_idle_timeout: sizes.peer_idle_timeout,
            recv_buffer_size: sizes.recv_buffer_size,
            send_buffer_size: sizes.send_buffer_size,
            cipher: None,
            stream_id: None,
            bandwidth: sizes.bandwidth.clone(),
            statistics_interval: sizes.statistics_interval,
        };
        let packet = |to, control_type| {
            Packet::Control(ControlPacket {
                timestamp: TimeStamp::from_micros(5),
                dest_sockid: SocketId(to),
                control_type,
            })
        };
        let request = ControlTypes::Srt(SrtControlPacket::KeyRefreshRequest(key.clone()));
        let later = start + Duration::from_millis(40);
        assert_eq!(
            key_answer(&packet(22, request.clone()), &settings, later),
            Some(Packet::Control(ControlPacket {
                timestamp: TimeStamp::from_micros(40_000),
                dest_sockid: SocketId(11),
                control_type: ControlTypes::Srt(SrtControlPacket::KeyRefreshResponse(key)),
            }))
        );
        assert_eq!(key_answer(&packet(23, request), &settings, later), None);
        let alive = packet(22, ControlTypes::KeepAlive);
        assert_eq!(key_answer(&alive, &settings, later), None);
    }

    #[test]
    fn the_wait_starts_before_the_protocol_gives_packets_up() {
        for latency in [20, 120, 800, 2_000, 8_000] {
            let latency = Duration::from_millis(latency);
            let given_up = (latency + latency / 4).max(Duration::from_secs(1));
            assert!(backlog(latency) < given_up);
            assert!(backlog(latency) >= latency);
        }
    }

    #[test]
    fn the_pace_leaves_room_for_keyframes() {
        let address = SrtAddress::new("srt://127.0.0.1:9", None, None).unwrap();
        let pace = |kbps| settings(&address, kbps).bandwidth;
        assert_eq!(pace(None), LiveBandwidthMode::Unlimited);
        assert_eq!(pace(Some(500)), LiveBandwidthMode::Max(DataRate(1_000_000)));
        assert_eq!(
            pace(Some(6_000)),
            LiveBandwidthMode::Max(DataRate(3_000_000))
        );
    }
}
