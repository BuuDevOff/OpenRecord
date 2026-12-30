//! The `settings` of a script, as the protocol says them.

use openrecord_plugins::protocol::settings::{read_settings, Setting};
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

fn in_english(labelled: &mut Value) {
    if let Some(label @ Value::String(_)) = labelled.get_mut("label") {
        *label = json!({ "en": label.take() });
    }
}
