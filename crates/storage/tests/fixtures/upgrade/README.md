# Settings files of every format version

`crates/storage/tests/upgrade.rs` opens each file here with today's code
and checks that it loads, reads as more than the defaults, and is written
back in today's version without losing a value (ADR-0216).

These files are never edited. When a format's version goes up, add the
file of the version that is now older (the test's guard asks for it), made
the way the table below says, and leave the others as they are.

## How the files were made

Each file was written by the code of its own version: the tree of the
commit that introduced the version was taken with `git archive` (never a
checkout; where the encoder changed again before the next version, the
tree of the last commit before it too), a test was added to that tree's own test module for the run,
and the tree's `cargo test --offline -p openrecord-storage` wrote the file
with that version's encoder. Nothing of today's code took part.

- **scenes**: the encoder of the commit, given the `rich_document()` of
  that commit's `scenes::fixture`, which holds every kind of source,
  filter and item of its time.
- **audio-routing**, **audio-routing-preset**, **effect-preset**: the
  encoders of the commit (`encode`, `encode_preset`,
  `encode_effect_preset`), given the `state()` of that commit's schema
  tests, and its first routing preset and first effect preset.
- **preferences**, **destinations**, **workspace**: the commit's `decode`
  then `encode`, given the example of the module's documentation of that
  commit with the defaults changed to other values (the theme, the
  opacity, the update check, the opaque canvases, the pointer light, a
  second destination), so that a value read is told from a default.

| Folder | File | Version | Written by commit |
| --- | --- | --- | --- |
| preferences | `v1.json` | 1 | `7b18c348` |
| preferences | `v2.json` | 2 | `b279d6d2` |
| preferences | `v3-recordings-folder.json` | 3 | `8cc90da5` |
| preferences | `v3-virtual-camera.json` | 3 | `dfc288e6` |
| preferences | `v3-update-check.json` | 3 | `2d3cc85b` |
| preferences | `v3-pointer-light.json` | 3 | `310500f2` |
| preferences | `v4.json`, `v5.json`, `v6.json` | 4 to 6 | `80eb4c7d`, `f4d83f8c`, `98a88fe6` (merges, see below) |
| preferences | `v7.json` to `v16.json` | 7 to 16 | `d94aac4d`, `f8466268`, `35833286`, `4437f1fa`, `6f7ac590`, `766b74d0`, `ce9fbc83`, `c5745639`, `de5946d5`, `d388854d` |
| preferences | `v18.json` | 18 | the code of `08f33f92`, unchanged until version 19: version 17's file with the documented `instant_delay` (not its defaults) added; decoding it and encoding it again with that code gives the same bytes |
| preferences | `v19.json` | 19 | the code of `8a23685c`, unchanged until version 20: version 18's file with `delay_folder` set to the recordings folder's `D:\Recordings`, so that it reads on every system; decoding it and encoding it again with that code gives the same bytes |
| preferences | `v20.json` | 20 | the code of `a263080c`, unchanged until version 21: version 19's file with the documented `language` (`"fr"`) and `recovery` (`scan_at_start` false) added; decoding it and encoding it again with that code gives the same bytes |
| preferences | `v21.json` | 21 | the code of `8a39d128`, unchanged until version 22: version 20's file opened and given the documented `background_hotkeys` (`["production::ToggleRecord"]`) through the port; decoding it and encoding it again with that code gives the same bytes |
| preferences | `v22.json` | 22 | the code of `289de47a`, unchanged until version 23: version 21's file opened and given `system_notifications` false through the port; decoding it and encoding it again with that code gives the same bytes |
| preferences | `v23.json` | 23 | the code of `7ce85e4c`, unchanged until version 24: version 22's file opened and given `output_video` (variable bitrate, 4500 and 9000 kbit/s, quality 23, keyframes every 4 s, 2 B-frames, no low latency, the high quality preset) through the port |
| preferences | `v24.json` | 24 | the code of `24dbb245`, unchanged until version 25: version 23's file opened and given `delay_plan` (one delay each, a minimum of 120 s, destination 3 at 30 s allowed below it) through the port |
| preferences | `v25.json` | 25 | the code of `24c7389b`, unchanged until version 26: version 24's file opened and given the shortcut `ctrl-alt-1` for its preset and `delay_policy` (Balanced, hybrid, 512 MiB, 8 GiB) through the port; saving it again with that code gives the same bytes |
| preferences | `v26.json` | 26 | version 25's file with `protected` false for destination 3, written into the text where the code of `09c1942f` writes it, unchanged until version 27 |
| preferences | `v27.json` | 27 | the code of `bfa6bc25`, unchanged until version 28: version 26's file opened and given `delay_effects` (scene 5 as the filler, one replay at most, 50 % slow motion) through the port |
| preferences | `v28.json` | 28 | the code of `dfe95180`, unchanged until version 29: version 27's file opened and given `delay_live` (input 2 kept live for destination 3, its warning answered) and `gradual` and `save_skipped` true through the port |
| preferences | `v29.json` | 29 | the code of `b75ed1df`, unchanged until version 30: version 28's file opened and given a reserve of 512 MiB and 30 days for working files through the port |
| preferences | `v30.json` | 30 | the code of `8121fc9f`, unchanged until version 31: version 29's file opened and given `processing` (a card of vendor 4318 and device 8707, 4 threads) through the port |
| preferences | `v32.json` | 32 | the code of `3b7c6267`, unchanged until version 33: version 31's file opened and given the AV1 recording codec through the port |
| preferences | `v33.json` | 33 | the code of `6fd451cb`, unchanged until version 34: version 32's file opened and clips switched on through the port |
| preferences | `v34.json` | 34 | the code of `a16965c5`, unchanged until version 35: version 33's file opened and other choices about clips saved through the port |
| preferences | `v35.json` | 35 | the code of `27c53097`, unchanged until version 36: version 34's file opened and its delay policy saved again through the port |
| preferences | `v36.json` | 36 | the code of `29091c93`, unchanged until version 37: version 35's file opened and given the usual recording codec, which that code keeps as `null`, through the port |
| preferences | `v37.json` | 37 | the code of `fdf22009`, unchanged until version 38: version 36's file opened and given the usual recording codec through the port |
| preferences | `v38.json` | 38 | the code of `d192d425`, the last commit of version 38 on the integration branch: version 37's file opened and given the shortcut `ctrl-alt-1` for the plugin action `org.example.timer:start` through the port |
| audio-routing, audio-routing-preset | `v1.json` to `v8.json` | 1 to 8 | `fc03908e`, `6f40e861`, `72b9968b`, `f5954d10`, `5732ddbc`, `90dba6fc`, `1e81efd1`, `c2517290` |
| audio-routing | `v3-effect-presets.json` | 3 | `eff423e9`, the last commit of version 3 |
| effect-preset | `v3.json` to `v8.json` | 3 to 8 | `eff423e9`, `f5954d10`, `5732ddbc`, `90dba6fc`, `1e81efd1`, `c2517290` |
| audio-routing, audio-routing-preset, effect-preset | `v9.json` | 9 | the code of `eee4e110`, unchanged until version 10: version 8's files, the first five recorded tracks of the document and of each preset given the five lossless codecs; decoding them and encoding them again with that code gives the same bytes |
| audio-routing, audio-routing-preset, effect-preset | `v10.json` | 10 | the code of `8496a0ac`, unchanged since `0c275a23` and until version 11: version 9's files, the document and the first preset given two sidechain inputs (one keys the Master bus, one nothing) and a conditional node of each condition; decoding them and encoding them again with that code gives the same bytes |
| audio-routing, audio-routing-preset, effect-preset | `v11.json` | 11 | the code of `3a3665c9`, unchanged since `3450d461` and until version 12: version 10's files, the last recorded track of the document and of each preset in Opus; decoding them and encoding them again with that code gives the same bytes |
| audio-routing, audio-routing-preset, effect-preset | `v12.json` | 12 | the code of `3035bb9d`, unchanged until version 13: version 11's files, the document, its first preset and the exported preset given a network input and a bus played on a device of its own; decoding them and encoding them again with that code gives the same bytes |
| audio-routing, audio-routing-preset, effect-preset | `v13.json` | 13 | version 12's files given `also` of `monitoring`, with one more device in the document and in the routing preset, written into the text where version 13 writes it |
| audio-routing, audio-routing-preset, effect-preset | `v14.json` | 14 | version 13's files, the first connection read before the fader in the document and in the routing preset read before the effects instead, written into the text as version 14 writes it |
| scenes | `v1.json` to `v10.json` | 1 to 10 | `7d9256fa`, `9ece05bf`, `bc2dd630`, `f63e74e1`, `c966fae6`, `c8529252`, `09a82610`, `49a03be8`, `99f8c0e9`, `1d8adeb1` (version 10 came with `4caefc2c`, whose tree did not build; the encoder is the same) |
| scenes | `v11.json` | 11 | the code of `8080fd56`, unchanged until version 12, given its `rich_document()` |
| scenes | `v12.json` | 12 | the code of `ac5e72cf`, unchanged until version 13, given its `rich_document()` |
| scenes | `v13.json` | 13 | the code of `80b2da44`, unchanged until version 14, given its `rich_document()` |
| scenes | `v14.json` | 14 | the code of `7cbff052`, unchanged until version 15, given its `rich_document()` |
| scenes | `v15.json` | 15 | the code of `049a9084`, unchanged until version 16, given its `rich_document()` |
| scenes | `v16.json` | 16 | the code of `b359141f`, unchanged until version 17, given its `rich_document()` |
| scenes | `v17.json` | 17 | the code of `f8a042dc`, the last before version 18, given its `rich_document()` |
| scenes | `v18.json` | 18 | the code of `fe54d66a`, the last before version 19, given its `rich_document()` |
| scenes | `v19.json` | 19 | the code of `50d7a577`, the last before version 20, given its `rich_document()` |
| scenes | `v20.json` | 20 | the code of `fe52d95d`, the last before version 21, given its `rich_document()` |
| scenes | `v21.json` | 21 | the code of `67ee9783`, whose encoder did not change before version 22, given its `rich_document()` |
| scenes | `v22.json` | 22 | version 21's file with its number, as it has no filter of a plugin; the code of `f6f63ca1`, the last before version 23, writes the same given its `rich_document()` |
| scenes | `v23.json` | 23 | the code of `50186b46`, the last before version 24, given its `rich_document()` |
| destinations | `v1.json` to `v3.json` | 1 to 3 | `cf5898ed`, `82d9abf6`, `bf676ad0` |
| destinations | `v4.json` | 4 | the code that introduced version 4 (ADR-0452): version 3's file, its second destination made a plugin; saving it again with that code gives the same bytes |
| workspace | `v1.json`, `v2.json` | 1, 2 | `53120744`, `a106ca0b` |
| settings-export | `v1-with-oldest-files.json` | 1 | assembled, see below |

Notes:

- **Preferences version 3** was written by four builds of parallel
  branches, each with one more field than version 2 (the recordings
  folder, the camera name, the update check, the pointer light). Merging
  the branches gave versions 4 to 6, written by the merge commits (for
  version 4 the fix that follows its merge, `80eb4c7d`: the merge itself
  does not build); their input was version 7's example without the
  fields those versions did not have yet. Every merge commit of the
  history was checked for a format version not listed here; there is
  none.
- **The recordings folder** in the preferences files is `D:\Recordings`,
  a Windows path. On other systems the test reads it as `/srv/Recordings`,
  since only an absolute path is a valid folder there.
- **Scenes version 20** is not released yet: it holds the settings of
  plugin sources (ADR-0450) and the filters of plugins (ADR-0451), both
  added before its first release. Neither is in `v19.json`, and a file of
  version 19 needs nothing for the second.
- **Destinations** are written in the lowest version that holds what they
  carry, so each file is written back in its own version.
- **Routing version 3** gained its saved effect presets, and their
  files, after the commit that introduced it; `v3.json` is without them
  and `v3-effect-presets.json`, written by the last commit of version 3,
  has them. Between the other versions of every format the encoder did
  not change (checked with `git log` over each version's commits), except
  for refactors that did not touch what is written.
- **The settings archive** (format version 1; version 2 only adds the
  files kept with another kind's, ADR-0159) holds the version 1 files of this folder, byte for byte, under their file names,
  as an export does. It was assembled from those files, not exported by a
  build, because every build that writes archives writes today's versions
  of the files it holds.
- The upload settings (`upload.json`), the OAuth provider file and the
  pending settings request have only ever had version 1; the tests next to
  their code read that version.
