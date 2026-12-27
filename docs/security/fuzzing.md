# Malformed input, randomized parser tests and secret scanning

`TASK.md` section 13 asks for fuzzing of parsers and IPC, malformed media
tests and secret scanning. This page says what the workspace checks, how,
what it found, and what it does not cover yet.

The parser tests are **seeded randomized tests**, not coverage-guided
fuzzing: no fuzzing engine (cargo-fuzz, libFuzzer, AFL) is installed or
used, and no property-testing crate is added. They run with `cargo test`,
on every platform, in CI and on a developer's machine, and every failure
can be repeated from the seed it prints.

## How the parser tests work

Three files under `tests/fuzz/` are included by each test with `#[path]`:

- `harness.rs`: a xorshift64* generator, the mutations, and the checks.
  `check` feeds a parser each valid seed input, the seed cut at every
  length (at most 512 lengths for longer seeds), then random mutations of
  the seeds: one to four of bit flips, random bytes, inserted, deleted,
  repeated and swapped bytes, cuts, filled runs, and integers written over
  the bytes, big- or little-endian and 1 to 8 bytes wide, mostly chosen
  among the values a length or count must be checked against (0, 1,
  `0x7F`, `0xFF`, `0xFFFF`, `0x7FFF_FFFF`, `0xFFFF_FFFF`, `u64::MAX` …).
  `check_with` takes a format's own mutation instead.
- `json.rs`: structural mutations of JSON documents, for stored files.
  Byte mutations of JSON mostly give text `serde_json` refuses at once;
  these keep the document valid JSON and change what the decoder after
  `serde_json` sees: a value of another type, negative, fractional, huge
  and zero numbers, strings up to 70 000 characters (control characters,
  `..`, `/`, right-to-left marks), keys removed or renamed, array elements
  removed, swapped or repeated up to 1000 times.
- `alloc.rs`: a counting global allocator for integration tests (the
  libraries forbid unsafe code). `bounded` runs one case and fails it when
  the thread held more than a cap at once.

Each check runs its cases on a worker thread:

- a **panic** fails the test with the check's name, the seed, the case
  number, the panic message and the input in hexadecimal (its first
  4096 bytes);
- a case that does not return within the time limit (60 s by default)
  fails as a **hang**, with its input;
- where `alloc::bounded` wraps the parse, holding more than the cap fails
  the case as **unbounded allocation**.

A passing run shows that none of the inputs it tried did any of these; it
does not show that no input can.

## What is covered

