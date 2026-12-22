//! Opus, FLAC and PCM tracks in a recording (TASK.md 7.4b, ADR-0226,
//! ADR-0310).
//!
//! A recorded track's codec is the routing's choice
//! ([`AudioCodecChoice`]): AAC-LC, Opus, or a lossless codec in a sample
//! format, FLAC of 16 or 24-bit samples and PCM of 16 or 24-bit integers
//! or 32-bit floats. The encoding port knows the codec only
//! ([`AudioCodec`]); the sample format is the backend's, so the plan
//! keeps a backend for each Opus or lossless track
//! ([`AudioRecordingPlan::backend_of`](super::AudioRecordingPlan::backend_of)),
//! which the composition root resolves
//! ([`AudioRecordingPlan::from_routing_with`](super::AudioRecordingPlan::from_routing_with)).
//!
//! Matroska is the one container that takes the lossless ones (ADR-0070,
//! ADR-0098); MP4, Matroska and WebM take Opus. A recording in another
//! container is refused before anything opens, with the sentence that
//! names the codec and the container. A stream carries neither: a
//! streamed mix that is recorded in Opus, FLAC or PCM gets an AAC track of
//! its own.

use openrecord_domain::audio_routing::AudioCodecChoice;

use crate::ports::encoding::AudioCodec;

