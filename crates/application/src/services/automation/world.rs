//! The project as the rules see it, read from the services that own it.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures::stream::{self, BoxStream};
use futures::StreamExt as _;
use openrecord_domain::audio_routing::BusKind;
use openrecord_domain::automation::{Date, Moment, Needs, SoundTarget};
use openrecord_domain::studio::StudioCanvas;

use super::facts::{ProjectNow, World};
use crate::ports::audio_engine::{MeterTarget, SourceKey};
use crate::ports::audio_meters::{AudioMeterLevels, MeterLevels};
use crate::ports::recorder::LocalTime;
use crate::services::audio_routing::AudioRoutingService;
use crate::services::studio::StudioService;

/// Reads the time on the wall.
pub type WallClock = Arc<dyn Fn() -> LocalTime + Send + Sync>;

/// The scenes, the studio and the mixer of the application.
pub struct ProjectWorld {
    studio: Arc<StudioService>,
    routing: Option<Arc<AudioRoutingService>>,
    levels: Arc<dyn AudioMeterLevels>,
    wall: WallClock,
    started: Instant,
    /// Kept between looks, so that listening allocates nothing.
    read: Mutex<Vec<MeterLevels>>,
}

impl std::fmt::Debug for ProjectWorld {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProjectWorld").finish_non_exhaustive()
    }
}

impl ProjectWorld {
    /// The world of `studio`, the mixer `routing` and its `levels`, at the
    /// time `wall` says.
    #[must_use]
    pub fn new(
        studio: Arc<StudioService>,
        routing: Option<Arc<AudioRoutingService>>,
        levels: Arc<dyn AudioMeterLevels>,
        wall: WallClock,
    ) -> Self {
        Self {
            studio,
            routing,
            levels,
            wall,
            started: Instant::now(),
            read: Mutex::default(),
        }
    }

    /// The levels of the sounds `needs` names: the loudest channel over the
    /// last 0.3 s.
    fn levels(&self, needs: &Needs) -> BTreeMap<SoundTarget, f32> {
        let (Some(routing), false) = (&self.routing, needs.sounds.is_empty()) else {
            return BTreeMap::new();
        };
        let document = routing.document();
        let mut read = self.read.lock().unwrap_or_else(PoisonError::into_inner);
        self.levels.levels(&mut read);
        let measured = |target: SoundTarget| {
            let meter = match target {
                SoundTarget::Input(id) => MeterTarget::Source(SourceKey(id.get())),
                SoundTarget::Bus(id) if document.bus(id)?.kind == BusKind::Master => {
                    MeterTarget::Master
                }
                SoundTarget::Bus(id) => MeterTarget::Bus(id),
                SoundTarget::Track(id) => MeterTarget::Track(id),
            };
            let levels = read.iter().find(|levels| levels.target == meter)?;
            let channels = usize::from(levels.channels).min(levels.rms_dbfs.len());
            let loudest = levels.rms_dbfs[..channels]
                .iter()
                .copied()
                .fold(f32::NEG_INFINITY, f32::max);
            Some((target, loudest))
        };
        needs
            .sounds
            .iter()
            .filter_map(|target| measured(*target))
            .collect()
    }
}

/// `time` as rules read it.
fn moment(time: LocalTime) -> Moment {
    Moment {
        date: Date {
            year: time.year,
            month: time.month,
            day: time.day,
        },
        minute: u16::from(time.hour) * 60 + u16::from(time.minute),
        second: time.second,
    }
}

impl World for ProjectWorld {
    fn changes(&self) -> BoxStream<'static, ()> {
        let scenes = stream::unfold(self.studio.scenes().subscribe(), |mut scenes| async {
            scenes.changed().await.map(|_| ((), scenes))
        });
        let studio = stream::unfold(self.studio.subscribe(), |mut studio| async {
            studio.changed().await.map(|_| ((), studio))
        });
        stream::select(scenes, studio).boxed()
    }

    fn look(&self, needs: &Needs) -> ProjectNow {
        let on_air = StudioCanvas::ALL.map(|canvas| {
            // The Program, in studio mode or not: a rule can put a scene on
            // one canvas alone.
            let program = || self.studio.program(canvas);
            let (scene, on_air) = self.studio.on_air(canvas, program);
            scene.map(|scene| (scene, on_air.scenes))
        });
        let (key, scenes) = self.studio.scenes().keyed_snapshot();
        ProjectNow {
            now: Instant::now()
                .checked_duration_since(self.started)
                .unwrap_or(Duration::ZERO),
            moment: moment((self.wall)()),
            collection: key.map(|key| key.as_str().to_owned()),
            scenes,
            on_air,
            levels: self.levels(needs),
        }
    }
}
