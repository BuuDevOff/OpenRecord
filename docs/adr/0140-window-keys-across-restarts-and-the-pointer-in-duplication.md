# ADR-0140: Window keys across restarts, and the pointer in duplication frames

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 4.1f; amends the keys of
  [ADR-0076](0076-window-capture-through-windows-graphics-capture.md) (window capture) and
  completes the cursor that
  [ADR-0077](0077-dxgi-desktop-duplication-display-fallback.md) (duplication
  fallback) left out; titles are user content as in
  [ADR-0026](0026-scene-model-collections-undo-and-persistence.md).
- **Code:** `crates/application/src/services/window_keys.rs` (key format
  and matching rule), `crates/capture/src/windows/top_windows.rs` (image
  and class), `crates/capture/src/windows/mod.rs` (ids),
  `crates/capture/src/windows/duplication/pointer.rs` and `output.rs`
  (pointer).
- **Supersedes / superseded by:** none.

## Context

ADR-0076 keys a window source by its handle and process id. Both die
with the window, so a scene saved with a window source shows "This
window is not open." after the application or the system restarts, until
the user picks the window again. ADR-0076 named the way out: an
executable, a class and a title matched at open, as OBS does.

ADR-0077's duplication fallback delivers the desktop image without the
pointer: duplication reports the pointer apart (position and visibility
with each frame, shape through `GetFramePointerShape`), and the frames
ignored `capture_cursor`.

## Decision

**Key format.** A window key is its live part followed by its identity:
`windows.window:<hwnd hex>:<pid>?image=<image>&class=<class>`. The image
is the file name (no folder) of the owning process's image, read with
`PROCESS_QUERY_LIMITED_INFORMATION` and `QueryFullProcessImageNameW`
(empty when the process refuses even that, as a protected or elevated
one does); the class is `GetClassNameW`. Each is cut to 48 characters,
and `%`, `?`, `&`, `=`, `:` and control characters are written `%XX`, so
a key stays within the scene collection's 512-byte limit. The format
and the rule live in the application layer
(`services::window_keys`), which any window backend can use; the
Windows backend only builds the identity. Keys saved before (no
identity) still open while their window lives, and then match only
themselves.

**Title hint.** The title is not in the key. The hint is the title
already saved with the source as its label (ADR-0076), and titles are
compared in memory only: never logged, never put in an error.

**Matching rule** (`find_window`, in this order):

1. The window whose key equals the saved key.
2. Otherwise only windows with the same image and class (compared
   without regard to case, as Windows compares them) are candidates.
3. A candidate whose title equals the hint (case and runs of white
   space ignored).
4. The candidate whose title is most like the hint, when the likeness
   (Sørensen-Dice coefficient of letter pairs) is at least 0.5.
5. The only candidate, whatever its title: single-window applications
   often change their title.
6. Otherwise none: several windows could be the one and none looks like
   it, so the user picks again rather than see the wrong window.

Ties go to the front-most window (the backend lists front to back).

**Pointer.** When `capture_cursor` is set, the duplication keeps the
pointer's latest position, visibility and shape and draws it into each
BGRA desktop image as the hardware cursor would: monochrome shapes
through their AND and XOR masks (black, white, unchanged, inverted),
colour shapes blended with straight alpha, masked colour shapes
replacing the pixel (mask 0) or XOR-ing into it (mask 0xFF), clipped at
the image's edges, opaque. A frame in which only the pointer moved
re-reads the last desktop image from the staging texture (no new GPU
copy) and delivers it with the pointer redrawn, stamped with the pointer
update's time; it counts as a readback and in `pointer_frames`. A
hidden pointer, or a pointer on another display, is not drawn.

## Options considered

### Title in the key, matched at open (OBS)

- Pros: the key alone finds the window.
- Cons: the title would be in every place a key goes, logs included.
  The label already carries it, saved with the source.

### Hash of the title in the key

- Pros: no title in the key.
- Cons: a hash cannot be matched loosely, and titles change.

### Re-match inside the capture port's `open`

- Pros: any caller with a stale descriptor would get the window.
- Cons: the preview finds a source among `enumerate`'s results before it
  opens it, so the port never sees a stale key from it; the rule would
  also be Windows-only and untestable without other processes' windows.
  The application layer matches instead, on descriptors any backend
  produces.

### Pointer drawn on the GPU

- Pros: no CPU pass over the pointer's pixels.
- Cons: duplication delivers CPU frames today (ADR-0077); a pointer is
  at most a few thousand pixels, drawn on the CPU while the frame is
  still owned by the capture thread.

### Keeping a CPU copy of the last image for pointer-only frames

- Pros: no second map of the staging texture.
- Cons: a full extra image in memory per session (33 MB at 4K). The
  staging texture already holds it.

## Consequences

- A scene's window source can come back after a restart once the
  program preview resolves its key with `find_window_source` instead of
  an exact match (`crates/application/src/services/program_preview/
  inputs.rs`, reserved during this round; the exact lines are in the
  round's report). Until then the preview still matches keys exactly.
- The window menu (`crates/ui`) still marks the window in use by exact
  key, so after a re-match it says "The chosen window is not open."
  while the preview shows the window, until the scene's key is replaced
  by the new one. Rewriting the saved key after a re-match is left for
  later.
- Logs that name a source id now also name the image file name and the
  window class of a window source; never its title or a folder.
- A pointer move alone costs one readback of the whole image when the
  pointer is drawn (as a desktop change does).
- Not verified live: the pointer in real duplication frames (the drawing
  and the update rule are unit-tested on synthetic shapes), a re-match
  after a real application restart (tested with two windows of a test
  process, the first closed before the second opened, and with keys of
  other processes' windows built by hand), and a rotated display's
  pointer position (frames are delivered unrotated, ADR-0077).

## Compliance and license notes

No new dependency: one more feature of the `windows` crate already in
use (`Win32_System_Threading`, for `OpenProcess` and
`QueryFullProcessImageNameW`).

## References

- Microsoft Learn: `IDXGIOutputDuplication::GetFramePointerShape`,
  `DXGI_OUTDUPL_POINTER_SHAPE_TYPE`, `DXGI_OUTDUPL_FRAME_INFO`,
  `QueryFullProcessImageNameW`, `GetClassNameW`.
- Microsoft's Desktop Duplication sample (pointer drawing rules).
- OBS Studio window capture (executable, class and title matching).
