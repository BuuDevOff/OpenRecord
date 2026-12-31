//! The Go Live use case (ADR-0072).
//!
//! [`LiveService`] goes live on every enabled destination: it resolves
//! them through the [`DestinationService`], starts the program pipeline
//! or joins the one a recording runs ([`ProgramOutputs`]), and starts the
//! [`StreamingService`] over the pipeline's encoded video, which it fans
//! out to every destination. The video is encoded once, whatever the
//! number of destinations.
//!
//! # Codecs per destination
//!
//! The platform catalog documents H.264 for the platforms that name a
//! codec and no other codec for any platform (ADR-0014). So H.264 goes
//! to every destination; another codec (the software path's AV1) goes
//! only to a custom server, whose owner decides what it takes, over the
//! transport's Enhanced RTMP. Every other destination then starts as
//! [`LinkStatus::Failed`] with [`StreamFailure::UnsupportedCodec`],
//! without any network I/O.
//!
//! # Audio
//!
//! The stream carries the audio tracks of the program pipeline, if it
//! has any (ADR-0075): the streaming mix, and with
//! [`ProgramAudio::routed`] a mix per destination and the VOD track
//! (ADR-0136, ADR-0152). Each destination publishes the tracks the
//! pipeline selects for it, its own mix first
//! ([`StreamingService::start_routed`]); each mix is encoded once, and
//! the destinations that publish one share its packets.
//!
//! # Stream profiles (ADR-0178)
//!
//! Each destination's saved profile is read at every start and retry
//! ([`StreamProfiles`]). The pipeline runs one video encoder, so a
//! destination whose profile its platform no longer allows fails alone as
//! not configured, the stream's bitrate is the lowest the destinations
//! ask for (each its profile's or its platform's documented maximum),
//! and a destination whose profile names another codec than the
//! pipeline's fails with [`StreamFailure::UnsupportedCodec`]. With
//! [`LiveService::with_canvases`] (ADR-0276, [`canvases`]), each other
//! canvas's destinations are streamed from that canvas's own pipeline,
//! with the same rules per canvas, and a destination whose profile asks
//! for a codec, a bitrate, a frame rate or an audio its canvas's encoder
//! does not make is streamed from an encode of its own (ADR-0321);
//! without it every destination receives the program canvas, and a frame
//! rate and an audio profile are not applied. Through a relay, the
//! profiles are not read.
//!
//! # One channel stopped and started alone (ADR-0234)
//!
//! While live, [`GoLive::stop_destination`] stops one channel: it sends
//! what is queued and unpublishes, the others and a recording go on, and
//! the stream stays live even when no channel is left on, so the user
//! can start one again. [`GoLive::start_destination`] connects a stopped
//! or failed channel again from the beginning, with its key, server and
//! profile read again, as a retry does; a channel the stream was not
//! started for joins at the next Go Live. One switched off or removed
//! while the stream starts is stopped as soon as it runs. Through a relay
//! there is one connection: the channels are turned off at the relay.
//!
//! # Relay and upload (ADR-0179)
//!
//! With an [`UploadService`] ([`LiveService::with_upload`]), Go Live sends
//! to the user's relay alone when one is on: one connection, which the
//! relay forwards to the platforms. The bitrate cap and the codec check
//! still follow the enabled channels, since the stream reaches them
//! through the relay; with none enabled, the relay is taken for a custom
//! server. Before a start, [`GoLive::upload_check`] sums what the stream
//! would upload ([`upload::estimate`]) and compares it with the upload
//! the user entered or a meter measured ([`upload::check`]).
//!
//! # Platform terms and titles (ADR-0190)
//!
//! What the platforms say about streaming elsewhere at the same time never
//! stops a start (ADR-0341): the views tell it before Go Live
//! ([`simultaneous::notes`]), and the start logs which platforms it
//! concerns. With a [`MetadataPublisher`] ([`LiveService::with_metadata`]),
//! the titles and categories of the enabled channels are set on their
//! platforms once the stream runs, on a thread of their own (ADR-0348): a
//! slow platform holds nothing up, and a start that fails changes no
//! title. A failure is kept ([`LiveService::metadata_outcomes`]) and never
//! stops the stream. Before the stream starts, the same publisher has the
//! platforms that need it open what viewers will see (ADR-0370). A title
//! changed while the stream runs is set again ([`GoLive::set_title`]), as
//! is the one of a channel started alone.
//!
//! # A stream that ends on its own
//!
//! A pipeline whose capture or encoder failed sends nothing more, though
//! the channels stay connected. The next [`GoLive::status`] sees it and
//! ends that stream on a thread of its own: the whole stream, which then
//! reads ready with [`STREAM_LOST`], or the channels of that canvas alone,
//! which read failed, while another canvas still streams.
//!
//! A stream whose every channel failed for good reaches nobody. It stays
//! live for [`ALL_FAILED_GRACE`], so a channel can be connected again,
//! then ends the same way with [`EVERY_CHANNEL_FAILED`]; a recording on
//! the program goes on. A channel the user stopped alone keeps the stream
//! (ADR-0234).
//!
//! [`ProgramAudio::routed`]: crate::services::program_output::ProgramAudio::routed
//!
//! [`LinkStatus::Failed`]: crate::ports::streaming::LinkStatus::Failed

