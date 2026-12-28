//! Clips of the program's canvas, of the Mobile one and of both (ADR-0392).

use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::ClipCanvases;
use openrecord_application::services::multi_canvas::CanvasRefusal;
use openrecord_domain::canvas::{CanvasSet, CanvasSetup, ConfiguredCanvas};
use openrecord_domain::ids::CanvasId;

use super::*;

/// The standard set, with the PC canvas on the program and the Mobile one,
/// if any, on `mobile`.
struct Beside {
    set: CanvasSet,
    mobile: Arc<ProgramOutputs>,
}

impl CanvasOutputs for Beside {
    fn canvas_set(&self) -> Option<CanvasSet> {
        Some(self.set.clone())
    }

    fn primary(&self) -> Option<CanvasId> {
        self.set.enabled().next().map(ConfiguredCanvas::id)
    }

    fn outputs(&self, _canvas: CanvasId) -> Result<Arc<ProgramOutputs>, CanvasRefusal> {
        Ok(Arc::clone(&self.mobile))
    }
}

/// A saver of clips of `chosen` where the program and the Mobile canvas
/// hold `held`, the Mobile one turned on if `on`.
fn saver_of(
    scratch: &Scratch,
    chosen: ClipCanvases,
    on: bool,
    held: [Option<Arc<ReplayBuffer>>; 2],
) -> ReplaySaver {
    let mut set = CanvasSet::standard();
    if !on {
        set.apply_setup(CanvasSetup::PcOnly).unwrap();
    }
    let preferences = InMemoryPreferencesStore::default();
    preferences
        .save_clip_preferences(&ClipPreferences {
            canvases: chosen,
            ..ClipPreferences::default()
        })
        .unwrap();
    let [program, mobile] = held.map(outputs_with);
    saver(
        program,
        folder(&scratch.0, RecordingContainer::Matroska),
        space(PLENTY),
        Arc::new(LineMuxer::default()),
    )
    .with_clip_choices(Arc::new(preferences))
    .with_canvases(Some(Arc::new(Beside { set, mobile })))
}

fn full() -> Arc<ReplayBuffer> {
    filled(VideoCodec::Av1)
}

fn names(saved: &SavedClips) -> Vec<String> {
    let name = |clip: &SavedReplay| {
        clip.path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned()
    };
    saved.clips.iter().map(name).collect()
}

const PC: &str = "Replay 2026-12-22 14-03-05.mkv";
const MOBILE: &str = "Replay 2026-12-22 14-03-05.mobile.mkv";

#[test]
fn a_press_saves_the_canvases_chosen_each_in_its_file() {
    for (chosen, files) in [
        (ClipCanvases::Program, vec![PC]),
        (ClipCanvases::Mobile, vec![MOBILE]),
        (ClipCanvases::Both, vec![PC, MOBILE]),
    ] {
        let scratch = Scratch::new(&format!("canvases-{chosen:?}"));
        let saver = saver_of(&scratch, chosen, true, [Some(full()), Some(full())]);
        let written = saver.save_clips(ClipLength::Whole).expect("saved");
        assert_eq!(names(&written), files, "{chosen:?}");
        assert_eq!(written.missed, None);
    }
}

#[test]
fn a_canvas_that_holds_nothing_is_left_out_when_the_other_does() {
    let scratch = Scratch::new("canvases-one-empty");
    let empty = || Some(replay_buffer());
    let saver = saver_of(&scratch, ClipCanvases::Both, true, [Some(full()), empty()]);
    let written = saver.save_clips(ClipLength::Whole).expect("saved");
    assert_eq!(
        (names(&written), written.missed),
        (vec![PC.to_owned()], None)
    );

    let scratch = Scratch::new("canvases-both-empty");
    let saver = saver_of(&scratch, ClipCanvases::Both, true, [empty(), empty()]);
    assert_eq!(
        saver.save_clips(ClipLength::Whole),
        Err(ReplaySaveError::Empty)
    );
}

#[test]
fn a_mobile_canvas_that_is_off_is_said_only_when_nothing_else_is_asked_for() {
    let scratch = Scratch::new("canvases-off");
    let saver = saver_of(
        &scratch,
        ClipCanvases::Mobile,
        false,
        [Some(full()), Some(full())],
    );
    assert_eq!(
        saver.save_clips(ClipLength::Whole),
        Err(ReplaySaveError::NoMobile)
    );
    let saver = saver_of(
        &scratch,
        ClipCanvases::Both,
        false,
        [Some(full()), Some(full())],
    );
    let written = saver.save_clips(ClipLength::Whole).expect("saved");
    assert_eq!(names(&written), [PC]);
}

#[test]
fn a_canvas_that_could_not_be_saved_is_told_beside_the_one_that_was() {
    let scratch = Scratch::new("canvases-refused");
    let saver = saver_of(&scratch, ClipCanvases::Both, true, [Some(full()), None]);
    let written = saver.save_clips(ClipLength::Whole).expect("saved");
    assert_eq!(written.clips.len(), 1);
    assert_eq!(
        written.missed.expect("the reason").to_string(),
        "Only one of the two canvases was saved. The replay buffer is off."
    );
}
