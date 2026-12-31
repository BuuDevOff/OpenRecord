//! The words the scenes rail gives to what the scene service names by an
//! identifier (ADR-0294): the edits Undo and Redo name, the alignment of a
//! text, and the edits the domain refused. The service keeps its English
//! words for the log.

use openrecord_application::services::scene::EditLabel;
use openrecord_domain::scene::{SceneError, SourceProblem, TimelineProblem};
use openrecord_domain::source::TextAlign;

use crate::locale::{say, text, Key, Language};

/// `edit` as the words after Undo and Redo, in the language of the moment.
pub(super) fn edit_words(edit: EditLabel) -> &'static str {
    say(match edit {
        EditLabel::AddScene => Key::RailEditAddScene,
        EditLabel::DuplicateScene => Key::RailEditDuplicateScene,
        EditLabel::RemoveScene => Key::RailEditRemoveScene,
        EditLabel::RenameScene => Key::RailEditRenameScene,
        EditLabel::MoveScene => Key::RailEditMoveScene,
        EditLabel::AddSource => Key::RailEditAddSource,
        EditLabel::PlaceSource => Key::RailEditPlaceSource,
        EditLabel::AddNestedScene => Key::RailEditAddNestedScene,
        EditLabel::RemoveItems => Key::RailEditRemoveItems,
        EditLabel::RenameItem => Key::RailEditRenameItem,
        EditLabel::DuplicateItem => Key::RailEditDuplicateItem,
        EditLabel::MoveItem => Key::RailEditMoveItem,
        EditLabel::ShowItem => Key::RailEditShowItem,
        EditLabel::HideItem => Key::RailEditHideItem,
        EditLabel::LockItem => Key::RailEditLockItem,
        EditLabel::UnlockItem => Key::RailEditUnlockItem,
        EditLabel::TransformItem => Key::RailEditTransformItem,
        EditLabel::Group => Key::RailEditGroup,
        EditLabel::Ungroup => Key::RailEditUngroup,
        EditLabel::RenameSource => Key::RailEditRenameSource,
        EditLabel::EditSource => Key::RailEditEditSource,
        EditLabel::Import => Key::RailEditImport,
        EditLabel::RenameCollection => Key::RailEditRenameCollection,
        EditLabel::BlendItem => Key::RailEditBlendItem,
        EditLabel::AddFilter => Key::RailEditAddFilter,
        EditLabel::RemoveFilter => Key::RailEditRemoveFilter,
        EditLabel::MoveFilter => Key::RailEditMoveFilter,
        EditLabel::EditFilter => Key::RailEditEditFilter,
        EditLabel::EnableFilter => Key::RailEditEnableFilter,
        EditLabel::DisableFilter => Key::RailEditDisableFilter,
        EditLabel::ScaleItem => Key::RailEditScaleItem,
        EditLabel::BackgroundItem => Key::RailEditBackgroundItem,
        EditLabel::OpacityItem => Key::RailEditOpacityItem,
        EditLabel::AnimateItem => Key::RailEditAnimateItem,
        EditLabel::PasteItems => Key::RailEditPasteItems,
        EditLabel::PasteFilters => Key::RailEditPasteFilters,
        EditLabel::PutOnCanvas => Key::RailEditPutOnCanvas,
        EditLabel::AddLayer => Key::RailEditAddLayer,
        EditLabel::RemoveLayer => Key::RailEditRemoveLayer,
        EditLabel::MoveLayer => Key::RailEditMoveLayer,
        EditLabel::ShowLayer => Key::RailEditShowLayer,
        EditLabel::HideLayer => Key::RailEditHideLayer,
        EditLabel::EditLayer => Key::RailEditEditLayer,
    })
}

/// `align` as the settings of a text source name it, in the language of
/// the moment.
pub(super) fn align_words(align: TextAlign) -> &'static str {
    say(match align {
        TextAlign::Left => Key::RailAlignLeft,
        TextAlign::Center => Key::RailAlignCenter,
        TextAlign::Right => Key::RailAlignRight,
    })
}

