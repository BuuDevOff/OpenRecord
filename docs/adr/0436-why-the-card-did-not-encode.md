# ADR-0436: A report says why the graphics card did not encode

- **Status:** Proposed
- **Date:** 2026-12-29
- **Authors:** BuuDevOff
- **Related:** ADR-0062 and ADR-0237 (Media Foundation), ADR-0330 (textures to
  the encoder), ADR-0368 and ADR-0369 (performance reports).
- **Code:** `CardRefusal` in
  `crates/application/src/services/encoder_settings/encoder_choice.rs`;
  `crates/encoding/src/media_foundation/{step,backend,encoder,mapping}.rs`;
  `apps/desktop/src/recording/system/system_encoder.rs`.
- **Tests:** `mf_video_software.rs`, `asynchronous_tests.rs`, `mapping.rs`,
  `performance_tests.rs`, `performance_reports_tests.rs`.
- **Supersedes / superseded by:** none.

## Context

Eighteen reports of 0.9.0-alpha.4 came from two kinds of computers with Intel
graphics (HD 630 and UHD). All eighteen encoded on the processor, with
Microsoft's encoder. Open Record tries Intel's Quick Sync first, through Media
Foundation, so it was passed over: the reports do not say where. The app logs
the reason, on the user's computer only.

The same path encodes on an AMD chip. No Intel computer was at hand.

## Decision

1. **The trial says how far the encoder came**, as one of nine words:
   `not_listed`, `no_device`, `activate`, `device`, `settings`, `types`,
   `frames`, `rate_change`, `later`. The driver's own message stays in the log.
2. **The report carries that word** in `video.card_refused` when the processor
   encodes; null otherwise, and when no card was tried.
3. **Low latency is a hint, no longer a need.** Windows lists the setting as
   optional for a card's encoder, and Open Record refused one without it. No
   B-frames are then asked for by name, also as a hint, as an encoder without the
   low latency mode may add its own.

## Consequences

- The next version either uses Quick Sync on those computers or says where it
  stops. This is not known to be the cause, and nothing was tried on Intel.
- The packets are still checked by the trial: an encoder that holds pictures back
  too long, or cannot change its bitrate, is passed over as before.

## Options considered

- **Drop the change of bitrate from the trial:** a stream needs it. Nothing says
  that Intel's fails there.
- **Intel's own library (oneVPL):** a new dependency, before knowing what fails.
- **Send the driver's message:** free text, which a report never holds.
