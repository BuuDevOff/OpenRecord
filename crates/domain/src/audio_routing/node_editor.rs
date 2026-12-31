//! The node editor's model (TASK.md 6.1y, ADR-0135): everything the
//! patchbay needs that does not depend on a toolkit.
//!
//! The editor draws the routing document as a graph: one box per node,
//! one Bézier curve per connection. The model answers the questions a
//! view asks, in canvas units (logical pixels at zoom 1):
//!
//! - [`geometry`]: points, rectangles and the cubic Bézier of a link,
//!   with hit-testing by distance;
//! - [`camera`]: the view transform (zoom about a point, pan, fit to
//!   view, focus), kept in the document's [`Viewport`](super::Viewport);
//! - [`scene`]: the boxes, ports and curves of a document, with
//!   collapsed groups, hit-testing and viewport culling: built once per
//!   document change, it is the cached geometry the view draws from;
//! - [`selection`]: selected nodes and links, by click, toggle and
//!   rectangle;
//! - [`snap`]: grid snapping, node drags, alignment and distribution;
//! - [`layout`]: automatic layered layout;
//! - [`edit`]: the routing commands the editor sends (move, connect,
//!   delete, link gain, mute and tap, groups), each one undo step;
//! - [`taps`]: where a link reads its source, and a copy of a link alone;
//! - [`sinks`]: the Recording box and the stream channels' boxes, and
//!   the wires into them (ADR-0471);
//! - [`clipboard`]: copy, cut, paste and duplicate;
//! - [`catalog`]: the searchable node creation menu and node search;
//! - [`minimap`]: the overview's transform;
//! - [`path`]: the way a sound takes through a node or a link;
//! - [`activity`]: the signal activity shown on links.
//!
//! Nothing here keeps a history: every change is a
//! [`RoutingCommand`](super::RoutingCommand) whose inverse the routing
//! service keeps for undo and redo. Node positions, groups and the
//! viewport persist in the document's
//! [`EditorLayout`](super::EditorLayout), saved with the routing.

pub mod activity;
pub mod camera;
pub mod catalog;
pub mod clipboard;
pub mod edit;
pub mod geometry;
pub mod layout;
pub mod minimap;
pub mod path;
pub mod scene;
pub mod selection;
pub mod sinks;
pub mod snap;
pub mod taps;

pub use activity::{link_activity, Activity, ACTIVITY_FLOOR_DBFS};
pub use camera::{Camera, Size, ZOOM_STEP};
pub use catalog::{create_command, find_nodes, search, NodeTemplate, TemplateKind, TEMPLATES};
pub use clipboard::{Fragment, PasteError, Pasted, DUPLICATE_OFFSET};
pub use edit::{EditError, GROUP_COLOR};
pub use geometry::{LinkCurve, Rect};
pub use layout::auto_layout;
pub use minimap::Minimap;
pub use path::{signal_path, SignalPath};
pub use scene::{
    GroupFrame, Hit, Item, NodeCategory, PortSide, Scene, SceneLink, SceneNode, SceneWire, SinkBox,
};
pub use selection::Selection;
pub use sinks::{
    check_wire, sink_links, unwire_command, wire_command, Sink, SinkError, SinkLink, Wiring,
};
pub use snap::{align, distribute, snap_point, Alignment, Axis, NodeDrag, GRID};
pub use taps::{copy_tap, duplicate_links_command, links_tap_command, next_tap, taps_of, twin_at};
