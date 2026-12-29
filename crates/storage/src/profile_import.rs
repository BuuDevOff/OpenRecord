//! The settings of OBS Studio profiles (ADR-0428).
//!
//! A profile is a folder. `basic.ini` holds its settings; another file
//! beside it holds the key of the stream. This adapter builds the path of
//! `basic.ini` and opens nothing else: it never lists a profile's folder.
//!
//! The file is another program's, so it is read as hostile: at most
//! 1 MiB, any bytes, and only the lines whose section and key are known
//! here. A key that is missing says nothing: the defaults of OBS Studio
//! are not assumed.
//!
//! The meanings come from what OBS Studio publishes and from the words of
//! its settings, never from its source code.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use openrecord_application::ports::profile_import::{
    FoundProfile, LeftOut, OtherProgramProfiles, ProfileReadError, ProfileSettings,
};
use openrecord_application::ports::recorder::RecordingContainer;
use openrecord_domain::canvas::{FrameRate, Size};

/// The one file of a profile that is read.
const SETTINGS_FILE: &str = "basic.ini";
/// Largest settings file read; a real one is a few KiB.
const MAX_BYTES: u64 = 1024 * 1024;
/// Most profiles listed.
const MAX_PROFILES: usize = 100;
/// Longest profile name shown, in characters.
const MAX_NAME: usize = 100;

/// The profiles of OBS Studio in the settings folder of this user.
#[derive(Debug, Clone)]
pub struct ObsStudioProfiles {
    /// Where programs keep the settings of the user.
    config: Option<PathBuf>,
}

impl Default for ObsStudioProfiles {
    fn default() -> Self {
        Self::new()
    }
}

impl ObsStudioProfiles {
    /// The profiles of this user. Reads nothing yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            config: dirs::config_dir(),
        }
    }

    /// The profiles under `config` instead of the user's folder.
    #[must_use]
    pub fn under(config: PathBuf) -> Self {
        Self {
            config: Some(config),
        }
    }
}

impl OtherProgramProfiles for ObsStudioProfiles {
    fn found(&self) -> Vec<FoundProfile> {
        let Some(config) = &self.config else {
            return Vec::new();
        };
        let Ok(entries) = fs::read_dir(config.join("obs-studio/basic/profiles")) else {
            return Vec::new();
        };
        let mut found: Vec<FoundProfile> = entries
            .filter_map(Result::ok)
            // A link (or a junction) is not a folder here.
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter_map(|entry| {
                let path = entry.path().join(SETTINGS_FILE);
                let text = text_of(&path).ok()?;
                let name = value(&text, "General", "Name").map_or_else(
                    || entry.file_name().to_string_lossy().into_owned(),
                    str::to_owned,
                );
                let name = name
                    .chars()
                    .filter(|character| !character.is_control())
                    .take(MAX_NAME)
                    .collect();
                Some(FoundProfile { name, path })
            })
            .take(MAX_PROFILES)
            .collect();
        found.sort_by(|a, b| {
            (a.name.to_lowercase(), &a.path).cmp(&(b.name.to_lowercase(), &b.path))
        });
        found
    }

    fn read(&self, profile: &FoundProfile) -> Result<ProfileSettings, ProfileReadError> {
        settings_of(&text_of(&profile.path)?)
    }
}

/// The text of the settings file at `path`. Any other file of a profile is
/// refused before it is opened.
fn text_of(path: &Path) -> Result<String, ProfileReadError> {
    let regular = path.file_name().is_some_and(|name| name == SETTINGS_FILE)
        && fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_file());
    if !regular {
        return Err(ProfileReadError::Unreadable);
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| ProfileReadError::Unreadable)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(ProfileReadError::TooLarge);
    }
    let text = String::from_utf8_lossy(&bytes);
    Ok(text.trim_start_matches('\u{feff}').to_owned())
}

/// The name of the section `line` opens, if it opens one.
fn section_of(line: &str) -> Option<&str> {
    line.trim().strip_prefix('[')?.strip_suffix(']')
}

/// The value of `key` in `section`, when it is there and not empty.
fn value<'a>(text: &'a str, section: &str, key: &str) -> Option<&'a str> {
    let mut inside = false;
    for line in text.lines() {
        if let Some(name) = section_of(line) {
            inside = name == section;
        } else if inside {
            if let Some((name, value)) = line.split_once('=') {
                if name.trim() == key {
                    return Some(value.trim()).filter(|value| !value.is_empty());
                }
            }
        }
    }
    None
}

