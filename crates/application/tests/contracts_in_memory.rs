//! The port contracts of `tests/contracts` (TASK.md 14.3) run against
//! the in-memory adapters: the destinations, preferences, workspace,
//! audio routing and scene stores the tests and the UI's stand-ins use,
//! and the packet store's memory medium. The same contracts run against
//! the app's own adapters in `crates/storage/tests/contracts_storage.rs`.

#[path = "../../../tests/contracts/medium.rs"]
mod medium;
#[path = "../../../tests/contracts/stores.rs"]
mod stores;

use std::sync::Arc;

use openrecord_application::in_memory::{
    InMemoryAudioRoutingRepository, InMemoryDestinationRepository, InMemoryPreferencesStore,
    InMemorySceneRepository, InMemoryWorkspaceStore,
};
use openrecord_application::ports::audio_routing::AudioRoutingRepository;
use openrecord_application::ports::destinations::DestinationRepository;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::scenes::SceneCollectionRepository;
use openrecord_application::ports::workspace::WorkspaceStore;
use openrecord_application::services::packet_store::MemoryMedium;
use openrecord_domain::audio_routing::AudioRoutingState;

/// `open` for a store kept in memory: reopening gives the same store.
fn reopening<T: ?Sized>(store: Arc<T>) -> impl Fn() -> Arc<T> {
    move || Arc::clone(&store)
}

#[test]
fn in_memory_preferences_keep_the_contract() {
    let store: Arc<dyn PreferencesStore> = Arc::new(InMemoryPreferencesStore::default());
    stores::preferences(&reopening(store));
}

#[test]
fn in_memory_destinations_keep_the_contract() {
    let store: Arc<dyn DestinationRepository> = Arc::new(InMemoryDestinationRepository::default());
    stores::destinations(&reopening(store));
}

#[test]
fn the_in_memory_workspace_keeps_the_contract() {
    let store: Arc<dyn WorkspaceStore> = Arc::new(InMemoryWorkspaceStore::default());
    stores::workspace(&reopening(store));
}

#[test]
fn in_memory_audio_routing_keeps_the_contract() {
    let store: Arc<dyn AudioRoutingRepository> =
        Arc::new(InMemoryAudioRoutingRepository::default());
    stores::audio_routing(&reopening(store), &AudioRoutingState::default());
}

#[test]
fn in_memory_scenes_keep_the_contract() {
    let store: Arc<dyn SceneCollectionRepository> = Arc::new(InMemorySceneRepository::default());
    stores::scenes(&reopening(store));
}

#[test]
fn the_memory_medium_keeps_the_contract() {
    for (capacity, segment) in [(64 * 1024, 4096), (100_000, 7_000), (1 << 20, 64 * 1024)] {
        medium::packet_medium(&MemoryMedium::with_segment(capacity, segment));
    }
}
