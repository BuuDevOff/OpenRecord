//! The input of a plugin source (ADR-0306): the picture the plugin drew
//! last, asked again at each poll, or the text it shows, drawn by the
//! text rasterizer.

use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::plugin::settings::SettingValues;
use openrecord_domain::plugin::PluginId;
use openrecord_domain::source::{CaptureTarget, TextAlign, TextOutline, DEFAULT_TEXT_RGBA};
use openrecord_media_core::{Timestamp, VideoFrame};

use super::drawer::Drawer;
use crate::ports::plugin_pictures::{
    PluginPicture, PluginPictures, PluginPlace, PluginSourceProblem, PluginView,
};
use crate::ports::text::{TextLayout, TextRasterizer};

/// Said when the text of a plugin could not be drawn at all.
const TEXT_FAILED: PluginSourceProblem = PluginSourceProblem::TextNotDrawn;

/// How the text of a plugin is drawn: large and white, with a dark line
/// around it so it reads over any picture. The item's scale changes its
/// size.
const TEXT_SIZE_PX: u32 = 96;
const TEXT_OUTLINE: TextOutline = TextOutline {
    width_px: 4,
    rgba: 0x00_00_00_FF,
};

/// One plugin's pictures.
pub(super) struct PluginFeed {
    pictures: Arc<dyn PluginPictures>,
    text: Option<Arc<dyn TextRasterizer>>,
    view: PluginView,
    /// The number of what was taken last.
    seen: Option<u64>,
    drawer: Drawer,
    /// A text that came while another was being drawn.
    next_text: Option<Arc<str>>,
    /// Whether the text being drawn is still the one shown.
    drawing_wanted: bool,
    problem: Option<String>,
}

impl PluginFeed {
    /// Follow the plugin `target` names, with `settings`; `None` when it names none.
    pub(super) fn open(
        target: &CaptureTarget,
        settings: &SettingValues,
        pictures: &Arc<dyn PluginPictures>,
        text: Option<&Arc<dyn TextRasterizer>>,
    ) -> Option<Self> {
        Some(Self {
            pictures: Arc::clone(pictures),
            text: text.map(Arc::clone),
            view: PluginView {
                plugin: PluginId::parse(&target.key).ok()?,
                settings: settings.clone(),
                place: None,
            },
            seen: None,
            drawer: Drawer::new("openrecord-plugin-text", TEXT_FAILED.reason()),
            next_text: None,
            drawing_wanted: false,
            problem: None,
        })
    }

    /// It is shown at `place`.
    pub(super) const fn place(&mut self, place: PluginPlace) {
        self.view.place = Some(place);
    }

    /// Why nothing is shown, if the plugin is why.
    pub(super) fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// Ask for the picture of `now` and take what the plugin shows into
    /// `frame`; `true` when that or the problem changed.
    pub(super) fn poll(&mut self, now: Timestamp, frame: &mut Option<VideoFrame>) -> bool {
        let time = u64::try_from(now.as_nanos().unwrap_or(0)).unwrap_or(0);
        self.pictures.want(&self.view, Duration::from_nanos(time));
        let mut changed = self.take_text(frame);
        let (revision, shown) = self.pictures.shown(&self.view);
        if self.seen != Some(revision) {
            self.seen = Some(revision);
            self.next_text = None;
            self.problem = None;
            // A text being drawn is shown even if another came since: one
            // that changes fast is seen changing.
            self.drawing_wanted &= matches!(shown, PluginPicture::Text(_));
            match shown {
                PluginPicture::NotRunning => {
                    *frame = None;
                    self.problem = Some(PluginSourceProblem::NotRunning.reason().into());
                }
                PluginPicture::Nothing => *frame = None,
                PluginPicture::Frame(picture) => *frame = Some(picture),
                // The picture before stays until the text is drawn.
                PluginPicture::Text(text) => self.next_text = Some(text),
            }
            changed = true;
        }
        if !self.drawer.busy() {
            if let Some(text) = self.next_text.take() {
                self.draw(&text);
            }
        }
        changed
    }

    /// Take the text drawn since the last poll, if one was and it is
    /// still the one to show.
    fn take_text(&mut self, frame: &mut Option<VideoFrame>) -> bool {
        let Some(drawing) = self.drawer.take() else {
            return false;
        };
        if !std::mem::take(&mut self.drawing_wanted) {
            return false;
        }
        match drawing {
            Ok(picture) => *frame = Some(picture),
            Err(reason) => {
                *frame = None;
                self.problem = Some(reason);
            }
        }
        true
    }

    fn draw(&mut self, text: &str) {
        let Some(rasterizer) = self.text.clone() else {
            self.problem = Some(TEXT_FAILED.reason().into());
            return;
        };
        let layout = TextLayout {
            text: text.to_owned(),
            size_px: TEXT_SIZE_PX,
            rgba: DEFAULT_TEXT_RGBA,
            align: TextAlign::Left,
            outline: Some(TEXT_OUTLINE),
        };
        match self.drawer.draw(move || rasterizer.rasterize(&layout)) {
            Ok(()) => self.drawing_wanted = true,
            Err(reason) => self.problem = Some(reason),
        }
    }
}
