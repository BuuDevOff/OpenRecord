//! A switched-off canvas preview draws nothing and costs nothing, shown
//! with ports that count every call.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::ids::CanvasId;

use super::*;
use crate::ports::program::PreviewStatus;
use crate::services::multi_canvas::{
    plan, CanvasDemand, CaptureKey, CaptureKind, OutputId, OutputRoute, SharedCaptures,
};

const PC: CanvasId = CanvasId::from_raw(1);
const MOBILE: CanvasId = CanvasId::from_raw(2);

/// A preview port that counts its calls and returns a frame while
/// started.
#[derive(Default)]
struct Counting {
    starts: Mutex<Vec<(u32, u32)>>,
    stops: AtomicUsize,
    reads: AtomicUsize,
    running: Mutex<bool>,
}

impl Counting {
    fn starts(&self) -> Vec<(u32, u32)> {
        self.starts.lock().unwrap().clone()
    }

    fn stops(&self) -> usize {
        self.stops.load(Ordering::SeqCst)
    }

    fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }

    /// Every call the port received.
    fn calls(&self) -> usize {
        self.starts().len() + self.stops() + self.reads()
    }
}

impl ProgramPreview for Counting {
    fn status(&self) -> PreviewStatus {
        self.reads.fetch_add(1, Ordering::SeqCst);
        PreviewStatus::Stopped
    }

    fn start(&self, width: u32, height: u32) {
        self.starts.lock().unwrap().push((width, height));
        *self.running.lock().unwrap() = true;
    }

    fn stop(&self) {
        self.stops.fetch_add(1, Ordering::SeqCst);
        *self.running.lock().unwrap() = false;
    }

    fn latest(&self) -> Option<Arc<PreviewFrame>> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.running.lock().unwrap().then(|| {
            Arc::new(PreviewFrame {
                width: 2,
                height: 2,
                bgra: Arc::from(vec![0_u8; 16]),
                sequence: 1,
            })
        })
    }

    fn drawn(&self) -> Option<DrawnFrame> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        None
    }
}

fn previews() -> (CanvasPreviews, Arc<Counting>, Arc<Counting>) {
    let pc = Arc::new(Counting::default());
    let mobile = Arc::new(Counting::default());
    let previews = CanvasPreviews::new(vec![
        (PC, Arc::clone(&pc) as Arc<dyn ProgramPreview>),
        (MOBILE, Arc::clone(&mobile) as Arc<dyn ProgramPreview>),
    ]);
    (previews, pc, mobile)
}

#[test]
fn every_preview_is_on_until_switched_off() {
    let mut switches = PreviewSwitches::new();
    assert!(switches.is_on(PC) && switches.is_on(MOBILE));
    assert!(switches.set(MOBILE, false));
    assert!(!switches.set(MOBILE, false));
    assert!(!switches.is_on(MOBILE));
    assert_eq!(switches.switched_off().collect::<Vec<_>>(), vec![MOBILE]);
    assert!(switches.set(MOBILE, true));
    assert!(switches.is_on(MOBILE));
}

#[test]
fn a_switched_off_preview_never_calls_its_port() {
    let (mut previews, pc, mobile) = previews();
    previews.set_enabled(MOBILE, false);
    for size in [(640, 360), (800, 450), (640, 360)] {
        previews.show(PC, Some(size));
        previews.show(MOBILE, Some((size.1, size.0)));
        assert!(previews.latest(PC).is_some());
        assert!(previews.latest(MOBILE).is_none());
        assert!(previews.drawn(MOBILE).is_none());
    }
    previews.show(MOBILE, None);
    previews.stop_all();
    assert_eq!(mobile.calls(), 0, "the switched-off port was called");
    assert!(!previews.is_running(MOBILE));
    // The PC preview ran, resized twice, and stopped once.
    assert_eq!(pc.starts(), vec![(640, 360), (800, 450), (640, 360)]);
    assert_eq!(pc.stops(), 1);
}

#[test]
fn switching_off_a_running_preview_stops_it_once() {
    let (mut previews, pc, _) = previews();
    previews.show(PC, Some((640, 360)));
    assert!(previews.is_running(PC));
    let reads = pc.reads();
    assert!(previews.set_enabled(PC, false));
    assert_eq!(pc.stops(), 1);
    assert!(!previews.is_running(PC));
    // Later shows and reads do not reach the port.
    previews.show(PC, Some((640, 360)));
    previews.show(PC, None);
    assert!(previews.latest(PC).is_none());
    previews.stop_all();
    assert_eq!(pc.stops(), 1);
    assert_eq!(pc.starts().len(), 1);
    assert_eq!(pc.reads(), reads);
    // Switched on again, the next show starts it.
    assert!(previews.set_enabled(PC, true));
    assert_eq!(pc.starts().len(), 1);
    previews.show(PC, Some((640, 360)));
    assert_eq!(pc.starts().len(), 2);
}

#[test]
fn a_hidden_well_stops_its_preview_and_a_still_size_does_not_restart_it() {
    let (mut previews, pc, _) = previews();
    previews.show(PC, Some((640, 360)));
    previews.show(PC, Some((640, 360)));
    assert_eq!(pc.starts().len(), 1);
    previews.show(PC, None);
    previews.show(PC, None);
    assert_eq!(pc.stops(), 1);
    assert!(previews.latest(PC).is_none());
}

