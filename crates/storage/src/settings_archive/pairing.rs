//! Which saved secrets an imported destination list may use again.
//!
//! The credential store keeps a secret under its list's profile
//! identifier and its destination's identifier, and says nothing of the
//! server it is for (ADR-0014). An identifier freed by a removal is given
//! again, and an archive is a file anyone can edit, so the same profile
//! and identifier do not make the same destination: a secret kept here is
//! used again only for a destination that is the one saved here.

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::Destination;

use crate::destinations::read_list;

/// What importing a destination list over the saved one ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Unpaired {
    /// The profile identifier of both lists.
    pub profile: String,
    /// Every identifier of either list that does not name the same
    /// destination in both: no secret may stay under it.
    pub ids: Vec<DestinationId>,
    /// How many destinations saved now the imported list changes or does
    /// not hold.
    pub replaced: usize,
}

/// Compare the `saved` destination list with the `imported` one. `None`
/// when they have different profiles, whose secrets never meet, or when
/// one of them cannot be read.
pub(super) fn unpaired(saved: &[u8], imported: &[u8]) -> Option<Unpaired> {
    let (profile, saved) = read_list(saved)?;
    let (imported_profile, imported) = read_list(imported)?;
    if profile != imported_profile {
        return None;
    }
    let mut ids: Vec<DestinationId> = ends_in(&saved, &imported).collect();
    let replaced = ids.len();
    ids.extend(ends_in(&imported, &saved));
    ids.sort_by_key(|id| id.get());
    ids.dedup();
    Some(Unpaired {
        profile,
        ids,
        replaced,
    })
}

/// The identifiers of the destinations of `list` that `other` does not
/// hold as they are.
fn ends_in<'a>(
    list: &'a [Destination],
    other: &'a [Destination],
) -> impl Iterator<Item = DestinationId> + 'a {
    list.iter()
        .filter(|destination| !other.iter().any(|same| is_same(destination, same)))
        .map(|destination| destination.id)
}

/// Whether two destinations with one profile are the same one: the same
/// channel, reached the same way. A channel renamed since counts as
/// another, since nothing tells it from one added under a freed
/// identifier.
fn is_same(one: &Destination, other: &Destination) -> bool {
    one.id == other.id
        && one.platform == other.platform
        && one.channel == other.channel
        && one.protocol == other.protocol
        && one.ingest_url == other.ingest_url
}
