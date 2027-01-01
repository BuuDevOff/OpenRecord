# Vendored crates

Copies of published crates that Open Record changes. Each one is built in
place of the crates.io release through `[patch.crates-io]` in the root
`Cargo.toml`; the folder is outside the workspace (`exclude = ["vendor"]`),
so the workspace's lints, formatting and tests do not run on it.

| Folder | Crate | Version | Licence | Origin |
| --- | --- | --- | --- | --- |
| `gpui` | `gpui` | 0.3.0 | Apache-2.0 | crates.io, commit `531fd5df2f7fb9c6f8406f885c5254dfa5755ba9` of `zed-industries/zed`, `crates/gpui` |
| `gpui_platform_windows` | `gpui_platform_windows` | 0.3.0 | Apache-2.0 | same commit, `crates/gpui_platform_windows` |
| `gpui_renderer_d3d11` | `gpui_renderer_d3d11` | 0.3.0 | Apache-2.0 | same commit, `crates/gpui_renderer_d3d11` |

Each folder holds the crate as crates.io serves it (its `LICENSE-APACHE`,
its `.cargo_vcs_info.json` that names the commit, its `Cargo.toml` as
published and `Cargo.toml.orig`), less three things a build of the app
never reads: the `.cargo-ok` marker, the crate's own `Cargo.lock`, and
`gpui/examples` (5 MiB of example programs and pictures).

## Changes made to the copies

Every change is one commit that touches `vendor/` and adds a row here:

| Commit subject | Files | What it changes and why |
| --- | --- | --- |
| `feat(gpui): native views on Windows, beneath the window's content` | `gpui/src/window/native_view.rs`, `gpui/src/window.rs`, `gpui/src/scene.rs`, `gpui_platform_windows/src/window.rs`, `gpui_renderer_d3d11/src/directx_native_views.rs` (new), `gpui_renderer_d3d11/src/directx_renderer.rs`, `gpui_renderer_d3d11/src/gpui_renderer_d3d11.rs` | GPUI 0.3.0 composes native views on macOS only. On Windows a native view is now a DirectComposition content (a composition swap chain): the Direct3D 11 renderer erases what was painted earlier where the view is and places a visual behind the window's swap chain, under a root visual it now owns. Added to `NativeView`: `from_com` (safe, from a typed COM object), `shown(corner_radius)` (an element that takes neither mouse nor focus) and `NativeContent`; to `PaintNativeView`: `corner_radii`. Open Record shows its program preview this way, with no copy to the processor and no redraw of the window for each frame (ADR-0474). Without DirectComposition `attach_native_view` answers `None`, as on the platforms that have none. |
| `perf(vendor): the window keeps two buffers, not three` | `gpui_renderer_d3d11/src/directx_renderer.rs` (`BUFFER_COUNT`) | The swap chain of a window is made and resized with 2 buffers, the least the flip model takes, instead of 3: 4 bytes a pixel of the window less video memory (ADR-0475). |

## Taking a new GPUI version

1. Replace each folder by the new release (`cargo vendor`, or the crate's
   folder under `~/.cargo/registry/src`), removing the same three things.
2. Apply the commits listed above again, in order (`git cherry-pick`, or by
   hand where upstream moved the code), and drop those upstream now has.
3. `cargo update -p gpui -p gpui_platform_windows -p gpui_renderer_d3d11`,
   then the workspace's usual checks.
