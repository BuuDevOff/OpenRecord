//! The report of an import, once the plugin registry was asked what it
//! offers (ADR-0457). Pure: nothing is downloaded, nothing is installed.

use openrecord_domain::plugin::PluginId;

use crate::ports::plugin_registry::RegistryShelf;
use crate::ports::scene_report::{ImportLine, ImportState};

/// A plugin the registry offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferedPlugin {
    /// Its identifier.
    pub id: PluginId,
    /// Its name, as the registry gives it.
    pub name: String,
}

/// A line of the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportLine {
    /// What the adapter said. Its state is [`ImportState::PluginNeeded`]
    /// only when `offered` holds a plugin.
    pub line: ImportLine,
    /// The plugin that stands for it.
    pub offered: Option<OfferedPlugin>,
    /// Whether a plugin is meant for it and the registry does not offer it.
    pub no_equivalent_yet: bool,
}

/// What an import made of a file, thing by thing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReport {
    /// Every line, in the order of the adapter.
    pub lines: Vec<ReportLine>,
}

impl ImportReport {
    /// The report of `lines`. A plugin is named only when `shelf`, the last
    /// list of the registry accepted, offers it; without one, what needs
    /// it is not supported.
    #[must_use]
    pub fn new(lines: Vec<ImportLine>, shelf: Option<&RegistryShelf>) -> Self {
        let settle = |mut line: ImportLine| {
            let needs = line.state == ImportState::PluginNeeded;
            let offered = line
                .plugin
                .as_ref()
                .filter(|_| needs)
                .and_then(|id| shelf?.listings.iter().find(|listing| listing.id == *id))
                .map(|listing| OfferedPlugin {
                    id: listing.id.clone(),
                    name: listing.name.clone(),
                });
            let no_equivalent_yet = needs && offered.is_none();
            if no_equivalent_yet {
                line.state = ImportState::NotSupported;
            }
            ReportLine {
                line,
                offered,
                no_equivalent_yet,
            }
        };
        Self {
            lines: lines.into_iter().map(settle).collect(),
        }
    }

    /// How many lines are in `state`.
    #[must_use]
    pub fn count(&self, state: ImportState) -> usize {
        self.lines
            .iter()
            .filter(|line| line.line.state == state)
            .count()
    }

    /// The lines in `state`, or all of them.
    pub fn in_state(&self, state: Option<ImportState>) -> impl Iterator<Item = &ReportLine> {
        self.lines
            .iter()
            .filter(move |line| state.is_none_or(|state| line.line.state == state))
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::plugin::PluginVersion;

    use super::*;
    use crate::ports::plugin_registry::RegistryListing;
    use crate::ports::scene_report::{ImportReason, ImportedThing};

    fn line(name: &str, state: ImportState, plugin: Option<&str>) -> ImportLine {
        ImportLine {
            name: name.into(),
            id: "some_id".into(),
            thing: ImportedThing::Filter,
            of: Some("Camera".into()),
            state,
            reasons: Vec::new(),
            settings: Vec::new(),
            plugin: plugin.map(|id| PluginId::parse(id).unwrap()),
        }
    }

    fn shelf(id: &str) -> RegistryShelf {
        RegistryShelf {
            listings: vec![RegistryListing {
                id: PluginId::parse(id).unwrap(),
                name: "OR Blur".into(),
                publisher: String::new(),
                summary: String::new(),
                local_summary: std::collections::BTreeMap::new(),
                category: None,
                version: PluginVersion::new(1, 0, 0),
                asks: Vec::new(),
            }],
            expired: false,
        }
    }

    #[test]
    fn a_plugin_is_named_only_when_the_registry_offers_it() {
        let blur = || {
            vec![line(
                "Blur",
                ImportState::PluginNeeded,
                Some("studio.openrecord.blur"),
            )]
        };
        let offered = ImportReport::new(blur(), Some(&shelf("studio.openrecord.blur")));
        assert_eq!(offered.count(ImportState::PluginNeeded), 1);
        assert_eq!(offered.lines[0].offered.as_ref().unwrap().name, "OR Blur");
        assert!(!offered.lines[0].no_equivalent_yet);

        for shelf in [None, Some(&shelf("studio.openrecord.glow"))] {
            let report = ImportReport::new(blur(), shelf);
            assert_eq!(report.count(ImportState::PluginNeeded), 0);
            assert_eq!(report.count(ImportState::NotSupported), 1);
            assert_eq!(report.lines[0].offered, None);
            assert!(report.lines[0].no_equivalent_yet);
        }
    }

    #[test]
    fn lines_are_counted_and_filtered_by_state() {
        let mut lost = line("Text", ImportState::Compatible, None);
        lost.lose(ImportReason::Font);
        lost.lose(ImportReason::Font);
        assert_eq!(lost.reasons, [ImportReason::Font]);
        let lines = vec![
            line("Screen", ImportState::Compatible, None),
            lost,
            line("Odd", ImportState::NotSupported, None),
        ];
        let report = ImportReport::new(lines, None);
        let counts = ImportState::ALL.map(|state| report.count(state));
        assert_eq!(counts, [1, 0, 1, 0, 1]);
        assert!(!report.lines[2].no_equivalent_yet);
        assert_eq!(report.in_state(None).count(), 3);
        let partly: Vec<_> = report
            .in_state(Some(ImportState::Partly))
            .map(|line| line.line.name.as_str())
            .collect();
        assert_eq!(partly, ["Text"]);
    }
}
