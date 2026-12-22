# ADR-0026: Scene model, collections, undo/redo and persistence

- **Status:** accepted (2026-12-22, by the owner; the domain model, the application service, the
  storage adapters, import and export, the desktop wiring and the scenes
  rail are implemented)
- **Date:** 2026-12-12
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.1 (scene collections, nested scenes, groups,
  ordering, visibility, lock, duplicate, rename, undo/redo and
  import/export), the context-menu and shortcut part of 5.4 for the scene
  list, and 11.4 (compact scene and source tree).
  `openrecord_domain::scene`, `openrecord_domain::source`,
  `openrecord_application::services::scene`,
  `openrecord_application::ports::scenes`. Layer rules of
  [ADR-0002](0002-hexagonal-architecture.md); file handling of
  [ADR-0014](0014-destinations-platform-catalog-and-credential-storage.md).
- **Supersedes / superseded by:** none

## Context

Production needs scenes. A scene is an ordered list of things drawn on
the canvas: sources (a display, a window, a camera, an image, a colour, a
text), other scenes, and groups of items. Users expect what OBS offers:

- several scenes, one of them shown;
- sources shared between scenes;
- nested scenes and groups;
- ordering, visibility, lock, rename and duplicate;
- undo and redo;
- the collection kept across restarts, and imported or exported as a
  file.

Before this ADR the domain had a placeholder `Scene` holding a list of
sources and a 16-variant `SourceKind` with no data. Nothing used them, on
`main` or in the other worktrees. The application had a `SceneService`
stub.

Constraints:

- **Layers (ADR-0002).** The domain stays pure: no serde, no I/O, no
  clock. The application depends only on the domain, `media-core` and its
  small allow-list (`futures` among them).
- **No new dependency.** No property-testing crate, no new crate.
- **The UI thread.** GPUI calls the service from the UI thread on every
  click and on every step of a drag. Those calls must never wait on the
  disk.
- **Untrusted files.** A scene file can be hand-edited, imported from
  someone else, or written by a newer version. It must never be able to
  create a cycle, an unbounded tree or a render list without limit.
- **Privacy.** Scene files hold local image paths and window titles.
  Neither may reach a log or an error message.
- **Other tracks.** The GPU track will consume the render list; the audio
  track keys its routing by `SourceId`, so identifiers must stay stable
  and must never be reused within a file's life.

## Decision

### Scope: one collection per file

Version 1 keeps one current collection, in `scenes.json` in the
configuration directory. Switching between several collections is out of
scope: no screen asks for it. The file describes exactly one collection,
so a later directory of collections can reuse the format unchanged.
Import merges a file into the current collection as one edit that can be
undone, so it never destroys anything. Export writes the whole
collection.

### The model (`openrecord_domain::scene`)

- `SceneCollection { name, sources: Vec<Source>, scenes: Vec<Arc<Scene>> }`.
  - The fields are private, with read accessors.
  - `Arc<Scene>` lets a clone share every scene it does not change, so
    the copy made for each edit and each snapshot is cheap. Mutators use
    `Arc::make_mut`.
- `Scene { id: SceneId, name, items: Vec<SceneItem> }`. Items are stored
  back to front, in draw order.
- `SceneItem { id: SceneItemId, name: Option<String>, content, transform,
  visible, locked }`.
- `ItemContent::{Source(SourceId), Scene(SceneId), Group(Vec<SceneItem>)}`.
  - A group lives inline in its scene and belongs to it alone.
  - A group cannot contain a group, as in OBS. Deeper reuse goes through
    nested scenes.
- `Source { id, name, kind: SourceKind }` (`openrecord_domain::source`).
  Visibility and lock belong to items, not sources, so one source can be
  shown in one scene and hidden in another.
- `SceneItemId` joins the identifiers in `ids.rs`.
- Every mutator returns the value it replaced, which is what the
  application stores as the inverse.

### Invariants and limits

One module, `scene/check.rs`, holds every rule. `SceneCollection::from_parts`
runs it on the whole collection. Every structural mutator runs it on a
changed copy and swaps the copy in only when it passes, so a refused
change leaves the collection as it was.

- Identifiers are unique across sources, scenes and items.
- Every reference resolves.
- Nested scenes form no cycle, self-reference included. Nesting is at
  most 8 levels deep. Depth is measured with an iterative search, so a
  hostile file cannot overflow the stack.
- No group inside a group.
- A group has no crop and no bounds, and its alignment is top-left
  (below).
- Names are trimmed, 1 to 100 characters, with no control character. An
  item's name is optional.
- Text sources accept line breaks and no other control character.
- Every float is finite, so `PartialEq` is reliable and undo can be
  checked by equality.
- Ranges: |position| ≤ 100,000; |scale| ≤ 1000; |rotation| ≤ 3600
  degrees; crop edges ≤ 16,384; bounds sizes and colour sizes from 1 to
  16,384; text size from 1 to 1024 px.
- Counts: 1000 scenes, 5000 sources, 1000 items per scene, 20,000 items
  in all; text up to 4096 characters; paths up to 4096 bytes; capture
  keys and labels up to 512 and 256 bytes.
- A source or a scene that is still placed somewhere cannot be removed.
  The service removes the placements first, in the same edit.
- The kind of a source cannot change (`KindChanged`); only its settings
  can.

Errors are a typed `SceneError`. Its `Display` never repeats a name, a
path or a text, so an error can be logged or shown without leaking user
content. Scene names may repeat in the domain; the service keeps them
unique (below).

