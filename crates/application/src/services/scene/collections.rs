//! Several scene collections, one of them open (ADR-0129).
//!
//! [`SceneCollections`] sits on a
//! [`SceneCollectionLibrary`](crate::ports::scenes::SceneCollectionLibrary)
//! and keeps one [`SceneService`] for the whole run: switching to another
//! collection saves the open one and swaps the other in place, so every
//! holder of the service sees the change through its subscription and
//! its revision. The history does not cross a switch.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use openrecord_domain::scene::{normalize_name, SceneCollection, SceneError};
use thiserror::Error;

use super::items;
use super::service::SceneService;
use crate::errors::ApplicationError;
use crate::ports::scenes::{
    CollectionKey, CollectionSummary, SceneCollectionLibrary, SceneCollectionRepository,
    SceneDocument,
};

/// The name of a collection made without one.
const DEFAULT_NAME: &str = "Untitled";

/// Why a collection intent was refused.
#[derive(Debug, Error)]
pub enum CollectionError {
    /// The name is blank, too long or holds a control character.
    #[error(transparent)]
    Scene(#[from] SceneError),
    /// Another collection already has this name.
    #[error("another scene collection already has this name")]
    NameTaken,
    /// The open collection cannot be deleted; switch to another first.
    #[error("the open scene collection cannot be deleted")]
    DeleteOpen,
    /// No collection has this key.
    #[error("no scene collection has this key")]
    Unknown,
    /// The library failed: the collection could not be read, saved,
    /// created or deleted. Nothing changed.
    #[error(transparent)]
    Library(#[from] ApplicationError),
}

/// The repository the [`SceneService`] saves through: the open collection
/// of the library. The key changes only inside
/// [`SceneService::open_document`], under its flush lock, so a save
/// always goes to the collection its document came from.
struct OpenCollection {
    library: Arc<dyn SceneCollectionLibrary>,
    key: Mutex<CollectionKey>,
}

impl OpenCollection {
    fn key(&self) -> CollectionKey {
        self.key
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn set_key(&self, key: CollectionKey) {
        *self.key.lock().unwrap_or_else(PoisonError::into_inner) = key;
    }
}

impl SceneCollectionRepository for OpenCollection {
    fn load(&self) -> Result<Option<SceneDocument>, ApplicationError> {
        self.library.load(&self.key()).map(Some)
    }

    fn save(&self, document: &SceneDocument) -> Result<(), ApplicationError> {
        self.library.save(&self.key(), document)
    }

    fn key(&self) -> Option<CollectionKey> {
        Some(Self::key(self))
    }
}

/// Result of [`SceneCollections::open`].
pub struct OpenedCollections {
    /// The collections, with one open.
    pub collections: SceneCollections,
    /// Collections tried first that could not be read, in the order they
    /// were tried. They stay in the library, untouched.
    pub unreadable: Vec<CollectionKey>,
    /// Whether the library held no readable collection, so an empty one
    /// was created and opened.
    pub created: bool,
}

impl fmt::Debug for OpenedCollections {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenedCollections")
            .field("unreadable", &self.unreadable)
            .field("created", &self.created)
            .finish_non_exhaustive()
    }
}

/// The user's scene collections, one of them open in a [`SceneService`].
///
/// # Threading
///
/// Every method but [`SceneCollections::service`] and
/// [`SceneCollections::open_key`] calls the library and may block on the
/// disk: call them off the UI thread. They run one at a time. The
/// service's own edits go on meanwhile.
///
/// # Names
///
/// Collection names are checked like scene names and are unique when
/// they are chosen. Renaming the open collection goes through its
/// history, so an undo can bring back a name another collection took
/// since; keys keep them apart.
pub struct SceneCollections {
    library: Arc<dyn SceneCollectionLibrary>,
    open: Arc<OpenCollection>,
    service: Arc<SceneService>,
    /// Serialises the intents of this type.
    busy: Mutex<()>,
}

impl fmt::Debug for SceneCollections {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SceneCollections")
            .field("open", &self.open.key())
            .finish_non_exhaustive()
    }
}

impl SceneCollections {
    /// Open the collection the library recorded as current, or, when it
    /// cannot be read or none was recorded, the first readable one in
    /// list order. When none can be read, an empty collection named
    /// `Untitled` (or the first free `Untitled 2`…) is created. The one
    /// opened is recorded as current; failing to record it is not an
    /// error, since the next start makes the same choice.
    pub fn open(
        library: Arc<dyn SceneCollectionLibrary>,
    ) -> Result<OpenedCollections, ApplicationError> {
        let listed = library.list()?;
        let remembered = library.current()?;
        let mut order: Vec<&CollectionKey> = Vec::with_capacity(listed.len());
        if let Some(key) = remembered
            .as_ref()
            .filter(|key| listed.iter().any(|entry| &entry.key == *key))
        {
            order.push(key);
        }
        order.extend(
            listed
                .iter()
                .map(|entry| &entry.key)
                .filter(|key| Some(*key) != remembered.as_ref()),
        );
        let mut unreadable = Vec::new();
        let mut opened = None;
        for key in order {
            match library.load(key) {
                Ok(document) => {
                    opened = Some((key.clone(), document));
                    break;
                }
                Err(_) => unreadable.push(key.clone()),
            }
        }
        let created = opened.is_none();
        let (key, document) = if let Some(found) = opened {
            found
        } else {
            let document = named_document(&free_name(DEFAULT_NAME, &listed))
                .expect("a valid constant name with a number");
            (library.create(&document)?, document)
        };
        if remembered.as_ref() != Some(&key) {
            // Best effort: see the documentation.
            let _ = library.set_current(&key);
        }
        let open = Arc::new(OpenCollection {
            library: Arc::clone(&library),
            key: Mutex::new(key),
        });
        let repository: Arc<dyn SceneCollectionRepository> = open.clone();
        let service = Arc::new(SceneService::from_loaded(repository, Some(document)));
        Ok(OpenedCollections {
            collections: Self {
                library,
                open,
                service,
                busy: Mutex::new(()),
            },
            unreadable,
            created,
        })
    }

