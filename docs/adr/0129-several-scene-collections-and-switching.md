# ADR-0129: Several scene collections and switching between them

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.1 (scene collections, nested scenes, groups,
  ordering, visibility, lock, duplicate, rename, undo/redo and
  import/export); [ADR-0026](0026-scene-model-collections-undo-and-persistence.md)
  (the scene model, the history, `scenes.json`), whose Option G this
  takes up; [ADR-0002](0002-hexagonal-architecture.md) (layers).
- **Code:** `crates/application/src/ports/scenes.rs`
  (`SceneCollectionLibrary`, `CollectionKey`, `CollectionSummary`),
  `crates/application/src/services/scene/collections.rs`
  (`SceneCollections`, `CollectionError`, `OpenedCollections`),
  `SceneService::open_document` and `SceneService::rename_collection` in
  `crates/application/src/services/scene/service.rs`,
  `InMemorySceneLibrary` in `crates/application/src/in_memory.rs`,
  `crates/storage/src/scenes/library.rs` (`JsonSceneLibrary`).
- **Supersedes / superseded by:** none

## Context

ADR-0026 kept one scene collection, in `scenes.json`, and left switching
between several out of scope. `TASK.md` 5.1 asks for scene collections,
and 5.1a notes there is no collection switching. Streamers keep one
collection per show (a talk show, a game, a tutorial) and switch between
them, as OBS does.

Constraints:

- **One service for the run.** The UI, the program preview and the
  compositor hold an `Arc<SceneService>` and follow it through its
  subscription and its revision. Replacing the service on a switch would
  mean re-wiring every holder.
- **The UI thread never waits on the disk** (ADR-0026). Edits may arrive
  while a switch saves.
- **Untrusted files.** A collection file may be corrupt, written by a
  newer build, or edited by hand; none of that may lose the user's work
  or let a file point outside its directory.
- **Frozen surfaces.** The existing ports and `SceneService` methods keep
  their shape; everything here is additive. No new dependency.

## Decision

### The port

`SceneCollectionLibrary` (in `ports/scenes.rs`, beside the existing
ports) keeps several collections under keys the adapter chooses:
`list`, `load`, `save`, `create`, `delete`, and `current` /
`set_current` for the collection to open at the next start. A
`CollectionKey` is opaque to the application. `list` returns
`CollectionSummary { key, name: Option<String> }`: a file that cannot be
read is listed with no name, so the user can see it and delete it, but
it cannot be opened.

### The service

`SceneCollections` sits on a library and owns the one `SceneService` of
the run. The service saves through a private repository that writes to
the open collection's key.

- **Opening.** The recorded current collection is opened; if it cannot
  be read (or none is recorded), the first readable one in list order;
  if none can be read, an empty `Untitled` (or `Untitled 2`…) is
  created. Unreadable collections are reported in
  `OpenedCollections::unreadable` and left untouched. The collection
  opened is recorded as current, best effort: the next start makes the
  same choice anyway.
- **Switching.** The other collection is read first, so a corrupt,
  newer or missing file changes nothing. Then the open collection is
  flushed, the other is recorded as current, and
  `SceneService::open_document` swaps it in. That method takes the
  service's flush lock, saves until no edit is pending (an edit made
  while a save writes is saved by the next round, to the collection it
  was made in), then, under the state lock, points the repository at the
  new key and replaces the collection, the active scene and the
  identifier allocator, with an empty history. The revision grows and
  subscribers wake. If a save fails, the open collection stays open with
  its changes and its history, and the previously recorded current
  collection is restored.
- **History.** Undo does not cross a switch: each collection's
  identifiers are its own, so an inverse edit of one would be meaningless
  in another.
- **Names.** Collection names are checked like scene names and must be
  unique when chosen (create, duplicate, add, rename); without a name,
  the first free `Untitled`, `<name> 2`… is used. Renaming the open
  collection is an undoable edit (`Edit::RenameCollection`, label
  "Rename collection"), saved by the next flush; renaming another one
  reads, renames and saves it at once. An undo can bring back a name
  another collection took since; keys keep them apart.
- **Duplicate** copies the open collection as it is now, unsaved edits
  included, with its identifiers (they only need to be unique within a
  collection), but not its history.
