# ADR-0417: Only errors are reported, never warnings

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** ADR-0367 (what a report holds), ADR-0377 (only after a yes),
  ADR-0027 (the recordings folder is never replaced by another).
- **Code:** `crates/telemetry/src/recent_log.rs`,
  `apps/desktop/src/reports.rs`.
- **Supersedes:** in ADR-0367, which lines of the log are sent: warnings no
  longer are.

## Context

Each `WARN` and `ERROR` line of the app's crates left as an error report. The
app warns of about six hundred things, and most are the world's and not its
own: a disk almost full, a folder that is not there, a device unplugged, a
network gone, a window minimised. The reports of 0.8.3-alpha.3 were mostly
those, one cause made up to three, and the real faults were lost among them.

## Decision

- A report is made of an `ERROR` line, and of nothing below it.
- `ERROR` means that Open Record failed at something the user counts on, and
  that its code may be at fault: a thread that panicked, a recording that ended
  on its own, a file that did not close, an encoder that did not start.
- `WARN` is for what the app expects and handles, and for the cause of a
  failure said once, higher up. It stays in the log, and the last lines of the
  log come with a report.
- Where the same line has both kinds of cause, its level follows the cause: a
  window closed, a permission not given, a card without the encoder or a disk
  that refused is a `WARN` (`RecordingError::is_expected`).
- One failure is one `ERROR`, logged where it is known that something was lost.
- `ERROR` lines name their cause with a word the code chose (`reason`, `kind`,
  `stage`, `problem`), since a report keeps nothing else of an error's text.

## Consequences

- A fault logged as a warning by mistake is not reported. The log the user can
  open still has it.
- Versions up to 0.8.3-alpha.3 go on sending their warnings.

## Alternatives considered

- **A list of messages not to send:** six hundred to sort, and each new warning
  would be sent until someone listed it.
- **Sorting on the server alone:** what is not needed would still leave the
  user's computer.

## Verification

Tests of `recent_log.rs` and `reports_tests.rs`: a warning makes no report, an
error makes one, once.
