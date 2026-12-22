//! One RTMP or RTMPS publishing connection (ADR-0023).
//!
//! [`RtmpConnection::open`] runs the whole setup before it returns: TCP
//! (and TLS), the simple handshake, Set Chunk Size, `connect`,
//! `releaseStream` + `FCPublish` + `createStream`, `publish` on the
//! stream id the server returned, and `@setDataFrame onMetaData`. The
//! sequence headers follow just before the first video keyframe, and
//! timestamps are rebased so that every connection, reconnections
//! included, starts at 0.
//!
//! Server messages are handled whenever the connection sends or is
//! serviced: chunk size changes, aborts, Window Acknowledgement Size
//! (an Acknowledgement every window of received bytes), Set Peer
//! Bandwidth (answered with the new window), pings, and status errors or
//! `close`, which end the connection.

use std::fmt;
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::streaming::{
    AbortSignal, NalFraming, PublishConnection, PublishError, StreamFailure, StreamLayout,
    StreamPacket, Track, TransportCaps,
};
use openrecord_media_core::Timestamp;
use rustls::ClientConfig;
use tracing::{debug, trace};

use crate::chunk::{ChunkReader, ChunkWriter, Header};
use crate::endpoint::Endpoint;
use crate::flv::{self, AudioMetadata, FourCc, Metadata};
use crate::handshake::{self, HANDSHAKE_SIZE};
use crate::link::{self, Link};
use crate::message::{
    self, CommandName, ConnectParams, Inbound, StatusCode, StatusLevel, CSID_AUDIO, CSID_COMMAND,
    CSID_CONTROL, CSID_STREAM, CSID_VIDEO,
};
use crate::nal::{self, NalCodec};
use crate::{av1, transport::RtmpConfig};

/// `flashVer` of the `connect` command, in the form encoders use.
const FLASH_VER: &str = concat!(
    "FMLE/3.0 (compatible; OpenRecord/",
    env!("CARGO_PKG_VERSION"),
    ")"
);

/// `encoder` of `onMetaData`.
const ENCODER: &str = concat!("OpenRecord ", env!("CARGO_PKG_VERSION"));

/// How the video track is sent. H.264 and HEVC NAL units always go out
/// behind 4-byte lengths, which `config` declares.
#[derive(Debug, Clone)]
enum VideoPlan {
    /// Legacy AVC tags.
    H264 { config: Vec<u8> },
    /// Enhanced RTMP `hvc1`.
    Hevc { config: Vec<u8> },
    /// Enhanced RTMP `av01`; `configOBUs` may still be missing.
    Av1 { av1c: Bytes },
}

/// What a connection sends for a stream layout, checked before any
/// network I/O.
#[derive(Debug, Clone)]
pub(crate) struct MediaPlan {
    video: VideoPlan,
    /// `AudioSpecificConfig` of each audio track sent, in layout order:
    /// the first in legacy tags, the others as Enhanced RTMP multitrack
    /// audio with their index as track id (ADR-0181).
    audio: Vec<Bytes>,
    metadata: MetadataPlan,
}

#[derive(Debug, Clone)]
struct MetadataPlan {
    width: u32,
    height: u32,
    frame_rate: f64,
    video_kbps: Option<u32>,
    video_codec_id: f64,
    audio: Option<AudioMetadata>,
}

impl MediaPlan {
    /// Check `layout` against what RTMP carries to the target, `caps`:
    /// its first [`TransportCaps::carried_audio_tracks`] audio tracks are
    /// sent. Unsupported codecs fail with
    /// [`StreamFailure::UnsupportedCodec`], malformed configuration
    /// records with [`StreamFailure::Internal`]; neither is retried.
    pub(crate) fn new(layout: &StreamLayout, caps: &TransportCaps) -> Result<Self, PublishError> {
        let unsupported = || PublishError::fatal(StreamFailure::UnsupportedCodec);
        let internal = || PublishError::fatal(StreamFailure::Internal);
        layout.validate().map_err(|_| internal())?;
        caps.check(layout).map_err(PublishError::fatal)?;
        let video = &layout.video;
        let config = video.decoder_config.as_ref();
        let (plan, codec_id) = match video.codec {
            VideoCodec::H264 => (
                VideoPlan::H264 {
                    config: nal_config(NalCodec::H264, video.nal_framing, config)
                        .map_err(|_| internal())?,
                },
                flv::AVC_CODEC_ID,
            ),
            VideoCodec::Hevc => (
                VideoPlan::Hevc {
                    config: nal_config(NalCodec::Hevc, video.nal_framing, config)
                        .map_err(|_| internal())?,
                },
                FourCc::Hevc.codec_id(),
            ),
            VideoCodec::Av1 => {
                av1::check_config(config).map_err(|_| internal())?;
                (
                    VideoPlan::Av1 {
                        av1c: video.decoder_config.clone(),
                    },
                    FourCc::Av1.codec_id(),
                )
            }
            VideoCodec::Vp8 | VideoCodec::Vp9 => return Err(unsupported()),
        };
        let carried = &layout.audio[..caps.carried_audio_tracks(layout)];
        let mut audio = Vec::with_capacity(carried.len());
        for track in carried {
            if track.codec != AudioCodec::Aac {
                return Err(unsupported());
            }
            if track.decoder_config.len() < 2 {
                return Err(internal());
            }
            audio.push(track.decoder_config.clone());
        }
        let audio_track = carried.first();
        Ok(Self {
            video: plan,
            audio,
            metadata: MetadataPlan {
                width: video.width,
                height: video.height,
                frame_rate: f64::from(video.frame_rate.num) / f64::from(video.frame_rate.den),
                video_kbps: video.bitrate_kbps,
                video_codec_id: codec_id,
                audio: audio_track.map(|track| AudioMetadata {
                    kbps: track.bitrate_kbps,
                    sample_rate: track.sample_rate,
                    stereo: track.channels >= 2,
                }),
            },
        })
    }

