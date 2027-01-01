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

None yet: this is GPUI 0.3.0 as published.

Every later change is one commit that touches `vendor/` and adds a row
here:

| Commit subject | Files | What it changes and why |
| --- | --- | --- |

## Taking a new GPUI version

1. Replace each folder by the new release (`cargo vendor`, or the crate's
   folder under `~/.cargo/registry/src`), removing the same three things.
2. Apply the commits listed above again, in order (`git cherry-pick`, or by
   hand where upstream moved the code), and drop those upstream now has.
3. `cargo update -p gpui -p gpui_platform_windows -p gpui_renderer_d3d11`,
   then the workspace's usual checks.
