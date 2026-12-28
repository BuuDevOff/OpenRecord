//! Which canvases clips are kept of (`TASK.md` 18.2d, ADR-0392): the
//! program's, the Mobile one or both. The Mobile canvas has a pipeline of
//! its own (ADR-0276), so its clips take a second encoder and a second
//! replay buffer, made the first time they are asked for.

use std::fmt;
use std::sync::Arc;

use openrecord_domain::canvas::CanvasMode;

use crate::ports::preferences::{ClipCanvases, PreferencesStore};
use crate::services::multi_canvas::CanvasOutputs;
use crate::services::packet_store::hook::StoreHook;
use crate::services::program_output::ProgramOutputs;
use crate::services::replay_buffer::{ReplayBuffer, ReplaySettings};

/// Why there are no clips of the Mobile canvas.
pub const NO_MOBILE_CANVAS: &str =
    "Clips of the Mobile canvas need it turned on in Settings > Video.";

/// The canvases beside the program, for the clips of the Mobile one.
#[derive(Clone)]
pub struct ClipsBeside {
    /// The canvases.
    pub canvases: Arc<dyn CanvasOutputs>,
    /// Where the clips of the Mobile canvas wait, which may be on the disk;
    /// `None` for memory of their own.
    pub hook: Option<Arc<StoreHook>>,
}

impl fmt::Debug for ClipsBeside {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClipsBeside").finish_non_exhaustive()
    }
}

/// What clips are kept of now.
#[derive(Debug, Clone)]
pub struct ClippedCanvases {
    /// Whether the program's canvas is one.
    pub program: bool,
    /// The outputs of the Mobile canvas, beside the program.
    pub mobile: Option<Arc<ProgramOutputs>>,
    /// The Mobile canvas is asked for and this computer composes none now.
    pub no_mobile: bool,
}

impl ClippedCanvases {
    /// What `chosen` asks of `canvases`. A program that is the Mobile canvas
    /// itself, the first one turned on, is its own clip.
    #[must_use]
    pub fn of(chosen: ClipCanvases, canvases: Option<&Arc<dyn CanvasOutputs>>) -> Self {
        let mut clipped = Self {
            program: chosen != ClipCanvases::Mobile,
            mobile: None,
            no_mobile: false,
        };
        if chosen == ClipCanvases::Program {
            return clipped;
        }
        let mobile = canvases.and_then(|canvases| {
            let set = canvases.canvas_set()?;
            let mobile = set
                .enabled()
                .find(|canvas| canvas.settings().mode == CanvasMode::Mobile)?
                .id();
            Some((canvases, mobile))
        });
        match mobile {
            Some((canvases, mobile)) if canvases.primary() == Some(mobile) => {
                clipped.program = true;
            }
            Some((canvases, mobile)) => {
                clipped.mobile = canvases.outputs(mobile).ok();
                clipped.no_mobile = clipped.mobile.is_none();
            }
            None => clipped.no_mobile = true,
        }
        clipped
    }
}

/// Give `outputs` a replay buffer with the settings `preferences` keep, or
/// give the one they have those of now. Settings that cannot be read change
/// nothing.
pub(crate) fn feed_replay(outputs: &ProgramOutputs, preferences: &dyn PreferencesStore) {
    let kept = preferences.replay_preferences();
    let settings = match kept {
        Ok(kept) => kept
            .and_then(|kept| kept.settings())
            .unwrap_or_default()
            .where_kept(preferences),
        Err(_) if outputs.replay().is_some() => return,
        Err(_) => ReplaySettings::default(),
    };
    match outputs.replay() {
        Some(replay) => replay.follow(settings),
        None => outputs.set_replay(Some(Arc::new(ReplayBuffer::new(settings)))),
    }
}
