//! What stands here for each kind of source and of filter of OBS Studio
//! and of its plugins, which Streamlabs Desktop names alike: the only place
//! that knows their identifiers (ADR-0457).
//!
//! An identifier is here when a file or a log that somebody made public
//! holds it; ADR-0457 names one for each plugin. The code of these programs
//! was not read. One that is not here is shown as it is written, as not
//! supported.

use openrecord_domain::plugin::PluginId;

/// What stands for a kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Here {
    Display,
    Window,
    Game,
    Camera,
    Image,
    Color,
    Text,
    /// A text of the kind Linux and macOS have, whose colour has another
    /// name.
    FreeText,
    Slideshow,
    Media,
    Playlist,
    Browser,
    ChromaKey,
    ColorCorrection,
    Mask,
    Crop,
    /// A source of sound: an input of the mixer.
    Sound,
    /// A filter of a sound: an effect of the mixer.
    SoundEffect,
    /// The plugin `studio.openrecord.<name>`, once the registry offers it.
    Plugin(&'static str),
    Nothing,
}

/// A kind.
pub(super) struct Row {
    /// Its identifier, without the `_v2` of a later version.
    pub id: &'static str,
    pub here: Here,
    /// Whether the same result is had by another way.
    pub converted: bool,
    /// The settings the import reads, or that change nothing of the
    /// result; any other is said to be lost.
    pub reads: &'static [&'static str],
}

