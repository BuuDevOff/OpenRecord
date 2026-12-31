//! The block "Layers over all scenes" at the end of the Scenes panel (ADR-0464): the
//! scenes shown in front of whatever is on air, the front one first, each
//! with its switch, and under the one opened how it comes and goes, where it
//! shows and the scenes it leaves out.
//!
//! Without a layer the block takes no room: the menu of a scene and the one
//! of the panel make the first layer.
//!
//! Every change goes to the scene service, so it lands in the undo history
//! and the rail saves it. On a layer, the shortcuts of the rail that move,
//! remove and open the menu act on that layer.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    div, prelude::*, AnyElement, Context, Div, EventEmitter, Role, SharedString, Stateful, Task,
    Window,
};
use openrecord_application::services::scene::SceneService;
use openrecord_domain::ids::SceneId;
use openrecord_domain::scene::{
    LayerTransitionKind, SceneCollection, SceneError, SceneLayer, MAX_LAYERS,
};
use openrecord_domain::studio::StudioCanvas;

use super::keys::{Duplicate, MoveDown, MoveUp, OpenMenu, Remove};
use super::model::describe;
use super::widgets::{
    caption, error_line, flag_button, ICON, ROW_BUTTON, ROW_GAP, SCENE_ROW_HEIGHT,
};
use crate::components::{
    chevron, field, ghost_button, kept_focus, segmented, tab_stop, toggle, FieldMessage, IconName,
    OnChange, SWITCH_RADIUS,
};
use crate::locale::{say, say_with, Key};
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::production::layout::panel_header;

/// How long a layer may take to come and go, as offered, in milliseconds.
const DURATIONS: [(u32, Key); 4] = [
    (150, Key::LayersDuration150),
    (300, Key::LayersDuration300),
    (600, Key::LayersDuration600),
    (1_000, Key::LayersDuration1000),
];

/// The edges a layer slides through.
const EDGES: [(LayerTransitionKind, Key); 4] = [
    (LayerTransitionKind::SlideLeft, Key::LayersFromLeft),
    (LayerTransitionKind::SlideRight, Key::LayersFromRight),
    (LayerTransitionKind::SlideTop, Key::LayersFromTop),
    (LayerTransitionKind::SlideBottom, Key::LayersFromBottom),
];

/// The user asked to arrange the scene a layer shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct OpenLayerScene(pub SceneId);

/// What a button under the settings of a layer does.
type Act = fn(&mut LayersPanel, SceneId, &mut Context<'_, LayersPanel>);

/// Where a layer shows or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Pc,
    Mobile,
    Recording,
    Stream,
}

impl Place {
    const CANVASES: [Self; 2] = [Self::Pc, Self::Mobile];
    const OUTPUTS: [Self; 2] = [Self::Recording, Self::Stream];

    const fn name(self) -> Key {
        match self {
            Self::Pc => Key::LayersOnPc,
            Self::Mobile => Key::LayersOnMobile,
            Self::Recording => Key::LayersInRecording,
            Self::Stream => Key::LayersInStream,
        }
    }

    const fn id(self) -> &'static str {
        match self {
            Self::Pc => "layer-on-pc",
            Self::Mobile => "layer-on-mobile",
            Self::Recording => "layer-in-recording",
            Self::Stream => "layer-in-stream",
        }
    }

    fn of(self, layer: &mut SceneLayer) -> &mut bool {
        match self {
            Self::Pc => &mut layer.on_pc,
            Self::Mobile => &mut layer.on_mobile,
            Self::Recording => &mut layer.in_recording,
            Self::Stream => &mut layer.in_stream,
        }
    }
}

/// In a few words where `layer` shows, when that is not everywhere.
fn where_it_shows(layer: &SceneLayer) -> Option<Key> {
    let canvases = (layer.on_pc, layer.on_mobile);
    let outputs = (layer.in_recording, layer.in_stream);
    match (canvases, outputs) {
        ((false, false), _) | (_, (false, false)) => Some(Key::LayersNowhere),
        ((true, true), (true, true)) => None,
        ((true, true), (true, false)) => Some(Key::LayersRecordingOnly),
        ((true, true), (false, true)) => Some(Key::LayersStreamOnly),
        ((true, false), (true, true)) => Some(Key::LayersPcOnly),
        ((false, true), (true, true)) => Some(Key::LayersMobileOnly),
        _ => Some(Key::LayersLimited),
    }
}

