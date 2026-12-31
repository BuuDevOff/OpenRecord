//! The application's audio engine and what recordings take from it
//! (ADR-0074).
//!
//! - [`AppAudio::start`] starts the real-time engine (ADR-0019) once, on
//!   a thread of its own, and gives it the saved routing: the
//!   [`AudioRoutingService`] over `audio-routing.json` when it loaded,
//!   the default routing otherwise. Both start with Desktop Audio only,
//!   loopback of the default render endpoint; a microphone is opened only
//!   when the user's routing has one (ADR-0019, ADR-0021).
//! - [`AppAudio::recording_audio`] gives a recording the tracks the
//!   routing records, read from the running engine's taps and encoded by
//!   the shared encoder hub (ADR-0022), or why the recording has no
//!   sound ([`NoSound`]): the recording then starts without audio.
//! - The Monitor bus plays on its monitoring device only while the user
//!   monitors an input, and each device output on the device chosen for
//!   it while it hears one, through [`MonitorOutputs`] (ADR-0254,
//!   ADR-0323): every
//!   plan the routing sends is guarded against feedback first, and the
//!   output follows the monitoring device and the default device.
//! - Settings > Audio reads each input's device and sets its buffer size
//!   through [`AppAudio::device_settings`] (ADR-0285): the sizes kept are
//!   asked of the engine once it runs, before the routing opens a stream.
//! - [`AppAudio::stop`] closes the monitor output, then stops the engine
//!   and every device stream, once, at exit, after the last recording
//!   stopped.
//!
//! The engine stamps its blocks on the media clock it is given, which
//! must be the clock of the recordings that read it.

// Only the Windows launcher records sound so far; elsewhere every
// recording is refused and the engine is not started.
#![cfg_attr(not(windows), allow(dead_code))]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError, TryLockError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use openrecord_application::ports::audio::{AudioDeviceBackend, RealtimeThreads};
use openrecord_application::ports::audio_device_settings::buffer_sizes::BufferSizeStore;
use openrecord_application::ports::audio_device_settings::{
    AudioDeviceSettings, NoAudioDeviceSettings, NoPlaybackDevices, PlaybackDevices,
};
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, AudioMeterSource, MeterReading, MeterTarget,
};
use openrecord_application::ports::audio_inputs::{AudioInputOffers, NoAudioInputOffers};
use openrecord_application::ports::audio_meters::{AudioMeterLevels, MeterLevels};
use openrecord_application::ports::encoding::{AudioCodec, BackendId, EncodingPort};
use openrecord_application::ports::recorder::{kept_codecs, RecordedTracks};
use openrecord_application::services::audio_encode_hub::AudioEncodeHub;
use openrecord_application::services::audio_inputs::BackendInputOffers;
use openrecord_application::services::audio_plan::build_plan;
use openrecord_application::services::audio_plan::opus_outputs::replace_aac;
use openrecord_application::services::audio_plan::outputs::{
    add_delayed_parts, add_stream_outputs, StreamAudio,
};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::delay_live_audio::kept_lane::KeptMix;
use openrecord_application::services::monitor_output::{BackendPlaybackDevices, MonitorOutputs};
use openrecord_application::services::multi_canvas::MAX_STREAMS_BESIDE;
use openrecord_application::services::program_output::ProgramAudio;
use openrecord_application::services::recording_audio::{AudioRecordingPlan, RecordingAudio};
use openrecord_audio::device_settings::EngineDeviceSettings;
use openrecord_audio::plugin_sound::PluginSoundBackend;
use openrecord_audio::{AudioEngine, AudioEngineConfig};
use openrecord_audio_codecs::opus::OPUS_BACKEND;
use openrecord_domain::audio_routing::limits::{MAX_DEVICE_OUTPUTS, MAX_MONITOR_DEVICES};
use openrecord_domain::audio_routing::{
    single_track_document, validate, AudioCodecChoice, ValidatedRouting,
};
use openrecord_domain::canvas::MAX_CANVASES;
use openrecord_domain::source_recording::MAX_SOURCE_RECORDINGS;
use openrecord_domain::stream::profile::{AudioChannels, AudioProfile};
use openrecord_media_core::{ChannelLayout, MediaClock};
use openrecord_ui::UiServices;
use tracing::{error, info, warn};

use crate::kept_live::{self, KeptSources};
use crate::opus_outputs::OpusOutputs;

/// Why a recording has no sound. Each sentence is shown on the status
/// line while the recording runs, in place of the file name, so it stays
/// within the line's 58 characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoSound {
    /// This system has no audio device backend yet.
    #[cfg_attr(windows, allow(dead_code))]
    NoDevices,
    /// The engine did not start.
    EngineFailed,
    /// The engine was still starting when the recording started.
    Starting,
    /// The engine has been stopped.
    Stopped,
    /// The routing could not be turned into recorded tracks (a valid
    /// routing records at least one), or the engine refused it.
    Routing,
    /// The tracks did not start with the recording; it was started again
    /// without them.
    TracksFailed,
}

impl NoSound {
    /// Every reason, for tests.
    #[cfg(test)]
    pub const ALL: [Self; 6] = [
        Self::NoDevices,
        Self::EngineFailed,
        Self::Starting,
        Self::Stopped,
        Self::Routing,
        Self::TracksFailed,
    ];

    /// The sentence for the user.
    #[must_use]
    pub const fn sentence(self) -> &'static str {
        match self {
            Self::NoDevices => "Recording without sound: no audio on this system.",
            Self::EngineFailed => "Recording without sound: audio did not start.",
            Self::Starting => "Recording without sound: audio is still starting.",
            Self::Stopped => "Recording without sound: audio has stopped.",
            Self::Routing => "Recording without sound: the routing is not valid.",
            Self::TracksFailed => "Recording without sound: the tracks failed.",
        }
    }

    /// Short name, for logs.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::NoDevices => "no-devices",
            Self::EngineFailed => "engine-failed",
            Self::Starting => "engine-starting",
            Self::Stopped => "engine-stopped",
            Self::Routing => "routing",
            Self::TracksFailed => "tracks-failed",
        }
    }
}

/// The audio encoders recordings use.
#[derive(Clone)]
pub struct AudioEncoders {
    /// Opens the encoders.
    pub port: Arc<dyn EncodingPort>,
    /// The backend that encodes the routing's AAC tracks and the
    /// streams, `None` when this computer has none: they are then encoded
    /// in Opus (ADR-0424).
    pub aac: Option<BackendId>,
}

impl std::fmt::Debug for AudioEncoders {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioEncoders")
            .field("aac", &self.aac)
            .finish_non_exhaustive()
    }
}

impl AudioEncoders {
    /// The AAC of the system: Media Foundation's (ADR-0022),
    /// AudioToolbox's, or that of the FFmpeg installed on a Linux computer,
    /// looked for here.
    #[must_use]
    pub fn platform() -> Self {
        use openrecord_audio_codecs::AudioCodecRegistry;
        Self {
            port: Arc::new(AudioCodecRegistry::new()),
            aac: AudioCodecRegistry::aac_backend(),
        }
    }
}

/// Where the engine is.
enum Slot {
    Starting,
    Running(Arc<AudioEngine>),
    Unavailable(NoSound),
    Stopped,
}

struct Shared {
    slot: Mutex<Slot>,
    changed: Condvar,
    /// The monitor output's owner while the engine runs a saved routing;
    /// closed before the engine stops.
    monitor: Mutex<Option<MonitorOutputs>>,
    /// The application ends: a start that waits gives up.
    ending: AtomicBool,
}

