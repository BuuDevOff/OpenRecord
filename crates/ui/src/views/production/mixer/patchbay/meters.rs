//! The patchbay's activity indicators, from the engine's live meter
//! levels (ADR-0109).
//!
//! Every node drawn (inputs, buses, tracks and processors) lights the
//! links that leave it from its falling peak, the loudest of its
//! channels, through
//! [`link_activity`](openrecord_domain::audio_routing::node_editor::link_activity).
//! The level drawn is rounded to [`LEVEL_STEP_DB`] and anything under
//! the activity floor is silence, so a steady or silent signal redraws
//! nothing. A processor's meter reads what it passes on, after its own
//! effects (ADR-0170).

use std::collections::BTreeMap;

use openrecord_application::ports::audio_engine::{MeterTarget, SourceKey};
use openrecord_application::ports::audio_meters::MeterLevels;
use openrecord_domain::audio_routing::node_editor::ACTIVITY_FLOOR_DBFS;
use openrecord_domain::audio_routing::{BusId, InputId, NodeRef};

/// Steps of the level drawn, in dB.
pub(super) const LEVEL_STEP_DB: f32 = 3.0;

/// The node a meter measures; `None` for a destination's mix, which the
/// patchbay does not draw.
pub(super) fn node_of(target: MeterTarget, master: Option<BusId>) -> Option<NodeRef> {
    match target {
        MeterTarget::Source(SourceKey(raw)) => Some(NodeRef::Input(InputId::from_raw(raw))),
        MeterTarget::Master => master.map(NodeRef::Bus),
        MeterTarget::Bus(id) => Some(NodeRef::Bus(id)),
        MeterTarget::Track(id) => Some(NodeRef::Track(id)),
        MeterTarget::Processor(id) => Some(NodeRef::Processor(id)),
        // A destination's mix, or a meter added later.
        _ => None,
    }
}

/// The level drawn for `levels`: the loudest channel's peak, rounded to
/// [`LEVEL_STEP_DB`], negative infinity under the activity floor.
pub(super) fn shown_level(levels: &MeterLevels) -> f32 {
    let channels = usize::from(levels.channels).min(levels.peak_dbfs.len());
    let peak = levels.peak_dbfs[..channels]
        .iter()
        .copied()
        .filter(|l| !l.is_nan())
        .fold(f32::NEG_INFINITY, f32::max);
    if peak < ACTIVITY_FLOOR_DBFS {
        f32::NEG_INFINITY
    } else {
        (peak / LEVEL_STEP_DB).round() * LEVEL_STEP_DB
    }
}

