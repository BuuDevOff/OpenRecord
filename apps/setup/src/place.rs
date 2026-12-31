//! Where the program is installed, as a text (ADR-0469).
//!
//! The window completes what a person wrote ([`completed`]). The step with
//! administrator rights trusts none of it: it reads the folder from its
//! command line ([`decode`]) and takes it only when it is written exactly
//! as Windows keeps it ([`check`]), away from Windows' own folders
//! ([`reserved`]). What the disk then says of the folder is checked by
//! `windows_place`, on the folder held open.

pub use openrecord_application::ports::program_setup::PlaceProblem;

/// The program's own folder: the last name of every installation folder.
/// The published versions install in `Program Files\Open Record`.
pub const FOLDER: &str = "Open Record";

/// The longest folder taken, in UTF-16 units: with the longest file name
/// of an installation after it, a path stays under the 260 of Windows.
pub const LONGEST: usize = 150;

/// What starts the folder on the step's command line.
const WORD: &str = "in=";

/// Names Windows gives to devices, in any folder and with any extension.
const DEVICES: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];

/// Folders at the top of a disk that are Windows' own.
const SYSTEM_NAMES: [&str; 2] = ["$Recycle.Bin", "System Volume Information"];

/// The folder the program goes in when a person wrote `typed`: quotes and
/// the spaces around go, `/` is read as `\`, and the program's own folder
/// is added unless it is the last name already. `D:\Apps` gives
/// `D:\Apps\Open Record`. Nothing else is repaired: [`check`] refuses it.
#[must_use]
pub fn completed(typed: &str) -> String {
    let plain = typed.trim().trim_matches('"').trim().replace('/', "\\");
    let above = plain.trim_end_matches('\\');
    match above.rsplit_once('\\') {
        Some((before, last)) if last.eq_ignore_ascii_case(FOLDER) => {
            format!("{before}\\{FOLDER}")
        }
        _ => format!("{above}\\{FOLDER}"),
    }
}

/// Whether `name` is a device of Windows: `NUL`, `COM1`, `LPT9.txt`.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    let upper = stem.to_uppercase();
    let numbered = ["COM", "LPT"].iter().any(|port| {
        upper.strip_prefix(port).is_some_and(|digit| {
            let mut digits = digit.chars();
            matches!(
                (digits.next(), digits.next()),
                (Some('0'..='9' | '¹' | '²' | '³'), None)
            )
        })
    });
    numbered || DEVICES.contains(&upper.as_str())
}

/// Whether Windows keeps `name` as the name of a folder, exactly as it is
/// written: no character it refuses or reads as something else (`:` is
/// another stream of the file), no dot or space it drops at the end.
fn is_kept_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(' ')
        && !name.ends_with([' ', '.'])
        && !name
            .chars()
            .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
        && !is_device(name)
}

/// Check that `path` is a whole path on a lettered disk, written exactly as
/// Windows keeps it, and ends with the program's own folder: `D:\Apps\Open
/// Record`. Refused: a path of the network, `\\?\` and device paths, a
/// path from the current folder (`C:foo`, `foo`), a `\` at the end or two
/// in a row, `.` and `..`.
///
/// # Errors
///
/// Why it is refused.
pub fn check(path: &str) -> Result<(), PlaceProblem> {
    if path.encode_utf16().count() > LONGEST {
        return Err(PlaceProblem::TooLong);
    }
    let mut start = path.chars();
    let lettered = start.next().is_some_and(|c| c.is_ascii_alphabetic())
        && start.next() == Some(':')
        && start.next() == Some('\\');
    if !lettered {
        return Err(PlaceProblem::Written);
    }
    let names: Vec<&str> = start.as_str().split('\\').collect();
    if !names.iter().all(|name| is_kept_name(name)) || names.last() != Some(&FOLDER) {
        return Err(PlaceProblem::Written);
    }
    Ok(())
}

/// Whether `path` is `folder` or in it, whatever the case.
fn is_within(path: &str, folder: &str) -> bool {
    let (path, folder) = (path.to_lowercase(), folder.to_lowercase());
    let folder = folder.trim_end_matches('\\');
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
}

/// The folders of Windows nothing is installed in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reserved {
    /// Windows' own folder, `C:\Windows`.
    pub windows: Option<String>,
    /// The folder of every account's own folders, `C:\Users`: the
    /// desktop, the documents, the downloads, the pictures, the music, the
    /// videos, the application data and the public folders are all in it.
    pub accounts: Option<String>,
}

