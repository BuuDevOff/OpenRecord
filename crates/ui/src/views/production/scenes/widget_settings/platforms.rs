//! The chat widget's platform filter in its menu (TASK.md 10.5,
//! ADR-0280), read like the chat panel's platform chips: "All
//! platforms" is on while the widget's list is empty, which shows every
//! platform (ADR-0232); each platform's entry puts it in the list or
//! takes it out, so a widget shows only the platforms turned on; "All
//! platforms" empties the list again.

use openrecord_domain::platform::{self, PlatformId};
use openrecord_domain::source::ChatWidget;

use super::super::menus::{entry, hinted, MenuLine};
use super::{on_off, say, ChatWidgetEdit};
use crate::locale::Key;

/// The platforms offered, by catalog identifier: those whose chat
/// `docs/accounts/chat-providers.md` describes.
pub(super) const CHAT_PLATFORMS: [&str; 5] = ["twitch", "youtube", "kick", "tiktok", "facebook"];

/// The filter's lines for `widget`, each change made through `command`.
pub(super) fn lines(
    widget: &ChatWidget,
    command: impl Fn(ChatWidgetEdit) -> super::Command,
) -> Vec<MenuLine> {
    let chosen = &widget.filter.platforms;
    let mut lines = vec![hinted(
        entry(
            say(Key::ChatAllPlatforms),
            &[],
            command(ChatWidgetEdit::EveryPlatform),
        ),
        Some(on_off(chosen.is_empty())),
    )];
    for id in CHAT_PLATFORMS {
        let platform = PlatformId::new(id);
        let name = platform::find(&platform).map_or(id, |info| info.name);
        let on = chosen.contains(&platform);
        lines.push(hinted(
            entry(name, &[], command(ChatWidgetEdit::Platform(id, !on))),
            Some(on_off(on)),
        ));
    }
    lines
}

/// `widget`'s filter with `edit` applied, if `edit` is about platforms.
pub(super) fn apply(widget: &mut ChatWidget, edit: ChatWidgetEdit) {
    match edit {
        ChatWidgetEdit::Platform(id, true) => {
            widget.filter.platforms.insert(PlatformId::new(id));
        }
        ChatWidgetEdit::Platform(id, false) => {
            widget.filter.platforms.remove(&PlatformId::new(id));
        }
        ChatWidgetEdit::EveryPlatform => widget.filter.platforms.clear(),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::ids::SourceId;
    use openrecord_domain::source::{SourceKind, SourceKindTag};

    use super::super::{edited_chat_widget, Command};
    use super::*;

    fn chat() -> ChatWidget {
        match SourceKindTag::ChatWidget.default_kind() {
            SourceKind::ChatWidget(widget) => widget,
            _ => unreachable!("a chat widget"),
        }
    }

    fn edited(widget: &ChatWidget, edit: ChatWidgetEdit) -> Option<ChatWidget> {
        match edited_chat_widget(&SourceKind::ChatWidget(widget.clone()), edit) {
            Some(SourceKind::ChatWidget(widget)) => Some(widget),
            _ => None,
        }
    }

    fn chosen(widget: &ChatWidget) -> Vec<&str> {
        widget
            .filter
            .platforms
            .iter()
            .map(PlatformId::as_str)
            .collect()
    }

    #[test]
    fn every_platform_offered_is_in_the_catalog() {
        for id in CHAT_PLATFORMS {
            assert!(platform::find(&PlatformId::new(id)).is_some(), "{id}");
        }
    }

    #[test]
    fn platforms_are_chosen_one_by_one_and_all_shown_again() {
        let widget = chat();
        let twitch = edited(&widget, ChatWidgetEdit::Platform("twitch", true)).expect("changed");
        assert_eq!(chosen(&twitch), ["twitch"]);
        assert_eq!(twitch.problem(), None);
        let both = edited(&twitch, ChatWidgetEdit::Platform("kick", true)).expect("changed");
        assert_eq!(chosen(&both), ["kick", "twitch"]);
        let kick = edited(&both, ChatWidgetEdit::Platform("twitch", false)).expect("changed");
        assert_eq!(chosen(&kick), ["kick"]);
        assert_eq!(edited(&kick, ChatWidgetEdit::Platform("kick", true)), None);
        let every = edited(&both, ChatWidgetEdit::EveryPlatform).expect("changed");
        assert_eq!(chosen(&every), Vec::<&str>::new());
        assert_eq!(edited(&every, ChatWidgetEdit::EveryPlatform), None);
    }

    #[test]
    fn each_entry_turns_its_platform_the_other_way() {
        let source = SourceId::from_raw(3);
        let mut widget = chat();
        widget.filter.platforms.insert(PlatformId::new("youtube"));
        let commands: Vec<(Command, Option<&str>)> =
            lines(&widget, |edit| Command::ChatWidget(source, edit))
                .into_iter()
                .filter_map(|line| match line {
                    MenuLine::Entry(entry) => Some((entry.command, entry.hint)),
                    _ => None,
                })
                .collect();
        let (on, off) = (Some(on_off(true)), Some(on_off(false)));
        assert_eq!(
            commands,
            [
                (
                    Command::ChatWidget(source, ChatWidgetEdit::EveryPlatform),
                    off
                ),
                (
                    Command::ChatWidget(source, ChatWidgetEdit::Platform("twitch", true)),
                    off
                ),
                (
                    Command::ChatWidget(source, ChatWidgetEdit::Platform("youtube", false)),
                    on
                ),
                (
                    Command::ChatWidget(source, ChatWidgetEdit::Platform("kick", true)),
                    off
                ),
                (
                    Command::ChatWidget(source, ChatWidgetEdit::Platform("tiktok", true)),
                    off
                ),
                (
                    Command::ChatWidget(source, ChatWidgetEdit::Platform("facebook", true)),
                    off
                ),
            ]
        );
        let every = lines(&chat(), |edit| Command::ChatWidget(source, edit));
        let Some(MenuLine::Entry(first)) = every.first() else {
            panic!("an entry");
        };
        assert_eq!(first.hint, on, "every platform is shown");
    }
}
