//! The launchers capture the displays through Windows.Graphics.Capture,
//! or DXGI Desktop Duplication where this Windows build lacks it
//! (ADR-0140). Only the displays are listed here: nothing is captured.

use std::collections::BTreeSet;
use std::sync::Arc;

use futures::executor::block_on;
use openrecord_application::ports::capture::{VideoCapturePort, VideoSourceKind};
use openrecord_media_core::{MediaClock, SystemMediaClock};

use super::prepared::SceneDevice;
use super::{assemble, DisplayBackend, Prepared};
use crate::recording::graphics::AdapterPreference;
use crate::recording::plan::{VideoPath, NO_DISPLAY};

#[test]
fn duplication_takes_over_where_the_system_lacks_wgc() {
    assert_eq!(DisplayBackend::choose(true), DisplayBackend::Wgc);
    assert_eq!(DisplayBackend::choose(false), DisplayBackend::Duplication);
    assert_eq!(DisplayBackend::Wgc.name(), "windows.wgc");
    assert_eq!(
        DisplayBackend::Duplication.name(),
        "windows.dxgi-duplication"
    );
}

/// The ids of the displays `port` lists.
fn displays(port: &dyn VideoCapturePort) -> BTreeSet<String> {
    block_on(port.enumerate())
        .expect("the displays are listed")
        .into_iter()
        .filter(|source| source.kind == VideoSourceKind::Display)
        .map(|source| source.id.as_str().to_owned())
        .collect()
}

#[test]
fn both_backends_list_the_same_displays_so_a_scene_opens_on_either() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let duplication = displays(DisplayBackend::Duplication.port(&clock, None).as_ref());
    assert!(
        duplication
            .iter()
            .all(|id| id.starts_with("windows.display:")),
        "{duplication:?}"
    );
    if DisplayBackend::of_system() == DisplayBackend::Wgc {
        let wgc = displays(DisplayBackend::Wgc.port(&clock, None).as_ref());
        assert_eq!(duplication, wgc);
    }
}

#[test]
fn the_software_path_assembles_on_the_duplication() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let prepared = Prepared {
        path: VideoPath::SoftwareAv1,
        device: None,
        display: DisplayBackend::Duplication,
        encoder: None,
        scene_device: SceneDevice::on(AdapterPreference::Warp),
        passed: Vec::new(),
    };
    // The capture is built and its displays listed; nothing is opened.
    match assemble(&prepared, &clock) {
        Ok(assembly) => {
            assert_eq!(assembly.source.kind, VideoSourceKind::Display);
            assert!(
                assembly.source.id.as_str().starts_with("windows.display:"),
                "{}",
                assembly.source.id.as_str()
            );
        }
        Err(reason) => assert_eq!(reason, NO_DISPLAY, "only a computer without a display"),
    }
}