/// Refuse a checked `path` in one of the folders of Windows where a
/// program for every account makes no sense: Windows' own folder, the
/// folder of the accounts, the recycle bin and the volume's information.
///
/// # Errors
///
/// [`PlaceProblem::Protected`].
pub fn reserved(path: &str, reserved: &Reserved) -> Result<(), PlaceProblem> {
    let inside = [&reserved.windows, &reserved.accounts]
        .into_iter()
        .flatten()
        .any(|folder| is_within(path, folder));
    let system_name = path.split('\\').nth(1).is_some_and(|top| {
        SYSTEM_NAMES
            .iter()
            .any(|name| top.eq_ignore_ascii_case(name))
    });
    if inside || system_name {
        Err(PlaceProblem::Protected)
    } else {
        Ok(())
    }
}

/// Whether `real`, the name Windows gives for the folder held open, is the
/// folder that was asked for. It is not when a name of `asked` was a short
/// name (`PROGRA~1`), a substituted drive or a link, or when the folder on
/// the disk is not named exactly as the program's own. The case of the
/// folders above does not count.
#[must_use]
pub fn is_same(asked: &str, real: &str) -> bool {
    asked.to_lowercase() == real.to_lowercase()
        && real.rsplit('\\').next().is_some_and(|last| last == FOLDER)
}

/// Whether two checked folders are one, whatever the case.
#[must_use]
pub fn is_one(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

/// `path` as one word of the step's command line: no space and no quote,
/// so that it is never split or joined on its way through Windows.
#[must_use]
pub fn encode(path: &str) -> String {
    path.bytes()
        .fold(WORD.to_owned(), |word, byte| format!("{word}{byte:02x}"))
}

/// The folder a word of the step's command line names, checked. `None` for
/// anything [`encode`] would not write for a folder [`check`] takes.
#[must_use]
pub fn decode(word: &str) -> Option<String> {
    let hex = word.strip_prefix(WORD)?;
    if hex.len() % 2 != 0 || hex.len() > LONGEST * 6 || !hex.is_ascii() {
        return None;
    }
    let bytes = (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).ok())
        .collect::<Option<Vec<u8>>>()?;
    let path = String::from_utf8(bytes).ok()?;
    (encode(&path) == word && check(&path).is_ok()).then_some(path)
}

/// The folder Windows' list of programs names, when it is written as an
/// installation folder: published versions write it with a `\` after it.
#[must_use]
pub fn listed(location: &str) -> Option<String> {
    let path = location.strip_suffix('\\').unwrap_or(location);
    check(path).is_ok().then(|| path.to_owned())
}

/// Whether what `QueryDosDevice` answers for a drive letter is a
/// substituted drive (`subst`): a name for a folder, not a disk.
#[must_use]
pub fn is_substituted(device: &str) -> bool {
    device.starts_with("\\??\\")
}

