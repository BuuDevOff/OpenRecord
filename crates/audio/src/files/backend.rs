//! The device backend that also plays audio files (ADR-0173).

use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use crossbeam_channel::Sender;
use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioDeviceEvent, AudioDeviceSubscription,
    AudioEndpointId, AudioEndpointInfo, AudioFlow, AudioInputSink, AudioStreamHandle,
    EndpointDetails, EndpointSelector, EndpointState, PendingAudioRender, PendingAudioStream,
    RenderFormat, ResolvedEndpoint, RunningApplication, SampleEncoding, StreamFormat, StreamMode,
    StreamRequest,
};
use openrecord_application::ports::audio_engine::sounds::{DECODED_CHANNELS, DECODED_RATE};
use openrecord_application::ports::audio_engine::{
    followed_sound_endpoint, is_audio_file_endpoint, AudioFileDecoder, AudioFileSource,
    FollowedSound, SoundProblem, SoundTrouble, SourceKey,
};
use openrecord_application::ports::capture::{AudioCaptureSourceDescriptor, CaptureSourceId};
use openrecord_media_core::MediaClock;

use crate::control::now_ns;
use crate::files::follow::Follower;
use crate::files::problems::Problems;
use crate::files::reader::{Reader, RingEnds, Shared};
use crate::files::stream::{
    packet_frames, run_paced, FileStreamHandle, ManualSlot, Pacer, Pacing, Running, StreamCounters,
    PACKET_SECONDS_DIVISOR,
};
use crate::files::wav::{read_format, WavError};

/// Backend identifier in errors.
const BACKEND: &str = "audio-file";

/// The name every file endpoint reports: never the file's name, which
/// the engine would log.
pub const FILE_ENDPOINT_NAME: &str = "Audio file";

/// Bytes the reader buffers from the disk.
const READ_BUFFER: usize = 64 * 1024;

/// One file stream that is open.
#[derive(Debug)]
struct OpenFile {
    key: SourceKey,
    endpoint: AudioEndpointId,
    shared: Weak<Shared>,
}

#[derive(Default)]
struct Library {
    files: Vec<AudioFileSource>,
    followed: Vec<FollowedSound>,
    /// Reads what is not WAV.
    decoder: Option<Arc<dyn AudioFileDecoder>>,
    open: Vec<OpenFile>,
    manual: Vec<Weak<Mutex<Option<Pacer>>>>,
}

impl std::fmt::Debug for Library {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Library")
            .field("files", &self.files)
            .field("followed", &self.followed)
            .field("decoder", &self.decoder.is_some())
            .field("open", &self.open)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
struct Inner {
    clock: Arc<dyn MediaClock>,
    pacing: Pacing,
    library: Mutex<Library>,
    /// The files that could not be heard (ADR-0333).
    problems: Arc<Problems>,
}

impl Inner {
    fn library(&self) -> MutexGuard<'_, Library> {
        self.library.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A device backend that plays the audio files of the routing besides
/// the devices of the backend it wraps.
///
/// File pseudo-endpoints ([`audio_file_endpoint`]) resolve to the files
/// set with [`set_files`](Self::set_files) and open in capture mode as
/// streams of the file's format; every other call goes to the wrapped
/// backend. Files are not listed by [`enumerate`](AudioDeviceBackend::enumerate):
/// they are not devices.
///
/// [`audio_file_endpoint`]: openrecord_application::ports::audio_engine::audio_file_endpoint
#[derive(Debug)]
pub struct AudioFileBackend {
    devices: Arc<dyn AudioDeviceBackend>,
    inner: Arc<Inner>,
}

impl AudioFileBackend {
    /// Wrap `devices`; file streams are stamped on `clock` and paced as
    /// `pacing` says.
    #[must_use]
    pub fn new(
        devices: Arc<dyn AudioDeviceBackend>,
        clock: Arc<dyn MediaClock>,
        pacing: Pacing,
    ) -> Self {
        Self {
            devices,
            inner: Arc::new(Inner {
                clock,
                pacing,
                library: Mutex::new(Library::default()),
                problems: Arc::default(),
            }),
        }
    }

