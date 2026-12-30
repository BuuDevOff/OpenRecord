//! The upload a stream needs, and whether it fits (ADR-0179).
//!
//! # The estimate
//!
//! Each connection sends the video and the audio tracks it publishes. The
//! video is encoded once and each mix is encoded once (ADR-0072,
//! ADR-0136), but with direct fan-out every connection still uploads its
//! own copy of those shared packets: the upload is the sum, per
//! connection, of the video's bitrate and of its tracks' bitrates. With a
//! relay there is one connection, which carries each distinct encode once.
//! [`UploadEstimate::encodes`] lists the distinct encodes and how many
//! connections send each.
//!
//! The protocol adds its own bytes: RTMP chunk headers and FLV tag
//! headers (a few dozen bytes per frame, well under 1 % at stream rates),
//! TCP and IP headers (40 to 52 bytes per segment of at most 1460, about
//! 3 to 3.6 %), and TLS records for RTMPS (about 30 bytes per record of
//! up to 16 KiB, under 0.5 %). [`RTMP_OVERHEAD_PERCENT`] and
//! [`TLS_OVERHEAD_PERCENT`] round those up. They are approximations, not
//! measurements.
//!
//! # The margin
//!
//! A constant bitrate encoder still sends keyframes larger than the
//! average and fills its buffer in bursts; TCP resends what was lost; the
//! computer and the household send other traffic. So a stream should not
//! use the whole upload: [`MARGIN_PERCENT`] of it is kept free, and the
//! check warns when the stream needs more than the rest.
//!
//! # The upload
//!
//! The upload the user entered and the one an
//! [`UploadMeter`](crate::ports::live::upload::UploadMeter) measured; when
//! both are known, the lower, so that a slow link today or an optimistic
//! entry both warn.

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::Protocol;

use crate::ports::live::upload::{
    CapacitySource, FanOut, UploadCapacity, UploadCheck, UploadNeed, UploadWarning,
};
use crate::ports::streaming::Track;
use crate::services::streaming::AudioSelection;

/// Overhead of RTMP over TCP and IP on the media, in percent, rounded up.
pub const RTMP_OVERHEAD_PERCENT: u32 = 4;

/// What TLS adds for RTMPS, in percent, rounded up.
pub const TLS_OVERHEAD_PERCENT: u32 = 1;

/// Overhead of SRT on the media, in percent, rounded up (ADR-0312): the
/// 4 bytes in 188 of an MPEG transport stream and what fills its last
/// packets, then 44 bytes of SRT, UDP and IP around seven of them. Measured
/// on a stream of 4.5 Mbit/s with sound.
pub const SRT_OVERHEAD_PERCENT: u32 = 10;

/// Overhead of WHIP on the media, in percent, rounded up (ADR-0312): about
/// 70 bytes of RTP, its extensions, its authentication, UDP and IP around
/// at most 1.1 kB of media. Worked out, not measured.
pub const WHIP_OVERHEAD_PERCENT: u32 = 8;

/// Share of the upload kept free, in percent.
pub const MARGIN_PERCENT: u32 = 25;

/// The overhead of `protocol`, in percent.
#[must_use]
pub const fn overhead_percent(protocol: Protocol) -> u32 {
    match protocol {
        Protocol::Rtmp => RTMP_OVERHEAD_PERCENT,
        Protocol::Rtmps => RTMP_OVERHEAD_PERCENT + TLS_OVERHEAD_PERCENT,
        Protocol::Srt => SRT_OVERHEAD_PERCENT,
        Protocol::Whip => WHIP_OVERHEAD_PERCENT,
        // What the plugin does with the stream is not known: it counts as
        // sent once, as it is.
        Protocol::Plugin => 0,
    }
}

/// One connection that will send: a channel, or the relay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sender {
    /// The channel, or [`RELAY_DESTINATION`](crate::ports::live::upload::RELAY_DESTINATION).
    pub destination: DestinationId,
    /// How it connects.
    pub protocol: Protocol,
    /// The video bitrate of an encode of its own (ADR-0321), in kilobits
    /// per second; `None`: the stream's shared one.
    pub video_kbps: Option<u32>,
}

/// One encode the stream sends, and how many connections send it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncodeUse {
    /// The video, or an audio track of the stream layout.
    pub track: Track,
    /// Its bitrate, in kilobits per second.
    pub kbps: u32,
    /// How many connections upload a copy of it.
    pub connections: usize,
}

