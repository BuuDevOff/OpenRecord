//! What is thought of a program, and which game is played.

use super::*;
use crate::stand_ins::{InMemoryClipBook, InMemoryFrontPrograms};

#[test]
fn the_tables_are_in_order_to_be_searched() {
    assert!(NOT_GAMES.is_sorted());
    assert!(NAMES.is_sorted());
    let low = |name: &str| name == name.to_lowercase();
    assert!(NOT_GAMES.iter().all(|name| low(name)));
    assert!(NAMES.iter().all(|(name, _)| low(name)));
}

#[test]
fn a_program_is_a_game_unless_it_is_known_to_be_something_else() {
    for (program, name, game) in [
        ("cs2.exe", "Counter-Strike 2", true),
        ("Hades2.exe", "Hades2", true),
        ("Dead_Cells_x64.exe", "Dead Cells", true),
        ("Stray-Win64-Shipping.exe", "Stray", true),
        ("VALORANT-Win64-Shipping.exe", "VALORANT", true),
        ("factorio", "Factorio", true),
        ("Chrome.exe", "Chrome", false),
        ("MPC-HC64.EXE", "MPC-HC64", false),
        ("Bubbles.scr", "Bubbles", false),
        ("\u{e9}toile.exe", "\u{e9}toile", true),
    ] {
        let guessed = guess(program);
        assert_eq!((guessed.name.as_str(), guessed.game), (name, game));
        assert_eq!(guessed.program, program);
        assert!(!guessed.corrected);
    }
}

#[test]
fn a_name_loses_what_a_file_system_refuses() {
    let words = |name: &str| file_words(name);
    assert_eq!(words("Half-Life: Alyx").as_deref(), Some("Half-Life Alyx"));
    assert_eq!(words("S.T.A.L.K.E.R.").as_deref(), Some("S.T.A.L.K.E.R"));
    assert_eq!(words(" a \t b/..\\c ").as_deref(), Some("a b..c"));
    assert_eq!(words("..").as_deref(), None);
    assert_eq!(words("?*").as_deref(), None);
    assert_eq!(words("Con").as_deref(), Some("Con game"));
    assert_eq!(words("com1.x").as_deref(), Some("com1.x game"));
    assert_eq!(words("Command").as_deref(), Some("Command"));
    assert_eq!(words(&"é".repeat(200)).map(|n| n.chars().count()), Some(60));
}

fn watching() -> (Arc<InMemoryFrontPrograms>, Arc<InMemoryClipBook>, GameWatch) {
    let front = Arc::new(InMemoryFrontPrograms::default());
    let book = Arc::new(InMemoryClipBook::default());
    let watch = GameWatch::new(Arc::clone(&front) as _, Arc::clone(&book) as _);
    (front, book, watch)
}

const MINUTE: Duration = Duration::from_secs(60);

#[test]
fn a_game_is_played_until_its_window_closes() {
    let (front, _, watch) = watching();
    watch.look();
    assert!(!watch.is_playing());
    front.show("cs2.exe");
    watch.look();
    assert!(watch.is_playing());
    // Left for the desktop.
    front.leave();
    watch.look();
    assert!(watch.is_playing());
    assert_eq!(
        watch.game_within(MINUTE).as_deref(),
        Some("Counter-Strike 2")
    );
    assert_eq!(watch.game_within(Duration::ZERO), None, "too long ago");
    front.close();
    watch.look();
    assert!(!watch.is_playing());
    // Its last moments are still in the clip.
    assert!(watch.game_within(MINUTE).is_some());
}

#[test]
fn a_game_skipped_stays_so_until_it_closes() {
    let (front, _, watch) = watching();
    front.show("cs2.exe");
    watch.look();
    watch.skip();
    watch.look();
    assert!(!watch.is_playing());
    front.show("hades2.exe");
    watch.look();
    assert!(watch.is_playing(), "another game");
    front.show("cs2.exe");
    watch.look();
    assert!(watch.is_playing(), "opened again");
}

#[test]
fn what_the_user_corrected_is_what_counts() {
    let (front, book, watch) = watching();
    front.show("vlc.exe");
    watch.look();
    assert!(!watch.is_playing(), "a video player");
    let correct = |name: &str, game| {
        book.remember(KnownProgram {
            program: "VLC.exe".to_owned(),
            name: name.to_owned(),
            game,
            corrected: true,
        })
        .unwrap();
    };
    correct("My game", true);
    watch.look();
    assert!(watch.is_playing());
    assert_eq!(watch.game_within(MINUTE).as_deref(), Some("My game"));
    front.leave();
    correct("My game", false);
    watch.look();
    assert!(!watch.is_playing());
    assert_eq!(watch.game_within(MINUTE), None);
    assert_eq!(book.programs().len(), 1);
}

#[test]
fn nothing_said_of_the_program_names_it() {
    let program = FrontProgram {
        program: "secret.exe".to_owned(),
        window: (1, 2),
    };
    assert!(!format!("{program:?}").contains("secret"));
}
