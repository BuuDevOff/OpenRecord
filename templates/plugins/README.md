# Plugin templates

One small, whole plugin per kind. The folders below are in Rust; the same kinds
are in [`js`](js), [`ts`](ts) and [`lua`](lua), without `destination`.

Do not copy a folder: the `or` command, installed with Open Record, holds these
templates and puts your names in them.

```sh
or plugin new my-widget --language ts --kind widget
or plugin key publisher.seed
or plugin pack my-widget --key publisher.seed
```

| Folder | What the plugin does |
|---|---|
| [`source`](source) | draws a picture for each time Open Record asks for |
| [`widget`](widget) | gives a text that Open Record draws |
| [`audio-effect`](audio-effect) | processes a block of sound and hands it back |
| [`video-filter`](video-filter) | gives the picture of a source back in shades of gray |
| [`destination`](destination) | receives the encoded stream |

Open Record's own tests start from these templates, package them, install them
and run them, so they work with the version of Open Record they are next to.

One in Rust is built before it is packed, with `cargo build --release` and Rust
1.100 or later (`rustup toolchain install 1.100.1`).

`publisher.seed` is your secret: whoever has it can sign plugins as you. Keep it
out of your repository; the `.gitignore` of each template leaves out `*.seed` in
case one lands there. Keep a copy, since whoever trusts your key has to trust
another if you lose it. `or plugin key` prints the public key, which your users
can add to their `plugin-trust.json`.

[`wgsl/effect`](wgsl/effect) is an effect for the graphics card: shaders that Open
Record runs, no program. `or plugin new my-effect --kind effect` starts one.

[`go`](go) holds a widget, an audio effect and a video filter written in Go;
each has its own README.

The whole guide is [`docs/guide/plugin-sdk.md`](../../docs/guide/plugin-sdk.md).
Choose a licence of your own for what you write: `plugin.json` says
`MIT`, which is only this example's answer.
