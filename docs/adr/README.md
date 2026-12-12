# Architecture Decision Records

This directory contains the architectural decisions that shape Open Record.
Each ADR is numbered, dated and immutable once accepted. A later ADR can
supersede an earlier one; we never edit history.

## Index

| ID       | Title                                                 | Status   |
|----------|-------------------------------------------------------|----------|
| [0001](0001-gpui-as-ui-framework.md) | GPUI as the UI framework                 | accepted |
| [0002](0002-hexagonal-architecture.md) | Hexagonal architecture                 | accepted |
| [0003](0003-cargo-workspace-layout.md) | Cargo workspace layout                 | accepted |
| [0004](0004-gpui-version-pin.md)     | GPUI version pin and first window        | accepted |
| [0005](0005-encoder-abstraction.md)  | Encoder abstraction                      | accepted |
| [0006](0006-capture-abstraction.md)  | Capture abstraction                      | accepted |
| [0007](0007-media-clock-and-encode-loop.md) | Media clock, encode loop and pipeline threading | accepted |
| [0008](0008-windows-display-capture.md) | Windows display capture with Windows.Graphics.Capture | accepted |
| [0009](0009-software-av1-encoder.md) | Software AV1 encoder (rav1e) as the cross-platform fallback | accepted |
| [0010](0010-fragmented-mp4-muxer.md) | Fragmented MP4 muxer written in-house | accepted |
| [0011](0011-cpu-converter-and-recording-pipeline.md) | CPU frame converter and the recording pipeline | accepted |
| [0012](0012-constant-rate-canvas-and-truncation-recovery.md) | Constant-rate canvas pacing and truncation recovery | accepted |
| [0013](0013-durable-checkpoints-and-recovery-journal.md) | Durable checkpoints and the recovery journal | accepted |
| [0014](0014-destinations-platform-catalog-and-credential-storage.md) | Destinations, platform catalog and credential storage | accepted |
| [0015](0015-resource-monitoring.md) | Resource monitoring with the operating system's own counters | accepted |
| [0016](0016-virtual-camera.md) | Virtual camera through the OS camera frameworks and a shared frame ring | proposed |
| [0017](0017-gpu-texture-interop.md) | GPU texture interop: device ownership, texture handles, synchronization, threading | accepted |
| [0018](0018-nvenc-hardware-encoding.md) | NVENC hardware encoding, and H.264/HEVC in fragmented MP4 | accepted |

## Writing a new ADR

1. Copy [`0000-adr-template.md`](0000-adr-template.md) to the next
   available number (`NNNN-short-title.md`).
2. Fill in context, decision, options considered and consequences.
3. Open a pull request referencing the TASK.md section the decision
   impacts.
4. Add the ADR to the index table above in the same pull request.

ADRs are mandatory for any decision that:

- adds or replaces a direct runtime dependency;
- introduces a platform-specific API;
- changes the public shape of a port in `openrecord-application`;
- alters the plugin manifest, ABI or distribution model;
- changes the licensing posture of the project.
