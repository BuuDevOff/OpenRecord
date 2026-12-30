//! The pictures of the Marketplace (ADR-0453): read from the disk, cut to
//! the size they are drawn at and handed to GPUI, all off the interface
//! thread. Only those of the page shown are kept, and none once the tab is
//! left: a picture decoded is many times its file, in the graphics memory
//! as well.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::{App, Context, RenderImage};
use image::imageops::FilterType;
use openrecord_application::ports::plugin_showcase::{PluginShowcasePort, ShowcasePicture};

use super::MarketplaceView;

/// Most pictures decoded at once; the cards after them are drawn without.
const MOST: usize = 48;
/// Longest side of a file read, in pixels.
const LONGEST: u32 = 8192;
/// Most memory decoding one may take, in bytes.
const MOST_MEMORY: u64 = 160 * 1024 * 1024;

/// What a picture is drawn as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Cut {
    /// The top of a card.
    Card,
    /// The one across the page.
    Wide,
    /// A square logo.
    Logo,
    /// One of the pictures of a plugin's own page.
    Shot,
}

impl Cut {
    /// Its size in pixels, for a screen at 150 % or more.
    const fn size(self) -> (u32, u32) {
        match self {
            Self::Card => (448, 252),
            Self::Wide => (1440, 480),
            Self::Logo => (128, 128),
            Self::Shot => (864, 486),
        }
    }
}

/// A picture as the page asks for it.
pub(super) type Wanted = (ShowcasePicture, Cut);

enum Slot {
    Reading,
    Drawn(Arc<RenderImage>),
    /// Not there, or not one that can be drawn: the page does without.
    Missing,
}

/// The pictures of the page shown.
#[derive(Default)]
pub(super) struct Pictures {
    slots: HashMap<Wanted, Slot>,
}

impl Pictures {
    /// The picture `wanted`, once read.
    pub(super) fn get(&self, picture: &ShowcasePicture, cut: Cut) -> Option<Arc<RenderImage>> {
        match self.slots.get(&(picture.clone(), cut)) {
            Some(Slot::Drawn(image)) => Some(Arc::clone(image)),
            _ => None,
        }
    }

    /// Give back those not in `kept`.
    fn keep(&mut self, kept: &HashSet<Wanted>, cx: &mut App) {
        self.slots.retain(|wanted, slot| {
            let stays = kept.contains(wanted);
            if let (false, Slot::Drawn(image)) = (stays, slot) {
                let image = Arc::clone(image);
                // The window drawing now is out of reach until the end of
                // the update.
                cx.defer(move |cx| cx.drop_image(image, None));
            }
            stays
        });
    }

    /// How many are in memory.
    #[cfg(test)]
    pub(super) fn drawn(&self) -> usize {
        let drawn = |slot: &&Slot| matches!(slot, Slot::Drawn(_));
        self.slots.values().filter(drawn).count()
    }
}

#[cfg(test)]
impl super::browse::RegistryBrowser {
    /// How many pictures the tab holds.
    pub(in crate::views) fn pictures_held(&self) -> usize {
        self.pictures.drawn()
    }
}

/// The file `bytes` cut to `cut`, never made larger, as GPUI draws it.
fn cut_to(bytes: &[u8], cut: Cut) -> Option<RenderImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(LONGEST);
    limits.max_image_height = Some(LONGEST);
    limits.max_alloc = Some(MOST_MEMORY);
    reader.limits(limits);
    let read = reader.decode().ok()?;
    let (width, height) = cut.size();
    let mut drawn = if read.width() > width && read.height() > height {
        read.resize_to_fill(width, height, FilterType::Triangle)
    } else {
        read
    }
    .into_rgba8();
    // GPUI takes the bytes as BGRA.
    for pixel in drawn.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(RenderImage::new([image::Frame::new(drawn)]))
}

impl MarketplaceView {
    /// Have the pictures `wanted` by the page, and no other: those not read
    /// yet come one after the other.
    pub(super) fn want_pictures(&mut self, wanted: Vec<Wanted>, cx: &mut Context<'_, Self>) {
        let Some(browse) = &mut self.browse else {
            return;
        };
        let Some(port) = browse.showcase_port.clone() else {
            return;
        };
        let kept: HashSet<Wanted> = wanted.iter().take(MOST).cloned().collect();
        browse.pictures.keep(&kept, cx);
        let slots = &mut browse.pictures.slots;
        let mut missing: Vec<Wanted> = Vec::new();
        for one in wanted.into_iter().take(MOST) {
            if !slots.contains_key(&one) {
                slots.insert(one.clone(), Slot::Reading);
                missing.push(one);
            }
        }
        if !missing.is_empty() {
            read(port, missing, cx);
        }
    }
}

fn read(
    port: Arc<dyn PluginShowcasePort>,
    missing: Vec<Wanted>,
    cx: &mut Context<'_, MarketplaceView>,
) {
    cx.spawn(async move |this, cx| {
        for one in missing {
            let (picture, cut) = one.clone();
            let port = Arc::clone(&port);
            let image = cx
                .background_executor()
                .spawn(async move { cut_to(&port.picture(&picture)?, cut) })
                .await;
            let told = this.update(cx, |view, cx| {
                let Some(browse) = &mut view.browse else {
                    return;
                };
                // Not wanted any more: it never reached the window.
                if let Some(slot) = browse.pictures.slots.get_mut(&one) {
                    *slot = image.map_or(Slot::Missing, |image| Slot::Drawn(Arc::new(image)));
                    cx.notify();
                }
            });
            if told.is_err() {
                return;
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        let picture = image::RgbImage::from_pixel(width, height, image::Rgb([200, 10, 20]));
        picture
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        bytes
    }

    #[test]
    fn a_picture_is_cut_to_what_is_drawn_and_never_made_larger() {
        let size = |bytes: &[u8], cut| {
            let image = cut_to(bytes, cut).unwrap();
            let size = image.size(0);
            (size.width.0, size.height.0)
        };
        assert_eq!(size(&png(1920, 1080), Cut::Card), (448, 252));
        assert_eq!(size(&png(2000, 500), Cut::Logo), (128, 128));
        assert_eq!(size(&png(64, 64), Cut::Logo), (64, 64));
        // Blue first.
        let image = cut_to(&png(2, 2), Cut::Logo).unwrap();
        assert_eq!(image.as_bytes(0).unwrap()[..4], [20, 10, 200, 255]);
    }

    #[test]
    fn what_is_not_a_picture_is_left_out() {
        assert!(cut_to(b"<svg/>", Cut::Card).is_none());
        assert!(cut_to(&png(9, 9)[..40], Cut::Card).is_none());
        assert!(cut_to(&[], Cut::Card).is_none());
    }
}
