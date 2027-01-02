//! The folder of the installer's window, drawn headless: nothing is
//! installed, and no folder is looked at but by the computer of the tests.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{KeyDownEvent, KeyUpEvent, Keystroke};
use openrecord_application::ports::program_setup::{PlaceProblem, SetupDone, SetupProblem};

use super::super::tests::{Fake, Opened, DEFAULT};
use super::super::{SetupTask, Stage, HEIGHT};
use super::*;
use crate::native::file_dialog::FakeFileDialogs;
use crate::tokens::px;

impl Opened {
    /// Write `folder` in the field, in place of what it holds.
    fn write(&mut self, folder: &str) {
        let view = self.view.clone();
        self.cx.update(|window, cx| {
            let field = view.read(cx).place.clone();
            field.update(cx, |field, cx| {
                field.set_text("", cx);
                field.insert(folder, window, cx);
            });
        });
        self.settle();
    }

    fn written(&mut self) -> String {
        self.view
            .read_with(&self.cx, |view, cx| view.place.read(cx).text().to_owned())
    }

    fn press(&mut self, key: &'static str) {
        let keystroke = Keystroke::parse(key).unwrap();
        self.cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        self.cx.simulate_event(KeyUpEvent { keystroke });
        self.settle();
    }
}

fn folders(fake: &Arc<Fake>) -> Vec<String> {
    fake.folders.lock().unwrap().clone()
}

#[test]
fn it_offers_the_folder_of_program_files_and_says_the_room() {
    let fake = Fake::new(None, Some(false));
    let mut opened = Opened::agreed(&fake, "en-US");
    let tree = opened.tree();
    for said in [
        "Install in",
        "Browse…",
        "Open Record will be in C:\\\\Program Files\\\\Open Record",
        "It takes 120 MiB. 50.0 GiB are free on C:",
    ] {
        assert!(tree.contains(said), "{said}: {tree}");
    }
    assert_eq!(opened.written(), DEFAULT);

    let mut opened = Opened::agreed(&fake, "fr-FR");
    let tree = opened.tree();
    for said in [
        "Installer dans",
        "Parcourir…",
        "Open Record sera dans C:\\\\Program Files\\\\Open Record",
        "Il prend 120 Mio. 50,0 Gio sont libres sur C:",
    ] {
        assert!(tree.contains(said), "{said}: {tree}");
    }
}

#[test]
fn what_is_written_always_ends_with_the_programs_folder() {
    let fake = Fake::new(None, Some(false));
    let mut opened = Opened::agreed(&fake, "en-US");
    opened.write("D:\\Apps");
    let tree = opened.tree();
    assert!(
        tree.contains("Open Record will be in D:\\\\Apps\\\\Open Record"),
        "{tree}"
    );
    assert!(tree.contains("free on D:"), "{tree}");
    opened.click("setup-act");
    assert_eq!(folders(&fake), ["D:\\Apps\\Open Record"]);
    assert_eq!(fake.asked(), ["install camera=true desktop=true"]);
}

#[test]
fn the_systems_window_picks_a_folder() {
    let fake = Fake::new(None, Some(false));
    let mut opened = Opened::agreed(&fake, "en-US");
    let dialogs = opened.cx.update(|_, cx| FakeFileDialogs::install(cx));
    dialogs.answer_open(Picked::Chosen(vec![PathBuf::from("E:\\Games")]));
    opened.click("setup-browse");
    assert_eq!(dialogs.opened(), [OpenRequest::folder("Choose")]);
    assert_eq!(opened.written(), "E:\\Games\\Open Record");
    assert!(opened.tree().contains("free on E:"));

    // Closed without a choice: nothing changes.
    opened.click("setup-browse");
    assert_eq!(opened.written(), "E:\\Games\\Open Record");
    // It did not open: said, and the field still works.
    dialogs.answer_open(Picked::Failed);
    opened.click("setup-browse");
    let tree = opened.tree();
    assert!(tree.contains("Write the folder in the field"), "{tree}");
    opened.write("F:\\");
    assert!(!opened.tree().contains("Write the folder in the field"));
    opened.click("setup-act");
    assert_eq!(folders(&fake), ["F:\\Open Record"]);
}

