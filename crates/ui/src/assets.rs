//! Files compiled into the binary and served to GPUI by path.
//!
//! GPUI loads `svg()` paths through the application's [`AssetSource`];
//! [`Assets`] answers from tables built with `include_bytes!`, so the
//! app needs no asset directory at run time.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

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

/// The asset source of the Open Record UI.
#[derive(Debug, Clone, Copy, Default)]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(PLATFORM_MARKS
            .iter()
            .find(|mark| mark.path == path)
            .map(|mark| Cow::Borrowed(mark.bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(PLATFORM_MARKS
            .iter()
            .filter(|mark| mark.path.starts_with(path))
            .map(|mark| SharedString::new_static(mark.path))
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
    fn every_mark_is_a_single_svg_without_scripts() {
        for mark in PLATFORM_MARKS {
            let text = std::str::from_utf8(mark.bytes).expect("utf-8 svg");
            assert!(text.starts_with("<svg"), "{} is not an svg", mark.id);
            assert!(!text.contains("<script"), "{} has a script", mark.id);
            assert!(!text.contains("href"), "{} links out", mark.id);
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
