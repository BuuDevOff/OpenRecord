//! What the rules see of the application at one moment.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use futures::stream::BoxStream;
use openrecord_domain::automation::{
    compare, program_key, ItemRef, LevelGate, Moment, Needs, RecordingState, Side, SoundTarget,
    StreamState, Test,
};
use openrecord_domain::ids::SceneId;
use openrecord_domain::scene::{ItemContent, SceneCollection};
use openrecord_domain::studio::StudioCanvas;

use crate::ports::programs::ProgramsSeen;

/// What the recording and the stream do, as the composition root tells it.
#[allow(clippy::struct_excessive_bools)] // Each is a state of its own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OutputsNow {
    /// A recording runs.
    pub recording: bool,
    /// It is paused.
    pub paused: bool,
    /// The stream runs.
    pub live: bool,
    /// A channel of it is connecting again.
    pub reconnecting: bool,
    /// A channel of it gave up.
    pub failed: bool,
}

/// The scene on air on a canvas and the collection it is composed from.
pub type OnAir = Option<(SceneId, Arc<SceneCollection>)>;

/// The project and the clocks.
#[derive(Debug, Clone)]
pub struct ProjectNow {
    /// The time that only goes forward.
    pub now: Duration,
    /// The time on the wall.
    pub moment: Moment,
    /// The key of the open scene collection.
    pub collection: Option<String>,
    /// The open scene collection.
    pub scenes: Arc<SceneCollection>,
    /// The scenes on air, on the PC canvas and on the Mobile one.
    pub on_air: [OnAir; 2],
    /// The levels asked for, in dBFS; one that is not measured is not
    /// here.
    pub levels: BTreeMap<SoundTarget, f32>,
}

/// Reads the project. The rules' thread calls it when something changed.
pub trait World: Send + Sync {
    /// The project now, the levels being those `needs` asks for.
    fn look(&self, needs: &Needs) -> ProjectNow;

    /// Gives something each time the scenes or the studio change, many
    /// changes at once being one.
    fn changes(&self) -> BoxStream<'static, ()>;
}

/// Everything the rules see.
#[derive(Debug, Clone)]
pub struct Facts {
    /// The project and the clocks.
    pub project: ProjectNow,
    /// The recording and the stream.
    pub outputs: OutputsNow,
    /// The programs; `None` when they cannot be told.
    pub programs: Option<ProgramsSeen>,
}

/// Something that happened.
#[derive(Clone, PartialEq, Eq)]
pub enum Event {
    /// The program started.
    Started(String),
    /// The program ended.
    Ended(String),
    /// A plugin tells its event.
    Plugin {
        /// The plugin's identifier.
        plugin: String,
        /// The event's name.
        name: String,
    },
}

impl std::fmt::Debug for Event {
    // Without the name of a program.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Started(_) => "Started",
            Self::Ended(_) => "Ended",
            Self::Plugin { .. } => "Plugin",
        })
    }
}

impl Event {
    /// Whether `test` waits for it.
    pub(super) fn is(&self, test: &Test) -> bool {
        match (self, test) {
            (Self::Started(told), Test::ProgramStarts { program })
            | (Self::Ended(told), Test::ProgramEnds { program }) => *told == program_key(program),
            (
                Self::Plugin { plugin, name },
                Test::PluginEvent {
                    plugin: from,
                    name: wanted,
                },
            ) => name == wanted.trim() && (from.trim().is_empty() || plugin == from.trim()),
            _ => false,
        }
    }
}

/// The levels the rules compare sounds with, each with its gate, so that
/// two rules that wait for the same silence hear it together.
#[derive(Debug, Default)]
pub(super) struct Gates(BTreeMap<(SoundTarget, i8), (LevelGate, bool)>);

impl Gates {
    /// Whether the sound is over `db`, `None` when it is not measured.
    fn over(&mut self, target: SoundTarget, db: i8, project: &ProjectNow) -> Option<bool> {
        let Some(level) = project.levels.get(&target) else {
            self.0.remove(&(target, db));
            return None;
        };
        let (gate, used) = self.0.entry((target, db)).or_default();
        *used = true;
        Some(gate.read(*level, f32::from(db), project.now))
    }

