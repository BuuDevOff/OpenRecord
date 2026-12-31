# Official plugins, native features and the way from OBS

What is asked, what exists, what is done. A box is ticked when its tests pass, not
when its code is written. Audit of 2026-12-31, on `782efa1b`: the tests of the whole
workspace were run on Windows (10,163 passed; one test of Matroska files fails on
this computer, on `main` too, and passes on the hosted runners), the lints as for
Windows and for Linux, and on Linux in a container the tests of six crates (domain,
application, audio, gpu, compositor, plugins: 133 programs passed), where the tests
that need a graphics driver skip themselves. Nothing below was seen on screen by a person, and nothing was
built for macOS in this audit.

Rules: one repository and one folder for each plugin; the public SDK only; host API
0.1.x, so that every plugin of today goes on working; no number that was not
measured; nothing copied from a plugin of OBS.

## Matrix

| Asked | Today | What is missing |
|---|---|---|
| Source Instances | Placed again from the Add menus, an opacity each, told apart on both canvases (ADR-0458); the settings of a plugin's filter for each item (ADR-0467) | A person's look |
| Motion Engine | Cut, fade, wipe, stinger, and Motion, which moves the sources two scenes share; a transition for a pair of scenes; keys on an item (ADR-0463) | A person's look |
| Persistent Layers | A nested scene placed everywhere | The layers, their transitions, canvases and outputs (branch `w-layers`, not merged) |
| Independent recording | PC, Mobile or both | One source, scene, group or window, each with its settings (branch `w-source-rec`, not merged) |
| Advanced Automation | Rules with conditions and steps, the programs of the computer watched, runs and variables, an editor (ADR-0466) | A person's look; the program watch on Linux and macOS not tried |
| Effects on the card | WGSL of a plugin run on the card, on the items of a scene, in every view (ADR-0455, ADR-0467) | A person's look; macOS |
| Settings of plugins | Number, color, text, file, sound, choice, switch, picture, condition, preset, for sources and for effects (ADR-0450, ADR-0468) | For the audio effects of plugins |
| Import from OBS | Scenes, layout, 4 filters, part of the profile, report in five states (ADR-0457) | Plugins, shortcuts, transitions |

## 1. SDK (host API 0.1.4)

- [x] A plugin's WGSL checked, bounded, translated and run on Direct3D 11
- [x] A small crate for plugins (`openrecord-plugin-kit`, ADR-0456), without the host nor Wasmtime
- [x] Capability `gpu-filter`: a package that holds an effect and no program, its
      permission, its controls in the inspector, a chain of passes (ADR-0455)
- [x] Room around the picture (`grow`), a picture of the user's, the last result
      (`remembers`), actions, a shader file of the user's read again when it changes
- [x] `hides`: a source whose effect cannot be drawn is shown in no view
- [x] An effect too slow is turned off and said so, and can be tried again
- [ ] Effects on Linux and macOS: the engine is written on `wgpu` and its tests run
      on the hosted Linux and macOS runners only; not run in this audit
- [x] Settings: number, color, text, file, sound, condition, preset, per source and
      per item for an effect; scene file version 22, older files read
- [x] `read-scenes` and `hotkeys`: the scenes told, actions offered, pressed and
      withdrawn when the process ends (ADR-0462)
- [x] `audio-analysis`: a plugin listens to a sound of the mixer and gets bands,
      never samples, never from the thread of the mixer (ADR-0459)
- [x] `media-session`: what the computer plays, told while a plugin that asked runs
      (ADR-0460), with a stand-in for the system in the tests
- [ ] `media-session` against a real player on Windows, Linux and macOS
- [x] `input-events`: keys, mouse and gamepads told while the plugin is shown, a
      sign and a shortcut to hide them, nothing told of a password field (ADR-0461)
- [ ] `input-events` with real keys, by a person
- [x] The same messages in the Go kit and for scripts
- [x] `or plugin new`, `check` and `pack` for an effect; a WGSL template
- [ ] Documentation and a working example for each capability: `docs/guide/plugin-sdk.md`
      describes them; an example plugin exists for scenes, actions and what plays only

