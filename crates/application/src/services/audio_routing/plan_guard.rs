//! A guard on every plan the routing service sends to its engine
//! (ADR-0254): the monitor output's owner mutes on the Monitor bus what
//! would feed back into the device it plays on (ADR-0113, ADR-0199)
//! before the engine runs the plan.

use std::sync::Arc;

use openrecord_domain::audio_routing::RoutingDocument;

use super::{applied, send, AudioRoutingError, AudioRoutingService};
use crate::ports::audio_engine::MixPlan;

/// Changes each plan the routing service sends to its engine, just
/// before the engine gets it.
///
/// It runs under the service's lock, on whatever thread made the edit:
/// it must not call the service, and should be quick, since a fader
/// drag sends a plan for every step.
pub trait PlanGuard: Send + Sync {
    /// Change `plan`, built from `document`, before it is applied.
    fn guard(&self, document: &RoutingDocument, plan: &mut MixPlan);
}

impl AudioRoutingService {
    /// Run `guard` on every plan sent to the engine from now on: the
    /// next [`attach_engine`](Self::attach_engine), each applied edit,
    /// and [`resend`](Self::resend). Set it before the engine is
    /// attached, so the first plan is guarded too. A second call
    /// replaces the guard.
    pub fn set_plan_guard(&self, guard: Arc<dyn PlanGuard>) {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .guard = Some(guard);
    }

    /// Send the applied routing to the engine again, through the guard:
    /// what the guard decides changed while the routing did not (a
    /// default device changed, the monitor output moved to another
    /// device). Returns whether an engine is attached.
    ///
    /// # Errors
    ///
    /// [`AudioRoutingError::Engine`] when the engine refuses the plan;
    /// it keeps the previous one.
    pub fn resend(&self) -> Result<bool, AudioRoutingError> {
        // Read only: a resend is not a change of the routing, and views
        // watching it must not wake up.
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if inner.engine.is_none() {
            return Ok(false);
        }
        send(&inner, &applied(&inner))?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use openrecord_domain::audio_routing::{InputKind, MonitorMode};

    use super::super::tests::{rig, RecordingEngine};
    use super::*;
    use crate::in_memory::InMemoryAudioRoutingRepository;
    use crate::ports::audio_engine::NodeKey;

    /// Mutes every connection into the Monitor bus, and counts its calls.
    #[derive(Default)]
    struct MuteMonitor {
        calls: Mutex<usize>,
    }

    impl PlanGuard for MuteMonitor {
        fn guard(&self, document: &RoutingDocument, plan: &mut MixPlan) {
            *self.calls.lock().unwrap() += 1;
            let Some(bus) = document.monitoring_bus().map(|bus| bus.id) else {
                return;
            };
            let mut graph = plan.effective_graph().into_owned();
            for connection in &mut graph.connections {
                if connection.to == NodeKey::Bus(bus) {
                    connection.muted = true;
                }
            }
            plan.graph = Some(graph);
        }
    }

    fn into_monitor(plan: &MixPlan, document: &RoutingDocument) -> Vec<bool> {
        let bus = NodeKey::Bus(document.monitoring_bus().unwrap().id);
        plan.graph
            .as_ref()
            .unwrap()
            .connections
            .iter()
            .filter(|c| c.to == bus)
            .map(|c| c.muted)
            .collect()
    }

    #[test]
    fn every_plan_sent_after_the_guard_is_set_goes_through_it() {
        let rig = rig();
        let service = &rig.service;
        let guard = Arc::new(MuteMonitor::default());
        service.set_plan_guard(guard.clone());
        let add = service
            .draft()
            .add_input_command("Microphone", InputKind::DefaultCapture);
        service.edit(&add).unwrap();
        let mic = service.document().inputs.last().unwrap().id;
        service
            .set_input_monitoring(mic, MonitorMode::MonitorOnly)
            .unwrap();
        assert_eq!(*guard.calls.lock().unwrap(), 2, "one call per applied edit");
        let document = service.document();
        assert_eq!(into_monitor(&rig.engine.last(), &document), [true]);
        // The plan the service reports stays the routing's own.
        assert_eq!(into_monitor(&service.plan(), &document), [false]);

        // A resend sends the same routing again, guarded, without a
        // change the views would see.
        let (plans, revision) = (rig.engine.count(), service.revision());
        assert!(service.resend().unwrap());
        assert_eq!(rig.engine.count(), plans + 1);
        assert_eq!(service.revision(), revision);
        assert_eq!(*guard.calls.lock().unwrap(), 3);
        assert_eq!(into_monitor(&rig.engine.last(), &document), [true]);
    }

    #[test]
    fn the_first_plan_is_guarded_when_the_guard_comes_before_the_engine() {
        let service = AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(super::super::tests::MemoryCodec::default()),
        )
        .unwrap();
        assert!(!service.resend().unwrap(), "no engine yet");
        let guard = Arc::new(MuteMonitor::default());
        service.set_plan_guard(guard.clone());
        let engine = Arc::new(RecordingEngine::default());
        service.attach_engine(engine.clone()).unwrap();
        assert_eq!(*guard.calls.lock().unwrap(), 1);
        assert_eq!(engine.count(), 1);
    }
}
