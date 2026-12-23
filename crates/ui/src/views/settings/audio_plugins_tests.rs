use openrecord_domain::plugin::PluginId;

use super::*;

fn tone() -> PluginId {
    PluginId::parse("org.example.tone").expect("an identifier")
}

#[test]
fn an_input_says_where_its_plugin_stands_in_both_languages() {
    let kind = InputKind::of_plugin(&tone());
    let source = |state, late| {
        [PluginSoundSource {
            plugin: tone(),
            name: "A Tone".into(),
            state,
            late,
        }]
    };
    assert_eq!(
        words(&InputKind::DefaultCapture, None, Language::English),
        None
    );
    let states = [
        PluginSoundState::Running,
        PluginSoundState::Starting,
        PluginSoundState::Off,
        PluginSoundState::Stopped,
    ];
    let mut seen = Vec::new();
    for language in [Language::English, Language::French] {
        for state in states {
            let said = words(&kind, Some(&source(state, 0)), language).expect("a plugin");
            assert!(said.contains("A Tone"), "{said}");
            assert!(!seen.contains(&said), "{said}");
            seen.push(said);
        }
        // Removed: only its identifier is known.
        let removed = words(&kind, Some(&[]), language).expect("a plugin");
        assert!(removed.contains("org.example.tone"), "{removed}");
        // As right for one piece as for many.
        for count in [1, 7] {
            let late = words(
                &kind,
                Some(&source(PluginSoundState::Running, count)),
                language,
            );
            let late = late.expect("a plugin");
            assert!(late.contains("A Tone. "), "{late}");
            assert!(late.ends_with(&format!(": {count}.")), "{late}");
        }
        seen.push(words(&kind, None, language).expect("a plugin"));
    }
}
