//! Searching and filtering the platform catalog for the platform picker,
//! and the words the Settings pages use for its fields.
//!
//! Everything here works on the catalog slice it is given, not on the
//! domain's `PLATFORMS`, so tests can pass a synthetic catalog of the size
//! the real one is expected to reach.

use crate::locale::{text, Key, Language};
use openrecord_domain::platform::{
    AuthMethod, PlatformCategory, PlatformId, PlatformInfo, CUSTOM, CUSTOM_ID, PLUGIN, PLUGIN_ID,
};

/// Every category, in the order the filter lists them.
pub(in crate::views::settings) const CATEGORIES: [PlatformCategory; 6] = [
    PlatformCategory::Gaming,
    PlatformCategory::Social,
    PlatformCategory::Video,
    PlatformCategory::Regional,
    PlatformCategory::Professional,
    PlatformCategory::SelfHosted,
];

/// Stand-in for a destination whose platform is not in the catalog, so
/// its row still renders: a neutral grey badge, no documented endpoint.
pub(in crate::views::settings) const UNKNOWN_PLATFORM: PlatformInfo = PlatformInfo {
    id: "",
    name: "Unknown platform",
    brand_rgb: 0x006E_6884,
    category: PlatformCategory::SelfHosted,
    auth: AuthMethod::StreamKey,
    ingest: &[],
    limits: None,
    orientation: CUSTOM.orientation,
    restrictions: "",
    rtmp_audio_tracks: CUSTOM.rtmp_audio_tracks,
    docs_url: "",
};

/// The name of `platform` as the page shows it: its own, or that of the
/// stand-in in the language of the moment.
pub(in crate::views::settings) fn name_of(platform: &PlatformInfo) -> &'static str {
    if platform.id.is_empty() {
        crate::locale::say(crate::locale::Key::DestUnknownPlatform)
    } else {
        crate::locale::platform_name(platform, crate::locale::current())
    }
}

/// User-facing name of `category`.
pub(in crate::views::settings) fn category_label(
    category: PlatformCategory,
    language: Language,
) -> &'static str {
    let key = match category {
        PlatformCategory::Gaming => Key::PlatformGaming,
        PlatformCategory::Social => Key::PlatformSocial,
        PlatformCategory::Video => Key::PlatformVideo,
        PlatformCategory::Regional => Key::PlatformRegional,
        PlatformCategory::Professional => Key::PlatformProfessional,
        PlatformCategory::SelfHosted => Key::PlatformSelfHosted,
    };
    text(key, language)
}

/// How the user signs in to a platform, as the picker says it.
pub(in crate::views::settings) fn auth_label(auth: AuthMethod, language: Language) -> &'static str {
    let key = match auth {
        AuthMethod::StreamKey => Key::AuthKeyOnly,
        AuthMethod::OAuthOrStreamKey => Key::AuthEither,
        AuthMethod::OAuth => Key::AuthOAuth,
    };
    text(key, language)
}

/// Whether a destination can be added for `platform` today: sign-in is
/// not built yet, so platforms that only offer sign-in cannot.
pub(in crate::views::settings) fn is_selectable(platform: &PlatformInfo) -> bool {
    platform.auth != AuthMethod::OAuth
}

/// Whether `platform` is the user-defined server.
pub(in crate::views::settings) fn is_custom(platform: &PlatformInfo) -> bool {
    platform.id == CUSTOM_ID
}

/// The entry of `catalog` for `id`, or the plugin's, which is in none.
pub(in crate::views::settings) fn find_in<'a>(
    catalog: &'a [PlatformInfo],
    id: &PlatformId,
) -> Option<&'a PlatformInfo> {
    let plugin = (id.as_str() == PLUGIN_ID).then_some(&PLUGIN);
    catalog
        .iter()
        .find(|platform| platform.id == id.as_str())
        .or(plugin)
}

/// Whether the picker offers a plugin for `query` within `category`: with
/// the services of the user's own, and by its name in English or in
/// `language`.
pub(in crate::views::settings) fn offers_plugin(
    query: &str,
    category: Option<PlatformCategory>,
    language: Language,
) -> bool {
    let query = query.trim().to_lowercase();
    let named = crate::locale::platform_name(&PLUGIN, language);
    category.is_none_or(|category| category == PLUGIN.category)
        && [PLUGIN.name, named]
            .into_iter()
            .any(|name| name.to_lowercase().contains(&query))
}

/// How many platforms of `catalog`, the custom server aside, fall in each
/// category, in [`CATEGORIES`] order. Categories without platforms are
/// left out.
pub(in crate::views::settings) fn category_counts(
    catalog: &[PlatformInfo],
) -> Vec<(PlatformCategory, usize)> {
    CATEGORIES
        .into_iter()
        .map(|category| {
            let count = catalog
                .iter()
                .filter(|platform| !is_custom(platform) && platform.category == category)
                .count();
            (category, count)
        })
        .filter(|(_, count)| *count > 0)
        .collect()
}

