//! A destination plugin in a stream (ADR-0452): the template
//! `destination`, packaged, signed, installed and run as a process by the
//! real host, is a channel of the real destination and streaming services
//! beside another one, whose server is made by the test.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::in_memory::{InMemoryCredentialStore, InMemoryDestinationRepository};
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::plugin_host::PluginHostPort;
use openrecord_application::ports::streaming::{
    AbortSignal, AudioTrackInfo, LinkStatus, NalFraming, PublishConnection, PublishError,
    PublishTransport, StreamFailure, StreamLayout, StreamPacket, StreamStatusPort, TransportCaps,
    VideoTrackInfo,
};
use openrecord_application::services::destinations::{
    DestinationDraft, DestinationService, PublishTarget,
};
use openrecord_application::services::plugin_catalog::PluginEvents;
use openrecord_application::services::streaming::{
    StreamSession, StreamingConfig, StreamingService,
};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::{PlatformId, PLUGIN};
use openrecord_domain::plugin::PluginId;
use openrecord_domain::stream::{plugin_address, Protocol, ReconnectPolicy};
use openrecord_media_core::{FrameRate, Timestamp};
use openrecord_plugins::destinations::PluginDestinations;
use openrecord_plugins::host::{HostConfig, PackageHost};
use openrecord_plugins::manifest::Target;
use openrecord_plugins::pack::pack;
use openrecord_plugins::runtime::PluginRuntime;
use openrecord_plugins::signature::SigningKey;
use openrecord_plugins::trust::{Publisher, TrustStore};

/// How long a test waits for what must come.
const PATIENCE: Duration = Duration::from_secs(60);

/// Frames between keyframes.
const GOP: usize = 10;

fn publisher() -> SigningKey {
    SigningKey::from_seed(&[44; 32])
}

/// The runtime of a host that holds the template, installed and off, and
/// the plugin's data folder.
fn installed(root: &Path) -> (Arc<PluginRuntime>, PluginId, PathBuf) {
    let description = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../templates/plugins/destination/plugin.json");
    let program = PathBuf::from(env!("CARGO_BIN_EXE_openrecord-plugin-example-destination"));
    let entry = [(Target::current().unwrap(), program)];
    let package = pack(&description, &entry, &root.join("package"), &publisher()).unwrap();
    let trust = TrustStore::new(
        None,
        vec![Publisher {
            name: "Open Record examples".into(),
            key: publisher().public_key(),
            id_prefix: Some("org.openrecord.example.".into()),
        }],
    );
    let config = HostConfig::new(root.join("data"), trust.unwrap());
    #[cfg(windows)]
    let config = config.with_launcher(Arc::new(openrecord_platform::SystemPluginLauncher));
    let host = PackageHost::open(config).unwrap();
    let review = host.review(&package).unwrap();
    let plugin = review.manifest.id.clone();
    let capabilities = review.manifest.capabilities.clone();
    host.install(review, &capabilities).unwrap();
    let data = host.data_folder(&plugin);
    let runtime = PluginRuntime::new(Arc::new(host), Arc::new(PluginEvents::default()));
    (Arc::new(runtime), plugin, data)
}

/// The plugins, and a server that takes everything and counts it.
#[derive(Debug, Default)]
struct Transports {
    plugins: PluginDestinations,
    served: Arc<AtomicUsize>,
}

#[derive(Debug)]
struct Served(Arc<AtomicUsize>);

impl PublishTransport for Transports {
    fn capabilities(&self, protocol: Protocol) -> Option<TransportCaps> {
        self.plugins.capabilities(protocol).or(Some(TransportCaps {
            video: &[VideoCodec::H264],
            audio: &[AudioCodec::Aac],
            max_audio_tracks: 1,
        }))
    }

