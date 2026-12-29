//! What each kind of source of OBS Studio, and of Streamlabs Desktop which
//! names them alike, is here.

use std::path::Path;

use openrecord_application::ports::scene_import::{ImportLoss, OtherProgramDevices};
use openrecord_domain::canvas::Size;
use openrecord_domain::scene::limits::{
    MAX_CAPTURE_KEY_BYTES, MAX_CAPTURE_LABEL_BYTES, MAX_EDGE, MAX_FADE_MS, MAX_PATH_BYTES,
    MAX_PLAYLIST_FILES, MAX_SLIDES, MAX_SLIDE_MS, MAX_TEXT_CHARS, MAX_TEXT_OUTLINE_PX,
    MAX_TEXT_SIZE_PX, MIN_SLIDE_MS,
};
use openrecord_domain::source::browser::{
    MAX_BROWSER_FPS, MAX_BROWSER_SIDE, MAX_CSS_BYTES, MIN_BROWSER_SIDE,
};
use openrecord_domain::source::{
    network_address, AudioFile, BrowserPage, BrowserSource, CaptureTarget, MediaPlaylist,
    NetworkSource, PlaylistOrder, SlideTransition, Slides, Slideshow, SlideshowEnd, SourceKind,
    TextAlign, TextOutline, VideoFile, VideoModeChoice,
};
use openrecord_media_core::FrameRate;
use serde_json::Value;

use super::{flag, list, number, text};

/// A source of ours, and what is missing of it.
pub(super) struct Mapped {
    /// `None` when nothing stands for it.
    pub kind: Option<SourceKind>,
    pub loss: Option<ImportLoss>,
}

impl From<SourceKind> for Mapped {
    fn from(kind: SourceKind) -> Self {
        Self {
            kind: Some(kind),
            loss: None,
        }
    }
}

const fn lost(loss: ImportLoss) -> Mapped {
    Mapped {
        kind: None,
        loss: Some(loss),
    }
}

/// Endings of sound files: a media source plays both.
const SOUND_FILES: [&str; 8] = ["mp3", "wav", "ogg", "opus", "flac", "aac", "m4a", "wma"];

pub(super) fn map(id: &str, s: &Value, devices: &dyn OtherProgramDevices) -> Mapped {
    match id {
        // Windows; Linux; macOS.
        "monitor_capture"
        | "xshm_input"
        | "xshm_input_v2"
        | "pipewire-desktop-capture-source"
        | "pipewire-screen-capture-source"
        | "display_capture" => {
            let found = Some(text(s, "monitor_id"))
                .filter(|interface| !interface.is_empty())
                .and_then(|interface| devices.display(interface));
            target(found, |target| SourceKind::Display {
                target,
                cursor: flag(s, "capture_cursor", true) && flag(s, "show_cursor", true),
            })
        }
        "window_capture" | "xcomposite_input" | "pipewire-window-capture-source" => {
            target(window(text(s, "window"), devices), |target| {
                SourceKind::Window {
                    target,
                    cursor: flag(s, "cursor", true),
                }
            })
        }
        "game_capture" => {
            // One named window, or the game in front.
            let found = if text(s, "capture_mode") == "window" {
                window(text(s, "window"), devices)
            } else {
                devices.game()
            };
            target(found, |target| SourceKind::Window {
                target,
                cursor: flag(s, "capture_cursor", true),
            })
        }
        "dshow_input" | "v4l2_input" | "av_capture_input" | "av_capture_input_v2" => {
            camera(s, devices)
        }
        "image_source" => SourceKind::Image {
            file: path(text(s, "file")),
        }
        .into(),
        "color_source" | "color_source_v2" | "color_source_v3" => {
            let [r, g, b] = rgb(s, "color", [0xD1, 0xD1, 0xD1]);
            SourceKind::Color {
                rgba: u32::from_be_bytes([r, g, b, alpha(s, "color")]),
                size: Size::new(edge(s, "width", 1920.0), edge(s, "height", 1080.0)),
            }
            .into()
        }
        "text_gdiplus" | "text_gdiplus_v2" | "text_gdiplus_v3" | "text_ft2_source"
        | "text_ft2_source_v2" => words(id, s),
        "slideshow" | "slideshow_v2" => slideshow(s),
        "ffmpeg_source" => media(s),
        "vlc_source" => playlist(s),
        "browser_source" | "linuxbrowser-source" => browser(s),
        id if id.starts_with("wasapi_")
            || id.starts_with("coreaudio_")
            || id.starts_with("pulse_")
            || id.starts_with("alsa_")
            || id.starts_with("sck_audio") =>
        {
            lost(ImportLoss::Sound)
        }
        _ => lost(ImportLoss::Unknown),
    }
}

/// `make` with what was found, if a source can keep it, or to be chosen.
fn target(
    found: Option<CaptureTarget>,
    make: impl FnOnce(Option<CaptureTarget>) -> SourceKind,
) -> Mapped {
    let found = found.filter(|target| {
        (1..=MAX_CAPTURE_KEY_BYTES).contains(&target.key.len())
            && target.label.len() <= MAX_CAPTURE_LABEL_BYTES
    });
    Mapped {
        loss: found.is_none().then_some(ImportLoss::Target),
        kind: Some(make(found)),
    }
}

