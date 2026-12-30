//! What the discovery page puts forward and in which rows, from the signed
//! list and the shop window (ADR-0453). Pure: a plugin the list does not
//! hold is never in a row, whatever the shop window says.

use openrecord_application::ports::plugin_registry::{PluginCategory, RegistryListing};
use openrecord_application::ports::plugin_showcase::Showcase;
use openrecord_application::services::plugin_shelf::browse;
use openrecord_domain::plugin::PluginId;

/// With fewer plugins than this, one list says it all: rows would show the
/// same few again and again.
const FEW: usize = 8;
/// Fewest plugins a row of its own is made for.
const ROW: usize = 3;
/// Most plugins in a row.
const LONGEST: usize = 20;

/// Why plugins are in a row together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reason {
    /// Downloaded more than usual lately.
    Trending,
    /// New in the registry.
    Fresh,
    /// With a new version.
    Updated,
    /// Of one category.
    Category(PluginCategory),
    /// All there are.
    All,
}

/// A row: why, and the places of its plugins in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Shelf {
    pub reason: Reason,
    pub plugins: Vec<usize>,
}

/// The places of `named` in `listings`, in their order, each once.
fn places(listings: &[RegistryListing], named: &[PluginId]) -> Vec<usize> {
    let mut found = Vec::new();
    for id in named {
        if let Some(at) = listings.iter().position(|listing| listing.id == *id) {
            if !found.contains(&at) {
                found.push(at);
            }
        }
    }
    found.truncate(LONGEST);
    found
}

/// The rows of the discovery page.
pub(super) fn shelves(listings: &[RegistryListing], showcase: Option<&Showcase>) -> Vec<Shelf> {
    let all = Shelf {
        reason: Reason::All,
        plugins: browse(listings, "", None),
    };
    if listings.len() < FEW {
        return vec![all];
    }
    let mut rows = Vec::new();
    if let Some(showcase) = showcase {
        for (reason, named) in [
            (Reason::Trending, &showcase.trending),
            (Reason::Fresh, &showcase.fresh),
            (Reason::Updated, &showcase.updated),
        ] {
            rows.push(Shelf {
                reason,
                plugins: places(listings, named),
            });
        }
    }
    for category in PluginCategory::ALL {
        let mut plugins = browse(listings, "", Some(category));
        plugins.truncate(LONGEST);
        rows.push(Shelf {
            reason: Reason::Category(category),
            plugins,
        });
    }
    rows.retain(|row| row.plugins.len() >= ROW);
    rows.push(all);
    rows
}

/// The plugin across the top of the page, and what is said of it: the one
/// the shop window puts forward, or else the first of its lists, or of the
/// list itself. `None` for an empty list.
pub(super) fn billed(
    listings: &[RegistryListing],
    showcase: Option<&Showcase>,
) -> Option<(usize, Option<Reason>)> {
    let Some(showcase) = showcase else {
        return browse(listings, "", None).first().map(|at| (*at, None));
    };
    let lists = [
        (Reason::Trending, &showcase.trending),
        (Reason::Fresh, &showcase.fresh),
        (Reason::Updated, &showcase.updated),
    ];
    let featured: Vec<PluginId> = showcase.featured.iter().cloned().collect();
    let at = places(listings, &featured)
        .into_iter()
        .chain(lists.iter().flat_map(|(_, named)| places(listings, named)))
        .chain(browse(listings, "", None))
        .next()?;
    let why = lists
        .iter()
        .find(|(_, named)| named.contains(&listings[at].id))
        .map(|(reason, _)| *reason);
    Some((at, why))
}

#[cfg(test)]
mod tests {
    use openrecord_domain::plugin::PluginVersion;

    use super::*;

    fn id(number: usize) -> PluginId {
        PluginId::parse(&format!("org.example.p{number}")).unwrap()
    }

    /// `count` plugins, every other one a widget, the rest sources.
    fn list(count: usize) -> Vec<RegistryListing> {
        (0..count)
            .map(|number| RegistryListing {
                id: id(number),
                name: format!("P{number:02}"),
                publisher: String::new(),
                summary: String::new(),
                local_summary: std::collections::BTreeMap::new(),
                category: Some(if number % 2 == 0 {
                    PluginCategory::Widget
                } else {
                    PluginCategory::Source
                }),
                version: PluginVersion::new(1, 0, 0),
                asks: Vec::new(),
            })
            .collect()
    }

    #[test]
    fn a_few_plugins_are_one_list_whatever_the_shop_window_says() {
        let showcase = Showcase {
            trending: vec![id(1), id(0), id(2)],
            ..Showcase::default()
        };
        let rows = shelves(&list(3), Some(&showcase));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].reason, Reason::All);
        assert_eq!(rows[0].plugins, [0, 1, 2]);
    }

    #[test]
    fn rows_keep_the_order_said_and_hold_only_what_the_list_holds() {
        let showcase = Showcase {
            trending: vec![id(5), id(99), id(2), id(5), id(1)],
            // Too few to be a row.
            fresh: vec![id(3), id(98)],
            ..Showcase::default()
        };
        let rows = shelves(&list(9), Some(&showcase));
        let reasons: Vec<Reason> = rows.iter().map(|row| row.reason).collect();
        assert_eq!(
            reasons,
            [
                Reason::Trending,
                Reason::Category(PluginCategory::Source),
                Reason::Category(PluginCategory::Widget),
                Reason::All
            ]
        );
        assert_eq!(rows[0].plugins, [5, 2, 1]);
        assert_eq!(rows[3].plugins.len(), 9);
        assert_eq!(shelves(&list(9), None).len(), 3);
    }

    #[test]
    fn the_one_across_the_page_is_the_one_put_forward_when_the_list_has_it() {
        let listings = list(4);
        let mut showcase = Showcase {
            featured: Some(id(2)),
            fresh: vec![id(2)],
            trending: vec![id(3)],
            ..Showcase::default()
        };
        assert_eq!(
            billed(&listings, Some(&showcase)),
            Some((2, Some(Reason::Fresh)))
        );
        showcase.featured = Some(id(77));
        assert_eq!(
            billed(&listings, Some(&showcase)),
            Some((3, Some(Reason::Trending)))
        );
        assert_eq!(
            billed(&listings, Some(&Showcase::default())),
            Some((0, None))
        );
        assert_eq!(billed(&listings, None), Some((0, None)));
        assert_eq!(billed(&[], Some(&showcase)), None);
    }
}
