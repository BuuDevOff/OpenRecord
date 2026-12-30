//! The trust store, `plugin-trust.json` (ADR-0064, ADR-0233): which keys
//! may sign the registry index, which may sign packages, and where the
//! registry is.
//!
//! ```json
//! {
//!   "format": "openrecord.plugin-trust",
//!   "version": 1,
//!   "registry": {
//!     "url": "https://plugins.example.org/v1/",
//!     "keys": ["<64 hex digits>"]
//!   },
//!   "publishers": [
//!     {"name": "Example", "key": "<64 hex digits>", "id_prefix": "org.example."}
//!   ]
//! }
//! ```
//!
//! Read strictly, like the manifest: at most 64 KiB, no unknown field, no
//! field twice, every key 64 lower-case hexadecimal digits and listed
//! once, a registry address in `https`, at most 64 publishers. A key has
//! one scope: a registry key signs only the index, a publisher key only
//! packages, and only those whose identifier starts with its
//! `id_prefix` when it has one. A missing file is an empty store: no
//! registry and no publisher.
//!
//! A file that names no registry gets Open Record's
//! ([`TrustStore::or_open_record`], ADR-0448): the list at
//! openrecord.studio, signed there with a key that never leaves the server.
//! The file's own registry wins, and a file that cannot be read trusts
//! nobody.

use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::Path;

use openrecord_domain::plugin::PluginId;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::signature::PublicKey;

/// The trust store's file name in the configuration folder.
pub const TRUST_FILE_NAME: &str = "plugin-trust.json";

/// The envelope's `format`.
pub const TRUST_FORMAT: &str = "openrecord.plugin-trust";

/// The format version this build reads.
pub const TRUST_VERSION: u64 = 1;

/// Largest trust store, in bytes.
pub const MAX_TRUST_BYTES: usize = 64 * 1024;

/// Most publishers a trust store lists.
pub const MAX_PUBLISHERS: usize = 64;

/// Longest publisher name, in characters.
const MAX_NAME_CHARS: usize = 64;

/// Longest registry address, in bytes.
const MAX_URL_BYTES: usize = 2048;

/// Most registry keys (a current one and the next, during a rotation).
const MAX_REGISTRY_KEYS: usize = 4;

/// Where the list of Open Record's own registry is.
pub const OPEN_RECORD_REGISTRY: &str = "https://openrecord.studio/api/plugins/registry/v2/";

/// The key that signs it.
pub const OPEN_RECORD_REGISTRY_KEY: &str =
    "b20392291de039b83cd5c8d2e4249636dde1e2d89a7461c4703999d4d4d56a95";

/// The registry the user trusts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registry {
    /// Where the index and the packages are, in `https`.
    pub url: String,
    /// Keys that may sign the index.
    pub keys: Vec<PublicKey>,
}

/// A publisher whose key may sign packages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Publisher {
    /// The name shown with the key.
    pub name: String,
    /// The key.
    pub key: PublicKey,
    /// When set, the key signs only plugins whose identifier starts with
    /// it, such as `org.example.`.
    pub id_prefix: Option<String>,
}

/// The keys the user trusts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrustStore {
    registry: Option<Registry>,
    publishers: Vec<Publisher>,
}

