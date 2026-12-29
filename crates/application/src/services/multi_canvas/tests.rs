//! Simultaneous canvases and single-canvas modes on fakes: what runs,
//! what encodes and what is captured.

use std::cell::RefCell;
use std::rc::Rc;

use openrecord_domain::canvas::{AspectPreset, CanvasSet, CanvasSettings, CanvasSetup, Size};
use openrecord_domain::ids::{CanvasId, DestinationId, SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{render_list, ItemContent, Scene, SceneCollection, SceneItem};
use openrecord_domain::source::{CaptureTarget, Source, SourceKind};
use openrecord_media_core::FrameRate;

use super::*;

/// Encoder profile of the tests: a name.
type Profile = &'static str;

fn display(target: &str) -> CaptureKey {
    CaptureKey {
        kind: CaptureKind::Display,
        target: target.to_owned(),
        cursor: true,
    }
}

fn camera(target: &str) -> CaptureKey {
    CaptureKey {
        kind: CaptureKind::VideoDevice,
        target: target.to_owned(),
        cursor: false,
    }
}

fn ids(set: &CanvasSet) -> (CanvasId, CanvasId) {
    (set.canvases()[0].id(), set.canvases()[1].id())
}

fn route(output: OutputId, canvas: CanvasId, profile: Profile) -> OutputRoute<Profile> {
    OutputRoute {
        output,
        canvas,
        profile,
    }
}

fn destination(raw: u64) -> OutputId {
    OutputId::Destination(DestinationId::from_raw(raw))
}

/// The PC canvas shows the main display and a camera; the Mobile canvas
/// shows the same display and a second camera.
fn scenes(pc: CanvasId) -> impl Fn(CanvasId) -> Vec<CaptureKey> {
    move |canvas| {
        if canvas == pc {
            vec![display("main"), camera("cam-a")]
        } else {
            vec![display("main"), camera("cam-b")]
        }
    }
}

fn run_plan(
    set: &CanvasSet,
    outputs: &[OutputRoute<Profile>],
    previews: &[CanvasId],
) -> CanvasPlan<Profile> {
    let (pc, _) = ids(set);
    plan(
        &CanvasDemand {
            canvases: set,
            outputs,
            previews,
        },
        &scenes(pc),
    )
}

#[test]
fn pc_only_runs_the_pc_canvas_and_nothing_of_the_mobile_one() {
    let mut set = CanvasSet::standard();
    set.apply_setup(CanvasSetup::PcOnly).unwrap();
    let (pc, mobile) = ids(&set);
    // The mobile preview is shown and something is routed to the disabled
    // canvas: neither makes it run.
    let plan = run_plan(
        &set,
        &[
            route(OutputId::Recording, pc, "record"),
            route(destination(1), mobile, "stream"),
        ],
        &[pc, mobile],
    );

    assert_eq!(plan.runs.len(), 1);
    let run = plan.run(pc).unwrap();
    assert!(run.preview && run.encodes());
    assert_eq!(run.settings, CanvasSettings::standard_pc());
    assert!(plan.run(mobile).is_none());
    assert_eq!(plan.disabled, vec![mobile]);
    assert_eq!(
        plan.refused,
        vec![RefusedOutput {
            output: destination(1),
            canvas: mobile,
            reason: RefusalReason::CanvasDisabled,
        }]
    );
    let keys: Vec<_> = plan.captures.iter().map(|need| need.key.clone()).collect();
    assert_eq!(keys, vec![display("main"), camera("cam-a")]);
    assert_eq!(plan.session_count(), 1);
}

#[test]
fn mobile_only_runs_the_mobile_canvas_alone() {
    let mut set = CanvasSet::standard();
    set.apply_setup(CanvasSetup::MobileOnly).unwrap();
    let (pc, mobile) = ids(&set);
    let plan = run_plan(&set, &[route(destination(1), mobile, "stream")], &[]);

    assert_eq!(plan.runs.len(), 1);
    let run = plan.run(mobile).unwrap();
    assert!(!run.preview && run.encodes());
    assert_eq!(plan.disabled, vec![pc]);
    let keys: Vec<_> = plan.captures.iter().map(|need| need.key.clone()).collect();
    assert_eq!(keys, vec![display("main"), camera("cam-b")]);
}

#[test]
fn an_enabled_canvas_nothing_reads_draws_and_encodes_nothing() {
    let set = CanvasSet::standard();
    let (pc, mobile) = ids(&set);
    assert_eq!(set.setup(), CanvasSetup::Dual);
    let plan = run_plan(&set, &[route(OutputId::Recording, pc, "record")], &[]);

    assert_eq!(plan.runs.len(), 1);
    assert!(plan.run(pc).is_some());
    assert_eq!(plan.idle, vec![mobile]);
    assert!(
        plan.captures.iter().all(|need| need.key != camera("cam-b")),
        "the idle canvas's own sources are not captured"
    );
    assert!(plan.captures.iter().all(|need| need.canvases == vec![pc]));
}

#[test]
fn nothing_runs_when_nothing_is_asked() {
    let set = CanvasSet::standard();
    let (pc, mobile) = ids(&set);
    let plan = run_plan(&set, &[], &[]);
    assert_eq!(plan.runs, vec![]);
    assert_eq!(plan.idle, vec![pc, mobile]);
    assert_eq!(plan.captures, vec![]);
    assert_eq!(plan.session_count(), 0);
}

#[test]
fn a_canvas_that_only_previews_encodes_nothing() {
    let set = CanvasSet::standard();
    let (pc, mobile) = ids(&set);
    let plan = run_plan(&set, &[route(OutputId::Recording, pc, "record")], &[mobile]);

    let run = plan.run(mobile).unwrap();
    assert!(run.preview);
    assert!(!run.encodes());
    assert_eq!(plan.session_count(), 1, "only the PC recording encodes");
}

#[test]
fn both_canvases_share_one_display_capture() {
    let set = CanvasSet::standard();
    let (pc, mobile) = ids(&set);
    let plan = run_plan(
        &set,
        &[
            route(OutputId::Recording, pc, "record"),
            route(destination(1), mobile, "stream"),
        ],
        &[],
    );

    assert_eq!(plan.runs.len(), 2);
    let shared: Vec<_> = plan
        .captures
        .iter()
        .filter(|need| need.key == display("main"))
        .collect();
    assert_eq!(shared.len(), 1, "one need for the display");
    assert_eq!(shared[0].canvases, vec![pc, mobile]);
    assert_eq!(plan.captures.len(), 3, "display, camera A, camera B");

    let opened = RefCell::new(Vec::new());
    let mut captures = SharedCaptures::new();
    let changes = captures.apply(&plan.captures, |key, _| {
        opened.borrow_mut().push(key.clone());
        Ok::<_, ()>(())
    });
    assert_eq!(
        opened.into_inner(),
        vec![display("main"), camera("cam-a"), camera("cam-b")],
        "every capture opens once, the shared display included"
    );
    assert_eq!(changes.opened.len(), 3);
    assert_eq!(captures.canvases(&display("main")), &[pc, mobile]);
}

#[test]
fn outputs_with_one_profile_share_one_encoder_session() {
    let set = CanvasSet::standard();
    let (pc, mobile) = ids(&set);
    let plan = run_plan(
        &set,
        &[
            route(OutputId::Recording, pc, "cq"),
            route(destination(1), pc, "6000k"),
            route(OutputId::ReplayBuffer, pc, "cq"),
            route(destination(2), pc, "6000k"),
            route(destination(3), mobile, "6000k"),
            route(OutputId::VirtualCamera, pc, "raw"),
        ],
        &[],
    );

    let pc_run = plan.run(pc).unwrap();
    assert_eq!(
        pc_run.sessions,
        vec![
            EncoderSession {
                profile: "cq",
                outputs: vec![OutputId::Recording, OutputId::ReplayBuffer],
            },
            EncoderSession {
                profile: "6000k",
                outputs: vec![destination(1), destination(2)],
            },
            EncoderSession {
                profile: "raw",
                outputs: vec![OutputId::VirtualCamera],
            },
        ]
    );
    let mobile_run = plan.run(mobile).unwrap();
    assert_eq!(
        mobile_run.sessions,
        vec![EncoderSession {
            profile: "6000k",
            outputs: vec![destination(3)],
        }],
        "equal profiles on another canvas are another session"
    );
    assert_eq!(plan.session_count(), 4);
}

#[test]
fn outputs_are_refused_rather_than_moved() {
    let set = CanvasSet::standard();
    let (pc, mobile) = ids(&set);
    let missing = CanvasId::from_raw(99);
    let plan = run_plan(
        &set,
        &[
            route(OutputId::Recording, pc, "record"),
            route(OutputId::Recording, mobile, "record"),
            route(destination(1), missing, "stream"),
        ],
        &[],
    );
    assert_eq!(
        plan.refused,
        vec![
            RefusedOutput {
                output: OutputId::Recording,
                canvas: mobile,
                reason: RefusalReason::AlreadyRouted,
            },
            RefusedOutput {
                output: destination(1),
                canvas: missing,
                reason: RefusalReason::UnknownCanvas,
            },
        ]
    );
    assert_eq!(plan.idle, vec![mobile]);
}

#[test]
fn each_canvas_keeps_its_own_size_and_rate_and_the_capture_follows_the_fastest() {
    let mut set = CanvasSet::standard();
    let (pc, mobile) = ids(&set);
    set.set_size(pc, Size::new(2560, 1440)).unwrap();
    set.set_frame_rate(pc, FrameRate::FPS_30).unwrap();
    set.set_preset(mobile, AspectPreset::Portrait).unwrap();
    let plan = run_plan(
        &set,
        &[
            route(OutputId::Recording, pc, "record"),
            route(destination(1), mobile, "stream"),
        ],
        &[],
    );

    let pc_run = plan.run(pc).unwrap();
    let mobile_run = plan.run(mobile).unwrap();
    assert_eq!(pc_run.settings.size, Size::new(2560, 1440));
    assert_eq!(pc_run.settings.frame_rate, FrameRate::FPS_30);
    assert_eq!(mobile_run.settings.size, Size::new(1080, 1350));
    assert_eq!(mobile_run.settings.frame_rate, FrameRate::FPS_60);

    let rate_of = |key: &CaptureKey| {
        plan.captures
            .iter()
            .find(|need| &need.key == key)
            .unwrap()
            .frame_rate
    };
    assert_eq!(
        rate_of(&display("main")),
        FrameRate::FPS_60,
        "shared: fastest"
    );
    assert_eq!(rate_of(&camera("cam-a")), FrameRate::FPS_30, "PC only");
    assert_eq!(rate_of(&camera("cam-b")), FrameRate::FPS_60, "Mobile only");
}

/// A capture session that logs when it is dropped.
struct Session {
    key: CaptureKey,
    frame_rate: FrameRate,
    log: Rc<RefCell<Vec<String>>>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.log.borrow_mut().push(format!(
            "close {} @{}",
            self.key.target, self.frame_rate.num
        ));
    }
}

