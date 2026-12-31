//! The folder checks on real folders, in the temporary folder and with
//! the rights of the account that runs the tests. That account stands for
//! the administrators: it owns what is made and is the one trusted, since
//! only an administrator can give a folder to the administrators. The
//! folders above the test's own are the account's, so who may change them
//! is not judged ([`Temp::hold`]); with the real rule they are refused,
//! which one test checks. Nothing is installed, and nothing is written
//! outside the temporary folder.

use std::path::PathBuf;
use std::process::Command;

use openrecord_virtual_camera::windows::current_user_sid;

use super::*;
use crate::place::FOLDER;
use crate::step::PROGRAM;

/// A folder of the test `name`, removed with all it holds.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        // Where the tests run with administrator rights, what they make
        // would belong to the administrators, not to the account.
        assert!(own_as(&me()));
        let path = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("openrecord-place-{name}-{}", std::process::id()));
        // `canonicalize` gives the `\\?\` form.
        let path = PathBuf::from(path.to_str().unwrap().trim_start_matches("\\\\?\\"));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn at(&self, below: &str) -> String {
        format!("{}\\{below}", self.0.to_str().unwrap())
    }

    /// [`hold`], judging who may change a folder from this one down.
    fn hold(&self, path: &str, mode: Mode, trusted: Trusted<'_>) -> Result<Held, PlaceProblem> {
        let above = self.0.to_str().unwrap().split('\\').count() - 2;
        hold_below(path, mode, Some(trusted), above)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn me() -> String {
    current_user_sid().expect("the account that runs the tests")
}

fn junction(link: &str, to: &str) {
    let made = Command::new("cmd")
        .args(["/D", "/C", "mklink", "/J", link, to])
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
}

#[test]
fn a_folder_it_makes_is_locked_and_cannot_be_renamed_while_held() {
    let (temp, me) = (Temp::new("made"), me());
    let trusted = Trusted { owner: &me };
    let folder = temp.at(&format!("Apps\\{FOLDER}"));
    let held = temp.hold(&folder, Mode::Room, trusted).unwrap();
    assert_eq!(held.made, [temp.at("Apps"), folder.clone()]);

    // The disk kept the permissions asked for, on both.
    for made in &held.made {
        let access = Pin::to_read_access(made).unwrap().access().unwrap();
        assert_eq!(access, access::lock(trusted), "{made}");
    }
    // A file written in it takes them, and nothing else.
    let program = Path::new(&folder).join(PROGRAM);
    fs::write(&program, "one").unwrap();
    let access = Pin::to_read_access(program.to_str().unwrap())
        .unwrap()
        .access()
        .unwrap();
    assert_eq!(access.owner, me);
    let entries = access.entries.clone().unwrap();
    assert_eq!(entries.len(), 3);
    assert!(entries.iter().all(|entry| entry.flags == access::INHERITED));
    assert!(access::is_held(&access, What::File, trusted));
    assert!(is_sealed(Path::new(&folder), trusted));
    // With the real rule, the account's own files are not sealed.
    assert!(!is_sealed(Path::new(&folder), Trusted::ADMINISTRATORS));

    // Neither it nor a folder above can be given another name, so another
    // folder cannot take its place.
    assert!(fs::rename(&folder, temp.at("Apps\\Other")).is_err());
    assert!(fs::rename(temp.at("Apps"), temp.at("Other")).is_err());
    assert!(fs::remove_dir(&folder).is_err());
    // Files are still written and replaced in it.
    fs::rename(&program, Path::new(&folder).join("renamed.exe")).unwrap();
    fs::remove_file(Path::new(&folder).join("renamed.exe")).unwrap();

    held.release();
    assert!(
        !temp.0.join("Apps").exists(),
        "what was made and is empty goes"
    );
}

#[test]
fn nothing_is_left_of_a_folder_that_is_refused_on_the_way() {
    let (temp, me) = (Temp::new("undone"), me());
    let trusted = Trusted { owner: &me };
    fs::create_dir_all(temp.at("real")).unwrap();
    junction(&temp.at("a link"), &temp.at("real"));
    // A link in the path, after a folder that had to be made.
    for folder in [
        temp.at(&format!("a link\\{FOLDER}")),
        temp.at(&format!("a link\\below\\{FOLDER}")),
    ] {
        let refused = temp.hold(&folder, Mode::Room, trusted).unwrap_err();
        assert_eq!(refused, PlaceProblem::Link, "{folder}");
        assert_eq!(
            temp.hold(&folder, Mode::Look, trusted).unwrap_err(),
            PlaceProblem::Link
        );
        // Program Files' own rule refuses links too.
        assert_eq!(
            hold(&folder, Mode::Room, None).unwrap_err(),
            PlaceProblem::Link
        );
    }
    assert_eq!(fs::read_dir(temp.at("real")).unwrap().count(), 0);

    // The folder itself is a link to a folder with an installation.
    fs::create_dir_all(temp.at("elsewhere")).unwrap();
    for name in [UNINSTALLER, LIST] {
        fs::write(temp.0.join("elsewhere").join(name), "").unwrap();
    }
    fs::create_dir_all(temp.at("Apps")).unwrap();
    let folder = temp.at(&format!("Apps\\{FOLDER}"));
    junction(&folder, &temp.at("elsewhere"));
    for mode in [Mode::Look, Mode::Room, Mode::Installed] {
        assert_eq!(
            temp.hold(&folder, mode, trusted).unwrap_err(),
            PlaceProblem::Link
        );
        assert_eq!(hold(&folder, mode, None).unwrap_err(), PlaceProblem::Link);
    }
    // A file where a folder should be.
    fs::write(temp.at("file"), "").unwrap();
    let under_a_file = temp.at(&format!("file\\{FOLDER}"));
    assert!(temp.hold(&under_a_file, Mode::Room, trusted).is_err());
}

#[test]
fn a_name_that_is_not_the_real_one_is_refused() {
    let (temp, me) = (Temp::new("named"), me());
    let trusted = Trusted { owner: &me };
    fs::create_dir_all(temp.at("A long folder name")).unwrap();
    // The folder on the disk is not named exactly as the program's own.
    fs::create_dir_all(temp.at("case\\open record")).unwrap();
    let folder = temp.at(&format!("case\\{FOLDER}"));
    assert_eq!(
        temp.hold(&folder, Mode::Room, trusted).unwrap_err(),
        PlaceProblem::Link
    );
    // The case of the folders above does not count.
    let upper = temp.at(&format!("A LONG FOLDER NAME\\{FOLDER}"));
    temp.hold(&upper, Mode::Look, trusted).unwrap().release();

    // The short name of a folder, where this disk gives one.
    let short = Command::new("cmd")
        .args(["/D", "/C", "for %I in (.) do @echo %~sI"])
        .current_dir(temp.at("A long folder name"))
        .output()
        .unwrap();
    let short = String::from_utf8_lossy(&short.stdout).trim().to_owned();
    if short.is_empty() || place::is_one(&short, &temp.at("A long folder name")) {
        eprintln!("this disk gives no short names: not checked here");
        return;
    }
    assert!(Path::new(&short).is_dir(), "{short}");
    let through = format!("{short}\\{FOLDER}");
    for mode in [Mode::Look, Mode::Room] {
        assert_eq!(
            temp.hold(&through, mode, trusted).unwrap_err(),
            PlaceProblem::Link,
            "{through}"
        );
    }
    assert!(!temp.0.join("A long folder name").join(FOLDER).exists());
}

#[test]
fn a_folder_that_is_there_holds_nothing_or_an_installation() {
    let (temp, me) = (Temp::new("taken"), me());
    let trusted = Trusted { owner: &me };
    let folder = temp.at(FOLDER);
    assert_eq!(
        temp.hold(&folder, Mode::Installed, trusted).unwrap_err(),
        PlaceProblem::Taken,
        "nothing is installed where there is no folder"
    );
    assert!(!Path::new(&folder).exists());
    temp.hold(&folder, Mode::Look, trusted).unwrap().release();
    assert!(!Path::new(&folder).exists(), "looking makes nothing");

    // Empty: taken to install in, and it stays.
    fs::create_dir(&folder).unwrap();
    temp.hold(&folder, Mode::Room, trusted).unwrap().release();
    assert!(Path::new(&folder).is_dir(), "it did not make it");
    assert_eq!(
        temp.hold(&folder, Mode::Installed, trusted).unwrap_err(),
        PlaceProblem::Taken
    );

    // Something of the person's.
    fs::write(Path::new(&folder).join("thesis.docx"), "years").unwrap();
    for mode in [Mode::Look, Mode::Room, Mode::Installed] {
        assert_eq!(
            temp.hold(&folder, mode, trusted).unwrap_err(),
            PlaceProblem::Taken
        );
    }
    // The uninstaller alone is not an installation; with its list it is.
    fs::write(Path::new(&folder).join(UNINSTALLER), "").unwrap();
    assert_eq!(
        temp.hold(&folder, Mode::Room, trusted).unwrap_err(),
        PlaceProblem::Taken
    );
    fs::write(Path::new(&folder).join(LIST), "").unwrap();
    for mode in [Mode::Look, Mode::Room, Mode::Installed] {
        temp.hold(&folder, mode, trusted).unwrap().release();
    }
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 3);
}

