# ADR-0460: What the computer plays, for plugins

- **Status:** Proposed
- **Date:** 2026-12-31
- **Authors:** BuuDevOff
- **Related:** ADR-0064 (capabilities), ADR-0215 (protocol 1), ADR-0306 (media
  on the pipe), ADR-0397 and ADR-0398 (D-Bus on Linux), ADR-0456 (the kit).
- **Code:** `crates/application/src/ports/media_sessions.rs`,
  `crates/platform/src/media_sessions.rs` and its folder,
  `crates/plugins/src/runtime/feeds.rs`, `crates/plugins/src/media/told.rs`.
- **Tests:** beside the code; `crates/plugins/tests/told_plugin.rs` over the
  real pipe; `apps/cli/tests/script_plugins.rs` for scripts.
- **Supersedes / superseded by:** none.

## Context

A "now playing" widget needs the title, the artist and the picture of what the
computer plays, in whichever program. That tells what somebody listens to.

## Decision

1. **A capability, `media-session`**, elevated: it needs the check box. Manifest
   format 6, media plugins and scripts, host API 0.1.4. A plugin built for an
   earlier one is told nothing.
2. **Watched only while such a plugin runs.** The thread that polls the plugins
   starts the watch and ends it. Nothing is kept, and nothing is written to a
   log: `NowPlaying` prints the lengths of its texts.
3. **Windows**: `GlobalSystemMediaTransportControlsSessionManager`, by its
   events. **Linux**: the players that speak MPRIS, by the signals of the session
   bus, with `zbus`, already used by this crate. A picture is read from a file,
   never fetched from the network. **macOS**: no public interface tells what
   other programs play. Private ones are not used. The user is told so by a
   notification, and the plugin that nothing plays.
4. **The one that plays is told**, the one the system calls current before the
   others, then a paused one.
5. **Told when it changes**, not as time goes by: a position is a change when it
   is 1.5 seconds or more from where it was expected. What does not fit in the
   plugin's queue is told later, the last state alone.
6. **The picture**, PNG or JPEG, at most 4 MiB, is sent once for each piece, and
   again with the next piece even when it is the same. Without that, 0 bytes
   could mean "none" or "the same".
7. **The time** is on the clock of the pictures the plugin is asked for. Before
   the first one there is no such clock: `at_us` is 0, and the message comes
   again with the first picture.

## Consequences

- Two views that show a plugin draw on two clocks. The one that asked first is
  followed until it stops asking for 2 seconds, so in the other view the
  position is off.
- A player that does not speak to the system's media controls is not seen.
- A player that hides its times gives a length of 0.
