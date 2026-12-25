//! The English table of the Hotkeys page and the shortcuts it lists (ADR-0294).

use super::Key;

/// The keys that are clauses joined into a sentence.
#[cfg(test)]
pub(super) const FRAGMENTS: &[Key] = &[Key::HotkeysOr, Key::HotkeysNoKeys];

/// The keys of the Hotkeys page and the shortcuts it lists with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The parts of Production and when their keys work.
    (Key::HotkeysProduction, "Production"),
    (
        Key::HotkeysProductionScope,
        "Anywhere in the Production tab",
    ),
    (Key::HotkeysScenes, "Scenes and sources"),
    (
        Key::HotkeysScenesScope,
        "While the scenes rail has the focus",
    ),
    (Key::HotkeysPreview, "Preview"),
    (
        Key::HotkeysPreviewScope,
        "After a click on the preview canvas",
    ),
    // What each shortcut does.
    (Key::HotkeysChat, "Open or close the chat"),
    (
        Key::HotkeysPerformance,
        "Open or close the performance panel",
    ),
    (Key::HotkeysMixer, "Collapse or expand the mixer"),
    (
        Key::HotkeysClose,
        "Close the open panel, or leave preview only",
    ),
    (
        Key::HotkeysPreviewOnly,
        "Show the preview alone, or the whole tab",
    ),
    (Key::HotkeysRecord, "Start recording, or stop it"),
    (Key::HotkeysStudioMode, "Turn studio mode on or off"),
    (
        Key::HotkeysTransition,
        "Send the Preview to the Program in studio mode",
    ),
    (
        Key::HotkeysSwap,
        "Swap the Preview and the Program in studio mode",
    ),
    (
        Key::HotkeysCanvas,
        "Choose the canvases a Transition acts on: both, PC or Mobile",
    ),
    (Key::HotkeysSaveClip, "Save a clip of the last moments"),
    (Key::HotkeysSaveClip1, "Save a clip of the first shorter length"),
    (Key::HotkeysSaveClip2, "Save a clip of the second shorter length"),
    (Key::HotkeysSaveClip3, "Save a clip of the third shorter length"),
    (Key::HotkeysLibrary, "Open or close the recordings library"),
    (Key::HotkeysDelayOn, "Turn the last Instant Delay used on"),
    (Key::HotkeysDelayOff, "Turn Instant Delay off"),
    (
        Key::HotkeysDelayIncrease,
        "Raise the delay to the next built-in preset",
    ),
    (
        Key::HotkeysDelayDecrease,
        "Lower the delay to the next built-in preset",
    ),
    (
        Key::HotkeysDelayPreset,
        "Apply the next of your delay presets",
    ),
    (
        Key::HotkeysDelayEmergency,
        "Emergency protection: hold back what is captured from now on",
    ),
    (Key::HotkeysDelayReturn, "Return to live from Instant Delay"),
    (Key::HotkeysScene1, "Show scene 1 of the list"),
    (Key::HotkeysScene2, "Show scene 2 of the list"),
    (Key::HotkeysScene3, "Show scene 3 of the list"),
    (Key::HotkeysScene4, "Show scene 4 of the list"),
    (Key::HotkeysScene5, "Show scene 5 of the list"),
    (Key::HotkeysScene6, "Show scene 6 of the list"),
    (Key::HotkeysScene7, "Show scene 7 of the list"),
    (Key::HotkeysScene8, "Show scene 8 of the list"),
    (Key::HotkeysScene9, "Show scene 9 of the list"),
    (Key::HotkeysUndo, "Undo the last scene edit"),
    (Key::HotkeysRedo, "Redo the edit undone last"),
    (Key::HotkeysRename, "Rename the focused scene or source"),
    (
        Key::HotkeysRemove,
        "Remove the focused scene or the selected sources, after a question",
    ),
    (
        Key::HotkeysDuplicate,
        "Duplicate the focused scene or source",
    ),
    (Key::HotkeysRowMenu, "Open the menu of the focused row"),
    (
        Key::HotkeysMoveUp,
        "Move the focused scene or source up a row",
    ),
    (
        Key::HotkeysMoveDown,
        "Move the focused scene or source down a row",
    ),
    (
        Key::HotkeysCancel,
        "Close the menu, the rename field or the removal question",
    ),
    (Key::HotkeysVisibility, "Show or hide the focused source"),
    (Key::HotkeysLock, "Lock or unlock the focused source"),
    (Key::HotkeysFit, "Fit the focused source to the canvas"),
    (
        Key::HotkeysResetTransform,
        "Reset the focused source's position, size, rotation and crop",
    ),
    (Key::HotkeysStopDrag, "Stop a drag and undo it"),
    (
        Key::HotkeysItemMenu,
        "Open the menu of the selected item, or of the canvas",
    ),
    (Key::HotkeysItemVisibility, "Show or hide the selected item"),
    (Key::HotkeysItemLock, "Lock or unlock the selected item"),
    (Key::HotkeysItemFit, "Fit the selected item to the canvas"),
    (
        Key::HotkeysItemReset,
        "Reset the selected item's position, size, rotation and crop",
    ),
    (Key::HotkeysEditTransform, "Open or close the transform editor, anywhere in the tab"),
    (Key::HotkeysInspect, "Open the source inspector on the selected source, anywhere in the tab"),
    (Key::HotkeysNudgeLeft, "Move the selected item one pixel left"),
    (Key::HotkeysNudgeRight, "Move the selected item one pixel right"),
    (Key::HotkeysNudgeUp, "Move the selected item one pixel up"),
    (Key::HotkeysNudgeDown, "Move the selected item one pixel down"),
    (Key::HotkeysNudgeLeftFar, "Move the selected item ten pixels left"),
    (Key::HotkeysNudgeRightFar, "Move the selected item ten pixels right"),
    (Key::HotkeysNudgeUpFar, "Move the selected item ten pixels up"),
    (Key::HotkeysNudgeDownFar, "Move the selected item ten pixels down"),
    (Key::HotkeysNoKeys, "no keys"),
    (Key::HotkeysSavedNone, "\"{action}\" has no keys again."),
    (Key::HotkeysFixedScenes, "This key cannot be changed."),
    (Key::HotkeysFixedPreview, "Escape cannot be changed; the other keys below are changed in the list of scenes and sources."),
    (Key::HotkeysMovesInLists, "{keys} moves through the lists. Hold Ctrl or Alt with it."),
    (Key::HotkeysMovesInListsMac, "{keys} moves through the lists. Hold Cmd, Control or Option with it."),
    (Key::HotkeysMixerKeys, "The mixer, the patchbay and the routing matrix keep their own keys."),
    // Why keys were refused.
    (
        Key::HotkeysUnreadable,
        "{keys} cannot be kept as a shortcut. Try other keys.",
    ),
    (
        Key::HotkeysControlKey,
        "{keys} stays with the controls: Tab, Enter, Space, Escape, the arrows and the editing \
         keys are not given to shortcuts.",
    ),
    (
        Key::HotkeysNeedsModifier,
        "{keys} would catch typing. Hold Ctrl or Alt with it, or use a function key.",
    ),
    (
        Key::HotkeysNeedsModifierMac,
        "{keys} would catch typing. Hold Cmd or Control with it, or use a function key.",
    ),
    (
        Key::HotkeysSystemKey,
        "{keys} belongs to the system. Use Ctrl or Alt instead.",
    ),
    (
        Key::HotkeysTextEditing,
        "{keys} selects, copies, cuts or pastes in text fields. Try other keys.",
    ),
    (
        Key::HotkeysTaken,
        "{keys} is taken by \"{action}\". Choose other keys, or change that shortcut first.",
    ),
    (
        Key::HotkeysTakenByPreset,
        "{keys} applies your delay preset \"{name}\". Choose other keys, or change it on the \
         Instant Delay page first.",
    ),
    // Shortcuts that work in the background.
    (Key::HotkeysRegistering, "Registering it with the system…"),
    (
        Key::HotkeysUnfit,
        "{keys} cannot work in the background, so it works only while Open Record is in front. \
         A letter, a digit or F1 to F24 held with Ctrl or Alt can.",
    ),
    (
        Key::HotkeysWindowsKey,
        "{keys} holds the {key} key, which the system keeps, so it works only while Open \
         Record is in front.",
    ),
    (
        Key::HotkeysF12,
        "Windows keeps F12 for its debugger, so it works only while Open Record is in front. \
         Choose other keys.",
    ),
    (
        Key::HotkeysHeldByOther,
        "Another program uses {keys}, so Open Record does not get these keys, in front or \
         behind, while that program runs. Choose other keys, or close that program.",
    ),
    (
        Key::HotkeysRefused,
        "The system refused {keys}, so it works only while Open Record is in front.",
    ),
    (
        Key::HotkeysUnavailable,
        "Global shortcuts are not available here. It works only while Open Record is in front.",
    ),
    (
        Key::HotkeysNeedsPermission,
        "Global shortcuts need a permission. It works only while Open Record is in front.",
    ),
    (
        Key::HotkeysBusy,
        "Global shortcuts are already registered. It works only while Open Record is in front.",
    ),
    (
        Key::HotkeysNotRegistered,
        "Global shortcuts could not be registered. It works only while Open Record is in front.",
    ),
    (
        Key::HotkeysSwitchNotSaved,
        "Could not save the switch: {error}. Nothing changed.",
    ),
    // The page.
    (Key::HotkeysControls, "Text fields, sliders and Settings"),
    (
        Key::HotkeysStreamKeys,
        "Stream keys are never copied or cut.",
    ),
    (
        Key::HotkeysTextKeys,
        "Text fields: Ctrl+arrows move by word; Ctrl+A, C, X and V select, copy, cut and \
         paste; Enter confirms, Escape cancels.",
    ),
    (
        Key::HotkeysTextKeysMac,
        "Text fields: Option+arrows move by word; Command+A, C, X and V select, copy, cut and \
         paste; Return confirms, Escape cancels.",
    ),
    (
        Key::HotkeysSliderKeys,
        "Sliders: arrows move by 1 %, Page Up and Page Down by 10 %, Home and End to the ends.",
    ),
    (
        Key::HotkeysSettingsKeys,
        "Settings: Ctrl+F searches the settings, Up and Down pick a result and Enter opens it; \
         Up and Down change page in the list; Tab and Shift+Tab move between controls.",
    ),
    (
        Key::HotkeysSettingsKeysMac,
        "Settings: Command+F searches the settings, Up and Down pick a result and Return opens \
         it; Up and Down change page in the list; Tab and Shift+Tab move between controls.",
    ),
    (Key::HotkeysOr, "or"),
    (Key::HotkeysSpoken, "{keys}: {action}"),
    (Key::HotkeysInBackground, "In background"),
    (
        Key::HotkeysPageHint,
        "{scope}. Change a shortcut, then press the new keys.",
    ),
    (Key::HotkeysResetAll, "Reset all"),
    (
        Key::HotkeysResetAllName,
        "Give every shortcut of the Production tab its default keys back",
    ),
    (Key::HotkeysCancelRecording, "Cancel"),
    (Key::HotkeysChange, "Change"),
    (
        Key::HotkeysStopRecording,
        "Stop recording keys for {action}",
    ),
    (
        Key::HotkeysChangeName,
        "Change the shortcut of {action}, now {keys}",
    ),
    (Key::HotkeysReset, "Reset"),
    (
        Key::HotkeysResetName,
        "Give {action} its default keys back, {keys}",
    ),
    (
        Key::HotkeysBackgroundName,
        "{action} works when Open Record is in the background",
    ),
    (
        Key::HotkeysPressName,
        "Press the new keys for {action}. Escape cancels.",
    ),
    (Key::HotkeysPress, "Press the new keys"),
    (Key::HotkeysSaved, "\"{action}\" is now {keys}."),
    (Key::HotkeysSavedDefault, "\"{action}\" is back on {keys}."),
    (
        Key::HotkeysAllDefault,
        "Every shortcut is back on its default keys.",
    ),
    (
        Key::HotkeysNotSaved,
        "Could not save the shortcuts: {error}. Nothing changed.",
    ),
];
