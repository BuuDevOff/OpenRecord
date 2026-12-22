//! What the engine writes to the log while its sources open, follow the
//! default device and leave: never a device's name nor an input's (the
//! threat model, section 5.2).

mod support;

use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use openrecord_application::ports::audio::{AudioEndpointId, AudioFlow, DeviceRef};
use openrecord_application::ports::audio::{EndpointSelector, StreamMode};
use openrecord_application::ports::audio_engine::{GraphPlan, SourcePlan};
use openrecord_audio::testing::fake_backend::default_format;
use support::rig::{source, Rig};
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

#[test]
fn names_of_devices_and_inputs_stay_out_of_the_log() {
    let log = Log::default();
    tracing::subscriber::with_default(log.clone(), || {
        let mut rig = Rig::new(&[("a", 925.0, 0.5)]);
        for (id, name) in [("b", "Second Device"), ("c", "Third Device")] {
            rig.backend
                .add_endpoint(id, name, AudioFlow::Render, default_format(48_000, 2));
        }
        // One input follows the default device, the other is found by the
        // name of a device whose identifier changed.
        let following = SourcePlan {
            label: "Private Input".into(),
            endpoint: EndpointSelector::Default(AudioFlow::Render),
            mode: StreamMode::Loopback,
            ..source(1, "a")
        };
        let renamed = SourcePlan {
            label: "Private Input".into(),
            endpoint: EndpointSelector::Device(DeviceRef {
                flow: AudioFlow::Render,
                id: AudioEndpointId::new("gone"),
                name_hint: Some("Third Device".into()),
            }),
            ..source(2, "gone")
        };
        let sources = [following, renamed];
        rig.apply(&sources, &GraphPlan::default_for(&sources));
        rig.backend.set_default("b");
        rig.driver.control_tick();
        rig.apply(&[], &GraphPlan::default_for(&[]));
    });
    let log = log.0.lock().unwrap();
    for said in [
        "audio source added",
        "matched by its unique name",
        "audio stream opened",
        "audio source removed",
    ] {
        assert!(log.contains(said), "{said} is logged:\n{log}");
    }
    for name in ["Second Device", "Third Device", "Private Input"] {
        assert!(!log.contains(name), "{name} is in the log:\n{log}");
    }
}