use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

mod canvases;
pub mod delay;
mod ending;
mod lost;
mod measures;
pub mod relay;
mod switched_off;
mod titles;
pub mod upload;

use bytes::Bytes;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::{self, PlatformId};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_domain::stream::simultaneous;
use openrecord_domain::stream::Destination;
use openrecord_media_core::MediaClock;
use tracing::{error, info, warn};

use self::delay::plan::{self as delay_plan, StreamedDestination};
use self::delay::pumps::PlannedLane;
use self::delay::{
    frames_per_second, Handover, InstantDelay, StreamShape, AUDIO_KBPS, CHECK_VIDEO_KBPS,
};
pub use self::lost::{ALL_FAILED_GRACE, EVERY_CHANNEL_FAILED, STREAM_LOST};
use self::relay::{validate_relay_url, UploadService};
use self::titles::Titles;
use self::upload::{Sender, StreamRates, UploadEstimate};
use crate::ports::encoding::VideoCodec;
use crate::ports::instant_delay::DelayedStop;
use crate::ports::live::upload::{FanOut, UploadCheck, RELAY_DESTINATION};
use crate::ports::live::{GoLive, LiveError, LiveHealth, LiveStatus};
use crate::ports::packet_store::DelaySizing;
use crate::ports::recorder::SceneOnAir;
use crate::ports::streaming::{StreamFailure, StreamLayout};
use crate::services::delay_live_audio::kept_lane::KeptMix;
use crate::services::delay_multistream::Exposure;
use crate::services::delay_timeline::feed::FedLane;
use crate::services::destinations::{
    DestinationError, DestinationService, MetadataOutcome, MetadataPublisher, PublishTarget,
    ResolvedTarget, StreamProfiles,
};
use crate::services::multi_canvas::CanvasStreams;
use crate::services::program_output::{OutputError, ProgramOutputs, ProgramVideo, StreamHealth};
use crate::services::streaming::{
    CursorLane, DelayLanes, LiveLane, RetryError, StreamingError, StreamingService, TargetGate,
};

/// Why the destinations could not be read. Shown after "Could not go
/// live: ".
pub const DESTINATIONS_UNREADABLE: &str = "The channels could not be read.";

/// Why the stream could not start, when nothing more precise applies.
pub const STREAM_FAILED: &str = "The stream could not start.";

/// Why Go Live is refused while the recording is paused: the stream
/// would share the encoder the pause holds back (ADR-0090).
pub const RESUME_FIRST: &str = "Resume the recording before going live.";

/// Why a channel could not be connected again.
pub const RETRY_FAILED: &str = "The channel could not be connected again.";

/// Why the relay settings could not be read. Shown after "Could not go
/// live: ".
pub const RELAY_UNREADABLE: &str = "The relay settings could not be read.";

/// Why a channel could not be started alone: it is connecting, live or
/// reconnecting already.
pub const ALREADY_ON: &str = "That channel is already on.";

/// Why a channel could not be stopped or started alone: the stream was
/// not started for it (it was off, added later, takes a canvas that is
/// not the one streaming it, or the stream goes through the relay). It
/// joins at the next Go Live.
pub const NOT_IN_STREAM: &str =
    "That channel is not part of this stream; it joins at the next Go Live.";

/// Why a channel could not be stopped alone, when nothing more precise
/// applies.
pub const STOP_ONE_FAILED: &str = "The channel could not be stopped: end the stream to stop it.";

/// Why a channel is not stopped or started alone through a relay: the one
/// connection of the stream is the relay's, which sends it on.
pub const THROUGH_RELAY: &str =
    "The stream goes through your relay: turn its channels on or off there.";

/// Whether `platform` takes video in `codec`, as the catalog documents
/// it: H.264 everywhere, any codec the transport carries on a custom
/// server or to a plugin, nothing else (see the module documentation).
#[must_use]
pub fn platform_takes(platform: &PlatformId, codec: VideoCodec) -> bool {
    codec == VideoCodec::H264
        || platform::find(platform).is_some_and(|info| info.is_custom() || info.is_plugin())
}

/// The gate of [`StreamingService::start_gated`] for [`platform_takes`].
///
/// # Errors
///
/// [`StreamFailure::UnsupportedCodec`] when the platform does not take
/// the layout's video codec.
pub fn platform_gate(target: &PublishTarget, layout: &StreamLayout) -> Result<(), StreamFailure> {
    if platform_takes(&target.platform, layout.video.codec) {
        Ok(())
    } else {
        Err(StreamFailure::UnsupportedCodec)
    }
}

/// The lowest video bitrate limit the catalog documents for the
/// platforms of `resolved`, or `None` when none documents one.
#[must_use]
pub fn bitrate_cap(resolved: &[ResolvedTarget]) -> Option<u32> {
    platform_cap(
        resolved
            .iter()
            .filter_map(|(_, target)| target.as_ref().ok())
            .map(|target| &target.platform),
    )
}

/// The lowest video bitrate limit the catalog documents for `platforms`.
fn platform_cap<'a>(platforms: impl Iterator<Item = &'a PlatformId>) -> Option<u32> {
    platforms
        .filter_map(|platform| platform::find(platform)?.limits)
        .map(|limits| limits.max_video_kbps)
        .min()
}

