//! The region a display source keeps, through the service (ADR-0196):
//! each change is one undo step, a gesture is one, and choosing another
//! display together with its region is one.

use openrecord_domain::source::{CaptureTarget, SourceRegion};

use super::*;

fn display(key: &str) -> SourceKind {
    SourceKind::Display {
        target: Some(CaptureTarget {
            key: key.into(),
            label: key.into(),
        }),
        cursor: true,
    }
}

fn screen() -> (SceneService, SourceId) {
    let service = SceneService::in_memory();
    let scene = service.add_scene(None).unwrap();
    let (source, _) = service.add_source(scene, display("one"), None).unwrap();
    (service, source)
}

fn region_of(service: &SceneService, source: SourceId) -> Option<SourceRegion> {
    service.snapshot().source(source).unwrap().region
}

#[test]
fn a_region_is_one_undo_step() {
    let (service, source) = screen();
    let corner = SourceRegion::new(0, 0, 1280, 720);
    service
        .set_source_region(source, Some(corner), None)
        .unwrap();
    assert_eq!(region_of(&service, source), Some(corner));
    assert_eq!(service.undo_label(), Some(EditLabel::EditSource));
    service.undo().unwrap();
    assert_eq!(region_of(&service, source), None);
    service.redo().unwrap();
    assert_eq!(region_of(&service, source), Some(corner));
}

#[test]
fn a_drawn_rectangle_is_one_undo_step() {
    let (service, source) = screen();
    let depth = service.undo_depth();
    let gesture = service.begin_gesture();
    for width in [100, 200, 400] {
        service
            .set_source_region(
                source,
                Some(SourceRegion::new(0, 0, width, 100)),
                Some(gesture),
            )
            .unwrap();
    }
    assert_eq!(service.undo_depth(), depth + 1);
    service.undo().unwrap();
    assert_eq!(region_of(&service, source), None);
}

#[test]
fn another_display_and_its_region_are_one_undo_step() {
    let (service, source) = screen();
    service
        .set_source_region(source, Some(SourceRegion::new(0, 0, 3000, 1000)), None)
        .unwrap();
    let before = service.snapshot();
    let depth = service.undo_depth();
    service
        .set_source_kind_and_region(source, display("two"), None)
        .unwrap();
    assert_eq!(service.undo_depth(), depth + 1);
    let after = service.snapshot();
    let changed = after.source(source).unwrap();
    assert_eq!(changed.kind, display("two"));
    assert_eq!(changed.region, None);
    service.undo().unwrap();
    assert_eq!(*service.snapshot(), *before);
}

#[test]
fn a_refused_region_changes_nothing() {
    let (service, source) = screen();
    let before = service.snapshot();
    let depth = service.undo_depth();
    assert_eq!(
        service.set_source_region(source, Some(SourceRegion::new(1, 0, 2, 2)), None),
        Err(SceneError::InvalidSource(
            openrecord_domain::scene::SourceProblem::Region
        ))
    );
    assert_eq!(
        service.set_source_kind_and_region(
            source,
            display("two"),
            Some(SourceRegion::new(0, 0, 0, 2))
        ),
        Err(SceneError::InvalidSource(
            openrecord_domain::scene::SourceProblem::Region
        ))
    );
    assert_eq!(*service.snapshot(), *before);
    assert_eq!(service.undo_depth(), depth);
}