#[test]
fn with_the_real_rule_a_folder_of_an_account_is_refused() {
    let temp = Temp::new("open");
    let admins = Some(Trusted::ADMINISTRATORS);
    // The temporary folder is the account's: it could rename it.
    for mode in [Mode::Look, Mode::Room] {
        let folder = temp.at(&format!("Apps\\{FOLDER}"));
        assert_eq!(hold(&folder, mode, admins).unwrap_err(), PlaceProblem::Open);
    }
    assert_eq!(
        fs::read_dir(&temp.0).unwrap().count(),
        0,
        "nothing was made"
    );
    // Even with an installation in it, as a program of the account could
    // have written one.
    let folder = temp.at(FOLDER);
    fs::create_dir(&folder).unwrap();
    for name in [UNINSTALLER, LIST] {
        fs::write(Path::new(&folder).join(name), "").unwrap();
    }
    for mode in [Mode::Look, Mode::Room, Mode::Installed] {
        assert_eq!(hold(&folder, mode, admins).unwrap_err(), PlaceProblem::Open);
    }
    // And it is in the folder of the accounts, which is refused by name.
    assert_eq!(
        place::reserved(&folder, &reserved()),
        Err(PlaceProblem::Protected)
    );
}

#[test]
fn program_files_passes_the_real_rule_without_a_change() {
    let Some(default) = crate::windows::install_dir() else {
        panic!("no Program Files");
    };
    let default = default.to_str().unwrap();
    // Reads only: the top of the disk and Program Files are held by
    // administrators, and so is an installation that is there.
    assert_eq!(
        hold(default, Mode::Look, Some(Trusted::ADMINISTRATORS)).map(Held::release),
        Ok(())
    );
    assert_eq!(hold(default, Mode::Look, None).map(Held::release), Ok(()));
    assert_eq!(place::check(default), Ok(()));
    assert_eq!(place::reserved(default, &reserved()), Ok(()));
    // A sibling of Program Files' folder is checked the same way.
    let sibling = default.replace(FOLDER, &format!("Not there\\{FOLDER}"));
    assert_eq!(
        hold(&sibling, Mode::Look, Some(Trusted::ADMINISTRATORS)).map(Held::release),
        Ok(())
    );
}

