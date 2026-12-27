//! One WHIP session: the requests that open and close it, and the sockets
//! and the clock of its [`Rtc`].

use std::fmt;
use std::io::ErrorKind;
use std::net::{SocketAddr, UdpSocket};
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::encoding::EncodedPacket;
use openrecord_application::ports::streaming::{
    AbortSignal, PublishConnection, PublishError, StreamFailure, StreamPacket, Track,
};
use openrecord_media_core::Timestamp;
use rustls::ClientConfig;
use str0m::change::{SdpAnswer, SdpPendingOffer};
use str0m::format::Codec;
use str0m::media::{Direction, Frequency, MediaKind, MediaTime, Mid, Pt};
use str0m::net::{Protocol as NetProtocol, Receive, Transmit};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc};
use tracing::debug;

use super::address::WhipAddress;
use super::http::{Http, Response};
use super::WhipConfig;
use crate::annex_b::AnnexB;
use crate::link::{aborted, deadline_after, io_failure, resolve};

/// Pause between two looks at the sockets.
const PAUSE: Duration = Duration::from_millis(1);
/// Room for the largest datagram there is. Anyone who reaches the socket
/// may send one, and Windows fails the read of one that does not fit.
const DATAGRAM: usize = 65_535;
/// How long the media server is left to finish the handshake on its side.
const SETTLE: Duration = Duration::from_millis(50);
/// Payload types offered: video, its retransmissions. Opus takes str0m's.
const VIDEO_PT: u8 = 96;
const VIDEO_RTX_PT: u8 = 97;
/// Redirections followed, one after the other.
const MAX_REDIRECTS: usize = 5;
/// Shortest time between two keyframes asked of the encoder, which every
/// destination shares.
const KEYFRAME_INTERVAL: Duration = Duration::from_secs(2);
/// Most turns the goodbye may take, a [`PAUSE`] apart.
const GOODBYE_TURNS: u32 = 20;
/// How many times the stream's own bitrate it may leave at, so a keyframe
/// does not leave in one burst.
const PACE: u64 = 4;
/// Slowest pace, in kilobits per second.
const MIN_PACE_KBPS: u64 = 8_000;
/// How far the pace may run ahead of the clock before it waits.
const PACE_SLACK: Duration = Duration::from_millis(4);

/// What the session sends.
#[derive(Debug)]
pub(super) struct Media {
    pub annex_b: AnnexB,
    /// `profile-level-id` of the H.264 stream.
    pub profile_level: u32,
    /// Whether there is an Opus track.
    pub audio: bool,
    /// The bitrate the encoders aim at, when the video has one.
    pub kbps: Option<u32>,
}

/// Everything checked before any I/O.
pub(super) struct Plan {
    pub endpoint: WhipAddress,
    pub token: Option<Secret>,
    pub media: Media,
    pub tls: Option<Arc<ClientConfig>>,
    pub config: WhipConfig,
}

/// Spreads datagrams over time.
struct Pace {
    /// Nanoseconds per byte; 0 for no pace.
    nanos_per_byte: u64,
    next: Instant,
}

impl Pace {
    fn new(kbps: Option<u32>) -> Self {
        let nanos_per_byte = kbps.map_or(0, |kbps| {
            // A kilobit per second is a byte every 8 ms.
            8_000_000 / (u64::from(kbps) * PACE).max(MIN_PACE_KBPS)
        });
        Self {
            nanos_per_byte,
            next: Instant::now(),
        }
    }

    /// Account for `bytes` that leave now; how long to wait first.
    fn after(&mut self, bytes: usize, now: Instant) -> Duration {
        let due = self.next.max(now);
        self.next = due + Duration::from_nanos(self.nanos_per_byte * bytes as u64);
        due.saturating_duration_since(now)
            .saturating_sub(PACE_SLACK)
    }
}

/// The negotiated tracks.
#[derive(Debug, Clone, Copy)]
struct Tracks {
    video: (Mid, Pt),
    audio: Option<(Mid, Pt)>,
}