/// How many platforms `catalog` holds, the custom server aside.
pub(in crate::views::settings) fn platform_count(catalog: &[PlatformInfo]) -> usize {
    catalog
        .iter()
        .filter(|platform| !is_custom(platform))
        .count()
}

/// How well `platform` matches the lower-cased `query`: lower is better,
/// `None` is no match.
fn rank(platform: &PlatformInfo, query: &str) -> Option<u8> {
    let name = platform.name.to_lowercase();
    let id = platform.id.to_lowercase();
    if name.starts_with(query) {
        Some(0)
    } else if name
        .split(|ch: char| !ch.is_alphanumeric())
        .any(|word| word.starts_with(query))
    {
        Some(1)
    } else if id.starts_with(query) {
        Some(2)
    } else if name.contains(query) || id.contains(query) {
        Some(3)
    } else if Language::ALL.into_iter().any(|language| {
        category_label(platform.category, language)
            .to_lowercase()
            .contains(query)
    }) {
        Some(4)
    } else {
        None
    }
}

/// The platforms the picker shows for `query` within `category` (`None`
/// for every category).
///
/// Matching ignores case (Unicode lower case) and looks at the name, the
/// identifier and the category name. Results come best first: names that
/// start with the query, then names with a word that does, then
/// identifiers that do, then names or identifiers that contain it, then
/// category names; ties keep catalog order. The custom server is always
/// last, whatever the query and the category, so there is always a way
/// out.
pub(in crate::views::settings) fn visible<'a>(
    catalog: &'a [PlatformInfo],
    query: &str,
    category: Option<PlatformCategory>,
) -> Vec<&'a PlatformInfo> {
    let query = query.trim().to_lowercase();
    let mut ranked: Vec<(u8, &PlatformInfo)> = catalog
        .iter()
        .filter(|platform| !is_custom(platform))
        .filter(|platform| category.is_none_or(|category| platform.category == category))
        .filter_map(|platform| {
            if query.is_empty() {
                Some((0, platform))
            } else {
                rank(platform, &query).map(|rank| (rank, platform))
            }
        })
        .collect();
    // A stable sort: equal ranks keep catalog order.
    ranked.sort_by_key(|(rank, _)| *rank);
    let mut platforms: Vec<&PlatformInfo> =
        ranked.into_iter().map(|(_, platform)| platform).collect();
    platforms.push(catalog.iter().find(|p| is_custom(p)).unwrap_or(&CUSTOM));
    platforms
}

#[cfg(test)]
mod tests {
    use openrecord_domain::platform::PLATFORMS;

    use super::*;
    use crate::views::settings::test_catalog::{entry, CATALOG};