/// How often a start that waits for [`AppAudio::start_keeping`]'s `open`
/// asks again.
const ASK_AGAIN: Duration = Duration::from_millis(200);

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, slot: Slot) {
        *self.lock() = slot;
        self.changed.notify_all();
    }

    fn new(slot: Slot) -> Self {
        Self {
            slot: Mutex::new(slot),
            changed: Condvar::new(),
            monitor: Mutex::new(None),
            ending: AtomicBool::new(false),
        }
    }

    /// Wait until `open` says yes; no once the application ends first.
    fn wait_until(&self, open: &dyn Fn() -> bool) -> bool {
        loop {
            if open() {
                return true;
            }
            if self.ending.load(Ordering::SeqCst) {
                return false;
            }
            let _ = self
                .changed
                .wait_timeout(self.lock(), ASK_AGAIN)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// What the engine starts with.
pub struct EngineParts {
    /// Latency, taps and resampling (ADR-0019).
    pub config: AudioEngineConfig,
    /// The device backend: WASAPI on Windows, a fake one in tests.
    pub devices: Arc<dyn AudioDeviceBackend>,
    /// How the engine's mixer thread is raised to real-time priority.
    pub realtime: Arc<dyn RealtimeThreads>,
    /// The clock the engine stamps its blocks on: the recordings' clock.
    pub clock: Arc<dyn MediaClock>,
}

/// The tracks a routing gives a program, before the engine is asked.
struct Planned {
    routing: ValidatedRouting,
    plan: AudioRecordingPlan,
    recorded: usize,
    streamed: Option<usize>,
    routed: Option<StreamAudio>,
}

/// The application's audio engine (ADR-0074).
pub struct AppAudio {
    shared: Arc<Shared>,
    starter: Mutex<Option<JoinHandle<()>>>,
    routing: Option<Arc<AudioRoutingService>>,
    encoders: AudioEncoders,
    /// The destinations streamed in Opus (ADR-0312); none by default.
    opus: Option<OpusOutputs>,
    hub: Arc<AudioEncodeHub>,
    /// Engine blocks a recording's gate may hold per track; `None` keeps
    /// the plan's default.
    hold_blocks: Option<usize>,
    /// The taps one program pipeline may take (the `max_taps` of
    /// [`EngineParts::config`]): its plan with a mix per destination
    /// stays within them. The engine opens them for every canvas
    /// ([`engine_taps`]).
    max_taps: usize,
    /// The playback devices of the engine's backend, for the choice of
    /// the monitoring device (ADR-0254).
    playback: Arc<dyn PlaybackDevices>,
    /// What the engine's backend can capture, for the sources of
    /// Settings > Audio (ADR-0323).
    inputs: Arc<dyn AudioInputOffers>,
    /// What Settings > Audio reads and sets about the devices
    /// (ADR-0285).
    devices: Arc<dyn AudioDeviceSettings>,
    /// The sources kept live past Instant Delay (ADR-0243), once the
    /// composition root gave them.
    kept: OnceLock<Arc<KeptSources>>,
}

impl std::fmt::Debug for AppAudio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppAudio")
            .field("encoders", &self.encoders)
            .finish_non_exhaustive()
    }
}

/// Where the buffer sizes chosen in Settings > Audio are kept: the
/// per-user config directory, beside the routing (ADR-0285); for this run
/// only without one. Reads nothing.
pub fn kept_buffer_sizes() -> Arc<dyn BufferSizeStore> {
    if let Some(dir) = openrecord_storage::config_dir() {
        return Arc::new(openrecord_storage::JsonBufferSizeStore::new(
            dir.join(openrecord_storage::AUDIO_BUFFERS_FILE),
        ));
    }
    warn!("no per-user config directory: audio buffer sizes are kept for this run only");
    Arc::new(openrecord_application::ports::audio_device_settings::buffer_sizes::InMemoryBufferSizes::default())
}

/// The channels that may hear sources live past Instant Delay at once
/// (ADR-0243): one tap each.
const LIVE_PARTS: usize = 8;

/// The taps the engine needs for `per_pipeline` on every canvas a set
/// may run at once, each on a pipeline of its own (ADR-0276), on every
/// stream with an encode of its own (ADR-0321) and every recording of a
/// source (ADR-0465), one for each device of the monitoring bus (ADR-0361)
/// and each device output (ADR-0323), [`LIVE_PARTS`], and one for each sound
/// plugins listen to (ADR-0459). A closed tap costs an empty slot.
fn engine_taps(per_pipeline: usize) -> usize {
    per_pipeline * (MAX_CANVASES + MAX_STREAMS_BESIDE + MAX_SOURCE_RECORDINGS)
        + MAX_MONITOR_DEVICES
        + MAX_DEVICE_OUTPUTS
        + LIVE_PARTS
        + openrecord_audio::analysis::MAX_ANALYSED_SOUNDS
}

/// Encode every streamed mix of `audio`, in AAC or in Opus for WHIP
/// (ADR-0312), as `wanted` says: its channels, and the bitrate the encoder
/// takes nearest to its own (ADR-0321). A mix already in mono stays in
/// mono.
fn encode_as(audio: &mut ProgramAudio, wanted: AudioProfile) {
    for track in &mut audio.audio.plan.tracks {
        let codec = match (track.encoder.codec, track.encoder.channels) {
            (AudioCodec::Aac, 1 | 2) => AudioCodecChoice::AacLc,
            (AudioCodec::Opus, 1 | 2) => AudioCodecChoice::Opus,
            _ => continue,
        };
        let layout = match (wanted.channels, track.encoder.channels) {
            (AudioChannels::Stereo, 2) => ChannelLayout::Stereo,
            _ => ChannelLayout::Mono,
        };
        track.encoder.channels = layout.channel_count();
        let nearest = codec
            .bitrates_kbps(layout)
            .iter()
            .min_by_key(|kbps| kbps.abs_diff(wanted.bitrate_kbps));
        if let Some(kbps) = nearest {
            track.encoder.bitrate_kbps = *kbps;
        }
    }
}

/// The default routing, validated.
fn default_routing() -> Option<ValidatedRouting> {
    validate(&single_track_document()).ok()
}

impl AppAudio {
    /// [`Self::start_keeping`] with the buffer sizes kept for this run
    /// only.
    #[cfg(test)]
    #[must_use]
    pub fn start(
        parts: EngineParts,
        routing: Option<Arc<AudioRoutingService>>,
        encoders: AudioEncoders,
    ) -> Self {
        let sizes = openrecord_application::ports::audio_device_settings::buffer_sizes::InMemoryBufferSizes::default();
        Self::start_keeping(parts, routing, encoders, Arc::new(sizes), || true)
    }

