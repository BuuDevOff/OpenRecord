# Interface icons

Small line icons of the Open Record UI, drawn by hand for this project
on a 16-unit grid: 1.5-unit round strokes, or filled dots for `more`.
Nothing was downloaded or copied. `crates/ui/src/assets.rs` compiles
them in, and `crates/ui/src/components/icon.rs` draws them in the
current text colour.

| File | Meaning |
|---|---|
| `eye.svg` | an item that is shown |
| `eye-off.svg` | an item that is hidden |
| `lock.svg` | an item whose transform is locked |
| `lock-open.svg` | an item that is not locked |
| `chevron.svg` | a group that can be expanded (turned 90° when it is) |
| `more.svg` | a menu of more actions |

Licence: the project's own licence.
