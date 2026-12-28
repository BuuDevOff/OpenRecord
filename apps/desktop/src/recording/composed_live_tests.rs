//! Go Live with an Instant Delay as the app puts it together (ADR-0002,
//! ADR-0258): [`crate::go_live`] itself, over a server that decodes what
//! it is sent. A part left out there fails here, whatever its own tests
//! say.
//!
//! The scenes are colours composed by WARP and encoded in software; no
//! audio device, display or hardware encoder is opened, and the streams
//! end in this process.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::decoding::{DecodedVideo, VideoDecoder, VideoDecoding};
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::encoding::{AudioCodec, VideoCodec};
use openrecord_application::ports::instant_delay::DelayCommand;
use openrecord_application::ports::live::GoLive;
use openrecord_application::ports::preferences::{
    DelayEffectsPreferences, DelayFiller, DelayPlanPreferences, DelayPolicyPreferences,
    DelayProfile, DestinationDelaySetting, PreferencesStore,
};
use openrecord_application::ports::streaming::{
    AbortSignal, PublishConnection, PublishError, PublishTransport, StreamLayout, StreamPacket,
    Track, TransportCaps,
};
use openrecord_application::services::destinations::{DestinationDraft, PublishTarget};
use openrecord_application::services::live::LiveService;
use openrecord_application::services::streaming::{StreamingConfig, StreamingService};
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::source::SourceKind;
use openrecord_domain::stream::delay::state::OutputState;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_domain::stream::Protocol;
use openrecord_encoding::media_foundation::MediaFoundationDecoding;
use openrecord_media_core::{ColorSpace, MediaClock, SystemMediaClock, VideoFrame};
use openrecord_ui::UiServices;

use super::system::system_encoder_tests::{corners, program_with, wait_for, Scratch, SCENE_LUMA};
use super::{folder_service, Program};
use crate::sound::{AppAudio, AudioEncoders, NoSound};

fn no_sound() -> Arc<AppAudio> {
    let sound = AppAudio::unavailable(NoSound::NoDevices, AudioEncoders::platform());
    Arc::new(sound)
}

/// A picture a viewer saw: when it came, and the luma near its corner.
type Seen = (Instant, u8);

/// A platform that shows what it receives: every picture is decoded as it
/// comes, and nothing leaves the process.
#[derive(Debug, Clone, Default)]
struct Viewer {
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Viewer {
    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    /// When the first picture whose corner is about `luma` came.
    fn first(&self, luma: u8) -> Option<Instant> {
        let seen = self.seen();
        let found = seen.iter().find(|(_, shown)| shown.abs_diff(luma) <= 6);
        found.map(|(at, _)| *at)
    }
}

impl PublishTransport for Viewer {
    fn capabilities(&self, protocol: Protocol) -> Option<TransportCaps> {
        const CAPS: TransportCaps = TransportCaps {
            video: &[VideoCodec::H264],
            audio: &[AudioCodec::Aac],
            max_audio_tracks: 1,
        };
        matches!(protocol, Protocol::Rtmp).then_some(CAPS)
    }

    fn connect(
        &self,
        _target: &PublishTarget,
        layout: &StreamLayout,
        _abort: &AbortSignal,
    ) -> Result<Box<dyn PublishConnection>, PublishError> {
        let video = &layout.video;
        let decoder = MediaFoundationDecoding
            .open(&DecodedVideo {
                codec: video.codec,
                width: video.width,
                height: video.height,
                frame_rate: video.frame_rate,
                color_space: ColorSpace::BT709_SDR,
                codec_config: Some(video.decoder_config.clone()),
            })
            .expect("a decoder comes with the encoder");
        Ok(Box::new(Watching {
            seen: Arc::clone(&self.seen),
            decoder,
            bytes: 0,
        }))
    }
}

#[derive(Debug)]
struct Watching {
    seen: Arc<Mutex<Vec<Seen>>>,
    decoder: Box<dyn VideoDecoder>,
    bytes: u64,
}

impl PublishConnection for Watching {
    fn send(&mut self, packet: &StreamPacket) -> Result<(), PublishError> {
        self.bytes += packet.packet.data.len() as u64;
        if packet.track == Track::Video {
            let mut pictures: Vec<VideoFrame> = Vec::new();
            self.decoder.feed(&packet.packet).expect("it decodes");
            self.decoder.drain(&mut pictures).expect("it decodes");
            let mut seen = self.seen.lock().unwrap();
            seen.extend(
                pictures
                    .iter()
                    .map(|shown| (Instant::now(), corners(shown)[0])),
            );
        }
        Ok(())
    }

