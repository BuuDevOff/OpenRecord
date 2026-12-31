//! The filters of plugins in the inspector (ADR-0451), in a headless
//! window: the ones installed are offered by name, one is added to the
//! item, and its card says how its plugin goes.

use std::sync::{Arc, Mutex};

use gpui::{
    div, prelude::*, px, size, Context, Entity, Modifiers, TestAppContext, VisualTestContext,
    Window,
};
use openrecord_application::ports::plugin_filters::{FilterStanding, SourceFilterOffers};
use openrecord_application::ports::plugin_sounds::{PluginSoundSource, PluginSoundState};
use openrecord_application::services::scene::SceneService;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::plugin::PluginId;
use openrecord_domain::scene::{PluginFilter, SourceFilter};
use openrecord_domain::source::SourceKindTag;

use super::plugin_filters::READ_PERIOD;
use super::SourceInspector;
use crate::locale::{say, Key};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::selection::ItemOn;

/// The plugins installed, and how each filters the source.
#[derive(Debug, Default)]
struct Offers {
    installed: Mutex<Vec<PluginSoundSource>>,
    standing: Mutex<Option<FilterStanding>>,
}

impl SourceFilterOffers for Offers {
    fn filters(&self) -> Vec<PluginSoundSource> {
        self.installed.lock().unwrap().clone()
    }

    fn standing(&self, _: SourceId, _: &PluginId) -> Option<FilterStanding> {
        *self.standing.lock().unwrap()
    }
}

struct Host(Entity<SourceInspector>);

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div().size_full().child(self.0.clone())
    }
}

struct Rig {
    cx: VisualTestContext,
    inspector: Entity<SourceInspector>,
    offers: Arc<Offers>,
    service: Arc<SceneService>,
    scene: SceneId,
    item: SceneItemId,
}

fn gray() -> PluginId {
    PluginId::parse("org.example.gray").unwrap()
}

impl Rig {
    fn open() -> Self {
        let mut app = TestAppContext::single();
        let service = Arc::new(SceneService::in_memory());
        let scene = service.add_scene(Some("Main")).unwrap();
        let color = SourceKindTag::Color.default_kind();
        let (_, item) = service.add_source(scene, color, None).unwrap();
        let offers = Arc::new(Offers::default());
        *offers.installed.lock().unwrap() = vec![PluginSoundSource {
            plugin: gray(),
            name: "Shades of gray".into(),
            state: PluginSoundState::Off,
            late: 0,
        }];
        let mut services = UiServices::in_memory();
        services.scenes.service = Arc::clone(&service);
        services.source_filters = Arc::clone(&offers) as Arc<dyn SourceFilterOffers>;
        app.set_global(services);
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        let window = app.open_window(size(px(640.0), px(900.0)), |_, cx| {
            Host(cx.new(SourceInspector::new))
        });
        let host = window.root(&mut app).unwrap();
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        let inspector = host.read_with(&cx, |host, _| host.0.clone());
        cx.update(|window, cx| {
            inspector.update(cx, |inspector, cx| {
                inspector.open(scene, ItemOn::pc(item), window, cx);
            });
        });
        let mut rig = Self {
            cx,
            inspector,
            offers,
            service,
            scene,
            item,
        };
        rig.draw();
        rig
    }

    fn draw(&mut self) {
        self.cx.run_until_parked();
        self.cx.update(Window::simulate_next_frame);
        self.cx.run_until_parked();
    }

    /// Let the plugins be read again.
    fn next_read(&mut self) {
        self.cx.executor().advance_clock(READ_PERIOD);
        self.draw();
    }

    /// The name of the first filter, and what its card says of its plugin.
    fn card(&self) -> (String, Option<String>) {
        self.inspector.read_with(&self.cx, |inspector, _| {
            let row = &inspector.shown.as_ref().unwrap().filters[0];
            let said = row.plugin.as_ref().map(ToString::to_string);
            (row.title.to_string(), said)
        })
    }

    fn chain(&self) -> Vec<SourceFilter> {
        let scenes = self.service.snapshot();
        scenes.item(self.scene, self.item).unwrap().filters.clone()
    }
}

#[test]
fn an_installed_filter_is_offered_by_name_and_its_card_follows_its_plugin() {
    let mut rig = Rig::open();
    let add = rig.cx.debug_bounds("inspector-add-plugin-0").unwrap();
    rig.cx.simulate_click(add.center(), Modifiers::none());
    rig.draw();
    assert_eq!(
        rig.chain(),
        [SourceFilter::Plugin(PluginFilter::new(gray()))]
    );
    assert!(rig.cx.debug_bounds("inspector-plugin-0").is_some());
    let said = |key| ("Shades of gray".to_owned(), Some(say(key).to_owned()));
    assert_eq!(rig.card(), said(Key::InspectPluginOff));

    let state = |rig: &Rig, state| rig.offers.installed.lock().unwrap()[0].state = state;
    state(&rig, PluginSoundState::Running);
    for (standing, key) in [
        (None, Key::InspectPluginRunning),
        (Some(FilterStanding::Filtering), Key::InspectPluginRunning),
        (Some(FilterStanding::Late), Key::InspectPluginLate),
        (
            Some(FilterStanding::Unreadable),
            Key::InspectPluginUnreadable,
        ),
    ] {
        *rig.offers.standing.lock().unwrap() = standing;
        rig.next_read();
        assert_eq!(rig.card(), said(key), "{standing:?}");
    }
    state(&rig, PluginSoundState::Stopped);
    rig.offers.installed.lock().unwrap()[0].late = 3;
    rig.next_read();
    let words = rig.card().1.unwrap();
    assert!(
        words.starts_with(say(Key::InspectPluginStopped)) && words.contains('3'),
        "{words}"
    );

    // Uninstalled, it keeps its place under its identifier.
    rig.offers.installed.lock().unwrap().clear();
    rig.next_read();
    let missing = Some(say(Key::InspectPluginMissing).to_owned());
    assert_eq!(rig.card(), ("org.example.gray".to_owned(), missing));
    assert!(rig.cx.debug_bounds("inspector-add-plugin-0").is_none());
    assert_eq!(rig.chain().len(), 1);
}
