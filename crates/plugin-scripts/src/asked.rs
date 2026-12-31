//! What a script asks for with an object (ADR-0468): to listen to a sound, to
//! be told what the user does, to offer actions. The object is written as the
//! protocol writes the request, so both languages read it the same way.

use openrecord_plugins::protocol::Call;
use serde_json::Value;

use crate::settings::in_english;

/// The requests a script makes this way, by their name in the protocol.
const OFFERED: [&str; 4] = ["listen", "stop-listening", "watch-inputs", "offer-actions"];

/// `written` as a request, or why it is none.
pub(crate) fn read(name: &str, mut written: Value) -> Result<Call, String> {
    if !OFFERED.contains(&name) {
        return Err(format!("{name} is no request"));
    }
    if let Some(fields) = written.as_object_mut() {
        fields.insert("op".to_owned(), name.into());
        let actions = fields.get_mut("actions").and_then(Value::as_array_mut);
        actions.into_iter().flatten().for_each(in_english);
    }
    let call: Call = serde_json::from_value(written).map_err(|error| error.to_string())?;
    if call.is_well_formed() {
        Ok(call)
    } else {
        Err("a number, a key or a label breaks a rule".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use openrecord_plugins::protocol::OfferedAction;
    use serde_json::json;

    use super::*;

    #[test]
    fn a_request_is_read_as_the_protocol_says_it() {
        let listen = json!({
            "listener": 1, "sound": "", "bands": 32, "wave": 0, "per_second": 30
        });
        let wanted = Call::Listen {
            listener: 1,
            sound: String::new(),
            bands: 32,
            wave: 0,
            per_second: 30,
        };
        assert_eq!(read("listen", listen), Ok(wanted));
        let offered = json!({ "actions": [{ "id": "start", "label": "Start" }] });
        let start = OfferedAction {
            id: "start".into(),
            label: [("en".into(), "Start".into())].into(),
        };
        let actions = vec![start];
        assert_eq!(
            read("offer-actions", offered),
            Ok(Call::OfferActions { actions })
        );
    }

    #[test]
    fn what_breaks_a_rule_is_no_request() {
        for (name, written) in [
            ("notify", json!({ "text": "Hi" })),
            ("listen", json!({ "listener": 1 })),
            ("stop-listening", json!({ "listener": 8 })),
            ("stop-listening", json!(1)),
            ("offer-actions", json!({ "actions": [{ "id": "A", "label": "A" }] })),
        ] {
            assert!(read(name, written).is_err(), "{name}");
        }
    }
}