### Source kinds in version 1

Kinds are data:

- `Display { target: Option<CaptureTarget>, cursor: bool }`
- `Window { target: Option<CaptureTarget>, cursor: bool }`
- `VideoDevice { device: Option<CaptureTarget> }`: webcams and capture
  cards, which are the same device class in Media Foundation, V4L2 and
  AVFoundation.
- `Image { file: Option<String> }`: a UTF-8 path, never opened by the
  domain.
- `Color { rgba: u32, size: Size }`: 1920×1080 violet by default.
- `Text { text, size_px: u32, rgba: u32 }`: "Text", 64 px, white by
  default.

`CaptureTarget { key, label }` is an opaque key from a capture adapter
and a label to show. Nothing enumerates capture devices yet, so capture
kinds are created with no target and nothing is opened. `SourceKindTag`
names a kind without its data; it drives menus, labels and default
names.

Left out until they can be drawn, each to come with a format version
bump: game capture, browser and widgets, chat, alerts, slideshow, media
playlist, video file, network source, plugin source and audio file.
Audio inputs belong to the audio track.

### Transforms

`Transform { position, alignment, scale, rotation_deg, crop, bounds }`.

- **Units.** Canvas pixels, x to the right and y down; degrees,
  clockwise on screen.
- **Content.** The source after cropping, or for a nested scene the
  canvas after cropping.
- **Box.** Without bounds, the content scaled by `|scale|`. With bounds,
  the bounds rectangle: the content is fitted into it (`Stretch`,
  `Contain`, `Cover`, `Width`, `Height`) and placed by the bounds
  alignment. Bounds replace the scale except for its sign, and the scale
  is kept so that removing the bounds restores it. `Cover` may overflow
  the bounds; it is not clipped.
- **Anchor.** The box's alignment anchor (one of nine) is placed at
  `position` and is the pivot of the rotation.
- **Mirroring.** A negative scale component mirrors the content inside
  its own rectangle, so flipping never moves an item.
- **Groups.** A group has no size, so it has no box. Its local origin is
  placed at `position`; its rotation and scale apply about that origin.
  This is why a group's alignment is fixed at top-left and it has no crop
  or bounds.
- **Matrices.** `Affine2` is computed in `f64`, so composing through
  groups and nested scenes does not accumulate `f32` rounding. Multiples
  of 90 degrees are exact.
- **Re-parenting in place.** When an item enters or leaves a group, or a
  group is ungrouped, its transform is rewritten so it stays exactly
  where it was drawn. That needs a group scaled evenly (`|x| = |y|`, not
  zero; a mirror is fine). Otherwise the result would need a shear, which
  a transform cannot hold, so the action is refused with
  `GroupNotUniform`.

The fit modes follow the behaviour OBS documents for its bounds types; no
code was taken.

### The render list

`render_list(&SceneCollection, SceneId, canvas: Size, size_of: &dyn
Fn(SourceId) -> Option<Size>) -> Result<RenderList, SceneError>` is a
pure function in the domain.

- `RenderList { canvas, layers, unsized_sources, truncated }`, layers
  back to front. (The field is `unsized_sources` because `unsized` is a
  reserved word in Rust.)
- `RenderLayer { path, source, source_size, crop, content_size,
  transform, clips }`:
  - `path` lists the item identifiers from the scene down to the layer.
    It is the per-instance key, so a scene nested twice gives distinct
    layers.
  - `transform` maps the cropped content rectangle to canvas pixels,
    composed through every group and nested scene above it.
  - `clips` holds one `Clip { to_canvas, rect }` per nested-scene
    instance, outermost first: the nested canvas minus its crop. A
    rotated nested scene is therefore exact without an intermediate
    render target.
- Source sizes come from the caller's resolver, then from the kind
  itself (only `Color` has one). Sources with no size are listed once in
  `unsized_sources` and drawn nowhere.
- Hidden items and their subtrees are dropped. So are layers whose
  cropped content is empty and layers with a zero-determinant transform.
- The walk checks the depth again (8) and stops at 4096 layers or 65,536
  visited items; past any of these it sets `truncated` and skips the
  rest. A file that passed the checks cannot make it unbounded, and
  neither can a future bug.
- Opacity is not modelled: layers are opaque. Mapping layers onto the
  compositor's types is left to the GPU track.

### Edits and their inverses (`services/scene/edit.rs`)

- Primitives: `Edit::{InsertScene, RemoveScene, MoveScene, RenameScene,
  InsertSource, RemoveSource, RenameSource, SetSourceKind, ReplaceItems,
  SetItemName, SetItemVisible, SetItemLocked, SetItemTransform,
  Batch(Vec<Edit>)}`.
- `apply(self, &mut SceneCollection) -> Result<Edit, SceneError>` calls
  the domain mutator and returns the inverse, built from the prior value,
  never from a negated delta.
- A `Batch` applies to a copy and is all or nothing. Its inverse is the
  inverses in reverse order.
- An inverse is never refused for policy reasons: `SetItemTransform`
  applies to a locked item, so undo always works. The lock is enforced by
  the intent.

Intents compose primitives:

- **Remove scene:** `ReplaceItems` for every scene that places it, then
  `RemoveScene`, then `RemoveSource` for every source no remaining item
  places. One undo puts everything back where it was.
- **Remove items:** `ReplaceItems`, then `RemoveSource` for the sources
  no item places any more. A source placed elsewhere stays.
