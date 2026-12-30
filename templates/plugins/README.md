# Plugin templates

One small, whole plugin per kind. Copy a folder, rename the package in
`Cargo.toml`, and put your own identifier and version in both
`src/main.rs` and `plugin.json`: Open Record stops a plugin whose two do
not agree.

| Folder | What the plugin does |
|---|---|
| [`source`](source) | draws a picture for each time Open Record asks for |
| [`widget`](widget) | gives a text that Open Record draws |
| [`audio-effect`](audio-effect) | processes a block of sound and hands it back |
| [`destination`](destination) | receives the encoded stream |

Open Record's own tests build these four, package them with the tool
below, install them and run them, so they work with the version of
Open Record they are next to.

To build one, then make a key once, then package it, with Rust 1.100 or
later (`rustup toolchain install 1.100.1`):

```sh
cargo build --release
cargo install --git https://github.com/BuuDevOff/OpenRecord openrecord-plugins --bin openrecord-plugin-pack
openrecord-plugin-pack new-key "$HOME/publisher.seed"
openrecord-plugin-pack pack plugin.json "$HOME/publisher.seed" package target/release/example-source.exe
```

`publisher.seed` is your secret: whoever has it can sign plugins as you.
The commands keep it in your home folder, out of your repository, and the
`.gitignore` of each template leaves out `*.seed` in case one lands there.
Keep a copy, since whoever trusts your key has to trust another if you
lose it. `new-key` prints the public key, which your users add to their
`plugin-trust.json`. The folder `package` is what they install from
Settings > Plugins.

[`go`](go) holds a widget, an audio effect and a video filter written in Go;
each has its own README.

The whole guide is [`docs/guide/plugin-sdk.md`](../../docs/guide/plugin-sdk.md).
Choose a licence of your own for what you write: `plugin.json` says
`MIT`, which is only this example's answer.
