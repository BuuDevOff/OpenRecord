//! Browsing the plugin registry (ADR-0320): which listings a search and a
//! category keep, and what each one is to the plugins installed. Pure.

use openrecord_domain::plugin::PluginVersion;

use crate::ports::plugin_host::InstalledPlugin;
use crate::ports::plugin_registry::{PluginCategory, RegistryListing};

/// What a listing is to the plugins installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// Not installed.
    New,
    /// An older version, `from`, is installed.
    Update {
        /// The version installed.
        from: PluginVersion,
    },
    /// That version, or a newer one, is installed.
    Installed,
}

/// What `listing` is to `installed`.
#[must_use]
pub fn standing(listing: &RegistryListing, installed: &[InstalledPlugin]) -> Standing {
    match installed
        .iter()
        .find(|plugin| plugin.manifest.id == listing.id)
        .map(|plugin| plugin.manifest.version)
    {
        None => Standing::New,
        Some(from) if from < listing.version => Standing::Update { from },
        Some(_) => Standing::Installed,
    }
}

/// The places in `listings` of those in `category`, or in any, that hold
/// every word of `query` in their name, publisher, summary or identifier,
/// whatever the case; ordered by name, then identifier.
#[must_use]
pub fn browse(
    listings: &[RegistryListing],
    query: &str,
    category: Option<PluginCategory>,
) -> Vec<usize> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut kept: Vec<(String, usize)> = listings
        .iter()
        .enumerate()
        .filter(|(_, listing)| category.is_none() || listing.category == category)
        .filter(|(_, listing)| {
            let said = [
                listing.name.as_str(),
                &listing.publisher,
                &listing.summary,
                listing.id.as_str(),
            ]
            .map(str::to_lowercase);
            words
                .iter()
                .all(|word| said.iter().any(|text| text.contains(word)))
        })
        .map(|(index, listing)| (listing.name.to_lowercase(), index))
        .collect();
    kept.sort_by(|(a, at), (b, other)| {
        a.cmp(b)
            .then_with(|| listings[*at].id.as_str().cmp(listings[*other].id.as_str()))
    });
    kept.into_iter().map(|(_, index)| index).collect()
}

#[cfg(test)]
mod tests {
    use openrecord_domain::plugin::{
        PluginId, PluginKind, PluginLimits, PluginManifest, VersionRange,
    };

    use super::*;
    use crate::ports::plugin_host::PluginStatus;

    fn listing(id: &str, name: &str, category: Option<PluginCategory>) -> RegistryListing {
        RegistryListing {
            id: PluginId::parse(id).unwrap(),
            name: name.to_owned(),
            publisher: "Exemple Éditions".to_owned(),
            summary: format!("What {name} does."),
            category,
            version: PluginVersion::new(1, 2, 0),
            local_summary: std::collections::BTreeMap::new(),
            asks: Vec::new(),
        }
    }

    fn shelf() -> Vec<RegistryListing> {
        vec![
            listing("org.b.reverb", "Reverb", Some(PluginCategory::AudioEffect)),
            listing("org.a.notes", "notes", Some(PluginCategory::Widget)),
            listing("org.a.clock", "Clock", None),
            listing("org.a.notes2", "Notes", Some(PluginCategory::Widget)),
        ]
    }

    #[test]
    fn everything_is_listed_by_name_whatever_the_case() {
        assert_eq!(browse(&shelf(), "", None), [2, 1, 3, 0]);
        assert_eq!(browse(&shelf(), "  ", None), [2, 1, 3, 0]);
        assert_eq!(browse(&[], "", None), [] as [usize; 0]);
    }

    #[test]
    fn a_search_keeps_what_holds_every_word_in_any_of_its_texts() {
        let found = |query| browse(&shelf(), query, None);
        assert_eq!(found("NOTES"), [1, 3]);
        assert_eq!(found("éditions clock"), [2], "publisher and name");
        assert_eq!(found("org.b"), [0], "identifier");
        assert_eq!(found("reverb does"), [0], "summary");
        assert_eq!(found("reverb clock"), [] as [usize; 0]);
    }

    #[test]
    fn a_category_keeps_its_own_and_searches_within_them() {
        let widgets = Some(PluginCategory::Widget);
        assert_eq!(browse(&shelf(), "", widgets), [1, 3]);
        assert_eq!(browse(&shelf(), "reverb", widgets), [] as [usize; 0]);
        assert_eq!(
            browse(&shelf(), "", Some(PluginCategory::Theme)),
            [] as [usize; 0]
        );
    }

    #[test]
    fn a_listing_is_new_an_update_or_installed() {
        let notes = listing("org.a.notes", "Notes", None);
        let at = |version| InstalledPlugin {
            manifest: PluginManifest {
                id: notes.id.clone(),
                name: "Notes".into(),
                version,
                publisher: "Example".into(),
                license: "MIT".into(),
                kind: PluginKind::MediaProcess,
                host_api: VersionRange::compatible_with(PluginVersion::new(0, 1, 0)),
                capabilities: Vec::new(),
                limits: PluginLimits::DEFAULT,
            },
            granted: Vec::new(),
            previous: None,
            status: PluginStatus::Disabled,
        };
        assert_eq!(standing(&notes, &[]), Standing::New);
        let old = PluginVersion::new(1, 1, 9);
        assert_eq!(standing(&notes, &[at(old)]), Standing::Update { from: old });
        for version in [PluginVersion::new(1, 2, 0), PluginVersion::new(2, 0, 0)] {
            assert_eq!(standing(&notes, &[at(version)]), Standing::Installed);
        }
        let other = listing("org.a.clock", "Clock", None);
        assert_eq!(standing(&other, &[at(old)]), Standing::New);
    }
}
