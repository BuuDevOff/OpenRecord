//! Tests of the region a display source keeps (ADR-0196).

use super::*;
use crate::scene::check::SourceProblem;
use crate::source::{SourceKindTag, SourceRegion};

const DISPLAY: SourceId = SourceId::from_raw(1);
const COLOR: SourceId = SourceId::from_raw(2);

fn collection(region: Option<SourceRegion>) -> Result<SceneCollection, SceneError> {
    let mut display = Source::new(DISPLAY, "Screen", SourceKindTag::Display.default_kind());
    display.region = region;
    let color = Source::new(COLOR, "Backdrop", SourceKindTag::Color.default_kind());
    SceneCollection::from_parts("Show".to_owned(), vec![display, color], Vec::new())
}

#[test]
fn a_display_keeps_a_region_and_gives_the_previous_one_back() {
    let mut collection = collection(None).unwrap();
    let corner = SourceRegion::new(0, 0, 1280, 720);
    assert_eq!(
        collection.set_source_region(DISPLAY, Some(corner)),
        Ok(None)
    );
    assert_eq!(collection.source(DISPLAY).unwrap().region, Some(corner));
    assert_eq!(
        collection.set_source_region(DISPLAY, None),
        Ok(Some(corner))
    );
    assert_eq!(collection.source(DISPLAY).unwrap().region, None);
}

#[test]
fn only_a_display_keeps_a_region() {
    let mut collection = collection(None).unwrap();
    let region = Some(SourceRegion::new(0, 0, 2, 2));
    assert_eq!(
        collection.set_source_region(COLOR, region),
        Err(SceneError::InvalidSource(SourceProblem::RegionNotDisplay))
    );
    assert_eq!(collection.set_source_region(COLOR, None), Ok(None));
    assert_eq!(
        collection.set_source_region(SourceId::from_raw(99), None),
        Err(SceneError::UnknownSource(SourceId::from_raw(99)))
    );
}

#[test]
fn an_odd_empty_or_oversized_region_is_refused_and_changes_nothing() {
    let mut collection = collection(None).unwrap();
    for bad in [
        SourceRegion::new(1, 0, 2, 2),
        SourceRegion::new(0, 0, 0, 2),
        SourceRegion::new(16_382, 0, 4, 2),
    ] {
        assert_eq!(
            collection.set_source_region(DISPLAY, Some(bad)),
            Err(SceneError::InvalidSource(SourceProblem::Region))
        );
    }
    assert_eq!(collection.source(DISPLAY).unwrap().region, None);
}

#[test]
fn a_collection_is_built_only_from_valid_regions() {
    assert!(collection(Some(SourceRegion::new(2, 4, 100, 50))).is_ok());
    assert_eq!(
        collection(Some(SourceRegion::new(3, 4, 100, 50))).err(),
        Some(SceneError::InvalidSource(SourceProblem::Region))
    );
    let mut color = Source::new(COLOR, "Backdrop", SourceKindTag::Color.default_kind());
    color.region = Some(SourceRegion::new(0, 0, 2, 2));
    assert_eq!(
        SceneCollection::from_parts("Show".to_owned(), vec![color], Vec::new()).err(),
        Some(SceneError::InvalidSource(SourceProblem::RegionNotDisplay))
    );
}
