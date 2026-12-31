//! The step and the folder it installs in (ADR-0469), over the computer in
//! memory of the tests of `step`.

use super::*;

/// What `folder` holds, by name.
fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder).map_or_default(|inside| {
        inside
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    });
    names.sort();
    names
}

/// An installation of version one in `folder`, with the camera and the
/// desktop shortcut.
fn installed(pc: &mut Pc, folder: &Folder) {
    let one = version("one");
    let first = asking(&one, "1.0.0", Choice::On, Choice::On);
    assert_eq!(install(pc, &folder.0, &first), Outcome::Done);
    assert!(pc.held.is_empty(), "nothing is held once it ended");
}

#[test]
fn a_chosen_folder_is_held_installed_in_and_remembered() {
    let (default, chosen) = (Folder::new("default"), Folder::new("chosen"));
    let mut pc = Pc::default();
    let files = version("one");
    let asked = Install {
        place: Some(&chosen.0),
        ..asking(&files, "1.0.0", Choice::On, Choice::On)
    };
    assert_eq!(install(&mut pc, &default.0, &asked), Outcome::Done);
    assert_eq!(chosen.program().as_deref(), Some("one"));
    assert!(!default.0.exists(), "nothing in Program Files");
    assert_eq!(pc.registered.as_deref(), Some(chosen.0.as_path()));
    assert_eq!(pc.path, std::slice::from_ref(&chosen.0));
    assert_eq!(pc.held, [] as [PathBuf; 0]);

    // An update names no folder: it stays where the list says.
    let two = version("two");
    let update = asking(&two, "2.0.0", Choice::Keep, Choice::Keep);
    assert_eq!(install(&mut pc, &default.0, &update), Outcome::Done);
    assert_eq!(chosen.program().as_deref(), Some("two"));
    assert!(!default.0.exists());
    assert_eq!(pc.registered.as_deref(), Some(chosen.0.as_path()));

    // And so does the removal.
    assert_eq!(uninstall(&mut pc, &default.0), Outcome::Done);
    assert!(!chosen.0.exists() && pc.registered.is_none() && pc.path.is_empty());
}

#[test]
fn a_refused_folder_changes_nothing() {
    for problem in PlaceProblem::ALL {
        let (default, chosen) = (Folder::new("kept"), Folder::new("refused"));
        let mut pc = Pc::default();
        installed(&mut pc, &default);
        pc.refused.push((chosen.0.clone(), problem));
        let two = version("two");
        let asked = Install {
            place: Some(&chosen.0),
            ..asking(&two, "2.0.0", Choice::Keep, Choice::Keep)
        };
        let outcome = install(&mut pc, &default.0, &asked);
        assert_eq!(outcome, Outcome::Place(problem));
        assert_ne!(outcome.exit_code(), 0);
        assert_eq!(default.program().as_deref(), Some("one"));
        assert!(!chosen.0.exists());
        assert_eq!(pc.listed.as_ref().unwrap().version, "1.0.0");
        assert_eq!(pc.registered.as_deref(), Some(default.0.as_path()));
        assert_eq!(pc.held, [] as [PathBuf; 0]);
    }
}

#[test]
fn another_folder_moves_the_installation_whole() {
    let (old, new) = (Folder::new("from"), Folder::new("to"));
    let mut pc = Pc::default();
    installed(&mut pc, &old);
    // Something of the person's in the old folder stays.
    fs::write(old.0.join("notes.txt"), "mine").unwrap();
    let two = version("two");
    let asked = Install {
        place: Some(&new.0),
        ..asking(&two, "2.0.0", Choice::Keep, Choice::Keep)
    };
    assert_eq!(install(&mut pc, &old.0, &asked), Outcome::Done);
    assert_eq!(new.program().as_deref(), Some("two"));
    assert_eq!(
        names(&old.0),
        ["notes.txt"],
        "only what the list named went"
    );
    assert_eq!(pc.registered.as_deref(), Some(new.0.as_path()));
    assert_eq!(pc.listed.as_ref().unwrap().version, "2.0.0");
    assert_eq!(pc.path, std::slice::from_ref(&new.0));
    assert!(pc.has_camera() && pc.has_shortcut(Place::Desktop));
    assert_eq!(pc.held, [] as [PathBuf; 0]);

    // Back to the folder it had: the one left empty goes.
    fs::remove_file(old.0.join("notes.txt")).unwrap();
    let three = version("three");
    let back = Install {
        place: Some(&old.0),
        ..asking(&three, "3.0.0", Choice::Keep, Choice::Keep)
    };
    assert_eq!(install(&mut pc, &old.0, &back), Outcome::Done);
    assert_eq!(old.program().as_deref(), Some("three"));
    assert!(!new.0.exists());
    assert_eq!(pc.path, std::slice::from_ref(&old.0));
}

#[test]
fn the_folder_it_is_in_already_is_no_move() {
    let folder = Folder::new("same");
    let mut pc = Pc::default();
    installed(&mut pc, &folder);
    let two = version("two");
    let upper = PathBuf::from(folder.0.to_string_lossy().to_uppercase());
    let asked = Install {
        place: Some(&upper),
        ..asking(&two, "2.0.0", Choice::Keep, Choice::Keep)
    };
    assert_eq!(
        install(&mut pc, &Folder::new("unused").0, &asked),
        Outcome::Done
    );
    assert_eq!(folder.program().as_deref(), Some("two"));
    assert_eq!(pc.path.len(), 1);
}

