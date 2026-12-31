//! Which layer of one pose goes with which layer of another.
//!
//! Layers of the same source pair one to one, as the items of the two
//! canvases of a scene do (ADR-0458): the same item, which two scenes share
//! through a nested one and which a motion that turns back finds again, then
//! the same name, then the draw order. The link between the canvases
//! (`stands_for`) plays no part: both scenes are drawn on one canvas.

use std::collections::HashMap;

use crate::ids::SourceId;

use super::{Mark, Pose};

/// The pairs of two poses.
pub(super) struct Pairs {
    /// For each layer of the second pose, that of the first.
    sources: Vec<Option<usize>>,
    /// For each layer of the first pose, that of the second.
    targets: Vec<Option<usize>>,
    /// For each layer of the first pose without one, that of another
    /// version of the same source.
    follows: Vec<Option<usize>>,
}

impl Pairs {
    /// The layer of the first pose that goes to the layer `target` of the
    /// second.
    pub(super) fn source_of(&self, target: usize) -> Option<usize> {
        self.sources[target]
    }

    /// The layer of the second pose that the layer `source` goes to.
    pub(super) fn target_of(&self, source: usize) -> Option<usize> {
        self.targets[source]
    }

    /// The layer of the second pose that another version of `source` goes
    /// to, when it has none itself.
    pub(super) fn followed_by(&self, source: usize) -> Option<usize> {
        self.follows[source]
    }

    /// Whether the layer `source` leaves on its own.
    pub(super) fn goes(&self, source: usize) -> bool {
        self.targets[source].is_none() && self.follows[source].is_none()
    }
}

/// Whether two layers of one source may be paired.
type Rule = fn(&Pose, usize, &Pose, usize) -> bool;

const RULES: [Rule; 4] = [
    |from, one, to, other| from.list.layers[one].path == to.list.layers[other].path,
    |from, one, to, other| from.list.layers[one].path.last() == to.list.layers[other].path.last(),
    |from, one, to, other| from.marks[one].name == to.marks[other].name,
    |_, _, _, _| true,
];

/// The pairs of the layers of `from` and `to`. See the module
/// documentation.
pub(super) fn pairs(from: &Pose, to: &Pose) -> Pairs {
    let mut sources = vec![None; to.list.layers.len()];
    let mut targets = vec![None; from.list.layers.len()];
    let mut free: HashMap<(SourceId, bool), Vec<usize>> = HashMap::new();
    for (index, layer) in from.list.layers.iter().enumerate() {
        let alike = free.entry((layer.source, layer.background)).or_default();
        alike.push(index);
    }
    // Of the versions of one source, the one on top is the one it was
    // going to be: by order alone, it is taken before those under it.
    for alike in free.values_mut() {
        alike.sort_by_key(|index| gives_way(&from.marks, *index));
    }
    for rule in RULES {
        for (target, layer) in to.list.layers.iter().enumerate() {
            if sources[target].is_some() {
                continue;
            }
            let Some(alike) = free.get_mut(&(layer.source, layer.background)) else {
                continue;
            };
            let Some(at) = alike.iter().position(|one| rule(from, *one, to, target)) else {
                continue;
            };
            let source = alike.remove(at);
            sources[target] = Some(source);
            targets[source] = Some(target);
        }
    }
    let mut followed: HashMap<usize, usize> = HashMap::new();
    for (index, mark) in from.marks.iter().enumerate() {
        if let (Some(version), Some(target)) = (mark.version_of, targets[index]) {
            followed.insert(version, target);
        }
    }
    let follows = from
        .marks
        .iter()
        .zip(&targets)
        .map(|(mark, target)| match target {
            Some(_) => None,
            None => followed.get(&mark.version_of?).copied(),
        })
        .collect();
    Pairs {
        sources,
        targets,
        follows,
    }
}

/// Whether another version of the layer `index` is drawn over it.
fn gives_way(marks: &[Mark], index: usize) -> bool {
    let version = marks[index].version_of;
    version.is_some()
        && marks[index + 1..]
            .iter()
            .any(|mark| mark.version_of == version)
}