/// Whether a file system keeps who may change each file.
#[must_use]
pub fn keeps_permissions(file_system: &str) -> bool {
    file_system == "NTFS"
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: [&str; 8] = [
        "C:\\Program Files\\Open Record",
        "D:\\Open Record",
        "d:\\apps\\Open Record",
        "D:\\Jeux vidéo\\Enregistrement\\Open Record",
        "E:\\録画\\Open Record",
        "D:\\a.b\\c-d_e (1)\\Open Record",
        "Z:\\~tmp\\PROGRA~1\\Open Record",
        "D:\\😀\\Open Record",
    ];

    #[test]
    fn whole_paths_on_a_lettered_disk_are_taken() {
        for path in GOOD {
            assert_eq!(check(path), Ok(()), "{path}");
        }
        let longest = format!("D:\\{}\\{FOLDER}", "a".repeat(LONGEST - 4 - FOLDER.len()));
        assert_eq!(longest.encode_utf16().count(), LONGEST);
        assert_eq!(check(&longest), Ok(()));
    }

    #[test]
    fn anything_else_is_refused() {
        let written = [
            // Not the program's own folder at the end, or not exactly.
            "D:\\Apps",
            "D:\\Apps\\open record",
            "D:\\Apps\\OpenRecord",
            "D:\\Open Record\\",
            "D:\\Open Record\\bin",
            // The network, and the forms that skip Windows' reading of a path.
            "\\\\server\\share\\Open Record",
            "\\\\?\\C:\\Apps\\Open Record",
            "\\\\?\\UNC\\server\\share\\Open Record",
            "\\\\.\\C:\\Open Record",
            "\\\\.\\PhysicalDrive0\\Open Record",
            "\\??\\C:\\Open Record",
            "\\Device\\HarddiskVolume1\\Open Record",
            "\\\\?\\Volume{4c1b02c1-d990-11dc-99ae-806e6f6e6963}\\Open Record",
            // From the current folder or the current disk.
            "C:Open Record",
            "C:foo\\Open Record",
            "Open Record",
            "foo\\Open Record",
            "\\Open Record",
            ".\\Open Record",
            "",
            "C:",
            "C:\\",
            "1:\\Open Record",
            "CD:\\Open Record",
            // Names Windows would read another way.
            "C:/Apps/Open Record",
            "C:\\Apps/Open Record",
            "C:\\\\Open Record",
            "C:\\Apps\\\\Open Record",
            "C:\\Apps\\.\\Open Record",
            "C:\\Apps\\..\\Open Record",
            "C:\\Apps.\\Open Record",
            "C:\\Apps \\Open Record",
            "C:\\ Apps\\Open Record",
            "C:\\Apps\\Open Record.",
            "C:\\Apps\\Open Record ",
            "C:\\Apps\\Open Record::$DATA",
            "C:\\Apps:stream\\Open Record",
            "C:\\Apps\\Open Record:evil",
            "C:\\NUL\\Open Record",
            "C:\\con\\Open Record",
            "C:\\Aux.txt\\Open Record",
            "C:\\COM1\\Open Record",
            "C:\\lpt9.old\\Open Record",
            "C:\\COM²\\Open Record",
            "C:\\CONIN$\\Open Record",
            "C:\\a<b\\Open Record",
            "C:\\a>b\\Open Record",
            "C:\\a|b\\Open Record",
            "C:\\a?b\\Open Record",
            "C:\\a*b\\Open Record",
            "C:\\a\"b\\Open Record",
            "C:\\a\tb\\Open Record",
            "C:\\a\u{0}b\\Open Record",
            "C:\\a\u{7f}b\\Open Record",
            "C:\\Apps\\Open Record\n",
        ];
        for path in written {
            assert_eq!(check(path), Err(PlaceProblem::Written), "{path:?}");
        }
        let long = format!("D:\\{}\\{FOLDER}", "a".repeat(LONGEST));
        assert_eq!(check(&long), Err(PlaceProblem::TooLong));
        let very_long = format!("D:\\{}\\{FOLDER}", "long\\".repeat(8000));
        assert_eq!(check(&very_long), Err(PlaceProblem::TooLong));
    }

    #[test]
    fn devices_are_known_and_names_like_them_are_not() {
        for name in ["COM10", "COMA", "CONSOLE", "NULL", "LPT", "AUXILIARY"] {
            assert!(!is_device(name), "{name}");
            assert_eq!(check(&format!("C:\\{name}\\{FOLDER}")), Ok(()));
        }
    }

    #[test]
    fn what_a_person_writes_always_ends_with_the_programs_folder() {
        for (typed, folder) in [
            ("D:\\Apps", "D:\\Apps\\Open Record"),
            ("D:\\Apps\\", "D:\\Apps\\Open Record"),
            ("D:\\", "D:\\Open Record"),
            ("D:", "D:\\Open Record"),
            ("  \"D:\\My apps\\\"  ", "D:\\My apps\\Open Record"),
            ("D:/Apps/sub", "D:\\Apps\\sub\\Open Record"),
            ("D:\\Apps\\Open Record", "D:\\Apps\\Open Record"),
            ("D:\\Apps\\open record\\", "D:\\Apps\\Open Record"),
            ("D:\\Apps\\OpenRecord", "D:\\Apps\\OpenRecord\\Open Record"),
        ] {
            assert_eq!(completed(typed), folder, "{typed}");
            assert_eq!(check(&completed(typed)), Ok(()), "{typed}");
        }
        // Completed, never repaired.
        for typed in [
            "",
            "Apps",
            "C:foo",
            "\\\\server\\share",
            "D:\\a\\..\\b",
            "D:\\NUL",
        ] {
            assert_eq!(
                check(&completed(typed)),
                Err(PlaceProblem::Written),
                "{typed}"
            );
        }
    }

    #[test]
    fn the_folders_of_windows_are_refused() {
        let folders = Reserved {
            windows: Some("C:\\WINDOWS".into()),
            accounts: Some("C:\\Users\\".into()),
        };
        for path in [
            "C:\\Windows\\Open Record",
            "c:\\windows\\System32\\Open Record",
            "C:\\Users\\Open Record",
            "C:\\Users\\Ana\\Desktop\\Open Record",
            "C:\\Users\\Ana\\AppData\\Local\\Programs\\Open Record",
            "C:\\Users\\Public\\Documents\\Open Record",
            "D:\\$RECYCLE.BIN\\Open Record",
            "D:\\System Volume Information\\x\\Open Record",
        ] {
            assert_eq!(
                reserved(path, &folders),
                Err(PlaceProblem::Protected),
                "{path}"
            );
        }
        for path in [
            "C:\\Program Files\\Open Record",
            "C:\\Windows.old\\Open Record",
            "C:\\Users2\\Open Record",
            "D:\\Windows\\Open Record",
            "D:\\Apps\\$Recycle.Bin\\Open Record",
        ] {
            assert_eq!(reserved(path, &folders), Ok(()), "{path}");
        }
    }

    #[test]
    fn the_real_name_of_the_folder_must_be_the_one_asked() {
        let asked = "C:\\Program Files\\Open Record";
        assert!(is_same(asked, asked));
        assert!(is_same("c:\\program files\\Open Record", asked));
        for real in [
            // A short name, a substituted drive, a link to another folder.
            "C:\\Other\\Open Record",
            "D:\\Program Files\\Open Record",
            "C:\\Program Files\\open record",
            "C:\\Program Files\\Open Record\\",
            "UNC\\server\\share\\Open Record",
        ] {
            assert!(!is_same(asked, real), "{real}");
        }
        assert!(!is_same("C:\\PROGRA~1\\Open Record", asked));
        assert!(!is_same("X:\\Open Record", "C:\\Somewhere\\Open Record"));
        assert!(is_one("D:\\APPS\\Open Record", "d:\\apps\\Open Record"));
        assert!(!is_one("D:\\Apps\\Open Record", "D:\\Open Record"));
    }

    #[test]
    fn a_folder_goes_through_the_command_line_as_one_plain_word() {
        for path in GOOD {
            let word = encode(path);
            assert!(word.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'='));
            assert_eq!(decode(&word).as_deref(), Some(path), "{path}");
        }
        let windows = encode("C:\\Windows");
        for word in [
            "",
            "in=",
            "C:\\Windows",
            "C:\\Apps\\Open Record",
            "in=C:\\Apps\\Open Record",
            windows.as_str(),
            // Upper case, half a byte, not UTF-8, not hexadecimal.
            "in=443A5C4F70656E205265636F7264",
            "in=443a5c4f70656e205265636f72",
            "in=443a5c4f70656e205265636f726",
            "in=ff3a5c4f70656e205265636f7264",
            "in=zz3a5c4f70656e205265636f7264",
            "in=+43a5c4f70656e205265636f7264",
            "IN=443a5c4f70656e205265636f7264",
            "in=443a5c4f70656e205265636f7264 ",
        ] {
            assert_eq!(decode(word), None, "{word}");
        }
        assert_eq!(
            decode("in=443a5c4f70656e205265636f7264").as_deref(),
            Some("D:\\Open Record")
        );
        assert_eq!(decode(&format!("in={}", "61".repeat(LONGEST * 4))), None);
    }

    #[test]
    fn the_list_of_programs_names_a_folder_with_or_without_its_last_separator() {
        let folder = "C:\\Program Files\\Open Record";
        assert_eq!(listed(&format!("{folder}\\")).as_deref(), Some(folder));
        assert_eq!(listed(folder).as_deref(), Some(folder));
        for location in [
            "",
            "C:\\Windows\\",
            "D:\\Old\\Recorder\\",
            "\\\\pc\\c$\\Open Record\\",
        ] {
            assert_eq!(listed(location), None, "{location}");
        }
    }

    #[test]
    fn substituted_drives_and_disks_without_permissions_are_told_apart() {
        assert!(is_substituted("\\??\\C:\\Users\\Ana\\Apps"));
        assert!(!is_substituted("\\Device\\HarddiskVolume3"));
        assert!(keeps_permissions("NTFS"));
        for other in ["FAT32", "exFAT", "FAT", "ReFS", "UDF", "ntfs", ""] {
            assert!(!keeps_permissions(other), "{other}");
        }
    }
}