    /// Start the engine of `parts` on a thread of its own and give it
    /// `routing`, or the default routing when the saved one did not load.
    /// With `routing`, the inputs' buffer sizes chosen in Settings are
    /// kept in `buffers` and the kept ones asked of the engine before the
    /// routing opens a stream (ADR-0285). No device is opened before
    /// `open` says yes: an alpha listens to nothing, and macOS does not
    /// ask for the computer's sound, while the first page waits for its
    /// answer (ADR-0380). Returns at once; [`Self::recording_audio`] waits
    /// for the start.
    #[must_use]
    pub fn start_keeping(
        mut parts: EngineParts,
        routing: Option<Arc<AudioRoutingService>>,
        encoders: AudioEncoders,
        buffers: Arc<dyn BufferSizeStore>,
        open: impl Fn() -> bool + Send + 'static,
    ) -> Self {
        let max_taps = parts.config.max_taps;
        parts.config.max_taps = engine_taps(max_taps);
        let playback = Arc::new(BackendPlaybackDevices::new(Arc::clone(&parts.devices)));
        // The plugins are heard behind the device port (ADR-0342). They
        // open after the engine: until then none runs.
        let plugins = crate::plugin_sounds::shared();
        let inputs = BackendInputOffers::new(Arc::clone(&parts.devices));
        let inputs = Arc::new(
            inputs
                .with_plugins(Arc::clone(&plugins))
                .with_effects(crate::plugin_sounds::effects()),
        );
        parts.devices = Arc::new(PluginSoundBackend::new(
            parts.devices,
            plugins,
            Arc::clone(&parts.clock),
        ));
        // Reads nothing until the engine runs and the page asks.
        let settings = routing.as_ref().map(|routing| {
            Arc::new(EngineDeviceSettings::new(
                Arc::clone(&parts.devices),
                Arc::clone(routing),
                buffers,
            ))
        });
        let devices: Arc<dyn AudioDeviceSettings> = match &settings {
            Some(settings) => Arc::clone(settings) as Arc<dyn AudioDeviceSettings>,
            None => Arc::new(NoAudioDeviceSettings),
        };
        let shared = Arc::new(Shared::new(Slot::Starting));
        let starter = {
            let shared = Arc::clone(&shared);
            let routing = routing.clone();
            std::thread::Builder::new()
                .name("openrecord-audio-start".into())
                .spawn(move || {
                    if !shared.wait_until(&open) {
                        return;
                    }
                    let (slot, monitor) =
                        start_engine(parts, routing.as_ref(), settings.as_deref());
                    *shared
                        .monitor
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner) = monitor;
                    shared.set(slot);
                })
        };
        let starter = match starter {
            Ok(handle) => Some(handle),
            Err(error) => {
                warn!(%error, "the audio engine's start thread could not start");
                shared.set(Slot::Unavailable(NoSound::EngineFailed));
                None
            }
        };
        Self {
            shared,
            starter: Mutex::new(starter),
            routing,
            hub: Arc::new(AudioEncodeHub::new(Arc::clone(&encoders.port))),
            encoders,
            opus: None,
            hold_blocks: None,
            max_taps,
            playback,
            inputs,
            devices,
            kept: OnceLock::new(),
        }
    }

    /// No engine: every recording is made without sound, for `reason`.
    #[cfg_attr(windows, allow(dead_code))]
    #[must_use]
    pub fn unavailable(reason: NoSound, encoders: AudioEncoders) -> Self {
        Self {
            shared: Arc::new(Shared::new(Slot::Unavailable(reason))),
            starter: Mutex::new(None),
            routing: None,
            hub: Arc::new(AudioEncodeHub::new(Arc::clone(&encoders.port))),
            encoders,
            opus: None,
            hold_blocks: None,
            max_taps: AudioEngineConfig::default().max_taps,
            playback: Arc::new(NoPlaybackDevices),
            inputs: Arc::new(NoAudioInputOffers),
            devices: Arc::new(NoAudioDeviceSettings),
            kept: OnceLock::new(),
        }
    }

    /// Tests: an engine that is still starting and never finishes, as a
    /// device that blocks its start would leave it.
    #[cfg(test)]
    #[must_use]
    pub fn still_starting(encoders: AudioEncoders) -> Self {
        Self {
            shared: Arc::new(Shared::new(Slot::Starting)),
            starter: Mutex::new(None),
            routing: None,
            hub: Arc::new(AudioEncodeHub::new(Arc::clone(&encoders.port))),
            encoders,
            opus: None,
            hold_blocks: None,
            max_taps: AudioEngineConfig::default().max_taps,
            playback: Arc::new(NoPlaybackDevices),
            inputs: Arc::new(NoAudioInputOffers),
            devices: Arc::new(NoAudioDeviceSettings),
            kept: OnceLock::new(),
        }
    }

    /// Finds the engine, stamped on `clock`, for the plugins that listen to
    /// its sounds (ADR-0459): none until it runs and once it stopped. Never
    /// keeps it, nor starts it.
    pub fn analysed(
        &self,
        clock: Arc<dyn MediaClock>,
    ) -> impl Fn() -> Option<openrecord_audio::analysis::Mixer> + Send + Sync + 'static {
        let shared = Arc::downgrade(&self.shared);
        move || {
            let shared = shared.upgrade()?;
            let engine = match &*shared.lock() {
                Slot::Running(engine) => Arc::clone(engine),
                _ => return None,
            };
            Some(openrecord_audio::analysis::Mixer {
                engine,
                clock: Arc::clone(&clock),
            })
        }
    }

    /// The playback devices the Monitor bus may play on, listed by the
    /// engine's backend when asked; none without an engine backend.
    #[must_use]
    pub fn playback_devices(&self) -> Arc<dyn PlaybackDevices> {
        Arc::clone(&self.playback)
    }

    /// What Settings > Audio reads and sets about the devices of the
    /// engine (ADR-0285); without a saved routing, none.
    #[must_use]
    pub fn device_settings(&self) -> Arc<dyn AudioDeviceSettings> {
        Arc::clone(&self.devices)
    }

    /// Give Settings > Audio the playback devices the Monitor bus may
    /// play on (ADR-0254), what it reads and sets about the inputs'
    /// devices (ADR-0285) and what can become an input (ADR-0323). Reads
    /// no device.
    pub fn hand_devices(&self, services: &mut UiServices) {
        services.playback_devices = self.playback_devices();
        services.audio_devices = self.device_settings();
        services.audio_inputs = Arc::clone(&self.inputs);
    }

    /// Stream the destinations of `opus` in Opus (ADR-0312).
    #[must_use]
    pub fn with_opus(mut self, opus: OpusOutputs) -> Self {
        self.opus = Some(opus);
        self
    }

    /// Let a recording's gate hold up to `blocks` engine blocks per track
    /// while the video catches up, instead of the plan's default.
    #[cfg_attr(not(test), allow(dead_code))]
    #[must_use]
    pub fn with_hold_blocks(mut self, blocks: usize) -> Self {
        self.hold_blocks = Some(blocks);
        self
    }

    /// The running engine, waiting up to `wait` while it starts.
    ///
    /// # Errors
    ///
    /// Why there is none.
    pub fn engine(&self, wait: Duration) -> Result<Arc<AudioEngine>, NoSound> {
        let deadline = Instant::now() + wait;
        let mut slot = self.shared.lock();
        loop {
            match &*slot {
                Slot::Running(engine) => return Ok(Arc::clone(engine)),
                Slot::Unavailable(reason) => return Err(*reason),
                Slot::Stopped => return Err(NoSound::Stopped),
                Slot::Starting => {}
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(NoSound::Starting);
            }
            slot = self
                .shared
                .changed
                .wait_timeout(slot, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// The audio of a recording starting now: the tracks the applied
    /// routing records, read from the running engine (waiting up to
    /// `wait` while it starts) and encoded by the shared hub.
    ///
    /// # Errors
    ///
    /// Why the recording has no sound.
    pub fn recording_audio(&self, wait: Duration) -> Result<RecordingAudio, NoSound> {
        let program = self.audio(wait, false)?;
        program
            .audio
            .plan
            .validate()
            .map_err(|_| NoSound::Routing)?;
        Ok(program.audio)
    }

    /// The audio of a program pipeline Record does not run on (ADR-0075):
    /// the streamed tracks alone, the streaming mix first, then each
    /// destination's own mix and the VOD track (ADR-0136, ADR-0152). With
    /// rav1e, Record runs a pipeline of its own (ADR-0090), so the
    /// program encodes no recorded track it does not stream: they would
    /// cost an engine tap and an encoder each for nothing, and the engine
    /// has room for 16 taps per pipeline.
    ///
    /// # Errors
    ///
    /// Why the program has no sound.
    pub fn program_audio(&self, wait: Duration) -> Result<ProgramAudio, NoSound> {
        let mut program = self.audio(wait, true)?;
        let index = program.streamed.ok_or(NoSound::Routing)?;
        let plan = &mut program.audio.plan;
        match program.routed.as_mut() {
            // The streaming mix is the stream's first track.
            Some(routed) => {
                plan.tracks = routed
                    .tracks
                    .iter()
                    .map(|track| plan.tracks[*track].clone())
                    .collect();
                routed.tracks = (0..plan.tracks.len()).collect();
                routed.streaming = Some(0);
            }
            None => plan.tracks = vec![plan.tracks.swap_remove(index)],
        }
        for (at, track) in plan.tracks.iter_mut().enumerate() {
            track.default = at == 0;
        }
        plan.validate().map_err(|_| NoSound::Routing)?;
        program.recorded = 0;
        program.streamed = Some(0);
        Ok(program)
    }

    /// [`Self::program_audio`] of a stream with an encode of its own, its
    /// mixes encoded as `wanted` says when its destinations ask for it
    /// (ADR-0321).
    ///
    /// # Errors
    ///
    /// Why the stream has no sound.
    pub fn stream_audio(
        &self,
        wait: Duration,
        wanted: Option<AudioProfile>,
    ) -> Result<ProgramAudio, NoSound> {
        let mut audio = self.program_audio(wait)?;
        if let Some(wanted) = wanted {
            encode_as(&mut audio, wanted);
        }
        Ok(audio)
    }

    /// The audio of a program pipeline that Record and Go Live share
    /// (ADR-0090): the recorded tracks, then the streamed mix when the
    /// routing streams one that is not recorded already. Each costs
    /// an engine tap and an encoder, within the 16 taps a pipeline
    /// may take.
    ///
    /// # Errors
    ///
    /// Why the program has no sound.
    pub fn shared_audio(&self, wait: Duration) -> Result<ProgramAudio, NoSound> {
        // A routing with no streamed mix still records its tracks: Go
        // Live then streams without sound, as from a program of its own.
        let program = self.audio(wait, true)?;
        program
            .audio
            .plan
            .validate()
            .map_err(|_| NoSound::Routing)?;
        Ok(program)
    }

    /// The audio of a pipeline that records sources (ADR-0465): the
    /// recorded tracks alone, of which each of its files keeps those it
    /// chose.
    ///
    /// # Errors
    ///
    /// Why the recording has no sound.
    pub fn source_audio(&self, wait: Duration) -> Result<ProgramAudio, NoSound> {
        let program = self.audio(wait, false)?;
        program
            .audio
            .plan
            .validate()
            .map_err(|_| NoSound::Routing)?;
        Ok(program)
    }

    /// The codecs a recording starting now writes for the recorded tracks
    /// `tracks` keeps, read from the routing alone: nothing starts and no
    /// engine is asked, so a container can be refused by name first.
    #[must_use]
    pub fn recorded_codecs(&self, tracks: &RecordedTracks) -> Vec<AudioCodec> {
        let mut codecs = match &self.routing {
            Some(routing) => kept_codecs(&routing.document(), tracks),
            None => kept_codecs(&single_track_document(), tracks),
        };
        if self.encoders.aac.is_none() {
            for codec in codecs.iter_mut().filter(|codec| **codec == AudioCodec::Aac) {
                *codec = AudioCodec::Opus;
            }
        }
        codecs
    }

    /// What the pipelines of [`shared_audio`](Self::shared_audio) encode
    /// now, to tell whether one opened now would differ from the one that
    /// runs: the engine, the tracks and where they go, and the sources kept
    /// live. Levels, mutes and effects are not in it, which a running
    /// pipeline follows. Never waits, and never logged: it holds names.
    ///
    /// # Errors
    ///
    /// Why a program opened now would have no sound.
    pub fn shared_facts(&self) -> Result<String, NoSound> {
        let engine = self.engine(Duration::ZERO)?;
        // Read again and again: what a plan leaves out is said by the
        // pipeline that opens with it.
        let planned =
            tracing::subscriber::with_default(tracing::subscriber::NoSubscriber::new(), || {
                self.planned(true)
            })?;
        planned.plan.validate().map_err(|_| NoSound::Routing)?;
        let kept: Vec<_> = self
            .kept
            .get()
            .into_iter()
            .flat_map(|sources| sources.splits(planned.routing.document()))
            .map(|(channel, split)| (channel, split.live_inputs().clone()))
            .collect();
        Ok(format!(
            "{:p} {:?} {} {:?} {:?} {kept:?}",
            Arc::as_ptr(&engine),
            planned.plan,
            planned.recorded,
            planned.streamed,
            planned.routed,
        ))
    }

    fn audio(&self, wait: Duration, stream: bool) -> Result<ProgramAudio, NoSound> {
        let engine = self.engine(wait)?;
        let Planned {
            routing,
            mut plan,
            recorded,
            streamed,
            routed,
        } = self.planned(stream)?;
        let (routed, kept) = match routed {
            Some(routed) if stream => self.keep_live(&engine, &routing, &mut plan, routed),
            routed => (routed, Vec::new()),
        };
        // Validated by each caller on the tracks it keeps: a recorded
        // track the encoder refuses (ADR-0138) must not take the sound
        // of a program that only streams.
        Ok(ProgramAudio {
            audio: RecordingAudio {
                plan,
                engine: engine as Arc<dyn AudioEnginePort>,
                hub: Arc::clone(&self.hub),
            },
            recorded,
            streamed,
            routed,
            kept,
        })
    }

    /// The tracks the routing applied now gives a program, from the routing
    /// and the encoders alone; those of a stream too with `stream`.
    fn planned(&self, stream: bool) -> Result<Planned, NoSound> {
        let aac = self.encoders.aac.clone();
        let routing = match &self.routing {
            Some(routing) => validate(&routing.document()).ok(),
            None => default_routing(),
        }
        .ok_or(NoSound::Routing)?;
        // Opus tracks get libopus (ADR-0310), FLAC and PCM ones the
        // in-repo encoder of their sample format (ADR-0226); the container
        // check refuses them where they do not go before anything opens.
        // Without an AAC encoder the plan names the one it lacks, which
        // nothing opens: its AAC tracks are encoded in Opus (ADR-0424).
        let mut plan = AudioRecordingPlan::from_routing_with(
            &routing,
            aac.clone()
                .unwrap_or_else(|| BackendId::new(openrecord_audio_codecs::MF_AAC_BACKEND)),
            &openrecord_audio_codecs::AudioCodecRegistry::track_backend,
        )
        .map_err(|_| NoSound::Routing)?;
        let in_opus = |plan: &mut AudioRecordingPlan| {
            if aac.is_none() {
                replace_aac(plan, &BackendId::new(OPUS_BACKEND));
            }
        };
        if let Some(blocks) = self.hold_blocks {
            plan.hold_blocks = blocks;
        }
        let recorded = plan.tracks.len();
        if stream && aac.is_none() {
            warn!("no AAC encoder: only the destinations that take Opus can be streamed to");
        }
        let (streamed, routed) = if stream {
            // A mix per destination and the VOD track (ADR-0136), each
            // encoded once, while the plan fits the engine's taps; past
            // them every destination streams the streaming mix.
            let mut with_mixes = plan.clone();
            let mut routed = add_stream_outputs(&mut with_mixes, &routing);
            in_opus(&mut with_mixes);
            if with_mixes.tracks.len() <= self.max_taps {
                if let Some(opus) = &self.opus {
                    let port = self.encoders.port.as_ref();
                    opus.add(&mut with_mixes, &mut routed, port, self.max_taps);
                }
                plan = with_mixes;
                (routed.streaming, Some(routed))
            } else {
                warn!(
                    tracks = with_mixes.tracks.len(),
                    taps = self.max_taps,
                    "too many mixes for the engine's taps; every destination streams the streaming mix"
                );
                let streamed = plan.add_stream(&routing);
                in_opus(&mut plan);
                (streamed, None)
            }
        } else {
            in_opus(&mut plan);
            (None, None)
        };
        Ok(Planned {
            routing,
            plan,
            recorded,
            streamed,
            routed,
        })
    }

    /// Let the channels the saved choice names keep their sources live past
    /// Instant Delay (ADR-0243): the delayed part of each is added to `plan`
    /// and to what the stream carries, while it fits the engine's taps, and
    /// the engine splits their mixes. Without a choice, or when anything
    /// refuses, every source is delayed.
    fn keep_live(
        &self,
        engine: &Arc<AudioEngine>,
        routing: &ValidatedRouting,
        plan: &mut AudioRecordingPlan,
        routed: StreamAudio,
    ) -> (Option<StreamAudio>, Vec<KeptMix>) {
        let whole = |routed| (Some(routed), Vec::new());
        let (Some(sources), Some(service)) = (self.kept.get(), &self.routing) else {
            return whole(routed);
        };
        let mut splits = sources.splits(routing.document());
        // The live part is mixed in AAC: a channel streamed in Opus
        // (ADR-0312) delays every source.
        splits.retain(|(channel, _)| {
            routed
                .selection(*channel)
                .first()
                .and_then(|entry| routed.plan_track(*entry))
                .and_then(|track| plan.tracks.get(track))
                .is_some_and(|track| track.encoder.codec == AudioCodec::Aac)
        });
        splits.truncate(LIVE_PARTS);
        let channels: Vec<_> = splits.iter().map(|(channel, _)| *channel).collect();
        let (mut wider, mut parts) = (plan.clone(), routed.clone());
        let added = add_delayed_parts(&mut wider, &mut parts, &channels);
        if added.is_empty() || wider.tracks.len() > self.max_taps {
            return whole(routed);
        }
        splits.retain(|(channel, _)| added.contains(channel));
        let Some(split) = sources.split(service, &splits) else {
            return whole(routed);
        };
        let kept = splits
            .into_iter()
            .filter_map(|(destination, audio)| {
                let entry = parts.delayed_part(destination)?;
                let track = wider.tracks.get(parts.plan_track(entry)?)?;
                Some(KeptMix {
                    destination,
                    permit: audio.permit,
                    entry,
                    engine: Arc::clone(engine) as Arc<dyn AudioEnginePort>,
                    codecs: kept_live::codecs(track.encoder),
                    split: Arc::clone(&split) as Arc<dyn std::any::Any + Send + Sync>,
                })
            })
            .collect();
        *plan = wider;
        (Some(parts), kept)
    }

    /// Keep the sources `kept` names live past Instant Delay from the next
    /// program on. Set once, by the composition root.
    pub fn keep_sources_live(&self, kept: Arc<KeptSources>) {
        if self.kept.set(kept).is_err() {
            warn!("the sources kept live were given twice");
        }
    }

    /// The engine's meters for the mixer (ADR-0074): empty while the
    /// engine starts or when there is none, the running engine's once it
    /// runs. A read never waits for the start.
    #[must_use]
    pub fn meters(&self) -> Arc<dyn AudioMeterSource> {
        Arc::new(EngineMeters {
            shared: Arc::clone(&self.shared),
            engine: OnceLock::new(),
        })
    }

    /// The engine's live meter levels for the mixer (TASK.md 6.1q, 6.5):
    /// falling peak, peak hold, RMS and clip latch per channel, run by the
    /// engine in sample time. Empty while the engine starts or when there
    /// is none, the running engine's once it runs. A read never waits for
    /// the start.
    #[must_use]
    pub fn meter_levels(&self) -> Arc<dyn AudioMeterLevels> {
        Arc::new(EngineMeterLevels {
            shared: Arc::clone(&self.shared),
            engine: OnceLock::new(),
        })
    }

    /// Close the monitor output, then stop the engine and every device
    /// stream, after waiting for a start in flight. Later recordings have
    /// no sound. Returns whether an engine was running.
    pub fn stop(&self) -> bool {
        self.shared.ending.store(true, Ordering::SeqCst);
        self.shared.changed.notify_all();
        let starter = self
            .starter
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(starter) = starter {
            if starter.join().is_err() {
                error!("the audio engine's start thread panicked");
            }
        }
        // The output plays on until it is closed: before the engine.
        let monitor = self
            .shared
            .monitor
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(monitor) = monitor {
            monitor.stop();
        }
        let previous = std::mem::replace(&mut *self.shared.lock(), Slot::Stopped);
        self.shared.changed.notify_all();
        match previous {
            Slot::Running(engine) => {
                engine.shutdown();
                true
            }
            Slot::Starting | Slot::Unavailable(_) | Slot::Stopped => false,
        }
    }
}

/// The meters of the engine once it runs; see [`AppAudio::meters`].
struct EngineMeters {
    shared: Arc<Shared>,
    /// The running engine's meters, from the first read that found it.
    engine: OnceLock<Arc<dyn AudioMeterSource>>,
}

impl std::fmt::Debug for EngineMeters {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EngineMeters")
            .field("attached", &self.engine.get().is_some())
            .finish_non_exhaustive()
    }
}

impl AudioMeterSource for EngineMeters {
    fn read(&self, out: &mut Vec<MeterReading>) {
        if let Some(meters) = self.engine.get() {
            meters.read(out);
            return;
        }
        out.clear();
        // The start thread holds the slot only to set it: never wait.
        let slot = match self.shared.slot.try_lock() {
            Ok(slot) => slot,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return,
        };
        if let Slot::Running(engine) = &*slot {
            let meters = self.engine.get_or_init(|| engine.meters());
            meters.read(out);
        }
    }
}

/// The live meter levels of the engine once it runs; see
/// [`AppAudio::meter_levels`].
struct EngineMeterLevels {
    shared: Arc<Shared>,
    /// The running engine's levels, from the first call that found it.
    engine: OnceLock<Arc<dyn AudioMeterLevels>>,
}

impl EngineMeterLevels {
    /// The running engine's levels, without waiting for a start.
    fn attached(&self) -> Option<&Arc<dyn AudioMeterLevels>> {
        if let Some(levels) = self.engine.get() {
            return Some(levels);
        }
        // The start thread holds the slot only to set it: never wait.
        let slot = match self.shared.slot.try_lock() {
            Ok(slot) => slot,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return None,
        };
        match &*slot {
            Slot::Running(engine) => Some(self.engine.get_or_init(|| engine.meter_levels())),
            _ => None,
        }
    }
}

impl std::fmt::Debug for EngineMeterLevels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EngineMeterLevels")
            .field("attached", &self.engine.get().is_some())
            .finish_non_exhaustive()
    }
}