    fn connect(
        &self,
        target: &PublishTarget,
        layout: &StreamLayout,
        abort: &AbortSignal,
    ) -> Result<Box<dyn PublishConnection>, PublishError> {
        if target.protocol == Protocol::Plugin {
            assert_eq!(target.stream_key, None);
            return self.plugins.connect(target, layout, abort);
        }
        Ok(Box::new(Served(Arc::clone(&self.served))))
    }
}

impl PublishConnection for Served {
    fn send(&mut self, _: &StreamPacket) -> Result<(), PublishError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn service(&mut self) -> Result<(), PublishError> {
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<(), PublishError> {
        Ok(())
    }

    fn bytes_sent(&self) -> u64 {
        0
    }
}

fn layout() -> StreamLayout {
    StreamLayout {
        video: VideoTrackInfo {
            codec: VideoCodec::H264,
            width: 1280,
            height: 720,
            frame_rate: FrameRate { num: 60, den: 1 },
            bitrate_kbps: Some(4000),
            decoder_config: vec![1, 0x64].into(),
            nal_framing: NalFraming::AnnexB,
        },
        audio: vec![AudioTrackInfo {
            codec: AudioCodec::Aac,
            sample_rate: 48_000,
            channels: 2,
            bitrate_kbps: 160,
            decoder_config: vec![0x11, 0x90].into(),
        }],
    }
}

/// The bytes of picture `at`: its number, then whether it is a keyframe.
fn picture(at: usize) -> [u8; 5] {
    let [a, b, c, d] = u32::try_from(at).unwrap().to_be_bytes();
    [a, b, c, d, u8::from(at.is_multiple_of(GOP))]
}

struct Rig {
    root: PathBuf,
    runtime: Arc<PluginRuntime>,
    plugin: PluginId,
    /// Where the template writes the video it gets.
    written: PathBuf,
    transports: Arc<Transports>,
    service: StreamingService,
    destinations: DestinationService,
    channel: DestinationId,
    pushed: usize,
}

impl Rig {
    fn new(name: &str) -> Self {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("destination-of-go-live")
            .join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let (runtime, plugin, data) = installed(&root);
        let destinations = DestinationService::new(
            Arc::new(InMemoryDestinationRepository::default()),
            Arc::new(InMemoryCredentialStore::default()),
        );
        let draft = |platform, protocol, address: String| DestinationDraft {
            platform,
            channel: "nova_plays".into(),
            protocol,
            ingest_url: Some(address),
            enabled: true,
        };
        let to_plugin = draft(
            PLUGIN.platform_id(),
            Protocol::Plugin,
            plugin_address(&plugin),
        );
        let to_server = draft(
            PlatformId::custom(),
            Protocol::Rtmp,
            "rtmp://127.0.0.1/live".into(),
        );
        let channel = destinations.add(&to_plugin, None).unwrap();
        let key = Some(Secret::new("live_key"));
        destinations.add(&to_server, key).unwrap();
        let transports = Arc::new(Transports::default());
        // As in the app, the service is there before the plugins are.
        let service = StreamingService::new(
            Arc::clone(&transports) as Arc<dyn PublishTransport>,
            StreamingConfig {
                reconnect: ReconnectPolicy {
                    initial_delay: Duration::from_millis(50),
                    max_delay: Duration::from_millis(50),
                    max_attempts: u32::MAX,
                },
                idle_interval: Duration::from_millis(20),
                ..StreamingConfig::DEFAULT
            },
        );
        transports.plugins.follow(&runtime);
        Self {
            written: data.join("stream.bin"),
            root,
            runtime,
            plugin,
            transports,
            service,
            destinations,
            channel,
            pushed: 0,
        }
    }

    fn go_live(&self) -> StreamSession {
        let targets = self.destinations.resolve_enabled().unwrap();
        assert_eq!(targets.len(), 2);
        self.service.start(targets, layout()).unwrap()
    }

    fn status(&self) -> LinkStatus {
        let statuses = self.service.statuses();
        let of = |one: &&_| {
            let one: &openrecord_application::ports::streaming::DestinationStatus = one;
            one.destination == self.channel
        };
        statuses.iter().find(of).unwrap().status
    }

