# ADR-0377: Telemetry only after a yes

- **Status:** Proposed
- **Date:** 2026-12-27
- **Authors:** BuuDevOff
- **Related:** ADR-0367, ADR-0368, ADR-0369 (what is sent and how), ADR-0371
  (the installer), ADR-0373 (the first steps).
- **Code:** `crates/application/src/ports/telemetry_consent.rs`,
  `crates/telemetry/src/state_files.rs`, `apps/desktop/src/lifecycle.rs`,
  `crates/ui/src/views/welcome.rs`,
  `crates/ui/src/views/settings/telemetry_consent.rs`,
  `crates/ui/src/views/setup.rs`.
- **Supersedes / superseded by:** supersedes ADR-0375, which no released
  version followed. What is sent, where and for how long stands.

## Context

ADR-0375 made telemetry always on in alpha and beta versions and on by default
in stable ones, and left its legal basis open. The owner then chose to ask, in
every version: the first screen asks, with a yes and a no as visible as each
other.

## Decision

1. **Nothing is measured or sent before a yes**, in every version, stable or
   not. No answer, a no and an answer that cannot be read are the same.
2. **One question, before the first steps.** It says what each of the three
   holds, what is never sent, how long the rest is kept and where to change the
   answer. The answer is kept for the three: crash and error reports,
   performance statistics, usage statistics.
3. **Yes and No are the same button**: same glass, same size, side by side.
   Neither has the focus. Enter, Escape and Skip do not answer and do not pass
   the question.
4. **It is asked until it is answered, then never again.** Closing the window
   without an answer sends nothing, and the next start asks. Who already saw
   the first steps gets the question alone. It also comes where only some of the
   three were answered, as in a version that asked about one. A safe start does
   not ask.
5. **The answer holds at once.** After a yes, only what happens from then on is
   sent. A no deletes what waited.
6. **Settings > Privacy keeps a switch for each of the three**, in every
   version.
7. **The setup's terms say that the app will ask.** Accepting them is not a
   yes.
8. **Kept from ADR-0375:** a report holds only words the program chose, and a
   build made from the source in debug mode sends nothing.

## Consequences

- Fewer reports and statistics, from people who chose to send them: the
  figures do not stand for everyone.
- The wording is a draft until the owner approves it, and it is not legal
  advice.

## Alternatives considered

- **Three questions at the start:** longer to read. The three switches are in
  Settings, and the question says so.
- **A yes already chosen, or a brighter Yes:** not a free answer.
- **Asking in the setup:** an update and the portable copies do not show it.

## Verification

- Headless tests: only the two buttons answer, both look alike, the question
  fits the smallest window in English and French, it comes alone where the
  steps were seen, and it does not come back.
- Tests of the stores: no file, an older yes and an unknown word are off;
  nothing is allowed over two starts without an answer.
- The `pictures` workflow photographs the question in both languages.