    /// Whether audio tracks after the first are sent (ADR-0181).
    fn multitrack_audio(&self) -> bool {
        self.audio.len() > 1
    }

    fn fourcc(&self) -> Option<FourCc> {
        match self.video {
            VideoPlan::H264 { .. } => None,
            VideoPlan::Hevc { .. } => Some(FourCc::Hevc),
            VideoPlan::Av1 { .. } => Some(FourCc::Av1),
        }
    }
}

/// The configuration record sent for `config`: one that declares 4-byte
/// NAL unit lengths, the only size packets carry
/// ([`PacketFraming::LengthPrefixed4`]). An encoder that writes Annex B
/// may declare any size, which is rewritten; a length-prefixed encoder
/// must declare 4 bytes.
fn nal_config(
    codec: NalCodec,
    framing: NalFraming,
    config: &[u8],
) -> Result<Vec<u8>, nal::NalError> {
    match framing {
        NalFraming::AnnexB => nal::with_four_byte_lengths(codec, config),
        NalFraming::LengthPrefixed => {
            if nal::length_size(codec, config)? != 4 {
                return Err(nal::NalError::InvalidConfig);
            }
            Ok(config.to_vec())
        }
    }
}

/// A publishing RTMP or RTMPS connection.
pub struct RtmpConnection {
    link: Link,
    endpoint: Endpoint,
    writer: ChunkWriter,
    reader: ChunkReader,
    plan: MediaPlan,
    stream_id: u32,
    /// Whether the sequence headers were sent.
    started: bool,
    /// Decoding time of the first keyframe, in milliseconds.
    base_ms: i64,
    /// Bytes received after the handshake, for Acknowledgements.
    received: u64,
    acknowledged: u64,
    ack_window: u32,
    peer_window: Option<u32>,
    /// Longest time `finish` spends unpublishing and closing.
    close_timeout: Duration,
    inbound: Vec<u8>,
    out: Vec<u8>,
    body: Vec<u8>,
    /// Ranges of the packet being sent that follow `body` in its message:
    /// the payload goes from the packet's buffer into the chunks, without
    /// a copy into `body` first (ADR-0051).
    runs: Vec<Range<usize>>,
}

fn protocol_error<E>(_: E) -> PublishError {
    PublishError::retryable(StreamFailure::Protocol)
}

/// Whether a command's transaction id is `expected` (ids are small
/// integers carried as AMF0 numbers).
fn is_transaction(value: f64, expected: f64) -> bool {
    (value - expected).abs() < 0.5
}

/// Whether `command` is an `_error` answering `releaseStream` or
/// `FCPublish`. Those two commands are conventions outside RTMP 1.0 whose
/// errors FFmpeg's client ignores (see `message`), so they are ignored
/// whenever they arrive, matched by transaction id: a server may answer
/// them after the `createStream` result or even once the stream is live.
fn is_ignored_error(command: &message::Command) -> bool {
    command.name == CommandName::Error
        && (is_transaction(command.transaction, message::TXN_RELEASE_STREAM)
            || is_transaction(command.transaction, message::TXN_FC_PUBLISH))
}

/// Milliseconds of `timestamp`, rounded to the nearest one.
fn millis(timestamp: Timestamp) -> Result<i64, PublishError> {
    timestamp
        .rescale(1_000)
        .map(|ms| ms.ticks)
        .map_err(|_| PublishError::fatal(StreamFailure::Internal))
}

/// An RTMP timestamp: milliseconds since the first keyframe, never
/// negative, wrapping at 2^32.
fn rtmp_timestamp(relative_ms: i64) -> u32 {
    let wrapped = relative_ms.max(0).rem_euclid(1_i64 << 32);
    u32::try_from(wrapped).unwrap_or(0)
}