    /// Push 60 pictures a second and their sound until `done`.
    fn stream_until(&mut self, session: &StreamSession, done: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + PATIENCE;
        while !done(self) {
            assert!(Instant::now() < deadline, "{:?}", self.service.statuses());
            let time = Timestamp::from_nanos(i64::try_from(self.pushed).unwrap() * 16_666_667);
            let packet = |framing, data: Vec<u8>, is_keyframe| EncodedPacket {
                video_codec: (framing == PacketFraming::AnnexB).then_some(VideoCodec::H264),
                framing,
                data: data.into(),
                pts: time,
                dts: time,
                is_keyframe,
            };
            let keyframe = self.pushed.is_multiple_of(GOP);
            let bytes = picture(self.pushed).to_vec();
            session.push(StreamPacket::video(packet(
                PacketFraming::AnnexB,
                bytes,
                keyframe,
            )));
            session.push(StreamPacket::audio(
                0,
                packet(PacketFraming::Raw, vec![9; 40], true),
            ));
            self.pushed += 1;
            std::thread::sleep(Duration::from_millis(16));
        }
    }

    fn served(&self) -> usize {
        self.transports.served.load(Ordering::SeqCst)
    }

    /// The numbers of the pictures the plugin wrote.
    fn pictures(&self) -> Vec<usize> {
        let written = std::fs::read(&self.written).unwrap_or_default();
        let (pictures, _) = written.as_chunks::<5>();
        pictures
            .iter()
            .map(|[a, b, c, d, _]| u32::from_be_bytes([*a, *b, *c, *d]) as usize)
            .collect()
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.runtime.shut_down();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn is_live(rig: &Rig) -> bool {
    matches!(rig.status(), LinkStatus::Live { .. })
}

/// `pictures` start at a keyframe and miss none.
fn assert_whole(pictures: &[usize]) {
    assert!(pictures[0].is_multiple_of(GOP), "{pictures:?}");
    let all: Vec<usize> = (pictures[0]..).take(pictures.len()).collect();
    assert_eq!(pictures, all);
}

#[test]
fn a_destination_plugin_takes_the_stream_while_it_runs_and_holds_back_no_other_channel() {
    let mut rig = Rig::new("live");
    let session = rig.go_live();

    // Off, it is tried again, and the other channel has the stream.
    rig.stream_until(&session, |rig| {
        let off = matches!(
            rig.status(),
            LinkStatus::Reconnecting {
                reason: StreamFailure::PluginNotRunning,
                ..
            }
        );
        off && rig.served() > 20
    });

    // Turned on, it takes the stream from a keyframe on.
    rig.runtime.set_enabled(&rig.plugin, true).unwrap();
    rig.stream_until(&session, |rig| is_live(rig) && rig.pictures().len() > 30);
    assert_whole(&rig.pictures());

    // Turned off in the middle, it alone leaves the air.
    rig.runtime.set_enabled(&rig.plugin, false).unwrap();
    rig.stream_until(&session, |rig| !is_live(rig));
    let served = rig.served();
    rig.stream_until(&session, |rig| rig.served() > served + 60);

    // On again, it takes a stream of its own, written over the first.
    let begun = rig.pushed;
    rig.runtime.set_enabled(&rig.plugin, true).unwrap();
    rig.stream_until(&session, |rig| {
        let pictures = rig.pictures();
        is_live(rig) && pictures.len() > 30 && pictures[0] >= begun
    });

    // The end of the stream reaches it, after the last picture.
    session.stop();
    assert_eq!(rig.status(), LinkStatus::Stopped);
    let deadline = Instant::now() + PATIENCE;
    while rig.pictures().last() != Some(&(rig.pushed - 1)) {
        assert!(Instant::now() < deadline, "{:?}", rig.pictures().last());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_whole(&rig.pictures());
}
