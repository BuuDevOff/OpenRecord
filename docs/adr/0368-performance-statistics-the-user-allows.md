# ADR-0368: Performance statistics the user allows

- **Status:** Proposed
- **Date:** 2026-12-27
- **Authors:** BuuDevOff
- **Related:** `TASK.md` sections 11 and 13; ADR-0219 (the consent),
  ADR-0367 (crash and error reports), ADR-0036 (the HTTPS client).
- **Code:** `apps/desktop/src/performance.rs`,
  `apps/desktop/src/performance/readings.rs`,
  `crates/application/src/ports/performance_reports.rs`,
  `crates/updates/src/performance_reports.rs`,
  `crates/platform/src/processor.rs`.
- **Supersedes / superseded by:** none. ADR-0367 left usage counts for words
  of their own on the Privacy page; these are the words for this part.

## Context

Open Record is measured on the owner's computer only. Which processor,
graphics card, driver and encoder it runs well on is not known. The owner
asked for the details that make benchmarks across computers possible:
graphics card, processor, memory, encoder, load.

## Decision

1. **A consent of its own, off by default.** Settings > Privacy has "Send
   performance statistics", kept in `performance-consent.txt`. The yes given
   to the crash and error reports says nothing about it, and the reverse.
2. **Measured only while allowed.** One thread sleeps until the switch is
   on. It then looks every five seconds whether something is recorded or
   streamed, and reads the figures only if so. Turning the switch off drops
   what was being measured.
3. **One summary for each session, when it ends.** A session is a recording
   or a stream, or the part of it that kept the same encoder, size and rate.
   It must last 30 seconds and have three samples. Past 12 hours it is told
   in several summaries. Pauses and the sleep of the computer do not count.
4. **What a summary holds:**
   - the version of Open Record; Windows 10, 11 or other;
   - the processor's name and threads, the memory, the name, memory and
     driver version of the first graphics card, and how many cards there are;
   - the encoder, codec, size, frame rate and the bitrate asked for, how
     many videos were encoded at once, whether it was recorded or streamed,
     and to how many destinations;
   - the duration, the number of samples, and the average, 95th percentile
     and peak of the processor, memory, graphics card, video memory and
     upload figures;
   - the percentiles of the time taken to compose, to capture and to encode;
   - the frames encoded and lost, by stage, and the gaps in the sound.

   What was not measured is left out, never estimated.
5. **What it does not hold:** a title, a name, a path, a scene, a platform, an
   address, or an identifier of the user, the computer or the run. The names
   of the parts keep only the characters such names are made of.
6. **Harder to recognise.** A rare processor and graphics card together could
   tell that two summaries come from one computer. Memory is therefore
   rounded to whole gibibytes, and the server keeps the day, not the hour,
   under a random number. This makes it harder, not impossible.
7. **Where:** `https://api.openrecord.studio/telemetry`, HTTPS only, no
   redirect followed, no cookie. The server refuses what is out of bounds
   and keeps the rest 25 months, without the address it came from.
8. **Never in a development build**, and never at the exit: a session still
   running when Open Record closes is not sent, and a summary the server did
   not receive is not sent again.

## Consequences

- Medians by graphics card, processor, encoder, picture size and version
  become possible, over the people who agreed only.
- The figures are of real use, with games and other programs running. They do
  not replace a controlled benchmark.
- With several graphics cards, the first one may not be the one that encoded.
  Their number is sent so that such sessions can be told apart.
- A user who closes Open Record without stopping first is never counted.
- On Linux and macOS the graphics card is not named yet.
- Anyone can send made-up figures to the server. It limits their number and
  their bounds, not their truth.
- The server sees the network address of the connection, as any server does.

## Alternatives considered

- **Widen the consent of ADR-0367:** people said yes to something else.
- **Send every sample:** more detail, much more data, and a use of the
  computer that can be followed minute by minute.
- **A random identifier for each installation:** would tell one computer from
  many, but would also follow it from session to session.
- **Send at the exit:** the exit would wait for the network.