#[test]
fn what_is_made_belongs_to_who_the_process_says() {
    // The account's own, which Windows always takes; the administrators
    // are taken only from a process with their rights, which no test has.
    assert!(own_as(&me()));
    assert!(!own_as("not a SID"));
    let temp = Temp::new("owner");
    let made = temp.at("made");
    fs::create_dir(&made).unwrap();
    let access = Pin::folder(&made).unwrap().access().unwrap();
    assert_eq!(access.owner, me());
}

#[test]
fn the_disk_is_read_for_its_room_and_its_kind() {
    let temp = Temp::new("disk");
    let folder = temp.at(FOLDER);
    assert!(free_bytes(&folder).is_some_and(|free| free > 0));
    assert_eq!(free_bytes("\\\\server\\share\\x"), None);
    assert_eq!(free_bytes(""), None);
    assert!(is_fixed(&folder[..3]));
    let top = Pin::folder(&folder[..3]).unwrap();
    assert_eq!(
        top.file_system(),
        "NTFS",
        "the tests need a disk with permissions"
    );
    let folders = reserved();
    assert!(folders.windows.is_some_and(|dir| Path::new(&dir).is_dir()));
    assert!(folders.accounts.is_some_and(|dir| Path::new(&dir).is_dir()));
    // A letter no disk has.
    let free = ('D'..='Z')
        .map(|letter| format!("{letter}:\\"))
        .find(|disk| !Path::new(disk).exists());
    if let Some(disk) = free {
        let nowhere = format!("{disk}{FOLDER}");
        assert_eq!(
            hold(&nowhere, Mode::Room, Some(Trusted::ADMINISTRATORS)).unwrap_err(),
            PlaceProblem::Disk
        );
    }
}
