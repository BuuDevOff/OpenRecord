//! The Opus tracks of destinations that take no AAC (TASK.md 9.2c;
//! ADR-0312).
//!
//! WHIP carries Opus audio, every other protocol of the app AAC. A
//! destination over WHIP publishes the mix it would publish in AAC,
//! encoded once more in Opus: destinations that share a mix share its
//! Opus track. Only the first mix is encoded so, since WebRTC carries one
//! audio track; the VOD track is not for these destinations.

use openrecord_domain::audio_routing::AudioCodecChoice;
use openrecord_domain::ids::DestinationId;

use super::outputs::StreamAudio;
use crate::ports::audio_engine::ENGINE_SAMPLE_RATE;
use crate::ports::encoding::{AudioCodec, AudioEncoderConfig, BackendId};
use crate::services::recording_audio::{layout_of, AudioRecordingPlan, AudioTrackPlan};

/// Samples per channel in one Opus packet: 20 ms, what WebRTC receivers
/// expect.
pub const OPUS_FRAME_SAMPLES: u32 = 960;

/// Bitrate of an Opus track of a stream: that of its AAC tracks.
const OPUS_KBPS: u32 = 160;

/// Give each of `destinations` its first mix in Opus, encoded by
/// `backend`, in place of what it publishes in `audio`. The plan never
/// grows past `max_tracks`: a destination there is no room for keeps its
/// AAC selection, which its transport refuses, and is returned.
#[must_use]
pub fn add_opus_outputs(
    plan: &mut AudioRecordingPlan,
    audio: &mut StreamAudio,
    destinations: &[DestinationId],
    backend: &BackendId,
    max_tracks: usize,
) -> Vec<DestinationId> {
    let mut left_out = Vec::new();
    for destination in destinations {
        let first = audio.selection(*destination).first().copied();
        let Some(source) = first.and_then(|index| audio.plan_track(index)) else {
            // No sound at all, or none that can be streamed.
            continue;
        };
        let Some(track) = opus_track(plan, source, backend, max_tracks) else {
            left_out.push(*destination);
            continue;
        };
        let place = audio
            .tracks
            .iter()
            .position(|streamed| *streamed == track)
            .unwrap_or_else(|| {
                audio.tracks.push(track);
                audio.tracks.len() - 1
            });
        let selection = vec![u8::try_from(place).unwrap_or(u8::MAX)];
        match audio
            .destinations
            .iter_mut()
            .find(|(id, _)| id == destination)
        {
            Some((_, own)) => *own = selection,
            None => audio.destinations.push((*destination, selection)),
        }
    }
    left_out
}

/// Encode every AAC track of `plan` in Opus, by `backend`: for a computer
/// without an AAC encoder (ADR-0424). A track keeps its mix and its
/// channels, and gets the bitrate of Opus nearest to its own.
pub fn replace_aac(plan: &mut AudioRecordingPlan, backend: &BackendId) {
    let mut replaced = false;
    for track in &mut plan.tracks {
        if track.encoder.codec != AudioCodec::Aac {
            continue;
        }
        replaced = true;
        track.encoder.codec = AudioCodec::Opus;
        track.frame_samples = OPUS_FRAME_SAMPLES;
        // A track no codec takes keeps its bitrate, and the plan is refused.
        let wanted = track.encoder.bitrate_kbps;
        if let Some(nearest) = layout_of(track.encoder.channels).and_then(|layout| {
            let taken = AudioCodecChoice::Opus.bitrates_kbps(layout).iter();
            taken.min_by_key(|kbps| kbps.abs_diff(wanted))
        }) {
            track.encoder.bitrate_kbps = *nearest;
        }
    }
    if replaced {
        plan.opus_backend = Some(backend.clone());
    }
}

/// The plan track that encodes the mix of track `source` in Opus, added
/// when there is none yet.
fn opus_track(
    plan: &mut AudioRecordingPlan,
    source: usize,
    backend: &BackendId,
    max_tracks: usize,
) -> Option<usize> {
    let AudioTrackPlan {
        tap,
        name,
        language,
        encoder,
        ..
    } = plan.tracks[source].clone();
    let encoder = AudioEncoderConfig {
        codec: AudioCodec::Opus,
        sample_rate: ENGINE_SAMPLE_RATE,
        channels: encoder.channels,
        bitrate_kbps: OPUS_KBPS,
    };
    let same = plan.tracks.iter().position(|track| {
        track.tap == tap
            && track.encoder.codec == AudioCodec::Opus
            && track.encoder.bitrate_kbps == OPUS_KBPS
    });
    if same.is_some() {
        return same;
    }
    if plan.tracks.len() >= max_tracks {
        return None;
    }
    plan.opus_backend = Some(backend.clone());
    plan.tracks.push(AudioTrackPlan {
        tap,
        name,
        language,
        default: false,
        encoder,
        frame_samples: OPUS_FRAME_SAMPLES,
    });
    Some(plan.tracks.len() - 1)
}

