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
    icon!(IconName::More, "more.svg"),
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
