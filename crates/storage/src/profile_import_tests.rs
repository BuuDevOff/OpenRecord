//! Profiles written by hand for these tests, in temporary folders.

use super::*;
use crate::test_support::TempDir;

/// What must never come out of a profile.
const KEY: &str = "live_0000_not_a_real_key";

const SIMPLE: &str = "\u{feff}[General]\r\nName=Evening games\r\n\r\n\
    [Output]\r\nMode=Simple\r\nDelayEnable=true\r\nDelaySec=25\r\nReconnect=true\r\n\r\n\
    [SimpleOutput]\r\nRecFormat2=mkv\r\nVBitrate=8000\r\nABitrate=160\r\nRecQuality=Small\r\n\
    RecRB=true\r\nRecRBTime=45\r\n\r\n\
    [AdvOut]\r\nRecFormat2=mov\r\nRecRB=true\r\nRecRBTime=90\r\n\r\n\
    [Video]\r\nBaseCX=2560\r\nBaseCY=1440\r\nOutputCX=1920\r\nOutputCY=1080\r\n\
    FPSType=0\r\nFPSCommon=59.94\r\n";

/// A profile `name` in `config`, its key beside its settings.
fn profile(config: &Path, name: &str, settings: &str) -> PathBuf {
    let folder = config.join("obs-studio/basic/profiles").join(name);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(SETTINGS_FILE), settings).unwrap();
    fs::write(
        folder.join("service.json"),
        format!("{{\"settings\":{{\"key\":\"{KEY}\"}}}}"),
    )
    .unwrap();
    folder
}

#[test]
fn a_simple_profile_gives_what_has_an_equal_here() {
    let dir = TempDir::new("profile-simple");
    profile(dir.path(), "Untitled", SIMPLE);
    let profiles = ObsStudioProfiles::under(dir.path().to_path_buf());
    let found = profiles.found();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name, "Evening games");
    assert_eq!(
        profiles.read(&found[0]).unwrap(),
        ProfileSettings {
            container: Some(RecordingContainer::Matroska),
            bitrate_kbps: Some(8_000),
            size: Some(Size::new(1920, 1080)),
            frame_rate: Some(FrameRate {
                num: 60_000,
                den: 1_001
            }),
            clip_seconds: Some(45),
            delay_seconds: Some(25),
            left_out: vec![
                LeftOut::RecordingQuality,
                LeftOut::SoundBitrate,
                LeftOut::Reconnect
            ],
        }
    );
}

/// The file with the key is not opened, listed nor named, even when it is
/// asked for, and nothing of it is in what is read.
#[test]
fn the_stream_key_of_a_profile_is_never_opened() {
    let dir = TempDir::new("profile-key");
    let folder = profile(dir.path(), "Untitled", SIMPLE);
    // A profile without settings has nothing to offer, its key even less.
    let bare = profile(dir.path(), "Bare", SIMPLE);
    fs::remove_file(bare.join(SETTINGS_FILE)).unwrap();
    let profiles = ObsStudioProfiles::under(dir.path().to_path_buf());
    let found = profiles.found();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, folder.join(SETTINGS_FILE));
    let said = format!("{found:?} {:?}", profiles.read(&found[0]));
    assert!(!said.contains(KEY) && !said.contains("service"), "{said}");
    // Its text is a valid settings file, so only the refusal of its name
    // keeps it closed.
    let key = folder.join("service.json");
    fs::write(&key, SIMPLE).unwrap();
    let asked = FoundProfile {
        name: String::new(),
        path: key,
    };
    assert_eq!(profiles.read(&asked), Err(ProfileReadError::Unreadable));
    // Nothing else of this module can name it.
    let source = include_str!("profile_import.rs");
    assert!(!source.contains("service.json"));
    assert_eq!(source.matches("File::open").count(), 1);
    assert_eq!(source.matches("read_dir").count(), 1);
}

