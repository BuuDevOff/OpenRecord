//! A browser source set up from its item's menu (ADR-0313): the address,
//! the size and the style sheet typed on its row, each one undo step, a
//! refused one said with its reason; Reload and the switch reach the
//! app's pages. Production runs in GPUI's test window (ADR-0040) over
//! scenes kept in memory; no page is opened and nothing is on screen.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    px, size, Entity, KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext, VisualTestContext,
};
use openrecord_application::ports::browser_page::BrowserPageControl;
use openrecord_application::services::scene::SceneService;
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::source::{BrowserPage, BrowserSource, SourceKind, SourceKindTag};

use super::browser_settings::{browser_lines, PageField};
use super::menus::{Command, MenuKind, MenuLine};
use super::{RenameTarget, ScenesRail};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::selection::ItemOn;
use crate::views::production::ProductionView;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

/// What the menu asked of the app's pages.
#[derive(Debug)]
struct FakePages(Mutex<(bool, Vec<BrowserSource>)>);

impl BrowserPageControl for FakePages {
    fn is_on(&self) -> bool {
        self.0.lock().unwrap().0
    }

    fn set_on(&self, on: bool) -> Result<(), String> {
        self.0.lock().unwrap().0 = on;
        Err("The choice was not saved (kept for this run).".into())
    }

    fn reload(&self, source: &BrowserSource) {
        self.0.lock().unwrap().1.push(source.clone());
    }
}

struct Opened {
    cx: VisualTestContext,
    rail: Entity<ScenesRail>,
    service: Arc<SceneService>,
    pages: Arc<FakePages>,
    scene: SceneId,
    source: SourceId,
    item: SceneItemId,
    // Kept for the window's lifetime.
    _app: TestAppContext,
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
    }
}

impl Opened {
    fn new() -> Self {
        let service = Arc::new(SceneService::in_memory());
        let scene = service.add_scene(Some("Main")).unwrap();
        service.set_active(scene).unwrap();
        let (source, item) = service
            .add_source(scene, SourceKindTag::Browser.default_kind(), None)
            .unwrap();
        let pages = Arc::new(FakePages(Mutex::new((true, Vec::new()))));
        let mut services = UiServices::in_memory();
        services.scenes.service = Arc::clone(&service);
        services.browser_pages = Some(Arc::clone(&pages) as _);
        let mut app = TestAppContext::single();
        app.set_global(services);
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
        let view = window
            .root(&mut app)
            .expect("the window's root is the view");
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        cx.run_until_parked();
        frames(&mut cx, 30);
        let rail = view.read_with(&cx, |view, _| view.scenes.clone());
        Self {
            cx,
            rail,
            service,
            pages,
            scene,
            source,
            item,
            _app: app,
        }
    }

    fn browser(&self) -> BrowserSource {
        match &self.service.snapshot().source(self.source).unwrap().kind {
            SourceKind::Browser(browser) => browser.clone(),
            other => panic!("a browser source, not {other:?}"),
        }
    }

    fn run(&mut self, command: Command) {
        self.rail.update_in(&mut self.cx, |rail, window, cx| {
            rail.run_command(command, window, cx);
        });
        frames(&mut self.cx, 2);
    }

    fn press(&mut self, key: &'static str) {
        let keystroke = Keystroke::parse(key).expect("a key name");
        self.cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        self.cx.simulate_event(KeyUpEvent { keystroke });
        frames(&mut self.cx, 2);
    }

    /// Open `field`, replace what it holds and press Enter.
    fn type_in(&mut self, field: PageField, typed: &str) {
        self.run(Command::EditPageField(ItemOn::pc(self.item), field));
        self.cx.simulate_input(typed);
        frames(&mut self.cx, 1);
        self.press("enter");
    }

    /// The text of the open field, and why it was refused.
    fn field(&self) -> Option<(String, Option<String>)> {
        self.rail.read_with(&self.cx, |rail, cx| {
            let rename = rail.rename.as_ref()?;
            assert!(matches!(rename.target, RenameTarget::Page(..)));
            Some((
                rename.input.read(cx).text().to_owned(),
                rename.error.as_ref().map(ToString::to_string),
            ))
        })
    }

    /// The lines of the item's menu, in words.
    fn menu(&self) -> Vec<String> {
        self.rail
            .read_with(&self.cx, |rail, _| {
                rail.menu_lines(MenuKind::Item(ItemOn::pc(self.item)))
            })
            .into_iter()
            // The name of the item, and its canvas.
            .skip(1)
            .map(|line| match line {
                MenuLine::Entry(entry) => match entry.hint {
                    Some(hint) => format!("{} [{hint}]", entry.label),
                    None => entry.label,
                },
                MenuLine::Caption(text) => format!("({text})"),
                MenuLine::Section(title) => format!("# {title}"),
                MenuLine::Separator => "---".to_owned(),
            })
            .collect()
    }
}

