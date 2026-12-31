//! Files compiled into the binary and served to GPUI by path.
//!
//! GPUI loads `svg()` paths through the application's [`AssetSource`];
//! [`Assets`] answers from tables built with `include_bytes!`, so the
//! app needs no asset directory at run time: the platform marks and the
//! interface icons (`assets/icons/README.md`).

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

use crate::components::IconName;

/// A platform's brand mark: a one-colour Simple Icons drawing and the
/// colour Simple Icons gives the brand. See `assets/platforms/README.md`
/// for the source, the licence (CC0-1.0) and each brand's guidelines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformMark {
    /// Catalog id of the platform (`openrecord_domain::platform`), which is
    /// also the Simple Icons slug for every entry here.
    pub id: &'static str,
    /// Asset path the `svg()` element loads.
    pub path: &'static str,
    /// Brand colour, 0xRRGGBB, as published by Simple Icons 16.40.0.
    pub rgb: u32,
    bytes: &'static [u8],
}

macro_rules! mark {
    ($id:literal, $rgb:literal) => {
        PlatformMark {
            id: $id,
            path: concat!("platforms/", $id, ".svg"),
            rgb: $rgb,
            bytes: include_bytes!(concat!("../assets/platforms/", $id, ".svg")),
        }
    };
}

/// Marks for the catalog platforms Simple Icons draws. Platforms missing
/// here keep a monogram badge.
const PLATFORM_MARKS: &[PlatformMark] = &[
    mark!("cloudflare", 0x00F3_8020),
    mark!("dailymotion", 0x000A_0A0A),
    mark!("facebook", 0x0008_66FF),
    mark!("instagram", 0x00FF_0069),
    mark!("kick", 0x0053_FC19),
    mark!("mixcloud", 0x0050_00FF),
    mark!("niconico", 0x0023_1815),
    mark!("odnoklassniki", 0x00EE_8208),
    mark!("sinaweibo", 0x00E6_162D),
    mark!("steam", 0x0000_0000),
    mark!("telegram", 0x0026_A5E4),
    mark!("tiktok", 0x0000_0000),
    mark!("twitch", 0x0091_46FF),
    mark!("vimeo", 0x001A_B7EA),
    mark!("x", 0x0000_0000),
    mark!("youtube", 0x00FF_0000),
];

/// The brand mark of the platform with catalog id `id`, if there is one.
pub fn platform_mark(id: &str) -> Option<&'static PlatformMark> {
    PLATFORM_MARKS.iter().find(|mark| mark.id == id)
}

/// An interface icon: a hand-written 16-unit drawing.
struct IconAsset {
    name: IconName,
    path: &'static str,
    bytes: &'static [u8],
}

macro_rules! icon {
    ($name:expr, $file:literal) => {
        IconAsset {
            name: $name,
            path: concat!("icons/", $file),
            bytes: include_bytes!(concat!("../assets/icons/", $file)),
        }
    };
}

/// Every interface icon.
const ICONS: &[IconAsset] = &[
    icon!(IconName::Eye, "eye.svg"),
    icon!(IconName::EyeOff, "eye-off.svg"),
    icon!(IconName::Lock, "lock.svg"),
    icon!(IconName::LockOpen, "lock-open.svg"),
    icon!(IconName::Chevron, "chevron.svg"),
    icon!(IconName::ChevronBack, "chevron-back.svg"),
    icon!(IconName::More, "more.svg"),
    icon!(IconName::Record, "record.svg"),
    icon!(IconName::Stop, "stop.svg"),
    icon!(IconName::Pause, "pause.svg"),
    icon!(IconName::Play, "play.svg"),
    icon!(IconName::Live, "live.svg"),
    icon!(IconName::Replay, "replay.svg"),
    icon!(IconName::Screenshot, "screenshot.svg"),
    icon!(IconName::Mic, "mic.svg"),
    icon!(IconName::MicOff, "mic-off.svg"),
    icon!(IconName::Headphones, "headphones.svg"),
    icon!(IconName::Speaker, "speaker.svg"),
    icon!(IconName::SpeakerOff, "speaker-off.svg"),
    icon!(IconName::Settings, "settings.svg"),
    icon!(IconName::Plus, "plus.svg"),
    icon!(IconName::Minus, "minus.svg"),
    icon!(IconName::Tidy, "tidy.svg"),
    icon!(IconName::Close, "close.svg"),
    icon!(IconName::Check, "check.svg"),
    icon!(IconName::Warning, "warning.svg"),
    icon!(IconName::Info, "info.svg"),
    icon!(IconName::Fullscreen, "fullscreen.svg"),
    icon!(IconName::ExitFullscreen, "exit-fullscreen.svg"),
    icon!(IconName::SidebarLeft, "sidebar-left.svg"),
    icon!(IconName::SidebarRight, "sidebar-right.svg"),
    icon!(IconName::Mixer, "mixer.svg"),
    icon!(IconName::Grip, "grip.svg"),
    icon!(IconName::Layout, "layout.svg"),
    icon!(IconName::Detach, "detach.svg"),
    icon!(IconName::Attach, "attach.svg"),
    icon!(IconName::Search, "search.svg"),
    icon!(IconName::Palette, "palette.svg"),
    icon!(IconName::Keyboard, "keyboard.svg"),
    icon!(IconName::User, "user.svg"),
    icon!(IconName::Chip, "chip.svg"),
    icon!(IconName::Clock, "clock.svg"),
    icon!(IconName::Monitor, "monitor.svg"),
    icon!(IconName::Camera, "camera.svg"),
    icon!(IconName::Puzzle, "puzzle.svg"),
    icon!(IconName::Lifebuoy, "lifebuoy.svg"),
    icon!(IconName::Terminal, "terminal.svg"),
    icon!(IconName::Shield, "shield.svg"),
    icon!(IconName::Download, "download.svg"),
    icon!(IconName::Star, "star.svg"),
    icon!(IconName::Chat, "chat.svg"),
    icon!(IconName::Send, "send.svg"),
    icon!(IconName::Smile, "smile.svg"),
    icon!(IconName::Filter, "filter.svg"),
    icon!(IconName::Pin, "pin.svg"),
    icon!(IconName::Branch, "branch.svg"),
];

