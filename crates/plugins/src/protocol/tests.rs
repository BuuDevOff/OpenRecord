//! The kit builds nothing of the host, so it says a few of its rules again:
//! these tests hold the two together.

use openrecord_domain::plugin::settings as domain;
use openrecord_plugin_kit::protocol::settings as kit;

use super::settings::{read_settings, Choice, Label, Setting};
use super::{is_key, Call};
use crate::manifest::path::is_portable;

fn label(text: &str) -> Label {
    [("en".into(), text.into())].into()
}

fn toggle(key: &str, label: Label) -> Setting {
    Setting::Toggle {
        key: key.into(),
        label,
        default: true,
    }
}

fn choice(values: &[&str], default: &str) -> Setting {
    let option = |value: &&str| Choice {
        value: (*value).into(),
        label: label("One"),
    };
    Setting::Choice {
        key: "platform".into(),
        label: label("Platform"),
        options: values.iter().map(option).collect(),
        default: default.into(),
    }
}

#[test]
fn the_kit_has_the_limits_of_the_domain() {
    assert_eq!(kit::MAX_SETTINGS, domain::MAX_SETTINGS);
    assert_eq!(kit::MAX_OPTIONS, domain::MAX_OPTIONS);
    assert_eq!(kit::MAX_KEY_BYTES, domain::MAX_KEY_BYTES);
    assert_eq!(kit::MAX_VALUE_BYTES, domain::MAX_VALUE_BYTES);
    assert_eq!(kit::MAX_LABEL_CHARS, domain::MAX_LABEL_CHARS);
}

#[test]
fn the_kit_offers_the_settings_the_host_takes() {
    let named = |count: usize| -> Vec<Setting> {
        let keys = (0..count).map(|n| format!("k{n}"));
        keys.map(|key| toggle(&key, label("On"))).collect()
    };
    let numbers: Vec<String> = (0..=domain::MAX_OPTIONS).map(|n| n.to_string()).collect();
    let numbers: Vec<&str> = numbers.iter().map(String::as_str).collect();
    let long_value = "v".repeat(domain::MAX_VALUE_BYTES);
    let long_label = "é".repeat(domain::MAX_LABEL_CHARS);
    let long_key = "k".repeat(domain::MAX_KEY_BYTES);
    let picture = Setting::Picture {
        key: "logo".into(),
        label: label("Logo"),
    };
    let both = Label::from([
        ("en".into(), "Logo".into()),
        ("fr".into(), "Le\nlogo".into()),
    ]);
    let unlabelled = Setting::Choice {
        key: "platform".into(),
        label: label("Platform"),
        options: vec![Choice {
            value: "all".into(),
            label: Label::new(),
        }],
        default: "all".into(),
    };
    let taken = [
        vec![],
        named(domain::MAX_SETTINGS),
        vec![picture, choice(&["all", "twitch"], "twitch")],
        vec![choice(&[""], "")],
        vec![choice(&numbers[1..], "1")],
        vec![choice(&[&long_value], &long_value)],
        vec![toggle(&long_key, label(&long_label))],
        vec![toggle("a-b_9", label("On"))],
    ];
    let refused = [
        named(domain::MAX_SETTINGS + 1),
        vec![toggle("on", label("On")), toggle("on", label("On"))],
        vec![choice(&[], "")],
        vec![choice(&numbers, "1")],
        vec![choice(&["all", "all"], "all")],
        vec![choice(&["all"], "none")],
        vec![choice(&["a\nb"], "a\nb")],
        vec![choice(&[&format!("{long_value}v")], "")],
        vec![choice(&["all", &format!("{long_value}v")], "all")],
        vec![unlabelled],
        vec![toggle(&format!("{long_key}k"), label("On"))],
        vec![toggle("", label("On"))],
        vec![toggle("On", label("On"))],
        vec![toggle("a.b", label("On"))],
        vec![toggle("on", label(&format!("{long_label}é")))],
        vec![toggle("on", label(" "))],
        vec![toggle("on", Label::from([("fr".into(), "Oui".into())]))],
        vec![toggle("on", both)],
    ];
    for (settings, expected) in taken
        .map(|settings| (settings, true))
        .into_iter()
        .chain(refused.map(|settings| (settings, false)))
    {
        assert_eq!(read_settings(&settings).is_some(), expected, "{settings:?}");
        let call = Call::OfferSettings { settings };
        assert_eq!(call.is_well_formed(), expected, "{call:?}");
    }
}

#[test]
fn a_storage_key_is_a_name_a_package_could_have() {
    let stems = [
        "con", "prn", "aux", "nul", "com", "com0", "com1", "com9", "com10", "lpt", "lpt0", "lpt1",
        "lpt9", "lpt10", "console", "a", "0",
    ];
    for stem in stems {
        for end in ["", ".", "..", ".txt", ".a.b", "-", "_", ".-"] {
            let key = format!("{stem}{end}");
            assert_eq!(is_key(&key), is_portable(&key), "{key}");
        }
    }
}
