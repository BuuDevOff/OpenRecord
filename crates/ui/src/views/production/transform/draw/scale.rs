//! The scale filter of the transform editor (TASK.md 5.4, ADR-0293): how
//! the sources of the items edited are sampled at another size.
//!
//! It is offered for the items showing a source: one, or all of those
//! selected, changed together as one undo step. A locked item keeps
//! it editable, as its blend mode: a lock holds the transform only. So
//! does one that is not drawn, hidden or of a source with no size yet,
//! which the transform of several leaves out.

use gpui::{div, prelude::*, ClickEvent, Context, Div, Role, Toggled, Window};
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::{ItemContent, ScaleFilter, SceneCollection, SceneItem};

use super::super::model::{item_name, several_title};
use super::super::{Stop, TransformEditor};
use super::{caption, keep_press, text_button};
use crate::locale::{text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{px, spacing};
use crate::views::production::scenes::filter_name;

/// The items whose scale filter is shown, and the filter they share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::views::production::transform) struct Scaled {
    items: Vec<SceneItemId>,
    /// `None` when they do not share one.
    filter: Option<ScaleFilter>,
    /// Whose filter it is when several items are selected, since the
    /// panel's title names only those laid out.
    whose: Option<String>,
}

impl Scaled {
    /// The filter every item has, if they share one.
    #[cfg(test)]
    pub(in crate::views::production::transform) fn shared(&self) -> Option<ScaleFilter> {
        self.filter
    }

    /// The items named beside the caption.
    #[cfg(test)]
    pub(in crate::views::production::transform) fn whose(&self) -> Option<String> {
        self.whose.clone()
    }
}

/// The items of `scene` among `selected` that show a source, named in
/// `language` when several are selected; `None` without one.
pub(in crate::views::production::transform) fn scaled(
    collection: &SceneCollection,
    scene: SceneId,
    selected: &[SceneItemId],
    language: Language,
) -> Option<Scaled> {
    let found: Vec<&SceneItem> = selected
        .iter()
        .filter_map(|&id| collection.item(scene, id))
        .filter(|item| matches!(item.content, ItemContent::Source(_)))
        .collect();
    let first = found.first()?;
    let filter = first.scale_filter;
    let whose = (selected.len() > 1).then(|| match found.as_slice() {
        [item] => item_name(collection, item, language),
        _ => several_title(found.len(), language),
    });
    Some(Scaled {
        filter: found
            .iter()
            .all(|item| item.scale_filter == filter)
            .then_some(filter),
        items: found.iter().map(|item| item.id).collect(),
        whose,
    })
}

impl TransformEditor {
    /// A press on `filter`: the items shown take it.
    pub(in crate::views::production::transform) fn set_scale(
        &mut self,
        filter: ScaleFilter,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((scene, scaled)) = self
            .shown
            .as_ref()
            .and_then(|shown| Some((shown.scene, shown.scale.clone()?)))
        else {
            return;
        };
        let result = self
            .service
            .set_item_scale_filter(scene, &scaled.items, filter);
        self.report(result, cx);
    }

    /// The choices of the scale filter.
    pub(super) fn scale_row(
        &mut self,
        scaled: &Scaled,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = self.language();
        let mut title = text(Key::ScaleFilterTitle, language).to_owned();
        if let Some(whose) = &scaled.whose {
            title.push_str(" · ");
            title.push_str(whose);
        }
        let mut choices = div()
            .id("transform-scales")
            .flex()
            .flex_none()
            .flex_wrap()
            .gap(px(2.0))
            .role(Role::RadioGroup)
            .aria_label(title.clone());
        for (index, filter) in ScaleFilter::ALL.into_iter().enumerate() {
            let chosen = scaled.filter == Some(filter);
            let name = filter_name(filter, language);
            let element = text_button(("transform-scale", index), chosen, false, palette)
                .debug_selector(move || format!("transform-scale-{index}"))
                // The five on one line in English.
                .px(px(spacing::XS))
                .role(Role::RadioButton)
                .aria_label(name)
                .aria_toggled(Toggled::from(chosen))
                .child(name)
                .on_click(cx.listener(move |editor, _: &ClickEvent, _, cx| {
                    editor.press(Stop::Scale(filter), cx);
                }));
            choices = choices.child(self.reach(
                keep_press(element),
                Stop::Scale(filter),
                order,
                palette,
                window,
                cx,
            ));
        }
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(2.0))
            .child(caption(title, palette.text_muted))
            .child(choices)
    }
}
