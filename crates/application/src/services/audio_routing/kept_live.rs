//! The sources destinations keep live past Instant Delay (`TASK.md` 17.9b;
//! ADR-0243, ADR-0302), in every plan the routing service sends to its
//! engine: the mix of each such destination split in the part that is
//! delayed and the part that is not
//! ([`live_split`](crate::services::audio_plan::live_split)).
//!
//! The split is asked when a stream that delays them starts its sound and
//! taken away when it ends. An edit of the routing meanwhile keeps it: an
//! input added since is delayed, as only the inputs of the permit are kept
//! live.

use super::{applied, send, AudioRoutingError, AudioRoutingService};
use crate::ports::audio_engine::MixPlan;
use crate::services::audio_plan::live_split::{split, KeptByDestination};

/// `plan` with `kept` split out, or as it was when the engine would refuse
/// it (too many nodes or effect chains): the taps of the two parts are then
/// silent, and nothing is heard early.
pub(super) fn with_split(plan: MixPlan, kept: &[KeptByDestination]) -> MixPlan {
    if kept.is_empty() {
        return plan;
    }
    let mut parts = plan.clone();
    split(&mut parts, kept);
    match parts.validate() {
        Ok(()) => parts,
        Err(error) => {
            tracing::warn!(%error, "the sources kept live do not fit the audio engine");
            plan
        }
    }
}

impl AudioRoutingService {
    /// Split the mixes of `kept` from now on, in place of those split
    /// before; none gives every destination its one mix back. The routing
    /// itself does not change.
    ///
    /// # Errors
    ///
    /// [`AudioRoutingError::Engine`] when the engine refuses the plan; it
    /// keeps the previous one.
    pub fn keep_live(&self, kept: Vec<KeptByDestination>) -> Result<(), AudioRoutingError> {
        let mut inner = self.lock();
        if inner.kept_live == kept {
            return Ok(());
        }
        inner.kept_live = kept;
        send(&inner, &applied(&inner))
    }

    /// The destinations whose mixes are split now.
    #[must_use]
    pub fn kept_live(&self) -> Vec<KeptByDestination> {
        self.lock().kept_live.clone()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use openrecord_domain::audio_routing::InputKind;
    use openrecord_domain::ids::DestinationId;

    use super::super::tests::rig;
    use super::*;
    use crate::ports::audio_engine::{NodeKey, SourceKey};
    use crate::services::audio_plan::live_split::{delayed_tap, live_tap};

    #[test]
    fn a_split_stays_through_an_edit_and_goes_when_it_is_taken_away() {
        let rig = rig();
        let service = &rig.service;
        let whole = service.plan();
        let document = service.document();
        let kept = KeptByDestination {
            destination: DestinationId::from_raw(1),
            follows: Some(NodeKey::Bus(document.master().unwrap().id)),
            inputs: BTreeSet::from([document.inputs[0].id]),
        };
        let has_parts = |plan: &MixPlan| {
            let graph = plan.graph.as_ref().unwrap();
            [delayed_tap(kept.destination), live_tap(kept.destination)]
                .map(|tap| graph.tap_node(tap).is_some())
        };
        service.keep_live(vec![kept.clone()]).unwrap();
        let sent = rig.engine.last();
        assert_eq!(has_parts(&sent), [true, true]);
        assert_eq!(service.plan(), whole, "the routing did not change");
        let plans = rig.engine.count();
        service.keep_live(vec![kept.clone()]).unwrap();
        assert_eq!(rig.engine.count(), plans, "the same split sends nothing");

        // A microphone added while live is in the delayed part, not in the
        // live one.
        let add = service
            .draft()
            .add_input_command("Microphone", InputKind::DefaultCapture);
        service.edit(&add).unwrap();
        let mic = service.document().inputs.last().unwrap().id;
        let sent = rig.engine.last();
        assert_eq!(has_parts(&sent), [true, true]);
        let graph = sent.graph.as_ref().unwrap();
        let live = graph.tap_node(live_tap(kept.destination)).unwrap().key;
        let mic = NodeKey::Input(SourceKey(mic.get()));
        assert!(!graph
            .connections
            .iter()
            .any(|connection| connection.from == mic && connection.to == live));

        service.keep_live(Vec::new()).unwrap();
        assert_eq!(has_parts(&rig.engine.last()), [false, false]);
        assert_eq!(service.kept_live(), []);
    }
}