    fn busy(&self) -> MutexGuard<'_, ()> {
        self.busy.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The service editing the open collection. The same one for the
    /// whole run: a switch changes what it holds.
    #[must_use]
    pub fn service(&self) -> &Arc<SceneService> {
        &self.service
    }

    /// The key of the open collection.
    #[must_use]
    pub fn open_key(&self) -> CollectionKey {
        self.open.key()
    }

    /// Every collection, in the library's order. The open one carries its
    /// name as it is now, saved or not.
    pub fn list(&self) -> Result<Vec<CollectionSummary>, ApplicationError> {
        let _busy = self.busy();
        self.listed()
    }

    fn listed(&self) -> Result<Vec<CollectionSummary>, ApplicationError> {
        let open = self.open.key();
        let mut listed = self.library.list()?;
        let live = self.service.snapshot().name().to_owned();
        match listed.iter_mut().find(|entry| entry.key == open) {
            Some(entry) => entry.name = Some(live),
            None => listed.push(CollectionSummary {
                key: open,
                name: Some(live),
            }),
        }
        Ok(listed)
    }

    /// A trimmed, valid name no listed collection but `except` has.
    fn check_name(
        &self,
        raw: &str,
        except: Option<&CollectionKey>,
    ) -> Result<String, CollectionError> {
        let name = normalize_name(raw).map_err(SceneError::InvalidName)?;
        let taken = self
            .listed()?
            .iter()
            .any(|entry| Some(&entry.key) != except && entry.name.as_deref() == Some(&name));
        if taken {
            return Err(CollectionError::NameTaken);
        }
        Ok(name)
    }

    /// Open the collection `key` in place of the open one.
    ///
    /// The other collection is read first, so a corrupt, newer or missing
    /// file changes nothing. Then every unsaved change of the open
    /// collection is saved, the other one is recorded as current, and it
    /// is swapped into the service with an empty history. If a save
    /// fails, the open collection stays open with its changes and its
    /// history, and the current one recorded before is restored.
    pub fn switch(&self, key: &CollectionKey) -> Result<(), CollectionError> {
        let _busy = self.busy();
        let previous = self.open.key();
        if &previous == key {
            return Ok(());
        }
        let document = self.library.load(key)?;
        self.service.flush()?;
        self.library.set_current(key)?;
        let opened = self
            .service
            .open_document(&document, || self.open.set_key(key.clone()));
        if let Err(error) = opened {
            // Best effort: the start would otherwise open the collection
            // that was not switched to, which is still a valid one.
            let _ = self.library.set_current(&previous);
            return Err(error.into());
        }
        Ok(())
    }