fn opener(
    log: &Rc<RefCell<Vec<String>>>,
) -> impl FnMut(&CaptureKey, FrameRate) -> Result<Session, ()> + '_ {
    move |key, frame_rate| {
        log.borrow_mut()
            .push(format!("open {} @{}", key.target, frame_rate.num));
        Ok(Session {
            key: key.clone(),
            frame_rate,
            log: Rc::clone(log),
        })
    }
}

#[test]
fn a_shared_capture_opens_with_the_first_canvas_and_closes_with_the_last() {
    let mut set = CanvasSet::standard();
    let (pc, mobile) = ids(&set);
    set.set_frame_rate(pc, FrameRate::FPS_30).unwrap();
    let only_display = |_: CanvasId| vec![display("main")];
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut captures = SharedCaptures::new();
    let mut step = |outputs: &[OutputRoute<Profile>]| {
        let plan = plan(
            &CanvasDemand {
                canvases: &set,
                outputs,
                previews: &[],
            },
            &only_display,
        );
        captures.apply(&plan.captures, opener(&log))
    };

    // Record the PC canvas: the display opens at 30 fps.
    let changes = step(&[route(OutputId::Recording, pc, "record")]);
    assert_eq!(changes.opened, vec![display("main")]);
    // Stream the Mobile canvas too: no second session, the display is
    // reopened at the Mobile canvas's 60 fps.
    let changes = step(&[
        route(OutputId::Recording, pc, "record"),
        route(destination(1), mobile, "stream"),
    ]);
    assert_eq!(changes.opened, vec![]);
    assert_eq!(
        changes.retimed,
        vec![Retimed {
            key: display("main"),
            from: FrameRate::FPS_30,
            to: FrameRate::FPS_60,
        }]
    );
    assert_eq!(changes.reshared, vec![display("main")]);
    // The same again changes nothing.
    let changes = step(&[
        route(OutputId::Recording, pc, "record"),
        route(destination(1), mobile, "stream"),
    ]);
    assert!(changes.is_empty());
    // Stop the recording: the stream keeps the display at 60 fps.
    let changes = step(&[route(destination(1), mobile, "stream")]);
    assert!(changes.closed.is_empty() && changes.retimed.is_empty());
    assert_eq!(changes.reshared, vec![display("main")]);
    // Stop the stream: the display closes.
    let changes = step(&[]);
    assert_eq!(changes.closed, vec![display("main")]);

    assert!(captures.is_empty());
    assert_eq!(
        *log.borrow(),
        vec![
            "open main @30",
            "open main @60",
            "close main @30",
            "close main @60",
        ],
        "a reopen opens the new session before the old one closes"
    );
}

