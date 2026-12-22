# ADR-0212: The packet store's medium port, cursors, retention and hand-off

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 17.1b (delay value), 17.2a (store core and its
  port), 17.2b (retention and accounting), 17.2c (pipeline hook, not
  built), 17.2d (replay buffer on the store, not built), 17.3a (ring file
  adapter, not built); ADR-0089 §1, §3, §4 and §9 (proposed), which this
  ADR refines; ADR-0002 (hexagonal architecture); ADR-0121 (replay
  buffer); ADR-0213 (delayed output timeline). Specification:
  [`docs/architecture/instant-delay.md`](../architecture/instant-delay.md)
  § 1, § 3.5, § 3.6, § 4.1 and § 4.3.
- **Code:** `crates/domain/src/stream/delay.rs` (`StreamDelay`,
  `DelayUnit`, `DelayPreset`), `crates/application/src/ports/packet_store.rs`
  (`PacketMedium`), `crates/application/src/services/packet_store.rs` and
  `crates/application/src/services/packet_store/` (`PacketStore`,
  `StoreWriter`, `Cursor`, `MemoryMedium`, `hand_off`).

## Context

ADR-0089 decides on one shared store of encoded packets, written once
and read by independent cursors, with a RAM-only mode and a ring file
on disk. It leaves open the shape of the port, what a cursor is, how
retention meets the 1200 s limit, and how the fan-out hands packets over
without waiting. TASK.md 17.2a and 17.2b need those answers to build the
store in memory first.

## Decision

### 1. The delay value

`StreamDelay` holds whole seconds, 0 to 1200. Seconds are ASCII digits
only (leading zeros read, never written); `MM:SS` is one or two digits
of minutes, a colon and exactly two digits of seconds, at most 20:00.
Text is read exactly as given: no sign, no whitespace, no decimal
separator. Numbers from a file or a slider (`i64`, `f64`, `Duration`)
refuse negatives, fractions and anything above 1200 s rather than round
or clamp them. Steps (`stepped`) clamp to the limit.

### 2. The port is a byte medium

`PacketMedium` is a circular store of bytes addressed by logical
positions that only grow (`position % capacity`): `capacity`,
`allocated`, `write_at` and `read_at`, all through `&self`. The store
core in the application owns the record format, the keyframe index, the
epochs, the cursors and retention, so a medium needs no knowledge of
records. `MemoryMedium` is the RAM-only medium: segments allocated on
first write and reused, one lock per segment held for one copy.

This differs from ADR-0089 §9, which names a record-level port (append,
read at, keyframe index, retention). For the ring file of 17.3a it
means:

- the writer reads the oldest record's header from the medium to push it
  out, so the file adapter must serve the bytes of any held position,
  including bytes it has just written;
- the core's metadata lock is held while a record is written to the
  medium, so a file medium's write latency adds to the time a cursor
  waits to seek or open (never to its reads);
- block sequence numbers in the file are the adapter's own check; the
  core already refuses bytes reused under a reader (below).

If 17.3a shows the write under the lock costs too much, the lock can be
released around the medium write without changing the port.

### 3. Records

Each record is a 64-byte little-endian header (magic, kind, keyframe
flag, track, video codec, framing, epoch, payload length, CRC-32 of
header and payload, pts and dts with their own time bases, dropped
count for gaps, capture time in nanoseconds) and the payload, copied
once from the packet. The codec and framing are kept per record so a
packet comes back exactly as the encoder gave it. A gap record marks
packets the hand-off dropped. Epochs are numbered from 1; the tracks of
the last `max_epochs` epochs are kept, and an older epoch's tracks are
forgotten even while its records are held (a reader then treats them as
unusable).

### 4. Cursors are positions

A cursor is a registered slot (its delay, for retention and reports)
and a position. The writer never waits for a cursor and never keeps a
byte because of one. A read takes no store lock: it reads the record
from the medium and then checks that the oldest position held has not
passed it. The writer raises the oldest position before it reuses any
byte, so a read of reused bytes is always caught. A cursor whose
position is no longer held gets `Overrun`; one whose record fails its
checks gets `Corrupt`; neither moves the cursor, which must seek (oldest,
newest, or the latest keyframe at or before a time, optionally of one
epoch). The first record read after opening or seeking, and the first of
each new epoch, is announced as an epoch change.

### 5. Retention

Retention is the largest delay among open cursors, at most 1200 s, plus
a GOP margin of at most 60 s (4 s by default). After each append the
store lets go of everything before the latest keyframe whose capture
time is at or before `newest capture - retention`. The content held
therefore spans at least the retention once that much was written and
less than the retention plus one GOP.

This reads "at most 1200 s of content" (TASK.md 17.2b, ADR-0089 §3) as
"at most 1200 s of delay": a cursor at the full 1200 s must find its
keyframe at or before `now - 1200 s`, which needs up to one GOP more. A
20-minute delay holds about 1206 s with the default margin and 2 s GOPs,
at most 1262 s with the largest margin.

The medium's capacity bounds the bytes whatever the retention: a record
that does not fit pushes the oldest ones out, counted as pushed out and,
for content retention still wanted, as short. A damaged oldest header
does not stop the writer: it goes on from the next indexed keyframe, or
lets everything go, and counts it.

### 6. The hand-off

The fan-out offers each packet to a feed that never waits: it copies the
payload into chunks of a fixed pool (2 MiB in 16 KiB chunks by default,
each chunk taken whole the first time it is used) and queues it in one
of a fixed number of slots (256). When the pool or the queue is full,
or the packet is larger than the pool, the packet is dropped; the next
packet that gets through carries one gap record (count and first
capture time). An epoch that cannot be queued waits in the feed, and
packets are dropped until it goes through, so no packet lands in the
wrong epoch. The writer's thread pumps the queue into the store; a
packet the store refuses becomes a gap of one.

Once warm, offering, pumping, appending, evicting, indexing and reading
allocate nothing, except an epoch's track list and the first time a
slot carries a packet of more than four chunks.

## Consequences

- The ring file adapter (17.3a) implements four methods and inherits the
  record format, the index, the cursors and retention.
- A 20-minute delay keeps slightly more than 20 minutes of content; the
  sizing of the ring (spec § 4.2) already adds whole GOPs of margin.
- The memory of the RAM-only mode is the medium's capacity, the index,
  the epochs and the hand-off pool; nothing grows with the stream's
  length.
- The store is not yet fed by the program pipeline (17.2c). The replay
  buffer is a cursor of a store of its own, which it writes until 17.2c
  (17.2d, ADR-0121's revision); `PacketStore::keyframe_from`,
  `Cursor::seek_keyframe_from` and `Cursor::skip` (a header without its
  payload) serve it and the lanes fed by a cursor (ADR-0231).

## Verification

Unit tests in `crates/domain/src/stream/delay/tests.rs` (the table of
spec § 1.2, the limits of § 14.1, every value in both units, every
two-digit `MM:SS` pair, seeded random text and numbers) and in
`crates/application/src/services/packet_store/tests.rs` and `tests/`
(exact records, capacity, wrap-around, eviction, overrun, gaps, epochs,
keyframe index, damaged records, retention at 10 s, 60 s and 1200 s,
stalled cursors, per-cursor bytes, the hand-off's drops, gaps and
epochs, readers on other threads, and seeded random runs against a
model). `crates/application/tests/packet_store_alloc.rs` counts the
allocations of the hot path once warm.

Not verified: a file medium, the hand-off fed by the real fan-out, and
any performance figure.