    /// Forget those nobody read since the last call.
    pub(super) fn sweep(&mut self) {
        self.0.retain(|_, (_, used)| std::mem::take(used));
    }
}

const fn place(canvas: StudioCanvas) -> usize {
    match canvas {
        StudioCanvas::Pc => 0,
        StudioCanvas::Mobile => 1,
    }
}

/// Whether `item` and the group it is in are shown.
fn shown(collection: &SceneCollection, item: &ItemRef) -> Option<bool> {
    let scene = collection.scene(item.scene.id)?;
    let found = scene.item(item.id)?;
    let group = scene
        .walk()
        .find(|held| matches!(&held.content, ItemContent::Group(of) if of.iter().any(|m| m.id == item.id)));
    Some(found.visible && group.is_none_or(|group| group.visible))
}

/// Whether `item` is shown in the scene on air on its canvas.
fn item_on_air(project: &ProjectNow, item: &ItemRef) -> Option<bool> {
    let on_air = |canvas: StudioCanvas| {
        let (scene, collection) = project.on_air[place(canvas)].as_ref()?;
        if *scene != item.scene.id {
            return None;
        }
        // Another canvas shows it when it has no items of its own.
        let there = collection.scene(*scene)?.items_on(canvas);
        openrecord_domain::scene::find(there, item.id)?;
        shown(collection, item)
    };
    if StudioCanvas::ALL
        .into_iter()
        .any(|canvas| on_air(canvas) == Some(true))
    {
        return Some(true);
    }
    // Off air is false; gone is not known.
    item.in_collection(&project.scenes).map(|_| false)
}

/// The answer to `test`, `None` when nobody can tell.
pub(super) fn answer(
    test: &Test,
    facts: &Facts,
    variables: &BTreeMap<String, String>,
    gates: &mut Gates,
) -> Option<bool> {
    let project = &facts.project;
    match test {
        Test::ProgramInFront { program, title } => {
            let programs = facts.programs.as_ref()?;
            let Some(front) = &programs.front else {
                return Some(false);
            };
            let (program, title) = (program_key(program), title.trim().to_lowercase());
            Some(
                (program.is_empty() || front.program == program)
                    && (title.is_empty() || front.title.to_lowercase().contains(&title)),
            )
        }
        Test::ProgramRuns { program } => {
            let running = &facts.programs.as_ref()?.running;
            running.get(&program_key(program)).copied()
        }
        Test::Sound { of, side, db } => gates
            .over(of.target, *db, project)
            .map(|over| over == (*side == Side::Above)),
        Test::Time { from, to, days } => Some(project.moment.is_between(*from, *to, *days)),
        Test::Dates { from, to } => Some((*from..=*to).contains(&project.moment.date)),
        Test::SceneOnAir { canvas, scene } => {
            project.scenes.scene(scene.id)?;
            let on_air = project.on_air[place(*canvas)].as_ref();
            Some(on_air.is_some_and(|(id, _)| *id == scene.id))
        }
        Test::Stream(state) => Some(match state {
            StreamState::Live => facts.outputs.live,
            StreamState::Reconnecting => facts.outputs.reconnecting,
            StreamState::Failed => facts.outputs.failed,
        }),
        Test::Recording(state) => Some(match state {
            RecordingState::Running => facts.outputs.recording,
            RecordingState::Paused => facts.outputs.paused,
        }),
        Test::ItemShown { item } => shown(&project.scenes, item),
        Test::ItemOnAir { item } => item_on_air(project, item),
        Test::Variable { name, how, value } => compare(variables.get(name.trim())?, *how, value),
        Test::ProgramStarts { .. } | Test::ProgramEnds { .. } | Test::PluginEvent { .. } => {
            Some(false)
        }
    }
}
