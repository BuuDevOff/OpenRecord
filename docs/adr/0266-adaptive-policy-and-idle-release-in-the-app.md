# ADR-0266: The adaptive resource policy and idle release in the app

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 13, "Implement bounded pools, texture
  reuse, zero-copy where supported, idle resource release and adaptive
  preview quality" and "Implement opt-in adaptive resource policy; never
  silently degrade recording quality without configured policy";
  ADR-0220 (the policy's decisions), ADR-0034 (the preview stops while
  its canvas cannot be seen), ADR-0095 (preview quality), ADR-0194
  (studio mode's Program view), ADR-0206 (in-app notifications).
- **Code:** `crates/application/src/services/adaptive_policy/session.rs`,
  `apps/desktop/src/adaptive.rs`, `crates/ui/src/adaptive.rs`,
  `crates/ui/src/views/settings/adaptive.rs`,
  `crates/ui/src/views/production/studio/program_view.rs`.

## Context

ADR-0220 decided what the adaptive policy does and tested it with fake
monitors, but left it unwired: nothing sampled the load in the app, the
preview's cap had no producer, no step reached the user, and Settings
had no switch. The preview stage also read the user's quality alone, so
the cap would not have reached it. Separately, the stage stopped its
preview while its canvas could not be seen (ADR-0034), but the studio's
Program view only stopped when the window was hidden or the tab left the
screen: covered, on a display turned off or in a locked session, it went
on drawing and kept the captures only it read open.

## Decision

**One service for the session.** `AdaptiveService` owns the policy in
the running app. It reads the saved settings once, at construction,
without sampling anything. `read_once` takes one reading of the load
from `AdaptiveSources`: a resource monitor made by a factory, the
outputs' meters, the media meters, the destinations' statuses (only
while a stream runs) and `RunningOutputs`, which says what runs and
counts the frames lost. The frames lost are the pipeline meters' count,
else the running outputs', else the media figures' capture, canvas and
encoder drops once those measured anything. `start` takes a reading
every `READING_PERIOD` (one second) on a thread of its own until the
returned `AdaptiveLoop` is dropped.

**Nothing while off.** While the policy is off with nothing lowered, a
reading returns at once: no monitor is made or sampled, no preview,
output or destination is asked anything. The monitor is made at the
first reading that needs it and dropped when the user turns the policy
off. Starting the app therefore probes no GPU and opens no device for
the policy; a session that never turns it on never samples the system
for it.

**A board between the policy and the window.** The service applies the
steps through the program pipeline's stream rate control
(`ProgramOutputs`, ADR-0220) and an `AdaptiveBoard`, which keeps the
preview level in an atomic and the steps not yet told in a bounded
queue. The window reads the board every 500 ms on the UI thread: the
level becomes the cap of the preview quality (`PreviewQuality::cap`),
and each step becomes an in-app notification in the window's language,
a warning when it lowers a recording, which only happens with the
user's leave. The preview stage now draws at `PreviewQuality::drawn`,
like the Program view, so the cap reaches both; the user's choice never
changes.

**Settings.** Settings > Advanced gains an Adaptive resources section:
the switch (off by default), the leave to lower a recording that shares
the stream's encoder (off by default) and the lowest stream bitrate,
one of 25, 50, 75 and 100 %. A change shows at once and is put in force
and saved on the background executor, since putting it in force may
wait for the encoder to switch its rate. A change the store could not
keep still applies until the app closes, and the section says why.

**What runs.** The desktop's `RunningOutputs` reads the stage's and the
Program view's previews (`PreviewStatus::Running`), and the program
pipeline's `is_streaming`, `is_recording` and `stream_health`. A
recording on its own rav1e pipeline does not share the stream's encoder
and is not the policy's concern.

**Idle release in studio mode.** The Program view watches its well with
the exposure tracker as the stage does. While the well is covered,
minimised, hidden, cloaked, on a display turned off or in a locked
session, its preview stops, which closes the captures only it read
through the shared capture port (ADR-0194); it starts again once the
well can be seen. Recordings, streams and the program output are not
touched.

## Consequences

- Composition tests over in-memory services, fake previews, a fake
  monitor and a program pipeline that launches nothing show that the
  policy is wired off, that its thread makes, samples and asks nothing
  while it is off, that turned on it caps only a preview that is drawn
  and lowers no stream when none runs, and that turning it off draws
  the preview as chosen again. Application tests show the same over
  fake outputs, and that without leave a recording on the stream is
  never lowered. UI tests show the board reaching the cap and the
  notifications once each, the Settings section saving each control,
  and the Program view stopping for each hidden answer.
- The policy's thread runs for the whole session, idle while the policy
  is off; its readings while on take the outputs' lock briefly, and a
  rate switch may hold a reading for a few seconds.
- Not verified on a loaded machine or with a real encoder: whether the
  steps relieve a real load, and whether the readings of a real monitor
  and real meters cross the policy's limits as the fakes do, are not
  measured. The display-off and locked-session answers come from the
  exposure tracker, checked on a real desktop since (ADR-0034); that the
  Program view stops for them is tested with a fake one.