#[test]
fn a_refused_folder_is_said_and_never_installed_in() {
    let texts = [
        (PlaceProblem::Written, "Write a whole folder"),
        (PlaceProblem::TooLong, "too long"),
        (PlaceProblem::Disk, "not a disk fixed in this computer"),
        (PlaceProblem::FileSystem, "Choose a disk in NTFS"),
        (PlaceProblem::Protected, "the folder of Windows"),
        (PlaceProblem::Link, "a link or a shortened name"),
        (PlaceProblem::Open, "without administrator rights"),
        (PlaceProblem::Taken, "holds something else"),
    ];
    assert_eq!(texts.len(), PlaceProblem::ALL.len());
    for (problem, said) in texts {
        let fake = Fake::new(None, Some(false));
        fake.refused.lock().unwrap().push(("Bad", problem));
        let mut opened = Opened::agreed(&fake, "en-US");
        opened.write("D:\\Bad");
        let tree = opened.tree();
        assert!(tree.contains(said), "{problem:?}: {tree}");
        opened.click("setup-act");
        opened.cx.simulate_keystrokes("enter");
        opened.settle();
        assert_eq!(opened.stage(), Stage::Asking, "{problem:?}");
        assert!(fake.asked().is_empty(), "{problem:?}");

        // Another folder, and it goes on.
        opened.write("D:\\Good");
        assert!(!opened.tree().contains(said), "{problem:?}");
        opened.click("setup-act");
        assert_eq!(folders(&fake), ["D:\\Good\\Open Record"]);
    }
}

#[test]
fn a_disk_without_the_room_is_said_and_not_installed_on() {
    let fake = Fake::new(None, Some(false));
    *fake.free.lock().unwrap() = Some(3 * 1024 * 1024);
    let mut opened = Opened::agreed(&fake, "en-US");
    let tree = opened.tree();
    let said = "There is not enough room on C:: Open Record takes 120 MiB and 3 MiB are free.";
    assert!(tree.contains(said), "{tree}");
    opened.click("setup-act");
    assert_eq!(fake.asked(), [] as [String; 0]);
    // The room is not known: it is tried.
    *fake.free.lock().unwrap() = None;
    opened.write("D:\\Apps");
    assert!(opened.tree().contains("It takes 120 MiB."));
    opened.click("setup-act");
    assert_eq!(folders(&fake), ["D:\\Apps\\Open Record"]);
}

#[test]
fn what_the_step_refuses_brings_back_to_the_folder() {
    let refused = Err(SetupProblem::Place(PlaceProblem::Open));
    let fake = Fake::new(None, Some(false)).answers(refused);
    let mut opened = Opened::agreed(&fake, "fr-FR");
    opened.write("D:\\Jeux");
    opened.click("setup-act");
    let tree = opened.tree();
    assert!(tree.contains("sans droits d’administrateur"), "{tree}");
    assert!(tree.contains("Choisir un autre dossier"), "{tree}");
    assert_eq!(opened.ended.get(), Some(refused));

    opened.click("setup-act");
    assert_eq!(opened.stage(), Stage::Asking);
    assert_eq!(fake.asked().len(), 1, "going back installs nothing");
    assert!(opened.tree().contains("sans droits d’administrateur"));
    opened.click("setup-act");
    assert_eq!(
        fake.asked().len(),
        1,
        "nor does the folder that was refused"
    );

    *fake.answer.lock().unwrap() = Ok(SetupDone { camera: true });
    opened.write("D:\\");
    opened.click("setup-act");
    assert_eq!(folders(&fake), ["D:\\Jeux\\Open Record", "D:\\Open Record"]);
    assert_eq!(opened.ended.get(), Some(Ok(SetupDone { camera: true })));
}

