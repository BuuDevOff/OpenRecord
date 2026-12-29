//! A browser source's settings in its item's menu (ADR-0313): its page, a
//! web address typed on the item's row or a local file chosen in the
//! system dialog, its size, its pictures per second and its custom style
//! sheet; then Reload and the switch of every browser source.
//!
//! An address can hold a private token: the menu and the source list show
//! its site only, and only the field that edits it shows the rest.

use std::path::PathBuf;

use gpui::Context;
use openrecord_application::ports::browser_page::PageProblem;
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{ItemContent, SceneCollection, SceneError, SourceProblem};
use openrecord_domain::source::browser::{MAX_ADDRESS_BYTES, MAX_CSS_BYTES};
use openrecord_domain::source::{BrowserPage, BrowserProblem, BrowserSource, SourceKind};

use super::menus::{entry, hinted, Command, MenuLine};
use super::source_settings::{escape_text, unescape_text};
use super::{Pane, ScenesRail};
use crate::locale::{current, fill, service_words, text, Key, Language};
use crate::native::file_dialog::{pick_path, OpenRequest, Picked};
use crate::views::production::selection::ItemOn;

/// The frame rates the menu steps through, with their text.
const RATES: [(u32, &str); 5] = [(5, "5"), (10, "10"), (15, "15"), (30, "30"), (60, "60")];

/// A setting typed in a field on the item's row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PageField {
    /// The web address.
    Address,
    /// The width and the height.
    Size,
    /// The custom style sheet, in one line.
    Css,
}

impl PageField {
    /// Every field.
    pub(super) const ALL: [Self; 3] = [Self::Address, Self::Size, Self::Css];

    /// What the field is for: its placeholder and its accessible name.
    pub(super) const fn label(self) -> Key {
        match self {
            Self::Address => Key::BrowserAddressField,
            Self::Size => Key::BrowserSizeField,
            Self::Css => Key::BrowserCssField,
        }
    }

    /// Bytes the field accepts: more than the setting, so an over-long
    /// paste is reported rather than cut short.
    pub(super) const fn bytes(self) -> usize {
        match self {
            Self::Address => MAX_ADDRESS_BYTES * 2,
            Self::Size => 64,
            // Every character may be a written line break.
            Self::Css => MAX_CSS_BYTES * 2 + 1024,
        }
    }

    /// The setting as the field shows it.
    fn shown(self, browser: &BrowserSource) -> String {
        match self {
            Self::Address => match &browser.page {
                Some(BrowserPage::Address(address)) => address.clone(),
                Some(BrowserPage::File(_)) | None => String::new(),
            },
            Self::Size => format!("{}×{}", browser.size.width, browser.size.height),
            Self::Css => escape_text(&browser.css),
        }
    }

    /// `browser` with what was typed; the reason when it is refused.
    fn typed(self, browser: &BrowserSource, typed: &str) -> Result<BrowserSource, BrowserProblem> {
        let mut edited = browser.clone();
        match self {
            // Emptied, or left empty under a local page: nothing to open.
            Self::Address if typed.trim().is_empty() => {
                if matches!(browser.page, Some(BrowserPage::Address(_))) {
                    edited.page = None;
                }
            }
            Self::Address => edited.page = Some(BrowserPage::from_typed(typed)?),
            Self::Size => edited.size = parse_size(typed).ok_or(BrowserProblem::Size)?,
            Self::Css => edited.css = unescape_text(typed),
        }
        match edited.problem() {
            None => Ok(edited),
            Some(problem) => Err(problem),
        }
    }
}

/// The size `typed` as two numbers with anything else between them.
fn parse_size(typed: &str) -> Option<Size> {
    let mut sides = typed
        .split(|c: char| !c.is_ascii_digit())
        .filter(|side| !side.is_empty())
        .map(str::parse);
    match (sides.next()?, sides.next()?, sides.next()) {
        (Ok(width), Ok(height), None) => Some(Size::new(width, height)),
        _ => None,
    }
}

