//! What the project offers a rule: its scenes, items, filters, sounds, and
//! the other rules. Read again at each draw of the editor, so that what is
//! added meanwhile is there.

use openrecord_application::ports::automation::AnimationChoice;
use openrecord_domain::automation::{
    filter_kind, item_name, Automation, Date, FilterRef, ItemRef, SceneRef, SoundRef, SoundTarget,
};
use openrecord_domain::ids::RuleId;
use openrecord_domain::scene::{SceneCollection, SourceFilter};
use openrecord_domain::studio::StudioCanvas;

use crate::locale::{say, say_with, Key};
use crate::services::UiServices;

/// Something to choose and what the list calls it.
#[derive(Debug, Clone)]
pub(super) struct Named<T> {
    pub name: String,
    pub value: T,
}

/// All of it.
#[derive(Debug, Clone, Default)]
pub(super) struct Choices {
    pub scenes: Vec<Named<SceneRef>>,
    pub items: Vec<Named<ItemRef>>,
    /// Each filter and its settings now.
    pub filters: Vec<Named<(FilterRef, SourceFilter)>>,
    pub sounds: Vec<Named<SoundRef>>,
    pub rules: Vec<Named<RuleId>>,
    pub variables: Vec<String>,
    pub animations: Vec<AnimationChoice>,
    /// The lengths of the shorter clips, in seconds; empty when no clip can
    /// be saved.
    pub clips: Vec<u32>,
    /// Whether clips can be saved.
    pub saves_clips: bool,
    /// Whether this system tells its programs.
    pub programs: bool,
    /// Whether plugins tell events.
    pub plugin_events: bool,
    /// The date today, for a new check of the date.
    pub today: Option<Date>,
}

impl Choices {
    /// What `services` offer the rule `edited` of `rules`.
    pub(super) fn of(services: &UiServices, rules: &Automation, edited: RuleId) -> Self {
        let collection = services.scenes.service.snapshot();
        let automation = services.automation.service.as_ref();
        let saves_clips = services.media.replay.is_some();
        let mut choices = Self {
            scenes: collection
                .scenes()
                .iter()
                .filter_map(|scene| SceneRef::of(&collection, scene.id))
                .map(|scene| Named {
                    name: scene.name.clone(),
                    value: scene,
                })
                .collect(),
            sounds: sounds(services),
            rules: rules
                .rules
                .iter()
                .filter(|rule| rule.id != edited)
                .map(|rule| Named {
                    name: rule.name.clone(),
                    value: rule.id,
                })
                .collect(),
            variables: rules.variables.iter().map(|v| v.name.clone()).collect(),
            animations: automation.map_or_else(Vec::new, |service| service.actions().animations()),
            clips: if saves_clips {
                services
                    .preferences
                    .clip_preferences()
                    .unwrap_or_default()
                    .lengths
                    .to_vec()
            } else {
                Vec::new()
            },
            saves_clips,
            programs: automation.is_some_and(|service| service.programs().is_available()),
            plugin_events: automation.is_some_and(|service| service.has_plugin_events()),
            today: automation.map(|service| service.moment().date),
            ..Self::default()
        };
        choices.add_items(&collection);
        choices
    }

    /// Every item, named after its scene, and its filters.
    fn add_items(&mut self, collection: &SceneCollection) {
        for scene in collection.scenes() {
            for item in scene.walk() {
                let Some(value) = ItemRef::of(collection, scene.id, item.id) else {
                    continue;
                };
                let mut own = item_name(collection, item);
                if own.is_empty() {
                    say(Key::AutomationGroupItem).clone_into(&mut own);
                }
                if scene.canvas_of(item.id) == Some(StudioCanvas::Mobile) {
                    own = say_with(Key::AutomationOnMobile, &[("name", &own)]);
                }
                let name = format!("{} › {own}", scene.name);
                for (place, filter) in item.filters.iter().enumerate() {
                    let filter_ref = FilterRef {
                        item: value.clone(),
                        place,
                        kind: filter_kind(filter),
                    };
                    self.filters.push(Named {
                        name: format!("{name} › {}. {}", place + 1, filter_name(filter)),
                        value: (filter_ref, filter.clone()),
                    });
                }
                self.items.push(Named { name, value });
            }
        }
    }
}

/// What the user calls the kind of `filter`.
fn filter_name(filter: &SourceFilter) -> String {
    match filter {
        SourceFilter::ColorCorrection(_) => say(Key::AutomationColorCorrection).to_owned(),
        SourceFilter::ChromaKey(_) => say(Key::AutomationChromaKey).to_owned(),
        SourceFilter::ImageMask(_) => say(Key::AutomationImageMask).to_owned(),
        SourceFilter::Plugin(made) => made.plugin.to_string(),
    }
}

/// The inputs, the buses and the tracks of the mixer.
fn sounds(services: &UiServices) -> Vec<Named<SoundRef>> {
    let Some(routing) = &services.audio.routing else {
        return Vec::new();
    };
    let document = routing.document();
    let named = |target, name: &String| Named {
        name: name.clone(),
        value: SoundRef {
            target,
            name: name.clone(),
        },
    };
    let inputs = document.inputs.iter();
    let buses = document.buses.iter();
    let tracks = document.tracks.iter();
    inputs
        .map(|input| named(SoundTarget::Input(input.id), &input.name))
        .chain(buses.map(|bus| named(SoundTarget::Bus(bus.id), &bus.name)))
        .chain(tracks.map(|track| named(SoundTarget::Track(track.id), &track.name)))
        .collect()
}