    /// Create an empty collection named `name`, or `Untitled` (then
    /// `Untitled 2`…) without one, and return its key. The open
    /// collection stays open.
    pub fn create(&self, name: Option<&str>) -> Result<CollectionKey, CollectionError> {
        let _busy = self.busy();
        let name = self.name_or_free(name, DEFAULT_NAME)?;
        Ok(self.library.create(&named_document(&name)?)?)
    }

    /// Copy the open collection as it is now, saved or not, into a new
    /// collection named `name`, or `<name> 2` (or the first free number)
    /// without one, and return its key. Identifiers are kept: they only
    /// need to be unique within a collection. The history is not copied,
    /// and the open collection stays open.
    pub fn duplicate(&self, name: Option<&str>) -> Result<CollectionKey, CollectionError> {
        let _busy = self.busy();
        let mut document = self.service.document();
        let name = if let Some(raw) = name {
            self.check_name(raw, None)?
        } else {
            let listed = self.listed()?;
            items::next_free_name(document.collection.name(), |candidate| {
                is_taken(&listed, candidate)
            })
        };
        document.collection.rename(&name)?;
        Ok(self.library.create(&document)?)
    }

    /// Add `document`, read from a file the user picked, as a new
    /// collection, and return its key. Its name is kept, or numbered when
    /// another collection has it. The document is repaired (see
    /// [`SceneDocument::repaired`]) and otherwise stored as it is: its
    /// identifiers are its own. The open collection stays open. To merge a
    /// file into the open collection instead, use
    /// [`SceneService::import`].
    pub fn add(&self, document: SceneDocument) -> Result<CollectionKey, CollectionError> {
        let _busy = self.busy();
        let mut document = document.repaired();
        let listed = self.listed()?;
        let name = document.collection.name().to_owned();
        if is_taken(&listed, &name) {
            let free = items::next_free_name(&name, |candidate| is_taken(&listed, candidate));
            document.collection.rename(&free)?;
        }
        Ok(self.library.create(&document)?)
    }

    /// Rename the collection `key`. The open one is renamed through its
    /// service, as one undo entry saved by the next flush; another one is
    /// read, renamed and saved at once, which fails on a file that cannot
    /// be read.
    pub fn rename(&self, key: &CollectionKey, name: &str) -> Result<(), CollectionError> {
        let _busy = self.busy();
        let name = self.check_name(name, Some(key))?;
        if key == &self.open.key() {
            self.service.rename_collection(&name)?;
            return Ok(());
        }
        let mut document = self.library.load(key)?;
        if document.collection.name() != name {
            document.collection.rename(&name)?;
            self.library.save(key, &document)?;
        }
        Ok(())
    }

    /// Delete the collection `key`, which must not be the open one. A
    /// collection whose file cannot be read can be deleted.
    pub fn delete(&self, key: &CollectionKey) -> Result<(), CollectionError> {
        let _busy = self.busy();
        if key == &self.open.key() {
            return Err(CollectionError::DeleteOpen);
        }
        if !self.library.list()?.iter().any(|entry| &entry.key == key) {
            return Err(CollectionError::Unknown);
        }
        Ok(self.library.delete(key)?)
    }

    /// `name` checked and unique, or `base` (then `base 2`…) without one.
    fn name_or_free(&self, name: Option<&str>, base: &str) -> Result<String, CollectionError> {
        match name {
            Some(raw) => self.check_name(raw, None),
            None => Ok(free_name(base, &self.listed()?)),
        }
    }
}

fn is_taken(listed: &[CollectionSummary], name: &str) -> bool {
    listed
        .iter()
        .any(|entry| entry.name.as_deref() == Some(name))
}

/// `base`, or the first free `base 2`, `base 3`… among `listed`.
fn free_name(base: &str, listed: &[CollectionSummary]) -> String {
    items::unique_name(base, |candidate| is_taken(listed, candidate))
}

/// An empty document holding a collection named `name`.
fn named_document(name: &str) -> Result<SceneDocument, SceneError> {
    Ok(SceneDocument {
        collection: SceneCollection::empty(name)?,
        ..SceneDocument::empty()
    })
}

#[cfg(test)]
mod tests;
