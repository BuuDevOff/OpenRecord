# ADR-0375: Telemetry always on before stable, on by default after

- **Status:** Superseded by [ADR-0377](0377-telemetry-only-after-a-yes.md)
  before any release followed it
- **Date:** 2026-12-27
- **Authors:** BuuDevOff
- **Related:** ADR-0219, ADR-0367, ADR-0368, ADR-0369 (what is sent and how),
  ADR-0373 (the first steps).
- **Code:** `crates/application/src/ports/telemetry_consent.rs`
  (`TelemetryRule`), `crates/telemetry/src/state_files.rs`,
  `crates/telemetry/src/recent_log.rs` (`to_send`),
  `apps/desktop/src/lifecycle.rs`, `crates/ui/src/views/welcome.rs`,
  `crates/ui/src/views/settings/telemetry_consent.rs`.
- **Supersedes / superseded by:** the "off by default" of ADR-0219, ADR-0367,
  ADR-0368 and ADR-0369, and "an old yes does not count" of ADR-0367. What is
  sent, where and for how long stands.

## Context

The owner asked for telemetry to be mandatory in alpha and beta versions, and
on by default in stable ones with a way to turn it off.

## Decision

1. **The version decides.** `-alpha` and `-beta` always send. Any other
   version sends unless the user turned that one off. It holds for the crash
   and error reports, the performance statistics and the usage statistics.
2. **A no is kept.** An alpha or a beta neither asks nor changes the answer on
   the disk: a no given to another version holds again in the next stable one.
   An answer that cannot be read counts as a no in a stable version.
3. **Told first.** The first page of the first steps says what is sent, with a
   link to the list. Nothing is measured or sent by a run that began before
   the first steps were closed, unless the user turns it on themselves.
4. **No switch that does not move.** In an alpha or a beta, Settings > Privacy
   says "Always on" where the switches would be.
5. **A report holds only words the program chose.** The redaction cannot tell
   a name the user typed inside the text of an error (ADR-0367). That was
   bearable for a report the user asked to send. Now the lines of the log are
   cut to their fixed words, numbers and a few listed fields before they
   leave. The log on the computer is unchanged.
6. **The setup opens on its terms.** Before any choice, it shows the terms of
   that version: a test phase or not, provided as is, what the person answers
   for, and the telemetry. In an alpha or a beta, taking part includes sending
   it; who does not agree is told to wait for a stable version. "Accept and
   continue" goes on, and nothing is installed before it. An automatic update
   and a silent installation do not show them: the first steps of the app
   still say what is sent.
7. **A build made from the source in debug mode sends nothing by itself.**

## Consequences

- The first run on a computer is never measured.
- Error reports say less: the cause given by the system is often in the text
  that is cut. Codes and kinds stay.
- Someone who wants no telemetry cannot use an alpha or a beta. The network
  can still be blocked: nothing else depends on the server.
- **The legal basis is not settled.** In the European Union, reading and
  sending such data without consent, when the service does not need it, may
  not be allowed (ePrivacy directive, article 5(3); in France, article 82 of
  the Data Protection Act). The owner decides, with legal advice.
  The terms describe the telemetry as part of a test the person joins. Whether
  accepting terms as a whole is a valid consent is for a lawyer to say. Their
  wording is a draft until the owner approves it.

## Alternatives considered

- **Ask at the first start:** what ADR-0367 did in Settings; the owner chose
  otherwise.
- **Show the switches greyed out:** they would look broken.
- **Ask again after an earlier no:** the no was clear.