/// The container OBS Studio calls `format`. Its hybrid files end as plain
/// MP4 or MOV files, whole while they are written: what Classic MP4 and
/// MOV are here.
fn container_of(format: &str) -> Option<RecordingContainer> {
    Some(match format {
        "mkv" => RecordingContainer::Matroska,
        "mp4" | "hybrid_mp4" => RecordingContainer::ClassicMp4,
        "mov" | "hybrid_mov" => RecordingContainer::Mov,
        "fragmented_mp4" => RecordingContainer::FragmentedMp4,
        _ => return None,
    })
}

/// The frame rate of a line of the list of common ones: `60`, `29.97`,
/// `24 NTSC`, `25 PAL`.
fn common_rate(label: &str) -> Option<FrameRate> {
    let ntsc = |thousands: u32| FrameRate {
        num: thousands * 1_000,
        den: 1_001,
    };
    Some(match label {
        "24 NTSC" => ntsc(24),
        "29.97" => ntsc(30),
        "59.94" => ntsc(60),
        _ => FrameRate {
            num: label.strip_suffix(" PAL").unwrap_or(label).parse().ok()?,
            den: 1,
        },
    })
}

/// The settings `text` holds that have an equal here.
fn settings_of(text: &str) -> Result<ProfileSettings, ProfileReadError> {
    let is_profile = text
        .lines()
        .filter_map(section_of)
        .any(|name| matches!(name, "Output" | "SimpleOutput" | "AdvOut" | "Video"));
    if !is_profile {
        return Err(ProfileReadError::NotProfile);
    }
    let on = |section, key| value(text, section, key).is_some_and(|value| value == "true");
    let has = |section, key| value(text, section, key).is_some();
    let number = |section, key| value(text, section, key)?.parse::<u32>().ok();
    let mut read = ProfileSettings::default();
    let mut left_out = Vec::new();

    // The outputs, in the section of the mode in use: the other one keeps
    // what the user set before changing modes.
    let advanced = match value(text, "Output", "Mode") {
        Some("Simple") => Some(false),
        Some("Advanced") => Some(true),
        _ => None,
    };
    if let Some(advanced) = advanced {
        let section = if advanced { "AdvOut" } else { "SimpleOutput" };
        // The other type of Advanced recording names its format elsewhere.
        let standard =
            !advanced || value(text, section, "RecType").is_none_or(|kind| kind == "Standard");
        if let Some(format) = value(text, section, "RecFormat2") {
            read.container = container_of(format).filter(|_| standard);
            if read.container.is_none() {
                left_out.push(LeftOut::Container);
            }
        }
        if advanced {
            // Kept in a file of its own, for each encoder.
            left_out.push(LeftOut::Bitrate);
        } else {
            read.bitrate_kbps = number(section, "VBitrate");
            if read.bitrate_kbps.is_none() && has(section, "VBitrate") {
                left_out.push(LeftOut::Bitrate);
            }
            if has(section, "RecQuality") {
                left_out.push(LeftOut::RecordingQuality);
            }
        }
        if has(section, "ABitrate") || has(section, "Track1Bitrate") {
            left_out.push(LeftOut::SoundBitrate);
        }
        if on(section, "RecSplitFile") {
            left_out.push(LeftOut::Splitting);
        }
        if on(section, "RecRB") {
            read.clip_seconds = number(section, "RecRBTime");
            if read.clip_seconds.is_none() {
                left_out.push(LeftOut::ClipLength);
            }
        }
    }
    if on("Output", "DelayEnable") {
        read.delay_seconds = number("Output", "DelaySec");
        if read.delay_seconds.is_none() {
            left_out.push(LeftOut::Delay);
        }
    }
    if has("Output", "Reconnect") {
        left_out.push(LeftOut::Reconnect);
    }

    // The picture recorded and streamed, not the one the scenes are laid
    // out on.
    if has("Video", "OutputCX") || has("Video", "OutputCY") {
        let sides = number("Video", "OutputCX").zip(number("Video", "OutputCY"));
        read.size = sides.map(|(width, height)| Size::new(width, height));
        if read.size.is_none() {
            left_out.push(LeftOut::Size);
        }
    }
    if has("Video", "FPSType") || has("Video", "FPSCommon") {
        // The list of common rates; the other ways to give one are numbers
        // whose meaning is not published.
        read.frame_rate = value(text, "Video", "FPSCommon")
            .filter(|_| value(text, "Video", "FPSType") == Some("0"))
            .and_then(common_rate);
        if read.frame_rate.is_none() {
            left_out.push(LeftOut::FrameRate);
        }
    }
    left_out.sort_unstable();
    read.left_out = left_out;
    Ok(read)
}

#[cfg(test)]
#[path = "profile_import_tests.rs"]
mod tests;
