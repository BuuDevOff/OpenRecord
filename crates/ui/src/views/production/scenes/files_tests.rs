//! What the rail says of an export and of an import, the files that are
//! not on this computer named.

use openrecord_domain::source::SourceKind;

use super::building_tests::Rig;
use super::files::missing_files;
use super::menus::MenuKind;
use crate::locale::{choose, Language, LanguageChoice};
use crate::views::import_report::{self, ImportReportView};

#[test]
fn an_export_says_so_and_an_import_names_the_sources_whose_files_are_elsewhere() {
    let mut rig = Rig::open();
    let scene = rig.service.add_scene(Some("Game")).unwrap();
    rig.service.add_scene(Some("Talk")).unwrap();
    for (name, file) in [
        ("Logo", "C:/here/logo.png"),
        ("Frame", "C:/there/frame.png"),
        ("Badge", "C:/there/badge.png"),
    ] {
        let kind = SourceKind::Image {
            file: Some(file.into()),
        };
        rig.service.add_source(scene, kind, Some(name)).unwrap();
    }
    rig.frames(2);

    rig.run(MenuKind::SceneMore, "Export scenes…");
    rig.cx
        .simulate_new_path_selection(|_| Some("C:/shows/mine.json".into()));
    rig.frames(3);
    assert_eq!(rig.told().as_deref(), Some("Exported to mine.json."));
    assert_eq!(rig.notice(), None);

    rig.run(MenuKind::SceneMore, "Import scenes…");
    assert_eq!(rig.told(), None, "the next command clears it");
    rig.cx
        .simulate_path_prompt_response(|_| Some(vec!["C:/shows/mine.json".into()]));
    rig.frames(3);
    assert_eq!(rig.service.snapshot().scenes().len(), 4);
    assert_eq!(rig.told().as_deref(), Some("2 scenes imported."));
    let said = rig.notice().expect("the missing files are said");
    assert!(said.contains("Frame, Badge"), "{said}");
    assert!(!said.contains("Logo") && !said.contains("C:/"), "{said}");

    // A file that cannot be read says why, and nothing of a success.
    rig.run(MenuKind::SceneMore, "Import scenes…");
    rig.cx
        .simulate_path_prompt_response(|_| Some(vec!["C:/shows/other.json".into()]));
    rig.frames(3);
    assert_eq!(rig.told(), None);
    assert!(rig
        .notice()
        .is_some_and(|said| said.starts_with("Could not import scenes:")));
}

#[test]
fn scenes_of_another_program_bring_their_report() {
    let mut rig = Rig::open();
    rig.cx.update(|_, cx| ImportReportView::install(cx));
    rig.service.add_scene(Some("Game")).unwrap();
    rig.frames(2);
    for (path, told) in [("C:/shows/mine.json", false), ("C:/obs/mine.json", true)] {
        rig.run(MenuKind::SceneMore, "Export scenes…");
        rig.cx.simulate_new_path_selection(|_| Some(path.into()));
        rig.frames(3);
        rig.run(MenuKind::SceneMore, "Import scenes…");
        rig.cx
            .simulate_path_prompt_response(|_| Some(vec![path.into()]));
        rig.frames(3);
        let has = rig.cx.update(|_, cx| import_report::has_last(cx));
        assert_eq!(has, told, "{path}");
    }
}

#[test]
fn a_long_list_of_missing_files_is_cut_short_and_said_in_french() {
    let names: Vec<String> = (1..=6).map(|number| format!("Image {number}")).collect();
    assert_eq!(missing_files(&[]), None);
    let said = missing_files(&names).expect("a sentence");
    assert!(said.ends_with("Image 4 and 2 more."), "{said}");
    let app = gpui::TestAppContext::single();
    app.update(|cx| choose(LanguageChoice::Fixed(Language::French), cx));
    let said = missing_files(&names[..1]).expect("a sentence");
    // Leave the thread in English for whatever runs on it next.
    app.update(|cx| choose(LanguageChoice::Fixed(Language::English), cx));
    assert!(
        said.starts_with("Des fichiers ne sont pas sur cet ordinateur.")
            && said.ends_with("\u{a0}: Image 1."),
        "{said}"
    );
}
