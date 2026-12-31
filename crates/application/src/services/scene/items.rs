//! Pure operations on item lists and names, used by the intents.

use std::collections::{HashMap, HashSet};

use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::limits::MAX_NAME_CHARS;
use openrecord_domain::scene::{
    walk, ItemContent, ItemLocation, Scene, SceneError, SceneItem, Transform,
};

/// Hands out identifiers. Only grows; the service commits it only when an
/// edit succeeds.
#[derive(Debug, Clone, Copy)]
pub(super) struct Ids {
    pub(super) next: u64,
}

impl Ids {
    fn take(&mut self) -> u64 {
        let id = self.next;
        // At the very top, the same identifier is handed out again and the
        // collection refuses it as a duplicate.
        self.next = self.next.saturating_add(1);
        id
    }

    pub(super) fn scene(&mut self) -> SceneId {
        SceneId::from_raw(self.take())
    }

    pub(super) fn source(&mut self) -> SourceId {
        SourceId::from_raw(self.take())
    }

    pub(super) fn item(&mut self) -> SceneItemId {
        SceneItemId::from_raw(self.take())
    }
}

/// `item` with fresh identifiers for itself and its members, depth first.
/// The copies are instances of their own: they stand for no item of the
/// other canvas (ADR-0458).
pub(super) fn with_fresh_ids(item: &SceneItem, ids: &mut Ids) -> SceneItem {
    copy(item, ids, false)
}

/// [`with_fresh_ids`] for a copy that goes on the other canvas: it, and each
/// of its members, stands for the one it is copied from.
pub(super) fn made_for_the_other_canvas(item: &SceneItem, ids: &mut Ids) -> SceneItem {
    copy(item, ids, true)
}

fn copy(item: &SceneItem, ids: &mut Ids, linked: bool) -> SceneItem {
    let id = ids.item();
    let content = match &item.content {
        ItemContent::Group(members) => ItemContent::Group(
            members
                .iter()
                .map(|member| copy(member, ids, linked))
                .collect(),
        ),
        other => other.clone(),
    };
    SceneItem {
        id,
        content,
        stands_for: linked.then_some(item.id),
        ..item.clone()
    }
}

/// Link `items` and `mobile`, copies of the lists of `original` in the same
/// order, to each other as the items of `original` are.
pub(super) fn link_as(original: &Scene, items: &mut [SceneItem], mobile: Option<&mut [SceneItem]>) {
    fn each(items: &mut [SceneItem], change: &mut dyn FnMut(&mut SceneItem)) {
        for item in items {
            change(item);
            if let ItemContent::Group(members) = &mut item.content {
                each(members, change);
            }
        }
    }
    let mut lists: Vec<&mut [SceneItem]> = std::iter::once(items).chain(mobile).collect();
    let copies: HashMap<SceneItemId, SceneItemId> = original
        .walk()
        .map(|item| item.id)
        .zip(lists.iter().flat_map(|list| walk(list)).map(|copy| copy.id))
        .collect();
    let mut links = original.walk().map(|item| item.stands_for);
    for list in &mut lists {
        each(list, &mut |copy| {
            let link = links.next().flatten();
            copy.stands_for = link.and_then(|link| copies.get(&link).copied());
        });
    }
}

/// The list holding items at `group` (the root for `None`).
pub(super) fn list_mut(
    items: &mut Vec<SceneItem>,
    group: Option<SceneItemId>,
) -> Result<&mut Vec<SceneItem>, SceneError> {
    let Some(group) = group else {
        return Ok(items);
    };
    let item = items
        .iter_mut()
        .find(|item| item.id == group)
        .ok_or(SceneError::UnknownItem(group))?;
    match &mut item.content {
        ItemContent::Group(members) => Ok(members),
        ItemContent::Source(_) | ItemContent::Scene(_) => Err(SceneError::NotAGroup),
    }
}