#[test]
fn a_failed_reopen_keeps_the_running_session() {
    let mut captures = SharedCaptures::new();
    let need = |rate: FrameRate| CaptureNeed {
        key: display("main"),
        frame_rate: rate,
        canvases: vec![CanvasId::from_raw(1)],
    };
    let changes = captures.apply(&[need(FrameRate::FPS_30)], |_, rate| Ok::<_, &str>(rate));
    assert_eq!(changes.opened, vec![display("main")]);

    let changes = captures.apply(&[need(FrameRate::FPS_60)], |_, _| Err("busy"));
    assert_eq!(
        changes.failed,
        vec![FailedCapture {
            key: display("main"),
            error: "busy",
        }]
    );
    assert_eq!(changes.retimed, vec![]);
    assert_eq!(captures.session(&display("main")), Some(&FrameRate::FPS_30));
    assert_eq!(
        captures.frame_rate(&display("main")),
        Some(FrameRate::FPS_30)
    );
}

/// A camera's session: the device is in use while one lives.
struct Device {
    frame_rate: FrameRate,
    live: Rc<RefCell<usize>>,
}

impl Drop for Device {
    fn drop(&mut self) {
        *self.live.borrow_mut() -= 1;
    }
}

/// Opens a camera unless a session of it lives, or `refused` lists the
/// rate; logs every open asked for.
fn device_opener<'a>(
    live: &'a Rc<RefCell<usize>>,
    log: &'a RefCell<Vec<u32>>,
    refused: &'a [FrameRate],
) -> impl FnMut(&CaptureKey, FrameRate) -> Result<Device, &'static str> + 'a {
    move |_, frame_rate| {
        log.borrow_mut().push(frame_rate.num);
        if *live.borrow() > 0 {
            return Err("in use");
        }
        if refused.contains(&frame_rate) {
            return Err("refused");
        }
        *live.borrow_mut() += 1;
        Ok(Device {
            frame_rate,
            live: Rc::clone(live),
        })
    }
}