/// Whether every platform of `platforms` takes `codec`: what a relay
/// forwarding to them must check. True for none, as for a custom server.
fn all_take(platforms: &[PlatformId], codec: VideoCodec) -> bool {
    platforms
        .iter()
        .all(|platform| platform_takes(platform, codec))
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    // Every transition leaves a valid state before anything that can
    // panic, so a poisoned lock still holds one.
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

enum State {
    Idle {
        problem: Option<String>,
    },
    Starting,
    Live {
        destinations: usize,
        relayed: bool,
        /// Since when every channel reads failed.
        all_failed_since: Option<Instant>,
    },
    Stopping,
}

/// What a start sent to.
struct Started {
    channels: Vec<DestinationId>,
    relayed: bool,
}

/// The Go Live control's use case; see the module documentation.
pub struct LiveService {
    outputs: Arc<ProgramOutputs>,
    streaming: Arc<StreamingService>,
    destinations: Arc<DestinationService>,
    upload: Option<Arc<UploadService>>,
    titles: Titles,
    delay: Option<Arc<InstantDelay>>,
    /// The streams of the canvases other than the program's (ADR-0276).
    canvases: Option<Arc<CanvasStreams>>,
    /// What says whether a scene is on air (ADR-0411).
    scene: Option<Arc<dyn SceneOnAir>>,
    setup: OnceLock<Result<String, String>>,
    /// How long every channel may read failed before the stream ends.
    all_failed_grace: Duration,
    /// Shared with the thread that ends a stream that ended on its own.
    state: Arc<Mutex<State>>,
}

impl std::fmt::Debug for LiveService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveService")
            .field("setup", &self.setup.get())
            .finish_non_exhaustive()
    }
}

impl LiveService {
    /// Go live on `destinations` through `streaming`, over the program
    /// pipeline of `outputs`. Nothing is probed until the first status,
    /// start or stop.
    #[must_use]
    pub fn new(
        outputs: Arc<ProgramOutputs>,
        streaming: Arc<StreamingService>,
        destinations: Arc<DestinationService>,
    ) -> Self {
        Self {
            outputs,
            streaming,
            destinations,
            upload: None,
            titles: Titles::default(),
            delay: None,
            canvases: None,
            scene: None,
            setup: OnceLock::new(),
            all_failed_grace: ALL_FAILED_GRACE,
            state: Arc::new(Mutex::new(State::Idle { problem: None })),
        }
    }

    /// Send to the relay `upload` keeps when one is on, and check the
    /// upload before a start against the figures it keeps (ADR-0179).
    #[must_use]
    pub fn with_upload(mut self, upload: Arc<UploadService>) -> Self {
        self.upload = Some(upload);
        self
    }

    /// Refuse to go live while `scene` says that no scene is on air
    /// (ADR-0411): the stream would show the display instead.
    #[must_use]
    pub fn with_scene(mut self, scene: Arc<dyn SceneOnAir>) -> Self {
        self.scene = Some(scene);
        self
    }

    /// End a stream whose every channel failed after `grace` instead of
    /// [`ALL_FAILED_GRACE`].
    #[must_use]
    pub const fn with_all_failed_grace(mut self, grace: Duration) -> Self {
        self.all_failed_grace = grace;
        self
    }

    /// Set the titles and categories of the enabled channels through
    /// `publisher` once each stream runs (ADR-0190, ADR-0348).
    #[must_use]
    pub fn with_metadata(mut self, publisher: Arc<MetadataPublisher>) -> Self {
        self.titles.send_through(publisher);
        self
    }

    /// Delay the stream by the delay saved in `delay` when one is set
    /// (ADR-0258): every destination is fed from the packet store, and the
    /// stream does not start when the delay cannot.
    #[must_use]
    pub fn with_delay(mut self, delay: Arc<InstantDelay>) -> Self {
        self.delay = Some(delay);
        self
    }

    /// What setting each enabled channel's title came to for the last
    /// stream, in the user's order, as far as the platforms answered;
    /// empty before the first start, after one that failed, without a
    /// publisher, or when no channel has a title.
    #[must_use]
    pub fn metadata_outcomes(&self) -> Vec<MetadataOutcome> {
        self.titles.outcomes()
    }

    /// Log which platforms of `enabled` have something to say about going
    /// live together; the views told the user (ADR-0341).
    fn log_terms(enabled: &[Destination]) {
        let platforms: Vec<PlatformId> = enabled
            .iter()
            .map(|destination| destination.platform.clone())
            .collect();
        let notes = simultaneous::notes(&platforms);
        if !notes.is_empty() {
            info!(
                forbidden = ?notes.forbidden,
                conditions = ?notes.conditions,
                unknown = ?notes.unknown,
                "platforms with a rule, or none known, on streaming elsewhere at the same time"
            );
        }
    }

