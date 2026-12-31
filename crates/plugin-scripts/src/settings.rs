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

fn in_english(labelled: &mut Value) {
    if let Some(label @ Value::String(_)) = labelled.get_mut("label") {
        *label = json!({ "en": label.take() });
    }
}