#[test]
fn a_camera_is_closed_before_it_opens_faster_and_never_reopened_slower() {
    let mut captures = SharedCaptures::new();
    let (pc, mobile) = (CanvasId::from_raw(1), CanvasId::from_raw(2));
    let need = |rate: FrameRate, canvases: Vec<CanvasId>| CaptureNeed {
        key: camera("cam-a"),
        frame_rate: rate,
        canvases,
    };
    let live = Rc::new(RefCell::new(0));
    let log = RefCell::new(Vec::new());

    // The Mobile canvas at 30 fps opens the camera.
    let changes = captures.apply(
        &[need(FrameRate::FPS_30, vec![mobile])],
        device_opener(&live, &log, &[]),
    );
    assert_eq!(changes.opened, vec![camera("cam-a")]);
    // The PC canvas at 60 fps joins: the camera, which opens once, closes
    // and opens again faster.
    let changes = captures.apply(
        &[need(FrameRate::FPS_60, vec![pc, mobile])],
        device_opener(&live, &log, &[]),
    );
    assert!(changes.failed.is_empty(), "{:?}", changes.failed);
    assert_eq!(
        changes.retimed,
        vec![Retimed {
            key: camera("cam-a"),
            from: FrameRate::FPS_30,
            to: FrameRate::FPS_60,
        }]
    );
    assert_eq!(changes.reshared, vec![camera("cam-a")]);
    assert_eq!(
        captures.frame_rate(&camera("cam-a")),
        Some(FrameRate::FPS_60)
    );
    // The PC canvas stops: the Mobile one goes on reading the 60 fps
    // session, which is not opened again.
    let changes = captures.apply(
        &[need(FrameRate::FPS_30, vec![mobile])],
        device_opener(&live, &log, &[]),
    );
    assert!(changes.retimed.is_empty() && changes.closed.is_empty());
    assert_eq!(changes.reshared, vec![camera("cam-a")]);
    assert_eq!(
        captures
            .session(&camera("cam-a"))
            .map(|device| device.frame_rate),
        Some(FrameRate::FPS_60)
    );
    assert_eq!(*log.borrow(), vec![30, 60], "never two sessions at once");
    assert_eq!(*live.borrow(), 1);
    assert_eq!(captures.close_all(), vec![camera("cam-a")]);
    assert_eq!(*live.borrow(), 0);
}