/// The encoding port's codec of a recorded track's codec choice: AAC,
/// Opus, FLAC or PCM. `None` for a codec this layer does not know.
#[must_use]
pub fn port_codec(choice: AudioCodecChoice) -> Option<AudioCodec> {
    match choice {
        AudioCodecChoice::AacLc => Some(AudioCodec::Aac),
        AudioCodecChoice::Opus => Some(AudioCodec::Opus),
        AudioCodecChoice::Flac16 | AudioCodecChoice::Flac24 => Some(AudioCodec::Flac),
        AudioCodecChoice::Pcm16 | AudioCodecChoice::Pcm24 | AudioCodecChoice::PcmF32 => {
            Some(AudioCodec::Pcm)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::audio_routing::{
        default_document, validate, MixRef, RoutingDocument, TrackEncoding,
    };
    use openrecord_media_core::ChannelLayout;

    use super::*;
    use crate::ports::audio_engine::TapId;
    use crate::ports::encoding::BackendId;
    use crate::services::audio_plan::outputs::add_stream_outputs;
    use crate::services::recording_audio::{
        AudioRecordingPlan, AAC_FRAME_SAMPLES, STREAM_BITRATE_KBPS,
    };

    /// The backends a composition root would give: one per codec and
    /// sample size, with the packet sizes of the in-repo encoders.
    fn lossless(codec: AudioCodec, bits: u32) -> Option<(BackendId, u32)> {
        let (name, samples) = match (codec, bits) {
            (AudioCodec::Flac, 16 | 24) => ("flac", 4096),
            (AudioCodec::Pcm, 16 | 24 | 32) => ("pcm", 1024),
            (AudioCodec::Opus, 0) => ("opus", 960),
            _ => return None,
        };
        Some((BackendId::new(format!("test.{name}.{bits}")), samples))
    }

    /// The default document with its first recorded tracks set to
    /// `codecs`, each at its codec's bitrate for its layout.
    fn document_with(codecs: &[AudioCodecChoice]) -> RoutingDocument {
        let mut document = default_document();
        assert!(document.routes.recording.len() >= codecs.len());
        for (index, &codec) in codecs.iter().enumerate() {
            let track = document.routes.recording[index].track;
            let layout = document.track(track).unwrap().layout;
            document.routes.recording[index].encoding = TrackEncoding {
                codec,
                bitrate_kbps: codec.default_bitrate_kbps(layout).unwrap(),
            };
        }
        document
    }

    fn plan(document: &RoutingDocument) -> AudioRecordingPlan {
        AudioRecordingPlan::from_routing_with(
            &validate(document).unwrap(),
            BackendId::new("test.aac"),
            &lossless,
        )
        .unwrap()
    }

    #[test]
    fn every_codec_choice_has_a_port_codec() {
        for (choice, codec) in [
            (AudioCodecChoice::AacLc, AudioCodec::Aac),
            (AudioCodecChoice::Opus, AudioCodec::Opus),
            (AudioCodecChoice::Flac16, AudioCodec::Flac),
            (AudioCodecChoice::Flac24, AudioCodec::Flac),
            (AudioCodecChoice::Pcm16, AudioCodec::Pcm),
            (AudioCodecChoice::Pcm24, AudioCodec::Pcm),
            (AudioCodecChoice::PcmF32, AudioCodec::Pcm),
        ] {
            assert_eq!(port_codec(choice), Some(codec), "{choice:?}");
        }
    }

    #[test]
    fn lossless_tracks_name_their_backend_and_packet_size() {
        let codecs = [
            AudioCodecChoice::Flac24,
            AudioCodecChoice::Pcm16,
            AudioCodecChoice::AacLc,
        ];
        let document = document_with(&codecs);
        let planned = plan(&document);
        planned.validate().unwrap();
        let first = &planned.tracks[0];
        assert_eq!(first.encoder.codec, AudioCodec::Flac);
        assert_eq!(planned.backend_of(first), &BackendId::new("test.flac.24"));
        assert_eq!(first.frame_samples, 4096);
        // Stereo 24-bit at 48 kHz: the PCM rate, which FLAC stays under.
        assert_eq!(first.encoder.bitrate_kbps, 2304);
        let second = &planned.tracks[1];
        assert_eq!(second.encoder.codec, AudioCodec::Pcm);
        assert_eq!(planned.backend_of(second), &BackendId::new("test.pcm.16"));
        assert_eq!(second.frame_samples, 1024);
        let third = &planned.tracks[2];
        assert_eq!(third.encoder.codec, AudioCodec::Aac);
        assert_eq!(planned.backend_of(third), &BackendId::new("test.aac"));
        assert_eq!(third.frame_samples, AAC_FRAME_SAMPLES);
        let container = planned.container_track(0, None, 0);
        assert_eq!(container.codec, AudioCodec::Flac);
        assert_eq!(container.frame_samples, 4096);
        assert_eq!(container.priming_samples, 0);
        // A lossless track the plan has no backend for falls back on the
        // plan's, whose encoder refuses the codec when it opens.
        let mut orphan = planned.clone();
        orphan.track_backends.clear();
        assert_eq!(orphan.backend_of(first), &orphan.backend);

        // Without a lossless backend the plan names the codec it lacks.
        let refused =
            AudioRecordingPlan::from_routing(&validate(&document).unwrap(), BackendId::new("aac"));
        assert_eq!(
            refused.unwrap_err(),
            "no audio encoder for FLAC 24-bit".to_owned()
        );
        let none = AudioRecordingPlan::from_routing_with(
            &validate(&document_with(&[AudioCodecChoice::PcmF32])).unwrap(),
            BackendId::new("aac"),
            &|_, _| None,
        );
        assert_eq!(
            none.unwrap_err(),
            "no audio encoder for PCM 32-bit float".to_owned()
        );
    }

    #[test]
    fn an_opus_track_names_its_backend_packets_and_bitrate() {
        let document = document_with(&[AudioCodecChoice::Opus, AudioCodecChoice::AacLc]);
        let planned = plan(&document);
        planned.validate().unwrap();
        let opus = &planned.tracks[0];
        assert_eq!(opus.encoder.codec, AudioCodec::Opus);
        assert_eq!(opus.encoder.bitrate_kbps, 160);
        assert_eq!(opus.frame_samples, 960);
        assert_eq!(planned.backend_of(opus), &BackendId::new("test.opus.0"));
        assert_eq!(planned.backend_of(&planned.tracks[1]), &planned.backend);
        // The record and the pre-skip its encoder gives reach the file.
        let container = planned.container_track(0, Some(bytes::Bytes::from_static(b"x")), 312);
        assert_eq!(container.codec, AudioCodec::Opus);
        assert_eq!(
            (container.frame_samples, container.priming_samples),
            (960, 312)
        );

        // A bitrate the codec is not offered at is refused before any
        // encoder opens, and the track is named.
        let mut wrong = planned.clone();
        wrong.tracks[0].encoder.bitrate_kbps = 1_000;
        let refused = wrong.validate().unwrap_err();
        assert!(
            refused.contains("which Opus does not accept for stereo"),
            "{refused}"
        );

        // Without a backend for it the plan names the codec it lacks.
        let refused =
            AudioRecordingPlan::from_routing(&validate(&document).unwrap(), BackendId::new("aac"));
        assert_eq!(refused.unwrap_err(), "no audio encoder for Opus".to_owned());
    }

    #[test]
    fn a_stream_never_carries_an_opus_track() {
        // The transports take AAC: the streamed mix recorded in Opus gets
        // an AAC track of its own on the same tap.
        let mut document = document_with(&[AudioCodecChoice::Opus]);
        let first = document.routes.recording[0].track;
        document.routes.streaming = Some(MixRef::Track(first));
        let mut planned = plan(&document);
        let streamed = planned.add_stream(&validate(&document).unwrap()).unwrap();
        let stream = &planned.tracks[streamed];
        assert_eq!(stream.tap, TapId::Track(first));
        assert_eq!(stream.encoder.codec, AudioCodec::Aac);
        assert_eq!(planned.backend_of(stream), &planned.backend);
        assert!(!planned.tracks[0].streamable());
        planned.validate().unwrap();
    }

    #[test]
    fn a_lossless_track_takes_every_layout() {
        let mut document = document_with(&[AudioCodecChoice::Flac16]);
        let track = document.routes.recording[0].track;
        let command = document
            .set_track_layout_command(track, ChannelLayout::SevenPointOne)
            .unwrap();
        command.apply(&mut document).unwrap();
        // The bitrate followed the layout: 16 bits x 8 channels x 48 kHz.
        assert_eq!(document.routes.recording[0].encoding.bitrate_kbps, 6144);
        let planned = plan(&document);
        assert_eq!(planned.tracks[0].encoder.channels, 8);
        planned.validate().unwrap();
    }

    #[test]
    fn a_stream_never_carries_a_lossless_track() {
        // The streamed mix is a track recorded in FLAC: an AAC track of
        // its own reads the same tap.
        let mut document = document_with(&[AudioCodecChoice::Flac24]);
        let first = document.routes.recording[0].track;
        document.routes.streaming = Some(MixRef::Track(first));
        let recorded = document.routes.recording.len();
        let mut planned = plan(&document);
        let streamed = planned.add_stream(&validate(&document).unwrap()).unwrap();
        assert_eq!(streamed, recorded);
        let stream = &planned.tracks[streamed];
        assert_eq!(stream.tap, TapId::Track(first));
        assert_eq!(stream.encoder.codec, AudioCodec::Aac);
        assert_eq!(stream.encoder.bitrate_kbps, STREAM_BITRATE_KBPS);
        assert_eq!(planned.backend_of(stream), &planned.backend);
        assert!(stream.streamable());
        assert!(!planned.tracks[0].streamable());
        planned.validate().unwrap();

        // No streaming mix and a lossless default track: the same.
        document.routes.streaming = None;
        let mut planned = plan(&document);
        assert!(planned.tracks[0].default);
        let streamed = planned.add_stream(&validate(&document).unwrap()).unwrap();
        assert_eq!(planned.tracks[streamed].tap, TapId::Track(first));
        assert_eq!(planned.tracks[streamed].encoder.codec, AudioCodec::Aac);

        // A destination's stream: the VOD track recorded in PCM is
        // streamed through an AAC track too.
        let mut document = document_with(&[AudioCodecChoice::AacLc, AudioCodecChoice::Pcm24]);
        let second = document.routes.recording[1].track;
        document.routes.vod = Some(second);
        let mut planned = plan(&document);
        let audio = add_stream_outputs(&mut planned, &validate(&document).unwrap());
        for index in &audio.tracks {
            assert_eq!(planned.tracks[*index].encoder.codec, AudioCodec::Aac);
        }
        assert!(audio
            .tracks
            .iter()
            .any(|index| planned.tracks[*index].tap == TapId::Track(second)));
        planned.validate().unwrap();
    }
}