#[cfg(test)]
mod tests {
    use openrecord_domain::audio_routing::{
        default_document, validate, CustomMixEntry, DestinationMix, RoutingDocument, TapPoint,
    };

    use super::super::outputs::add_stream_outputs;
    use super::*;

    fn id(raw: u64) -> DestinationId {
        DestinationId::from_raw(raw)
    }

    fn backend() -> BackendId {
        BackendId::new("test.opus")
    }

    fn planned(document: &RoutingDocument) -> (AudioRecordingPlan, StreamAudio) {
        let routing = validate(document).unwrap();
        let mut plan = AudioRecordingPlan::from_routing(&routing, BackendId::new("aac")).unwrap();
        let audio = add_stream_outputs(&mut plan, &routing);
        (plan, audio)
    }

    fn own_mix(document: &RoutingDocument) -> DestinationMix {
        DestinationMix::Custom(vec![CustomMixEntry {
            input: document.inputs[0].id,
            gain: 1.0,
            muted: false,
            tap: TapPoint::PostFader,
        }])
    }

    #[test]
    fn whip_destinations_share_the_opus_track_of_the_mix_they_share() {
        let mut document = default_document();
        let own = own_mix(&document);
        document.routes.destination_mixes = vec![(id(3), own)];
        let (mut plan, mut audio) = planned(&document);
        let aac = plan.tracks.len();
        let streaming = plan.tracks[audio.streaming.unwrap()].tap;
        let rtmp = audio.selection(id(9)).to_vec();

        let left_out = add_opus_outputs(
            &mut plan,
            &mut audio,
            &[id(1), id(2), id(3)],
            &backend(),
            16,
        );
        assert_eq!(left_out, []);
        plan.validate().unwrap();
        assert_eq!(plan.tracks.len(), aac + 2, "one per mix, not per channel");
        assert_eq!(audio.selection(id(1)), audio.selection(id(2)));
        for (destination, tap) in [
            (id(1), streaming),
            (id(3), crate::ports::audio_engine::TapId::Destination(id(3))),
        ] {
            let [index] = *audio.selection(destination) else {
                panic!("one track for {destination:?}");
            };
            let track = &plan.tracks[audio.plan_track(index).unwrap()];
            assert_eq!((track.tap, track.encoder.codec), (tap, AudioCodec::Opus));
            assert_eq!(track.frame_samples, OPUS_FRAME_SAMPLES);
            assert_eq!(plan.backend_of(track), &backend());
            assert!(!track.default);
        }
        // Every other destination publishes what it did, in AAC.
        assert_eq!(audio.selection(id(9)), rtmp);
        for track in &plan.tracks[..aac] {
            assert_ne!(plan.backend_of(track), &backend());
        }
    }

    #[test]
    fn without_an_aac_encoder_every_track_is_encoded_in_opus() {
        let mut document = default_document();
        document.routes.recording.truncate(2);
        for (route, kbps) in document.routes.recording.iter_mut().zip([192, 320]) {
            route.encoding.bitrate_kbps = kbps;
        }
        let (mut plan, audio) = planned(&document);
        let before = plan.clone();
        replace_aac(&mut plan, &backend());
        plan.validate().unwrap();
        assert_eq!(plan.tracks.len(), before.tracks.len());
        for (track, was) in plan.tracks.iter().zip(&before.tracks) {
            assert_eq!(track.encoder.codec, AudioCodec::Opus);
            assert_eq!(track.frame_samples, OPUS_FRAME_SAMPLES);
            assert_eq!(plan.backend_of(track), &backend());
            assert_eq!((track.tap, &track.name), (was.tap, &was.name));
            assert_eq!(track.encoder.channels, was.encoder.channels);
        }
        assert_eq!(plan.tracks[0].encoder.bitrate_kbps, 192);
        assert_eq!(plan.tracks[1].encoder.bitrate_kbps, 256, "Opus's most");
        // A stream still carries its mix, for the destinations that take it.
        assert!(audio.streaming.is_some());
    }

    #[test]
    fn a_full_plan_leaves_the_destination_out_and_says_so() {
        let (mut plan, mut audio) = planned(&default_document());
        let before = audio.clone();
        let full = plan.tracks.len();
        let left_out = add_opus_outputs(&mut plan, &mut audio, &[id(1)], &backend(), full);
        assert_eq!(left_out, [id(1)]);
        assert_eq!((plan.tracks.len(), audio), (full, before));
        assert_eq!(plan.opus_backend, None);
    }

    #[test]
    fn a_stream_without_sound_gets_no_opus_track() {
        let (mut plan, _) = planned(&default_document());
        let tracks = plan.tracks.len();
        let mut silent = StreamAudio::default();
        let left_out = add_opus_outputs(&mut plan, &mut silent, &[id(1)], &backend(), 16);
        assert_eq!(left_out, []);
        assert_eq!(
            (plan.tracks.len(), silent),
            (tracks, StreamAudio::default())
        );
    }
}