#[test]
fn a_camera_that_cannot_open_faster_opens_again_at_its_former_rate() {
    let mut captures = SharedCaptures::new();
    let need = |rate: FrameRate| CaptureNeed {
        key: camera("cam-a"),
        frame_rate: rate,
        canvases: vec![CanvasId::from_raw(1)],
    };
    let live = Rc::new(RefCell::new(0));
    let log = RefCell::new(Vec::new());
    captures.apply(&[need(FrameRate::FPS_30)], device_opener(&live, &log, &[]));
    let changes = captures.apply(
        &[need(FrameRate::FPS_60)],
        device_opener(&live, &log, &[FrameRate::FPS_60]),
    );
    assert_eq!(
        changes.failed,
        vec![FailedCapture {
            key: camera("cam-a"),
            error: "refused",
        }]
    );
    assert!(changes.retimed.is_empty() && changes.closed.is_empty());
    assert_eq!(
        captures.frame_rate(&camera("cam-a")),
        Some(FrameRate::FPS_30)
    );
    assert_eq!(*log.borrow(), vec![30, 60, 30]);
    assert_eq!(*live.borrow(), 1);

    // When the former rate is refused too, the camera is closed.
    let changes = captures.apply(
        &[need(FrameRate::FPS_60)],
        device_opener(&live, &log, &[FrameRate::FPS_60, FrameRate::FPS_30]),
    );
    assert_eq!(changes.closed, vec![camera("cam-a")]);
    assert!(captures.is_empty());
    assert_eq!(*live.borrow(), 0);
}

#[test]
fn a_failed_open_is_reported_and_tried_again_next_time() {
    let mut captures: SharedCaptures<()> = SharedCaptures::new();
    let needs = [CaptureNeed {
        key: display("main"),
        frame_rate: FrameRate::FPS_60,
        canvases: vec![CanvasId::from_raw(1)],
    }];
    let changes = captures.apply(&needs, |_, _| Err("denied"));
    assert_eq!(changes.failed.len(), 1);
    assert!(captures.is_empty());
    let changes = captures.apply(&needs, |_, _| Ok::<_, &str>(()));
    assert_eq!(changes.opened, vec![display("main")]);
    assert_eq!(captures.len(), 1);
    assert_eq!(captures.close_all(), vec![display("main")]);
    assert!(captures.is_empty());
}

#[test]
fn a_cursor_switch_makes_another_session() {
    let with = display("main");
    let without = CaptureKey {
        cursor: false,
        ..display("main")
    };
    let needs = [
        CaptureNeed {
            key: with.clone(),
            frame_rate: FrameRate::FPS_60,
            canvases: vec![CanvasId::from_raw(1)],
        },
        CaptureNeed {
            key: without.clone(),
            frame_rate: FrameRate::FPS_60,
            canvases: vec![CanvasId::from_raw(2)],
        },
    ];
    let mut captures = SharedCaptures::new();
    let changes = captures.apply(&needs, |_, _| Ok::<_, ()>(()));
    assert_eq!(changes.opened.len(), 2);
    assert!(captures.session(&with).is_some() && captures.session(&without).is_some());
}

/// A setup, the outputs that run and the shown previews.
type Step<'a> = (CanvasSetup, &'a [OutputRoute<Profile>], &'a [CanvasId]);