/// What one connection uploads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectionUpload {
    /// The connection.
    pub sender: Sender,
    /// Video and audio, in kilobits per second.
    pub media_kbps: u32,
    /// Protocol overhead on top, in kilobits per second.
    pub overhead_kbps: u32,
}

/// The upload of a stream, worked out before it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadEstimate {
    /// The totals.
    pub need: UploadNeed,
    /// Each distinct encode, with how many connections send it.
    pub encodes: Vec<EncodeUse>,
    /// Each connection's share.
    pub connections: Vec<ConnectionUpload>,
}

/// What a stream would send: the video's bitrate, each audio track's, and
/// what each connection publishes of them.
#[derive(Debug, Clone, Copy)]
pub struct StreamRates<'a> {
    /// The video's target bitrate.
    pub video_kbps: u32,
    /// Each audio track of the stream layout, in order.
    pub audio_kbps: &'a [u32],
    /// What each connection publishes of the audio tracks.
    pub selection: &'a AudioSelection,
    /// Whether the audio was assumed.
    pub audio_assumed: bool,
}

/// The upload `senders` need for a stream of `rates`, sent as `fan_out`
/// says. A selection that names a track the layout lacks counts nothing
/// for it: the stream would refuse it before sending anything.
#[must_use]
pub fn estimate(rates: StreamRates<'_>, senders: &[Sender], fan_out: FanOut) -> UploadEstimate {
    let mut encodes: Vec<EncodeUse> = Vec::new();
    let same = |encode: &&mut EncodeUse, track, kbps| encode.track == track && encode.kbps == kbps;
    let mut count =
        |track: Track, kbps: u32| match encodes.iter_mut().find(|encode| same(encode, track, kbps))
        {
            Some(encode) => encode.connections += 1,
            None => encodes.push(EncodeUse {
                track,
                kbps,
                connections: 1,
            }),
        };
    let mut connections = Vec::with_capacity(senders.len());
    for sender in senders {
        let video_kbps = sender.video_kbps.unwrap_or(rates.video_kbps);
        let mut media = u64::from(video_kbps);
        count(Track::Video, video_kbps);
        let all: Vec<u8> = (0..rates.audio_kbps.len())
            .filter_map(|index| u8::try_from(index).ok())
            .collect();
        let tracks = rates.selection.of(sender.destination).unwrap_or(&all);
        for &index in tracks {
            if let Some(&kbps) = rates.audio_kbps.get(usize::from(index)) {
                media += u64::from(kbps);
                count(Track::Audio(index), kbps);
            }
        }
        let media_kbps = saturate(media);
        let overhead = (media * u64::from(overhead_percent(sender.protocol))).div_ceil(100);
        connections.push(ConnectionUpload {
            sender: *sender,
            media_kbps,
            overhead_kbps: saturate(overhead),
        });
    }
    let media_kbps = saturate(connections.iter().map(|c| u64::from(c.media_kbps)).sum());
    let overhead_kbps = saturate(connections.iter().map(|c| u64::from(c.overhead_kbps)).sum());
    UploadEstimate {
        need: UploadNeed {
            media_kbps,
            overhead_kbps,
            connections: connections.len(),
            fan_out,
            audio_assumed: rates.audio_assumed,
        },
        encodes,
        connections,
    }
}

fn saturate(kbps: u64) -> u32 {
    u32::try_from(kbps).unwrap_or(u32::MAX)
}

/// The upload to compare with: the lower of `measured` and `entered` when
/// both are known, either one alone, or `None`. A figure of zero is no
/// figure.
#[must_use]
pub fn capacity(measured: Option<u32>, entered: Option<u32>) -> Option<UploadCapacity> {
    let measured = measured
        .filter(|kbps| *kbps > 0)
        .map(|kbps| UploadCapacity {
            kbps,
            source: CapacitySource::Measured,
        });
    let entered = entered.filter(|kbps| *kbps > 0).map(|kbps| UploadCapacity {
        kbps,
        source: CapacitySource::Entered,
    });
    match (measured, entered) {
        (Some(measured), Some(entered)) if entered.kbps < measured.kbps => Some(entered),
        (Some(measured), _) => Some(measured),
        (None, entered) => entered,
    }
}

/// The upload left for the stream once [`MARGIN_PERCENT`] of `capacity`
/// is kept free.
#[must_use]
pub fn usable_kbps(capacity: u32) -> u32 {
    saturate(u64::from(capacity) * u64::from(100 - MARGIN_PERCENT) / 100)
}