/// A publishing WHIP session.
pub struct WhipConnection {
    rtc: Rtc,
    /// One socket per address offered, bound to it.
    sockets: Vec<(SocketAddr, UdpSocket)>,
    buffer: Box<[u8]>,
    tracks: Option<Tracks>,
    plan: Plan,
    abort: AbortSignal,
    /// Where the session ends, as the server named it.
    session: Option<WhipAddress>,
    pace: Pace,
    connected: bool,
    lost: bool,
    keyframe_asked: bool,
    keyframe_at: Option<Instant>,
    /// When the first keyframe was decoded and when it was sent.
    base: Option<(Timestamp, Instant)>,
    unit: Vec<u8>,
    bytes: u64,
}

fn internal<E>(_: E) -> PublishError {
    PublishError::fatal(StreamFailure::Internal)
}

/// The failure behind an answer that is not 201 Created (RFC 9725,
/// section 4.2 and 4.5).
fn refusal(status: u16) -> PublishError {
    match status {
        // Taken: a session that ended a moment ago may still hold it.
        409 => PublishError::retryable(StreamFailure::Rejected),
        408 | 425 | 429 | 500..=599 => PublishError::retryable(StreamFailure::ConnectionRefused),
        400..=499 => PublishError::fatal(StreamFailure::Rejected),
        _ => PublishError::fatal(StreamFailure::Protocol),
    }
}

/// `timestamp` less `base`, in nanoseconds.
fn since(timestamp: Timestamp, base: Timestamp) -> Result<i64, PublishError> {
    let at = timestamp.as_nanos().map_err(internal)?;
    Ok(at.saturating_sub(base.as_nanos().map_err(internal)?))
}

/// `nanos` as media time on a clock of `hz`, to the nearest tick.
fn media_time(nanos: u64, hz: u64, frequency: Frequency) -> MediaTime {
    let ticks = (u128::from(nanos) * u128::from(hz) + 500_000_000) / 1_000_000_000;
    MediaTime::new(u64::try_from(ticks).unwrap_or(u64::MAX), frequency)
}

impl WhipConnection {
    /// Offer the stream to the endpoint and wait until its media server
    /// is reached and trusted.
    pub(super) fn open(plan: Plan, abort: &AbortSignal) -> Result<Self, PublishError> {
        let deadline = deadline_after(plan.config.setup_timeout);
        debug!(server = %plan.endpoint, "whip connecting");
        let mut connection = Self::offerer(plan, abort)?;
        let (offer, pending, mids) = connection.offer()?;
        let answer = connection.post(&offer, deadline)?;
        let opened = connection
            .accept(&answer, pending, mids)
            .and_then(|()| connection.reach(deadline));
        if let Err(error) = opened {
            // The server holds a session nobody will use.
            connection.delete();
            return Err(error);
        }
        debug!(server = %connection.plan.endpoint, "whip publishing");
        Ok(connection)
    }

    /// A session with a socket for each way to the endpoint: the media
    /// server is taken to be reached the same way.
    fn offerer(plan: Plan, abort: &AbortSignal) -> Result<Self, PublishError> {
        let mut config = Rtc::builder()
            .clear_codecs()
            .enable_opus(plan.media.audio, false);
        config.codec_config().add_h264(
            Pt::new_with_value(VIDEO_PT),
            Some(Pt::new_with_value(VIDEO_RTX_PT)),
            true,
            plan.media.profile_level,
        );
        let mut rtc = config.build(Instant::now());
        let mut sockets: Vec<(SocketAddr, UdpSocket)> = Vec::new();
        for peer in resolve(&plan.endpoint.host, plan.endpoint.port, abort)? {
            if sockets
                .iter()
                .any(|(local, _)| local.is_ipv4() == peer.is_ipv4())
            {
                continue;
            }
            let Ok((local, socket)) = socket_towards(peer) else {
                continue;
            };
            let Ok(candidate) = Candidate::host(local, "udp") else {
                continue;
            };
            if rtc.add_local_candidate(candidate).is_some() {
                sockets.push((local, socket));
            }
        }
        if sockets.is_empty() {
            return Err(PublishError::retryable(StreamFailure::ConnectionRefused));
        }
        Ok(Self {
            rtc,
            sockets,
            buffer: vec![0; DATAGRAM].into_boxed_slice(),
            tracks: None,
            pace: Pace::new(plan.media.kbps),
            plan,
            abort: abort.clone(),
            session: None,
            connected: false,
            lost: false,
            keyframe_asked: false,
            keyframe_at: None,
            base: None,
            unit: Vec::new(),
            bytes: 0,
        })
    }