    fn service(&mut self) -> Result<(), PublishError> {
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<(), PublishError> {
        Ok(())
    }

    fn bytes_sent(&self) -> u64 {
        self.bytes
    }
}

/// Go Live as the app makes it, to one custom server a [`Viewer`] stands
/// for, the scene of [`program_with`] on air.
struct OnAir {
    live: Arc<LiveService>,
    services: UiServices,
    viewer: Viewer,
    server: DestinationId,
    _program: Program,
    _scratch: Scratch,
}

/// `None` where Windows has no software H.264 encoder.
fn on_air(test: &str) -> Option<OnAir> {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let program = Program::over(program_with(test, None, &clock)?);
    let scratch = Scratch::new(test);
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    preferences.save_delay_folder(Some(&scratch.0)).unwrap();
    let folder = folder_service(Arc::clone(&preferences) as _, Some(scratch.0.clone()), None);
    let clips = crate::delay_clips::DelayClips::new(
        Arc::new(program.replay_saver(folder, preferences.as_ref())),
        Arc::default(),
        Box::new(|_| {}),
    );
    let mut services = UiServices::in_memory();
    services.preferences = preferences;
    let mut services = services.with_destination_service();
    // Go Live asks for a scene (ADR-0411); the program has one of its own.
    services.scenes.service.add_scene(Some("On air")).unwrap();
    let draft = DestinationDraft {
        platform: PlatformId::custom(),
        channel: "test".to_owned(),
        protocol: Protocol::Rtmp,
        ingest_url: Some("rtmp://127.0.0.1:9/live".to_owned()),
        enabled: true,
    };
    let key = Some(Secret::new("test-key"));
    let server = services.destination_service.add(&draft, key).unwrap();
    let viewer = Viewer::default();
    let shown_to = viewer.clone();
    let live = crate::go_live(
        &mut services,
        &program,
        &no_sound(),
        &clock,
        None,
        Arc::new(clips),
        move || StreamingService::new(Arc::new(shown_to.clone()), StreamingConfig::DEFAULT),
    );
    Some(OnAir {
        live,
        services,
        viewer,
        server,
        _program: program,
        _scratch: scratch,
    })
}

fn seconds(seconds: u32) -> StreamDelay {
    StreamDelay::from_seconds(seconds).unwrap()
}

/// The delay of the quick control, and the minimum of Competitive
/// Protection for a server it covers: no picture of the scene is seen
/// before it is that old, and the scene is seen then. Only a lower bound is
/// measured, which a busy machine keeps.
#[test]
fn a_delay_set_in_the_app_holds_back_what_its_go_live_streams() {
    const DELAY: u32 = 3;
    type Choose = fn(&OnAir);
    let choices: [(&str, Choose); 2] = [
        ("the quick control", |on_air| {
            let control = on_air.services.instant_delay.as_ref().unwrap();
            let target = DelayCommand::Target(seconds(DELAY));
            control.command(target, false).expect("the delay is set");
        }),
        ("competitive protection", |on_air| {
            let mut plan = DelayPlanPreferences {
                minimum: seconds(DELAY),
                ..DelayPlanPreferences::DEFAULT
            };
            assert!(plan.set(DestinationDelaySetting {
                protected: Some(true),
                ..DestinationDelaySetting::unset(on_air.server)
            }));
            on_air.services.preferences.save_delay_plan(&plan).unwrap();
        }),
    ];
    for (name, choose) in choices {
        let Some(on_air) = on_air("delayed-go-live") else {
            return;
        };
        choose(&on_air);
        let began = Instant::now();
        assert_eq!(on_air.live.start(), Ok(1), "{name}");
        wait_for("a picture of the scene", || {
            on_air.viewer.first(SCENE_LUMA).is_some()
        });
        let after = on_air.viewer.first(SCENE_LUMA).unwrap() - began;
        assert!(
            after >= Duration::from_secs(DELAY.into()),
            "{name}: the scene was seen {after:?} after the start"
        );
        // The control the app shows is that of this stream.
        let control = on_air.services.instant_delay.as_ref().unwrap();
        wait_for("the control to say the stream is delayed", || {
            control.readout().state.output == OutputState::Delayed
        });
        on_air.live.stop().expect("the stream stops");
    }
}

/// While a long delay builds, viewers see the emergency slate, or the
/// scene the user chose to fill it, and nothing of the scene on air.
#[test]
fn a_stream_whose_delay_builds_shows_the_slate_or_the_chosen_scene() {
    const DELAY: u32 = 120;
    const WHITE_LUMA: u8 = 235;
    for filled in [false, true] {
        let Some(on_air) = on_air("filled-go-live") else {
            return;
        };
        let preferences = &on_air.services.preferences;
        if filled {
            let scenes = &on_air.services.scenes.service;
            let scene = scenes.add_scene(Some("Soon")).unwrap();
            let white = SourceKind::Color {
                rgba: 0xffff_ffff,
                size: Size::new(1920, 1080),
            };
            scenes.add_source(scene, white, None).unwrap();
            // The profile that lets a clip be made.
            let policy = DelayPolicyPreferences {
                profile: DelayProfile::Balanced,
                ..DelayPolicyPreferences::DEFAULT
            };
            preferences.save_delay_policy(policy).unwrap();
            let effects = DelayEffectsPreferences {
                filler: DelayFiller::Scene {
                    scene,
                    collection: None,
                },
                ..DelayEffectsPreferences::DEFAULT
            };
            preferences.save_delay_effects(&effects).unwrap();
        }
        let control = on_air.services.instant_delay.as_ref().unwrap();
        let target = DelayCommand::Target(seconds(DELAY));
        control.command(target, false).expect("the delay is set");
        let began = Instant::now();
        assert_eq!(on_air.live.start(), Ok(1));
        let viewer = &on_air.viewer;
        if filled {
            wait_for("the scene chosen", || viewer.first(WHITE_LUMA).is_some());
        } else {
            wait_for("the slate", || !viewer.seen().is_empty());
        }
        if let Some(leaked) = viewer.first(SCENE_LUMA) {
            let after = leaked - began;
            assert!(
                after >= Duration::from_secs(DELAY.into()),
                "seen {after:?} after"
            );
        }
        on_air.live.stop().expect("the stream stops");
    }
}