    fn ids(platforms: &[&PlatformInfo]) -> Vec<&'static str> {
        platforms.iter().map(|platform| platform.id).collect()
    }

    #[test]
    fn an_empty_query_shows_every_platform_in_catalog_order_with_custom_last() {
        let all = visible(CATALOG, "", None);
        assert_eq!(all.len(), 31);
        assert_eq!(ids(&all), ids(&CATALOG.iter().collect::<Vec<_>>()));
        assert_eq!(all.last().map(|p| p.id), Some(CUSTOM_ID));
        // Blank queries are empty queries.
        assert_eq!(ids(&visible(CATALOG, "   ", None)), ids(&all));
    }

    #[test]
    fn each_category_filter_keeps_its_platforms_and_custom_last() {
        for (category, count) in category_counts(CATALOG) {
            let shown = visible(CATALOG, "", Some(category));
            assert_eq!(shown.len(), count + 1, "{category:?}");
            assert_eq!(shown.last().map(|p| p.id), Some(CUSTOM_ID));
            assert!(shown[..count].iter().all(|p| p.category == category));
        }
    }

    #[test]
    fn counts_skip_the_custom_server_and_empty_categories() {
        let counts = category_counts(CATALOG);
        assert_eq!(
            counts,
            vec![
                (PlatformCategory::Gaming, 8),
                (PlatformCategory::Social, 6),
                (PlatformCategory::Video, 5),
                (PlatformCategory::Regional, 5),
                (PlatformCategory::Professional, 4),
                (PlatformCategory::SelfHosted, 2),
            ]
        );
        assert_eq!(platform_count(CATALOG), 30);
        // Only Gaming platforms: the other categories disappear.
        assert_eq!(
            category_counts(&CATALOG[..8]),
            vec![(PlatformCategory::Gaming, 8)]
        );
    }

    #[test]
    fn matching_ignores_case_and_follows_unicode_lower_case() {
        for query in ["ÉMISSION", "émission", "Émi", "EMISSION LIVE"] {
            let shown = visible(CATALOG, query, None);
            let expected: &[&str] = if query == "EMISSION LIVE" {
                // "e" is not "é": only the custom server is left.
                &[CUSTOM_ID]
            } else {
                &["test-emission", CUSTOM_ID]
            };
            assert_eq!(ids(&shown), expected, "{query}");
        }
        assert_eq!(
            ids(&visible(CATALOG, "TEST PLATFORM 0", None)),
            [
                "test-01",
                "test-02",
                "test-04",
                "test-06",
                "live-relay-test",
                "test-08",
                CUSTOM_ID
            ]
        );
    }

    #[test]
    fn results_rank_name_then_word_then_id_then_substring() {
        // "Live Test Arena" starts with it, "Émission Live Test" has a
        // word that does, "live-relay-test" is an identifier that does,
        // "Testalive Platform" only contains it.
        assert_eq!(
            ids(&visible(CATALOG, "live", None)),
            [
                "test-arena",
                "test-emission",
                "live-relay-test",
                "test-05",
                CUSTOM_ID
            ]
        );
    }

    #[test]
    fn ties_keep_catalog_order() {
        let shown = visible(CATALOG, "test platform 2", None);
        assert_eq!(
            ids(&shown),
            [
                "test-20", "test-21", "test-22", "test-23", "test-24", "test-25", "test-26",
                "test-27", "test-28", "test-29", CUSTOM_ID
            ]
        );
    }

    #[test]
    fn a_category_name_finds_its_platforms_after_better_matches() {
        let shown = visible(CATALOG, "regional", None);
        assert_eq!(
            ids(&shown),
            ["test-20", "test-21", "test-22", "test-23", "test-24", CUSTOM_ID]
        );
        // Combined with a filter of another category: nothing but custom.
        assert_eq!(
            ids(&visible(
                CATALOG,
                "regional",
                Some(PlatformCategory::Gaming)
            )),
            [CUSTOM_ID]
        );
    }

    #[test]
    fn no_match_leaves_only_the_custom_server() {
        assert_eq!(ids(&visible(CATALOG, "zzz", None)), [CUSTOM_ID]);
        assert_eq!(
            ids(&visible(CATALOG, "zzz", Some(PlatformCategory::Video))),
            [CUSTOM_ID]
        );
    }

    #[test]
    fn sign_in_only_platforms_cannot_be_picked() {
        assert!(!is_selectable(entry("test-04")));
        assert!(is_selectable(entry("test-02")));
        assert!(is_selectable(entry("test-01")));
        assert!(is_selectable(&CUSTOM));
        assert_eq!(
            auth_label(AuthMethod::OAuth, Language::English),
            "Sign-in only: not available yet"
        );
    }

    /// Holds whatever the real catalog contains, so it keeps passing when
    /// the catalog grows.
    #[test]
    fn the_real_catalog_lists_everything_with_custom_last() {
        let all = visible(PLATFORMS, "", None);
        assert_eq!(all.len(), PLATFORMS.len());
        assert_eq!(all.last().map(|p| p.id), Some(CUSTOM_ID));
        assert_eq!(
            ids(&visible(PLATFORMS, "no such platform", None)),
            [CUSTOM_ID]
        );
        let counted: usize = category_counts(PLATFORMS).iter().map(|(_, n)| n).sum();
        assert_eq!(counted, platform_count(PLATFORMS));
        assert_eq!(platform_count(PLATFORMS) + 1, PLATFORMS.len());
    }

    #[test]
    fn lookups_use_the_catalog_they_are_given() {
        let id = PlatformId::new("test-emission");
        assert_eq!(
            find_in(CATALOG, &id).map(|p| p.name),
            Some("Émission Live Test")
        );
        assert!(find_in(PLATFORMS, &id).is_none());
        assert!(find_in(CATALOG, &PlatformId::custom()).is_some());
    }

    #[test]
    fn every_category_has_a_label() {
        for language in Language::ALL {
            for category in CATEGORIES {
                assert_ne!(category_label(category, language), "");
            }
        }
    }

    #[test]
    fn a_category_is_found_by_its_name_in_any_language() {
        let gaming: Vec<&str> = CATALOG
            .iter()
            .filter(|p| !is_custom(p) && p.category == PlatformCategory::Gaming)
            .map(|p| p.id)
            .collect();
        assert_ne!(gaming.len(), 0);
        for query in ["gaming", "jeux vid"] {
            let found = ids(&visible(CATALOG, query, None));
            for id in &gaming {
                assert!(found.contains(id), "{query}: {id}");
            }
        }
    }
}