/// The settings lines of the browser source `source`, which `item` shows,
/// in the language of the moment.
pub(super) fn browser_lines(
    source: SourceId,
    item: ItemOn,
    browser: &BrowserSource,
) -> Vec<MenuLine> {
    let language = current();
    let say = |key| text(key, language);
    let size = [
        ("width", &*browser.size.width.to_string()),
        ("height", &*browser.size.height.to_string()),
    ];
    let page = browser.page.as_ref().map_or_else(
        || say(Key::BrowserNoPage).to_owned(),
        |page| page.short_name().to_owned(),
    );
    let field = |key, field| entry(say(key), &[], Command::EditPageField(item, field));
    vec![
        MenuLine::Caption(page),
        field(Key::BrowserAddress, PageField::Address),
        entry(say(Key::BrowserFile), &[], Command::ChoosePageFile(source)),
        MenuLine::Caption(fill(Key::WidgetSizeCaption, language, &size)),
        field(Key::BrowserSize, PageField::Size),
        hinted(
            entry(
                say(Key::BrowserFps),
                &[],
                Command::PageRate(source, next_rate(browser.fps)),
            ),
            RATES
                .iter()
                .find(|(rate, _)| *rate == browser.fps)
                .map(|(_, text)| *text),
        ),
        field(Key::BrowserCss, PageField::Css),
        MenuLine::Caption(say(Key::BrowserMuted).to_owned()),
    ]
}

/// The rate after `now` in the menu's list, the first after the last.
fn next_rate(now: u32) -> u32 {
    RATES
        .iter()
        .map(|(rate, _)| *rate)
        .find(|rate| *rate > now)
        .unwrap_or(RATES[0].0)
}

/// Why a browser setting was refused, as the rail says it.
pub(super) fn refusal(problem: BrowserProblem, language: Language) -> &'static str {
    let key = match problem {
        BrowserProblem::Scheme => Key::BrowserRefusedScheme,
        BrowserProblem::Address => Key::BrowserRefusedAddress,
        BrowserProblem::AddressTooLong => Key::BrowserRefusedLong,
        BrowserProblem::File => Key::BrowserRefusedFile,
        BrowserProblem::Size => Key::BrowserRefusedSize,
        BrowserProblem::FrameRate => Key::BrowserRefusedFps,
        BrowserProblem::Css => Key::BrowserRefusedCss,
    };
    text(key, language)
}

/// The sentence of a page's problem in the language of the moment, when
/// `reason` is one.
pub(super) fn page_reason(reason: &str) -> Option<&'static str> {
    let key = match PageProblem::of_reason(reason)? {
        PageProblem::NoPage => Key::PageNoPage,
        PageProblem::NotInThisBuild => Key::PageNotInThisBuild,
        PageProblem::TurnedOff => Key::PageTurnedOff,
        PageProblem::RuntimeMissing if cfg!(target_os = "linux") => Key::PageBrowserMissing,
        PageProblem::RuntimeMissing => Key::PageRuntimeMissing,
        PageProblem::NotLoaded => Key::PageNotLoaded,
        PageProblem::FileMissing => Key::PageFileMissing,
        PageProblem::Stopped => Key::PageStopped,
        PageProblem::StoppedTooOften => Key::PageStoppedTooOften,
        PageProblem::TooMuchMemory => Key::PageTooMuchMemory,
        PageProblem::Failed => Key::PageNotOpened,
    };
    Some(text(key, current()))
}

/// The browser source `item` of `scene` shows, and its settings.
fn browser_of(
    collection: &SceneCollection,
    scene: SceneId,
    item: SceneItemId,
) -> Option<(SourceId, &BrowserSource)> {
    let ItemContent::Source(source) = collection.item(scene, item)?.content else {
        return None;
    };
    match &collection.source(source)?.kind {
        SourceKind::Browser(browser) => Some((source, browser)),
        _ => None,
    }
}

impl ScenesRail {
    /// What `field` holds before it is edited, if `item` shows a browser
    /// source.
    pub(super) fn page_field_text(
        &self,
        scene: SceneId,
        item: SceneItemId,
        field: PageField,
    ) -> Option<String> {
        browser_of(&self.snapshot, scene, item).map(|(_, browser)| field.shown(browser))
    }