/// Overwrite a buffer that held a stream name, then empty it. Best
/// effort, with the caveats of `Secret`.
fn wipe(buffer: &mut Vec<u8>) {
    buffer.fill(0);
    std::hint::black_box(&buffer);
    buffer.clear();
}

impl RtmpConnection {
    /// Connect, publish and send the metadata; see the module
    /// documentation. Checks `abort` between steps and while waiting.
    pub(crate) fn open(
        endpoint: Endpoint,
        plan: MediaPlan,
        config: &RtmpConfig,
        tls: Option<Arc<ClientConfig>>,
        abort: &AbortSignal,
    ) -> Result<Self, PublishError> {
        let started_at = Instant::now();
        let deadline = link::deadline_after(config.setup_timeout);
        debug!(origin = %endpoint.origin(), "rtmp connecting");
        let link = Link::open(&endpoint, tls, config.connect_timeout, abort, deadline)?;
        let mut connection = Self {
            link,
            endpoint,
            writer: ChunkWriter::new(),
            reader: ChunkReader::new(),
            plan,
            stream_id: 0,
            started: false,
            base_ms: 0,
            received: 0,
            acknowledged: 0,
            ack_window: 0,
            peer_window: None,
            close_timeout: config.close_timeout,
            inbound: Vec::new(),
            out: Vec::new(),
            body: Vec::new(),
            runs: Vec::new(),
        };
        connection.handshake(started_at, deadline)?;
        connection.setup(config.chunk_size, deadline)?;
        connection.link.limit_write_stalls(config.stall_timeout);
        debug!(
            origin = %connection.endpoint.origin(),
            stream_id = connection.stream_id,
            "rtmp publishing"
        );
        Ok(connection)
    }

    /// C0+C1, S0+S1, C2, S2. Bytes after S2 belong to the chunk stream.
    fn handshake(&mut self, started_at: Instant, deadline: Instant) -> Result<(), PublishError> {
        let c0_c1 = handshake::c0_c1(0, &handshake::random_bytes());
        self.link.write_all(&c0_c1)?;
        let mut buffer = Vec::with_capacity(1 + 2 * HANDSHAKE_SIZE);
        while buffer.len() < 1 + HANDSHAKE_SIZE {
            self.link.read_more(&mut buffer, deadline)?;
        }
        if buffer[0] != handshake::RTMP_VERSION {
            return Err(PublishError::retryable(StreamFailure::Handshake));
        }
        let time2 = u32::try_from(started_at.elapsed().as_millis()).unwrap_or(u32::MAX);
        let mut s1 = [0; HANDSHAKE_SIZE];
        s1.copy_from_slice(&buffer[1..=HANDSHAKE_SIZE]);
        self.link.write_all(&handshake::c2(&s1, time2))?;
        while buffer.len() < 1 + 2 * HANDSHAKE_SIZE {
            self.link.read_more(&mut buffer, deadline)?;
        }
        let rest = &buffer[1 + 2 * HANDSHAKE_SIZE..];
        self.received = rest.len() as u64;
        self.reader.feed(rest);
        Ok(())
    }

    /// The command sequence up to `NetStream.Publish.Start`, then the
    /// metadata.
    fn setup(&mut self, chunk_size: u32, deadline: Instant) -> Result<(), PublishError> {
        self.send_control(
            message::SET_CHUNK_SIZE,
            &message::set_chunk_size(chunk_size),
        )?;
        self.writer
            .set_chunk_size(chunk_size)
            .map_err(|_| PublishError::fatal(StreamFailure::Internal))?;

        self.body.clear();
        message::connect(
            &mut self.body,
            &ConnectParams {
                app: self.endpoint.app(),
                tc_url: self.endpoint.tc_url(),
                flash_ver: FLASH_VER,
                video_fourcc: self.plan.fourcc().map(FourCc::as_str),
                multitrack_audio: self.plan.multitrack_audio(),
            },
        );
        self.send_body(CSID_COMMAND, message::COMMAND_AMF0, 0, true)?;
        self.await_command(deadline, |command| {
            if !is_transaction(command.transaction, message::TXN_CONNECT) {
                return None;
            }
            match command.name {
                CommandName::Result => Some(Ok(())),
                CommandName::Error => Some(Err(PublishError::fatal(StreamFailure::Rejected))),
                _ => None,
            }
        })?;

        let name = self.endpoint.stream_name();
        self.body.clear();
        message::release_stream(&mut self.body, name);
        self.send_body(CSID_COMMAND, message::COMMAND_AMF0, 0, true)?;
        message::fc_publish(&mut self.body, self.endpoint.stream_name());
        self.send_body(CSID_COMMAND, message::COMMAND_AMF0, 0, true)?;
        message::create_stream(&mut self.body);
        self.send_body(CSID_COMMAND, message::COMMAND_AMF0, 0, false)?;
        let stream_id = self.await_command(deadline, |command| {
            if !is_transaction(command.transaction, message::TXN_CREATE_STREAM) {
                return None;
            }
            match command.name {
                CommandName::Result => Some(stream_id_of(command.number)),
                CommandName::Error => Some(Err(PublishError::fatal(StreamFailure::Rejected))),
                _ => None,
            }
        })?;
        self.stream_id = stream_id;

        message::publish(&mut self.body, self.endpoint.stream_name());
        self.send_body(CSID_STREAM, message::COMMAND_AMF0, stream_id, true)?;
        self.await_command(deadline, |command| {
            let status = command.status?;
            match (command.name, status.level, status.code) {
                (CommandName::OnStatus, _, StatusCode::PublishStart) => Some(Ok(())),
                (CommandName::OnStatus | CommandName::Error, StatusLevel::Error, _)
                | (_, _, StatusCode::PublishBadName) => {
                    Some(Err(PublishError::fatal(StreamFailure::Rejected)))
                }
                _ => None,
            }
        })?;

        let metadata = &self.plan.metadata;
        flv::set_data_frame(
            &mut self.body,
            &Metadata {
                width: metadata.width,
                height: metadata.height,
                frame_rate: metadata.frame_rate,
                video_kbps: metadata.video_kbps,
                video_codec_id: metadata.video_codec_id,
                audio: if self.plan.audio.is_empty() {
                    None
                } else {
                    metadata.audio
                },
                encoder: ENCODER,
            },
        );
        self.send_body(CSID_STREAM, message::DATA_AMF0, stream_id, false)
    }

