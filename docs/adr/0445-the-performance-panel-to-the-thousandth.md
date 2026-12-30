# ADR-0445: The Performance panel, to the thousandth

- **Status:** Proposed
- **Date:** 2026-12-30
- **Authors:** BuuDevOff
- **Related:** ADR-0050 (the encode loop's quantiles), ADR-0263 (the figures of
  the panel), ADR-0369 (the performance statistics).
- **Code:** `RecentLatencies` in
  `crates/application/src/services/encode_loop.rs`, `Histogram` in
  `crates/telemetry/src/metrics.rs`, `readout.rs` and `stats/` in
  `crates/ui/src/views/production/`.
- **Tests:** `the_last_durations_are_told_as_measured`,
  `the_panel_says_every_figure_to_the_thousandth`.

## Context

The panel rounded: 1 %, 153 MiB, 0.2 ms. The p50, p95 and p99 were also the bounds
of fixed buckets (4, 5, 6, 8 ms...). Three decimals on such a bound would be zeros
that nobody measured.

## Decision

1. The panel says percentages, memory, times and rates with three decimals, with
   the decimal mark of the language. The indicators of the transport bar, read at a
   glance, stay whole.
2. Each measured time is also kept to the microsecond in a ring of the last 512.
   The panel's p50, p95 and p99 are computed on that ring. It has a fixed size,
   takes no lock and allocates nothing.
3. The buckets, the counts, the mean and the maximum are unchanged. The performance
   statistics still send the buckets.

## Consequences

- p50, p95 and p99 speak of the last 512 pictures, about 8 seconds at 60 per
  second. A slow start no longer weighs on them for the whole session.
- The third decimal of a time is a microsecond, as measured. That of a percentage
  is the result of the calculation over the last interval; Windows does not count
  the processor time that finely.
- 2 KiB for each of the five measures, and as much in the encode loop.
- The figures change at almost every reading. They ask for a new drawing only
  while the panel is open.