/// Take the item `id` out of `items`; returns it and where it was.
pub(super) fn take(
    items: &mut Vec<SceneItem>,
    id: SceneItemId,
) -> Result<(SceneItem, ItemLocation), SceneError> {
    let location =
        openrecord_domain::scene::locate(items, id).ok_or(SceneError::UnknownItem(id))?;
    let list = list_mut(items, location.group)?;
    Ok((list.remove(location.index), location))
}

/// Insert `item` at `location`.
pub(super) fn insert(
    items: &mut Vec<SceneItem>,
    location: ItemLocation,
    item: SceneItem,
) -> Result<(), SceneError> {
    let list = list_mut(items, location.group)?;
    if location.index > list.len() {
        return Err(SceneError::IndexOutOfRange);
    }
    list.insert(location.index, item);
    Ok(())
}

/// Remove every item whose identifier is in `ids`, at the root or in a
/// group; a removed group takes its members. Returns the removed items.
pub(super) fn remove(items: &mut Vec<SceneItem>, ids: &HashSet<SceneItemId>) -> Vec<SceneItem> {
    let mut removed = Vec::new();
    let mut kept = Vec::with_capacity(items.len());
    for mut item in items.drain(..) {
        if ids.contains(&item.id) {
            removed.push(item);
            continue;
        }
        if let ItemContent::Group(members) = &mut item.content {
            let (gone, stay): (Vec<_>, Vec<_>) = members
                .drain(..)
                .partition(|member| ids.contains(&member.id));
            *members = stay;
            removed.extend(gone);
        }
        kept.push(item);
    }
    *items = kept;
    removed
}

/// Move the item `id` to `to`, counted after it was taken out. Entering or
/// leaving a group keeps its place on the canvas.
pub(super) fn relocate(
    items: &mut Vec<SceneItem>,
    id: SceneItemId,
    to: ItemLocation,
) -> Result<(), SceneError> {
    let (mut moving, from) = take(items, id)?;
    if from.group != to.group {
        if let Some(group) = from.group {
            let frame = group_transform(items, group)?;
            moving.transform = moving
                .transform
                .leave_group(&frame)
                .ok_or(SceneError::GroupNotUniform)?;
        }
        if let Some(group) = to.group {
            if moving.is_group() {
                return Err(SceneError::GroupInGroup);
            }
            let frame = group_transform(items, group)?;
            moving.transform = moving
                .transform
                .enter_group(&frame)
                .ok_or(SceneError::GroupNotUniform)?;
        }
    }
    insert(items, to, moving)
}

/// Copy the item `id` right in front of it; returns the copy.
pub(super) fn duplicate(
    items: &mut Vec<SceneItem>,
    id: SceneItemId,
    ids: &mut Ids,
) -> Result<SceneItemId, SceneError> {
    let unknown = SceneError::UnknownItem(id);
    let location = openrecord_domain::scene::locate(items, id).ok_or(unknown.clone())?;
    let original = openrecord_domain::scene::find(items, id).ok_or(unknown)?;
    let copy = with_fresh_ids(original, ids);
    let new = copy.id;
    insert(
        items,
        ItemLocation {
            index: location.index + 1,
            ..location
        },
        copy,
    )?;
    Ok(new)
}

/// Put the items `grouped`, at the root and not groups, into a new group
/// where the front-most of them was; returns the group.
pub(super) fn group(
    items: &mut Vec<SceneItem>,
    grouped: &[SceneItemId],
    ids: &mut Ids,
) -> Result<SceneItemId, SceneError> {
    let selected: HashSet<SceneItemId> = grouped.iter().copied().collect();
    if selected.is_empty() {
        return Err(SceneError::NothingSelected);
    }
    for id in &selected {
        let item =
            openrecord_domain::scene::find(items, *id).ok_or(SceneError::UnknownItem(*id))?;
        if item.is_group() || !items.iter().any(|root| root.id == *id) {
            return Err(SceneError::GroupInGroup);
        }
    }
    let front = items
        .iter()
        .rposition(|item| selected.contains(&item.id))
        .unwrap_or_default();
    let name = unique_name("Group", |candidate| {
        walk(items).any(|item| item.name.as_deref() == Some(candidate))
    });
    let members = remove(items, &selected);
    let index = front + 1 - members.len();
    let id = ids.item();
    let mut group = SceneItem::new(id, ItemContent::Group(members));
    group.name = Some(name);
    items.insert(index, group);
    Ok(id)
}