    /// Wait for the command `decide` recognises, handling every other
    /// message on the way.
    fn await_command<T>(
        &mut self,
        deadline: Instant,
        mut decide: impl FnMut(&message::Command) -> Option<Result<T, PublishError>>,
    ) -> Result<T, PublishError> {
        loop {
            while let Some(chunk_message) = self.reader.next_message().map_err(protocol_error)? {
                let inbound = message::parse(chunk_message.header.type_id, &chunk_message.payload)
                    .map_err(protocol_error)?;
                if let Inbound::Command(command) = &inbound {
                    if let Some(status) = command.status {
                        trace!(level = ?status.level, code = ?status.code, "rtmp status");
                    }
                    if is_ignored_error(command) {
                        continue;
                    }
                    if let Some(outcome) = decide(command) {
                        return outcome;
                    }
                    if command.name == CommandName::Close {
                        return Err(PublishError::retryable(StreamFailure::ConnectionLost));
                    }
                    // An error status during setup (a rejected connect,
                    // a refused stream name) ends the attempt.
                    if command.name == CommandName::OnStatus
                        && command
                            .status
                            .is_some_and(|status| status.level == StatusLevel::Error)
                    {
                        return Err(PublishError::fatal(StreamFailure::Rejected));
                    }
                    continue;
                }
                self.handle_control(&inbound)?;
            }
            self.link.read_more(&mut self.inbound, deadline)?;
            self.absorb_inbound()?;
        }
    }

    /// Count and parse received bytes; acknowledge a full window.
    fn absorb_inbound(&mut self) -> Result<(), PublishError> {
        self.received += self.inbound.len() as u64;
        self.reader.feed(&self.inbound);
        self.inbound.clear();
        if self.ack_window > 0 && self.received - self.acknowledged >= u64::from(self.ack_window) {
            self.acknowledged = self.received;
            let sequence = u32::try_from(self.received & 0xFFFF_FFFF).unwrap_or(0);
            self.send_control(
                message::ACKNOWLEDGEMENT,
                &message::acknowledgement(sequence),
            )?;
        }
        Ok(())
    }

    /// Protocol and user control messages, in every phase.
    fn handle_control(&mut self, inbound: &Inbound) -> Result<(), PublishError> {
        match *inbound {
            Inbound::SetChunkSize(size) => {
                self.reader.set_chunk_size(size).map_err(protocol_error)?;
            }
            Inbound::Abort(csid) => self.reader.abort(csid),
            Inbound::WindowAckSize(size) => self.ack_window = size,
            Inbound::SetPeerBandwidth(window) => {
                if self.peer_window != Some(window) {
                    self.peer_window = Some(window);
                    self.send_control(message::WINDOW_ACK_SIZE, &message::window_ack_size(window))?;
                }
            }
            Inbound::PingRequest(timestamp) => {
                self.body.clear();
                self.body
                    .extend_from_slice(&message::ping_response(timestamp));
                self.send_body(CSID_CONTROL, message::USER_CONTROL, 0, false)?;
            }
            Inbound::Acknowledgement
            | Inbound::StreamBegin
            | Inbound::Command(_)
            | Inbound::Ignored => {}
        }
        Ok(())
    }

