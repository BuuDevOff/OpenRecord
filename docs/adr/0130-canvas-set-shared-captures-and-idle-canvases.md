# ADR-0130: Canvas set, shared captures and idle canvases

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 5 (independent PC-only, mobile-only,
  dual-canvas and custom canvas modes and resolutions; capture resources
  shared across canvases; simultaneous and single-canvas modes without
  idle work); ADR-0061 (media pipeline: canvases, compositor, fan-out),
  ADR-0026 (scene model and render list), ADR-0078 (studio mode on both
  canvases), ADR-0012 (constant-rate canvas).
- **Supersedes / superseded by:** none. Builds on proposed ADR-0061.

## Context

The domain had a `Canvas` value (mode, size, frame rate) and nothing
that said which canvases a profile has, which shapes and sizes are
allowed, or which of them should run. ADR-0061 decided that a capture
session is shared by every canvas that reads its source, counted by
reference, and that idle work is not done (section 9: a canvas runs only
while an output or a shown preview needs it). Neither rule had code.

Constraints:

- A canvas feeds encoders through an NV12 pass (ADR-0017), so its sides
  must be even (4:2:0 chroma), and the hardware encoders bound its size
  (NVENC H.264 4096, HEVC and AV1 8192 a side).
- ADR-0061 sizes the capture pool for at most five consumers of one
  source (`2K + 1` textures out of today's 12).
- Canvases may run at different rates (ADR-0061, section 3).
- The domain stays pure (ADR-0002); opening a capture is asynchronous
  and lives behind the capture port.

## Decision

### Canvas formats (`openrecord_domain::canvas::format`)

- Aspect presets: 16:9 (Widescreen), 9:16 (Vertical), 1:1 (Square),
  4:5 (Portrait) and Ultrawide, which covers the two panel ratios sold
  as "21:9": 64:27 (2560×1080, 5120×2160) and 43:18 (3440×1440). Each
  preset has standard sizes and a default (1920×1080, 1080×1920,
  1080×1080, 1080×1350, 3440×1440). Any other valid size is custom; a
  size whose ratio matches a preset exactly is recognised as that preset.
- Sizes: each side from 128 to 8192 px, even, at most 7680×4320 pixels
  in area.
- Frame rates: from 1 to 240 frames a second, compared exactly as
  rationals, with a denominator of at most 1001 (the NTSC rates).
- Output color: any Y'CbCr color space; the identity (RGB) matrix is
  refused, since no encoder takes it.
- Shape per mode: PC is wider than tall, Mobile taller than wide, Square
  as wide as tall, Custom anything. Widescreen and Ultrawide make PC
  canvases, Vertical and Portrait Mobile canvases.

### The canvas set (`openrecord_domain::canvas::set`)

- A `CanvasSet` holds one to four canvases (four canvases plus the
  standalone preview are the five consumers ADR-0061 sizes the capture
  pool for). Each has a unique identifier, a unique name of 1 to 64
  bytes without control characters, its own settings (mode, size, frame
  rate, output color) and an enabled flag. At least one canvas stays
  enabled. Identifiers are never reused within a set.
- The setup is read from the enabled canvases: PC only, Mobile only,
  Dual (one PC and one Mobile canvas) or Custom (anything else).
  Picking PC only, Mobile only or Dual enables the first canvas of each
  needed mode, disables the others (their settings are kept) and adds a
  standard canvas when none of that mode exists. Custom is never picked;
  it comes from enabling canvases one by one.
- Every change is checked before it is kept; a refused change leaves the
  set as it was.
- The standard set is Dual: PC 1920×1080 and Mobile 1080×1920, both at
  60 fps in BT.709 SDR, matching the two canvases the main window shows.

### What runs (`openrecord_application::services::multi_canvas`)

- `plan()` takes the set, the outputs (recording, replay buffer, virtual
  camera, each destination) with the canvas each reads and an encoder
  profile, and the canvases whose preview can be seen. It returns:
  - the canvases that run: enabled, and read by at least one output or
    with a shown preview. An enabled canvas that nothing reads is idle:
    it neither draws nor encodes. A canvas that only previews has no
    encoder session.
  - per running canvas, one encoder session per distinct profile, with
    the outputs it feeds (ADR-0061, section 5). Equal profiles on two
    canvases are two sessions.
  - refused outputs: routed to a disabled or unknown canvas, or routed
    twice. An output is never moved to another canvas silently.
  - the captures of the running canvases, one per capture key (kind,
    adapter key of the target, cursor switch), with the canvases reading
    it and the rate of the fastest of them. Captures of idle and disabled
    canvases are not listed.
- `captures_in()` lists the capture sources of a canvas's render list,
  built at the canvas's own size, so each canvas keeps its own layout,
  crop and overlays (ADR-0026, ADR-0078).
- `SharedCaptures` holds one session per capture key. `apply()` makes
  the open sessions match a plan's captures: what no running canvas reads
  is closed (its handle dropped), what is new is opened, and a session
  whose fastest canvas changed rate is reopened at the new rate, opening
  the new session before dropping the old one. A failed open is reported
  and tried again on the next `apply()`; a failed reopen keeps the old
  session at its old rate.

### Saving the set and the Video page (added 2026-12-22)

- The preferences port keeps the set: `canvas_set()` and
  `save_canvas_set()`, added with defaults, so a store that keeps no
  canvases reads the standard set (`None`) and refuses a save. `None` is
  the standard set; the Video page saves the standard set as `None`.
- Preferences format 9 stores it as `canvases`: each canvas's identifier,
  name, mode, size, frame rate as a fraction, output color by name and
  enabled flag, in order, with `next_id`, the identifier the next added
  canvas gets (`CanvasSet::next_id`, read back with
  `CanvasSet::from_stored`), so a removed canvas's identifier does not
  come back after a save. Format 8 files read with none. Canvases that do
  not make a valid set, or names this build does not know, make the file
  corrupt, so it is set aside like any other invalid preference.
- Settings > Video has a Canvases section: the setup (PC only, Mobile
  only, PC and Mobile, Custom); for each canvas shown its shape (a preset
  at its standard size, or a custom size), width, height and frame rate
  (a whole number, a decimal, where 29.97, 23.98 or 23.976 read as the
  NTSC rate n × 1000/1001, or a fraction), checked as typed with the
  problem under its field and applied with Enter or Apply. Custom shows
  every canvas with a switch, Remove and Add canvas. A typed size keeps
  the canvas's mode: a PC canvas typed taller than wide is refused with a
  message, not turned into a Mobile one. Output color is a choice of
  four, all SDR and with BT.709 primaries and transfer: BT.709 or the
  BT.601 matrix, in limited or full range (`CanvasColor`), which every
  compositor converts to and every container describes; in the stream
  itself Microsoft's software H.264 encoder says the range, not the
  matrix. A color of the file
  that is none of them (HDR10) is drawn, and shown, as BT.709: the canvases
  are composed in 8 bits.
- Every change is saved at once on the background executor; one made
  during a save is saved after it; a failed save puts back what was
  saved and says why.

## Options considered

### Option A: a canvas set with derived setup, a pure plan and a keyed registry (chosen)

- Pros: the named setups and custom ones are one model; the rules are
  unit-tested without devices; the capture port and its adapters do not
  change.
- Cons: the caller must turn the plan into running threads and sessions;
  a reopen at a new rate costs a short overlap of two sessions.
- License: no new dependency.

### Option B: a setup enum stored beside the canvases

- Pros: the selected setup is explicit.
- Cons: the stored setup and the enabled flags can disagree; Custom needs
  its own list anyway.
- License: no new dependency.

### Option C: run every enabled canvas all the time

- Pros: simplest; switching outputs never starts a canvas.
- Cons: draws and captures what no output reads, against ADR-0061's
  "idle work is not done" and the TASK item.
- License: no new dependency.

### Option D: a capture session per canvas

- Pros: canvases fully independent, each at its own rate.
- Cons: one display captured twice; a camera usually cannot be opened
  twice at all.
- License: no new dependency.

## Consequences

- Positive: PC-only, Mobile-only, Dual and custom canvas sets with
  16:9, 9:16, 1:1, 4:5, ultrawide and custom sizes, each canvas at its
  own size, rate and color, with tests; one capture per source across
  canvases; no drawing, capture or encoding for canvases nothing reads.
- Negative: a capture shared by canvases at different rates runs at the
  fastest one, and the slower canvas takes the newest frame of each slot
  (ADR-0012). Lowering a shared capture's rate after the fast canvas
  stops reopens it, which costs one overlap of two sessions. A device
  that cannot be opened twice (most cameras) fails that reopen and keeps
  its former rate; the adapter for such devices will need a stop-then-open
  path, which is not decided here.
- Follow-up, not done here: the composition root handing the saved set
  to the pipeline; the media pipeline running one canvas thread per
  `CanvasRun` (ADR-0061) and the program preview reading
  `SharedCaptures` instead of opening its own captures; per-canvas output
  routing in the destinations page (TASK 9.4b).

## Compliance and license notes

None: no dependency is added.

## References

- ADR-0061, sections 2, 3, 5 and 9.
- NVIDIA Video Codec SDK, NVENC support matrix (maximum sizes per codec).