| Parser | Test (crate, target or filter) | Seeds | Asserted |
|---|---|---|---|
| Fragmented MP4 scanner `scan_fragmented_mp4` | `openrecord-muxing`, `--test fuzz_readers` | AV1 and H.264 with AAC, written by the muxer; a classic MP4 | no panic or hang; at most 16 × input + 1 MiB held |
| Fragmented MP4 remux planner `plan_defragment`, then `write_defragmented` | same | same | same; the copy reads only the input |
| Matroska scanners `scan_matroska`, `scan_matroska_reader` (1 MiB element cap) | same | AV1 and H.264 with AAC as Matroska | same |
| Matroska remux planner `plan_matroska_remux` | same | same | same |
| Stem export's reader `FileStemExporter::plan` | same | fragmented MP4, classic MP4, QuickTime and Matroska, written by the muxer | no panic or hang; at most 16 × input + 1 MiB held; a sample count the file cannot hold refused |
| Recovery journal reader `read_journal` | `openrecord-recovery`, `--test fuzz_recovery` | journals of real recordings, the version 1 and 2 fixtures | no panic or hang; at most 8 × input + 1 MiB; half the cases change one record's JSON and write its CRC-32 again |
| Recovery scan, repair (both extents) and validation | same | fragmented MP4, multitrack MP4 and Matroska recordings with their journals | no panic or hang; at most 64 MiB; the scan leaves the folder unchanged |
| Recovery dismissal markers | `openrecord-recovery`, `--lib fuzz` | markers this crate writes | no panic or hang; most cases write the CRC-32 again; what reads writes back the same |
| Preferences, scene collection, imported scene file, audio routing, routing presets, effect presets, destinations, workspace, upload settings, OAuth providers file, settings archive | `openrecord-storage`, `--test fuzz_stored_files` | every format version in `crates/storage/tests/fixtures/upgrade`, files today's code writes | opened through the app's adapter: loads, set aside or refused; what loads is saved again; no panic or hang; at most 64 MiB |
| Settings applied at the next start, `apply_pending` | `openrecord-storage`, `--test fuzz_pending_settings` | the requests `FsSettingsArchive::schedule` writes: an import of the export fixture, a reset of every kind; beside a destination list whole or cut | no panic or hang; nothing written outside the settings folder; a damaged or newer request changes no settings file; an applied one is removed; at most 64 MiB + 8 × the request |
| RTMP chunk stream read as the connection reads it (pieces, Set Chunk Size, Abort) | `openrecord-streaming`, `--lib fuzz` | a server's answers to a connect, written with the crate's chunk and AMF0 writers | no panic or hang (the reader's own caps: 64 chunk streams, 1 MiB per message) |
| RTMP server messages `message::parse`; AMF0 `Decoder` | same | the same messages; `_result`, `onStatus` | no panic or hang; 100 000 nested objects or arrays and lying array counts refused |
| Server URLs `Endpoint::parse` | same | RTMP and RTMPS URLs with ports, IPv6, paths and queries | no panic or hang |
| RTMP handshake and setup end to end, through `RtmpTransport::connect` against a hostile server on `127.0.0.1` | `openrecord-streaming`, `--test fuzz_rtmp_session` | a server's whole answer: S0, S1, S2, window size, peer bandwidth, the `connect` and `createStream` results, `NetStream.Publish.Start` | no panic or hang; connects or refuses; no error holds the stream key; a wrong version refused; a silent server ends in an error at the setup limit |
| WHIP: the HTTP answers of the server and the session address they name | `openrecord-streaming`, `--lib fuzz` | created, chunked, interim and empty answers | no panic or hang; the same answer whether bytes come at once or in pieces; bodies within the limit; never from HTTPS to plain HTTP |
| Addresses of SRT with their options, latencies | `openrecord-domain`, `--test fuzz_text_parsers` | `srt://` addresses with and without options | no panic or hang; a latency put into an address is read back from it |
| Twitch chat: the line reader, IRC lines with tags, chat events (`crates/streaming/src/chat/`) | `openrecord-streaming`, `--lib fuzz` (`chat::fuzz_tests`) | tagged `PRIVMSG`, `/me`, `CLEARMSG`, `CLEARCHAT`, `PING` and welcome lines; `emotes` tags drawn at random | no panic or hang; segments give the message text back, whole or cut at the limit; emote pictures only on Twitch's host; the same lines whether bytes come at once or in pieces; a line past 16 KiB dropped whole |
| The platform APIs' own JSON reader (`provider_metadata/json.rs`) | same | replies shaped as YouTube and Twitch send them | no panic or hang; 100 000 nested arrays refused; every string the writer escapes reads back as itself |
| H.264 and HEVC packet and record parsers (`nal`); AV1 packets and records (`av1`) | same | Annex B and length-prefixed access units, an `avcC`, AV1 temporal units and an `av1C` | no panic or hang; runs stay inside the input |
| Plugin package manifest `manifest::decode` | `openrecord-plugins`, `--test fuzz_plugin_input` | the two manifests of ADR-0064 | no panic or hang; at most 16 × the manifest limit |
| Plugin package in one file `archive::check` (ADR-0346) | `openrecord-plugins`, `--test fuzz_plugin_archive` | a signed package of two files; in half the cases a header changed and its checksum written again | no panic or hang; only the seed itself accepted; the same answer to look and to unpack; nothing left of a refusal and nothing written beside; at most 4 MiB |
| Plugin protocol frames, both directions (`read_frame`) | same | streams of every protocol 1 message | no panic or hang; at most 4 × the frame limit; a frame announcing 4 GiB refused from its header |
| WAV header `read_format` and `decode` | `openrecord-audio`, `--test fuzz_wav` | every sample type, plain and extensible, with a skipped chunk | no panic or hang; at most 1 MiB |
| AAC `AudioSpecificConfig` `asc::parse` | `openrecord-audio-codecs`, `--test fuzz_asc` | AAC-LC records, an explicit frequency, an escaped object type | no panic or hang |
| Image file loader (PNG, JPEG, BMP, GIF, WebP) | `openrecord-capture`, `--test fuzz_image_files` | a small picture in each format | no panic or hang; at most the limit the loader gives the decoder (4 bytes × 100 million pixels + 1 MiB) + 16 MiB |
| Stinger folders: `ImageSequenceLoader` and the compositor's `FolderStingerLoader` | `openrecord-capture`, `--test fuzz_stinger_frames` | a folder of three frames, the second one a small picture in each format; frame rates and cut points including zero and huge ones | no panic or hang; three frames of one size or a refusal naming no folder or file; every stinger moment answered; the image loader's limit + 16 MiB; 1201 frames refused before any decode |
| Video files, through Media Foundation's source reader and the system's decoders on the CPU (Windows) | `openrecord-capture`, `--test fuzz_video_files` | H.264 in fragmented MP4, AV1 with AAC in MP4 and Matroska | no panic or hang; every picture whole and of the size it says; no refusal names the file; the good file still plays in the same process afterwards |
| Packet store records (`openrecord-application`) | `openrecord-application`, `--lib packet_store::tests::fuzz` | the medium of a full, wrapped store of video, audio and gap records; in half the cases every CRC-32 written again over the damage | each read a record, `Corrupt` or `Overrun`, never a panic or hang; no payload longer than the medium; every record read moves the cursor; appends evict damaged records |
| Browser source pipes, both directions (`browser_source/protocol.rs`, ADR-0313) | `openrecord-platform`, `--test fuzz_browser_protocol` | every message a page's process and the app write | no panic or hang; a picture only of the size asked for; at most two message limits and 64 × the input held; an order read writes and reads back the same |
| Plugin registry index `RegistryIndex::verify` | `openrecord-plugins`, `--test fuzz_plugin_input` | an index with every field, each case signed again by the registry's key | no panic or hang; an index taken has not expired and shows no control character |
| YouTube chat items and their times | `openrecord-updates`, `--lib fuzz_the_items` | one item of each kind the adapter reads | no panic or hang; at most a message and its alert, no alert when none was asked for |
| Chat picture header, before a decoder runs | `openrecord-updates`, `--lib fuzz_the_header` | a PNG and a JPEG | no panic or hang; what passes has the sides within the cap |
| GitHub release list, `SHA256SUMS.txt` | `openrecord-updates`, `--lib fuzz_the` | answers shaped as GitHub and `sha256sum` write them | no panic or hang |
| OAuth callback query, token endpoint answers | `openrecord-updates`, `--lib fuzz_callback` and `fuzz_token` | callbacks with escapes, an error, a doubled code; token answers of several platforms | no panic or hang |
| OAuth loopback listener, real socket on `127.0.0.1` | `openrecord-updates`, `--lib fuzz_requests` | a browser's callback request | every request gets an `HTTP/1.1` answer; no panic, no time-out |
| Virtual camera frame ring, both sides | `openrecord-virtual-camera`, `--test fuzz_frame_ring` | a ring after a request and two frames | header and slot header words set to bounding values; no panic or hang |
| File name templates and rendered names, plugin identifiers and versions, `Version`, Instant Delay entries, language codes | `openrecord-domain`, `--test fuzz_text_parsers` | typical and edge values | no panic or hang; every rendered name has no character a file name cannot hold, no leading or trailing space or dot, at most 255 bytes |

## What the tests found

- **Fixed:** the fragmented MP4 remux planner pushed one sample for each
  sample a track run announced, before checking anything. A run without
  per-sample fields announces any count in eight bytes: a 3 KB file
  asking for 2^32 - 1 samples made it allocate gigabytes (1.6 GB held by
  the case found). The planner now refuses a run of more samples than
  the file has bytes before reading any (`610fec53`, regression test
  `a_track_run_of_more_samples_than_the_file_has_bytes_is_refused`). The
  same input was then given to the other readers of fragmented MP4: the
  scanner holds at most 16 times the file and 1 MiB, and the recovery
  scan, repair and validation at most 16 MiB
  (`a_track_run_announcing_2_32_samples_is_bounded_in_every_reader`,
  `a_track_run_announcing_2_32_samples_is_bounded_in_recovery`).
- **Not changed, for a decision:** the image file loader lets the decoder
  allocate up to its limit of 4 bytes for each of 100 million pixels
  (ADR-0028). A damaged file can claim a large picture with almost no
  data: a 127-byte PNG claiming 9000 × 9000 pixels made the loader hold
  324 MB before it refused the file. This is within the limit the loader
  sets, so the test's cap is that limit; lowering it (for example a
  minimum file size for the pixel count of formats with a known
  compression bound, such as PNG's deflate) is not done here.

## Running them longer

The default iteration counts keep `cargo test` short. Longer runs take
three environment variables:

| Variable | Default | Meaning |
|---|---|---|
| `OPENRECORD_FUZZ_ITERATIONS` | per check, 150 to 20 000 | random cases of every check in the run |
| `OPENRECORD_FUZZ_SEED` | a fixed seed | the run's seed, decimal or `0x` hexadecimal |
| `OPENRECORD_FUZZ_TIMEOUT_SECS` | 60 | the time limit of one case |

Name a test target or filter, as the table says: the capture,
compositor, GPU and desktop crates have tests that use a GPU and must not
run as a whole. For example, from the repository root in Git Bash:

```sh
# One long run of the stored files.
OPENRECORD_FUZZ_ITERATIONS=20000 cargo test -p openrecord-storage --test fuzz_stored_files

# Many seeds of the media readers.
for seed in $(seq 1 50); do
  OPENRECORD_FUZZ_SEED=$seed OPENRECORD_FUZZ_ITERATIONS=50000 \
    cargo test -q -p openrecord-muxing --test fuzz_readers || break
done

# The streaming parsers live in the library's unit tests.
OPENRECORD_FUZZ_ITERATIONS=300000 cargo test -p openrecord-streaming --lib fuzz
```

The iteration count applies to every check of the run, so a filter keeps
slow checks out of a long run: the recovery scan, the image loader and
the loopback listener write a file or open a socket for each case. Runs
made while this page was written, beyond the defaults: 30 000 cases per
check of the media readers (which found the bug above), 3 000 recovery
scans and 100 000 journals per check, 5 000 stored files per kind,
300 000 RTMP and packet cases per check, 100 000 plugin and update
cases per check, 1 500 loopback listener requests, 1 000 000 WAV files
and AAC records, 500 000 dismissal markers, 300 000 server URLs and
platform replies, 6 000 image files, 100 000 rings
and 500 000 text cases per check, with no failure. Added later (list A
of the release review): 5 000 hostile RTMP sessions, 100 000 chat cases
per check, 3 000 pending settings requests, 3 000 stinger folders and
20 000 damaged packet stores, with no failure. The hostile RTMP server,
the pending requests and the stinger folders also open a socket or
write files for each case.

To keep a failure, copy the input the test printed into a test of the
parser's crate, as literal bytes or built from a seed as
`a_track_run_of_more_samples_than_the_file_has_bytes_is_refused` does,
fix the parser, and commit both together.

## Not covered yet

- **SRT and WHIP** (ADR-0312): packets are parsed by the `srt-protocol`
  and `str0m` crates, which are not fuzzed here.
- **FLV**: the workspace only writes FLV tag bodies; it reads none.
- **RTMP after the setup**: the hostile server test ends at
  `NetStream.Publish.Start`; server messages while media is sent are
  only checked in-process (the chunk reader and `message::parse`).
- **RTMPS**: the hostile server speaks plain RTMP; the TLS layer is
  rustls's own.
- **Kick's answers**: JSON read by `serde_json`, of which the adapter
  takes one number and one identifier.
- **Codec configuration records given to the muxer** (`avcC`, `hvcC`,
  `av1C`): they come from this app's encoders, and only reach these tests
  inside recordings the muxer wrote.
- **The virtual camera's Linux path** (`v4l2_abi`, `loopback`, `worker`):
  not driven; the tests run on Windows.
- **Windows' own parsers and codecs** are only driven through the video
  file reader; a defect of theirs is Microsoft's to fix, and would show
  here as a crash of the test.
- **The packet store's ring file** (`openrecord-storage`
  `delay_ring`): the records are checked over a medium the test damages;
  the ring file's own bookkeeping is driven by its fault injection
  tests, not by random bytes.