- **Add** stores a document read from a file the user picked (through
  `SceneCollectionFiles`) as a new collection, repaired, its name
  numbered if taken. Merging a file into the open collection stays
  `SceneService::import` (ADR-0026).
- **Delete** refuses the open collection and unknown keys. A collection
  whose file cannot be read can be deleted.

All methods but `service` and `open_key` may block on the library: call
them off the UI thread. They run one at a time.

### The storage adapter

`JsonSceneLibrary` keeps one file per collection in a directory, in the
`scenes.json` format of ADR-0026: `collection-000001.json`,
`collection-000002.json`…, and the current key in a file named
`current`.

- Keys are `collection-` and six or more digits (at most 32 characters),
  handed out above every key in use; any other key is refused before a
  path is built, and a `current` file holding anything else names no
  collection. A tampered file therefore cannot reach outside the
  directory.
- Reading caps at 16 MiB and checks the format, the version and every
  invariant. A file that fails is never moved, renamed or written, unlike
  the single `scenes.json`, which ADR-0026 sets aside: in a library the
  other collections remain usable, and a newer build's file must survive
  an older build.
- An older format is migrated in memory; its original is copied to
  `<file>.v<version>` just before the first save, as in ADR-0026.
- Writes are atomic and serialised; `create` never replaces a file.
- Delete renames the file to `<file>.deleted-<unix seconds>`: it leaves
  the list and can be restored by hand.
- `adopt(legacy)` copies a readable `scenes.json` into an empty library
  as its first collection and records it as current; the old file is
  left in place. A library that holds any collection file ignores it.

## Options considered

### Option A — A new `SceneService` per collection

- Pros: no swap inside the service.
- Cons: every holder of the service (the scenes rail, the preview, the
  program output) would need re-wiring on each switch, and subscriptions
  would go silent.
- Rejected.

### Option B — Keep the history across a switch

- Pros: undo could bring back the previous collection.
- Cons: inverse edits name identifiers of one collection; applied to
  another they fail or, worse, hit an unrelated item with the same
  number.
- Rejected.

### Option C — Set unreadable library files aside, as `scenes.json` is

- Pros: the directory holds only readable files.
- Cons: a newer build's collection would be renamed away by an older
  build, and a temporarily unreadable file (antivirus lock) lost from
  the list.
- Rejected: they are listed without a name and kept.

### Option D — Keys derived from collection names

- Pros: readable file names.
- Cons: renames become file renames, names may hold characters a file
  system refuses, and case-insensitive file systems collide where names
  do not.
- Rejected: keys are numbers; names live inside the files.

### Option E — Delete files outright

- Pros: no leftovers.
- Cons: a slip loses a whole show with no way back.
- Rejected: the file is renamed aside.

## Consequences

- Several collections can be created, duplicated, added from a file,
  renamed, deleted and switched between in the application layer, with
  the same service throughout.
- A collection switch blocks on the disk for one read and up to a few
  saves; the caller runs it off the UI thread.
- Deleted collections accumulate as `.deleted-` files until the user
  removes them.
