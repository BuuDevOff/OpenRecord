//! The settings of a plugin source in the scene file (version 20,
//! ADR-0450), and the step that gives the sources of older files none.

use std::collections::BTreeMap;

use openrecord_domain::source::SourceKind;

use super::{Migration, TargetV1};

/// The plugin source a file spells.
pub(super) fn kind(plugin: Option<TargetV1>, settings: BTreeMap<String, String>) -> SourceKind {
    SourceKind::Plugin {
        plugin: plugin.map(TargetV1::into_target),
        settings,
    }
}

/// Version 19 to 20: no plugin source has a setting.
pub(in crate::scenes) const V19_TO_V20: Migration = Migration {
    from: 19,
    apply: v19_to_v20,
};

fn v19_to_v20(value: &mut serde_json::Value) -> Result<(), ()> {
    let sources = value
        .get_mut("collection")
        .and_then(|collection| collection.get_mut("sources"))
        .and_then(serde_json::Value::as_array_mut)
        .ok_or(())?;
    for source in sources {
        let kind = source.get_mut("kind").ok_or(())?;
        if kind.get("type").and_then(serde_json::Value::as_str) == Some("plugin") {
            let kind = kind.as_object_mut().ok_or(())?;
            kind.insert("settings".into(), serde_json::Map::new().into());
        }
    }
    Ok(())
}