    #[allow(clippy::type_complexity)]
    fn offer(&mut self) -> Result<(String, SdpPendingOffer, (Mid, Option<Mid>)), PublishError> {
        let audio = self.plan.media.audio;
        let mut changes = self.rtc.sdp_api();
        // One stream identifier ties the two tracks together (RFC 9725,
        // section 4.4.2).
        let stream = Some("openrecord".to_owned());
        let mut add =
            |kind| changes.add_media(kind, Direction::SendOnly, stream.clone(), None, None);
        let audio = audio.then(|| add(MediaKind::Audio));
        let video = add(MediaKind::Video);
        let (offer, pending) = changes.apply().ok_or_else(|| internal(()))?;
        Ok((offer.to_sdp_string(), pending, (video, audio)))
    }

    fn http(&self, deadline: Instant) -> Http<'_> {
        Http {
            tls: self.plan.tls.clone(),
            connect_timeout: self.plan.config.connect_timeout,
            deadline,
            abort: &self.abort,
        }
    }

    /// Post the offer, following redirections (RFC 9725, section 4.5),
    /// and keep the address of the session.
    fn post(&mut self, offer: &str, deadline: Instant) -> Result<Vec<u8>, PublishError> {
        let mut address = self.plan.endpoint.clone();
        for _ in 0..=MAX_REDIRECTS {
            let token = self.plan.token.as_ref();
            let Response {
                status,
                location,
                body,
            } = self
                .http(deadline)
                .request("POST", &address, token, Some(offer))?;
            let next = location
                .as_deref()
                .and_then(|location| address.join(location));
            match (status, next) {
                (201, session) => {
                    self.session = session;
                    return Ok(body);
                }
                (307 | 308, Some(next)) => address = next,
                (status, _) => return Err(refusal(status)),
            }
        }
        Err(PublishError::fatal(StreamFailure::Protocol))
    }

    /// Take the answer in, and find what each track may be sent as.
    fn accept(
        &mut self,
        answer: &[u8],
        pending: SdpPendingOffer,
        (video, audio): (Mid, Option<Mid>),
    ) -> Result<(), PublishError> {
        let broken = || PublishError::retryable(StreamFailure::Protocol);
        let answer = std::str::from_utf8(answer).map_err(|_| broken())?;
        let answer = SdpAnswer::from_sdp_string(answer).map_err(|_| broken())?;
        self.rtc
            .sdp_api()
            .accept_answer(pending, answer)
            .map_err(|_| broken())?;
        let video = self.negotiated(video, Codec::H264)?;
        let audio = audio
            .map(|audio| self.negotiated(audio, Codec::Opus))
            .transpose()?;
        self.tracks = Some(Tracks { video, audio });
        Ok(())
    }

    fn negotiated(&mut self, mid: Mid, codec: Codec) -> Result<(Mid, Pt), PublishError> {
        let taken = self
            .rtc
            .media(mid)
            .is_some_and(|media| media.direction().is_sending());
        self.rtc
            .writer(mid)
            .filter(|_| taken)
            .and_then(|writer| {
                writer
                    .payload_params()
                    .find(|params| params.spec().codec == codec)
                    .map(|params| (mid, params.pt()))
            })
            .ok_or(PublishError::fatal(StreamFailure::UnsupportedCodec))
    }

    /// Run the session until media can flow.
    fn reach(&mut self, deadline: Instant) -> Result<(), PublishError> {
        while !(self.connected && self.rtc.is_connected()) {
            if self.abort.is_aborted() {
                return Err(aborted());
            }
            if Instant::now() >= deadline {
                return Err(PublishError::retryable(StreamFailure::TimedOut));
            }
            self.pump()?;
            std::thread::sleep(PAUSE);
        }
        // The media server has yet to read the end of the handshake. What
        // reaches it before is lost, and the first keyframe would lose its
        // parameter sets.
        let settled = Instant::now() + SETTLE;
        while Instant::now() < settled && !self.abort.is_aborted() {
            self.pump()?;
            std::thread::sleep(PAUSE);
        }
        Ok(())
    }

    /// Hand the session what arrived and the time, and send what it has.
    fn pump(&mut self) -> Result<(), PublishError> {
        for index in 0..self.sockets.len() {
            while let Some((from, len)) = self.receive(index)? {
                let local = self.sockets[index].0;
                // Anything that is none of WebRTC's protocols is noise.
                if let Ok(receive) =
                    Receive::new(NetProtocol::Udp, from, local, &self.buffer[..len])
                {
                    let input = Input::Receive(Instant::now(), receive);
                    self.rtc.handle_input(input).map_err(|_| self.broken())?;
                }
                self.drain()?;
            }
        }
        self.rtc
            .handle_input(Input::Timeout(Instant::now()))
            .map_err(|_| self.broken())?;
        self.drain()?;
        if self.lost {
            return Err(PublishError::retryable(StreamFailure::ConnectionLost));
        }
        Ok(())
    }

    /// The failure behind an error of the session, which is over: what the
    /// media server sent caused it, such as a certificate that is not the
    /// one its answer named.
    fn broken(&self) -> PublishError {
        PublishError::retryable(if self.connected {
            StreamFailure::ConnectionLost
        } else {
            StreamFailure::Handshake
        })
    }

    fn receive(&mut self, index: usize) -> Result<Option<(SocketAddr, usize)>, PublishError> {
        loop {
            match self.sockets[index].1.recv_from(&mut self.buffer) {
                Ok((len, from)) => return Ok(Some((from, len))),
                Err(error) => match error.kind() {
                    ErrorKind::WouldBlock => return Ok(None),
                    // An earlier datagram was refused: ICE finds out which
                    // ways are open.
                    ErrorKind::Interrupted
                    | ErrorKind::ConnectionReset
                    | ErrorKind::ConnectionRefused => {}
                    _ => return Err(io_failure(&error)),
                },
            }
        }
    }

    /// Everything the session has to say until it waits.
    fn drain(&mut self) -> Result<(), PublishError> {
        loop {
            match self.rtc.poll_output().map_err(|_| self.broken())? {
                Output::Timeout(_) => return Ok(()),
                Output::Transmit(transmit) => self.transmit(&transmit)?,
                Output::Event(event) => match event {
                    Event::Connected => self.connected = true,
                    Event::Closed
                    | Event::IceConnectionStateChange(IceConnectionState::Disconnected) => {
                        self.lost = true;
                    }
                    Event::KeyframeRequest(_) => self.keyframe_asked = true,
                    _ => {}
                },
            }
        }
    }

    fn transmit(&mut self, transmit: &Transmit) -> Result<(), PublishError> {
        let Some((_, socket)) = self
            .sockets
            .iter()
            .find(|(local, _)| *local == transmit.source)
        else {
            return Ok(());
        };
        if self.connected {
            let wait = self.pace.after(transmit.contents.len(), Instant::now());
            if !wait.is_zero() {
                std::thread::sleep(wait);
            }
        }
        loop {
            match socket.send_to(&transmit.contents, transmit.destination) {
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    if self.abort.is_aborted() {
                        return Err(aborted());
                    }
                    std::thread::sleep(PAUSE);
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                // A way that does not work is ICE's to give up.
                Ok(_) | Err(_) => return Ok(()),
            }
        }
    }

    /// Write one packet of `track`, at the time it is presented.
    fn write(&mut self, track: Track, packet: &EncodedPacket) -> Result<(), PublishError> {
        let Some(tracks) = self.tracks else {
            return Err(internal(()));
        };
        // The end mark of an audio stream is for files (ADR-0310).
        if packet.data.is_empty() {
            return Ok(());
        }
        let (base, started) = match self.base {
            Some(base) => base,
            None if track == Track::Video && packet.is_keyframe => {
                *self.base.insert((packet.pts, Instant::now()))
            }
            None => return Ok(()),
        };
        // Audio from before the first picture has nothing to go with.
        let Ok(nanos) = u64::try_from(since(packet.pts, base)?) else {
            return Ok(());
        };
        let wallclock = started + Duration::from_nanos(nanos);
        let ((mid, pt), time) = match track {
            Track::Video => {
                // RFC 9725 leaves pictures out of order to nobody, and
                // receivers show them as they come.
                if packet.pts != packet.dts {
                    return Err(PublishError::fatal(StreamFailure::UnsupportedCodec));
                }
                self.unit.clear();
                self.plan
                    .media
                    .annex_b
                    .write(
                        packet.framing,
                        &packet.data,
                        packet.is_keyframe,
                        &mut self.unit,
                    )
                    .map_err(internal)?;
                (
                    tracks.video,
                    media_time(nanos, 90_000, Frequency::NINETY_KHZ),
                )
            }
            Track::Audio(0) => match tracks.audio {
                Some(audio) => (audio, media_time(nanos, 48_000, Frequency::FORTY_EIGHT_KHZ)),
                None => return Ok(()),
            },
            Track::Audio(_) => return Ok(()),
        };
        let data: &[u8] = if track == Track::Video {
            &self.unit
        } else {
            &packet.data
        };
        self.bytes += data.len() as u64;
        self.rtc
            .writer(mid)
            .ok_or_else(|| internal(()))?
            .write(pt, wallclock, time, data)
            .map_err(internal)
    }

    /// Say goodbye to the media server, without waiting for its answer.
    fn hang_up(&mut self) {
        if !self.rtc.is_alive() || self.rtc.close().is_err() {
            return;
        }
        // Everything leaves at the first turn, unless the socket is full.
        for _ in 0..GOODBYE_TURNS {
            if self.drain().is_err() || !self.rtc.is_alive() {
                break;
            }
            std::thread::sleep(PAUSE);
            if self
                .rtc
                .handle_input(Input::Timeout(Instant::now()))
                .is_err()
            {
                break;
            }
        }
    }

    /// End the session at the endpoint (RFC 9725, section 4.2), within
    /// the closing time.
    fn delete(&mut self) {
        let Some(session) = self.session.take() else {
            return;
        };
        if self.abort.is_aborted() {
            return;
        }
        let deadline = deadline_after(self.plan.config.close_timeout);
        let token = self.plan.token.as_ref();
        let ended = self.http(deadline).request("DELETE", &session, token, None);
        match ended {
            Ok(response) if (200..300).contains(&response.status) => {}
            Ok(response) => debug!(status = response.status, "whip session not deleted"),
            Err(error) => debug!(reason = %error, "whip session not deleted"),
        }
    }
}

