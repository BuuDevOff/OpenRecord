# Official plugins, native features and the way from OBS

What is asked, what exists, what is done. A box is ticked when its tests pass, not
when its code is written. Audit of 2026-12-31, on `bd039b0d`.

Rules: one repository and one folder for each plugin; the public SDK only; host API
0.1.x, so that every plugin of today goes on working; no number that was not
measured; nothing copied from a plugin of OBS.

## Matrix

| Asked | Today | What is missing |
|---|---|---|
| Source Instances | Placed again from the Add menus, an opacity each, told apart on both canvases (ADR-0458) | Settings of a plugin per item, animations of an item (Motion Engine) |
| Motion Engine | Cut, fade, wipe, stinger; one for each canvas | Matching of sources, curves, keyframes, a transition for a pair of scenes, change of mind without a jump |
| Persistent Layers | A nested scene placed everywhere | The layers, their transitions, canvases and outputs |
| Independent recording | PC, Mobile or both | One source, scene, group or window, each with its settings |
| Advanced Automation | Nothing; most actions can be called | Rules, watch of programs and windows, history, editor |
| Effects on the card | Filters over a pipe, sources in memory only | See ADR-0455 |
| Settings of plugins | Choice, switch, picture, for sources only | Number, color, text, condition, preset, for filters and sound |
| Import from OBS | Scenes, layout, 4 filters, part of the profile, report in five states (ADR-0457) | Plugins, shortcuts, transitions |

## 1. SDK (host API 0.1.4)

- [x] A plugin's WGSL checked, bounded, translated and run on Direct3D 11
- [x] A small crate for plugins (`openrecord-plugin-kit`, ADR-0456), without the host nor Wasmtime
- [ ] Capability `gpu-filter`: package, permission, inspector, chain of passes
- [ ] Time on the card watched; an effect too slow is turned off
- [ ] Effects on Linux and macOS
- [ ] Settings: number, color, text, condition, preset, per filter and per source
- [ ] `scene-events` and `hotkeys`
- [ ] `audio-analysis` (tap of one input, bands, never on the thread of the mixer)
- [ ] `media-session` (Windows, Linux; macOS as far as its interfaces allow)
- [ ] `input-events`, with a sign on screen, off in password fields
- [ ] Documentation and a working example for each

## 2. Native features

- [ ] Source Instances (ADR-0458)
  - [x] A source of the collection placed again, on one canvas or both
  - [x] An opacity for each item, on both canvases, one undo step per drag
  - [x] Which item of one canvas stands for which of the other, with several
        instances; scene file version 21, older files read
  - [x] In how many places a source is used; removing one keeps the others
  - [x] One capture for all the instances of a source, on PC and Mobile; a still
        scene of instances composed once
  - [ ] Settings of a plugin for each item
  - [ ] Seen on screen by a person
- [ ] Motion Engine
- [ ] Persistent Layers
- [ ] Independent Source Recording
- [ ] Advanced Automation

## 3. Plugins

Each: own repository, tests, icon, English and French, README, package, listing.

| Plugin | Needs | Done |
|---|---|---|
| OR Network | NDI SDK (see Blocked) or our own transport | |
| OR Background AI | a model whose license allows it (see Blocked) | |
| OR Mascot | `input-events` | |
| OR Input Overlay | `input-events` | |
| OR Blur | `gpu-filter`, settings | |
| OR Mobile Camera | network, pairing | |
| OR Advanced Masks | `gpu-filter`, settings | |
| OR Spectrum | `audio-analysis` | |
| OR Glow | `gpu-filter`, room around the picture | |
| OR Now Playing | `media-session` | |
| OR Perspective | `gpu-filter` | |
| OR Countdown | time of the host, `hotkeys` | |
| OR Shader | `gpu-filter`, text of the user | |
| OR Freeze | `gpu-filter` that keeps a picture, `hotkeys` | |
| OR Gradient | `gpu-filter` as a source, or a picture | |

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
- **Input Overlay, Mascot**: to be tried with real keys by a person.
- **Mobile Camera**: to be tried with a real telephone.
