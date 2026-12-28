//! What only the files bring: a crash, and who may open them.

use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};

use super::*;

const LONG: Duration = Duration::from_secs(120);
const PATIENT: Waits = Waits {
    answer: LONG,
    ending: LONG,
    starting: LONG,
};
/// Tells the test below to be the instance that crashes.
const CRASHES: &str = "OPENRECORD_TEST_INSTANCE_THAT_CRASHES";

fn name(what: &str) -> String {
    format!("OpenRecord.test.{}.{what}", std::process::id())
}

/// Not a test by itself: the process
/// `an_instance_that_was_killed_leaves_its_name` starts and kills.
#[test]
fn instance_that_crashes() {
    let Ok(name) = std::env::var(CRASHES) else {
        return;
    };
    let Claim::Ours(_instance) = claim(&name, false, PATIENT) else {
        panic!("an instance runs already");
    };
    println!("\nclaimed");
    std::thread::sleep(LONG);
}

#[test]
fn an_instance_that_was_killed_leaves_its_name() {
    let name = name("killed");
    let mut crashing = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "single_instance::unix::tests::instance_that_crashes",
            "--nocapture",
        ])
        .env(CRASHES, &name)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let said = BufReader::new(crashing.stdout.take().unwrap());
    assert!(said
        .lines()
        .map_while(Result::ok)
        .any(|line| line == "claimed"));
    // It runs, and answers while its window opens.
    assert!(matches!(claim(&name, false, PATIENT), Claim::HandedOver));

    crashing.kill().unwrap();
    crashing.wait().unwrap();
    let names = Names::new(&Folder::open().unwrap(), &name, 0);
    assert!(names.lock.exists() && names.socket.exists(), "left behind");
    let Claim::Ours(next) = claim(&name, false, PATIENT) else {
        panic!("handed over to a process that is gone");
    };
    // The next one is found under the same name.
    assert!(matches!(claim(&name, false, PATIENT), Claim::HandedOver));
    drop(next);
    assert!(!names.lock.exists() && !names.socket.exists(), "tidied up");
}

#[test]
fn a_start_that_was_asking_as_the_window_closed_waits_and_goes_on() {
    let name = name("closing");
    let Claim::Ours(first) = claim(&name, false, PATIENT) else {
        panic!("an instance runs already");
    };
    let mut queue = first.second_starts().take().unwrap();
    let next = std::thread::spawn({
        let name = name.clone();
        move || matches!(claim(&name, false, PATIENT), Claim::Ours(_))
    });
    let start = futures::executor::block_on(queue.next()).unwrap();
    first.ending();
    // Too late: the window is gone.
    start.answer();
    std::thread::sleep(Duration::from_millis(200));
    assert!(!next.is_finished(), "it waits for the end");
    drop(first);
    assert!(next.join().unwrap());
}

#[test]
fn more_starts_than_the_window_holds_are_all_answered() {
    let name = name("many");
    let Claim::Ours(first) = claim(&name, false, PATIENT) else {
        panic!("an instance runs already");
    };
    let mut queue = first.second_starts().take().unwrap();
    let starts: Vec<_> = (0..12)
        .map(|_| {
            let name = name.clone();
            std::thread::spawn(move || matches!(claim(&name, false, PATIENT), Claim::HandedOver))
        })
        .collect();
    std::thread::sleep(Duration::from_millis(300));
    for _ in 0..12 {
        futures::executor::block_on(queue.next()).unwrap().answer();
    }
    assert!(starts.into_iter().all(|start| start.join().unwrap()));
}

/// macOS refuses a time limit on a connection the other end has closed: an
/// answer given just before is read all the same, and a close without one is
/// not an instance that hangs, which a start would go on beside.
#[test]
fn an_instance_that_closes_at_once_is_heard() {
    let names = Names::new(&Folder::open().unwrap(), &name("closes"), 0);
    let listener = UnixListener::bind(&names.socket).unwrap();
    let rounds = 200;
    let instance = std::thread::spawn(move || {
        for round in 0..rounds {
            let (mut stream, _) = listener.accept().unwrap();
            stream.read_exact(&mut [0]).unwrap();
            if round % 2 == 0 {
                stream.write_all(&[SHOWN]).unwrap();
            }
        }
    });
    for round in 0..rounds {
        let answer = names.ask(false, PATIENT, &mut None);
        if round % 2 == 0 {
            assert!(matches!(answer, Answer::Shown), "round {round}");
        } else {
            assert!(matches!(answer, Answer::Gone), "round {round}");
        }
    }
    instance.join().unwrap();
    remove(&names.socket);
}

#[test]
fn a_stranger_that_connects_is_not_a_start() {
    let name = name("stranger");
    let Claim::Ours(first) = claim(&name, false, PATIENT) else {
        panic!("an instance runs already");
    };
    let mut queue = first.second_starts().take().unwrap();
    let socket = Names::new(&Folder::open().unwrap(), &name, 0).socket;
    drop(UnixStream::connect(&socket).unwrap());
    UnixStream::connect(&socket)
        .unwrap()
        .write_all(b"?")
        .unwrap();
    let start =
        std::thread::spawn(move || matches!(claim(&name, true, PATIENT), Claim::HandedOver));
    let heard = futures::executor::block_on(queue.next()).unwrap();
    assert!(heard.asked_for_safe_mode(), "the start, not the others");
    heard.answer();
    assert!(start.join().unwrap());
}

#[test]
fn the_folder_is_closed_to_others_and_never_a_link() {
    let base = std::env::temp_dir().join(name("folder"));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;

    let run = base.join("made").join("run");
    assert!(Folder::at(run.clone()).is_ok());
    assert_eq!(mode(&run), 0o700);
    std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(Folder::at(run.clone()).is_ok());
    assert_eq!(mode(&run), 0o700, "closed again");

    let link = base.join("link");
    std::os::unix::fs::symlink(&run, &link).unwrap();
    assert!(Folder::at(link).is_err());
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn the_socket_path_fits_what_the_system_takes() {
    let folder = Folder::at(std::env::temp_dir().join(name("length"))).unwrap();
    let names = Names::new(&folder, "BuuDevOff.OpenRecord.0123456789abcdef", 3);
    let file = names.socket.file_name().unwrap();
    // `/Users/<name>/Library/Application Support/OpenRecord/run/` leaves a
    // name of 29 characters within the 103 bytes macOS takes.
    let folder = "/Users//Library/Application Support/OpenRecord/run/".len();
    assert!(folder + 29 + file.len() <= 103, "{}", file.len());
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join(name("length")));
}
