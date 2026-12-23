# ADR-0348: A stream's titles are sent once it runs, and the notice names the channel

- **Status:** Proposed
- **Date:** 2026-12-23
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 9; ADR-0190 (titles per destination,
  whose decision 4 this changes), ADR-0341 (why a title was not set),
  ADR-0247 (background notices), ADR-0072 (Go Live).
- **Code:** `crates/application/src/services/live/titles.rs`;
  `crates/application/src/services/destinations/metadata.rs`
  (`MetadataPublisher::publish_enabled`, `UnsetTitle`);
  `crates/ui/src/native/title_notice.rs`;
  `apps/desktop/src/stream_titles.rs` (`with_titles`).
- **Tests:** `crates/application/src/services/live/terms_tests.rs`;
  `apps/desktop/src/recording/program_record_tests/titles.rs`;
  `apps/desktop/src/stream_titles_tests.rs`.
- **Supersedes / superseded by:** changes decision 4 of ADR-0190.

## Context

ADR-0190 set the titles on the start path, before the pipeline opened, one
request after the other, and left moving them for the day a real exchange
was wired. It is wired now. A request may take 30 seconds and a platform
needs two or three, so one slow platform held the whole stream back. A
title was also changed for a start that then failed, and the notice did
not say which of several channels it was about.

## Decision

1. The titles are sent after the start succeeded, on a thread of their
   own (`openrecord-live-titles`), one channel after the other. Go Live
   returns without waiting. A start that fails sends none.
2. Before each channel the thread asks whether that stream is still on. A
   stop leaves the titles not sent yet alone and is not held up by a
   request under way.
3. The titles of a stream started meanwhile wait for the answer to that
   request, so that the older title never lands last.
4. The hook is called for each channel whose title was not set, as soon as
   it is known, with the channel, its platform and the reason. The
   window's notification names the channel. The system's notice keeps its
   fixed words, as it can show on the lock screen. Nothing is told once
   the stream ended, since what is said is that the stream goes on.

## Options considered

- **Send at the start, beside the pipeline.** The title would be there a
  little sooner, but it would be changed for a start that fails.
- **Wait until each channel is connected.** A channel whose key is refused
  would keep its former title, but every title would come later, after
  the platform has told the channel's followers. Rejected.
- **One request per channel at the same time.** Rejected for now: the
  sign-ins would be renewed side by side.

## Consequences

- For a moment a stream carries the title the platform had. A platform
  that tells the followers as soon as it receives the stream may do so
  with the former title.
- A slow platform still delays the titles of the channels after it.
- A channel whose own connection fails after the start gets its title all
  the same, as the user may connect it again.
- Closing the app while a request is under way does not wait for it.

## Compliance and license notes

No new dependency.