/// Asset path of the icon `name`, which the `svg()` element loads.
pub fn icon_path(name: IconName) -> &'static str {
    ICONS
        .iter()
        .find(|icon| icon.name == name)
        .map_or("", |icon| icon.path)
}

/// Every file served: the marks, then the icons.
fn served() -> impl Iterator<Item = (&'static str, &'static [u8])> {
    PLATFORM_MARKS
        .iter()
        .map(|mark| (mark.path, mark.bytes))
        .chain(ICONS.iter().map(|icon| (icon.path, icon.bytes)))
}

/// The asset source of the Open Record UI.
#[derive(Debug, Clone, Copy, Default)]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(served()
            .find(|(served, _)| *served == path)
            .map(|(_, bytes)| Cow::Borrowed(bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(served()
            .filter(|(served, _)| served.starts_with(path))
            .map(|(served, _)| SharedString::new_static(served))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openrecord_domain::platform::{find, PlatformId};

    #[test]
    fn every_mark_belongs_to_a_catalog_platform() {
        for mark in PLATFORM_MARKS {
            assert!(
                find(&PlatformId::new(mark.id)).is_some(),
                "{} is not in the catalog",
                mark.id
            );
        }
    }

    #[test]
    fn every_served_file_is_a_single_svg_without_scripts() {
        for (path, bytes) in served() {
            let text = std::str::from_utf8(bytes).expect("utf-8 svg");
            assert!(text.starts_with("<svg"), "{path} is not an svg");
            assert!(!text.contains("<script"), "{path} has a script");
            assert!(!text.contains("href"), "{path} links out");
            assert!(!text.contains("<image"), "{path} embeds an image");
        }
    }

    #[test]
    fn every_icon_is_served_by_its_file_name() {
        for name in IconName::ALL {
            let path = icon_path(name);
            assert_eq!(path, format!("icons/{}", name.file()));
            assert!(Assets.load(path).expect("load").is_some(), "{path}");
        }
        assert_eq!(ICONS.len(), IconName::ALL.len());
        assert_eq!(Assets.list("icons/").expect("list").len(), ICONS.len());
    }

    #[test]
    fn icons_are_drawn_on_a_16_unit_grid() {
        for icon in ICONS {
            let text = std::str::from_utf8(icon.bytes).expect("utf-8 svg");
            assert!(text.contains(r#"viewBox="0 0 16 16""#), "{}", icon.path);
        }
    }

    #[test]
    fn icons_are_small_and_name_nothing_outside_themselves() {
        for icon in ICONS {
            assert!(icon.bytes.len() <= 1024, "{} is over 1 KiB", icon.path);
            let text = std::str::from_utf8(icon.bytes).expect("utf-8 svg");
            // The only address is the SVG namespace; no `url(...)` paint,
            // no other file, no style sheet.
            assert!(
                text.starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg""#),
                "{}",
                icon.path
            );
            assert_eq!(text.matches("://").count(), 1, "{}", icon.path);
            assert!(!text.contains("url("), "{}", icon.path);
            assert!(!text.contains("<style"), "{}", icon.path);
            assert!(!text.contains("@import"), "{}", icon.path);
        }
    }

    #[test]
    fn every_icon_parses_and_draws_something() {
        // GPUI's own renderer, which draws the icons in the app.
        let renderer = gpui::SvgRenderer::new(std::sync::Arc::new(Assets));
        for icon in ICONS {
            let image = renderer
                .render_single_frame(icon.bytes, 1.0)
                .unwrap_or_else(|error| panic!("{}: {error}", icon.path));
            let pixels = image.as_bytes(0).expect("one frame");
            // BGRA: every fourth byte is coverage.
            let (bgra, _) = pixels.as_chunks::<4>();
            let covered = bgra.iter().filter(|[_, _, _, alpha]| *alpha > 0).count();
            assert!(covered > 0, "{} draws nothing", icon.path);
        }
    }

    #[test]
    fn assets_serve_each_mark_by_path() {
        for mark in PLATFORM_MARKS {
            let loaded = Assets.load(mark.path).expect("load").expect("found");
            assert_eq!(loaded.as_ref(), mark.bytes);
        }
        assert!(Assets
            .load("platforms/unknown.svg")
            .expect("load")
            .is_none());
        assert_eq!(
            Assets.list("platforms/").expect("list").len(),
            PLATFORM_MARKS.len()
        );
    }

    #[test]
    fn marks_are_found_by_catalog_id() {
        assert_eq!(platform_mark("twitch").map(|m| m.rgb), Some(0x0091_46FF));
        assert!(platform_mark("custom").is_none());
    }
}