    /// The files that can be opened: exactly `files`. A stream already
    /// open on a file still listed takes its loop setting.
    pub fn set_files(&self, files: Vec<AudioFileSource>) {
        let mut library = self.inner.library();
        library.open.retain(|open| open.shared.strong_count() > 0);
        for open in &library.open {
            let Some(file) = files.iter().find(|f| f.endpoint == open.endpoint) else {
                continue;
            };
            if let Some(shared) = open.shared.upgrade() {
                shared.looping.store(file.looping, Ordering::Release);
            }
        }
        library.files = files;
        self.forget_troubles(&library);
    }

    /// Read the files that are not WAV, and the followed sounds, through
    /// `decoder`. Streams already open keep what they had.
    pub fn set_decoder(&self, decoder: Arc<dyn AudioFileDecoder>) {
        self.inner.library().decoder = Some(decoder);
    }

    /// The followed sounds that can be opened: exactly `sounds`.
    pub fn set_followed(&self, sounds: Vec<FollowedSound>) {
        let mut library = self.inner.library();
        library.followed = sounds;
        self.forget_troubles(&library);
    }

    /// Forget the troubles of the sources `library` no longer plays.
    fn forget_troubles(&self, library: &Library) {
        self.inner.problems.retain(|key| {
            library.files.iter().any(|file| file.key == key)
                || library.followed.iter().any(|sound| sound.key == key)
        });
    }

    /// Why the file source `key` last tried is not heard (ADR-0333).
    #[must_use]
    pub fn trouble(&self, key: SourceKey) -> Option<SoundTrouble> {
        self.inner.problems.of(key)
    }

    /// Play the file of source `key` from its start again. Returns
    /// whether a stream of it was open.
    pub fn restart(&self, key: SourceKey) -> bool {
        let mut library = self.inner.library();
        library.open.retain(|open| open.shared.strong_count() > 0);
        let mut any = false;
        for open in library.open.iter().filter(|open| open.key == key) {
            if let Some(shared) = open.shared.upgrade() {
                shared.restart();
                any = true;
            }
        }
        any
    }

    /// Deliver every packet due on the clock of every manually paced
    /// stream, each one waiting for its reader: what the pacer threads
    /// do in a running engine. Returns the packets delivered. Does
    /// nothing for threaded streams.
    pub fn pump(&self) -> usize {
        let slots: Vec<ManualSlot> = {
            let mut library = self.inner.library();
            library.manual.retain(|slot| slot.strong_count() > 0);
            library.manual.iter().filter_map(Weak::upgrade).collect()
        };
        let now = now_ns(self.inner.clock.as_ref());
        slots
            .iter()
            .map(|slot| {
                slot.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .as_mut()
                    .map_or(0, |pacer| pacer.deliver_due(now, true))
            })
            .sum()
    }

    /// Whether a file stream of source `key` is open.
    #[must_use]
    pub fn is_open(&self, key: SourceKey) -> bool {
        let library = self.inner.library();
        library
            .open
            .iter()
            .any(|open| open.key == key && open.shared.strong_count() > 0)
    }

    fn followed(&self, id: &AudioEndpointId) -> Option<FollowedSound> {
        self.inner
            .library()
            .followed
            .iter()
            .find(|sound| &followed_sound_endpoint(sound.key) == id)
            .cloned()
    }

    fn file(&self, id: &AudioEndpointId) -> Option<AudioFileSource> {
        self.inner
            .library()
            .files
            .iter()
            .find(|f| &f.endpoint == id)
            .cloned()
    }