/// Why a trust store was refused. Carries no text from the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum TrustError {
    /// The file could not be read.
    #[error("the trust store could not be read")]
    Unreadable,
    /// Larger than 64 KiB.
    #[error("the trust store is larger than 64 KiB")]
    TooLarge,
    /// Not the format, or a field missing, unknown, given twice or of the
    /// wrong type.
    #[error("the trust store is not in its format")]
    Malformed,
    /// A newer format version.
    #[error("the trust store is in a newer format than this build reads")]
    Newer,
    /// A key is not 64 lower-case hexadecimal digits.
    #[error("a key in the trust store is not 64 lower-case hexadecimal digits")]
    BadKey,
    /// A key is listed twice, or in both scopes.
    #[error("a key is listed twice in the trust store")]
    DuplicateKey,
    /// The registry address is not `https`, or too long.
    #[error("the registry address is not an https address")]
    BadUrl,
    /// A name or an identifier prefix breaks its rule, or too many
    /// entries.
    #[error("a publisher in the trust store breaks a rule")]
    BadPublisher,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    format: String,
    version: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    registry: Option<WireRegistry>,
    #[serde(default)]
    publishers: Vec<WirePublisher>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireRegistry {
    url: String,
    keys: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WirePublisher {
    name: String,
    key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id_prefix: Option<String>,
}

impl TrustStore {
    /// A store with `registry` and `publishers`, checked by the rules of
    /// the file.
    pub fn new(registry: Option<Registry>, publishers: Vec<Publisher>) -> Result<Self, TrustError> {
        let store = Self {
            registry,
            publishers,
        };
        store.check()?;
        Ok(store)
    }

    /// Read the store at `path`; a missing file is an empty store.
    pub fn load(path: &Path) -> Result<Self, TrustError> {
        match std::fs::read(path) {
            Ok(bytes) => Self::decode(&bytes),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(_) => Err(TrustError::Unreadable),
        }
    }

    /// The store with Open Record's registry when it names none.
    #[must_use]
    pub fn or_open_record(self) -> Self {
        let Some(key) = PublicKey::from_hex(OPEN_RECORD_REGISTRY_KEY) else {
            return self;
        };
        if self.registry.is_some() {
            return self;
        }
        let registry = Registry {
            url: OPEN_RECORD_REGISTRY.to_owned(),
            keys: vec![key],
        };
        // Refused only when the user gave that key to a publisher.
        Self::new(Some(registry), self.publishers.clone()).unwrap_or(self)
    }

    /// Read a store from the bytes of its file.
    pub fn decode(bytes: &[u8]) -> Result<Self, TrustError> {
        if bytes.len() > MAX_TRUST_BYTES {
            return Err(TrustError::TooLarge);
        }
        let wire: Wire = serde_json::from_slice(bytes).map_err(|_| TrustError::Malformed)?;
        if wire.format != TRUST_FORMAT || wire.version == 0 {
            return Err(TrustError::Malformed);
        }
        if wire.version > TRUST_VERSION {
            return Err(TrustError::Newer);
        }
        let registry = wire
            .registry
            .map(|registry| {
                Ok(Registry {
                    url: registry.url,
                    keys: registry
                        .keys
                        .iter()
                        .map(|key| PublicKey::from_hex(key).ok_or(TrustError::BadKey))
                        .collect::<Result<_, _>>()?,
                })
            })
            .transpose()?;
        let publishers = wire
            .publishers
            .into_iter()
            .map(|publisher| {
                Ok(Publisher {
                    key: PublicKey::from_hex(&publisher.key).ok_or(TrustError::BadKey)?,
                    name: publisher.name,
                    id_prefix: publisher.id_prefix,
                })
            })
            .collect::<Result<_, _>>()?;
        Self::new(registry, publishers)
    }

    /// The bytes of the store's file.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let wire = Wire {
            format: TRUST_FORMAT.to_owned(),
            version: TRUST_VERSION,
            registry: self.registry.as_ref().map(|registry| WireRegistry {
                url: registry.url.clone(),
                keys: registry.keys.iter().map(PublicKey::to_hex).collect(),
            }),
            publishers: self
                .publishers
                .iter()
                .map(|publisher| WirePublisher {
                    name: publisher.name.clone(),
                    key: publisher.key.to_hex(),
                    id_prefix: publisher.id_prefix.clone(),
                })
                .collect(),
        };
        // Strings and numbers only: serialising cannot fail.
        serde_json::to_vec_pretty(&wire).unwrap_or_default()
    }

    /// The registry, if the user trusts one.
    #[must_use]
    pub fn registry(&self) -> Option<&Registry> {
        self.registry.as_ref()
    }

    /// The publishers.
    #[must_use]
    pub fn publishers(&self) -> &[Publisher] {
        &self.publishers
    }

    /// Whether `key` may sign the registry index.
    #[must_use]
    pub fn signs_index(&self, key: PublicKey) -> bool {
        self.registry
            .as_ref()
            .is_some_and(|registry| registry.keys.contains(&key))
    }

    /// The publisher whose `key` may sign the package of `id`, if any.
    #[must_use]
    pub fn publisher_for(&self, key: PublicKey, id: &PluginId) -> Option<&Publisher> {
        self.publishers.iter().find(|publisher| {
            publisher.key == key
                && publisher
                    .id_prefix
                    .as_deref()
                    .is_none_or(|prefix| id.as_str().starts_with(prefix))
        })
    }

    fn check(&self) -> Result<(), TrustError> {
        let mut seen = HashSet::new();
        if let Some(registry) = &self.registry {
            let url = registry.url.as_str();
            if !url.starts_with("https://")
                || url.len() <= "https://".len()
                || url.len() > MAX_URL_BYTES
                || url.chars().any(|c| c.is_control() || c.is_whitespace())
            {
                return Err(TrustError::BadUrl);
            }
            if registry.keys.is_empty() || registry.keys.len() > MAX_REGISTRY_KEYS {
                return Err(TrustError::BadKey);
            }
            for key in &registry.keys {
                if !seen.insert(*key) {
                    return Err(TrustError::DuplicateKey);
                }
            }
        }
        if self.publishers.len() > MAX_PUBLISHERS {
            return Err(TrustError::BadPublisher);
        }
        for publisher in &self.publishers {
            let chars = publisher.name.chars().count();
            if chars == 0
                || chars > MAX_NAME_CHARS
                || publisher.name.chars().any(char::is_control)
                || publisher
                    .id_prefix
                    .as_deref()
                    .is_some_and(|p| !is_prefix(p))
            {
                return Err(TrustError::BadPublisher);
            }
            if !seen.insert(publisher.key) {
                return Err(TrustError::DuplicateKey);
            }
        }
        Ok(())
    }
}

