//! The `settings` and the `actions` of a script, as the protocol says them.

use openrecord_plugins::protocol::settings::{read_settings, Setting};
use openrecord_plugins::protocol::{Call, OfferedAction};
use serde_json::{json, Value};

use crate::event::Fault;

/// The settings a script wrote. A label may be a text alone, in English.
pub(crate) fn read(mut written: Value) -> Result<Vec<Setting>, Fault> {
    if let Some(settings) = written.as_array_mut() {
        for setting in settings {
            in_english(setting);
            as_in_protocol(setting);
            let options = setting.get_mut("options").and_then(Value::as_array_mut);
            options.into_iter().flatten().for_each(in_english);
        }
    }
    let settings: Vec<Setting> = serde_json::from_value(written)
        .map_err(|error| Fault::new(&format!("settings: {error}")))?;
    if read_settings(&settings).is_none() {
        return Err(Fault::new(
            "settings: a key, a label, a default or the number of settings breaks a rule",
        ));
    }
    Ok(settings)
}

/// JavaScript writes `maxChars` for what the protocol calls `max_chars`.
fn as_in_protocol(setting: &mut Value) {
    let Some(fields) = setting.as_object_mut() else {
        return;
    };
    for (here, there) in [("maxChars", "max_chars"), ("onlyWhen", "only_when")] {
        if let Some(value) = fields.remove(here) {
            fields.insert(there.to_owned(), value);
        }
    }
}

/// The actions a script wrote, their labels likewise.
pub(crate) fn read_actions(mut written: Value) -> Result<Vec<OfferedAction>, Fault> {
    let actions = written.as_array_mut();
    actions.into_iter().flatten().for_each(in_english);
    let actions: Vec<OfferedAction> = serde_json::from_value(written)
        .map_err(|error| Fault::new(&format!("actions: {error}")))?;
    let call = Call::OfferActions { actions };
    match call {
        Call::OfferActions { ref actions } if call.is_well_formed() => Ok(actions.clone()),
        _ => Err(Fault::new(
            "actions: an id, a label or the number of actions breaks a rule",
        )),
    }
}

pub(crate) fn in_english(labelled: &mut Value) {
    if let Some(label @ Value::String(_)) = labelled.get_mut("label") {
        *label = json!({ "en": label.take() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_is_read_as_either_language_writes_it() {
        for (most, when) in [("maxChars", "onlyWhen"), ("max_chars", "only_when")] {
            let written = json!([
                { "type": "toggle", "key": "on", "label": "On", "default": true },
                { "type": "text", "key": "title", "label": "Title", "default": "",
                  most: 40, when: ["on", "true"] },
                { "type": "number", "key": "size", "label": "Size",
                  "min": 1, "max": 9, "step": 0.5, "default": 2 },
                { "type": "color", "key": "tint", "label": "Tint", "default": "#ffffff" },
                { "type": "file", "key": "font", "label": "Font", "extensions": ["ttf"] },
                { "type": "sound", "key": "heard", "label": "Sound" },
            ]);
            let read = read(written).unwrap();
            assert_eq!(read.len(), 6);
            let when = ("on".to_owned(), "true".to_owned());
            assert_eq!(read[1].only_when(), Some(&when));
        }
        let wrong = json!([{ "type": "color", "key": "a", "label": "A", "default": "red" }]);
        assert!(super::read(wrong).is_err());
    }
}
