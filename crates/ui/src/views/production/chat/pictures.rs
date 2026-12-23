//! The chat panel's pictures (TASK.md 10.2, ADR-0280): emote pictures
//! drawn in place of their codes and avatars before their authors, once
//! the user turned them on with the panel's two switches.
//!
//! [`PanelPictures`] asks the chat's [`ChatPictures`] for the pictures of
//! the rows listed whenever the panel reads the chat again, and keeps the
//! ones it got as GPUI images, keyed by reference, for the rows listed
//! only. GPUI is handed the checked bytes ([`gpui::Image`]), never a
//! reference: a reference given to GPUI's `img` as a string would be read
//! by GPUI's own HTTP client, past the fetcher's host list and caps. A
//! picture GPUI cannot decode falls back to the emote's code.
//!
//! GPUI keeps what it decoded of an image until told otherwise, and one
//! decoded is many times its file: each image kept here is claimed, and
//! released once no row listed has it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::{
    div, img, prelude::*, AnyElement, App, Div, FontWeight, Hsla, Image, ImageFormat, Role,
    SharedString,
};
use openrecord_application::services::chat::pictures::{
    ChatPicture, ChatPictures, PictureFormat, PictureKind, PictureSettings,
};
use openrecord_domain::chat::{ImageRef, Segment};

use super::model::ChatRow;
use crate::locale::{text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, px, spacing};

/// Height of an emote picture and side of an avatar, about a line of
/// body text.
pub const PICTURE: f32 = 20.0;

/// One picture as the panel draws it.
#[derive(Clone)]
pub struct Drawn {
    /// The image GPUI decodes and draws.
    pub image: Arc<Image>,
    /// Its width over its height, from the checked header.
    pub aspect: f32,
}

impl Drawn {
    fn of(picture: &ChatPicture) -> Self {
        #[allow(clippy::cast_precision_loss)] // Sides of at most 256 pixels.
        let aspect = picture.width() as f32 / picture.height() as f32;
        let format = match picture.format() {
            PictureFormat::Png => ImageFormat::Png,
            PictureFormat::Jpeg => ImageFormat::Jpeg,
        };
        Self {
            image: Arc::new(Image::from_bytes(format, picture.bytes().to_vec())),
            aspect,
        }
    }
}

/// The pictures `rows` reference that `settings` turns on, each once, in
/// the order drawn: the avatar, then the emotes, row after row.
pub fn wanted(rows: &[ChatRow], settings: PictureSettings) -> Vec<(PictureKind, ImageRef)> {
    let mut seen = HashSet::new();
    let mut wanted = Vec::new();
    for row in rows.iter().filter(|row| !row.removed) {
        if settings.avatars {
            if let Some(avatar) = &row.avatar {
                if seen.insert(avatar.as_str().to_owned()) {
                    wanted.push((PictureKind::Avatar, avatar.clone()));
                }
            }
        }
        if settings.emotes {
            for segment in &row.segments {
                if let Segment::Emote {
                    image: Some(image), ..
                } = segment
                {
                    if seen.insert(image.as_str().to_owned()) {
                        wanted.push((PictureKind::Emote, image.clone()));
                    }
                }
            }
        }
    }
    wanted
}

/// Release the claims on `pictures`: GPUI drops what it decoded of those
/// nothing else claims, and then their place in the graphics memory.
fn release(pictures: HashMap<String, Drawn>, cx: &mut App) {
    for drawn in pictures.into_values() {
        drawn.image.release_asset(cx);
    }
}

/// What the panel knows of the pictures: the switches, the pictures of
/// the rows listed, and the revision they were read at.
#[derive(Default)]
pub struct PanelPictures {
    settings: PictureSettings,
    drawn: HashMap<String, Drawn>,
    revision: Option<u64>,
}

