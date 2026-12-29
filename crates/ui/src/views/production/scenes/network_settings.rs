//! The settings of a network source in its item's menu (ADR-0304).
//!
//! The address is typed on the item's row, as a text source's text is. It
//! can hold a private token, so the menu and the source list show its
//! server only. A change is one undo step.

use openrecord_domain::source::NetworkSource;

use super::menus::{entry, Command, MenuLine};
use crate::locale::{current, text, Key};
use crate::views::production::selection::ItemOn;

fn say(key: Key) -> &'static str {
    text(key, current())
}

/// The lines of the network source `item` shows.
pub(super) fn network_lines(item: ItemOn, network: &NetworkSource) -> Vec<MenuLine> {
    let server = network.server().unwrap_or(say(Key::NetworkNoAddress));
    vec![
        MenuLine::Caption(server.to_owned()),
        MenuLine::Caption(say(Key::NetworkHow).to_owned()),
        entry(say(Key::NetworkType), &[], Command::EditText(item)),
    ]
}

/// The address typed in a network source's field: none when it is empty.
pub(super) fn typed_address(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}