    fn setup(&self) -> &Result<String, String> {
        self.setup.get_or_init(|| self.outputs.setup())
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    fn start_live(&self) -> Result<Started, LiveError> {
        crate::services::breadcrumbs::leave(crate::services::breadcrumbs::Breadcrumb::of(
            crate::services::breadcrumbs::Step::StartingStream,
        ));
        if let Err(reason) = self.setup() {
            return Err(LiveError::Unavailable(reason.clone()));
        }
        {
            let mut state = self.lock();
            if !matches!(*state, State::Idle { .. }) {
                return Err(LiveError::Busy);
            }
            *state = State::Starting;
        }
        self.titles.begin();
        let started = self.go_live();
        let mut state = self.lock();
        match &started {
            Ok(started) => {
                *state = State::Live {
                    destinations: started.channels.len(),
                    relayed: started.relayed,
                    all_failed_since: None,
                };
                drop(state);
                self.titles.send(&self.state, None);
                if !started.relayed {
                    self.stop_switched_off(&started.channels);
                }
            }
            Err(error) => {
                warn!(%error, "could not go live");
                if let Some(instant) = &self.delay {
                    instant.end();
                }
                *state = State::Idle {
                    problem: Some(format!("Could not go live: {error}")),
                };
            }
        }
        started
    }

    /// The relay's target when one is on.
    fn relay(&self) -> Result<Option<Result<PublishTarget, DestinationError>>, LiveError> {
        let Some(upload) = &self.upload else {
            return Ok(None);
        };
        upload.resolve().map_err(|error| {
            warn!(%error, "the relay settings could not be read");
            LiveError::Failed(RELAY_UNREADABLE.to_owned())
        })
    }

    /// The enabled channels, without their keys.
    fn enabled(&self) -> Result<Vec<Destination>, LiveError> {
        let mut destinations = self.destinations.list().map_err(|error| {
            warn!(%error, "the destinations could not be read");
            LiveError::Failed(DESTINATIONS_UNREADABLE.to_owned())
        })?;
        destinations.retain(|destination| destination.enabled);
        Ok(destinations)
    }

    fn go_live(&self) -> Result<Started, LiveError> {
        // Before the relay too: neither way streams without a scene.
        if let Some(scene) = &self.scene {
            if scene.scene_on_air().is_none() {
                return Err(LiveError::NoScene);
            }
        }
        // Every enabled channel, resolved or not: one that fails to
        // resolve now may be retried into the stream later.
        Self::log_terms(&self.enabled()?);
        if let Some(relay) = self.relay()? {
            return self.go_live_relayed(relay);
        }
        let resolved = self.destinations.resolve_enabled().map_err(|error| {
            warn!(%error, "the enabled destinations could not be read");
            LiveError::Failed(DESTINATIONS_UNREADABLE.to_owned())
        })?;
        if resolved.is_empty() {
            return Err(LiveError::NoDestination);
        }
        let profiles = self.stream_profiles()?;
        let resolved = profiles.check(resolved);
        // YouTube shows a stream only through a broadcast that was there
        // before it (ADR-0370).
        self.titles.prepare(&resolved);
        let channels: Vec<DestinationId> = resolved.iter().map(|(id, _)| *id).collect();
        let armed = self.armed_delay()?;
        if let Some(instant) = &self.delay {
            instant.goes_to(&channels);
        }
        let delayed = self.delays_any(&resolved, armed)?;
        let resolved = self.split_by_canvas(resolved, &profiles, delayed)?;
        if resolved.is_empty() {
            return Ok(Started {
                channels,
                relayed: false,
            });
        }
        let max_kbps = profiles.bitrate_cap(&resolved);
        let gate = move |target: &PublishTarget, layout: &StreamLayout| {
            profiles.codec_gate(target, layout)?;
            platform_gate(target, layout)
        };
        let video = self
            .start_stream(max_kbps, resolved, &gate, armed)
            .inspect_err(|_| self.stop_canvases())?;
        info!(
            destinations = channels.len(),
            codec = ?video.codec,
            bitrate_kbps = video.bitrate_kbps,
            "live"
        );
        Ok(Started {
            channels,
            relayed: false,
        })
    }

    /// The delay the stream starting now runs with, read once: every
    /// canvas and the program start from the same answer, whatever is
    /// saved meanwhile.
    fn armed_delay(&self) -> Result<Option<StreamDelay>, LiveError> {
        match &self.delay {
            Some(instant) => instant.begin().map_err(LiveError::Failed),
            None => Ok(None),
        }
    }

    /// Whether the plan of the delay `armed` delays any of `resolved`
    /// (ADR-0282): a Competitive Protection minimum that only exempt
    /// destinations meet, or a delay saved for a channel not starting,
    /// delays none of them, and they stream their own canvases.
    fn delays_any(
        &self,
        resolved: &[ResolvedTarget],
        armed: Option<StreamDelay>,
    ) -> Result<bool, LiveError> {
        let (Some(instant), Some(_)) = (&self.delay, armed) else {
            return Ok(false);
        };
        let streamed: Vec<StreamedDestination> =
            resolved.iter().map(streamed_destination).collect();
        let plan = instant.resolve(&streamed).map_err(LiveError::Failed)?;
        Ok(!delay_plan::longest(&plan).is_off())
    }

    /// Start the stream to `resolved` on the program pipeline, at most
    /// `max_kbps`. With a delay `armed`, the delay of each destination is
    /// resolved (ADR-0282), every destination with one is handed over to
    /// a cursor of the packet store before any of them connects, then the
    /// delay starts; when it cannot, the stream stops and the start fails
    /// with why (ADR-0258). Destinations at 0 stream live.
    fn start_stream(
        &self,
        max_kbps: Option<u32>,
        resolved: Vec<ResolvedTarget>,
        gate: &TargetGate<'_>,
        armed: Option<StreamDelay>,
    ) -> Result<ProgramVideo, LiveError> {
        let streaming = &self.streaming;
        let (armed, undelayed_plan) = match (&self.delay, armed) {
            (Some(instant), Some(_)) => {
                let streamed: Vec<StreamedDestination> =
                    resolved.iter().map(streamed_destination).collect();
                let plan = instant.resolve(&streamed).map_err(LiveError::Failed)?;
                let delay = delay_plan::longest(&plan);
                if delay.is_off() {
                    (None, Some(plan))
                } else {
                    (Some((instant, delay, plan)), None)
                }
            }
            (Some(instant), None) => {
                let streamed: Vec<StreamedDestination> =
                    resolved.iter().map(streamed_destination).collect();
                instant.streams_to(&streamed);
                (None, None)
            }
            (None, _) => (None, None),
        };
        let mut carried = 0;
        let tracks = &mut carried;
        let mut lanes = DelayLanes::default();
        let handed = &mut lanes;
        let Some((instant, delay, plan)) = armed else {
            let video = self
                .outputs
                .start_stream_routed(max_kbps, move |layout, audio| {
                    *tracks = layout.audio.len();
                    let (session, lanes) =
                        streaming.start_fed(resolved, layout, &audio, gate, &[])?;
                    *handed = lanes;
                    Ok(session)
                })
                .map_err(|error| start_failure(&error))?;
            if let Some(instant) = &self.delay {
                instant.encodes_clips_with(self.outputs.clip_encoders());
                if self.other_canvases_stream() {
                    // Their channels are not in the program's store: a
                    // delay asked now could not hold them back.
                    instant.start_undelayed();
                } else {
                    let shape = stream_shape(&video, StreamDelay::OFF, carried);
                    instant.start_undelayed_with(shape, handovers(lanes.live));
                }
                // Only once the stream runs: a failed start shows nothing.
                if let Some(plan) = undelayed_plan {
                    instant.show_plan(plan);
                }
            }
            return Ok(video);
        };
        instant
            .check_storage(delay, max_kbps.unwrap_or(CHECK_VIDEO_KBPS))
            .map_err(LiveError::Failed)?;
        let fed: Vec<DestinationId> = plan
            .delays
            .iter()
            .filter(|planned| !planned.target.is_off())
            .map(|planned| planned.destination)
            .collect();
        let mut records = Vec::new();
        let announced = &mut records;
        let video = self
            .outputs
            .start_stream_routed(max_kbps, move |layout, audio| {
                *tracks = layout.audio.len();
                *announced = layout
                    .audio
                    .iter()
                    .map(|track| track.decoder_config.clone())
                    .collect();
                // A channel that keeps sources live publishes the delayed
                // part of its mix, and the live one is mixed in below.
                let audio = audio.fed_by_cursors(&fed);
                let (session, lanes) = streaming.start_fed(resolved, layout, &audio, gate, &fed)?;
                *handed = lanes;
                Ok(session)
            })
            .map_err(|error| start_failure(&error))?;
        let shape = stream_shape(&video, delay, carried);
        let undelayed = handovers(lanes.live);
        let kept = self.outputs.kept_mixes();
        let lanes = lanes
            .fed
            .into_iter()
            .map(|lane| PlannedLane {
                destination: lane.destination(),
                delay: plan
                    .of(lane.destination())
                    .map_or(delay, |planned| planned.target),
                lane: with_kept_sources(lane, &kept, &records, instant.clock()),
            })
            .collect();
        instant.encodes_clips_with(self.outputs.clip_encoders());
        if let Err(reason) = instant.start_delayed_with(shape, lanes, undelayed) {
            warn!("the delay could not start: the stream stops");
            if let Err(error) = self.outputs.stop_stream() {
                warn!(%error, "the stream did not stop cleanly");
            }
            return Err(LiveError::Failed(reason));
        }
        instant.show_plan(plan);
        Ok(video)
    }

    /// What `destination` of the running stream connects to again, for a
    /// retry or a start of one channel, with its profile read again (one
    /// that takes another canvas than the one streaming it is refused): the
    /// relay's target for the relay's lane. Read before the outputs' lock:
    /// it can wait on the credential store.
    fn target_again(
        &self,
        destination: DestinationId,
    ) -> Result<(Result<PublishTarget, DestinationError>, StreamProfiles), LiveError> {
        let State::Live { relayed, .. } = *self.lock() else {
            return Err(LiveError::NotLive);
        };
        if relayed && destination == RELAY_DESTINATION {
            // The relay turned off since the start keeps its lane: it
            // fails as one with no server.
            let relay = self
                .relay()?
                .unwrap_or(Err(DestinationError::NotFound(RELAY_DESTINATION)));
            return Ok((relay, StreamProfiles::default()));
        }
        if relayed {
            return Err(LiveError::Failed(THROUGH_RELAY.to_owned()));
        }
        // A profile that cannot be read connects as automatic; a
        // destination removed meanwhile fails to resolve anyway.
        let profile = self.destinations.profile(destination).unwrap_or_default();
        let profiles = StreamProfiles::one(destination, profile);
        let resolved = self
            .destinations
            .resolve_publish_target(destination)
            .and_then(|target| profiles.check_target(target));
        let resolved = match &self.canvases {
            Some(canvases) => canvases
                .connect_again(destination, resolved, &profiles)
                .ok_or_else(|| LiveError::Failed(NOT_IN_STREAM.to_owned()))?,
            None => resolved,
        };
        let again = [(destination, resolved)];
        self.titles.prepare(&again);
        let [(_, resolved)] = again;
        Ok((resolved, profiles))
    }

    /// The saved stream profiles of the enabled destinations (ADR-0178).
    fn stream_profiles(&self) -> Result<StreamProfiles, LiveError> {
        self.destinations
            .enabled_profiles()
            .map(StreamProfiles::new)
            .map_err(|error| {
                warn!(%error, "the destinations' stream profiles could not be read");
                LiveError::Failed(DESTINATIONS_UNREADABLE.to_owned())
            })
    }

    /// Go live on the relay alone, at the bitrate cap of the enabled
    /// channels it forwards to, with a codec they all take.
    fn go_live_relayed(
        &self,
        relay: Result<PublishTarget, DestinationError>,
    ) -> Result<Started, LiveError> {
        if let Some(canvases) = &self.canvases {
            canvases.leave_out();
        }
        let platforms: Vec<PlatformId> = self
            .enabled()?
            .into_iter()
            .map(|destination| destination.platform)
            .collect();
        let max_kbps = platform_cap(platforms.iter());
        let gate = move |_: &PublishTarget, layout: &StreamLayout| {
            if all_take(&platforms, layout.video.codec) {
                Ok(())
            } else {
                Err(StreamFailure::UnsupportedCodec)
            }
        };
        let armed = self.armed_delay()?;
        let video = self.start_stream(max_kbps, vec![(RELAY_DESTINATION, relay)], &gate, armed)?;
        info!(
            codec = ?video.codec,
            bitrate_kbps = video.bitrate_kbps,
            "live through the relay"
        );
        Ok(Started {
            channels: vec![RELAY_DESTINATION],
            relayed: true,
        })
    }

    /// The video bitrate each of `enabled` chose in its profile, if any.
    fn chosen_kbps(&self, enabled: &[Destination]) -> Vec<Option<u32>> {
        enabled
            .iter()
            .map(|destination| {
                let profile = self.destinations.profile(destination.id).ok()?;
                profile.video_kbps
            })
            .collect()
    }

    /// What the stream a start would send now needs to upload: through
    /// the relay when one is on, to every enabled channel otherwise
    /// (ADR-0179). `None` when the video's bitrate is not known before it
    /// starts, or the settings or the channels cannot be read. Starts
    /// nothing and reads no key; waits while a start or a stop holds the
    /// program outputs.
    #[must_use]
    pub fn upload_estimate(&self) -> Option<UploadEstimate> {
        let upload = self.upload.as_ref()?;
        let settings = upload
            .settings()
            .inspect_err(|error| warn!(%error, "the relay settings could not be read"))
            .ok()?;
        let enabled = self.enabled().ok()?;
        let relayed = settings.active_relay().is_some();
        let chosen = self.chosen_kbps(&enabled);
        // With canvases, a chosen bitrate is an encode of its own; the
        // others share one at the lowest of their platforms' limits.
        // Through a relay the profiles are not read, and a delay sends the
        // program to all.
        let apart = !relayed && !self.all_on_program(&enabled);
        let beside = if apart {
            self.beside(&enabled)
        } else {
            vec![None; enabled.len()]
        };
        let max_kbps = enabled
            .iter()
            .zip(&chosen)
            .zip(&beside)
            .filter(|(_, beside)| beside.is_none())
            .filter_map(|((destination, chosen), _)| {
                let limit = || platform_cap(std::iter::once(&destination.platform));
                match chosen {
                    Some(_) if apart => None,
                    Some(kbps) if !relayed => Some(*kbps),
                    _ => limit(),
                }
            })
            .min();
        let planned = self.outputs.planned_stream(max_kbps);
        let video_kbps = planned
            .video_kbps
            .or_else(|| self.outputs.start_kbps(max_kbps))?;
        let takes =
            |platforms: &[PlatformId]| planned.codec.is_none_or(|codec| all_take(platforms, codec));
        let (senders, fan_out) = if let Some(relay) = settings.active_relay() {
            let platforms: Vec<PlatformId> = enabled.iter().map(|d| d.platform.clone()).collect();
            let relay = validate_relay_url(&relay.url)
                .ok()
                .filter(|_| takes(&platforms))
                .map(|protocol| Sender {
                    destination: RELAY_DESTINATION,
                    protocol,
                    video_kbps: None,
                });
            (relay.into_iter().collect::<Vec<_>>(), FanOut::Relay)
        } else {
            let channels = enabled
                .iter()
                .zip(&chosen)
                .zip(self.shared_beside(&enabled, &chosen, &beside))
                .filter(|((destination, _), _)| takes(std::slice::from_ref(&destination.platform)))
                .map(|((destination, chosen), shared)| Sender {
                    destination: destination.id,
                    protocol: destination.protocol,
                    video_kbps: chosen
                        .filter(|_| apart)
                        .map(|kbps| self.outputs.own_encode_kbps(kbps))
                        .or(shared),
                })
                .collect();
            (channels, FanOut::Direct)
        };
        Some(upload::estimate(
            StreamRates {
                video_kbps,
                audio_kbps: &planned.audio_kbps,
                selection: &planned.selection,
                audio_assumed: planned.audio_assumed,
            },
            &senders,
            fan_out,
        ))
    }
}

/// What the delay sizes its store by: `video` held back by `delay`, with
/// `audio` tracks carried.
fn stream_shape(video: &ProgramVideo, delay: StreamDelay, audio: usize) -> StreamShape {
    StreamShape {
        sizing: DelaySizing {
            delay,
            video_kbps: video.bitrate_kbps.unwrap_or(CHECK_VIDEO_KBPS),
            audio_kbps: AUDIO_KBPS,
            frames_per_second: frames_per_second(video.frame_rate),
        },
        audio,
    }
}

/// The lanes that stream live, for the delay to take over later.
fn handovers(lanes: Vec<LiveLane>) -> Vec<Box<dyn Handover>> {
    lanes
        .into_iter()
        .map(|lane| Box::new(lane) as Box<dyn Handover>)
        .collect()
}

/// `lane` with the sources its channel keeps live past the delay mixed in
/// (ADR-0243), when `kept` has any for it; `records` holds the
/// configuration record of each audio track the connections announce. When
/// they cannot be mixed in, the channel hears the delayed part alone.
fn with_kept_sources(
    lane: CursorLane,
    kept: &[KeptMix],
    records: &[Bytes],
    clock: Arc<dyn MediaClock>,
) -> Box<dyn FedLane + Send> {
    let destination = lane.destination();
    let Some(mix) = kept.iter().find(|mix| mix.destination == destination) else {
        return Box::new(lane);
    };
    let record = records.get(usize::from(mix.entry));
    match mix.mix_into(lane, record.map_or(&[], |record| &record[..]), clock) {
        Ok(lane) => Box::new(lane),
        Err(refused) => {
            warn!(error = %refused.error, "a channel goes on without the sources it keeps live");
            Box::new(refused.lane)
        }
    }
}

/// How the delay plan sees `target` (ADR-0282): the relay is public, as it
/// forwards to every enabled channel; a destination is public or exempt
/// by its platform, and public when its target could not be read.
fn streamed_destination((destination, target): &ResolvedTarget) -> StreamedDestination {
    StreamedDestination {
        destination: *destination,
        exposure: match target {
            Ok(target) => Exposure::of_platform(&target.platform),
            Err(_) => Exposure::Public,
        },
        relay: *destination == RELAY_DESTINATION,
    }
}

/// The port's view of the program side of a stream.
#[must_use]
pub fn live_health(health: StreamHealth) -> LiveHealth {
    LiveHealth {
        frames_lost: health.frames_lost,
        packets_left_out: health.timestamps.rejected(),
        time_jumps: health.timestamps.gaps,
        drift_episodes: health.timestamps.drift_episodes,
    }
}

/// The sentence or error for an output that did not start.
fn start_failure(error: &OutputError) -> LiveError {
    match error {
        OutputError::Unavailable(reason) => LiveError::Unavailable(reason.clone()),
        // Sentences for the user already; a refused rate switch is one
        // (ADR-0090).
        OutputError::Launch(reason) | OutputError::RateSwitch(reason) => {
            LiveError::Failed(reason.clone())
        }
        OutputError::AlreadyStreaming
        | OutputError::Streaming(StreamingError::AlreadyStreaming) => LiveError::Busy,
        OutputError::Paused => LiveError::Failed(RESUME_FIRST.to_owned()),
        OutputError::Recording(error) if error.is_expected() => {
            warn!(%error, "the stream could not start");
            LiveError::Failed(STREAM_FAILED.to_owned())
        }
        other => {
            error!(error = %other, "the stream could not start");
            LiveError::Failed(STREAM_FAILED.to_owned())
        }
    }
}

impl GoLive for LiveService {
    fn status(&self) -> LiveStatus {
        // Probed before the lock, so a first, slow probe never holds it.
        let setup = self.setup();
        let mut state = self.lock();
        self.end_lost(&mut state);
        self.end_unheard(&mut state);
        self.end_played_out(&mut state);
        match &*state {
            State::Idle { problem } => match setup {
                Ok(_) => LiveStatus::Ready {
                    problem: problem.clone(),
                },
                Err(reason) => LiveStatus::Unavailable {
                    reason: reason.clone(),
                },
            },
            State::Starting => LiveStatus::Starting,
            State::Live { destinations, .. } => LiveStatus::Live {
                destinations: *destinations,
            },
            State::Stopping => LiveStatus::Stopping,
        }
    }

