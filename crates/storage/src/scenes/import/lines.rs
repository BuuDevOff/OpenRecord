//! The lines of the report (ADR-0457): what becomes of each thing of the
//! file, before the converter adds what it lost on the way.

use openrecord_application::ports::scene_import::{ImportLoss, ImportNote};
use openrecord_application::ports::scene_report::{
    ImportLine, ImportReason, ImportState, ImportedThing,
};
use serde_json::Value;

use super::table::{self, Here, Row};
use super::{clean_name, number, RawFilter, RawSource};

/// Most settings a line names.
const MOST_SETTINGS: usize = 12;

/// A line about `name`, brought as it was.
pub(super) fn line(name: &str, id: &str, thing: ImportedThing) -> ImportLine {
    ImportLine {
        name: name.to_owned(),
        // An identifier is as untrusted as a name.
        id: clean_name(id, ""),
        thing,
        of: None,
        state: ImportState::Compatible,
        reasons: Vec::new(),
        settings: Vec::new(),
        plugin: None,
    }
}

/// Nothing is brought of `line`, for `reason` if there is one to say.
pub(super) fn leave_out(line: &mut ImportLine, reason: Option<ImportReason>) {
    line.state = ImportState::NotSupported;
    // What it lost says nothing once all of it is.
    line.reasons = reason.into_iter().collect();
    line.settings.clear();
    line.plugin = None;
}

/// What the kind `id`, set to `settings`, becomes.
fn by_kind(line: &mut ImportLine, id: &str, settings: &Value) {
    let Some(row) = table::row(id) else {
        return leave_out(line, None);
    };
    match row.here {
        Here::Nothing => leave_out(line, None),
        Here::Sound => leave_out(line, Some(ImportReason::Sound)),
        Here::SoundEffect => leave_out(line, Some(ImportReason::SoundEffect)),
        Here::Plugin(name) => {
            line.state = ImportState::PluginNeeded;
            line.plugin = table::plugin(name);
        }
        _ => {
            if row.converted {
                line.state = ImportState::Converted;
            }
            for setting in unread(row, settings) {
                lose_setting(line, setting);
            }
        }
    }
}

/// The settings of a source or of a filter that the import does not read.
/// One that is off or empty says nothing.
fn unread<'a>(row: &'a Row, settings: &'a Value) -> impl Iterator<Item = &'a str> {
    let says = |value: &Value| match value {
        Value::Null => false,
        Value::Bool(on) => *on,
        Value::String(text) => !text.is_empty(),
        Value::Array(all) => !all.is_empty(),
        Value::Object(all) => !all.is_empty(),
        Value::Number(_) => true,
    };
    settings
        .as_object()
        .into_iter()
        .flatten()
        .filter(move |(name, value)| !row.reads.contains(&name.as_str()) && says(value))
        .map(|(name, _)| name.as_str())
}

/// The setting `name` was lost.
pub(super) fn lose_setting(line: &mut ImportLine, name: &str) {
    line.lose(ImportReason::Settings);
    let name = clean_name(name, "");
    if line.settings.len() < MOST_SETTINGS && !name.is_empty() && !line.settings.contains(&name) {
        line.settings.push(name);
    }
}

/// The line of `source`, called `name` here, by its kind.
pub(super) fn of_source(source: &RawSource, name: &str) -> ImportLine {
    let mut line = line(name, &source.id, ImportedThing::Source);
    by_kind(&mut line, &source.id, &source.settings);
    if matches!(
        line.state,
        ImportState::Compatible | ImportState::Converted | ImportState::Partly
    ) && source.own_volume
    {
        line.lose(ImportReason::Volume);
    }
    line
}

/// The line of `filter`, on `of`, by its kind.
pub(super) fn of_filter(filter: &RawFilter, of: &str) -> ImportLine {
    let mut line = line(
        &clean_name(&filter.name, "Filter"),
        &filter.id,
        ImportedThing::Filter,
    );
    line.of = Some(of.to_owned());
    by_kind(&mut line, &filter.id, &filter.settings);
    line
}

/// The lines of `filters`, all left out with what they were on.
pub(super) fn left_out(filters: &[RawFilter], of: &str, why: ImportReason) -> Vec<ImportLine> {
    filters
        .iter()
        .map(|filter| {
            let mut line = of_filter(filter, of);
            leave_out(&mut line, Some(why));
            line
        })
        .collect()
}

/// Whether the sound of `source`, as the file keeps it, was changed.
pub(super) fn own_volume(source: &Value) -> bool {
    let differs = |key, plain: f64| (number(source, key, plain) - plain).abs() > 0.001;
    differs("volume", 1.0)
        || differs("balance", 0.5)
        || differs("sync", 0.0)
        || differs("monitoring_type", 0.0)
        || super::flag(source, "muted", false)
}

/// What the lines say in the words of the message after an import, once
/// for each name.
pub(super) fn notes(lines: &[ImportLine]) -> Vec<ImportNote> {
    let mut notes = Vec::new();
    for line in lines {
        let mut add = |name: &str, loss| {
            let note = ImportNote {
                name: name.to_owned(),
                loss,
            };
            if !notes.contains(&note) {
                notes.push(note);
            }
        };
        let brought = !matches!(
            line.state,
            ImportState::NotSupported | ImportState::PluginNeeded
        );
        let elsewhere = [
            ImportReason::Unused,
            ImportReason::Missing,
            ImportReason::OwnerLeftOut,
            ImportReason::NeverBrought,
        ];
        if line.reasons.iter().any(|why| elsewhere.contains(why)) {
            continue;
        }
        match (&line.of, line.thing) {
            (Some(owner), _) if !brought => add(owner, ImportLoss::Filters),
            (None, ImportedThing::Source)
                if !brought && !line.reasons.contains(&ImportReason::Sound) =>
            {
                add(&line.name, ImportLoss::Unknown);
            }
            _ => {
                for reason in &line.reasons {
                    if let Some(loss) = loss(*reason) {
                        add(&line.name, loss);
                    }
                }
            }
        }
    }
    notes
}

/// What the message says of `reason`; `None` for what only the report says.
const fn loss(reason: ImportReason) -> Option<ImportLoss> {
    match reason {
        ImportReason::Target => Some(ImportLoss::Target),
        ImportReason::Content => Some(ImportLoss::Content),
        ImportReason::Sound => Some(ImportLoss::Sound),
        ImportReason::Blend
        | ImportReason::Bounds
        | ImportReason::GroupBox
        | ImportReason::Nested
        | ImportReason::TooMany => Some(ImportLoss::Look),
        _ => None,
    }
}