- Identifiers are per collection, and `SceneService` intents take raw
  identifiers. An intent built against the collection open before a
  switch (a drag in flight, a menu left open) that arrives after it may
  name a scene or item of the new collection with the same number. The
  UI wiring must drop such intents, for example by checking that the
  revision it read before the switch is still current or by ending
  gestures and closing menus on a switch. Nothing guards against it in
  the service yet. The scenes rail does the latter: when the open key
  changes it closes its menu, rename field and removal question,
  forgets its selection and folded groups, and drops scene and source
  drags begun before the switch (they carry the rail's switch count).
  Amended in scenes round 5 (2026-12-22): `SceneService::opened`
  counts the collections opened, so a holder of identifiers without
  the collection key can tell. The studio treats a switch as the
  removal of every scene (both canvases cut to the new active scene,
  `e51bbd31`), the PC canvas ends a drag or a held arrow key begun
  before it without another edit (`9415ff0e`), and the source inspector
  closes (`785c7f14`).
- Follow-up: the desktop wiring (open `JsonSceneLibrary` in the
  configuration directory, `adopt` the old `scenes.json`, hand
  `SceneCollections::service` to the UI) lives in
  `apps/desktop/src/main.rs`, reserved for another branch. The
  collection menu of the scenes rail (below) is built and shows once
  `SceneServices::collections` is set.
- The collection menu (`crates/ui/src/views/production/scenes/collections.rs`):
  a button under the Scenes header names the open collection; its menu
  lists the readable collections (the open one marked) and opens
  another, makes a new one and asks for its name, duplicates and opens
  the copy, renames, removes the open one after a question (opening the
  first other readable one), removes an unreadable one, imports a file
  as a new collection and opens it, and exports the open one. Merging a
  file into the open collection stays in the More menu. The rail calls
  the library on the background executor, one intent at a time, and
  addresses collections by their place in its last listing.

## Verification

- `crates/application/src/services/scene/collections/tests.rs`
  (13 tests): opening an empty library; preferring the current
  collection and skipping unreadable ones; creating one when none is
  readable; a switch saving the open collection (active scene and
  allocator included) and swapping the other in with an empty history,
  a grown revision and a woken subscriber, and switching back; a switch
  to an unreadable or missing collection changing nothing (collection,
  revision, history, save state, recorded current); a failed save
  keeping everything, then succeeding once the disk works; an edit made
  while the switch's save is held, on another thread, saved to the
  collection it was made in; a repaired collection saved again after a
  switch; free names for created, duplicated and added collections;
  undoable rename of the open collection and immediate rename of
  another; delete refusing the open and unknown collections.
- `crates/application/src/services/scene/tests.rs`: renaming the
  collection is one undo entry, a no-op records nothing, blank and
  overlong names are refused without a trace; the 300 seeded random edit
  sequences of ADR-0026 now rename the collection too.
- `crates/application/src/in_memory.rs`: the in-memory library keeps
  collections, the current key and unreadable entries.
- `crates/storage/src/scenes/library/tests.rs` (7 tests): nothing
  created on opening, one instance per directory; round trip of a rich
  collection, growing keys, the `current` file, delete moving the file
  aside, everything after a restart; corrupt, newer and oversized files
  listed without a name and compared byte for byte afterwards; malformed
  and traversal keys refused with nothing written outside or inside; a
  tampered `current` file naming nothing; an older file migrated with
  its original kept once at the first save; `adopt` of a missing,
  corrupt and valid `scenes.json`, which stays byte for byte; and
  `SceneCollections` over the real adapter across two restarts, with a
  collection corrupted on disk refused on switch and skipped at the next
  start.
- `crates/ui/src/views/production/scenes/collections_tests.rs` (14
  headless GPUI tests, Production at 926 x 540 and 1440 x 900): each
  action by pointer and from the keyboard alone; a taken and a blank
  name kept in the field with the reason; the last readable collection
  not removable; a collection that became unreadable not opened; a file
  that is not a collection refused, a cancelled dialog doing nothing;
  undo and redo of a rename by their keys, no undo after a switch; the
  selection, folded groups and open menus dropped by a switch, also one
  made outside the rail; a scene dragged before a switch and dropped
  after it changing nothing (the same drag without a switch moves the
  scene; with the guard removed the test fails). The file dialogs are
  GPUI's test platform's. Source drags carry the same guard but are not
  driven across a switch.

## Not verified

- `apps/desktop` still opens the single `scenes.json`, so the
  collection menu does not show in the app yet; it was not looked at
  on screen.
- Stale intents across a switch are guarded in the scenes rail, the
  studio, the PC canvas and the source inspector (headless tests); the
  service itself still takes raw identifiers, and an inspector edit
  made in the same frame as a switch, before its notice arrives, is
  not guarded.
- Linux and macOS were not run; the adapter uses only portable standard
  library calls.
- Two processes sharing one library directory are not coordinated (as
  with `scenes.json`: the last writer wins).

## Compliance and license notes

No new dependency. No file name or error message holds a collection
name, a path or anything read from a file.

## References

- ADR-0026, Option G ("One file per collection in a directory").
- OBS Studio, Scene Collection menu (behaviour reference only; no code
  used).