/// A name, what breaks the computer given the old folder, and what the
/// step then answers.
type Failing = (&'static str, fn(&mut Pc, &Path), Outcome);

#[test]
fn a_move_that_fails_leaves_the_old_installation_and_no_new_folder() {
    let two = version("two");
    let fails: [Failing; 3] = [
        ("list", |pc, _| pc.registry_fails = true, Outcome::Failed),
        (
            "open",
            |pc, old| pc.open.push(old.join(PROGRAM)),
            Outcome::Running,
        ),
        (
            "unsealed",
            |pc, _| pc.unsealed = true,
            Outcome::Place(PlaceProblem::FileSystem),
        ),
    ];
    for (name, breaks, outcome) in fails {
        let (old, new) = (Folder::new(name), Folder::new(&format!("{name}-new")));
        let mut pc = Pc::default();
        installed(&mut pc, &old);
        breaks(&mut pc, &old.0);
        let asked = Install {
            place: Some(&new.0),
            ..asking(&two, "2.0.0", Choice::Keep, Choice::Keep)
        };
        assert_eq!(install(&mut pc, &old.0, &asked), outcome, "{name}");
        assert_eq!(old.program().as_deref(), Some("one"), "{name}");
        assert!(!new.0.exists(), "{name}: {:?}", names(&new.0));
        assert_eq!(pc.registered.as_deref(), Some(old.0.as_path()), "{name}");
        assert_eq!(pc.path, std::slice::from_ref(&old.0), "{name}");
        assert_eq!(pc.held, [] as [PathBuf; 0], "{name}");
    }
}

#[test]
fn a_listed_folder_that_is_no_longer_ours_is_not_trusted() {
    let (default, listed) = (Folder::new("program-files"), Folder::new("swapped"));
    let mut pc = Pc::default();
    installed(&mut pc, &listed);
    // Another folder took its name: accounts can change it.
    pc.refused.push((listed.0.clone(), PlaceProblem::Open));
    let two = version("two");
    let update = asking(&two, "2.0.0", Choice::Keep, Choice::Keep);
    assert_eq!(install(&mut pc, &default.0, &update), Outcome::Done);
    assert_eq!(default.program().as_deref(), Some("two"));
    assert_eq!(listed.program().as_deref(), Some("one"), "left as it is");
    assert_eq!(pc.registered.as_deref(), Some(default.0.as_path()));
    // No command is looked for in it any more.
    assert_eq!(pc.path, std::slice::from_ref(&default.0));

    // Nor is anything removed from it.
    pc.registered = Some(listed.0.clone());
    pc.path.push(listed.0.clone());
    assert_eq!(uninstall(&mut pc, &default.0), Outcome::Done);
    assert!(!default.0.exists());
    assert_eq!(listed.program().as_deref(), Some("one"));
    assert_eq!(pc.path, [] as [PathBuf; 0]);
}

#[test]
fn a_removal_that_would_remove_no_file_says_why_and_can_be_started_again() {
    let (default, listed) = (Folder::new("no-program-files"), Folder::new("opened"));
    let mut pc = Pc {
        program_files: Some(default.0.clone()),
        ..Pc::default()
    };
    installed(&mut pc, &listed);
    // Accounts can change it now, and nothing is in Program Files.
    pc.refused.push((listed.0.clone(), PlaceProblem::Open));
    assert_eq!(
        uninstall(&mut pc, &default.0),
        Outcome::Place(PlaceProblem::Open)
    );
    assert_eq!(listed.program().as_deref(), Some("one"));
    assert_eq!(pc.registered.as_deref(), Some(listed.0.as_path()));
    assert!(pc.listed.is_some(), "still in Windows' list of programs");
    assert_eq!(pc.shortcuts.len(), 2);
    assert_eq!(pc.held, [] as [PathBuf; 0]);

    // The same answer when Program Files is refused as well.
    pc.refused.push((default.0.clone(), PlaceProblem::Link));
    assert_eq!(
        uninstall(&mut pc, &default.0),
        Outcome::Place(PlaceProblem::Open)
    );
    assert!(pc.listed.is_some() && pc.held.is_empty());

    // Once only administrators can change it again, it is removed.
    pc.refused.clear();
    assert_eq!(uninstall(&mut pc, &default.0), Outcome::Done);
    assert!(!listed.0.exists() && pc.listed.is_none() && pc.shortcuts.is_empty());
}

#[test]
fn a_folder_that_holds_something_else_is_not_installed_in() {
    let (default, taken) = (Folder::new("free"), Folder::new("taken"));
    fs::create_dir_all(&taken.0).unwrap();
    fs::write(taken.0.join("thesis.docx"), "years of work").unwrap();
    let mut pc = Pc::default();
    let files = version("one");
    let asked = Install {
        place: Some(&taken.0),
        ..asking(&files, "1.0.0", Choice::On, Choice::On)
    };
    assert_eq!(
        install(&mut pc, &default.0, &asked),
        Outcome::Place(PlaceProblem::Taken)
    );
    assert_eq!(names(&taken.0), ["thesis.docx"]);
    assert!(pc.listed.is_none() && pc.shortcuts.is_empty() && pc.path.is_empty());
}