    /// Handle what the server sent since the last call, without waiting.
    fn service_inbound(&mut self) -> Result<(), PublishError> {
        let closed = self.link.poll_read(&mut self.inbound)?;
        self.absorb_inbound()?;
        while let Some(chunk_message) = self.reader.next_message().map_err(protocol_error)? {
            let inbound = message::parse(chunk_message.header.type_id, &chunk_message.payload)
                .map_err(protocol_error)?;
            if let Inbound::Command(command) = &inbound {
                let error_status = command
                    .status
                    .is_some_and(|status| status.level == StatusLevel::Error);
                if let Some(status) = command.status {
                    trace!(level = ?status.level, code = ?status.code, "rtmp status");
                }
                if is_ignored_error(command) {
                    continue;
                }
                if command.name == CommandName::Close || error_status {
                    return Err(PublishError::retryable(StreamFailure::ConnectionLost));
                }
                continue;
            }
            self.handle_control(&inbound)?;
        }
        if closed {
            return Err(PublishError::retryable(StreamFailure::ConnectionLost));
        }
        Ok(())
    }

    fn send_control(&mut self, type_id: u8, payload: &[u8]) -> Result<(), PublishError> {
        self.out.clear();
        self.writer
            .write(
                &mut self.out,
                Header {
                    csid: CSID_CONTROL,
                    timestamp: 0,
                    type_id,
                    stream_id: 0,
                },
                payload,
            )
            .map_err(|_| PublishError::fatal(StreamFailure::Internal))?;
        self.link.write_all(&self.out)
    }

    /// Send `self.body` as one message and clear it. `secret` bodies (they
    /// hold the stream name) are overwritten afterwards.
    fn send_body(
        &mut self,
        csid: u32,
        type_id: u8,
        stream_id: u32,
        secret: bool,
    ) -> Result<(), PublishError> {
        self.send_body_at(csid, type_id, stream_id, 0, secret)
    }

    fn send_body_at(
        &mut self,
        csid: u32,
        type_id: u8,
        stream_id: u32,
        timestamp: u32,
        secret: bool,
    ) -> Result<(), PublishError> {
        self.out.clear();
        let written = self.writer.write(
            &mut self.out,
            Header {
                csid,
                timestamp,
                type_id,
                stream_id,
            },
            &self.body,
        );
        let result = match written {
            Ok(()) => self.link.write_all(&self.out),
            Err(_) => Err(PublishError::fatal(StreamFailure::Internal)),
        };
        if secret {
            wipe(&mut self.body);
            wipe(&mut self.out);
        } else {
            self.body.clear();
        }
        result
    }

    /// Video and audio sequence headers, before the first keyframe.
    fn send_sequence_headers(&mut self, keyframe: &EncodedPacket) -> Result<(), PublishError> {
        let internal = || PublishError::fatal(StreamFailure::Internal);
        self.body.clear();
        match &self.plan.video {
            VideoPlan::H264 { config, .. } => flv::avc_sequence_header(&mut self.body, config),
            VideoPlan::Hevc { config, .. } => {
                flv::ex_sequence_start(&mut self.body, FourCc::Hevc, config);
            }
            VideoPlan::Av1 { av1c } => {
                let config = av1::config_with_sequence_header(av1c, &keyframe.data)
                    .map_err(|_| internal())?;
                flv::ex_sequence_start(&mut self.body, FourCc::Av1, &config);
            }
        }
        self.send_body(CSID_VIDEO, message::VIDEO, self.stream_id, false)?;
        for index in 0..self.plan.audio.len() {
            let config = &self.plan.audio[index];
            match u8::try_from(index) {
                Ok(0) => flv::aac_sequence_header(&mut self.body, config),
                Ok(track_id) => {
                    flv::aac_multitrack_sequence_start(&mut self.body, track_id, config);
                }
                Err(_) => return Err(internal()),
            }
            self.send_body(CSID_AUDIO, message::AUDIO, self.stream_id, false)?;
        }
        Ok(())
    }