## 2. Native features

- [ ] Source Instances (ADR-0458)
  - [x] A source of the collection placed again, on one canvas or both
  - [x] An opacity for each item, on both canvases, one undo step per drag
  - [x] Which item of one canvas stands for which of the other, with several
        instances; scene file version 21, older files read
  - [x] In how many places a source is used; removing one keeps the others
  - [x] One capture for all the instances of a source, on PC and Mobile; a still
        scene of instances composed once
  - [x] Settings of a plugin's effect for each item (ADR-0467)
  - [ ] Seen on screen by a person
- [ ] Motion Engine (ADR-0463)
  - [x] Motion: sources matched between two scenes, curves, a delay; interrupted or
        turned back without a jump; a fade that ends one leaves from what is shown
  - [x] A transition of its own for a pair of scenes, in one direction
  - [x] Keys of position, rotation, size and opacity on an item, played when its
        scene starts or on demand; a hidden one keeps no picture moving
  - [x] Its refusals said in French
  - [ ] Seen on screen by a person
- [ ] Persistent Layers (not in this branch)
- [ ] Independent Source Recording (not in this branch)
- [ ] Advanced Automation (ADR-0466)
  - [x] Rules, conditions and steps; kept, in the settings archive too, and in files
        to share
  - [x] What they act on: scenes, items, sounds, the recording, clips
  - [ ] The program in front and the programs that run: written for Windows, with
        no automated test of its own
  - [x] The page: an editor, the runs, the variables
  - [ ] The thread of the rules ends when the last rule is turned off (it stays,
        asleep, until the app closes)
  - [ ] Seen on screen by a person

## 3. Plugins

Each: own repository, tests, icon, English and French, README, package, listing.

The fifteen exist as local repositories beside this one, each made by its own
session. None is published, and this audit ran none of their tests: the column says
what each needs from the app, which is in this branch unless said.

| Plugin | Needs | In this branch |
|---|---|---|
| OR Network | NDI SDK (see Blocked) or our own transport | no |
| OR Background AI | a model whose license allows it (see Blocked) | no |
| OR Mascot | `input-events` | yes |
| OR Input Overlay | `input-events` | yes |
| OR Blur | `gpu-filter`, settings, `hides` | yes |
| OR Mobile Camera | network, pairing | no |
| OR Advanced Masks | `gpu-filter`, settings, a picture | yes |
| OR Spectrum | `audio-analysis` | yes |
| OR Glow | `gpu-filter`, room around the picture | yes |
| OR Now Playing | `media-session` | yes |
| OR Perspective | `gpu-filter`, room around the picture | yes |
| OR Countdown | time of the host, `hotkeys` | yes |
| OR Shader | `gpu-filter`, a shader file of the user's | yes |
| OR Freeze | `gpu-filter` that keeps a picture, actions | yes |
| OR Gradient | `gpu-filter` on a color source | yes |

## 4. The way from OBS

- [x] Unknown sources and filters keep their identifier
- [x] Table of identifiers and what stands for them here (from public logs; no
      identifier found for freeze, gradient, countdown, now-playing and mascot)
- [x] Report: compatible, converted, partly, plugin needed, not supported
- [ ] Shortcuts, transitions and settings of filters
- [x] Offer the plugins that are missing, once the registry has them; never
      install one silently

## Blocked, or waiting for the owner

- **NDI**: the SDK of its maker is proprietary, with its own terms to accept.
- **Background AI**: a model to download, its license to approve.
- **Repositories on GitHub**: 15 public repositories to create.
- **Persistent Layers, Independent Source Recording**: on their branches, to merge.
- **macOS**: nothing of this branch was built or run there.
- **Input Overlay, Mascot**: to be tried with real keys by a person.
- **Mobile Camera**: to be tried with a real telephone.
