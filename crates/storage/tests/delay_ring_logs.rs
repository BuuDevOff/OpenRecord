//! What the delay's ring file writes to the log from its making to its
//! end, failures included: never its name nor its folder, which names the
//! account (TASK.md 17.3e). In a process of its own, as the subscriber of
//! one test must see every call.

use std::fmt::Write as _;
use std::fs;
use std::sync::{Arc, Mutex};

use openrecord_application::ports::packet_store::PacketMedium;
use openrecord_application::ports::volume_space::{
    SpaceThresholds, VolumeSpace, VolumeSpaceError, VolumeSpaceProbe,
};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_storage::delay_ring::{estimate, FsDelayRing, StreamRates};
use tracing::field::{Field, Visit};
use tracing::span;

/// Keeps the fields of every event, at every level.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<String>>);

struct Line<'a>(&'a mut String);

impl Visit for Line<'_> {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let _ = write!(self.0, " {}={value:?}", field.name());
    }
}

impl tracing::Subscriber for Log {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }
    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        let mut log = self.0.lock().unwrap();
        event.record(&mut Line(&mut log));
        log.push('\n');
    }
    fn enter(&self, _: &span::Id) {}
    fn exit(&self, _: &span::Id) {}
}

struct Plenty;

impl VolumeSpaceProbe for Plenty {
    fn space(&self, _folder: &std::path::Path) -> Result<VolumeSpace, VolumeSpaceError> {
        Ok(VolumeSpace {
            available: 1 << 40,
            total: 1 << 41,
        })
    }
}

#[test]
fn the_ring_file_and_its_folder_stay_out_of_the_log() {
    let folder =
        std::env::temp_dir().join(format!("openrecord-private-folder-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let sized = estimate(
        &StreamRates {
            video_bits_per_second: 1_000_000,
            audio_bits_per_second: 160_000,
            buffer_bits: 1_000_000,
            packets_per_second: 80,
            gop: std::time::Duration::from_secs(1),
        },
        StreamDelay::from_seconds(2).unwrap(),
        std::time::Duration::from_secs(1),
        1024 * 1024,
        2,
        0,
    )
    .expect("a layout");
    let log = Log::default();
    let mut name = String::new();
    tracing::subscriber::with_default(log.clone(), || {
        let rings = FsDelayRing::default();
        let active = rings
            .activate(&folder, &sized, &Plenty, SpaceThresholds::DEFAULT, 0)
            .expect("a ring");
        name = fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .next()
            .expect("the ring file");
        // Round it once, and read a block long gone.
        let block = vec![7_u8; 1024 * 1024];
        let laps = active.medium.capacity() * 2 / block.len() as u64;
        for at in 0..laps {
            active
                .medium
                .write_at(at * block.len() as u64, &block)
                .unwrap();
        }
        let mut out = vec![0_u8; 64];
        assert!(active.medium.read_at(0, &mut out).is_err());
        let _ = format!("{:?}", active.medium);
        drop(active);
        // A folder that is a file takes no ring, and says so.
        let file = folder.join("a-file");
        fs::write(&file, b"x").unwrap();
        assert!(rings.create(&file, sized.layout, 2).is_err());
    });
    fs::remove_dir_all(&folder).unwrap();
    let log = log.0.lock().unwrap();
    assert!(log.contains("delay ring"), "the refusal is logged: {log}");
    assert!(!name.is_empty());
    assert!(!log.contains(&name), "{log}");
    assert!(!log.contains("openrecord-private-folder"), "{log}");
}