/// Replace the group `group` by its members, in order, where it was, at
/// their place on the canvas. A hidden group leaves them hidden.
pub(super) fn ungroup(items: &mut Vec<SceneItem>, group: SceneItemId) -> Result<(), SceneError> {
    let target =
        openrecord_domain::scene::find(items, group).ok_or(SceneError::UnknownItem(group))?;
    let ItemContent::Group(members) = &target.content else {
        return Err(SceneError::NotAGroup);
    };
    let mut freed = Vec::with_capacity(members.len());
    for member in members {
        let transform = member
            .transform
            .leave_group(&target.transform)
            .ok_or(SceneError::GroupNotUniform)?;
        freed.push(SceneItem {
            transform,
            visible: member.visible && target.visible,
            ..member.clone()
        });
    }
    let index = items
        .iter()
        .position(|item| item.id == group)
        .ok_or(SceneError::UnknownItem(group))?;
    items.splice(index..=index, freed);
    Ok(())
}

/// The transform of the group `group` at the root of `items`.
fn group_transform(items: &[SceneItem], group: SceneItemId) -> Result<Transform, SceneError> {
    let item = items
        .iter()
        .find(|item| item.id == group)
        .ok_or(SceneError::UnknownItem(group))?;
    if item.is_group() {
        Ok(item.transform)
    } else {
        Err(SceneError::NotAGroup)
    }
}

/// Whether `items` place the scene `scene`, at the root or in a group.
pub(super) fn places_scene(items: &[SceneItem], scene: SceneId) -> bool {
    walk(items).any(|item| item.content == ItemContent::Scene(scene))
}

/// Remove every item that places the scene `scene`, at the root or in a
/// group.
pub(super) fn remove_scene_placements(items: &[SceneItem], scene: SceneId) -> Vec<SceneItem> {
    let ids: HashSet<SceneItemId> = openrecord_domain::scene::walk(items)
        .filter(|item| matches!(item.content, ItemContent::Scene(nested) if nested == scene))
        .map(|item| item.id)
        .collect();
    let mut items = items.to_vec();
    remove(&mut items, &ids);
    items
}

/// The sources `items` place, once each, in draw order.
pub(super) fn placed_sources(items: &[SceneItem]) -> Vec<SourceId> {
    let mut sources = Vec::new();
    for item in openrecord_domain::scene::walk(items) {
        if let ItemContent::Source(source) = item.content {
            if !sources.contains(&source) {
                sources.push(source);
            }
        }
    }
    sources
}

/// `base` followed by ` n`, with `base` shortened so the result fits the
/// name limit.
fn numbered(base: &str, n: usize) -> String {
    let suffix = format!(" {n}");
    let keep = MAX_NAME_CHARS.saturating_sub(suffix.chars().count());
    let base: String = base.chars().take(keep).collect();
    format!("{}{suffix}", base.trim_end())
}

/// `base` if it is free, otherwise the first free `base 2`, `base 3`…
pub(super) fn unique_name(base: &str, taken: impl Fn(&str) -> bool) -> String {
    if taken(base) {
        next_free_name(base, taken)
    } else {
        base.to_owned()
    }
}