    fn start(&self) -> Result<usize, LiveError> {
        self.start_live().map(|started| started.channels.len())
    }

    fn stop(&self) -> Result<(), LiveError> {
        {
            let mut state = self.lock();
            match &*state {
                State::Live { .. } => {}
                State::Idle { .. } => return Err(LiveError::NotLive),
                State::Starting | State::Stopping => return Err(LiveError::Busy),
            }
            *state = State::Stopping;
        }
        let stopped = self.outputs.stop_stream();
        self.stop_canvases();
        if let Some(instant) = &self.delay {
            instant.end();
        }
        let mut state = self.lock();
        *state = State::Idle { problem: None };
        match stopped {
            Ok(report) => {
                let sent: u64 = report
                    .destinations
                    .iter()
                    .map(|status| status.counters.video_frames_sent)
                    .sum();
                info!(
                    destinations = report.destinations.len(),
                    video_frames_sent = sent,
                    "stream ended"
                );
                Ok(())
            }
            Err(OutputError::NotStreaming) => Ok(()),
            Err(error) => {
                warn!(%error, "the stream did not stop cleanly");
                Err(LiveError::Failed(STREAM_FAILED.to_owned()))
            }
        }
    }

    fn stop_delayed(
        &self,
        stop: DelayedStop,
        destination: Option<DestinationId>,
    ) -> Result<(), LiveError> {
        self.stop_with_content(stop, destination)
    }