impl AudioMeterLevels for EngineMeterLevels {
    fn levels(&self, out: &mut Vec<MeterLevels>) {
        match self.attached() {
            Some(levels) => levels.levels(out),
            None => out.clear(),
        }
    }

    fn clear_clip(&self, target: MeterTarget) -> bool {
        self.attached()
            .is_some_and(|levels| levels.clear_clip(target))
    }

    fn clear_all_clips(&self) {
        if let Some(levels) = self.attached() {
            levels.clear_all_clips();
        }
    }
}

/// Start the engine and give it the routing, with the monitor output's
/// owner for a saved routing, after `settings` asked it for the buffer
/// sizes kept. Runs on the start thread.
fn start_engine(
    parts: EngineParts,
    routing: Option<&Arc<AudioRoutingService>>,
    settings: Option<&EngineDeviceSettings>,
) -> (Slot, Option<MonitorOutputs>) {
    let EngineParts {
        config,
        devices,
        realtime,
        clock,
    } = parts;
    let engine = match AudioEngine::start(&config, Arc::clone(&devices), clock, realtime) {
        Ok(engine) => Arc::new(engine),
        Err(error) => {
            error!(%error, "the audio engine did not start: recordings have no sound");
            return (Slot::Unavailable(NoSound::EngineFailed), None);
        }
    };
    // Audio files other than WAV, and the sound of the scenes' videos
    // (ADR-0304). Nothing is opened before a scene plays one.
    engine.set_file_decoder(crate::scene_inputs::sound_files());
    engine.set_plugin_effects(crate::plugin_sounds::effects());
    // Before any stream opens, so each input opens once at its size.
    if let Some(settings) = settings {
        settings.attach(&engine);
    }
    // The saved routing can monitor: its plans are guarded and its
    // monitor output owned from the first one. Nothing plays until the
    // user monitors an input.
    let applied = match routing {
        Some(routing) => MonitorOutputs::attach(
            Arc::clone(routing),
            Arc::clone(&engine) as Arc<dyn AudioEnginePort>,
            devices,
        )
        .map(Some)
        .map_err(|error| error.to_string()),
        None => match default_routing() {
            Some(default) => engine
                .apply(build_plan(&default))
                .map(|()| None)
                .map_err(|error| error.to_string()),
            None => Err("the default routing does not validate".to_owned()),
        },
    };
    let monitor = match applied {
        Ok(monitor) => monitor,
        Err(error) => {
            error!(%error, "the audio engine refused the routing: recordings have no sound");
            engine.shutdown();
            return (Slot::Unavailable(NoSound::Routing), None);
        }
    };
    info!(
        routing = if routing.is_some() {
            "saved"
        } else {
            "default"
        },
        "the audio engine runs the routing"
    );
    (Slot::Running(engine), monitor)
}