/// The block. See the module documentation.
pub(super) struct LayersPanel {
    service: Arc<SceneService>,
    snapshot: Arc<SceneCollection>,
    /// The layer whose settings are shown.
    open: Option<SceneId>,
    /// Whether the scenes that can become a layer are listed.
    adding: bool,
    /// Why the last change was refused.
    notice: Option<SharedString>,
    _watch: Task<()>,
}

impl EventEmitter<OpenLayerScene> for LayersPanel {}

impl LayersPanel {
    pub(super) fn new(service: Arc<SceneService>, cx: &mut Context<'_, Self>) -> Self {
        let mut subscription = service.subscribe();
        let watch = cx.spawn(async move |this, cx| {
            while subscription.changed().await.is_some() {
                if this.update(cx, Self::sync).is_err() {
                    break;
                }
            }
        });
        Self {
            snapshot: service.snapshot(),
            service,
            open: None,
            adding: false,
            notice: None,
            _watch: watch,
        }
    }

    /// Read the scenes again; a change that is not of them draws nothing.
    fn sync(&mut self, cx: &mut Context<'_, Self>) {
        let now = self.service.snapshot();
        let names = |collection: &SceneCollection| -> Vec<(SceneId, String)> {
            let scenes = collection.scenes().iter();
            scenes.map(|scene| (scene.id, scene.name.clone())).collect()
        };
        let same = self.snapshot.layers() == now.layers() && names(&self.snapshot) == names(&now);
        self.snapshot = now;
        if self.open.is_some_and(|open| self.layer(open).is_none()) {
            self.open = None;
        }
        if !same {
            cx.notify();
        }
    }

    /// Whether it shows more than its layers, and so needs room.
    pub(super) const fn is_expanded(&self) -> bool {
        self.open.is_some() || self.adding
    }

    fn layer(&self, scene: SceneId) -> Option<&SceneLayer> {
        self.snapshot.layer(scene)
    }

    fn name(&self, scene: SceneId) -> String {
        let found = self.snapshot.scene(scene);
        found.map_or_default(|scene| scene.name.clone())
    }

    /// Keep what a change came to: why it was refused, or nothing.
    fn done<T>(&mut self, result: Result<T, SceneError>, cx: &mut Context<'_, Self>) -> Option<T> {
        self.sync(cx);
        cx.notify();
        match result {
            Ok(value) => {
                self.notice = None;
                Some(value)
            }
            Err(error) => {
                self.notice = Some(describe(&error).into());
                None
            }
        }
    }

    /// List the scenes that can become a layer.
    pub(super) fn offer(&mut self, cx: &mut Context<'_, Self>) {
        self.adding = true;
        cx.notify();
    }

    /// Whether there is nothing to show: no layer, and none being added.
    pub(super) fn is_empty(&self) -> bool {
        self.snapshot.layers().is_empty() && !self.adding && self.notice.is_none()
    }

    /// Make `scene` a layer over the others, or no more.
    pub(super) fn show_over(&mut self, scene: SceneId, over: bool, cx: &mut Context<'_, Self>) {
        if over {
            self.add(Some(scene), cx);
        } else {
            self.remove(scene, cx);
        }
    }

    pub(super) fn add(&mut self, scene: Option<SceneId>, cx: &mut Context<'_, Self>) {
        let result = match scene {
            Some(scene) => self.service.add_layer(scene).map(|()| scene),
            None => self.service.add_layer_scene(say(Key::LayersNewName)),
        };
        if let Some(scene) = self.done(result, cx) {
            self.adding = false;
            self.open = Some(scene);
        }
    }

    pub(super) fn remove(&mut self, scene: SceneId, cx: &mut Context<'_, Self>) {
        let result = self.service.remove_layer(scene);
        self.done(result, cx);
    }