    fn retry(&self, destination: DestinationId) -> Result<(), LiveError> {
        let (resolved, profiles) = self.target_again(destination)?;
        let gate = |target: &PublishTarget, layout: &StreamLayout| {
            profiles.codec_gate(target, layout)?;
            platform_gate(target, layout)
        };
        self.outputs_of(destination)
            .retry_stream(destination, resolved, &gate)
            .map_err(|error| match error {
                OutputError::NotStreaming | OutputError::Retry(RetryError::Ended) => {
                    LiveError::NotLive
                }
                OutputError::Retry(RetryError::NotFailed) => LiveError::NotFailed,
                other => {
                    warn!(error = %other, "a channel could not be retried");
                    LiveError::Failed(RETRY_FAILED.to_owned())
                }
            })
    }

    fn stop_destination(&self, destination: DestinationId) -> Result<(), LiveError> {
        match *self.lock() {
            State::Live { relayed: true, .. } if destination != RELAY_DESTINATION => {
                return Err(LiveError::Failed(THROUGH_RELAY.to_owned()));
            }
            State::Live { .. } => {}
            _ => return Err(LiveError::NotLive),
        }
        self.outputs_of(destination)
            .stop_stream_destination(destination)
            .map_err(|error| match error {
                OutputError::NotStreaming | OutputError::Retry(RetryError::Ended) => {
                    LiveError::NotLive
                }
                OutputError::Retry(RetryError::UnknownDestination(_)) => {
                    LiveError::Failed(NOT_IN_STREAM.to_owned())
                }
                other => {
                    warn!(error = %other, "a channel could not be stopped alone");
                    LiveError::Failed(STOP_ONE_FAILED.to_owned())
                }
            })
    }