#[cfg(test)]
#[path = "sound_monitor_tests.rs"]
mod monitor_tests;
#[cfg(test)]
#[path = "sound_opus_tests.rs"]
mod opus_tests;

#[cfg(test)]
#[path = "sound_devices_tests.rs"]
mod devices_tests;

#[cfg(test)]
mod tests {
    use openrecord_application::in_memory::InMemoryAudioRoutingRepository;
    use openrecord_application::ports::audio::{AudioFlow, NoRealtimeThreads, StreamMode};
    use openrecord_application::ports::audio_engine::TapId;
    use openrecord_application::ports::audio_engine::{MeterTarget, SourceKey};
    use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend, FakeStream};
    use openrecord_audio_codecs::AudioCodecRegistry;
    use openrecord_domain::audio_routing::{
        default_document, AudioRoutingState, BusKind, ChannelLayout, CustomMixEntry,
        DestinationMix, InputKind, MixRef, NodeRef, RoutingDocument, Strip, TapPoint,
    };
    use openrecord_domain::ids::DestinationId;
    use openrecord_media_core::SystemMediaClock;
    use openrecord_storage::JsonAudioPresetCodec;

    use super::*;

    /// The status line's width (the production view's budget).
    const STATUS_LINE: usize = 58;

    /// Speakers (the default render endpoint) and a microphone (the
    /// default capture endpoint), both fake: nothing real is opened.
    fn devices() -> FakeDeviceBackend {
        let backend = FakeDeviceBackend::new();
        backend.add_endpoint(
            "speakers",
            "Speakers",
            AudioFlow::Render,
            default_format(48_000, 2),
        );
        backend.add_endpoint(
            "microphone",
            "Microphone",
            AudioFlow::Capture,
            default_format(48_000, 1),
        );
        backend
    }

    fn parts(backend: &FakeDeviceBackend, config: AudioEngineConfig) -> EngineParts {
        EngineParts {
            config,
            devices: Arc::new(backend.clone()),
            realtime: Arc::new(NoRealtimeThreads),
            clock: Arc::new(SystemMediaClock::new()),
        }
    }

    fn encoders(aac: Option<&str>) -> AudioEncoders {
        AudioEncoders {
            port: Arc::new(AudioCodecRegistry::new()),
            aac: aac.map(BackendId::new),
        }
    }

    fn routing(state: AudioRoutingState) -> Arc<AudioRoutingService> {
        Arc::new(
            AudioRoutingService::open(
                Arc::new(InMemoryAudioRoutingRepository::with(state)),
                Arc::new(JsonAudioPresetCodec),
            )
            .unwrap(),
        )
    }

    /// Wait (up to 10 s) until `count` streams run.
    fn wait_for_streams(backend: &FakeDeviceBackend, count: usize) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while backend.running_streams().len() < count {
            assert!(Instant::now() < deadline, "{:?}", backend.streams());
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The endpoints and modes of every stream the backend opened.
    fn opened(backend: &FakeDeviceBackend) -> Vec<(String, StreamMode)> {
        backend
            .streams()
            .iter()
            .map(|stream| (stream.endpoint().as_str().to_owned(), stream.mode()))
            .collect()
    }

    #[test]
    fn every_reason_for_no_sound_fits_the_status_line() {
        for reason in NoSound::ALL {
            let sentence = reason.sentence();
            assert!(sentence.chars().count() <= STATUS_LINE, "{sentence}");
            assert!(sentence.starts_with("Recording without sound: "));
            assert!(sentence.ends_with('.'), "{sentence}");
        }
        let names: std::collections::BTreeSet<&str> =
            NoSound::ALL.iter().map(|reason| reason.name()).collect();
        assert_eq!(names.len(), NoSound::ALL.len(), "each log name is its own");
    }

    #[test]
    fn the_mixer_reads_no_meters_before_the_engine_runs_then_its_own() {
        let mut readings = Vec::new();
        let starting = AppAudio::still_starting(encoders(None));
        starting.meters().read(&mut readings);
        assert_eq!(readings.len(), 0, "no engine yet, no meters");
        let none = AppAudio::unavailable(NoSound::NoDevices, encoders(None));
        none.meters().read(&mut readings);
        assert_eq!(readings.len(), 0);

        let backend = devices();
        let routing = routing(AudioRoutingState::default());
        let audio = AppAudio::start(
            parts(&backend, AudioEngineConfig::default()),
            Some(Arc::clone(&routing)),
            encoders(None),
        );
        // Asked before the start ends: the same source attaches later.
        let meters = audio.meters();
        let engine = audio.engine(Duration::from_secs(10)).unwrap();
        wait_for_streams(&backend, 1);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            meters.read(&mut readings);
            if readings.iter().any(|reading| reading.blocks > 0) {
                break;
            }
            assert!(Instant::now() < deadline, "the meters never moved");
            std::thread::sleep(Duration::from_millis(20));
        }
        let targets: Vec<MeterTarget> = readings.iter().map(|reading| reading.target).collect();
        let input = SourceKey(routing.document().inputs[0].id.get());
        assert!(targets.contains(&MeterTarget::Master), "{targets:?}");
        assert!(targets.contains(&MeterTarget::Source(input)), "{targets:?}");

        // A strip edit, as the mixer makes it, reaches the running engine
        // as a parameter change.
        let updates = engine.metrics().graph.parameter_updates;
        let master = NodeRef::Bus(routing.document().master().unwrap().id);
        let quieter = Strip {
            gain: 0.5,
            ..Strip::default()
        };
        routing.set_strip(master, quieter, None).unwrap();
        assert_eq!(engine.metrics().graph.parameter_updates, updates + 1);
        drop(engine);
        assert!(audio.stop());
    }

    #[test]
    fn the_mixer_reads_no_levels_before_the_engine_runs_then_its_own() {
        let mut levels = Vec::new();
        let starting = AppAudio::still_starting(encoders(None));
        starting.meter_levels().levels(&mut levels);
        assert_eq!(levels.len(), 0, "no engine yet, no levels");
        assert!(!starting.meter_levels().clear_clip(MeterTarget::Master));
        let none = AppAudio::unavailable(NoSound::NoDevices, encoders(None));
        none.meter_levels().levels(&mut levels);
        assert_eq!(levels.len(), 0);

        let backend = devices();
        let routing = routing(AudioRoutingState::default());
        let audio = AppAudio::start(
            parts(&backend, AudioEngineConfig::default()),
            Some(Arc::clone(&routing)),
            encoders(None),
        );
        // Asked before the start ends: the same source attaches later.
        let meters = audio.meter_levels();
        let engine = audio.engine(Duration::from_secs(10)).unwrap();
        wait_for_streams(&backend, 1);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            meters.levels(&mut levels);
            if levels.iter().any(|l| l.blocks > 0) {
                break;
            }
            assert!(Instant::now() < deadline, "the levels never moved");
            std::thread::sleep(Duration::from_millis(20));
        }
        let input = SourceKey(routing.document().inputs[0].id.get());
        let targets: Vec<MeterTarget> = levels.iter().map(|l| l.target).collect();
        assert!(targets.contains(&MeterTarget::Master), "{targets:?}");
        assert!(targets.contains(&MeterTarget::Source(input)), "{targets:?}");
        assert!(meters.clear_clip(MeterTarget::Master));
        drop(engine);
        assert!(audio.stop());
    }

    #[test]
    fn the_default_routing_opens_desktop_audio_only_and_stops_at_exit() {
        let backend = devices();
        let audio = AppAudio::start(
            parts(&backend, AudioEngineConfig::default()),
            None,
            encoders(None),
        );
        let engine = audio.engine(Duration::from_secs(10)).unwrap();
        wait_for_streams(&backend, 1);
        // Give the control thread time to open anything else it would.
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(
            opened(&backend),
            [("speakers".to_owned(), StreamMode::Loopback)],
            "loopback of the default render endpoint, and no microphone"
        );
        assert_eq!(engine.metrics().sources.len(), 1);
        drop(engine);
        // No encoder for the routing's AAC: Opus takes its place.
        let recording = audio.recording_audio(Duration::ZERO).expect("its sound");
        assert!(!recording.plan.tracks.is_empty());
        for track in &recording.plan.tracks {
            assert_eq!(track.encoder.codec, AudioCodec::Opus);
        }
        drop(recording);

        assert!(audio.stop());
        assert!(backend.running_streams().is_empty());
        assert!(backend.streams().iter().all(FakeStream::is_stopped));
        assert_eq!(
            audio.recording_audio(Duration::ZERO).err(),
            Some(NoSound::Stopped)
        );
        assert!(!audio.stop(), "stopped once");
    }

    #[test]
    fn no_device_is_opened_before_the_application_is() {
        let backend = devices();
        let open = Arc::new(AtomicBool::new(false));
        let start = |open: Arc<AtomicBool>| {
            AppAudio::start_keeping(
                parts(&backend, AudioEngineConfig::default()),
                None,
                encoders(None),
                Arc::new(openrecord_application::ports::audio_device_settings::buffer_sizes::InMemoryBufferSizes::default()),
                move || open.load(Ordering::SeqCst),
            )
        };
        let closed = start(Arc::clone(&open));
        std::thread::sleep(ASK_AGAIN * 2);
        assert!(opened(&backend).is_empty(), "{:?}", opened(&backend));
        assert!(!closed.stop(), "it ends without having started");

        let audio = start(Arc::clone(&open));
        open.store(true, Ordering::SeqCst);
        wait_for_streams(&backend, 1);
        assert!(audio.stop());
    }

    #[test]
    fn the_saved_routing_is_what_the_engine_runs_and_recordings_record() {
        // The user added a microphone to Track 2 and records only
        // Tracks 1 and 2.
        let mut document = default_document();
        let add = document.add_input_command("Microphone", InputKind::DefaultCapture);
        add.apply(&mut document).unwrap();
        let microphone = document.inputs.last().unwrap().id;
        let connect = document.connect_command(
            NodeRef::Input(microphone),
            NodeRef::Track(document.tracks[1].id),
            TapPoint::PostFader,
        );
        connect.apply(&mut document).unwrap();
        document.routes.recording.truncate(2);
        let backend = devices();
        let audio = AppAudio::start(
            parts(&backend, AudioEngineConfig::default()),
            Some(routing(AudioRoutingState {
                document,
                presets: Vec::new(),
                effect_presets: Vec::new(),
            })),
            encoders(Some("test.aac")),
        )
        .with_hold_blocks(123);
        wait_for_streams(&backend, 2);
        let mut streams = opened(&backend);
        streams.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            streams,
            [
                ("microphone".to_owned(), StreamMode::Capture),
                ("speakers".to_owned(), StreamMode::Loopback),
            ]
        );

        let recording = audio.recording_audio(Duration::from_secs(10)).unwrap();
        let plan = &recording.plan;
        assert_eq!(plan.backend, BackendId::new("test.aac"));
        assert_eq!(plan.hold_blocks, 123);
        let names: Vec<&str> = plan
            .tracks
            .iter()
            .map(|track| track.name.as_str())
            .collect();
        assert_eq!(names, ["Track 1", "Track 2"]);
        assert!(plan.tracks[0].default);
        assert!(!plan.tracks[1].default);
        drop(recording);
        assert!(audio.stop());
        assert!(backend.running_streams().is_empty());
    }

    #[test]
    fn lossless_tracks_get_the_encoder_of_their_sample_format() {
        use openrecord_application::ports::encoding::AudioCodec;
        use openrecord_audio_codecs::flac::FLAC_S24_BACKEND;
        use openrecord_domain::audio_routing::{AudioCodecChoice, TrackEncoding};

        // Track 1 in 24-bit FLAC, Track 2 in 32-bit float PCM, the
        // streamed Master bus in AAC.
        let mut document = default_document();
        document.routes.recording.truncate(2);
        for (index, codec) in [AudioCodecChoice::Flac24, AudioCodecChoice::PcmF32]
            .into_iter()
            .enumerate()
        {
            let layout = document.tracks[index].layout;
            document.routes.recording[index].encoding = TrackEncoding {
                codec,
                bitrate_kbps: codec.default_bitrate_kbps(layout).unwrap(),
            };
        }
        let backend = devices();
        let audio = AppAudio::start(
            parts(&backend, AudioEngineConfig::default()),
            Some(routing(AudioRoutingState {
                document,
                presets: Vec::new(),
                effect_presets: Vec::new(),
            })),
            encoders(Some("test.aac")),
        );
        let recording = audio.recording_audio(Duration::from_secs(10)).unwrap();
        let plan = &recording.plan;
        let codecs: Vec<AudioCodec> = plan.tracks.iter().map(|t| t.encoder.codec).collect();
        assert_eq!(codecs, [AudioCodec::Flac, AudioCodec::Pcm]);
        assert_eq!(plan.backend_of(&plan.tracks[0]).as_str(), FLAC_S24_BACKEND);
        assert_eq!(
            plan.backend_of(&plan.tracks[1]).as_str(),
            openrecord_audio_codecs::lpcm::PCM_F32LE_BACKEND
        );
        assert_eq!(plan.tracks[0].frame_samples, 4096);
        plan.validate().unwrap();
        drop(recording);
        assert!(audio.stop());
    }

    #[test]
    fn tracks_in_other_codecs_keep_their_sound_without_an_aac_encoder() {
        use openrecord_audio_codecs::flac::FLAC_S24_BACKEND;

        // As a Windows without Media Foundation has it (ADR-0310).
        let sound = |second: AudioCodecChoice| {
            let mut document = default_document();
            document.routes.recording.truncate(2);
            for (route, codec) in document
                .routes
                .recording
                .iter_mut()
                .zip([AudioCodecChoice::Opus, second])
            {
                route.encoding = route.encoding.with_codec(codec, ChannelLayout::Stereo);
            }
            AppAudio::start(
                parts(&devices(), AudioEngineConfig::default()),
                Some(routing(AudioRoutingState {
                    document,
                    presets: Vec::new(),
                    effect_presets: Vec::new(),
                })),
                encoders(None),
            )
        };
        let wait = Duration::from_secs(10);
        let audio = sound(AudioCodecChoice::Flac24);
        let recording = audio.recording_audio(wait).expect("the tracks' sound");
        let plan = &recording.plan;
        let backends: Vec<&str> = plan
            .tracks
            .iter()
            .map(|track| plan.backend_of(track).as_str())
            .collect();
        assert_eq!(backends, [OPUS_BACKEND, FLAC_S24_BACKEND]);
        drop(recording);
        // A program that Record shares keeps them too, and streams its mix
        // in Opus, for the destinations that take it.
        let shared = audio.shared_audio(wait).expect("the recorded sound");
        assert_eq!(shared.recorded, 2);
        let streamed = shared.streamed.expect("a streamed mix");
        let plan = &shared.audio.plan;
        assert_eq!(plan.tracks[streamed].encoder.codec, AudioCodec::Opus);
        drop(shared);
        let program = audio.program_audio(wait).expect("a stream's sound");
        for track in &program.audio.plan.tracks {
            assert_eq!(program.audio.plan.backend_of(track).as_str(), OPUS_BACKEND);
        }
        drop(program);
        assert!(audio.stop());

        // A track chosen in AAC is recorded in Opus, and the container is
        // asked about what is written.
        let audio = sound(AudioCodecChoice::AacLc);
        let recording = audio.recording_audio(wait).expect("the tracks' sound");
        for track in &recording.plan.tracks {
            assert_eq!(recording.plan.backend_of(track).as_str(), OPUS_BACKEND);
        }
        drop(recording);
        assert_eq!(
            audio.recorded_codecs(&RecordedTracks::All),
            [AudioCodec::Opus, AudioCodec::Opus]
        );
        assert!(audio.stop());
    }

    #[test]
    fn an_engine_that_cannot_start_leaves_recordings_without_sound() {
        let backend = devices();
        // 5 ms is below the engine's lowest latency: it refuses to start.
        let config = AudioEngineConfig {
            latency: Duration::from_millis(5),
            ..AudioEngineConfig::default()
        };
        let audio = AppAudio::start(parts(&backend, config), None, encoders(Some("test.aac")));
        assert_eq!(
            audio.recording_audio(Duration::from_secs(10)).err(),
            Some(NoSound::EngineFailed)
        );
        assert!(backend.streams().is_empty());
        assert!(!audio.stop());

        let none = AppAudio::unavailable(NoSound::NoDevices, encoders(Some("test.aac")));
        assert_eq!(
            none.recording_audio(Duration::ZERO).err(),
            Some(NoSound::NoDevices)
        );
        assert!(!none.stop());
    }

    /// A routing with a mix of its own for three destinations and the
    /// VOD track on Track 4: the custom mix of Desktop Audio, an Aux bus
    /// and recorded Track 1.
    fn routing_with_destination_mixes() -> RoutingDocument {
        let mut document = default_document();
        let add = document.add_bus_command("Aux", BusKind::Aux, ChannelLayout::Stereo);
        add.apply(&mut document).unwrap();
        let aux = document.buses.last().unwrap().id;
        let desktop = NodeRef::Input(document.inputs[0].id);
        let connect = document.connect_command(desktop, NodeRef::Bus(aux), TapPoint::PreFader);
        connect.apply(&mut document).unwrap();
        document.routes.vod = Some(document.tracks[3].id);
        document.routes.destination_mixes = vec![
            (
                DestinationId::from_raw(1),
                DestinationMix::Custom(vec![CustomMixEntry {
                    input: document.inputs[0].id,
                    gain: 0.5,
                    muted: false,
                    tap: TapPoint::PostFader,
                }]),
            ),
            (
                DestinationId::from_raw(2),
                DestinationMix::Follow(MixRef::Bus(aux)),
            ),
            (
                DestinationId::from_raw(3),
                DestinationMix::Follow(MixRef::Track(document.tracks[0].id)),
            ),
        ];
        document
    }

    fn audio_of(document: RoutingDocument, config: AudioEngineConfig) -> AppAudio {
        let backend = devices();
        AppAudio::start(
            parts(&backend, config),
            Some(routing(AudioRoutingState {
                document,
                presets: Vec::new(),
                effect_presets: Vec::new(),
            })),
            encoders(Some("test.aac")),
        )
    }

    #[test]
    fn what_a_pipeline_encodes_reads_the_same_until_its_tracks_change() {
        use openrecord_domain::audio_routing::RoutingCommand;

        let audio = audio_of(
            routing_with_destination_mixes(),
            AudioEngineConfig::default(),
        );
        assert!(matches!(
            AppAudio::still_starting(encoders(None)).shared_facts(),
            Err(NoSound::Starting)
        ));
        drop(audio.shared_audio(Duration::from_secs(10)).expect("sound"));
        let before = audio.shared_facts().expect("the engine runs");
        assert_eq!(audio.shared_facts(), Ok(before.clone()));

        // A fader is followed by the running pipeline; a renamed track is
        // written in the files of a new one.
        let service = audio.routing.as_ref().expect("a routing");
        let mut bus = service.document().buses[0].clone();
        bus.strip.gain = 0.5;
        service
            .edit(&RoutingCommand::UpdateBus(Box::new(bus)))
            .expect("a level");
        assert_eq!(audio.shared_facts(), Ok(before.clone()));
        let mut track = service.document().tracks[0].clone();
        track.name = "Renamed".to_owned();
        service
            .edit(&RoutingCommand::UpdateTrack(Box::new(track)))
            .expect("a name");
        assert_ne!(audio.shared_facts(), Ok(before));
        assert!(audio.stop());
    }

    #[test]
    fn go_live_encodes_each_destination_mix_once_and_selects_it_for_its_destination() {
        let document = routing_with_destination_mixes();
        let master = document.master().unwrap().id;
        let aux = document.buses.last().unwrap().id;
        let (first, fourth) = (document.tracks[0].id, document.tracks[3].id);
        let custom = DestinationId::from_raw(1);
        let audio = audio_of(document, AudioEngineConfig::default());
        let wait = Duration::from_secs(10);

        // Record and Go Live on one program: the six recorded tracks,
        // then the Master bus, the custom mix and the Aux bus; Track 1
        // and the VOD track are streamed as they are recorded.
        let shared = audio.shared_audio(wait).expect("the shared sound");
        assert_eq!(shared.recorded, 6);
        assert_eq!(shared.streamed, Some(6));
        let taps: Vec<TapId> = shared.audio.plan.tracks.iter().map(|t| t.tap).collect();
        assert_eq!(
            taps[6..],
            [
                TapId::Bus(master),
                TapId::Destination(custom),
                TapId::Bus(aux)
            ]
        );
        let routed = shared.routed.as_ref().expect("a mix per destination");
        assert_eq!(routed.tracks, [6, 3, 7, 8, 0]);
        let selection = routed.audio_selection();
        assert_eq!(selection.default.as_deref(), Some(&[0, 1][..]));
        for (destination, own) in [(1, 2), (2, 3), (3, 4)] {
            assert_eq!(
                selection.of(DestinationId::from_raw(destination)),
                Some(&[own, 1][..]),
                "destination {destination}"
            );
        }
        drop(shared);

        // Go Live alone: the five streamed tracks and nothing else, the
        // streaming mix first and the default.
        let program = audio.program_audio(wait).expect("the program's sound");
        assert_eq!((program.recorded, program.streamed), (0, Some(0)));
        let taps: Vec<TapId> = program.audio.plan.tracks.iter().map(|t| t.tap).collect();
        assert_eq!(
            taps,
            [
                TapId::Bus(master),
                TapId::Track(fourth),
                TapId::Destination(custom),
                TapId::Bus(aux),
                TapId::Track(first),
            ]
        );
        let defaults: Vec<bool> = program
            .audio
            .plan
            .tracks
            .iter()
            .map(|t| t.default)
            .collect();
        assert_eq!(defaults, [true, false, false, false, false]);
        let routed = program.routed.as_ref().expect("a mix per destination");
        assert_eq!(routed.tracks, [0, 1, 2, 3, 4]);
        assert_eq!(routed.streaming, Some(0));
        assert_eq!(
            routed.audio_selection().of(custom),
            Some(&[2, 1][..]),
            "the custom mix, then the VOD track"
        );
        drop(program);
        assert!(audio.stop());
    }

    #[test]
    fn every_canvas_of_a_set_and_the_monitor_get_their_taps() {
        use openrecord_application::ports::audio_engine::TapConfig;

        // Six recorded tracks, the streaming mix and two more mixes:
        // nine taps for each canvas's pipeline, all those one may take.
        let config = AudioEngineConfig {
            max_taps: 9,
            ..AudioEngineConfig::default()
        };
        let document = routing_with_destination_mixes();
        let master = document.master().unwrap().id;
        let audio = audio_of(document, config);
        let wait = Duration::from_secs(10);
        let engine = audio.engine(wait).unwrap();
        let mut open = Vec::new();
        for canvas in 1..=MAX_CANVASES {
            let shared = audio.shared_audio(wait).expect("the canvas's sound");
            assert_eq!(shared.audio.plan.tracks.len(), 9);
            for track in &shared.audio.plan.tracks {
                let opened = engine.open_tap(track.tap, TapConfig::default());
                match opened {
                    Ok(tap) => open.push(tap),
                    Err(error) => panic!("canvas {canvas} has no sound: {error}"),
                }
            }
        }
        // The monitor output's.
        let monitor = engine.open_tap(TapId::Bus(master), TapConfig::default());
        assert!(monitor.is_ok());
        drop((open, monitor));
        assert!(audio.stop());
    }

    #[test]
    fn a_destinations_audio_choice_reaches_every_mix_of_its_stream() {
        let audio = audio_of(
            routing_with_destination_mixes(),
            AudioEngineConfig::default(),
        );
        let wait = Duration::from_secs(10);
        let encoders = |wanted| {
            let program = audio
                .stream_audio(wait, wanted)
                .expect("the stream's sound");
            program.audio.plan.validate().expect("the encoder takes it");
            let tracks = &program.audio.plan.tracks;
            assert_eq!(tracks.len(), 5);
            tracks
                .iter()
                .map(|track| (track.encoder.channels, track.encoder.bitrate_kbps))
                .collect::<Vec<_>>()
        };
        let own = encoders(None);
        let mono = AudioProfile {
            bitrate_kbps: 96,
            channels: AudioChannels::Mono,
        };
        assert_eq!(encoders(Some(mono)), [(1, 96); 5]);
        // A bitrate the encoder has not: the nearest it has.
        let high = AudioProfile {
            bitrate_kbps: 320,
            channels: AudioChannels::Stereo,
        };
        assert_eq!(encoders(Some(high)), [(2, 192); 5]);
        assert_eq!(encoders(None), own, "nothing asked for changes nothing");
        // A mix encoded in Opus for a WHIP destination follows it too.
        let mut program = audio.program_audio(wait).expect("the program's sound");
        program.audio.plan.tracks[1].encoder.codec = AudioCodec::Opus;
        encode_as(&mut program, mono);
        let opus = program.audio.plan.tracks[1].encoder;
        assert_eq!((opus.channels, opus.bitrate_kbps), (1, 96));
        assert!(audio.stop());
    }

    #[test]
    fn mixes_past_the_engine_taps_fall_back_to_the_streaming_mix_for_everyone() {
        let config = AudioEngineConfig {
            max_taps: 8,
            ..AudioEngineConfig::default()
        };
        let audio = audio_of(routing_with_destination_mixes(), config);
        let wait = Duration::from_secs(10);
        // Nine tracks would be needed: the six recorded and the Master
        // bus are all that is encoded, and every destination streams it.
        let shared = audio.shared_audio(wait).expect("the shared sound");
        assert_eq!(shared.audio.plan.tracks.len(), 7);
        assert_eq!(shared.streamed, Some(6));
        assert!(shared.routed.is_none());
        drop(shared);
        let program = audio.program_audio(wait).expect("the program's sound");
        assert_eq!(program.audio.plan.tracks.len(), 1);
        assert!(program.routed.is_none());
        drop(program);
        assert!(audio.stop());
    }
}