#[test]
fn an_address_is_typed_on_the_row_and_only_its_site_is_shown() {
    let mut o = Opened::new();
    assert!(o.menu().contains(&"(No page chosen.)".to_owned()));
    o.type_in(PageField::Address, "localhost:8080/overlay?token=secret");
    assert_eq!(o.field(), None, "Enter closes the field");
    assert_eq!(
        o.browser().page,
        Some(BrowserPage::Address(
            "http://localhost:8080/overlay?token=secret".into()
        ))
    );
    let menu = o.menu();
    assert!(menu.contains(&"(localhost:8080)".to_owned()), "{menu:?}");
    assert!(!menu.iter().any(|line| line.contains("secret")), "{menu:?}");
    let caption = super::model::item_caption(
        &o.service.snapshot(),
        o.service.snapshot().item(o.scene, o.item).unwrap(),
    );
    assert_eq!(caption, "Browser · localhost:8080");

    // What is no web address is refused with the reason, and kept open.
    o.type_in(PageField::Address, "file:///C:/secret.html");
    let (typed, reason) = o.field().expect("the field stays open");
    assert_eq!(typed, "file:///C:/secret.html");
    assert!(reason.unwrap().starts_with("Only http and https"));
    o.press("escape");
    assert_eq!(o.field(), None);

    o.service.undo().unwrap();
    assert_eq!(o.browser().page, None, "one undo step");
}

#[test]
fn the_size_the_rate_and_the_style_sheet_are_edited() {
    let mut o = Opened::new();
    o.run(Command::EditPageField(ItemOn::pc(o.item), PageField::Size));
    assert_eq!(o.field().unwrap().0, "1920×1080");
    o.press("escape");
    o.type_in(PageField::Size, "800×600");
    assert_eq!(o.browser().size, Size::new(800, 600));
    o.type_in(PageField::Size, "800");
    assert!(o.field().unwrap().1.unwrap().contains("4096"));
    o.press("escape");
    o.type_in(PageField::Css, "a {\\n color: red;\\n}");
    assert_eq!(o.browser().css, "a {\n color: red;\n}");
    assert!(o.menu().contains(&"Pictures per second [30]".to_owned()));
    o.run(Command::PageRate(o.source, 60));
    assert_eq!(o.browser().fps, 60);
    let lines = browser_lines(o.source, ItemOn::pc(o.item), &o.browser());
    assert!(
        lines
            .iter()
            .any(|line| matches!(line, MenuLine::Entry(entry)
            if entry.command == Command::PageRate(o.source, 5))),
        "the first rate after the last"
    );
}

#[test]
fn a_local_page_is_chosen_and_an_empty_address_leaves_it() {
    let mut o = Opened::new();
    let page = std::path::PathBuf::from("overlays/goal.html");
    let source = o.source;
    o.rail.update(&mut o.cx, |rail, cx| {
        rail.set_page_file(source, page, cx);
    });
    frames(&mut o.cx, 1);
    let local = Some(BrowserPage::File("overlays/goal.html".into()));
    assert_eq!(o.browser().page, local);
    o.run(Command::EditPageField(
        ItemOn::pc(o.item),
        PageField::Address,
    ));
    assert_eq!(o.field().unwrap().0, "", "a path is no address");
    o.press("enter");
    assert_eq!(o.browser().page, local);
}

#[test]
fn reload_and_the_switch_reach_the_pages() {
    let mut o = Opened::new();
    assert_eq!(o.menu()[0], "All browser sources [On]", "nothing to load");
    o.type_in(PageField::Address, "https://overlay.example/");
    assert_eq!(o.menu()[0], "Reload the page");
    o.run(Command::ReloadPage(o.source));
    assert_eq!(o.pages.0.lock().unwrap().1, [o.browser()]);

    o.run(Command::TurnBrowserSources(false));
    assert!(!o.pages.is_on());
    assert_eq!(o.menu()[0], "All browser sources [Off]");
    let notice = o.rail.read_with(&o.cx, |rail, _| {
        rail.notice.as_ref().map(|(_, text)| text.to_string())
    });
    assert_eq!(
        notice.as_deref(),
        Some("The choice was not saved (kept for this run).")
    );
}