    fn file_info(id: &AudioEndpointId) -> AudioEndpointInfo {
        AudioEndpointInfo {
            id: id.clone(),
            name: FILE_ENDPOINT_NAME.to_owned(),
            flow: AudioFlow::Capture,
            state: EndpointState::Active,
            is_default_console: false,
            is_default_communications: false,
            device_format: None,
        }
    }

    fn open_file(
        &self,
        id: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        if let Some(sound) = self.followed(id) {
            return Ok(Box::new(self.follow(id, &sound)));
        }
        let source = self.file(id).ok_or(AudioDeviceError::NotFound)?;
        match self.open_source(id, &source) {
            Ok(stream) => {
                self.inner.problems.heard(source.key);
                Ok(stream)
            }
            Err((error, problem)) => {
                let problems = &self.inner.problems;
                problems.refused(source.key, &source.path, problem);
                Err(error)
            }
        }
    }

    /// Open the file of `source`, or say why it is not heard.
    fn open_source(&self, id: &AudioEndpointId, source: &AudioFileSource) -> OpenedSource {
        let file = File::open(&source.path).map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => (AudioDeviceError::NotFound, SoundProblem::Missing),
            kind => {
                let error = AudioDeviceError::Backend {
                    backend: BACKEND,
                    message: WavError::Io(kind).to_string(),
                };
                (error, SoundProblem::Unreadable)
            }
        })?;
        let mut file = BufReader::with_capacity(READ_BUFFER, file);
        let wav = match read_format(&mut file) {
            Ok(wav) => wav,
            Err(error) => {
                drop(file);
                return self.decode(id, source, &error);
            }
        };
        let format = StreamFormat {
            sample_rate: wav.sample_rate,
            channels: wav.channels,
            channel_mask: wav.channel_mask,
            encoding: wav.sample.encoding(),
            buffer_frames: packet_frames(wav.sample_rate),
            device_period: Duration::from_secs(1) / PACKET_SECONDS_DIVISOR,
        };
        let shared = Arc::new(Shared::default());
        shared.looping.store(source.looping, Ordering::Release);
        let (reader, rings) = Reader::new(file, wav);
        Ok(Box::new(PendingFile {
            key: source.key,
            endpoint: id.clone(),
            format,
            shared,
            reader: self.reading(source, move |shared| reader.run(shared)),
            rings,
            inner: Arc::clone(&self.inner),
        }))
    }

    /// Open `source`, which is not a WAV file read here for `error`,
    /// through the decoder.
    fn decode(
        &self,
        id: &AudioEndpointId,
        source: &AudioFileSource,
        error: &WavError,
    ) -> OpenedSource {
        let decoder = self.inner.library().decoder.clone();
        let Some(decoder) = decoder else {
            let problem = match error {
                WavError::Io(_) => SoundProblem::Unreadable,
                _ => SoundProblem::Format,
            };
            let error = AudioDeviceError::UnsupportedFormat(error.to_string());
            return Err((error, problem));
        };
        let file = decoder.open(Path::new(&source.path)).map_err(|reason| {
            let problem = SoundProblem::of_reason(&reason);
            (AudioDeviceError::UnsupportedFormat(reason), problem)
        })?;
        let shared = Arc::new(Shared::default());
        shared.looping.store(source.looping, Ordering::Release);
        let (reader, rings) = Reader::decoded(file, DECODED_RATE);
        Ok(Box::new(PendingFile {
            key: source.key,
            endpoint: id.clone(),
            format: decoded_format(),
            shared,
            reader: self.reading(source, move |shared| reader.run(shared)),
            rings,
            inner: Arc::clone(&self.inner),
        }))
    }

    /// What the reader thread of `source` runs: `run`, then the problem of
    /// a file that opened and could not be read to its end.
    fn reading(
        &self,
        source: &AudioFileSource,
        run: impl FnOnce(&Shared) + Send + 'static,
    ) -> ReaderBody {
        let problems = Arc::clone(&self.inner.problems);
        let (key, path) = (source.key, source.path.clone());
        Box::new(move |shared| {
            run(shared);
            if shared.failed.load(Ordering::Acquire) {
                problems.refused(key, &path, SoundProblem::Unreadable);
            }
        })
    }