/// A part of an identifier, whose `:` and `#` the program writes as codes.
fn decoded(part: &str) -> String {
    part.replace("#3A", ":").replace("#22", "#")
}

/// `title:class:program`.
fn window(named: &str, devices: &dyn OtherProgramDevices) -> Option<CaptureTarget> {
    let mut parts = named.split(':').map(decoded);
    let (title, class, image) = (parts.next()?, parts.next()?, parts.next()?);
    if class.is_empty() || image.is_empty() {
        return None;
    }
    let title: String = title
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    devices.window(cut(&title, MAX_CAPTURE_LABEL_BYTES), &class, &image)
}

/// `text`, no longer than `most` bytes and whole characters.
fn cut(text: &str, most: usize) -> &str {
    &text[..text.floor_char_boundary(most)]
}

/// `name:interface` on Windows.
fn camera(s: &Value, devices: &dyn OtherProgramDevices) -> Mapped {
    let named = text(s, "video_device_id");
    let interface = named
        .split_once(':')
        .map(|(_, interface)| decoded(interface));
    let found = interface.and_then(|interface| devices.camera(&interface));
    target(found, |device| SourceKind::VideoDevice {
        device,
        // 1 when the user chose a size.
        mode: (number(s, "res_type", 0.0) > 0.0)
            .then(|| mode(text(s, "resolution"), number(s, "frame_interval", 0.0)))
            .flatten(),
    })
}