/// Whether `need` fits `capacity` with the margin kept free. Nothing to
/// compare, or no connection that sends, is [`UploadCheck::Unknown`].
#[must_use]
pub fn check(need: Option<UploadNeed>, capacity: Option<UploadCapacity>) -> UploadCheck {
    let (Some(need), Some(capacity)) = (need.clone(), capacity) else {
        return UploadCheck::Unknown { need, capacity };
    };
    if need.connections == 0 {
        return UploadCheck::Unknown {
            need: Some(need),
            capacity: Some(capacity),
        };
    }
    let usable = usable_kbps(capacity.kbps);
    if need.total_kbps() > usable {
        UploadCheck::Warn(UploadWarning {
            need,
            capacity,
            margin_percent: MARGIN_PERCENT,
            usable_kbps: usable,
        })
    } else {
        UploadCheck::Fits { need, capacity }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sender(id: u64, protocol: Protocol) -> Sender {
        Sender {
            destination: DestinationId::from_raw(id),
            protocol,
            video_kbps: None,
        }
    }

    fn rates<'a>(audio: &'a [u32], selection: &'a AudioSelection) -> StreamRates<'a> {
        StreamRates {
            video_kbps: 6_000,
            audio_kbps: audio,
            selection,
            audio_assumed: false,
        }
    }

    #[test]
    fn direct_fan_out_uploads_a_copy_of_the_shared_encodes_per_channel() {
        let all = AudioSelection::all();
        let senders = [sender(1, Protocol::Rtmp), sender(2, Protocol::Rtmps)];
        let estimate = estimate(rates(&[160], &all), &senders, FanOut::Direct);
        // 6000 + 160 per channel; 4 % over RTMP, 5 % over RTMPS, rounded
        // up: 246.4 -> 247 and 308 -> 308.
        assert_eq!(estimate.need.media_kbps, 12_320);
        assert_eq!(estimate.need.overhead_kbps, 247 + 308);
        assert_eq!(estimate.need.total_kbps(), 12_875);
        assert_eq!(estimate.need.connections, 2);
        // One video encode and one audio encode, each sent twice.
        assert_eq!(
            estimate.encodes,
            [
                EncodeUse {
                    track: Track::Video,
                    kbps: 6_000,
                    connections: 2
                },
                EncodeUse {
                    track: Track::Audio(0),
                    kbps: 160,
                    connections: 2
                },
            ]
        );
    }

    #[test]
    fn a_channel_with_an_encode_of_its_own_uploads_that_one() {
        let all = AudioSelection::all();
        let own = Sender {
            video_kbps: Some(2_500),
            ..sender(2, Protocol::Rtmp)
        };
        let senders = [sender(1, Protocol::Rtmp), own];
        let estimate = estimate(rates(&[160], &all), &senders, FanOut::Direct);
        assert_eq!(estimate.need.media_kbps, 6_160 + 2_660);
        let video: Vec<(u32, usize)> = estimate
            .encodes
            .iter()
            .filter(|encode| encode.track == Track::Video)
            .map(|encode| (encode.kbps, encode.connections))
            .collect();
        assert_eq!(video, [(6_000, 1), (2_500, 1)]);
    }

    #[test]
    fn each_channel_counts_the_mixes_it_publishes_only() {
        // The streaming mix, a mix of the second channel's own and the
        // VOD track; the first channel publishes the streaming mix, the
        // second its own mix and the VOD track.
        let selection = AudioSelection {
            default: Some(vec![0]),
            destinations: vec![(DestinationId::from_raw(2), vec![1, 2])],
            ..AudioSelection::default()
        };
        let estimate = estimate(
            rates(&[160, 128, 96], &selection),
            &[sender(1, Protocol::Rtmp), sender(2, Protocol::Rtmp)],
            FanOut::Direct,
        );
        assert_eq!(estimate.connections[0].media_kbps, 6_160);
        assert_eq!(estimate.connections[1].media_kbps, 6_224);
        assert_eq!(estimate.need.media_kbps, 12_384);
        let audio: Vec<(Track, usize)> = estimate
            .encodes
            .iter()
            .map(|e| (e.track, e.connections))
            .collect();
        assert_eq!(
            audio,
            [
                (Track::Video, 2),
                (Track::Audio(0), 1),
                (Track::Audio(1), 1),
                (Track::Audio(2), 1)
            ]
        );
    }

    #[test]
    fn a_relay_uploads_each_encode_once() {
        let all = AudioSelection::all();
        let estimate = estimate(
            rates(&[160], &all),
            &[sender(0, Protocol::Rtmps)],
            FanOut::Relay,
        );
        assert_eq!(estimate.need.media_kbps, 6_160);
        assert_eq!(estimate.need.overhead_kbps, 308);
        assert_eq!(estimate.need.fan_out, FanOut::Relay);
        assert!(estimate.encodes.iter().all(|e| e.connections == 1));
    }

    #[test]
    fn a_track_the_layout_lacks_counts_nothing() {
        let selection = AudioSelection {
            default: Some(vec![0, 7]),
            ..AudioSelection::default()
        };
        let estimate = estimate(
            rates(&[160], &selection),
            &[sender(1, Protocol::Rtmp)],
            FanOut::Direct,
        );
        assert_eq!(estimate.need.media_kbps, 6_160);
    }

    #[test]
    fn no_sender_needs_nothing_and_is_not_compared() {
        let all = AudioSelection::all();
        let estimate = estimate(rates(&[160], &all), &[], FanOut::Direct);
        assert_eq!(estimate.need.total_kbps(), 0);
        let check = check(Some(estimate.need), capacity(None, Some(1)));
        assert!(matches!(check, UploadCheck::Unknown { .. }), "{check:?}");
    }

    #[test]
    fn the_lower_of_the_measured_and_the_entered_upload_counts() {
        assert_eq!(capacity(None, None), None);
        assert_eq!(capacity(Some(0), Some(0)), None);
        let measured = |kbps| UploadCapacity {
            kbps,
            source: CapacitySource::Measured,
        };
        let entered = |kbps| UploadCapacity {
            kbps,
            source: CapacitySource::Entered,
        };
        assert_eq!(capacity(Some(9_000), None), Some(measured(9_000)));
        assert_eq!(capacity(None, Some(20_000)), Some(entered(20_000)));
        assert_eq!(capacity(Some(9_000), Some(20_000)), Some(measured(9_000)));
        assert_eq!(capacity(Some(9_000), Some(8_000)), Some(entered(8_000)));
        assert_eq!(capacity(Some(9_000), Some(9_000)), Some(measured(9_000)));
    }

    #[test]
    fn the_check_warns_past_the_upload_less_its_margin() {
        let all = AudioSelection::all();
        let need = estimate(
            rates(&[160], &all),
            &[sender(1, Protocol::Rtmp), sender(2, Protocol::Rtmps)],
            FanOut::Direct,
        )
        .need;
        // 12 875 kb/s needed. 17 167 kb/s less 25 % is 12 875: it fits,
        // just; one kb/s less and it does not.
        assert_eq!(usable_kbps(17_167), 12_875);
        assert!(matches!(
            check(Some(need.clone()), capacity(None, Some(17_167))),
            UploadCheck::Fits { .. }
        ));
        let tight = check(Some(need.clone()), capacity(None, Some(17_166)));
        let warning = tight.warning().expect("a warning");
        assert_eq!(warning.usable_kbps, 12_874);
        assert_eq!(warning.margin_percent, MARGIN_PERCENT);
        assert!(!warning.exceeds_capacity());
        let over = check(Some(need.clone()), capacity(Some(10_000), Some(50_000)));
        let warning = over.warning().expect("a warning");
        assert!(warning.exceeds_capacity());
        assert_eq!(warning.capacity.source, CapacitySource::Measured);
        // Nothing to compare with: no warning.
        assert_eq!(
            check(Some(need.clone()), None),
            UploadCheck::Unknown {
                need: Some(need),
                capacity: None
            }
        );
        assert!(matches!(
            check(None, capacity(None, Some(1))),
            UploadCheck::Unknown { need: None, .. }
        ));
    }

    #[test]
    fn huge_figures_saturate_rather_than_wrap() {
        let all = AudioSelection::all();
        let rates = StreamRates {
            video_kbps: u32::MAX,
            audio_kbps: &[u32::MAX],
            selection: &all,
            audio_assumed: false,
        };
        let estimate = estimate(
            rates,
            &[sender(1, Protocol::Rtmp), sender(2, Protocol::Rtmp)],
            FanOut::Direct,
        );
        assert_eq!(estimate.need.media_kbps, u32::MAX);
        assert_eq!(estimate.need.total_kbps(), u32::MAX);
        assert_eq!(usable_kbps(u32::MAX), 3_221_225_471);
    }
}