    /// The stream that follows `sound`. It opens whatever its files are:
    /// one that cannot be heard is silence.
    fn follow(&self, id: &AudioEndpointId, sound: &FollowedSound) -> PendingFile {
        let decoder = self.inner.library().decoder.clone();
        let (follower, rings) = Follower::new(
            Arc::clone(&sound.timeline),
            decoder,
            Arc::clone(&self.inner.clock),
        );
        let follower = follower.reporting(sound.key, Arc::clone(&self.inner.problems));
        PendingFile {
            key: sound.key,
            endpoint: id.clone(),
            format: decoded_format(),
            shared: Arc::new(Shared::default()),
            reader: Box::new(move |shared| follower.run(shared)),
            rings,
            inner: Arc::clone(&self.inner),
        }
    }
}

/// A file stream opened, or the error the engine gets and the problem the
/// user reads.
type OpenedSource = Result<Box<dyn PendingAudioStream>, (AudioDeviceError, SoundProblem)>;

/// The format of every decoded stream.
fn decoded_format() -> StreamFormat {
    StreamFormat {
        sample_rate: DECODED_RATE,
        channels: DECODED_CHANNELS,
        // Front left and front right.
        channel_mask: 0b11,
        encoding: SampleEncoding::Float32,
        buffer_frames: packet_frames(DECODED_RATE),
        device_period: Duration::from_secs(1) / PACKET_SECONDS_DIVISOR,
    }
}

/// What the reader thread of a stream runs, until told to stop.
type ReaderBody = Box<dyn FnOnce(&Shared) + Send>;

/// A file stream opened but not started.
struct PendingFile {
    key: SourceKey,
    endpoint: AudioEndpointId,
    format: StreamFormat,
    shared: Arc<Shared>,
    reader: ReaderBody,
    rings: RingEnds,
    inner: Arc<Inner>,
}

impl std::fmt::Debug for PendingFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingFile")
            .field("key", &self.key)
            .field("format", &self.format)
            .finish_non_exhaustive()
    }
}

fn spawn<T: Send + 'static>(
    name: &str,
    body: impl FnOnce() -> T + Send + 'static,
) -> Result<std::thread::JoinHandle<T>, AudioDeviceError> {
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(body)
        .map_err(|error| AudioDeviceError::Backend {
            backend: BACKEND,
            message: format!("cannot spawn {name}: {error}"),
        })
}

impl PendingAudioStream for PendingFile {
    fn format(&self) -> &StreamFormat {
        &self.format
    }

    fn start(
        self: Box<Self>,
        sink: Box<dyn AudioInputSink>,
    ) -> Result<Box<dyn AudioStreamHandle>, AudioDeviceError> {
        let PendingFile {
            key,
            endpoint,
            format,
            shared,
            reader,
            rings,
            inner,
        } = *self;
        let reader_shared = Arc::clone(&shared);
        let reader = spawn("openrecord-audio-file-reader", move || {
            reader(&reader_shared);
        })?;
        let counters = Arc::new(StreamCounters::default());
        let mut pacer = Pacer::new(
            Arc::clone(&shared),
            rings,
            Arc::clone(&counters),
            format.channels,
            format.sample_rate,
            now_ns(inner.clock.as_ref()),
            sink,
        );
        pacer.set_reader(reader.thread().clone());
        let running = match inner.pacing {
            Pacing::Threaded => {
                let clock = Arc::clone(&inner.clock);
                let thread = spawn("openrecord-audio-file", move || {
                    run_paced(pacer, clock.as_ref())
                });
                match thread {
                    Ok(thread) => Running::Threaded(thread),
                    Err(error) => {
                        shared.stop.store(true, Ordering::Release);
                        reader.thread().unpark();
                        let _ = reader.join();
                        return Err(error);
                    }
                }
            }
            Pacing::Manual => {
                let slot: ManualSlot = Arc::new(Mutex::new(Some(pacer)));
                inner.library().manual.push(Arc::downgrade(&slot));
                Running::Manual(slot)
            }
        };
        inner.library().open.push(OpenFile {
            key,
            endpoint: endpoint.clone(),
            shared: Arc::downgrade(&shared),
        });
        Ok(Box::new(FileStreamHandle::new(
            endpoint, format, shared, counters, running, reader,
        )))
    }
}