/// Whether `prefix` is the start of a plugin identifier ending at a dot,
/// such as `org.example.`.
fn is_prefix(prefix: &str) -> bool {
    prefix
        .strip_suffix('.')
        .is_some_and(|name| PluginId::parse(&format!("{name}.x")).is_ok() && !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signature::SigningKey;

    fn key(seed: u8) -> PublicKey {
        SigningKey::from_seed(&[seed; 32]).public_key()
    }

    fn store() -> TrustStore {
        TrustStore::new(
            Some(Registry {
                url: "https://plugins.example.org/v1/".into(),
                keys: vec![key(1)],
            }),
            vec![
                Publisher {
                    name: "Example".into(),
                    key: key(2),
                    id_prefix: Some("org.example.".into()),
                },
                Publisher {
                    name: "Anyone".into(),
                    key: key(3),
                    id_prefix: None,
                },
            ],
        )
        .unwrap()
    }

    fn id(text: &str) -> PluginId {
        PluginId::parse(text).unwrap()
    }

    #[test]
    fn a_store_round_trips_through_its_file() {
        let store = store();
        assert_eq!(TrustStore::decode(&store.encode()), Ok(store));
    }

    #[test]
    fn keys_have_one_scope_and_a_prefix() {
        let store = store();
        assert!(store.signs_index(key(1)));
        assert!(!store.signs_index(key(2)));
        assert!(store.publisher_for(key(1), &id("org.example.a")).is_none());
        assert!(store.publisher_for(key(2), &id("org.example.a")).is_some());
        assert!(store.publisher_for(key(2), &id("org.other.a")).is_none());
        // `org.example.` does not cover `org.examples.a`.
        assert!(store.publisher_for(key(2), &id("org.examples.a")).is_none());
        assert!(store.publisher_for(key(3), &id("org.other.a")).is_some());
        assert!(store.publisher_for(key(4), &id("org.example.a")).is_none());
        let empty = TrustStore::default();
        assert!(!empty.signs_index(key(1)));
        assert!(empty.registry().is_none());
    }

    #[test]
    fn a_missing_file_is_an_empty_store() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("no-such-trust-store.json");
        assert_eq!(TrustStore::load(&path), Ok(TrustStore::default()));
    }

    #[test]
    fn the_open_record_registry_stands_in_for_none_and_never_for_the_users() {
        let own = store();
        assert_eq!(own.clone().or_open_record(), own);
        let given = TrustStore::new(None, own.publishers().to_vec()).unwrap();
        let given = given.or_open_record();
        assert_eq!(given.registry().unwrap().url, OPEN_RECORD_REGISTRY);
        assert_eq!(given.publishers(), own.publishers());
        let key = PublicKey::from_hex(OPEN_RECORD_REGISTRY_KEY).unwrap();
        assert!(given.signs_index(key));
        // A key has one scope: the user gave this one to a publisher.
        let publisher = Publisher {
            name: "Odd".into(),
            key,
            id_prefix: None,
        };
        let odd = TrustStore::new(None, vec![publisher]).unwrap();
        assert_eq!(odd.clone().or_open_record(), odd);
    }

    #[test]
    fn broken_stores_are_refused() {
        let k = key(1).to_hex();
        let cases: Vec<(String, TrustError)> = vec![
            ("[]".into(), TrustError::Malformed),
            (
                r#"{"format":"other","version":1}"#.into(),
                TrustError::Malformed,
            ),
            (
                r#"{"format":"openrecord.plugin-trust","version":2}"#.into(),
                TrustError::Newer,
            ),
            (
                r#"{"format":"openrecord.plugin-trust","version":1,"extra":1}"#.into(),
                TrustError::Malformed,
            ),
            (
                r#"{"format":"openrecord.plugin-trust","version":1,"version":1}"#.into(),
                TrustError::Malformed,
            ),
            (
                format!(
                    r#"{{"format":"openrecord.plugin-trust","version":1,"registry":{{"url":"http://a/","keys":["{k}"]}}}}"#
                ),
                TrustError::BadUrl,
            ),
            (
                r#"{"format":"openrecord.plugin-trust","version":1,"registry":{"url":"https://a/","keys":["00"]}}"#
                    .into(),
                TrustError::BadKey,
            ),
            (
                r#"{"format":"openrecord.plugin-trust","version":1,"registry":{"url":"https://a/","keys":[]}}"#
                    .into(),
                TrustError::BadKey,
            ),
            (
                format!(
                    r#"{{"format":"openrecord.plugin-trust","version":1,"registry":{{"url":"https://a/","keys":["{k}"]}},"publishers":[{{"name":"A","key":"{k}"}}]}}"#
                ),
                TrustError::DuplicateKey,
            ),
            (
                format!(
                    r#"{{"format":"openrecord.plugin-trust","version":1,"publishers":[{{"name":"","key":"{k}"}}]}}"#
                ),
                TrustError::BadPublisher,
            ),
            (
                format!(
                    r#"{{"format":"openrecord.plugin-trust","version":1,"publishers":[{{"name":"A","key":"{k}","id_prefix":"org.example"}}]}}"#
                ),
                TrustError::BadPublisher,
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(TrustStore::decode(text.as_bytes()), Err(expected), "{text}");
        }
        assert_eq!(
            TrustStore::decode(&vec![b' '; MAX_TRUST_BYTES + 1]),
            Err(TrustError::TooLarge)
        );
    }
}