    fn send_media(&mut self, packet: &StreamPacket) -> Result<(), PublishError> {
        let internal = || PublishError::fatal(StreamFailure::Internal);
        let dts = millis(packet.packet.dts)?;
        let pts = millis(packet.packet.pts)?;
        if !self.started {
            self.send_sequence_headers(&packet.packet)?;
            self.base_ms = dts;
            self.started = true;
        }
        let timestamp = rtmp_timestamp(dts - self.base_ms);
        let composition =
            i32::try_from(pts - dts).unwrap_or(if pts > dts { i32::MAX } else { i32::MIN });
        let data = packet.packet.data.as_ref();
        let framing = packet.packet.framing;
        self.body.clear();
        self.runs.clear();
        let (csid, type_id) = match packet.track {
            Track::Video => {
                let keyframe = packet.packet.is_keyframe;
                match &self.plan.video {
                    VideoPlan::H264 { .. } => {
                        flv::avc_nalu_header(&mut self.body, keyframe, composition);
                        nal_units(
                            NalCodec::H264,
                            framing,
                            data,
                            &mut self.body,
                            &mut self.runs,
                        )?;
                    }
                    VideoPlan::Hevc { .. } => {
                        flv::ex_coded_frames_header(
                            &mut self.body,
                            FourCc::Hevc,
                            keyframe,
                            composition,
                        );
                        nal_units(
                            NalCodec::Hevc,
                            framing,
                            data,
                            &mut self.body,
                            &mut self.runs,
                        )?;
                    }
                    VideoPlan::Av1 { .. } => {
                        flv::ex_coded_frames_header(&mut self.body, FourCc::Av1, keyframe, 0);
                        av1::strip_temporal_delimiters(data, &mut self.body)
                            .map_err(|_| internal())?;
                    }
                }
                (CSID_VIDEO, message::VIDEO)
            }
            Track::Audio(0) => {
                flv::aac_raw_header(&mut self.body);
                self.runs.push(0..data.len());
                (CSID_AUDIO, message::AUDIO)
            }
            Track::Audio(track_id) => {
                flv::aac_multitrack_frame_header(&mut self.body, track_id);
                self.runs.push(0..data.len());
                (CSID_AUDIO, message::AUDIO)
            }
        };
        self.out.clear();
        let parts = std::iter::once(self.body.as_slice())
            .chain(self.runs.iter().map(|run| &data[run.clone()]));
        let written = self.writer.write_parts(
            &mut self.out,
            Header {
                csid,
                timestamp,
                type_id,
                stream_id: self.stream_id,
            },
            parts,
        );
        self.body.clear();
        self.runs.clear();
        match written {
            Ok(()) => self.link.write_all(&self.out),
            Err(_) => Err(internal()),
        }
    }
}

/// The NAL units of an H.264 or HEVC packet behind 4-byte lengths, without
/// access unit delimiters, as the rest of a message after `body`: Annex B
/// packets are converted into `body`; for length-prefixed ones `runs` is
/// set to the ranges of the packet to send as they are (ADR-0051).
fn nal_units(
    codec: NalCodec,
    framing: PacketFraming,
    data: &[u8],
    body: &mut Vec<u8>,
    runs: &mut Vec<Range<usize>>,
) -> Result<(), PublishError> {
    let framed = match framing {
        PacketFraming::AnnexB => nal::annex_b_to_length_prefixed(codec, data, body),
        PacketFraming::LengthPrefixed4 => nal::length_prefixed_runs(codec, data, runs),
        PacketFraming::Raw | PacketFraming::Obu => Err(nal::NalError::NotAnnexB),
    };
    framed.map_err(|_| PublishError::fatal(StreamFailure::Internal))
}

/// The stream id of a `createStream` result: a whole number from 1 to
/// 2^32 - 1. It is never assumed to be 1.
fn stream_id_of(number: Option<f64>) -> Result<u32, PublishError> {
    let invalid = || PublishError::retryable(StreamFailure::Protocol);
    let id = number.ok_or_else(invalid)?;
    if id.fract() != 0.0 || !(1.0..=f64::from(u32::MAX)).contains(&id) {
        return Err(invalid());
    }
    // In range and whole, so the conversion is exact.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Ok(id as u32)
}

impl PublishConnection for RtmpConnection {
    fn send(&mut self, packet: &StreamPacket) -> Result<(), PublishError> {
        self.service_inbound()?;
        match packet.track {
            Track::Video => {
                if let Some(codec) = packet.packet.video_codec {
                    let expected = match self.plan.video {
                        VideoPlan::H264 { .. } => VideoCodec::H264,
                        VideoPlan::Hevc { .. } => VideoCodec::Hevc,
                        VideoPlan::Av1 { .. } => VideoCodec::Av1,
                    };
                    if codec != expected {
                        return Err(PublishError::fatal(StreamFailure::Internal));
                    }
                }
            }
            // The tracks past those the target takes are not sent.
            Track::Audio(index) => {
                if usize::from(index) >= self.plan.audio.len() {
                    return Ok(());
                }
            }
        }
        // A connection starts at a video keyframe.
        if !self.started && !packet.is_video_keyframe() {
            return Ok(());
        }
        self.send_media(packet)
    }

    fn service(&mut self) -> Result<(), PublishError> {
        self.service_inbound()
    }

    fn finish(mut self: Box<Self>) -> Result<(), PublishError> {
        let deadline = link::deadline_after(self.close_timeout);
        self.link.limit_writes_until(deadline);
        let stream_id = self.stream_id;
        message::fc_unpublish(&mut self.body, self.endpoint.stream_name());
        let mut result = self.send_body(CSID_COMMAND, message::COMMAND_AMF0, 0, true);
        if result.is_ok() {
            message::delete_stream(&mut self.body, stream_id);
            result = self.send_body(CSID_COMMAND, message::COMMAND_AMF0, 0, false);
        }
        self.link.close(deadline);
        debug!(origin = %self.endpoint.origin(), "rtmp closed");
        result
    }

    fn bytes_sent(&self) -> u64 {
        self.link.bytes_written()
    }
}