/// A socket on the address this computer uses towards `peer`. Finding it
/// sends nothing.
fn socket_towards(peer: SocketAddr) -> std::io::Result<(SocketAddr, UdpSocket)> {
    let any: SocketAddr = if peer.is_ipv4() {
        ([0, 0, 0, 0], 0).into()
    } else {
        ([0_u16; 8], 0).into()
    };
    let probe = UdpSocket::bind(any)?;
    probe.connect(peer)?;
    let socket = UdpSocket::bind((probe.local_addr()?.ip(), 0))?;
    socket.set_nonblocking(true)?;
    Ok((socket.local_addr()?, socket))
}

impl PublishConnection for WhipConnection {
    fn send(&mut self, packet: &StreamPacket) -> Result<(), PublishError> {
        if self.abort.is_aborted() {
            return Err(aborted());
        }
        self.write(packet.track, &packet.packet)?;
        self.pump()
    }

    fn service(&mut self) -> Result<(), PublishError> {
        if self.abort.is_aborted() {
            return Err(aborted());
        }
        self.pump()
    }

    fn finish(mut self: Box<Self>) -> Result<(), PublishError> {
        self.hang_up();
        self.delete();
        Ok(())
    }

    fn bytes_sent(&self) -> u64 {
        self.bytes
    }

