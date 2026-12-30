//! The bar over the messages, the grouped messages, the composer and the
//! emoji picker, in a headless window (ADR-0444).

use super::*;
use crate::views::production::chat::Card;

fn typed(rig: &mut Rig) -> String {
    let panel = panel(rig);
    panel.read_with(&rig.cx, |panel, cx| {
        panel.message.read(cx).text().to_owned()
    })
}

fn picking(rig: &mut Rig) -> bool {
    let panel = panel(rig);
    panel.read_with(&rig.cx, |panel, cx| panel.picker.read(cx).is_open())
}

#[test]
fn an_emoji_is_written_where_the_caret_is_and_the_picker_stays() {
    let mut rig = open();
    open_chat(&mut rig);
    assert!(rig.cx.debug_bounds("chat-emoji-picker").is_none());
    click(&mut rig.cx, "chat-emoji");
    assert!(picking(&mut rig));
    let picker = rig.cx.debug_bounds("chat-emoji-picker").expect("drawn");
    let drawer = rig.cx.debug_bounds("chat-drawer").expect("drawn");
    let composer = rig.cx.debug_bounds("chat-composer").expect("drawn");
    assert!(picker.left() >= drawer.left() && picker.right() <= drawer.right());
    assert!(picker.bottom() <= composer.top(), "over the field");

    click(&mut rig.cx, "chat-emoji-cell-0");
    click(&mut rig.cx, "chat-emoji-cell-0");
    assert!(picking(&mut rig), "open for the next one");
    let first = crate::locale::emoji::SMILEYS[0].0;
    assert_eq!(typed(&mut rig), first.repeat(2));

    // Its button closes it, and does not open it again.
    click(&mut rig.cx, "chat-emoji");
    assert!(!picking(&mut rig));
}

#[test]
fn the_keyboard_finds_writes_and_closes() {
    let mut rig = open();
    rig.cx.update(|window, _| window.activate_window());
    open_chat(&mut rig);
    click(&mut rig.cx, "chat-emoji");
    // The search has the focus.
    rig.cx.simulate_input("rocket");
    frames(&mut rig.cx, 2);
    press(&mut rig.cx, "enter");
    assert_eq!(typed(&mut rig), "\u{1f680}");
    press(&mut rig.cx, "escape");
    assert!(!picking(&mut rig));
    assert!(is_open(&rig, Drawer::Chat), "the chat stays");
    // Back in the message.
    rig.cx.simulate_input(" go");
    assert_eq!(typed(&mut rig), "\u{1f680} go");
}

#[test]
fn the_search_is_ready_to_type_in_as_soon_as_it_opens() {
    let mut rig = open();
    rig.cx.update(|window, _| window.activate_window());
    rig.chat.receive(message("twitch", "a", "hello"));
    rig.chat.receive(message("twitch", "b", "bye"));
    open_chat(&mut rig);
    click(&mut rig.cx, "chat-search");
    rig.cx.simulate_input("bye");
    frames(&mut rig.cx, 2);
    let panel = panel(&mut rig);
    let count = panel.read_with(&rig.cx, |panel, _| panel.rows().len());
    assert_eq!(count, 1);
}

#[test]
fn a_press_elsewhere_and_a_sent_message_close_the_picker() {
    let mut rig = open();
    open_chat(&mut rig);
    click(&mut rig.cx, "chat-emoji");
    click(&mut rig.cx, "chat-platform-all");
    assert!(!picking(&mut rig));

    click(&mut rig.cx, "chat-emoji");
    click(&mut rig.cx, "chat-emoji-cell-1");
    click(&mut rig.cx, "chat-target-0");
    assert!(picking(&mut rig), "the card under it is part of it");
    click(&mut rig.cx, "chat-send");
    assert!(!picking(&mut rig));
    assert_eq!(rig.channel.sent.lock().unwrap().len(), 1);
}

#[test]
fn the_emotes_of_the_chat_are_offered_as_their_code() {
    let mut rig = open();
    rig.chat.receive(ChatMessage::new(
        PlatformId::new("twitch"),
        UnixMillis::from_millis(0),
        ChatAuthor::new("nova"),
        [Segment::Emote {
            code: "Kappa".into(),
            image: None,
        }],
    ));
    open_chat(&mut rig);
    click(&mut rig.cx, "chat-emoji");
    // Nothing is recent yet: the emotes are the first tab.
    click(&mut rig.cx, "chat-emoji-tab-0");
    click(&mut rig.cx, "chat-emoji-cell-0");
    click(&mut rig.cx, "chat-emoji-cell-0");
    assert_eq!(typed(&mut rig).trim(), "Kappa Kappa");
}

#[test]
fn the_messages_an_author_writes_in_a_row_say_the_name_once() {
    let mut rig = open();
    for id in ["a", "b"] {
        rig.chat.receive(message("twitch", id, "gg"));
    }
    rig.chat.receive(message("youtube", "c", "gg"));
    open_chat(&mut rig);
    assert!(rig.cx.debug_bounds("chat-author-0").is_some());
    assert!(rig.cx.debug_bounds("chat-author-1").is_none());
    assert!(rig.cx.debug_bounds("chat-author-2").is_some());
    // A press on a name writes to them.
    click(&mut rig.cx, "chat-author-0");
    assert_eq!(typed(&mut rig).trim(), "@nova");
}

#[test]
fn one_card_opens_at_a_time_and_the_filters_are_cleared_at_once() {
    let mut rig = open();
    rig.chat.receive(message("twitch", "a", "hello"));
    rig.chat
        .receive(message("twitch", "b", "https://example.com"));
    open_chat(&mut rig);
    let panel = panel(&mut rig);
    let state = |rig: &Rig| panel.read_with(&rig.cx, |panel, _| (panel.card, panel.rows().len()));
    assert_eq!(state(&rig), (None, 2));
    click(&mut rig.cx, "chat-search");
    assert_eq!(state(&rig).0, Some(Card::Search));
    assert!(rig.cx.debug_bounds("chat-clear").is_none());
    click(&mut rig.cx, "chat-links-only");
    rig.cx.run_until_parked();
    assert_eq!(state(&rig).1, 1);
    click(&mut rig.cx, "chat-clear");
    assert_eq!(state(&rig).1, 2);
    click(&mut rig.cx, "chat-options");
    assert_eq!(state(&rig).0, Some(Card::Pictures));
    click(&mut rig.cx, "chat-options");
    assert_eq!(state(&rig).0, None);
}

#[test]
fn the_newest_message_stays_in_sight_when_a_card_takes_room() {
    let mut rig = open();
    for n in 0..80 {
        rig.chat
            .receive(message("twitch", &format!("m{n}"), &format!("message {n}")));
    }
    open_chat(&mut rig);
    poll(&mut rig.cx);
    let panel = panel(&mut rig);
    let scroll = panel.read_with(&rig.cx, |panel, _| panel.scroll.clone());
    let before = scroll.max_offset().y;
    click(&mut rig.cx, "chat-search");
    assert!(scroll.max_offset().y > before, "the card takes room");
    assert_eq!(-scroll.offset().y, scroll.max_offset().y);
    // Reading back, it stays where it is.
    scroll.set_offset(gpui::point(px(0.0), px(-40.0)));
    click(&mut rig.cx, "chat-options");
    assert_eq!(scroll.offset().y, px(-40.0));
}