/// A refused edit past the ones the rail words with their limits, in
/// `language`.
pub(super) fn refusal_words(error: &SceneError, language: Language) -> &'static str {
    text(refusal_key(error), language)
}

/// The sentence that says why the domain refused an edit.
pub(in crate::views::production) fn refusal_key(error: &SceneError) -> Key {
    match error {
        SceneError::UnknownScene(_) | SceneError::UnknownSource(_) | SceneError::UnknownItem(_) => {
            Key::RailRefusedGone
        }
        SceneError::NotAGroup => Key::RailRefusedNotAGroup,
        SceneError::InvalidTransform(_) => Key::RailRefusedTransform,
        SceneError::InvalidSource(SourceProblem::TextTooLong) => Key::RailRefusedTextLength,
        SceneError::InvalidSource(SourceProblem::TextControlCharacter) => {
            Key::RailRefusedTextControl
        }
        SceneError::InvalidSource(SourceProblem::NetworkAddress(_)) => Key::NetworkRefused,
        SceneError::InvalidSource(_) => Key::RailRefusedSource,
        SceneError::InvalidEffect(_) => Key::RailRefusedEffect,
        SceneError::InvalidTimeline(problem) => match problem {
            TimelineProblem::TooManyKeys => Key::RefusedTooManyKeys,
            TimelineProblem::Length => Key::RefusedAnimationLength,
            TimelineProblem::Order => Key::RefusedKeyOrder,
            TimelineProblem::Value => Key::RefusedKeyValue,
            TimelineProblem::NotASource => Key::RefusedKeyOpacity,
        },
        SceneError::TooMany(_) => Key::RailRefusedTooMany,
        SceneError::SceneInUse | SceneError::SourceInUse => Key::RailRefusedInUse,
        SceneError::NothingSelected => Key::RailRefusedNothing,
        SceneError::Locked => Key::ScenesLocked,
        SceneError::Cycle => Key::ScenesCycle,
        SceneError::GroupInGroup => Key::ScenesGroupInGroup,
        SceneError::GroupNotUniform => Key::ScenesGroupNotUniform,
        SceneError::DuplicateSceneName => Key::ScenesNameTaken,
        SceneError::InvalidLayer(_) => Key::LayersRefused,
        _ => Key::RailRefusedOther,
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::ids::SceneId;

    use super::*;

    #[test]
    fn a_refused_edit_is_said_in_both_languages_without_the_domain_s_words() {
        let gone = SceneError::UnknownScene(SceneId::from_raw(7));
        assert_eq!(
            refusal_words(&gone, Language::English),
            "This scene, source or item no longer exists."
        );
        assert_eq!(
            refusal_words(&gone, Language::French),
            "Cette scène, cette source ou cet élément n’existe plus."
        );
        assert_eq!(
            refusal_words(&SceneError::KindChanged, Language::French),
            "La modification n’a pas pu être faite."
        );
    }

    #[test]
    fn a_scene_that_would_contain_itself_is_refused_in_clear_words() {
        let said = |language| refusal_words(&SceneError::Cycle, language);
        assert_eq!(said(Language::English), "A scene cannot contain itself.");
        assert_eq!(
            said(Language::French),
            "Une scène ne peut pas se contenir elle-même."
        );
    }

    #[test]
    fn the_english_words_of_an_edit_are_the_service_s_own() {
        for edit in [
            EditLabel::AddScene,
            EditLabel::RemoveItems,
            EditLabel::Group,
            EditLabel::BlendItem,
            EditLabel::DisableFilter,
            EditLabel::PlaceSource,
            EditLabel::OpacityItem,
            EditLabel::AnimateItem,
        ] {
            assert_eq!(edit_words(edit), edit.text().to_lowercase());
        }
    }
}