impl PanelPictures {
    /// Take the pictures of `rows` that `pictures` holds, reusing the
    /// images known so GPUI keeps what it decoded; pictures not read yet
    /// are queued by `pictures` and come at a later revision. GPUI forgets
    /// what it decoded of the images no row has any more.
    pub fn read(&mut self, rows: &[ChatRow], pictures: &ChatPictures, cx: &mut App) {
        self.revision = Some(pictures.revision());
        self.settings = pictures.settings();
        let mut before = std::mem::take(&mut self.drawn);
        self.drawn = wanted(rows, self.settings)
            .into_iter()
            .filter_map(|(kind, reference)| {
                let picture = pictures.picture(kind, &reference)?;
                let key = reference.as_str().to_owned();
                // A reference's picture never changes once read.
                let drawn = before.remove(&key).unwrap_or_else(|| {
                    let drawn = Drawn::of(&picture);
                    drawn.image.claim_asset(cx);
                    drawn
                });
                Some((key, drawn))
            })
            .collect();
        release(before, cx);
    }

    /// Let go of every picture: the panel is gone.
    pub fn release_all(&mut self, cx: &mut App) {
        release(std::mem::take(&mut self.drawn), cx);
    }

    /// Whether `pictures` changed since they were read.
    pub fn changed(&self, pictures: &ChatPictures) -> bool {
        self.revision != Some(pictures.revision())
    }

    /// The switches as they were read.
    pub fn settings(&self) -> PictureSettings {
        self.settings
    }

    /// The pictures drawn, by reference.
    #[cfg(test)]
    pub fn drawn(&self) -> &HashMap<String, Drawn> {
        &self.drawn
    }

    /// The avatar of `row`, as a small circle, if it is drawn.
    pub fn avatar(&self, row: &ChatRow) -> Option<Div> {
        let drawn = self.drawn.get(row.avatar.as_ref()?.as_str())?;
        Some(
            div()
                .flex_none()
                .self_center()
                .size(px(PICTURE))
                .rounded_full()
                .overflow_hidden()
                .child(img(Arc::clone(&drawn.image)).size(px(PICTURE))),
        )
    }

    /// The emote `code` of the row at `index`, segment `at`, as its
    /// picture, if it is drawn; its code stays its accessible label and
    /// is drawn instead if GPUI cannot decode the picture.
    pub fn emote(
        &self,
        index: usize,
        at: usize,
        code: &str,
        image: Option<&ImageRef>,
        color: Hsla,
    ) -> Option<AnyElement> {
        let drawn = self.drawn.get(image?.as_str())?;
        let fallback = code.to_owned();
        Some(
            div()
                .id(SharedString::from(format!("chat-emote-{index}-{at}")))
                .debug_selector(move || format!("chat-emote-{index}-{at}"))
                .role(Role::Image)
                .aria_label(SharedString::from(code.to_owned()))
                .self_center()
                .child(
                    img(Arc::clone(&drawn.image))
                        .h(px(PICTURE))
                        .w(px((PICTURE * drawn.aspect).round()))
                        .with_fallback(move || {
                            div()
                                .text_color(color)
                                .font_weight(FontWeight::MEDIUM)
                                .child(fallback.clone())
                                .into_any_element()
                        }),
                )
                .into_any_element(),
        )
    }
}

/// The two switches and the sentence under them. `toggle` is called with
/// the switches as they would be after a press.
pub fn switches(
    settings: PictureSettings,
    language: Language,
    palette: &Palette,
    chip: impl Fn(&'static str, bool) -> gpui::Stateful<Div>,
    mut toggle: impl FnMut(gpui::Stateful<Div>, &'static str, PictureSettings) -> gpui::Stateful<Div>,
) -> Div {
    let entries = [
        (
            PictureSettings {
                emotes: !settings.emotes,
                ..settings
            },
            settings.emotes,
            Key::ChatEmotePictures,
            "chat-pictures-emotes",
        ),
        (
            PictureSettings {
                avatars: !settings.avatars,
                ..settings
            },
            settings.avatars,
            Key::ChatAvatars,
            "chat-pictures-avatars",
        ),
    ];
    let mut row = div().flex().flex_wrap().items_center().gap(px(spacing::XS));
    for (next, on, key, id) in entries {
        let switch = chip(id, on)
            .debug_selector(move || id.to_owned())
            .aria_label(text(key, language))
            .child(text(key, language));
        row = row.child(toggle(switch, id, next));
    }
    row.child(
        div()
            .debug_selector(|| "chat-pictures-note".to_owned())
            .text_size(px(font_size::CAPTION))
            .text_color(palette.text_faint)
            .child(text(Key::ChatPicturesNote, language)),
    )
}