#[test]
fn a_removed_or_disabled_canvas_stops_and_is_forgotten() {
    let (mut previews, pc, mobile) = previews();
    let mut set = CanvasSet::standard();
    previews.show(PC, Some((640, 360)));
    previews.show(MOBILE, Some((360, 640)));
    previews.set_enabled(PC, false);
    set.set_enabled(MOBILE, false).unwrap();
    previews.retain_in(&set);
    assert_eq!(mobile.stops(), 1);
    assert_eq!(pc.stops(), 1);
    // PC is still in the set: its switch is kept.
    assert!(!previews.switches().is_on(PC));

    let mut switches = PreviewSwitches::new();
    switches.set(MOBILE, false);
    let mut set = CanvasSet::standard();
    set.remove(MOBILE).unwrap();
    switches.retain_in(&set);
    assert_eq!(switches.switched_off().count(), 0);
}

#[test]
fn previews_keep_enabled_shown_and_switched_on_or_projected_canvases() {
    let mut set = CanvasSet::standard();
    let mut switches = PreviewSwitches::new();
    let both = [PC, MOBILE];
    assert_eq!(switches.previews(&set, &both, &[]), vec![PC, MOBILE]);
    switches.set(MOBILE, false);
    assert_eq!(switches.previews(&set, &both, &[]), vec![PC]);
    // A projector shows the canvas whatever its switch.
    assert_eq!(switches.previews(&set, &both, &[MOBILE]), vec![PC, MOBILE]);
    // Not shown and not projected: nothing.
    assert_eq!(switches.previews(&set, &[], &[]).len(), 0);
    // A disabled canvas never previews, projected or not.
    set.set_enabled(MOBILE, false).unwrap();
    assert_eq!(switches.previews(&set, &both, &[MOBILE]), vec![PC]);
}

fn display(target: &str) -> CaptureKey {
    CaptureKey {
        kind: CaptureKind::Display,
        target: target.to_owned(),
        cursor: true,
    }
}

/// Through the canvas plan: a canvas whose preview is switched off and
/// which nothing else reads is idle, its captures are never asked for and
/// none is opened.
#[test]
fn a_switched_off_preview_leaves_its_canvas_idle_with_no_capture_opened() {
    let set = CanvasSet::standard();
    let mut switches = PreviewSwitches::new();
    switches.set(MOBILE, false);
    let shown = switches.previews(&set, &[PC, MOBILE], &[]);
    let asked: RefCell<Vec<CanvasId>> = RefCell::new(Vec::new());
    let captures_of = |canvas: CanvasId| {
        asked.borrow_mut().push(canvas);
        if canvas == PC {
            vec![display("main")]
        } else {
            vec![display("phone-only")]
        }
    };
    let outputs: [OutputRoute<&str>; 0] = [];
    let planned = plan(
        &CanvasDemand {
            canvases: &set,
            outputs: &outputs,
            previews: &shown,
        },
        &captures_of,
    );
    assert_eq!(planned.idle, vec![MOBILE]);
    assert!(planned.run(MOBILE).is_none());
    assert_eq!(asked.borrow().as_slice(), &[PC]);
    assert_eq!(planned.session_count(), 0);

    let opened: RefCell<Vec<CaptureKey>> = RefCell::new(Vec::new());
    let mut captures: SharedCaptures<()> = SharedCaptures::new();
    let changes = captures.apply(&planned.captures, |key, _| {
        opened.borrow_mut().push(key.clone());
        Ok::<(), ()>(())
    });
    assert_eq!(opened.borrow().as_slice(), &[display("main")]);
    assert_eq!(changes.opened, vec![display("main")]);

    // Switching the PC preview off too closes its capture; nothing runs.
    switches.set(PC, false);
    let shown = switches.previews(&set, &[PC, MOBILE], &[]);
    let planned = plan(
        &CanvasDemand {
            canvases: &set,
            outputs: &outputs,
            previews: &shown,
        },
        &captures_of,
    );
    assert_eq!(planned.runs.len(), 0);
    let changes = captures.apply(&planned.captures, |key, _| {
        opened.borrow_mut().push(key.clone());
        Ok::<(), ()>(())
    });
    assert_eq!(changes.closed, vec![display("main")]);
    assert_eq!(captures.len(), 0);
    assert_eq!(opened.borrow().len(), 1);
}

/// A recording routed to a canvas whose preview is off still runs: the
/// switch saves the preview's work only, never an output.
#[test]
fn a_switched_off_preview_keeps_the_canvas_outputs() {
    let set = CanvasSet::standard();
    let mut switches = PreviewSwitches::new();
    switches.set(PC, false);
    let shown = switches.previews(&set, &[PC], &[]);
    let outputs = [OutputRoute {
        output: OutputId::Recording,
        canvas: PC,
        profile: "h264",
    }];
    let asked = Cell::new(0);
    let planned = plan(
        &CanvasDemand {
            canvases: &set,
            outputs: &outputs,
            previews: &shown,
        },
        &|_| {
            asked.set(asked.get() + 1);
            vec![display("main")]
        },
    );
    let run = planned.run(PC).expect("the recording's canvas runs");
    assert!(!run.preview);
    assert!(run.encodes());
    assert_eq!(asked.get(), 1);
}