#[test]
fn the_folder_is_chosen_from_the_keyboard() {
    let fake = Fake::new(None, Some(false));
    let mut opened = Opened::agreed(&fake, "en-US");
    let dialogs = opened.cx.update(|_, cx| FakeFileDialogs::install(cx));
    // The field, then Browse.
    opened.cx.simulate_keystrokes("tab");
    opened.settle();
    opened.cx.simulate_input("X");
    opened.settle();
    assert_eq!(opened.written(), format!("{DEFAULT}X"));
    opened.cx.simulate_keystrokes("tab");
    opened.settle();
    assert!(opened.cx.debug_bounds("focus-ring").is_some());
    dialogs.answer_open(Picked::Chosen(vec![PathBuf::from("D:\\Apps")]));
    opened.press("space");
    assert_eq!(dialogs.opened().len(), 1);
    assert_eq!(opened.written(), "D:\\Apps\\Open Record");
    // Enter in the field installs.
    opened.cx.simulate_keystrokes("shift-tab");
    opened.settle();
    opened.cx.simulate_keystrokes("enter");
    opened.settle();
    assert_eq!(folders(&fake), ["D:\\Apps\\Open Record"]);
}

#[test]
fn an_installed_program_is_offered_its_own_folder_and_nothing_is_asked_to_remove_it() {
    let mut fake = Fake::new(Some("1.0.0"), Some(true));
    Arc::get_mut(&mut fake).unwrap().found.folder = "D:\\Apps\\Open Record".into();
    let mut opened = Opened::agreed(&fake, "en-US");
    assert_eq!(opened.written(), "D:\\Apps\\Open Record");
    opened.click("setup-act");
    assert_eq!(folders(&fake), ["D:\\Apps\\Open Record"]);

    let mut opened = Opened::new(&fake, SetupTask::Uninstall, "en-US");
    opened.settle();
    assert!(opened.cx.debug_bounds("setup-place").is_none());
    assert!(opened.cx.debug_bounds("setup-browse").is_none());
}

#[test]
fn the_longest_refusal_fits_in_the_window_in_both_languages() {
    for language in ["en-US", "fr-FR"] {
        let fake = Fake::new(Some("1.0.0"), Some(true));
        fake.refused
            .lock()
            .unwrap()
            .push(("Bad", PlaceProblem::Open));
        let mut opened = Opened::agreed(&fake, language);
        opened.write("D:\\Bad\\A folder with a rather long name\\And another below it");
        let act = opened.cx.debug_bounds("setup-act").expect("drawn");
        assert!(act.bottom() <= px(HEIGHT), "{language}: {act:?}");
        let desktop = opened.cx.debug_bounds("setup-desktop").expect("drawn");
        assert!(desktop.bottom() < act.top(), "{language}");
        let note = opened.cx.debug_bounds("setup-place-note").expect("drawn");
        let camera = opened.cx.debug_bounds("setup-camera").expect("drawn");
        assert!(note.bottom() < camera.top(), "{language}");
    }
}

#[test]
fn sizes_are_said_as_a_disk_shows_them() {
    const MIB: u64 = 1024 * 1024;
    for (bytes, english, french) in [
        (1, "1 MiB", "1 Mio"),
        (120 * MIB, "120 MiB", "120 Mio"),
        (120 * MIB + 1, "121 MiB", "121 Mio"),
        (1024 * MIB, "1.0 GiB", "1,0 Gio"),
        (1536 * MIB, "1.5 GiB", "1,5 Gio"),
        (250 * 1024 * MIB + 990 * MIB, "250.9 GiB", "250,9 Gio"),
    ] {
        assert_eq!(size(bytes, Language::English), english);
        assert_eq!(size(bytes, Language::French), french);
    }
    assert_eq!(size(1536 * MIB, Language::Portuguese), "1,5 GiB");
}