    /// Save what was typed in `field`, as one undo step.
    pub(super) fn set_page_field(
        &mut self,
        scene: SceneId,
        item: SceneItemId,
        field: PageField,
        typed: &str,
    ) -> Result<(), SceneError> {
        let Some((source, browser)) = browser_of(&self.snapshot, scene, item) else {
            return Ok(());
        };
        let edited = field
            .typed(browser, typed)
            .map_err(|problem| SceneError::InvalidSource(SourceProblem::Browser(problem)))?;
        if edited == *browser {
            return Ok(());
        }
        self.service()
            .set_source_kind(source, SourceKind::Browser(edited), None)
    }

    /// Reload and the switch, at the top of a browser source's menu;
    /// nothing where this build has no browser sources.
    pub(super) fn page_lines(&self, item: ItemOn) -> Vec<MenuLine> {
        let (Some(pages), Some(scene)) = (&self.browser_pages, self.scene_id_on(item.canvas))
        else {
            return Vec::new();
        };
        let Some((source, browser)) = browser_of(&self.snapshot, scene, item.id) else {
            return Vec::new();
        };
        let say = |key| text(key, current());
        let on = pages.is_on();
        let mut lines = Vec::new();
        if on && browser.page.is_some() {
            lines.push(entry(
                say(Key::BrowserReload),
                &[],
                Command::ReloadPage(source),
            ));
        }
        lines.push(hinted(
            entry(
                say(Key::BrowserSwitch),
                &[],
                Command::TurnBrowserSources(!on),
            ),
            Some(say(if on { Key::WidgetOn } else { Key::WidgetOff })),
        ));
        lines.push(MenuLine::Separator);
        lines
    }

    /// Load the page of `source` again wherever it is drawn.
    pub(super) fn reload_page(&self, source: SourceId) {
        if let (Some(pages), Some(SourceKind::Browser(browser))) =
            (&self.browser_pages, self.source_kind(source))
        {
            pages.reload(&browser);
        }
    }

    /// Turn every browser source on or off.
    pub(super) fn turn_browser_sources(&mut self, on: bool, cx: &mut Context<'_, Self>) {
        let Some(pages) = self.browser_pages.clone() else {
            return;
        };
        // The pages end at once; saving the choice waits for the disk.
        cx.spawn(async move |this, cx| {
            let saved = cx
                .background_executor()
                .spawn(async move { pages.set_on(on) })
                .await;
            this.update(cx, |rail, cx| {
                if let Err(reason) = saved {
                    rail.notice = Some((Pane::Sources, service_words(&reason).into()));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Take at most `fps` pictures a second of the page of `source`.
    pub(super) fn set_page_rate(&mut self, source: SourceId, fps: u32, cx: &mut Context<'_, Self>) {
        if let Some(SourceKind::Browser(browser)) = self.source_kind(source) {
            self.set_kind(
                source,
                SourceKind::Browser(BrowserSource { fps, ..browser }),
                cx,
            );
        }
    }

    /// Ask for the local page of `source`.
    pub(super) fn choose_page_file(&mut self, source: SourceId, cx: &mut Context<'_, Self>) {
        self.pane = Pane::Sources;
        let picked = pick_path(
            OpenRequest::file(text(Key::SlideshowChoosePrompt, current())),
            cx,
        );
        let opened = self.collection.opened;
        cx.spawn(async move |this, cx| {
            let picked = picked.await;
            this.update(cx, |rail, cx| match picked {
                Picked::Chosen(_) if !rail.still_edits(opened) => {}
                Picked::Chosen(path) => rail.set_page_file(source, path, cx),
                Picked::Cancelled => {}
                Picked::Failed => {
                    rail.notice = Some((
                        Pane::Sources,
                        text(Key::SlideshowNoDialog, current()).into(),
                    ));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Open the file at `path` in `source`.
    pub(super) fn set_page_file(
        &mut self,
        source: SourceId,
        path: PathBuf,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(SourceKind::Browser(browser)) = self.source_kind(source) else {
            return;
        };
        let Ok(file) = path.into_os_string().into_string() else {
            self.notice = Some((
                Pane::Sources,
                refusal(BrowserProblem::File, current()).into(),
            ));
            cx.notify();
            return;
        };
        self.set_kind(
            source,
            SourceKind::Browser(BrowserSource {
                page: Some(BrowserPage::File(file)),
                ..browser
            }),
            cx,
        );
    }
}