/// The first free `base 2`, `base 3`…, for a copy of something named
/// `base`. A collection holds far fewer names than numbers, so one is
/// always free; the last number is only a formal fallback.
pub(super) fn next_free_name(base: &str, taken: impl Fn(&str) -> bool) -> String {
    (2..=usize::MAX)
        .map(|n| numbered(base, n))
        .find(|candidate| !taken(candidate))
        .unwrap_or_else(|| numbered(base, usize::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: u64) -> SceneItem {
        SceneItem::new(
            SceneItemId::from_raw(id),
            ItemContent::Source(SourceId::from_raw(1)),
        )
    }

    fn group(id: u64, members: Vec<SceneItem>) -> SceneItem {
        SceneItem::new(SceneItemId::from_raw(id), ItemContent::Group(members))
    }

    fn ids(items: &[SceneItem]) -> Vec<u64> {
        openrecord_domain::scene::walk(items)
            .map(|item| item.id.get())
            .collect()
    }

    #[test]
    fn names_get_the_first_free_number_and_fit_the_limit() {
        let taken = |name: &str| ["Scene", "Scene 2"].contains(&name);
        assert_eq!(unique_name("Intro", taken), "Intro");
        assert_eq!(unique_name("Scene", taken), "Scene 3");
        assert_eq!(next_free_name("Intro", taken), "Intro 2");
        let long = "x".repeat(100);
        let copy = next_free_name(&long, |_| false);
        assert_eq!(copy.chars().count(), 100);
        assert!(copy.ends_with("x 2"));
        // A base cut before a space does not leave a double space.
        let spaced = format!("{} y", "x".repeat(97));
        assert_eq!(
            next_free_name(&spaced, |_| false),
            format!("{} 2", "x".repeat(97))
        );
    }

    #[test]
    fn fresh_ids_are_depth_first() {
        let mut next = Ids { next: 50 };
        let copy = with_fresh_ids(&group(1, vec![item(2), item(3)]), &mut next);
        assert_eq!(ids(&[copy]), [50, 51, 52]);
        assert_eq!(next.next, 53);
    }

    #[test]
    fn take_insert_and_remove_reach_group_members() {
        let mut items = vec![item(1), group(2, vec![item(3), item(4)]), item(5)];
        let (taken, location) = take(&mut items, SceneItemId::from_raw(3)).unwrap();
        assert_eq!(taken.id.get(), 3);
        assert_eq!(location.group, Some(SceneItemId::from_raw(2)));
        insert(
            &mut items,
            ItemLocation {
                group: None,
                index: 3,
            },
            taken,
        )
        .unwrap();
        assert_eq!(ids(&items), [1, 2, 4, 5, 3]);
        assert_eq!(
            insert(
                &mut items,
                ItemLocation {
                    group: None,
                    index: 9
                },
                item(6)
            ),
            Err(SceneError::IndexOutOfRange)
        );
        assert_eq!(
            insert(
                &mut items,
                ItemLocation {
                    group: Some(SceneItemId::from_raw(1)),
                    index: 0
                },
                item(6)
            ),
            Err(SceneError::NotAGroup)
        );
        let removed = remove(
            &mut items,
            &[SceneItemId::from_raw(4), SceneItemId::from_raw(5)]
                .into_iter()
                .collect(),
        );
        assert_eq!(ids(&removed), [4, 5]);
        assert_eq!(ids(&items), [1, 2, 3]);
        let removed = remove(
            &mut items,
            &[SceneItemId::from_raw(2)].into_iter().collect(),
        );
        assert_eq!(ids(&removed), [2]);
        assert_eq!(ids(&items), [1, 3]);
    }

    #[test]
    fn scene_placements_are_removed_everywhere() {
        let nested = |id| {
            SceneItem::new(
                SceneItemId::from_raw(id),
                ItemContent::Scene(SceneId::from_raw(9)),
            )
        };
        let items = vec![nested(1), group(2, vec![nested(3), item(4)]), item(5)];
        assert_eq!(
            ids(&remove_scene_placements(&items, SceneId::from_raw(9))),
            [2, 4, 5]
        );
        assert_eq!(placed_sources(&items), [SourceId::from_raw(1)]);
    }
}