impl AudioDeviceBackend for AudioFileBackend {
    fn backend_id(&self) -> &'static str {
        self.devices.backend_id()
    }

    fn enumerate(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        self.devices.enumerate()
    }

    fn resolve(&self, selector: &EndpointSelector) -> Result<ResolvedEndpoint, AudioDeviceError> {
        match selector {
            EndpointSelector::Device(device) if is_audio_file_endpoint(&device.id) => {
                if self.followed(&device.id).is_none() {
                    self.file(&device.id).ok_or(AudioDeviceError::NotFound)?;
                }
                Ok(ResolvedEndpoint {
                    info: Self::file_info(&device.id),
                    matched_by_name: false,
                })
            }
            _ => self.devices.resolve(selector),
        }
    }

    fn open_loopback(
        &self,
        render: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        if is_audio_file_endpoint(render) {
            return Err(AudioDeviceError::WrongFlow {
                expected: AudioFlow::Render,
                actual: AudioFlow::Capture,
            });
        }
        self.devices.open_loopback(render)
    }

    fn open_capture(
        &self,
        capture: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        if is_audio_file_endpoint(capture) {
            return self.open_file(capture);
        }
        self.devices.open_capture(capture)
    }

    /// A file opens as [`open_capture`](Self::open_capture) does: it has
    /// no device period to ask for. Devices get the request.
    fn open_stream(
        &self,
        endpoint: &AudioEndpointId,
        mode: StreamMode,
        request: StreamRequest,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        if is_audio_file_endpoint(endpoint) {
            return match mode {
                StreamMode::Capture => self.open_file(endpoint),
                StreamMode::Loopback => Err(AudioDeviceError::WrongFlow {
                    expected: AudioFlow::Render,
                    actual: AudioFlow::Capture,
                }),
            };
        }
        self.devices.open_stream(endpoint, mode, request)
    }

    fn application_sources(&self) -> Result<Vec<AudioCaptureSourceDescriptor>, AudioDeviceError> {
        self.devices.application_sources()
    }

    fn running_applications(&self) -> Result<Vec<RunningApplication>, AudioDeviceError> {
        self.devices.running_applications()
    }

    fn open_application(
        &self,
        source: &CaptureSourceId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        self.devices.open_application(source)
    }

    fn open_render(
        &self,
        render: &AudioEndpointId,
        format: RenderFormat,
    ) -> Result<Box<dyn PendingAudioRender>, AudioDeviceError> {
        if is_audio_file_endpoint(render) {
            return Err(AudioDeviceError::WrongFlow {
                expected: AudioFlow::Render,
                actual: AudioFlow::Capture,
            });
        }
        self.devices.open_render(render, format)
    }

    fn subscribe(
        &self,
        events: Sender<AudioDeviceEvent>,
    ) -> Result<Box<dyn AudioDeviceSubscription>, AudioDeviceError> {
        self.devices.subscribe(events)
    }

    fn endpoint_details(&self, id: &AudioEndpointId) -> Result<EndpointDetails, AudioDeviceError> {
        if is_audio_file_endpoint(id) {
            return self
                .file(id)
                .map(|_| EndpointDetails::default())
                .ok_or(AudioDeviceError::NotFound);
        }
        self.devices.endpoint_details(id)
    }
}