#[test]
fn the_mode_in_use_says_which_section_counts() {
    let advanced = SIMPLE.replace("Mode=Simple", "Mode=Advanced");
    let read = settings_of(&advanced).unwrap();
    assert_eq!(read.container, Some(RecordingContainer::Mov));
    assert_eq!((read.bitrate_kbps, read.clip_seconds), (None, Some(90)));
    assert_eq!(read.left_out, [LeftOut::Bitrate, LeftOut::Reconnect]);

    let other = advanced.replace("[AdvOut]", "[AdvOut]\r\nRecType=FFmpeg");
    let read = settings_of(&other).unwrap();
    assert_eq!(read.container, None);
    assert!(read.left_out.contains(&LeftOut::Container));

    let unknown = settings_of(&SIMPLE.replace("Mode=Simple", "Mode=Else")).unwrap();
    assert_eq!((unknown.container, unknown.clip_seconds), (None, None));
}

#[test]
fn what_is_off_or_not_said_is_not_brought() {
    let off = SIMPLE
        .replace("DelayEnable=true", "DelayEnable=false")
        .replace("RecRB=true", "RecRB=false");
    let read = settings_of(&off).unwrap();
    assert_eq!((read.clip_seconds, read.delay_seconds), (None, None));
    // Nothing is assumed of the defaults of the other program.
    let bare = settings_of("[Output]\nMode=Simple\n[Video]\n").unwrap();
    assert_eq!(bare, ProfileSettings::default());
    let split = SIMPLE.replace("RecRB=true", "RecSplitFile=true\r\nRecRB=true");
    let left_out = settings_of(&split).unwrap().left_out;
    assert!(left_out.contains(&LeftOut::Splitting));
}

#[test]
fn a_frame_rate_is_read_only_from_the_common_ones() {
    let rate = |kind: &str, common: &str| {
        let read = settings_of(&format!("[Video]\nFPSType={kind}\nFPSCommon={common}\n")).unwrap();
        (
            read.frame_rate.map(|rate| (rate.num, rate.den)),
            read.left_out,
        )
    };
    for (label, num, den) in [
        ("60", 60, 1),
        ("24 NTSC", 24_000, 1_001),
        ("29.97", 30_000, 1_001),
        ("25 PAL", 25, 1),
    ] {
        assert_eq!(rate("0", label), (Some((num, den)), vec![]), "{label}");
    }
    for (kind, label) in [("1", "60"), ("2", "60"), ("0", "fast"), ("0", "")] {
        assert_eq!(rate(kind, label), (None, vec![LeftOut::FrameRate]));
    }
}

#[test]
fn a_hostile_file_is_refused_or_gives_nothing() {
    let dir = TempDir::new("profile-hostile");
    let profiles = ObsStudioProfiles::under(dir.path().to_path_buf());
    let read = |bytes: &[u8]| {
        let folder = profile(dir.path(), "Untitled", "");
        let path = folder.join(SETTINGS_FILE);
        fs::write(&path, bytes).unwrap();
        profiles.read(&FoundProfile {
            name: String::new(),
            path,
        })
    };
    assert_eq!(read(b""), Err(ProfileReadError::NotProfile));
    assert_eq!(
        read(b"\xff\xfe\x00[\x00"),
        Err(ProfileReadError::NotProfile)
    );
    let large = vec![b'a'; usize::try_from(MAX_BYTES).unwrap() + 1];
    assert_eq!(read(&large), Err(ProfileReadError::TooLarge));
    assert_eq!(profiles.found(), []);

    let odd = read(
        b"[Output]\nMode=Simple\nDelayEnable=true\nDelaySec=-1\n[SimpleOutput]\n\
          VBitrate=99999999999\nRecRB=true\nRecRBTime=\xff\xff\nRecFormat2=../../x\n=\n[\n\
          [Video]\nOutputCX=4294967296\nOutputCY=0\nFPSType=0\nFPSCommon=60/0\n",
    )
    .unwrap();
    assert_eq!(
        odd.left_out,
        [
            LeftOut::Container,
            LeftOut::Bitrate,
            LeftOut::Size,
            LeftOut::FrameRate,
            LeftOut::ClipLength,
            LeftOut::Delay
        ]
    );
    assert_eq!(
        odd,
        ProfileSettings {
            left_out: odd.left_out.clone(),
            ..ProfileSettings::default()
        }
    );
}

#[test]
fn no_profile_is_found_where_there_is_none() {
    let dir = TempDir::new("profile-none");
    let nothing = ObsStudioProfiles::under(dir.path().join("missing"));
    assert_eq!(nothing.found(), []);
}