    fn show(&mut self, scene: SceneId, visible: bool, cx: &mut Context<'_, Self>) {
        let result = self.service.set_layer_visible(scene, visible);
        self.done(result, cx);
    }

    /// Move the layer one place to the front, or to the back.
    fn step(&mut self, scene: SceneId, forward: bool, cx: &mut Context<'_, Self>) {
        let layers = self.snapshot.layers();
        let Some(at) = layers.iter().position(|layer| layer.scene == scene) else {
            return;
        };
        let to = if forward {
            Some(at + 1).filter(|to| *to < layers.len())
        } else {
            at.checked_sub(1)
        };
        if let Some(to) = to {
            let result = self.service.move_layer(scene, to);
            self.done(result, cx);
        }
    }

    /// Change the settings of the layer of `scene`.
    fn edit(
        &mut self,
        scene: SceneId,
        change: impl FnOnce(&mut SceneLayer),
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(mut layer) = self.layer(scene).cloned() {
            change(&mut layer);
            let result = self.service.edit_layer(layer, None);
            self.done(result, cx);
        }
    }

    fn toggle_settings(&mut self, scene: SceneId, cx: &mut Context<'_, Self>) {
        self.open = (self.open != Some(scene)).then_some(scene);
        cx.notify();
    }

    fn header(&self, palette: &Palette, window: &mut Window, cx: &mut Context<'_, Self>) -> Div {
        let full = self.snapshot.layers().len() >= MAX_LAYERS;
        let mut add = ghost_button("layers-add", self.adding, full, palette)
            .role(Role::Button)
            .aria_label(say(Key::LayersAddName))
            .aria_expanded(self.adding)
            .child(say(Key::RailAdd));
        if !full {
            add = add.on_click(cx.listener(|panel, _, _, cx| {
                panel.adding = !panel.adding;
                cx.notify();
            }));
        }
        #[cfg(test)]
        let add = add.debug_selector(|| "layers-add".to_owned());
        panel_header(say(Key::LayersTitle), palette).child(tab_stop(
            add,
            "layers-add",
            radius::SM,
            palette,
            window,
            cx,
        ))
    }

    /// The scenes that can become a layer, and a new one.
    fn choices(
        &self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let free = self.snapshot.scenes().iter();
        let free = free.filter(|scene| self.layer(scene.id).is_none());
        let choices = std::iter::once((None, say(Key::LayersNewScene).to_owned()))
            .chain(free.map(|scene| (Some(scene.id), scene.name.clone())));
        let mut list = div()
            .id("layers-choices")
            .role(Role::Group)
            .aria_label(say(Key::LayersAddName))
            .flex()
            .flex_col()
            .gap(px(ROW_GAP));
        for (scene, name) in choices {
            let key = scene.map_or(0, SceneId::get);
            let choice = ghost_button(("layers-choice", key), false, false, palette)
                .role(Role::Button)
                .aria_label(say_with(Key::LayersAddScene, &[("name", &name)]))
                .on_click(cx.listener(move |panel, _, _, cx| panel.add(scene, cx)))
                .child(div().min_w(px(0.0)).truncate().child(name));
            #[cfg(test)]
            let choice = choice.debug_selector(move || format!("layers-choice-{key}"));
            list = list.child(tab_stop(
                choice,
                ("layers-choice", key),
                radius::SM,
                palette,
                window,
                cx,
            ));
        }
        list
    }