/// The size `WxH`, at the rate of an interval in units of 100 ns. Without
/// an interval the program follows its own rate: 60 is asked, and the
/// device gives the closest it has.
fn mode(size: &str, interval: f64) -> Option<VideoModeChoice> {
    let (width, height) = size.split_once('x')?;
    let parsed = |text: &str| {
        text.trim()
            .parse::<u32>()
            .ok()
            .filter(|side| (1..=MAX_EDGE).contains(side))
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped to 1..=240
    let fps = if interval > 0.0 {
        (10_000_000.0 / interval).round().clamp(1.0, 240.0) as u32
    } else {
        60
    };
    Some(VideoModeChoice {
        width: parsed(width)?,
        height: parsed(height)?,
        frame_rate: FrameRate { num: fps, den: 1 },
    })
}

/// The path a source keeps, or `None` when there is none to keep.
pub(super) fn path(path: &str) -> Option<String> {
    (!path.is_empty() && path.len() <= MAX_PATH_BYTES && !path.chars().any(char::is_control))
        .then(|| path.to_owned())
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped
fn whole(s: &Value, key: &str, otherwise: f64, low: u32, high: u32) -> u32 {
    number(s, key, otherwise)
        .round()
        .clamp(f64::from(low), f64::from(high)) as u32
}

fn edge(s: &Value, key: &str, otherwise: f64) -> u32 {
    whole(s, key, otherwise, 1, MAX_EDGE)
}

/// A colour, kept as a number whose lowest byte is red.
fn bytes(s: &Value, key: &str) -> Option<[u8; 4]> {
    let value = s.get(key)?;
    let value = value
        .as_u64()
        .or_else(|| value.as_i64().map(i64::cast_unsigned))?;
    // What is past 32 bits means nothing.
    value.to_le_bytes().first_chunk().copied()
}

pub(super) fn rgb(s: &Value, key: &str, otherwise: [u8; 3]) -> [u8; 3] {
    bytes(s, key).map_or(otherwise, |[r, g, b, _]| [r, g, b])
}

fn alpha(s: &Value, key: &str) -> u8 {
    bytes(s, key).map_or(0xFF, |[_, _, _, a]| a)
}

/// A text. Its font is not kept: Open Record draws texts with its own.
fn words(id: &str, s: &Value) -> Mapped {
    let from_file = flag(s, "read_from_file", false) || flag(s, "from_file", false);
    let written: String = text(s, "text")
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(MAX_TEXT_CHARS)
        .collect();
    let free_type = id.starts_with("text_ft2");
    let [r, g, b] = rgb(
        s,
        if free_type { "color1" } else { "color" },
        [0xFF, 0xFF, 0xFF],
    );
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped to 0..=255
    let opacity = |key: &str| (number(s, key, 100.0).clamp(0.0, 100.0) * 2.55).round() as u8;
    let outline = flag(s, "outline", false).then(|| {
        let [r, g, b] = rgb(s, "outline_color", [0xFF, 0xFF, 0xFF]);
        TextOutline {
            width_px: whole(s, "outline_size", 2.0, 1, MAX_TEXT_OUTLINE_PX),
            rgba: u32::from_be_bytes([r, g, b, opacity("outline_opacity")]),
        }
    });
    let kind = SourceKind::Text {
        text: written,
        size_px: whole(
            s.get("font").unwrap_or(&Value::Null),
            "size",
            256.0,
            1,
            MAX_TEXT_SIZE_PX,
        ),
        rgba: u32::from_be_bytes([r, g, b, opacity("opacity")]),
        align: match text(s, "align") {
            "center" => TextAlign::Center,
            "right" => TextAlign::Right,
            _ => TextAlign::Left,
        },
        outline,
    };
    Mapped {
        kind: Some(kind),
        // The text of a file is not followed.
        loss: from_file.then_some(ImportLoss::Content),
    }
}

/// The paths of a list of `{ "value": path }`.
fn paths(s: &Value, key: &str, most: usize) -> Vec<String> {
    list(s, key)
        .iter()
        .filter_map(|entry| path(text(entry, "value")))
        .take(most)
        .collect()
}

fn has_extension(path: &str) -> bool {
    Path::new(path).extension().is_some()
}

fn extension_is_sound(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|end| end.to_str())
        .is_some_and(|end| {
            SOUND_FILES
                .iter()
                .any(|sound| end.eq_ignore_ascii_case(sound))
        })
}

fn slideshow(s: &Value) -> Mapped {
    let mut files = paths(s, "files", MAX_SLIDES);
    let slides = match files.as_slice() {
        [folder] if !has_extension(folder) => Slides::Folder(folder.clone()),
        _ => {
            files.retain(|file| has_extension(file));
            Slides::Files(files)
        }
    };
    let slide_ms = whole(s, "slide_time", 8000.0, MIN_SLIDE_MS, MAX_SLIDE_MS);
    let fade = whole(s, "transition_speed", 700.0, 0, MAX_FADE_MS).min(slide_ms);
    SourceKind::Slideshow(Slideshow {
        slides,
        slide_ms,
        transition: if fade == 0 || text(s, "transition") == "cut" {
            SlideTransition::Cut
        } else {
            SlideTransition::Fade { ms: fade }
        },
        end: if flag(s, "loop", true) {
            SlideshowEnd::Loop
        } else {
            SlideshowEnd::Stop
        },
        shuffle: flag(s, "randomize", false) || text(s, "playback_mode") == "random",
    })
    .into()
}

fn media(s: &Value) -> Mapped {
    if !flag(s, "is_local_file", true) {
        let address = network_address(text(s, "input")).ok();
        return Mapped {
            loss: address.is_none().then_some(ImportLoss::Content),
            kind: Some(SourceKind::Network(NetworkSource {
                address: address.map(str::to_owned),
            })),
        };
    }
    let file = path(text(s, "local_file"));
    let looping = flag(s, "looping", false);
    let restart_on_activate = flag(s, "restart_on_activate", true);
    if file.as_deref().is_some_and(extension_is_sound) {
        SourceKind::AudioFile(AudioFile {
            file,
            looping,
            restart_on_activate,
        })
    } else {
        SourceKind::VideoFile(VideoFile {
            file,
            looping,
            restart_on_activate,
            paused: false,
        })
    }
    .into()
}

fn playlist(s: &Value) -> Mapped {
    let files = paths(s, "playlist", MAX_PLAYLIST_FILES);
    // A folder in the list, or an address, cannot be kept.
    let kept: Vec<String> = files
        .iter()
        .filter(|file| has_extension(file) && !file.contains("://"))
        .cloned()
        .collect();
    let loss = (kept.len() != list(s, "playlist").len()).then_some(ImportLoss::Content);
    Mapped {
        loss,
        kind: Some(SourceKind::MediaPlaylist(MediaPlaylist {
            files: kept,
            looping: flag(s, "loop", true),
            order: if flag(s, "shuffle", false) {
                PlaylistOrder::Shuffled { seed: 1 }
            } else {
                PlaylistOrder::InOrder
            },
            ..MediaPlaylist::default()
        })),
    }
}

fn browser(s: &Value) -> Mapped {
    let page = if flag(s, "is_local_file", false) {
        path(text(s, "local_file")).map(BrowserPage::File)
    } else {
        Some(text(s, "url").trim())
            .filter(|address| !address.is_empty())
            .map(|address| BrowserPage::Address(address.to_owned()))
    };
    let usable = page.filter(|page| page.problem().is_none());
    let css: String = text(s, "css")
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect();
    let css_fits = css.len() <= MAX_CSS_BYTES;
    let default = BrowserSource::default();
    Mapped {
        loss: (usable.is_none() || !css_fits).then_some(ImportLoss::Content),
        kind: Some(SourceKind::Browser(BrowserSource {
            page: usable,
            size: Size::new(
                whole(s, "width", 800.0, MIN_BROWSER_SIDE, MAX_BROWSER_SIDE),
                whole(s, "height", 600.0, MIN_BROWSER_SIDE, MAX_BROWSER_SIDE),
            ),
            fps: whole(s, "fps", 30.0, 1, MAX_BROWSER_FPS),
            css: if css.is_empty() || !css_fits {
                default.css
            } else {
                css
            },
        })),
    }
}