    fn take_keyframe_request(&mut self) -> bool {
        let now = Instant::now();
        let ready = self
            .keyframe_at
            .is_none_or(|last| now.duration_since(last) >= KEYFRAME_INTERVAL);
        if !self.keyframe_asked || !ready {
            return false;
        }
        self.keyframe_asked = false;
        self.keyframe_at = Some(now);
        true
    }
}

impl Drop for WhipConnection {
    fn drop(&mut self) {
        self.hang_up();
        // A session that was lost: a server that takes one publisher would
        // refuse the next offer until it noticed on its own.
        self.delete();
        debug!(server = %self.plan.endpoint, bytes = self.bytes, "whip closed");
    }
}

impl fmt::Debug for WhipConnection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WhipConnection")
            .field("server", &self.plan.endpoint)
            .field("connected", &self.connected)
            .field("bytes", &self.bytes)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_say_whether_to_try_again() {
        for (status, expected) in [
            (401, PublishError::fatal(StreamFailure::Rejected)),
            (403, PublishError::fatal(StreamFailure::Rejected)),
            (404, PublishError::fatal(StreamFailure::Rejected)),
            (409, PublishError::retryable(StreamFailure::Rejected)),
            (
                429,
                PublishError::retryable(StreamFailure::ConnectionRefused),
            ),
            (
                503,
                PublishError::retryable(StreamFailure::ConnectionRefused),
            ),
            (200, PublishError::fatal(StreamFailure::Protocol)),
            (307, PublishError::fatal(StreamFailure::Protocol)),
        ] {
            assert_eq!(refusal(status), expected, "{status}");
        }
    }

    #[test]
    fn media_times_are_ticks_of_each_clock() {
        // The 1000th frame at 60000/1001 per second.
        let time = media_time(16_683_333_333, 90_000, Frequency::NINETY_KHZ);
        assert_eq!(time.numer(), 1_501_500);
        let time = media_time(20_000_000, 48_000, Frequency::FORTY_EIGHT_KHZ);
        assert_eq!(time.numer(), 960);
        let base = Timestamp::new(30, 30);
        assert_eq!(since(Timestamp::new(960, 48_000), base), Ok(-980_000_000));
    }

    #[test]
    fn a_keyframe_leaves_at_the_pace() {
        let mut pace = Pace::new(Some(6_000));
        let start = pace.next;
        // 24 Mbit/s: a full datagram every 400 microseconds.
        let mut waited = Duration::ZERO;
        let mut now = start;
        for _ in 0..100 {
            let wait = pace.after(1_200, now);
            waited += wait;
            now += wait;
        }
        let whole = Duration::from_nanos(333 * 1_200 * 99);
        assert!(waited <= whole && waited + 2 * PACE_SLACK >= whole);
        // Without a target there is no pace.
        let mut free = Pace::new(None);
        let start = free.next;
        assert_eq!(free.after(1 << 20, start), Duration::ZERO);
        assert_eq!(free.after(1 << 20, start), Duration::ZERO);
    }
}