    /// The line of a layer: its switch, its name, where it shows, and what
    /// opens its settings.
    fn row(
        &self,
        layer: &SceneLayer,
        (at, count): (usize, usize),
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let (scene, visible) = (layer.scene, layer.visible);
        let key = scene.get();
        let name = self.name(scene);
        let (eye, color) = if visible {
            (IconName::Eye, palette.text_muted)
        } else {
            (IconName::EyeOff, palette.text_faint)
        };
        let said = [("name", name.as_str())];
        let switch = flag_button(
            ("layer-switch", key),
            eye,
            color,
            say_with(Key::LayersShow, &said),
            visible,
            palette,
        )
        .on_click(cx.listener(move |panel, _, _, cx| panel.show(scene, !visible, cx)));
        let open = self.open == Some(scene);
        let settings = div()
            .id(("layer-settings", key))
            .role(Role::Button)
            .aria_label(say_with(Key::LayersSettings, &said))
            .aria_expanded(open)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(ROW_BUTTON))
            .rounded(px(radius::SM))
            .border_1()
            .border_color(gpui::transparent_black())
            .cursor_pointer()
            .on_click(cx.listener(move |panel, _, _, cx| panel.toggle_settings(scene, cx)))
            .child(chevron(open, ICON, palette.text_muted));
        #[cfg(test)]
        let (switch, settings) = (
            switch.debug_selector(move || format!("layer-switch-{key}")),
            settings.debug_selector(move || format!("layer-settings-{key}")),
        );
        let meta = where_it_shows(layer).map(|key| caption(say(key), palette));
        let color = if visible {
            palette.text
        } else {
            palette.text_faint
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing::XS))
            .h(px(SCENE_ROW_HEIGHT))
            .text_size(px(font_size::BODY))
            .text_color(color)
            .child(tab_stop(
                switch,
                ("layer-switch", key),
                radius::SM,
                palette,
                window,
                cx,
            ))
            .child(
                div()
                    .id(("layer-name", key))
                    .aria_position_in_set(at + 1)
                    .aria_size_of_set(count)
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .child(name),
            )
            .children(meta)
            .child(tab_stop(
                settings,
                ("layer-settings", key),
                radius::SM,
                palette,
                window,
                cx,
            ))
    }

    /// A choice among `labels`, `selected` being the one in use.
    fn choice(
        (id, name): (&'static str, Key),
        labels: &[SharedString],
        selected: usize,
        pick: impl Fn(&mut Self, usize, &mut Context<'_, Self>) + 'static,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let focus = kept_focus(id, window, cx);
        let ringed = focus.is_focused(window) && window.last_input_was_keyboard();
        let panel = cx.weak_entity();
        let on_select: OnChange<usize> = Rc::new(move |index, _, cx| {
            // The panel goes away only with its rail.
            let _ = panel.update(cx, |panel, cx| pick(panel, index, cx));
        });
        let control = segmented(id, labels, selected, &focus, ringed, palette, &on_select)
            .aria_label(say(name));
        field(say(name), control, FieldMessage::None, palette)
            .flex_none()
            .debug_selector(move || id.to_owned())
    }

    /// How `layer` comes and goes.
    fn transition(
        layer: &SceneLayer,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Vec<Div> {
        use LayerTransitionKind as Kind;
        let scene = layer.scene;
        let slides = EDGES.iter().position(|(kind, _)| *kind == layer.transition);
        let selected = match layer.transition {
            Kind::Cut => 0,
            Kind::Fade => 1,
            _ => 2,
        };
        let words = |keys: &[Key]| -> Vec<SharedString> {
            keys.iter().map(|key| say(*key).into()).collect()
        };
        let mut controls = vec![Self::choice(
            ("layer-transition", Key::LayersTransition),
            &words(&[Key::StudioKindCut, Key::StudioKindFade, Key::LayersSlide]),
            selected,
            move |panel, index, cx| {
                let kind = [Kind::Cut, Kind::Fade, Kind::SlideLeft][index.min(2)];
                panel.edit(scene, |layer| layer.transition = kind, cx);
            },
            palette,
            window,
            cx,
        )];
        if let Some(selected) = slides {
            controls.push(Self::choice(
                ("layer-edge", Key::LayersFrom),
                &words(&EDGES.map(|(_, key)| key)),
                selected,
                move |panel, index, cx| {
                    if let Some((kind, _)) = EDGES.get(index) {
                        panel.edit(scene, |layer| layer.transition = *kind, cx);
                    }
                },
                palette,
                window,
                cx,
            ));
        }
        if layer.transition != Kind::Cut {
            let duration = layer.duration_ms;
            let selected = DURATIONS.iter().position(|(ms, _)| *ms == duration);
            controls.push(Self::choice(
                ("layer-duration", Key::StudioDuration),
                &words(&DURATIONS.map(|(_, key)| key)),
                // None is lit when a file says another one.
                selected.unwrap_or(DURATIONS.len()),
                move |panel, index, cx| {
                    if let Some((ms, _)) = DURATIONS.get(index) {
                        panel.edit(scene, |layer| layer.duration_ms = *ms, cx);
                    }
                },
                palette,
                window,
                cx,
            ));
        }
        controls
    }

    /// A line with a switch at its end, `on` or not, called `name` for a
    /// screen reader and `shown` on screen.
    fn switch_line(
        (id, key): (&'static str, u64),
        (name, shown): (String, SharedString),
        on: bool,
        flip: impl Fn(&mut Self, &mut Context<'_, Self>) + 'static,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let switch = toggle((id, key), on, palette)
            .aria_label(name)
            .on_click(cx.listener(move |panel, _, _, cx| flip(panel, cx)));
        #[cfg(test)]
        let switch = switch.debug_selector(move || format!("{id}-{key}"));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing::S))
            .text_size(px(font_size::BODY))
            .child(div().flex_1().min_w(px(0.0)).truncate().child(shown))
            .child(tab_stop(
                switch,
                (id, key),
                SWITCH_RADIUS,
                palette,
                window,
                cx,
            ))
    }

    /// Where `layer` shows: the canvases, then the outputs.
    fn places(
        layer: &SceneLayer,
        places: [Place; 2],
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> [Div; 2] {
        let scene = layer.scene;
        places.map(|place| {
            let on = *place.of(&mut layer.clone());
            let name = say(place.name());
            Self::switch_line(
                (place.id(), scene.get()),
                (name.to_owned(), name.into()),
                on,
                move |panel, cx| panel.edit(scene, |layer| *place.of(layer) = !on, cx),
                palette,
                window,
                cx,
            )
        })
    }

    /// The scenes `layer` can be left out of.
    fn scenes(
        &self,
        layer: &SceneLayer,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Vec<Div> {
        let shown = layer.scene;
        let scenes = self.snapshot.scenes().iter();
        scenes
            .filter(|scene| scene.id != shown)
            .map(|scene| {
                let id = scene.id;
                let over = !layer.excluded.contains(&id);
                let flip = move |panel: &mut Self, cx: &mut Context<'_, Self>| {
                    let change = |layer: &mut SceneLayer| {
                        if over {
                            layer.excluded.push(id);
                        } else {
                            layer.excluded.retain(|excluded| *excluded != id);
                        }
                    };
                    panel.edit(shown, change, cx);
                };
                let said = say_with(Key::LayersOverScene, &[("name", &scene.name)]);
                Self::switch_line(
                    ("layer-over", id.get()),
                    (said, scene.name.clone().into()),
                    over,
                    flip,
                    palette,
                    window,
                    cx,
                )
            })
            .collect()
    }

    /// The buttons under the settings of the layer of `scene`, which is
    /// `at` places from the front among `count`.
    fn buttons(
        &self,
        scene: SceneId,
        (at, count): (usize, usize),
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let name = self.name(scene);
        let said = [("name", name.as_str())];
        let key = scene.get();
        let mut row = div().flex().flex_wrap().items_center().gap(px(spacing::XS));
        let text: [(&'static str, Key, Key, bool, Act); 4] = [
            (
                "layer-forward",
                Key::LayersForward,
                Key::LayersForwardName,
                at > 0,
                |panel, scene, cx| panel.step(scene, true, cx),
            ),
            (
                "layer-back",
                Key::LayersBack,
                Key::LayersBackName,
                at + 1 < count,
                |panel, scene, cx| panel.step(scene, false, cx),
            ),
            (
                "layer-open",
                Key::LayersOpenScene,
                Key::LayersOpenSceneName,
                true,
                |_, scene, cx| cx.emit(OpenLayerScene(scene)),
            ),
            (
                "layer-remove",
                Key::LayersRemove,
                Key::LayersRemoveName,
                true,
                Self::remove,
            ),
        ];
        for (id, label, name, enabled, act) in text {
            let mut button = ghost_button((id, key), false, !enabled, palette)
                .role(Role::Button)
                .aria_label(say_with(name, &said))
                .child(say(label));
            if enabled {
                button = button.on_click(cx.listener(move |panel, _, _, cx| act(panel, scene, cx)));
            }
            #[cfg(test)]
            let button = button.debug_selector(move || format!("{id}-{key}"));
            row = row.child(tab_stop(button, (id, key), radius::SM, palette, window, cx));
        }
        row
    }

    /// The settings of `layer`.
    fn settings(
        &self,
        layer: &SceneLayer,
        place: (usize, usize),
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let name = self.name(layer.scene);
        let scenes = self.scenes(layer, palette, window, cx);
        let differs = StudioCanvas::ALL
            .into_iter()
            .any(|canvas| layer.is_on(canvas))
            && layer.in_recording != layer.in_stream;
        let mut body = div()
            .id(("layer-body", layer.scene.get()))
            .role(Role::Group)
            .aria_label(say_with(Key::LayersSettings, &[("name", &name)]))
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(spacing::S))
            .pb(px(spacing::S))
            .children(Self::transition(layer, palette, window, cx))
            .child(caption(say(Key::LayersShownOn), palette))
            .children(Self::places(layer, Place::CANVASES, palette, window, cx))
            .child(caption(say(Key::LayersShownIn), palette))
            .children(Self::places(layer, Place::OUTPUTS, palette, window, cx));
        if differs {
            body = body.child(
                caption(say(Key::LayersCost), palette)
                    .id("layers-cost")
                    .role(Role::Status)
                    .aria_label(say(Key::LayersCost))
                    .debug_selector(|| "layers-cost".to_owned()),
            );
        }
        if !scenes.is_empty() {
            body = body
                .child(caption(say(Key::LayersOver), palette))
                .children(scenes);
        }
        body.child(self.buttons(layer.scene, place, palette, window, cx))
            .into_any_element()
    }
}

impl Render for LayersPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        let snapshot = Arc::clone(&self.snapshot);
        let layers = snapshot.layers();
        let mut list = div()
            .id("layers-list")
            .role(Role::List)
            .aria_label(say(Key::LayersTitle))
            .flex()
            .flex_col()
            .min_h(px(0.0))
            .overflow_y_scroll();
        if self.adding {
            if layers.is_empty() {
                list = list.child(caption(say(Key::LayersNone), &palette));
            }
            list = list.child(self.choices(&palette, window, cx));
        }
        for (at, layer) in layers.iter().rev().enumerate() {
            let (scene, place) = (layer.scene, (at, layers.len()));
            let mut element = div()
                .id(("layer", scene.get()))
                .role(Role::ListItem)
                .flex()
                .flex_none()
                .flex_col()
                .on_action(cx.listener(move |panel, _: &Remove, _, cx| panel.remove(scene, cx)))
                .on_action(cx.listener(move |panel, _: &MoveUp, _, cx| {
                    panel.step(scene, true, cx);
                }))
                .on_action(cx.listener(move |panel, _: &MoveDown, _, cx| {
                    panel.step(scene, false, cx);
                }))
                .on_action(cx.listener(move |panel, _: &OpenMenu, _, cx| {
                    panel.toggle_settings(scene, cx);
                }))
                .child(self.row(layer, place, &palette, window, cx));
            if self.open == Some(scene) {
                element = element.child(self.settings(layer, place, &palette, window, cx));
            }
            list = list.child(element);
        }
        let mut panel = div()
            .flex()
            .flex_col()
            .flex_shrink(1.0)
            .min_h(px(0.0))
            .gap(px(spacing::XS))
            // What the rail would do to its own selection.
            .on_action(|_: &Remove, _, _| {})
            .on_action(|_: &Duplicate, _, _| {})
            .child(self.header(&palette, window, cx));
        #[cfg(test)]
        {
            panel = panel.debug_selector(|| "layers-panel".to_owned());
        }
        if let Some(notice) = &self.notice {
            panel = panel.child(error_line(notice.clone(), &palette));
        }
        panel.child(list)
    }
}