/// Eight steps over every setup and output mix: at any time one
/// session per key, only for canvases that run, and every session that
/// opened is closed exactly once at the end.
#[test]
fn sessions_track_the_running_canvases_through_setup_changes() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut captures = SharedCaptures::new();
    let mut set = CanvasSet::standard();
    let (pc, mobile) = ids(&set);
    set.set_frame_rate(mobile, FrameRate::FPS_30).unwrap();
    let steps: [Step<'_>; 8] = [
        (CanvasSetup::Dual, &[], &[pc]),
        (
            CanvasSetup::Dual,
            &[route(OutputId::Recording, pc, "r")],
            &[],
        ),
        (
            CanvasSetup::Dual,
            &[
                route(OutputId::Recording, pc, "r"),
                route(destination(1), mobile, "s"),
            ],
            &[pc, mobile],
        ),
        (
            CanvasSetup::MobileOnly,
            &[route(destination(1), mobile, "s")],
            &[pc],
        ),
        (
            CanvasSetup::PcOnly,
            &[route(destination(1), mobile, "s")],
            &[mobile],
        ),
        (
            CanvasSetup::PcOnly,
            &[route(OutputId::Recording, pc, "r")],
            &[],
        ),
        (CanvasSetup::Dual, &[], &[mobile]),
        (CanvasSetup::Dual, &[], &[]),
    ];
    for (setup, outputs, previews) in steps {
        set.apply_setup(setup).unwrap();
        let plan = plan(
            &CanvasDemand {
                canvases: &set,
                outputs,
                previews,
            },
            &scenes(pc),
        );
        for run in &plan.runs {
            assert!(set.is_enabled(run.canvas));
        }
        let changes = captures.apply(&plan.captures, opener(&log));
        assert_eq!(changes.failed, vec![]);
        assert_eq!(captures.len(), plan.captures.len());
        for need in &plan.captures {
            assert_eq!(captures.canvases(&need.key), need.canvases.as_slice());
            assert_eq!(captures.frame_rate(&need.key), Some(need.frame_rate));
            for canvas in &need.canvases {
                assert!(plan.run(*canvas).is_some(), "only running canvases capture");
            }
        }
    }
    assert!(captures.is_empty(), "the last step runs nothing");
    let log = log.borrow();
    let opens = log.iter().filter(|line| line.starts_with("open")).count();
    let closes = log.iter().filter(|line| line.starts_with("close")).count();
    assert!(opens > 0);
    assert_eq!(opens, closes, "every session closed once: {log:?}");
}

fn target(key: &str) -> CaptureTarget {
    CaptureTarget {
        key: key.to_owned(),
        label: "Label".to_owned(),
    }
}

#[test]
fn captures_in_lists_the_visible_capture_sources_once() {
    let source = |id: u64, kind: SourceKind| Source::new(SourceId::from_raw(id), "Source", kind);
    let sources = vec![
        source(
            1,
            SourceKind::Display {
                target: Some(target("display-1")),
                cursor: true,
            },
        ),
        source(
            2,
            SourceKind::Window {
                target: Some(target("window-1")),
                cursor: false,
            },
        ),
        source(
            3,
            SourceKind::VideoDevice {
                device: Some(target("cam-1")),
                mode: None,
            },
        ),
        source(
            4,
            SourceKind::Display {
                target: None,
                cursor: true,
            },
        ),
        source(
            5,
            SourceKind::Color {
                rgba: 0x0000_00ff,
                size: Size::new(64, 64),
            },
        ),
        source(
            6,
            SourceKind::Display {
                target: Some(target("display-2")),
                cursor: true,
            },
        ),
    ];
    let placed = |item: u64, source: u64| {
        SceneItem::new(
            SceneItemId::from_raw(item),
            ItemContent::Source(SourceId::from_raw(source)),
        )
    };
    let mut hidden = placed(16, 6);
    hidden.visible = false;
    let scene = Scene {
        id: SceneId::from_raw(10),
        name: "Main".to_owned(),
        items: vec![
            placed(11, 5),
            placed(12, 1),
            placed(13, 2),
            placed(14, 3),
            placed(15, 4),
            hidden,
            placed(17, 1),
        ],
        mobile_items: None,
    };
    let collection =
        SceneCollection::from_parts("Scenes".to_owned(), sources, vec![scene]).unwrap();
    // Displays are sized, the window and the camera are not yet.
    let size_of = |id: SourceId| (id.get() == 1).then_some(Size::new(1920, 1080));
    let list = render_list(
        &collection,
        SceneId::from_raw(10),
        Size::new(1080, 1920),
        &size_of,
    )
    .unwrap();

    assert_eq!(
        captures_in(&collection, &list),
        vec![
            display("display-1"),
            CaptureKey {
                kind: CaptureKind::Window,
                target: "window-1".to_owned(),
                cursor: false,
            },
            camera("cam-1"),
        ]
    );
}