- **Coverage**: no coverage is measured; nothing says how much of each
  parser the random cases reach.

## Secret scanning

`cargo run -p xtask -- check-secrets` reads every file Git tracks (binary
files and files over 8 MiB skipped) and fails when a line looks like:

- a PEM private key header;
- a Twitch stream key (`live_`, digits, `_`, 20 or more letters and
  digits) or a YouTube stream key (five groups of four lowercase letters
  and digits, mixing both, not inside a longer run such as a GUID);
- a Twitch OAuth token (`oauth:` and 30 lowercase letters and digits);
- a GitHub, Slack, Google API, AWS access or Stripe live key, in the
  prefix and length each documents;
- a JSON Web Token.

Each rule matches one format with the characters around it checked; there
is no entropy guess, so a hash or a GUID does not match. A finding gives
the file, the line and the rule, never the matched text. A test fixture
that must hold such a value is listed in `ALLOWED` in
`xtask/src/secrets.rs`, with the rule and the reason; an entry that no
longer matches anything fails the check, so the list cannot go stale. The
list is empty: the tree held no match when the check was added.

The same scan runs as the test `no_tracked_file_holds_a_secret` of the
`xtask` crate, so `cargo test --workspace` in CI fails on a committed
secret. A secret found this way must be revoked, not only removed: it is
still in the history.

## Dependency audit and licences

`cargo deny check` runs in CI (`.github/workflows/deny.yml`, `deny.toml`)
and checks RustSec advisories, licences, bans and sources. `cargo audit`
runs beside it over the whole `Cargo.lock` (ADR-0325). A vulnerability
accepted for a time has its reason in `deny.toml`.
