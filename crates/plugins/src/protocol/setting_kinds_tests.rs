//! The settings of host API 0.1.4: the kit offers what the host takes, and
//! refuses what it refuses.

use super::super::Call;
use super::*;

const NAN: f64 = f64::NAN;

fn label() -> Label {
    [("en".into(), "One".into())].into()
}

fn number([min, max, step, default]: [f64; 4]) -> Setting {
    Setting::Number {
        key: "size".into(),
        label: label(),
        min,
        max,
        step,
        default,
        only_when: None,
    }
}

fn color(default: &str) -> Setting {
    Setting::Color {
        key: "tint".into(),
        label: label(),
        default: default.into(),
        only_when: None,
    }
}

fn text(default: &str, max_chars: u16) -> Setting {
    Setting::Text {
        key: "title".into(),
        label: label(),
        default: default.into(),
        max_chars,
        only_when: None,
    }
}

fn file(extensions: &[&str]) -> Setting {
    Setting::File {
        key: "font".into(),
        label: label(),
        extensions: extensions.iter().map(|&end| end.into()).collect(),
        only_when: None,
    }
}

fn when(mut setting: Setting, on: &str) -> Setting {
    if let Setting::Number { only_when, .. } | Setting::Color { only_when, .. } = &mut setting {
        *only_when = Some((on.into(), "true".into()));
    }
    setting
}

fn sound(key: &str) -> Setting {
    Setting::Sound {
        key: key.into(),
        label: label(),
    }
}

#[test]
fn the_kit_offers_the_new_kinds_the_host_takes() {
    let on = Setting::Toggle {
        key: "on".into(),
        label: label(),
        default: true,
    };
    let taken = [
        vec![number([0.0, 1.0, 0.1, 0.5])],
        vec![number([-1.0, 1.0, 2.0, 1.0])],
        vec![color("#12abEF"), number([0.0, 1.0, 0.1, 0.5])],
        vec![color("#12abEF09")],
        vec![text("", 1)],
        vec![text("été", 3)],
        vec![text(&"é".repeat(1024), 1024)],
        vec![file(&["ttf", "7z", &"a".repeat(16)])],
        vec![file(&["a"; 8])],
        vec![sound("heard")],
        vec![on.clone(), when(color("#000000"), "on")],
    ];
    let refused = [
        vec![number([0.0, 0.0, 1.0, 0.0])],
        vec![number([0.0, 1.0, 0.0, 0.0])],
        vec![number([0.0, 1.0, 1.5, 0.0])],
        vec![number([0.0, 1.0, 0.5, 2.0])],
        vec![number([0.0, 1.0, NAN, 0.0])],
        vec![number([0.0, f64::INFINITY, 1.0, 0.0])],
        vec![color("red")],
        vec![color("#12345")],
        vec![color("#é1234")],
        vec![text("", 0)],
        vec![text("", 1025)],
        vec![text("four", 3)],
        vec![text("a\nb", 9)],
        vec![file(&[])],
        vec![file(&["a"; 9])],
        vec![file(&["TTF"])],
        vec![file(&[".ttf"])],
        vec![file(&[""])],
        vec![file(&[&"a".repeat(17)])],
        vec![sound("Heard")],
        vec![when(color("#000000"), "on"), on],
        vec![when(color("#000000"), "tint")],
    ];
    let all = taken.map(|settings| (settings, true)).into_iter();
    for (settings, expected) in all.chain(refused.map(|settings| (settings, false))) {
        assert_eq!(read_settings(&settings).is_some(), expected, "{settings:?}");
        let call = Call::OfferSettings { settings };
        assert_eq!(call.is_well_formed(), expected, "{call:?}");
    }
}

#[test]
fn what_is_read_is_what_was_offered() {
    let settings = [
        number([0.0, 4.0, 0.5, 1.0]),
        when(color("#0a0b0c"), "size"),
        text("Hi", 9),
        file(&["ttf"]),
        sound("heard"),
    ];
    let read = read_settings(&settings).unwrap();
    let kinds: Vec<&SettingKind> = read.iter().map(|one| &one.kind).collect();
    let number = SettingKind::Number {
        min: 0.0,
        max: 4.0,
        step: 0.5,
        default: 1.0,
    };
    let title = SettingKind::Text {
        default: "Hi".into(),
        max_chars: 9,
    };
    let font = SettingKind::File {
        extensions: vec!["ttf".into()],
    };
    let tint = SettingKind::Color {
        default: [10, 11, 12, 255],
    };
    assert_eq!(kinds, [&number, &tint, &title, &font, &SettingKind::Sound]);
    assert_eq!(read[1].only_when, Some(("size".into(), "true".into())));
    assert!(read.iter().all(SourceSetting::is_of_0_1_4));
}

#[test]
fn a_plugin_that_says_an_earlier_host_api_is_refused_the_new_kinds() {
    let on = Setting::Toggle {
        key: "on".into(),
        label: label(),
        default: true,
    };
    let (earlier, now) = (SETTINGS_HOST_API, CONTROLS_HOST_API);
    let refused = |setting: &Setting, host_api, hears| {
        offered(std::slice::from_ref(setting), host_api, hears).err()
    };
    assert_eq!(
        refused(&on, PluginVersion::new(0, 1, 2), true),
        Some(Refusal::Invalid)
    );
    assert_eq!(refused(&on, earlier, false), None);
    for new in [
        number([0.0, 1.0, 0.1, 0.5]),
        color("#000000"),
        text("", 9),
        file(&["ttf"]),
        sound("heard"),
    ] {
        assert_eq!(refused(&new, earlier, true), Some(Refusal::Invalid));
        assert_eq!(refused(&new, now, true), None, "{new:?}");
    }
    let refusal = refused(&sound("heard"), now, false);
    assert_eq!(refusal, Some(Refusal::NotGranted));
}