    fn set_title(&self, destination: DestinationId) -> Result<(), LiveError> {
        self.title_again(destination)
    }

    fn start_destination(&self, destination: DestinationId) -> Result<(), LiveError> {
        let (resolved, profiles) = self.target_again(destination)?;
        let gate = |target: &PublishTarget, layout: &StreamLayout| {
            profiles.codec_gate(target, layout)?;
            platform_gate(target, layout)
        };
        self.outputs_of(destination)
            .start_stream_destination(destination, resolved, &gate)
            // Its title may have changed while it was off.
            .inspect(|()| self.titles.send(&self.state, Some(destination)))
            .map_err(|error| match error {
                OutputError::NotStreaming | OutputError::Retry(RetryError::Ended) => {
                    LiveError::NotLive
                }
                OutputError::Retry(RetryError::NotFailed) => {
                    LiveError::Failed(ALREADY_ON.to_owned())
                }
                OutputError::Retry(RetryError::UnknownDestination(_)) => {
                    LiveError::Failed(NOT_IN_STREAM.to_owned())
                }
                other => {
                    warn!(error = %other, "a channel could not be started alone");
                    LiveError::Failed(RETRY_FAILED.to_owned())
                }
            })
    }

    fn health(&self) -> Option<LiveHealth> {
        if !matches!(*self.lock(), State::Live { .. }) {
            return None;
        }
        self.health_of_all()
    }

    fn upload_check(&self) -> UploadCheck {
        let Some(upload) = &self.upload else {
            return UploadCheck::Unknown {
                need: None,
                capacity: None,
            };
        };
        let need = self.upload_estimate().map(|estimate| estimate.need);
        let entered = upload
            .settings()
            .ok()
            .and_then(|settings| settings.upload_kbps);
        // Measure only when there is something to compare: a measure
        // sends data over the network.
        let capacity = if need.as_ref().is_some_and(|need| need.connections > 0) {
            upload.capacity(entered)
        } else {
            upload::capacity(None, entered)
        };
        upload::check(need, capacity)
    }
}

#[cfg(test)]
mod delay_tests;
#[cfg(test)]
mod terms_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod upload_tests;