impl fmt::Debug for RtmpConnection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RtmpConnection")
            .field("origin", &format_args!("{}", self.endpoint.origin()))
            .field("stream_id", &self.stream_id)
            .field("started", &self.started)
            .field("bytes_sent", &self.link.bytes_written())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::streaming::{AudioTrackInfo, VideoTrackInfo};
    use openrecord_media_core::FrameRate;

    use super::*;

    fn layout(codec: VideoCodec, config: &'static [u8], audio: Option<AudioCodec>) -> StreamLayout {
        StreamLayout {
            video: VideoTrackInfo {
                codec,
                width: 64,
                height: 64,
                frame_rate: FrameRate::FPS_30,
                bitrate_kbps: None,
                decoder_config: Bytes::from_static(config),
                nal_framing: NalFraming::AnnexB,
            },
            audio: audio
                .into_iter()
                .map(|codec| AudioTrackInfo {
                    codec,
                    sample_rate: 48_000,
                    channels: 1,
                    bitrate_kbps: 64,
                    decoder_config: Bytes::from_static(&[0x11, 0x88]),
                })
                .collect(),
        }
    }

    const AVCC: &[u8] = &[1, 0x42, 0xC0, 0x1E, 0xFC, 0xE0];

    #[test]
    fn rtmp_timestamps_start_at_zero_and_wrap() {
        assert_eq!(rtmp_timestamp(0), 0);
        assert_eq!(rtmp_timestamp(-40), 0);
        assert_eq!(rtmp_timestamp(1_000), 1_000);
        assert_eq!(rtmp_timestamp(0xFFFF_FFFF), u32::MAX);
        assert_eq!(rtmp_timestamp(1 << 32), 0);
        assert_eq!(rtmp_timestamp((1 << 32) + 5), 5);
    }

    #[test]
    fn stream_ids_must_be_whole_and_in_range() {
        assert_eq!(stream_id_of(Some(7.0)), Ok(7));
        assert_eq!(stream_id_of(Some(f64::from(u32::MAX))), Ok(u32::MAX));
        for bad in [
            None,
            Some(0.0),
            Some(1.5),
            Some(-1.0),
            Some(f64::NAN),
            Some(4.3e9),
        ] {
            assert_eq!(
                stream_id_of(bad),
                Err(PublishError::retryable(StreamFailure::Protocol)),
                "{bad:?}"
            );
        }
    }

    fn plan(layout: &StreamLayout) -> Result<MediaPlan, PublishError> {
        MediaPlan::new(layout, &crate::transport::RTMP_CAPS)
    }

    #[test]
    fn media_plans_check_codecs_before_any_io() {
        assert!(plan(&layout(VideoCodec::H264, AVCC, Some(AudioCodec::Aac))).is_ok());
        assert_eq!(
            plan(&layout(VideoCodec::Vp9, AVCC, None)).unwrap_err(),
            PublishError::fatal(StreamFailure::UnsupportedCodec)
        );
        assert_eq!(
            plan(&layout(VideoCodec::H264, AVCC, Some(AudioCodec::Opus))).unwrap_err(),
            PublishError::fatal(StreamFailure::UnsupportedCodec)
        );
        assert_eq!(
            plan(&layout(VideoCodec::H264, &[1, 2], None)).unwrap_err(),
            PublishError::fatal(StreamFailure::Internal)
        );
        assert_eq!(
            plan(&layout(VideoCodec::Av1, &[0x01, 0, 0, 0], None)).unwrap_err(),
            PublishError::fatal(StreamFailure::Internal)
        );
        let av1 = plan(&layout(VideoCodec::Av1, &[0x81, 0, 0x0C, 0], None)).unwrap();
        assert_eq!(av1.fourcc(), Some(FourCc::Av1));
        assert!(av1.metadata.audio.is_none());
    }

    #[test]
    fn plans_send_the_audio_tracks_the_target_takes() {
        let mut stream = layout(VideoCodec::H264, AVCC, Some(AudioCodec::Aac));
        let mut second = stream.audio[0].clone();
        second.decoder_config = Bytes::from_static(&[0x12, 0x10]);
        stream.audio.push(second);
        let single = plan(&stream).unwrap();
        assert_eq!(single.audio, [Bytes::from_static(&[0x11, 0x88])]);
        assert!(!single.multitrack_audio());

        let two = TransportCaps {
            max_audio_tracks: 2,
            ..crate::transport::RTMP_CAPS
        };
        let multitrack = MediaPlan::new(&stream, &two).unwrap();
        assert_eq!(
            multitrack.audio,
            [
                Bytes::from_static(&[0x11, 0x88]),
                Bytes::from_static(&[0x12, 0x10])
            ]
        );
        assert!(multitrack.multitrack_audio());
        // The metadata describes the first track.
        assert_eq!(multitrack.metadata.audio.map(|audio| audio.kbps), Some(64));

        // Every carried track must be AAC with a configuration.
        stream.audio[1].codec = AudioCodec::Opus;
        assert_eq!(
            MediaPlan::new(&stream, &two).unwrap_err(),
            PublishError::fatal(StreamFailure::UnsupportedCodec)
        );
        assert!(plan(&stream).is_ok(), "a track not carried is not checked");
        stream.audio[1].codec = AudioCodec::Aac;
        stream.audio[1].decoder_config = Bytes::from_static(&[0x12]);
        assert_eq!(
            MediaPlan::new(&stream, &two).unwrap_err(),
            PublishError::fatal(StreamFailure::Internal)
        );
    }

    #[test]
    fn annex_b_plans_declare_four_byte_lengths() {
        let media = plan(&layout(VideoCodec::H264, AVCC, None)).unwrap();
        let VideoPlan::H264 { config, .. } = media.video else {
            panic!("not H.264");
        };
        assert_eq!(config[4], 0xFF);
    }

    #[test]
    fn length_prefixed_plans_need_a_record_of_four_byte_lengths() {
        let length_prefixed = |config| {
            let mut layout = layout(VideoCodec::H264, config, None);
            layout.video.nal_framing = NalFraming::LengthPrefixed;
            plan(&layout)
        };
        // AVCC declares 1-byte lengths (0xFC).
        assert_eq!(
            length_prefixed(AVCC).unwrap_err(),
            PublishError::fatal(StreamFailure::Internal)
        );
        let media = length_prefixed(&[1, 0x42, 0xC0, 0x1E, 0xFF, 0xE0]).unwrap();
        let VideoPlan::H264 { config } = media.video else {
            panic!("not H.264");
        };
        assert_eq!(config, [1, 0x42, 0xC0, 0x1E, 0xFF, 0xE0], "sent as it is");
    }

    #[test]
    fn nal_units_of_either_framing_give_the_same_body() {
        let units: [&[u8]; 4] = [&[0x09, 0xF0], &[0x67, 0x42], &[0x68, 0xCE], &[0x65, 0x88]];
        let (mut annex_b, mut length_prefixed) = (Vec::new(), Vec::new());
        for unit in units {
            annex_b.extend_from_slice(&[0, 0, 1]);
            annex_b.extend_from_slice(unit);
            length_prefixed.extend_from_slice(&u32::try_from(unit.len()).unwrap().to_be_bytes());
            length_prefixed.extend_from_slice(unit);
        }
        // The message after the FLV header: what `body` gained, then the runs.
        let body = |framing, data: &[u8]| {
            let (mut out, mut runs) = (Vec::new(), Vec::new());
            nal_units(NalCodec::H264, framing, data, &mut out, &mut runs).map(|()| {
                for run in runs {
                    out.extend_from_slice(&data[run]);
                }
                out
            })
        };
        let expected = body(PacketFraming::AnnexB, &annex_b).unwrap();
        assert_eq!(
            body(PacketFraming::LengthPrefixed4, &length_prefixed).unwrap(),
            expected
        );
        // A length-prefixed packet is not copied: one range of it, after
        // the delimiter.
        let (mut out, mut runs) = (Vec::new(), Vec::new());
        nal_units(
            NalCodec::H264,
            PacketFraming::LengthPrefixed4,
            &length_prefixed,
            &mut out,
            &mut runs,
        )
        .unwrap();
        assert_eq!(out, b"");
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0], 6..length_prefixed.len());
        assert_eq!(&expected[..4], &[0, 0, 0, 2], "the delimiter is dropped");
        for framing in [PacketFraming::Raw, PacketFraming::Obu] {
            assert_eq!(
                body(framing, &length_prefixed).unwrap_err(),
                PublishError::fatal(StreamFailure::Internal)
            );
        }
        assert_eq!(
            body(PacketFraming::LengthPrefixed4, &annex_b).unwrap_err(),
            PublishError::fatal(StreamFailure::Internal)
        );
    }

    #[test]
    fn only_errors_to_release_stream_and_fc_publish_are_ignored() {
        let command = |name, transaction| message::Command {
            name,
            transaction,
            status: None,
            number: None,
        };
        for transaction in [message::TXN_RELEASE_STREAM, message::TXN_FC_PUBLISH] {
            assert!(is_ignored_error(&command(CommandName::Error, transaction)));
            assert!(!is_ignored_error(&command(
                CommandName::Result,
                transaction
            )));
            assert!(!is_ignored_error(&command(
                CommandName::OnStatus,
                transaction
            )));
        }
        for transaction in [
            0.0,
            message::TXN_CONNECT,
            message::TXN_CREATE_STREAM,
            message::TXN_FC_UNPUBLISH,
        ] {
            assert!(!is_ignored_error(&command(CommandName::Error, transaction)));
        }
    }

    #[test]
    fn wiping_zeroes_and_clears() {
        let mut buffer = b"sk_live".to_vec();
        wipe(&mut buffer);
        assert_eq!(buffer.len(), 0);
    }
}