- **Group, ungroup, move into or out of a group:** `ReplaceItems`. A new
  group takes the place of the front-most selected item and is named
  "Group", or the first free "Group 2", "Group 3"… in that scene. A
  hidden group leaves its members hidden when ungrouped.
- **Duplicate scene:** `InsertScene` right after the original, with new
  item identifiers, the same sources (shared), and the name "<name> 2",
  or the first free number.
- **Duplicate item:** the copy goes right in front of the original, with
  new identifiers (a group's members too) and the same source or scene.
- **Import:** one `Batch` that inserts the sources, then the scenes
  empty, then their items. Every identifier is remapped to a new one, and
  a scene whose name is taken gets the first free number.
- **Names.** The service keeps scene names unique: adding or renaming to
  a taken name is refused with `DuplicateSceneName`, and copies get a
  number. Long names are cut so that the number still fits in 100
  characters. Sources and items may share names.

The service applies each edit to a copy of the collection and swaps it
in only on success, so a refused intent leaves the collection, the
history, the revision and the identifier allocator untouched. An intent
that changes nothing records nothing and wakes no one.

### History

- At most 100 entries (`HISTORY_CAPACITY`) in a `VecDeque`; the oldest
  is dropped. A new edit clears redo.
- Each entry has an `EditLabel` ("Rename scene", "Group items"…) for
  "Undo Rename scene" in menus and accessible names.
- **Merging never uses the clock.** An edit may carry a `CoalesceKey {
  target, gesture: GestureId }`. Consecutive edits with an equal key and
  label merge into one entry that keeps the oldest inverse.
  `begin_gesture()` hands out a gesture; `end_gesture()`, undo, redo, an
  edit with another key and an edit with no key all end the merge.
- Gestures are for drags, transform handles and typing in a text
  source, later. The scenes rail does not use them yet: it passes no
  gesture, so each Alt+arrow move and each drop is its own undo entry.
  The service tests and the seeded sequences exercise the merging.
- Not in history: the active scene (saved, like OBS's current scene), the
  selection and group expansion (UI only).

### Identifiers

- One allocator hands out identifiers to scenes, sources and items. It
  lives in the service's state, outside history, is saved as `next_id`,
  and only grows: undo never rewinds it.
- So N undos restore the collection exactly, an identifier is never
  reused within a file's life, and redo reuses the recorded identifiers,
  because the inverse of an inverse carries the same values.
- The allocator advances only when an edit succeeds.
- On load it starts at `max(next_id, largest identifier + 1, 1)`. A
  missing or dangling active scene points at the first scene. Both are
  repaired rather than treated as corruption (`SceneDocument::repaired`),
  and the repaired document is saved on the next flush.

### Threading, notifications and saving

- `SceneService` holds `Mutex<State { collection: Arc<SceneCollection>,
  active, ids, history, revision }>`, a lock-free `AtomicU64` revision, a
  flush lock that serialises flushes, a status lock holding the last
  saved revision and the last failure, and the subscribers.
- Edits, undo, redo and `set_active` change memory only and never call a
  port, so the UI calls them on the UI thread. The state lock is held
  while one edit is applied to a copy, or while a snapshot's `Arc` is
  cloned. Subscribers are notified after the lock is released.
- The active scene, when its scene is removed, moves to the scene now at
  the same position, or the last one, or none when no scene is left.
  `set_active` bumps the revision so it gets saved, but adds no history.
- `flush()` is the only blocking method: it takes a snapshot under the
  lock, saves outside it, is serialised by the flush lock, and does
  nothing when the revision is already saved. Only `flush()` takes the
  flush lock, which it holds across the repository call; the status
  lock is held only to read or update the saved revision and the
  failure. So `save_state()`, which the rail calls on the UI thread on
  every change, and edits never wait for the disk: during a flush they
  report the changes it writes as `Pending`. The UI will run it on
  GPUI's background executor about 500 ms after a change, and
  `apps/desktop` once more after `openrecord_ui::run` returns.
- **A failed save** keeps the edits applied and in history, sets
  `SaveState::Failed(message)` for the rail to show, and is retried by
  the next flush. A crash loses at most the unsaved window; the file
  always holds the last successful flush. The message is the adapter
  error's `Display`, so adapters must keep paths and names out of it.
- `subscribe()` returns a `SceneSubscription` with `async fn changed(&mut
  self) -> Option<SceneEvent { revision }>`. Each subscriber has a
  `futures::channel::mpsc` channel with one slot, filled with
  `try_send`: a full slot means a wake is already pending, so a burst of
  edits wakes a subscriber once, and the event carries the latest
  revision read on wake. Disconnected subscribers are dropped. `None`
  means the service is gone.
- GPUI awaits `changed()` on a foreground task, so no thread is parked,
  and the UI crate needs no `futures` dependency.
- `revision()` is lock-free, so the compositor can keep a cached render
  list and rebuild it only when the revision moves.

### File format and migration (`openrecord_storage::scenes`)

`JsonSceneRepository` implements `SceneCollectionRepository` over
`scenes.json` in the configuration directory of ADR-0014, and mirrors
that ADR's destination list:

- The format is `{"format":"openrecord.scenes","version":1,"next_id":N,
  "active_scene":id|null,"collection":{"name","sources":[{id,name,
  kind:{type,…}}],"scenes":[{id,name,items:[{id,name,visible,locked,
  transform,content:{type:"source"|"scene"|"group",…}}]}]}}`,
  pretty-printed with a final newline.
  - Kinds: `display` and `window` (`target`, `cursor`), `video_device`
    (`device`), `image` (`file`), `color` (`rgba`, `width`, `height`),
    `text` (`text`, `size_px`, `rgba`). A target is `{key, label}`;
    colours are `"#rrggbbaa"`.
  - Contents: `source` (`source`), `scene` (`scene`), `group` (`items`).
  - A transform is `{position:{x,y}, alignment, scale:{x,y},
    rotation_deg, crop:{left,top,right,bottom}, bounds:null|{width,
    height, fit, align}}`, with snake-case alignments and fit modes.
  - Floats are written as `f32` in their shortest form. `float_roundtrip`
    is off in this workspace's `serde_json`, so a seeded sweep of more
    than 100 000 values of every magnitude the limits allow (subnormals
    and `-0.0` included, at the root and inside groups, where serde
    buffers them) checks that every one reads back bit for bit.
- The DTOs are private to storage, so the domain stays free of serde.
  The domain's optional `serde` feature is not used for scenes.
- Decoding goes through `SceneCollection::from_parts`, which applies
  every invariant; any failure means the file is corrupt. A low
  `next_id` and a missing or dangling active scene are not corruption:
  they are read as written and repaired by the service, which saves the
  repaired document on its next flush. Unique scene names are a rule of
  the service's intents, not an invariant, so a hand-edited file with
  two scenes of the same name loads as written; the rail must not
  assume uniqueness for loaded files.
- A missing file means nothing is stored, and opening creates nothing.
  Writes are atomic; memory changes only after the disk did.
- **Size.** Reads stop at 16 MiB + 1 byte. A collection at the domain
  limits encodes to about 106.8 MiB (measured: 5000 texts of 4096
  four-byte characters and 20 000 named items with bounds), so the cap
  is enforced on writing too: a collection that would encode past
  16 MiB is not written (`TooLargeToWrite`, the edits stay in memory
  and the save state shows the error). This build therefore never
  writes a file it would refuse to read. A `scenes.json` past the cap
  was not written by this build and may come from a newer one, so it
  is refused and left untouched rather than set aside.
- A corrupt file is moved to `scenes.json.corrupt-<unix seconds>[-n]`.
  If it cannot be moved, opening fails.
- A newer version is refused and the file is left byte for byte as it
  was. Each path is opened once per process.
- Unknown fields are ignored and lost on the next write, so adding any
  field raises the version.
- Migration: an ordered table of steps from version n to n + 1 over
  `serde_json::Value`, empty in version 1, so a version 0 file is
  corrupt. A migrated file is not written when it is opened. Just
  before the first save, its original bytes are copied to
  `scenes.json.v<n>` (`-1`, `-2`... if taken) with a create-new write
  that never replaces a file; if the copy fails, the save fails and
  `scenes.json` is left as it was. Tests run the hook with a test-only
  table (`decode_with`).
- Error messages (`SceneFileError`) never contain a path or anything
  read from the file: `SaveState::Failed` shows them as they are, and
  `serde_json` messages, which quote what they could not parse, are
  never passed on. The composition root logs the config file's path
  next to them.
- The path claim, `set_aside` and `unix_seconds` moved out of
  `destinations.rs` into a private `claim` module shared by both
  repositories, without changing their behaviour; the claim now reports
  a neutral `AlreadyOpen` that each repository maps to its own error.

### Import and export

- Port `SceneCollectionFiles { read, write, suggested_directory,
  unavailable_reason }`, next to `SceneCollectionRepository { load, save
  }`, in `ports/scenes.rs`. `SceneDocument` is the collection, the active
  scene and `next_id`.
- `unavailable_reason` defaults to `None`. The in-memory stand-in,
  `UnavailableSceneFiles`, returns its reason there, so the UI can show
  Import and Export disabled with that reason.
- The adapter, `JsonSceneFiles`, reads with the same schema and never
  moves, renames or writes the file the user picked. It checks the
  envelope, the version, the size cap and every invariant, because
  GPUI 0.3's `PathPromptOptions` has no file-type filter. An older
  version is migrated in memory only. Its errors say: not an Open Record
  scene file, written by a newer version, larger than 16 MiB, or not a
  valid scene collection (with the broken invariant, whose message holds
  identifiers only). Export replaces the target atomically, refuses a
  collection past the cap, and does not create a missing directory.
  The suggested directory is the documents folder, else the home
  folder (`dirs`).
- `service.import(&document)` is one undoable edit; its active scene and
  allocator are ignored. Export writes `service.document()`.
- **Wiring.** `UiServices` gains an additive `scenes: SceneServices {
  service, files, persistence: ScenePersistence::{Memory, Saved} }`.
  `UiServices::in_memory()` keeps scenes in memory with
  `UnavailableSceneFiles`. `apps/desktop` always wires `JsonSceneFiles`,
  and replaces the service with one over `JsonSceneRepository` unless
  `OPENRECORD_UI_DEMO` is set in a debug build, there is no config
  directory, or the file is refused (then a warning, and memory for the
  session). After `openrecord_ui::run` returns, it flushes once more.
- Exports contain image paths and capture labels such as window titles.
  These are never logged; logs carry identifiers, counts and revisions
  only. A user who shares an export shares them.

### The scenes rail (`openrecord_ui::views::production::scenes`)

- **One source of truth.** The rail holds an `Arc` of the service's
  snapshot and redraws when the subscription reports a change; every
  action is a service intent, so undo covers everything the rail does.
  A refused intent changes nothing and its reason is shown in the panel
  it came from (`describe`, which never repeats user content).
- **Saving.** When the persistence is `Saved`, the revision changed and
  the save state is not `Saved`, the rail schedules a flush 500 ms after
  the last edit and runs the blocking `flush()` on GPUI's background
  executor; a newer edit replaces the pending task. A failed save shows
  its reason above the scene list. The state stays `Failed` after newer
  edits, so a failure counts as unsaved and the next change tries again
  (`model::save_due`). As first written, only `Pending` did, so after
  one failure nothing was saved until the exit flush.
- **Pure rules in `model.rs`.** Rows, captions, the selection (with an
  anchor for Shift ranges), drop targets, Alt+arrow steps, group and
  ungroup eligibility, nest choices and the removal questions are plain
  functions tested against the real `SceneService`.
- **Menus.** GPUI 0.3 has no per-element context menu, so menus are
  drawn with `deferred(anchored())` from shared pieces in
  `components/menu.rs`; the view owns what is open and what is
  highlighted. Disabled entries stay readable and say why.
- **Selection.** Selection, the collapsed groups and the open rename
  are view state, not part of the collection, and are not saved; they
  are pruned when the snapshot no longer holds their targets.
- **Demo.** In debug builds, `OPENRECORD_UI_DEMO=scenes` replaces an
  empty in-memory service with a sample document; other tokens open a
  rename, a removal question or a menu at start, for screenshots.

### Keyboard shortcuts (the scenes rail)

Bound per OS in a `SceneRail && !TextInput && !SceneMenu &&
!SceneConfirm` context, so they are off while the rename field, a menu
or the removal question has focus:

| Action | Windows | Linux | macOS |
|---|---|---|---|
| Undo | Ctrl+Z | Ctrl+Z | Cmd+Z |
| Redo | Ctrl+Y, Ctrl+Shift+Z | Ctrl+Shift+Z, Ctrl+Y | Cmd+Shift+Z |
| Rename | F2 | F2 (convention, unverified) | Return (Finder convention, unverified) |
| Remove (asks first) | Delete | Delete (convention, unverified) | Delete, Cmd+Delete, forward delete |
| Duplicate | none (Ctrl+D means delete in Microsoft's list) | Ctrl+U (GNOME) | Cmd+D (Finder) |
| Context menu | Shift+F10, Menu key | Shift+F10, Menu key (key name unverified) | Shift+F10 (a Windows convention; no macOS equivalent was found) |
| Reorder | Alt+Up/Down | Alt+Up/Down | Alt+Up/Down |

- Group and ungroup get no shortcut: Cmd+G and Ctrl+G mean Find Next on
  macOS and in GNOME.
- Alt+Up/Down is a convention; GNOME uses Alt+Up for "Up" in file
  browsers, so it is scoped to the rail.
- Return also presses the focused button, so on macOS it renames only
  while a list, or the rail itself, has the focus; on a button of the
  rail or a display of the picker it goes on to that control.
- Escape is bound in `SceneRail` without `!TextInput`. It cancels the
  rename, the menu or the removal question, and propagates when there is
  nothing to cancel, so drawers still close.
- Inside the lists, plain keys are handled by the list: Up, Down, Home
  and End move (Shift extends in the tree), Right and Left expand,
  collapse or move between a group and its members. In a menu, Up, Down,
  Home and End move the highlight, Enter or Space runs the entry, Tab
  and Escape close it.

## Options considered

### Option A — Snapshot memento instead of inverse edits

- Pros: undo is trivially exact; no inverse to get wrong.
- Cons: every entry holds a whole collection. With `Arc<Scene>` that is
  cheap in memory, but a gesture merge, a label and the identity of what
  changed (for the UI and the compositor) would still need the edit.
- Rejected: inverse edits that store prior values are exact too, and the
  seeded random test checks them against snapshots.

### Option B — Groups as hidden scenes, as OBS stores them

- Pros: one recursive structure; groups reuse the nested-scene path.
- Cons: hidden scenes leak into lists, identifiers and import; a group
  could be placed twice; the "no group in a group" rule becomes a rule
  about hidden scenes.
- Rejected: inline groups owned by their scene.

### Option C — Serde on the domain types

- Pros: no DTO layer.
- Cons: the file format would follow every rename in the domain, and the
  domain would depend on serde (ADR-0002 keeps it pure).
- Rejected: private DTOs in storage, decoded through `from_parts`.

### Option D — proptest instead of a seeded generator

- Pros: shrinking of failing cases.
- Cons: a new dev-dependency and a `cargo deny` review for a test that
  a 20-line xorshift generator covers. Every failure already names its
  seed and step, which replays it exactly.
- Rejected.

### Option E — An autosave thread instead of a UI-scheduled flush

- Pros: works without the UI.
- Cons: another thread with its own timer and shutdown, and a second
  writer to coordinate with the exit flush.
- Rejected: `flush()` on GPUI's background executor, debounced, plus one
  at exit.

### Option F — Free scene names

- Pros: no refusal when renaming.
- Cons: two scenes with the same name cannot be told apart in the rail,
  in menus or by screen readers.
- Chosen: unique scene names, enforced by the service, numbered copies.
  Sources and items may share names.

### Option G — One file per collection in a directory

- Pros: ready for several collections.
- Cons: a picker, renaming and deletion of collections that nothing asks
  for yet.
- Rejected for version 1: one file, in a format a directory can reuse.

### Option H — A read cap large enough for the domain limits

- Pros: every valid collection can be saved.
- Cons: about 107 MiB of JSON at the limits, read whole into memory
  from any file a user imports; no real collection comes close to
  16 MiB (that takes over a thousand texts of 4096 non-ASCII
  characters).
- Rejected: 16 MiB on reading and on writing, so a collection past it
  is refused with a message instead of being written and then refused
  on the next launch.

### Option I — Set an oversized `scenes.json` aside as corrupt

- Pros: the next launch starts with a saved, empty collection.
- Cons: this build never writes such a file, so it may be a newer
  build's; moving it would hide it from that build after a downgrade.
- Rejected: it is refused and left in place, like a newer version.

## Consequences

- The domain types `Scene` and `SourceKind` change shape; nothing used
  the old ones.
- Exact undo rests on two rules: inverses store prior values, and every
  float is finite. A future edit that stores a delta, or skips the
  copy-then-swap, would break it; the seeded random test guards both.
- Copying the collection on every edit is cheap thanks to `Arc<Scene>`.
  Rendering hundreds of rows without virtualisation may not be; the rail
  redraws only on change, and `uniform_list` is a later option.
- A crash or an OS kill loses up to about 500 ms of edits, and `run()`
  may not return when the OS ends the process. On Windows, GPUI 0.3
  ends the process itself at the end of a session (`WM_ENDSESSION`,
  `std::process::exit`), so the exit flush does not run then; the UI's
  debounced flush is what saves in that case.
- A collection that would encode past 16 MiB is kept in memory but not
  saved, and says so; the domain limits allow about 107 MiB.
- The render-list contract (pivot at the anchor, bounds replacing scale,
  clip chains instead of intermediate targets, no opacity) may need an
  adapter or a follow-up ADR when the GPU track defines its layer types.
- The Production left rail is now the scenes rail; the placeholder
  `views/production/library.rs` is gone. The UI crate gains shared line
  icons (`assets/icons`, served by `assets::icon_path`), a focus ring
  and menu pieces in `components`, and exports `FIELD_HEIGHT`.
- Adding a source only records it in the scene: choosing a display,
  window or device, and drawing anything, come with the source inspector
  and the compositor. Later: the source inspector, filters, transform
  handles, per-canvas layouts, opacity and blend modes, and the excluded
  source kinds.

## Verification

On Windows 11 Pro 10.0.26300, rustc 1.100.1:

- `cargo test -p openrecord-domain`: 74 tests.
  - The collection: every invariant refused with the collection
    unchanged; a direct cycle, a cycle through a group and a
    self-reference; depth 8 accepted and 9 refused; a group in a group,
    and crop, bounds or an anchor on a group, refused; non-finite floats.
  - Transforms (`Transform::matrix`, which the render list composes):
    position and rotation about each of the nine anchors, each of the
    five fit modes, bounds alignment, mirroring, and leaving or entering
    a group against the composed matrices.
  - Render lists with exact matrices: identity, translation and order,
    rotation about the centre, Contain bounds with crop, group
    composition, a cropped nested scene and its clip, clip order, a
    scene nested twice, a hidden subtree, unsized sources, the layer and
    visit caps. These use one anchor and one fit mode; the others are
    covered at the transform level only.
- `cargo test -p openrecord-application`: 104 tests, 45 of them for the
  scene service; 105 and 46 after the review added the test of a flush
  in progress (below).
  - 300 seeded sequences of up to 40 steps (24 kinds of step: every
    intent, valid or not, plus undo, redo and gesture bursts) over a collection with
    nested scenes, a group, a shared source, a hidden and a locked item.
    After every step: a refused intent changed nothing; the history
    matches the recorded states; the collection passes `from_parts`; the
    active scene resolves; new identifiers are above all earlier ones.
    At the end, undoing every entry gives back each recorded state down
    to the original exactly, extra undos change nothing, and redoing
    gives every state back to the end. The test also asserts that each
    path ran often enough; the run recorded 3339 entries, merged 689
    edits, refused 1536 intents and unwound 3225 entries at the end.
  - Targeted tests: cycle refusal through intents; group and ungroup;
    ungrouping keeps every layer's matrix; uneven groups refused; moving
    into and out of a group; removing a scene nested twice and undoing
    it; a shared source living until its last item goes; duplicate scene
    and item; import (remapping, renaming, one entry, limits); gesture
    merging and the capacity; lock; notifications; flush with a failing
    repository and a retry; `save_state()` and an edit returning while
    another thread's flush is held inside the repository; repair on
    load; the render list through the service.
- A compile-time assertion that `SceneService` is `Send + Sync` and
  `SceneSubscription` is `Send` (checked to fail with a non-`Send`
  type).
- `cargo clippy -p openrecord-domain --all-targets -- -D warnings` and
  the same for `openrecord-application`: clean. `cargo check
  --workspace` passes, so no other crate's library or binary used the
  old types; their test targets were not built.
- `cargo test -p openrecord-storage`: 75 tests (37 before this step, all
  unchanged after the `claim` move), 38 of them new.
  - Schema (14): a rich document (every kind, captures with and without
    a target, a nested scene, a group, every fit mode, crop, rotation,
    negative scale, `-0.0`, user text with quotes, backslashes, a line
    break and non-ASCII characters) round-trips exactly and bit for bit,
    and encodes deterministically; every documented field checked
    through `serde_json::Value`; the float sweep above; files that are
    not scene files; 25 malformed collections, each with its expected
    error (duplicate identifier, dangling source and scene,
    self-reference, a group in a group, `1e39`, `"NaN"` and `"inf"` as
    strings, values past the limits, unknown kinds, contents and
    alignments, malformed colours, untrimmed names, 1001 items in a
    scene, version 0 without a step); 5000 nested groups refused by
    the parser's depth limit, not a stack overflow; newer versions;
    unknown fields ignored; bookkeeping left for repair; the read cap;
    the write cap; the migration hook through a test-only step, and a
    failing, useless or misplaced step.
  - Repository (15): a missing file creates nothing until the first
    save, which creates the directory; round trip with the active scene
    and `next_id`; the on-disk fields; four kinds of corrupt file set
    aside byte for byte and never overwritten; a newer version refused
    with the bytes and the directory unchanged and the claim released;
    an oversized newer file refused and left; one open per path; a
    failed write keeps the file and memory and its message names
    neither the path nor anything planted in the collection; a
    collection past the cap not saved; a migrated file not written on
    open, its original copied to `scenes.json.v0` on the first save and
    only once, an earlier copy never replaced (`.v0-1`), and a failed
    copy failing the save with `scenes.json` unchanged until a name is
    free; `Debug` without user content; through `SceneService`, a
    dangling active scene and a low `next_id` repaired and saved on the
    next flush, then an edit saved and reloaded; a file whose
    identifiers reach `u64::MAX` loads, and a new scene is refused as a
    duplicate identifier (the allocator saturates) with nothing changed.
  - Files (8): export then import; six refused files (garbage, another
    format, newer, a cycle, a malformed field, too large) with their
    exact messages, the bytes and the directory listing unchanged; a
    missing file; an older file migrated in memory only; an export past
    the cap writes nothing; an export into a missing directory fails
    without creating it; an export imported into another service
    through `import` (renamed, remapped, one undo); the suggested
    directory.
  - `write_new` never replaces a file.
- `cargo test -p openrecord-ui`: 198 tests, one new for the in-memory
  `SceneServices`. With the rail: 232 tests, and 234 after the review
  added the save scheduling test (a change after a failed save, with a
  failing repository behind a real service) and the sentence shown
  when a file dialog does not open. The 30 rail tests cover the
  rows and captions, the selection, drops and Alt+arrow steps against
  the real service, group and ungroup rules, nest choices with cycles
  blocked, the removal questions (a group's members counted, the
  question placed after them), the refusal sentences, the menus'
  entries and disabled reasons, the bindings parsing on this platform
  and staying off in fields, menus and questions, and the demo document
  passing the domain checks. Four more cover the icons (served by file
  name, drawn on a 16-unit grid, no script or image), the focus ring
  and opaque menus in both themes.
- `cargo clippy` with `-D warnings` for storage, UI and desktop, `cargo
  fmt --all -- --check`, `cargo run -p xtask -- check-architecture`
  (20 crates), and `cargo build -p openrecord-desktop`.
- Smoke runs of `target/debug/openrecord.exe` on this machine, each with
  `OPENRECORD_CONFIG_DIR` under the worktree's `target/`, the window of
  that process only captured with `PrintWindow` and closed with
  `WM_CLOSE`:
  - a hand-written `scenes.json` with a dangling active scene and
    `next_id` 1: logged `scenes=2 sources=3 revision=1`; closing the
    window returned from `run()`, and the exit flush wrote the repaired
    file (`active_scene` 1, `next_id` 31, `-0.0` kept);
  - a file with a self-referencing scene: moved to
    `scenes.json.corrupt-<secs>`, identical to the fixture (`cmp`), with
    the warning naming the new path; nothing written on exit;
  - a version 2 file: refused with the warning, SHA-256 identical before
    and after, scenes kept in memory;
  - no file: nothing created at startup or exit;
  - `OPENRECORD_UI_DEMO` set: scenes kept in memory with the warning,
    the file untouched.
- The rail, in the same kind of runs, driven with mouse and key
  messages posted to that window only (no modifier keys: GPUI reads them
  with `GetKeyState`, which posted messages do not change) and captured
  after each step. A run was abandoned and repeated whenever the real
  pointer was over the window, because real pointer moves reach it too.
  - with `OPENRECORD_UI_DEMO=scenes`: selecting a scene shows its
    sources; Add creates "Scene", makes it active and opens its name
    selected; typing replaces it and Enter keeps it; F2 renames; Delete
    shows the question with Keep focused, Esc keeps; the eye hides a
    group and dims its members; Down moves the selection; right clicks
    open the scene and item menus at the pointer; the Sources Add menu
    adds a Color source; the … menu's "Undo add source" removes it;
    dragging "Starting soon" onto "Overlay" moved it after it; Tab
    visits the Scenes Add and … buttons, the scene list, the Sources
    Add button and the tree, each with its ring (from the tree, Tab
    wraps to the Scenes Add button: these are Production's only tab
    stops);
  - from the menus, opened with the Menu key or the pointer and driven
    with the arrows, End and Enter: Duplicate scene (the copy becomes
    active), Move up, Undo and Redo from the … menu, Remove… confirmed
    with Tab and Enter; for items, Move down, Group, Ungroup, and a
    scene nested from the Add menu; Remove confirmed for an item; the
    lock switched on; a member dragged onto a root row left its group;
  - a rename closed by clicking another scene keeps the name typed; a
    refused name closed that way leaves "Name not changed. Another
    scene already has this name." above the list; after Enter the field
    stays open with the reason under it;
  - every demo start state; the light theme for the rail, the scene
    menu and the removal question;
  - a rename survives the window going to the background and back
    (`WM_ACTIVATE` posted to the window), then takes typing and Enter;
  - with no file: the empty states, then Add, a name typed over the
    selected "Scene" and Enter; the debounced flush wrote it
    (`scenes.json` held "Intro"), and on exit the log said `scene
    collection already saved revision=2`;
  - with the fixture of the first smoke run: the loaded group, hidden
    and nested items drawn as in the file.
  - Measured on the captures: scene rows 32 px and source rows 40 px,
    2 px apart, 12 px from the panel's inner edges on both sides; the
    ring 2 px wide with a 1 px gap on every side. Contrast of the
    caption colours against the backgrounds sampled there: 5.8:1 (dark)
    and 5.6:1 (light) on a selected row, 5.8:1 and 4.7:1 on the panel.

## Not verified

- Nothing is drawn: no compositor consumes the render list yet.
- Use from several threads at once, beyond one case: a test holds a
  flush inside the repository on one thread while another thread reads
  `save_state()` and adds a scene, and checks that both return before
  the repository is released (with the save lock held across the write,
  as first written, that test timed out). Other interleavings were
  reviewed, not run; the thread-safety bounds are checked at compile
  time.
- Linux and macOS: nothing was run there, including file permissions,
  the directory sync after a rename and `dirs::document_dir`.
- Shortcuts with modifiers (Ctrl+Z, Ctrl+Y, Alt+Up/Down, Shift+F10),
  Ctrl+click and Shift+click were not pressed in the app: posted
  messages cannot carry modifiers. Their bindings are unit-tested;
  Undo, Redo, Move up and Move down were run from the menus instead.
- Menu entries not run in the app: Rename and Duplicate for items,
  Hide from the menu (the eye was used), Move up for items, Move down
  for scenes, Unlock.
- In the app, only one scene and one member were dragged; dragging into
  a group, and dropping outside any row, are covered by unit tests only.
- Screen readers: the roles, names and states are set but were not
  heard with Narrator, VoiceOver or Orca.
- Native file dialogs were not opened; import and export are covered by
  the storage and service tests, and the rail's import and export code
  was not run. A dialog that fails to open (GPUI returns an error, as it
  may on Linux without a desktop portal) shows "Could not import scenes:
  the system file dialog did not open." instead of nothing; that path
  was not run either.
- A failed debounced save shown in the rail (the failing repository is
  covered by the service tests).
- Two processes writing the same file (the last writer wins, as for the
  destination list).
- The macOS rename key (Return), the Linux F2 and Delete conventions and
  the Menu-key name outside Windows.
- Performance at the limits (20,000 items) was not measured; only the
  encoded size there was.

## Compliance and license notes

- No new dependency: no `Cargo.toml` and no `Cargo.lock` change.
  `futures`, `thiserror`, `serde`, `serde_json` and `dirs` were already
  dependencies of the crates that use them.
- OBS's documentation was read as a behaviour reference for bounds
  types and alignment only; no code was copied.
- The shortcut choices follow the platform guidance listed below; no
  text was copied.

## References

- OBS scene API reference (bounds types, alignment):
  <https://docs.obsproject.com/reference-scenes>
- Microsoft, keyboard accelerators (Undo, Redo, Rename, Delete, scoped
  accelerators):
  <https://learn.microsoft.com/en-us/windows/apps/design/input/keyboard-accelerators>
- Microsoft, keyboard shortcuts in Windows (Shift+F10, F2, Ctrl+Y, Esc):
  <https://support.microsoft.com/en-us/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec>
- Apple Human Interface Guidelines, keyboards (data behind the page):
  <https://developer.apple.com/tutorials/data/design/human-interface-guidelines/keyboards.json>
- Apple, Mac keyboard shortcuts (Finder Cmd+D, Cmd+Delete,
  Shift-Cmd-Z): <https://support.apple.com/en-us/102650>
- GNOME HIG, keyboard (Undo, Redo, Duplicate Ctrl+U, Find Next Ctrl+G,
  Alt+Up): <https://developer.gnome.org/hig/reference/keyboard.html>
- GPUI 0.3.0 `App` (`prompt_for_paths`, `prompt_for_new_path`):
  <https://docs.rs/gpui/0.3.0/gpui/struct.App.html>
- GPUI 0.3.0 `InteractiveElement` and `StatefulInteractiveElement` (drag
  and drop, key contexts, focus):
  <https://docs.rs/gpui/0.3.0/gpui/trait.InteractiveElement.html>,
  <https://docs.rs/gpui/0.3.0/gpui/trait.StatefulInteractiveElement.html>
- S. Vigna, "An experimental exploration of Marsaglia's xorshift
  generators, scrambled" (xorshift64*), 2016.
- `serde_json` 1.0.157 source, read in the local Cargo registry:
  `src/de.rs` (float parsing without the `float_roundtrip` feature, which
  this workspace does not enable; the depth limit; `ignore_value`, which
  skips unknown fields without recursion).
- `gpui_platform_windows` 0.3.0 source, read in the local Cargo
  registry: `src/platform.rs` (`run` returns after `WM_QUIT`;
  `WM_ENDSESSION` ends the process with `std::process::exit`).