const fn same(id: &'static str, here: Here, reads: &'static [&'static str]) -> Row {
    Row {
        id,
        here,
        converted: false,
        reads,
    }
}

const fn another_way(id: &'static str, here: Here, reads: &'static [&'static str]) -> Row {
    Row {
        id,
        here,
        converted: true,
        reads,
    }
}

const fn left_out(id: &'static str, here: Here) -> Row {
    same(id, here, &[])
}

const DISPLAY: &[&str] = &["monitor_id", "capture_cursor", "show_cursor", "method"];
const WINDOW: &[&str] = &["window", "cursor", "method", "priority"];
const GAME: &[&str] = &["window", "capture_mode", "capture_cursor", "priority"];
const CAMERA: &[&str] = &[
    "video_device_id",
    "last_video_device_id",
    "res_type",
    "resolution",
    "last_resolution",
    "frame_interval",
];
const COLOR: &[&str] = &["color", "width", "height"];
const TEXT: &[&str] = &[
    "text",
    "read_from_file",
    "from_file",
    "file",
    "text_file",
    "font",
    "color",
    "opacity",
    "align",
    "outline",
    "outline_size",
    "outline_color",
    "outline_opacity",
];
const FREE_TEXT: &[&str] = &[
    "text",
    "from_file",
    "text_file",
    "font",
    "color1",
    "outline",
];
const SLIDESHOW: &[&str] = &[
    "files",
    "slide_time",
    "transition_speed",
    "transition",
    "loop",
    "randomize",
    "playback_mode",
];
const MEDIA: &[&str] = &[
    "is_local_file",
    "input",
    "local_file",
    "looping",
    "restart_on_activate",
    "hw_decode",
];
const BROWSER: &[&str] = &[
    "is_local_file",
    "local_file",
    "url",
    "width",
    "height",
    "fps",
    "fps_custom",
    "css",
];
const CHROMA_KEY: &[&str] = &[
    "key_color_type",
    "key_color",
    "similarity",
    "smoothness",
    "spill",
];
const COLOR_CORRECTION: &[&str] = &[
    "brightness",
    "contrast",
    "saturation",
    "gamma",
    "hue_shift",
    "opacity",
];
const CROP: &[&str] = &["relative", "left", "top", "right", "bottom", "cx", "cy"];

/// Every kind known.
pub(super) const TABLE: &[Row] = &[
    // Pictures of the screen, on Windows, Linux and macOS.
    same("monitor_capture", Here::Display, DISPLAY),
    same("xshm_input", Here::Display, DISPLAY),
    same("pipewire-desktop-capture-source", Here::Display, DISPLAY),
    same("pipewire-screen-capture-source", Here::Display, DISPLAY),
    same("display_capture", Here::Display, DISPLAY),
    same("window_capture", Here::Window, WINDOW),
    same("xcomposite_input", Here::Window, WINDOW),
    same("pipewire-window-capture-source", Here::Window, WINDOW),
    // A window source, or the one that follows the game in front.
    another_way("game_capture", Here::Game, GAME),
    // Cameras.
    same("dshow_input", Here::Camera, CAMERA),
    same("v4l2_input", Here::Camera, CAMERA),
    same("av_capture_input", Here::Camera, CAMERA),
    // Files, texts and pages.
    same("image_source", Here::Image, &["file"]),
    same("color_source", Here::Color, COLOR),
    same("text_gdiplus", Here::Text, TEXT),
    same("text_ft2_source", Here::FreeText, FREE_TEXT),
    same("slideshow", Here::Slideshow, SLIDESHOW),
    same("ffmpeg_source", Here::Media, MEDIA),
    same(
        "vlc_source",
        Here::Playlist,
        &["playlist", "loop", "shuffle"],
    ),
    same("browser_source", Here::Browser, BROWSER),
    same("linuxbrowser-source", Here::Browser, BROWSER),
    // Sounds whose identifier does not begin as those of SOUND.
    left_out("jack_output_capture", Here::Sound),
    left_out("asio_input_capture", Here::Sound),
    // Filters of the picture.
    same("chroma_key_filter", Here::ChromaKey, CHROMA_KEY),
    same("color_filter", Here::ColorCorrection, COLOR_CORRECTION),
    same("mask_filter", Here::Mask, &["type", "image_path"]),
    // A crop of the item.
    another_way("crop_filter", Here::Crop, CROP),
    // Filters of the sound.
    left_out("noise_gate_filter", Here::SoundEffect),
    left_out("noise_suppress_filter", Here::SoundEffect),
    left_out("nvidia_audiofx_filter", Here::SoundEffect),
    left_out("compressor_filter", Here::SoundEffect),
    left_out("upward_compressor_filter", Here::SoundEffect),
    left_out("limiter_filter", Here::SoundEffect),
    left_out("expander_filter", Here::SoundEffect),
    left_out("gain_filter", Here::SoundEffect),
    left_out("basic_eq_filter", Here::SoundEffect),
    left_out("vst_filter", Here::SoundEffect),
    // Of OBS Studio itself, with nothing that stands for them.
    left_out("color_key_filter", Here::Nothing),
    left_out("luma_key_filter", Here::Nothing),
    left_out("sharpness_filter", Here::Nothing),
    left_out("scroll_filter", Here::Nothing),
    left_out("clut_filter", Here::Nothing),
    left_out("scale_filter", Here::Nothing),
    left_out("gpu_delay", Here::Nothing),
    left_out("async_delay_filter", Here::Nothing),
    left_out("premultiplied_alpha_filter", Here::Nothing),
    left_out("text_pango_source", Here::Nothing),
    left_out("decklink-input", Here::Nothing),
    left_out("syphon-input", Here::Nothing),
    // Of other plugins.
    left_out("ndi_source", Here::Plugin("network")),
    // These two send a source out, which no plugin is known to replace.
    left_out("ndi_filter", Here::Nothing),
    left_out("ndi_audiofilter", Here::Nothing),
    left_out("background_removal", Here::Plugin("background-ai")),
    left_out("input-overlay", Here::Plugin("input-overlay")),
    left_out("input-history", Here::Plugin("input-overlay")),
    left_out("obs_composite_blur", Here::Plugin("blur")),
    left_out("obs-stream-effects-filter-blur", Here::Plugin("blur")),
    left_out("droidcam_obs", Here::Plugin("mobile-camera")),
    left_out("advanced_masks_filter", Here::Plugin("advanced-masks")),
    left_out("phandasm_waveform_source", Here::Plugin("spectrum")),
    left_out("spectralizer", Here::Plugin("spectrum")),
    left_out("obs_glow_filter", Here::Plugin("glow")),
    left_out(
        "obs-stream-effects-filter-transform",
        Here::Plugin("perspective"),
    ),
    left_out("shader_filter", Here::Plugin("shader")),
];

/// How the identifiers of the other sources of sound begin.
const SOUND: [&str; 6] = [
    "wasapi_",
    "coreaudio_",
    "pulse_",
    "alsa_",
    "sck_audio",
    "pipewire_audio_",
];

/// Any other source of sound.
static ANY_SOUND: Row = left_out("", Here::Sound);

/// The row of `id`, whichever version of the kind it is.
pub(super) fn row(id: &str) -> Option<&'static Row> {
    let base = without_version(id);
    TABLE.iter().find(|row| row.id == base).or_else(|| {
        SOUND
            .iter()
            .any(|start| id.starts_with(start))
            .then_some(&ANY_SOUND)
    })
}

/// The identifier of the plugin of Open Record called `name`.
pub(super) fn plugin(name: &str) -> Option<PluginId> {
    PluginId::parse(&format!("studio.openrecord.{name}")).ok()
}

/// `id` without the `_v2` of a later version.
fn without_version(id: &str) -> &str {
    id.rsplit_once("_v")
        .filter(|(_, version)| {
            !version.is_empty() && version.bytes().all(|byte| byte.is_ascii_digit())
        })
        .map_or(id, |(id, _)| id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_is_listed_once_and_every_plugin_has_a_valid_identifier() {
        for (index, row) in TABLE.iter().enumerate() {
            assert_eq!(without_version(row.id), row.id);
            assert!(
                TABLE[..index].iter().all(|other| other.id != row.id),
                "{} is there twice",
                row.id
            );
            if let Here::Plugin(name) = row.here {
                assert!(plugin(name).is_some(), "{name}");
            }
        }
    }

    #[test]
    fn a_later_version_of_a_kind_and_any_sound_are_known() {
        let here = |id| row(id).map(|row| row.here);
        assert_eq!(here("color_source_v3"), Some(Here::Color));
        assert_eq!(
            here("advanced_masks_filter_v2"),
            here("advanced_masks_filter")
        );
        assert_eq!(here("wasapi_process_output_capture"), Some(Here::Sound));
        assert_eq!(here("pipewire_audio_input_capture"), Some(Here::Sound));
        assert_eq!(here("a_plugin_source"), None);
        assert_eq!(here(""), None);
    }
}
