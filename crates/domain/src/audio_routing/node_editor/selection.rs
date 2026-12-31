//! What is selected in the editor: boxes and links.

use std::collections::BTreeSet;

use super::geometry::Rect;
use super::scene::{Hit, Item, Scene};
use crate::audio_routing::ids::ConnectionId;
use crate::audio_routing::model::NodeRef;

/// Selected boxes and links.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Selection {
    items: BTreeSet<Item>,
    links: BTreeSet<ConnectionId>,
}

impl Selection {
    /// Whether nothing is selected.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.links.is_empty()
    }

    /// The selected boxes.
    #[must_use]
    pub fn items(&self) -> &BTreeSet<Item> {
        &self.items
    }

    /// The selected links.
    #[must_use]
    pub fn links(&self) -> &BTreeSet<ConnectionId> {
        &self.links
    }

    /// Whether the box `item` is selected.
    #[must_use]
    pub fn has_item(&self, item: Item) -> bool {
        self.items.contains(&item)
    }

    /// Whether the link `connection` is selected.
    #[must_use]
    pub fn has_link(&self, connection: ConnectionId) -> bool {
        self.links.contains(&connection)
    }

    /// Select nothing.
    pub fn clear(&mut self) {
        self.items.clear();
        self.links.clear();
    }

    /// Select exactly `items` and `links`.
    pub fn set(
        &mut self,
        items: impl IntoIterator<Item = Item>,
        links: impl IntoIterator<Item = ConnectionId>,
    ) {
        self.items = items.into_iter().collect();
        self.links = links.into_iter().collect();
    }

    /// A click on `hit` (`None`: the background). Without `toggle`, a
    /// click selects what it hits alone, unless it is already selected
    /// (so a drag can move the whole selection), and a click on the
    /// background clears the selection. With `toggle` (Ctrl or Shift),
    /// it adds or removes what it hits and leaves the rest. A group's
    /// title band selects its members.
    pub fn click(&mut self, scene: &Scene, hit: Option<Hit>, toggle: bool) {
        match hit {
            None => {
                if !toggle {
                    self.clear();
                }
            }
            Some(Hit::Node(item) | Hit::Port { item, .. }) => {
                if toggle {
                    if !self.items.remove(&item) {
                        self.items.insert(item);
                    }
                } else if !self.items.contains(&item) {
                    self.set([item], []);
                }
            }
            Some(Hit::Link(connection)) => {
                if toggle {
                    if !self.links.remove(&connection) {
                        self.links.insert(connection);
                    }
                } else if !self.links.contains(&connection) {
                    self.set([], [connection]);
                }
            }
            // A wire draws a route: it is made and taken away from its
            // ends, and is not part of a selection.
            Some(Hit::Wire { .. }) => {}
            Some(Hit::Frame(group)) => {
                let members: Vec<Item> = scene
                    .frames()
                    .iter()
                    .filter(|f| f.group == group)
                    .flat_map(|f| f.members.iter().map(|n| Item::Node(*n)))
                    .collect();
                if !toggle {
                    self.clear();
                }
                self.items.extend(members);
            }
        }
    }

    /// A selection rectangle: the boxes it touches and the links wholly
    /// inside it, added to the selection with `add`, replacing it
    /// otherwise.
    pub fn select_rect(&mut self, scene: &Scene, rect: Rect, add: bool) {
        if !add {
            self.clear();
        }
        self.items.extend(scene.items_in(rect));
        self.links.extend(scene.links_in(rect));
    }

    /// Select every box and link.
    pub fn select_all(&mut self, scene: &Scene) {
        self.set(
            scene.nodes().iter().map(|n| n.item),
            scene.links().iter().map(|l| l.connection),
        );
    }

    /// Drop what `scene` no longer has (after an edit, an undo, a group
    /// collapsed or expanded).
    pub fn retain(&mut self, scene: &Scene) {
        self.items.retain(|item| scene.node(*item).is_some());
        self.links.retain(|link| scene.link(*link).is_some());
    }

    /// The selected nodes: selected boxes, a collapsed group counting for
    /// its members, each once, in the scene's order.
    #[must_use]
    pub fn nodes(&self, scene: &Scene) -> Vec<NodeRef> {
        scene
            .nodes()
            .iter()
            .filter(|n| self.items.contains(&n.item))
            .flat_map(|n| n.members.iter().copied())
            .collect()
    }
}

#[cfg(test)]
// Positions on the grid and simple fractions are exact.
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;
    use crate::audio_routing::defaults::default_document;
    use crate::audio_routing::node_editor::layout::auto_layout;
    use crate::audio_routing::RoutingDocument;

    fn scene() -> (RoutingDocument, Scene) {
        let mut document = default_document();
        document.editor.positions = auto_layout(&document);
        let scene = Scene::build(&document, &[]);
        (document, scene)
    }

    #[test]
    fn clicks_select_toggle_and_clear() {
        let (document, scene) = scene();
        let a = Item::Node(NodeRef::Input(document.inputs[0].id));
        let b = Item::Node(NodeRef::Track(document.tracks[0].id));
        let link = document.connections[0].id;
        let mut selection = Selection::default();
        selection.click(&scene, Some(Hit::Node(a)), false);
        assert!(selection.has_item(a));
        selection.click(&scene, Some(Hit::Node(b)), true);
        assert_eq!(selection.items().len(), 2);
        // A plain click on a selected box keeps the selection, for a drag.
        selection.click(&scene, Some(Hit::Node(a)), false);
        assert_eq!(selection.items().len(), 2);
        selection.click(&scene, Some(Hit::Node(b)), true);
        assert!(!selection.has_item(b));
        selection.click(&scene, Some(Hit::Link(link)), false);
        assert!(selection.has_link(link) && selection.items().is_empty());
        selection.click(&scene, Some(Hit::Node(a)), true);
        assert!(selection.has_link(link) && selection.has_item(a));
        selection.click(&scene, None, true);
        assert!(!selection.is_empty());
        selection.click(&scene, None, false);
        assert!(selection.is_empty());
    }

    #[test]
    fn rectangles_add_or_replace_and_retain_prunes() {
        let (mut document, scene) = scene();
        let mut selection = Selection::default();
        selection.select_rect(&scene, scene.bounds().unwrap().inflate(100.0), false);
        assert_eq!(selection.items().len(), scene.nodes().len());
        assert_eq!(selection.links().len(), scene.links().len());
        assert_eq!(selection.nodes(&scene).len(), document.nodes().count());
        selection.select_rect(
            &scene,
            Rect::new(super::super::geometry::point(-1e5, 0.0), 1.0, 1.0),
            false,
        );
        assert!(selection.is_empty());
        selection.select_all(&scene);
        let track = document.tracks[0].id;
        crate::audio_routing::RoutingCommand::Remove {
            node: NodeRef::Track(track),
        }
        .apply(&mut document)
        .unwrap();
        let after = Scene::build(&document, &[]);
        selection.retain(&after);
        assert!(!selection.has_item(Item::Node(NodeRef::Track(track))));
        assert_eq!(selection.items().len(), after.nodes().len());
        assert_eq!(selection.links().len(), after.links().len());
    }
}
