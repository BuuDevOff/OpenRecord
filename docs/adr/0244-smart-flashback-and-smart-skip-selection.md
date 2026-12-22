# ADR-0244: Smart Flashback and Smart Skip chosen from the keyframe index

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 17.7a (Smart Flashback), 17.7c (Smart Skip);
  17.7b and 17.7d left for a later version; ADR-0089 § 6 and § 7
  (Instant Delay, proposed); ADR-0212 (packet store), ADR-0213 (output
  timeline and splice rules), ADR-0224 (leak guard and fallback order),
  ADR-0230 (controller). Specification:
  [`docs/architecture/instant-delay.md`](../architecture/instant-delay.md)
  § 6, § 8.2 and § 11.
- **Code:** `crates/application/src/services/delay_flashback.rs` and
  `crates/application/src/services/delay_flashback/` (`select`, `skip`,
  `spans`, `ledger`); `PacketStore::held_keyframes` in
  `crates/application/src/services/packet_store.rs`.

## Context

Phase 7 of Instant Delay is optional for the first version. Its first
two items ask for:

- **Smart Flashback (17.7a):** filler made of content already in the
  store, better than the controller's plain Replay Loop of the last
  seconds: compatible segments, repetition limits, an option to replay
  only what viewers already saw, spans the user excluded, and a REPLAY
  marker on the picture only in profiles that allow composition.
- **Smart Skip (17.7c):** when catching up after a lowered delay, jump
  over spans that are not worth showing (menus, matchmaking, loading,
  "be right back"), with no permanent heavy analysis in the
  Competitive profile.

ADR-0224 § 3 noted that letting a replay show content after the
protection boundary needs a record of what a lane actually sent, since
an Instant Skip leaves content below the newest capture sent that was
never broadcast.

## Decision

1. **Pure selection over the keyframe index.** Both features are pure
   functions over the store's keyframe index (position, epoch, capture
   time), read with `PacketStore::held_keyframes` and converted to the
   controller's `Keyframe`. No clock, no thread, no I/O; the controller
   calls them at a splice, not per packet.
2. **A flashback is whole GOPs of the connection's epoch.** It starts at
   a keyframe and ends at a later one (not played). Every GOP has both
   keyframes in the connection's epoch (no new sequence headers) and no
   gap record inside.
3. **The horizon.** Nothing captured at or after
   `min(hold, max(T_a, now - D + 1))` plays: before the delayed content
   not yet played, and either before the protection boundary or at
   least the delay old, the leak guard's own rule. A flashback is
   therefore never refused by the guard.
4. **User exclusions.** A GOP sharing any capture time with an excluded
   span never plays. An exclusion can be open (started, not ended); it
   then covers everything after its start. When the bounded list is
   full, the two closest spans merge: more is excluded, never less.
5. **Already broadcast only (on by default).** A `BroadcastLedger` per
   destination records the spans of video capture time sent without a
   break; the caller breaks it at every splice, skip, trim and gap.
   With the option on, every GOP of a flashback lies inside one span.
   Audio does not extend a span, so audio stored ahead of a keyframe
   never claims video that was skipped. When full, the oldest span is
   forgotten: less counts as broadcast, never more. The strict rule of
   ADR-0224 still applies on top: the ledger narrows what plays; it
   never lets the guard's horizon move.
6. **Repetition limit.** A `ReplayHistory` counts each GOP's plays by
   its keyframe position; a GOP plays at most `max_plays` times (2 by
   default, 0 turns flashbacks off). When full, the oldest count is
   dropped and every GOP at or before it counts as played to the limit.
7. **Choice.** The least replayed content first, then the newest: the
   longest run of qualifying GOPs (at most `max_length`, 30 s by
   default) ending at the newest GOP that gives at least `min_length`
   (1 s). A GOP longer than `max_length` is never cut.
8. **REPLAY marker.** `ReplayMarker::OnPicture` only when the profile
   allows composition; otherwise `NotDrawn`, and only the app's own
   status shows a replay. Drawing the marker needs the composition and
   re-encoding of the Cinematic path, which is not built.
9. **Smart Skip jumps inside user marks.** Marks are spans the user
   placed (`SkipMarks`, kinds Menu, Matchmaking, Loading, Brb); nothing
   analyses the picture or sound, in any profile. A jump leaves at the
   first keyframe at or after a mark's start from which it can go on and
   resumes at the latest keyframe at or before both the mark's end and
   `leave + (lag - target)`. So the content jumped over lies wholly
   inside the mark, the lag after the jump is never below the target
   (rounding toward older content, as ADR-0213's splice rules), and
   every keyframe from the cursor to the resume point is of the
   connection's epoch. `plan` lists the jumps in the order the cursor
   reaches them and what is left for an Instant Skip or a GOP-tail
   catch-up. When the mark list is full, the oldest mark is forgotten:
   less is skipped, never more.

## Options considered

- **Detected spans** (scene analysis, audio silence, a game API): would
  find menus and loading screens without the user, but needs decoding
  or analysis while live, which the Competitive profile forbids. Left
  for a later version as an optional source of marks.
- **Cutting a flashback inside a GOP** to fit `max_length` exactly: the
  end could be any frame (no B-frames), but repetition counts would
  then be per partial GOP. Rejected for whole GOPs.
- **A "newest capture sent" horizon instead of the ledger:** cannot tell
  skipped or trimmed content from broadcast content (ADR-0224 § 3).
  Rejected.
- **Merging overlapping skip marks:** would allow longer jumps, but a
  full list merging two marks would skip unmarked content between them.
  Rejected; marks stay as the user made them.

## Consequences

- The controller (17.5, ADR-0230) can replace its Replay Loop window by
  `choose` and call `next_jump` before an Instant Skip or a trim. It
  must then feed the ledger (video packets of the delayed content, and
  a break at every splice, skip, trim and gap) and the history (each
  flashback played). This wiring is not done here.
- No UI places marks or exclusions yet; the shortcuts and the quick
  control (17.10) are where they belong.
- Later versions: Custom Media and a BRB scene as filler (17.7b),
  detected spans, the composed REPLAY marker, slow motion and
  time-stretched catch-up (17.7d).

## Verification

- `cargo test -p openrecord-application --lib delay_flashback`:
  unit tests of the choice (horizon, exclusions open and closed, the
  broadcast-only option, gaps and epochs, the order of repeated
  flashbacks and the limit), of the jumps (inside the mark, at most the
  excess, kinds, epochs, open marks, a later leaving point), of the
  bounded lists giving way in their safe direction; 300 seeded random
  sessions of up to 200 flashbacks each and 400 seeded random catch-ups,
  checked against oracles written apart from the code (128-bit
  arithmetic for the guard's rule): never newer than the protection
  allows, never a user-excluded span, only broadcast content when asked,
  the repetition limit held over the whole session, the least replayed
  and newest clip chosen; never below the target, never over unmarked
  content or a kind not chosen, never across another epoch, and a jump
  found whenever one exists. One test chooses a flashback from the real
  packet store's index after 40 s of 30 fps video.
- Not verified: the controller playing a chosen flashback or a jump
  (not wired), a live stream, the REPLAY marker on a picture.
