//! Where the selected links read their source, and copies of links alone
//! (TASK.md 6.1x, 6.1y, ADR-0352).
//!
//! - **Tap:** P moves the selected links to the first one's next point:
//!   after the fader, before it, before the effects, and round again,
//!   passing over a point another link between the same two boxes reads.
//!   The link menu offers each point by name. A processor has no fader,
//!   so its links read what it sends or what it is sent.
//! - **Duplicate:** Ctrl+D with links selected and no box, or the link
//!   menu, adds a copy of each between the same two boxes, reading another
//!   point of the source, and selects the copies. The view says where a
//!   copy reads and that the two add up.
//!
//! Each is one undo step, sent through the routing service like every
//! other edit of the patchbay.

use gpui::Context;
use openrecord_domain::audio_routing::node_editor::{
    copy_tap, duplicate_links_command, links_tap_command, next_tap, taps_of, EditError,
};
use openrecord_domain::audio_routing::{Connection, ConnectionId, RoutingDocument, TapPoint};

use super::menu::{Command, Entry, Line, DUPLICATE_KEYS, TAP_KEYS};
use super::PatchbayView;
use crate::locale::{fill, service_words, text, Key, Language};

/// The points of a strip in the order P goes through them.
const ORDER: [TapPoint; 3] = [
    TapPoint::PostFader,
    TapPoint::PreFader,
    TapPoint::PreEffects,
];

/// The links among `links` that can read their source at `tap`: before
/// the fader, every link but the ones leaving a processor.
pub(super) fn given(
    document: &RoutingDocument,
    links: &[ConnectionId],
    tap: TapPoint,
) -> Vec<ConnectionId> {
    links
        .iter()
        .copied()
        .filter(|id| {
            document
                .connection(*id)
                .is_some_and(|c| taps_of(c.from).contains(&tap))
        })
        .collect()
}

/// `one` in `language`, or `many` with the count when it acts on several.
fn counted(one: Key, many: Key, count: usize, language: Language) -> String {
    if count > 1 {
        fill(many, language, &[("count", &count.to_string())])
    } else {
        text(one, language).to_owned()
    }
}

/// The menu entries that move `links` to another point: every point but
/// the one they all read, the one P leads to first.
pub(super) fn tap_lines(
    document: &RoutingDocument,
    links: &[ConnectionId],
    language: Language,
) -> Vec<Line> {
    let taps: Vec<TapPoint> = links
        .iter()
        .filter_map(|id| document.connection(*id).map(|c| c.tap))
        .collect();
    let Some(first) = taps.first().copied() else {
        return Vec::new();
    };
    let next = links.first().and_then(|link| next_tap(document, *link));
    let start = ORDER.iter().position(|tap| *tap == first).unwrap_or(0) + 1;
    ORDER
        .iter()
        .cycle()
        .skip(start)
        .take(ORDER.len())
        .copied()
        .filter(|tap| taps.iter().any(|read| read != tap))
        .map(|tap| {
            let given = given(document, links, tap);
            let (one, many) = match tap {
                TapPoint::PreEffects => (Key::PatchMakePreEffects, Key::PatchMakePreEffectsMany),
                TapPoint::PreFader => (Key::PatchMakePre, Key::PatchMakePreMany),
                TapPoint::PostFader => (Key::PatchMakePost, Key::PatchMakePostMany),
            };
            let refused = match links_tap_command(document, &given, tap) {
                _ if given.is_empty() => Some(text(Key::PatchNoFader, language).to_owned()),
                Ok(_) => None,
                Err(EditError::SameTap(_)) => Some(text(Key::PatchTapTaken, language).to_owned()),
                Err(error) => Some(service_words(&error.to_string())),
            };
            Line::Entry(Entry {
                label: counted(one, many, given.len(), language),
                keys: (Some(tap) == next).then_some(TAP_KEYS),
                hint: None,
                disabled: refused,
                command: Command::LinkTap(tap),
            })
        })
        .collect()
}

/// The menu entry that duplicates `links`.
pub(super) fn duplicate_line(
    document: &RoutingDocument,
    links: &[ConnectionId],
    language: Language,
) -> Line {
    let full = links.iter().any(|link| copy_tap(document, *link).is_none());
    Line::Entry(Entry {
        label: counted(
            Key::PatchDuplicate,
            Key::PatchDuplicateLinks,
            links.len(),
            language,
        ),
        keys: Some(DUPLICATE_KEYS),
        hint: None,
        disabled: full.then(|| text(Key::PatchEveryTapRead, language).to_owned()),
        command: Command::DuplicateLinks,
    })
}

/// What the view says of the links just added to `document` when they are
/// copies, beside another link between the same boxes: where they read
/// their source, and that each adds to its link.
pub(super) fn said_of_copies(document: &RoutingDocument, links: &[ConnectionId]) -> Option<Key> {
    let beside_another = links
        .iter()
        .filter_map(|id| document.connection(*id))
        .any(|c| {
            let ends = (c.from, c.to);
            let twin = |other: &Connection| other.id != c.id && (other.from, other.to) == ends;
            document.connections.iter().any(twin)
        });
    match links {
        _ if !beside_another => None,
        [copy] => document.connection(*copy).map(|c| match c.tap {
            TapPoint::PreEffects => Key::PatchCopyPreEffects,
            TapPoint::PreFader => Key::PatchCopyPre,
            TapPoint::PostFader => Key::PatchCopyPost,
        }),
        _ => Some(Key::PatchCopies),
    }
}

impl PatchbayView {
    fn selected_links(&self) -> Vec<ConnectionId> {
        self.selection.links().iter().copied().collect()
    }

    /// Make the selected links read their source at `tap`, as one undo
    /// step.
    pub(super) fn set_links_tap(&mut self, tap: TapPoint, cx: &mut Context<'_, Self>) {
        let links = self.selected_links();
        if links.is_empty() {
            return;
        }
        self.request_edit(
            move |draft| links_tap_command(draft, &links, tap).map_err(|e| e.to_string()),
            false,
            cx,
        );
    }

    /// P: the selected links to the point after the first one's.
    pub(super) fn cycle_links_tap(&mut self, cx: &mut Context<'_, Self>) {
        let Some(first) = self.selected_links().first().copied() else {
            return;
        };
        if let Some(tap) = next_tap(&self.document, first) {
            self.set_links_tap(tap, cx);
        } else {
            self.notice = Some(EditError::EveryTapRead.to_string());
            cx.notify();
        }
    }

    /// Add a copy of every selected link, as one undo step, and select the
    /// copies.
    pub(super) fn duplicate_links(&mut self, cx: &mut Context<'_, Self>) {
        let links = self.selected_links();
        if links.is_empty() {
            return;
        }
        self.request_edit(
            move |draft| duplicate_links_command(draft, &links).map_err(|e| e.to_string()),
            true,
            cx,
        );
    }
}