/// Bring `shown` (the level drawn per node) up to `readings`. A node no
/// longer read falls to silence but keeps its entry, so that a steady
/// set of meters allocates nothing. Returns whether a level drawn
/// changed.
pub(super) fn update(
    shown: &mut BTreeMap<NodeRef, f32>,
    readings: &[MeterLevels],
    master: Option<BusId>,
) -> bool {
    let mut changed = false;
    for (node, level) in shown.iter_mut() {
        let now = readings
            .iter()
            .find(|r| node_of(r.target, master) == Some(*node))
            .map_or(f32::NEG_INFINITY, shown_level);
        if now.to_bits() != level.to_bits() {
            *level = now;
            changed = true;
        }
    }
    for reading in readings {
        let Some(node) = node_of(reading.target, master) else {
            continue;
        };
        if shown.contains_key(&node) {
            continue;
        }
        let level = shown_level(reading);
        if level > f32::NEG_INFINITY {
            shown.insert(node, level);
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
// Levels on the step are exact.
#[allow(clippy::float_cmp)]
mod tests {
    use openrecord_application::ports::audio_engine::MAX_METER_CHANNELS;
    use openrecord_domain::audio_routing::node_editor::{link_activity, Activity};
    use openrecord_domain::audio_routing::ProcessorId;
    use openrecord_domain::ids::{AudioTrackId, DestinationId};

    use super::*;

    fn levels(target: MeterTarget, peaks: &[f32]) -> MeterLevels {
        let mut peak_dbfs = [f32::NEG_INFINITY; MAX_METER_CHANNELS];
        peak_dbfs[..peaks.len()].copy_from_slice(peaks);
        MeterLevels {
            target,
            channels: u8::try_from(peaks.len()).expect("a few channels"),
            peak_dbfs,
            hold_dbfs: peak_dbfs,
            rms_dbfs: peak_dbfs,
            clip_mask: 0,
            blocks: 1,
        }
    }

    #[test]
    fn meters_name_the_nodes_they_measure() {
        let master = BusId::from_raw(7);
        assert_eq!(
            node_of(MeterTarget::Source(SourceKey(3)), Some(master)),
            Some(NodeRef::Input(InputId::from_raw(3)))
        );
        assert_eq!(
            node_of(MeterTarget::Master, Some(master)),
            Some(NodeRef::Bus(master))
        );
        assert_eq!(node_of(MeterTarget::Master, None), None);
        let track = AudioTrackId::from_raw(9);
        assert_eq!(
            node_of(MeterTarget::Track(track), None),
            Some(NodeRef::Track(track))
        );
        let processor = ProcessorId::from_raw(4);
        assert_eq!(
            node_of(MeterTarget::Processor(processor), None),
            Some(NodeRef::Processor(processor))
        );
        let stream = DestinationId::from_raw(5);
        assert_eq!(node_of(MeterTarget::Destination(stream), None), None);
    }

    #[test]
    fn a_sounding_processor_lights_the_links_that_leave_it() {
        let processor = ProcessorId::from_raw(4);
        let node = NodeRef::Processor(processor);
        let mut shown = BTreeMap::new();
        let readings = [levels(MeterTarget::Processor(processor), &[-12.0, -14.0])];
        assert!(update(&mut shown, &readings, None));
        let level = shown.get(&node).copied();
        assert_eq!(level, Some(-12.0));
        // Through a unity link.
        assert!(matches!(
            link_activity(level, 1.0, false),
            Activity::Active(active) if active > 0.0
        ));
        // A muted link out of it stays idle.
        assert_eq!(link_activity(level, 1.0, true), Activity::Idle);
        // The processor stops: its links fall idle.
        assert!(update(&mut shown, &[], None));
        assert_eq!(
            link_activity(shown.get(&node).copied(), 1.0, false),
            Activity::Idle
        );
    }

    #[test]
    fn the_loudest_channel_is_drawn_in_steps_and_quiet_is_silence() {
        let source = MeterTarget::Source(SourceKey(1));
        assert_eq!(shown_level(&levels(source, &[-20.0, -10.2])), -9.0);
        assert_eq!(
            shown_level(&levels(source, &[-70.0, -61.0])),
            f32::NEG_INFINITY
        );
        assert_eq!(shown_level(&levels(source, &[f32::NAN, -0.4])), 0.0);
        assert_eq!(shown_level(&levels(source, &[])), f32::NEG_INFINITY);
    }

    #[test]
    fn only_a_change_in_what_is_drawn_counts() {
        let source = MeterTarget::Source(SourceKey(1));
        let input = NodeRef::Input(InputId::from_raw(1));
        let mut shown = BTreeMap::new();
        assert!(!update(&mut shown, &[], None));
        assert!(update(&mut shown, &[levels(source, &[-12.0])], None));
        assert_eq!(shown.get(&input), Some(&-12.0));
        // Within the same step: nothing to redraw.
        assert!(!update(&mut shown, &[levels(source, &[-11.0])], None));
        // The meter stops: silence, the entry kept.
        assert!(update(&mut shown, &[], None));
        assert_eq!(shown.get(&input), Some(&f32::NEG_INFINITY));
        assert!(!update(&mut shown, &[], None));
        // A silent meter never seen adds nothing.
        let other = MeterTarget::Source(SourceKey(2));
        assert!(!update(&mut shown, &[levels(other, &[-90.0])], None));
        assert_eq!(shown.len(), 1);
    }
}
