//! The menu of a network source (ADR-0304) in GPUI's test window: its
//! address is typed on its row and never shown whole.

use std::sync::Arc;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext};
use openrecord_application::in_memory::InMemorySceneRepository;
use openrecord_application::services::scene::SceneService;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::source::{SourceKind, SourceKindTag};

use super::menus::{Command, MenuAnchor, MenuKind, MenuLine};
use super::{demo, model, RenameTarget, ScenesRail};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::selection::ItemOn;
use crate::views::production::ProductionView;

/// "Main camera", the active sample scene.
const MAIN_CAMERA: SceneId = SceneId::from_raw(20);

struct Rig {
    service: Arc<SceneService>,
    source: SourceId,
    item: SceneItemId,
    rail: Entity<ScenesRail>,
    cx: VisualTestContext,
    // Kept for the window's lifetime.
    _app: TestAppContext,
}

impl Rig {
    fn new(tag: SourceKindTag) -> Self {
        let repository = Arc::new(InMemorySceneRepository::with(demo::sample()));
        let service = Arc::new(SceneService::new(repository).expect("the sample scenes load"));
        let (source, item) = service
            .add_source(MAIN_CAMERA, tag.default_kind(), Some("Live"))
            .unwrap();
        let mut services = UiServices::in_memory();
        services.scenes.service = Arc::clone(&service);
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
        let rail = view.read_with(&cx, |view, _| view.scenes.clone());
        Self {
            service,
            source,
            item,
            rail,
            cx,
            _app: app,
        }
    }

    fn run(&mut self, command: Command) {
        self.rail.update_in(&mut self.cx, |rail, window, cx| {
            rail.run_command(command, window, cx);
        });
        self.cx.run_until_parked();
    }

    /// Open the item's menu and read its entries with their hints.
    fn menu(&mut self) -> Vec<String> {
        let item = self.item;
        self.rail.update_in(&mut self.cx, |rail, _, cx| {
            let focus = cx.focus_handle();
            rail.open_menu(
                MenuKind::Item(ItemOn::pc(item)),
                MenuAnchor::Element,
                focus,
                cx,
            );
        });
        self.cx.run_until_parked();
        self.rail.read_with(&self.cx, |rail, _| {
            rail.menu_lines(MenuKind::Item(ItemOn::pc(item)))
                .into_iter()
                .filter_map(|line| match line {
                    MenuLine::Entry(entry) => Some(match entry.hint {
                        Some(hint) => format!("{} [{hint}]", entry.label),
                        None => entry.label,
                    }),
                    MenuLine::Caption(caption) => Some(format!("({caption})")),
                    _ => None,
                })
                .collect()
        })
    }

    fn kind(&self) -> SourceKind {
        self.service
            .snapshot()
            .source(self.source)
            .unwrap()
            .kind
            .clone()
    }

    fn network(&self) -> Option<String> {
        match self.kind() {
            SourceKind::Network(network) => network.address,
            other => panic!("a network source, not {other:?}"),
        }
    }
}

#[test]
fn an_address_is_typed_on_the_row_and_shown_without_its_token() {
    let mut rig = Rig::new(SourceKindTag::Network);
    assert!(rig.menu().contains(&"(No address typed.)".to_owned()));
    let type_in = |rig: &mut Rig, address: &str| {
        rig.run(Command::EditText(ItemOn::pc(rig.item)));
        let address = address.to_owned();
        rig.rail.update(&mut rig.cx, |rail, cx| {
            let rename = rail.rename.as_ref().expect("the field is open");
            assert!(matches!(rename.target, RenameTarget::Text(..)));
            rename
                .input
                .clone()
                .update(cx, |input, cx| input.set_text(&address, cx));
            rail.commit_rename(true, cx);
        });
        rig.cx.run_until_parked();
    };
    type_in(&mut rig, " http://192.168.1.20:8080/live.ts?token=secret ");
    assert_eq!(
        rig.network().as_deref(),
        Some("http://192.168.1.20:8080/live.ts?token=secret")
    );
    let menu = rig.menu();
    assert!(menu.contains(&"(192.168.1.20:8080)".to_owned()), "{menu:?}");
    assert!(menu.iter().all(|line| !line.contains("secret")));
    assert_eq!(
        model::source_caption(&rig.kind()),
        "Network stream · 192.168.1.20:8080"
    );

    // An address that cannot be read keeps the field open, and why.
    type_in(&mut rig, "file:///C:/private.mp4");
    let error = rig.rail.read_with(&rig.cx, |rail, _| {
        rail.rename.as_ref().and_then(|rename| rename.error.clone())
    });
    assert!(error.unwrap().contains("http://"));
    rig.rail.update(&mut rig.cx, ScenesRail::cancel_rename);
    assert!(rig.network().unwrap().ends_with("token=secret"));
    // Emptied, it reads nothing.
    type_in(&mut rig, "");
    assert_eq!(rig.network(), None);
}
