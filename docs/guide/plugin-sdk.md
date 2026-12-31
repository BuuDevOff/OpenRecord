# Open Record plugin SDK

How to write, package, sign and install an Open Record plugin today.
Written against `main` as of 2026-12-22. The design is in
[`docs/architecture/plugins.md`](../architecture/plugins.md),
[ADR-0064](../adr/0064-plugin-abi-manifest-capabilities-and-isolation.md),
[ADR-0215](../adr/0215-plugin-host-interface-over-stdio.md) and
[ADR-0233](../adr/0233-plugin-packages-trust-and-registry.md).

**What works and what does not.** A plugin is a script, in JavaScript or Lua
([the shortest way](#a-script-in-javascript-typescript-or-lua)), or a separate
program that speaks protocol 1 on its standard input and output. Open Record checks
its package, installs it from Settings > Plugins, starts it once the user
turned it on after a permission prompt, answers its heartbeats, shows its
notifications and keeps what it stores (ADR-0256, ADR-0290). Since host
API 0.1.1 a plugin can also draw pictures, show a text, process sound and
receive the encoded stream, on the same two pipes
([ADR-0306](../adr/0306-pictures-sound-and-streams-for-plugins.md)).
Pictures and texts reach the user's scenes: Production > Add source >
Plugin shows an installed plugin that holds `video-source`. Since host
API 0.1.2 a plugin that holds `audio-source`, a component included, is an
input of the user's audio routing
([ADR-0342](../adr/0342-the-sound-of-a-plugin-as-an-input-of-the-routing.md)).
Since host API 0.1.3 a plugin that holds `audio-effect` is offered in the
effects of the mixer
([ADR-0449](../adr/0449-audio-effects-made-by-plugins.md)), and one that
holds `video-filter` in the filters of a source
([ADR-0451](../adr/0451-video-filters-made-by-plugins.md)).
One that holds `stream-output` can be a channel of Go Live: the user adds it in
Settings > Destinations
([ADR-0452](../adr/0452-plugins-as-destinations-of-go-live.md)). The
capabilities for scenes, outputs and chat can be granted, and no message uses
them yet.
How the host works inside the app is in the developer guide's
[plugins page](../dev/plugins.md).

## Contents

1. [Start with the `or` command](#start-with-the-or-command)
2. [A script in JavaScript, TypeScript or Lua](#a-script-in-javascript-typescript-or-lua)
3. [A plugin in Rust](#a-plugin-in-rust)
4. [A plugin in Go](#a-plugin-in-go)
5. [An effect on the graphics card](#an-effect-on-the-graphics-card)
6. [Protocol 1 for other languages](#protocol-1-for-other-languages)
7. [What host API 0.1.4 adds](#what-host-api-014-adds)
8. [The package](#the-package)
9. [Signing and trust](#signing-and-trust)
10. [The registry](#the-registry)
11. [List your plugin on the site](#list-your-plugin-on-the-site)
12. [Install, update, roll back, uninstall](#install-update-roll-back-uninstall)

## Start with the `or` command

`or` is installed with Open Record on Windows
([the user guide](user/plugins-and-marketplace.md#the-or-command) says where it
is on Linux and macOS). From nothing to a plugin you can install:

```sh
or plugin new my-widget --language ts
or plugin key publisher.seed
or plugin pack my-widget --key publisher.seed
```

Then, in Open Record, **Settings > Plugins > Install from a file…** takes
`my-widget/org.example.my-widget-1.0.0.orplugin`.

**`or plugin new <folder> --language <language>`** copies a template, which `or`
holds: it works offline and asks nothing. The folder must be new or empty.

| `--language` | Kinds | What you need |
|---|---|---|
| `js`, `ts`, `lua` | `widget`, `source`, `audio-effect`, `video-filter` | nothing else |
| `go` | `widget`, `audio-effect`, `video-filter` | Go 1.24 or later |
| `rust` | `widget`, `source`, `audio-effect`, `video-filter`, `destination` | Rust 1.100 or later |
| left out | `effect`, on the graphics card | nothing else |

`--kind` is `widget` when left out. `--id`, `--name` and `--publisher` fill in
`plugin.json`; left out, the identifier is `org.example.` and the folder's name,
and the publisher `Example`. Change both before you share the plugin. In Go and
Rust the identifier and the version are in the source code too: Open Record stops
a plugin whose two do not agree.

**`or plugin key <file>`** makes your secret key: see
[Signing and trust](#signing-and-trust). It is never shown nor written over
another file. The command prints the public key.

**`or plugin check [folder]`** reads the plugin as `pack` does, says what is wrong
or lists the files the package would hold, and writes nothing in your folder. It
does not run the plugin.

**`or plugin pack [folder] --key <file> [--out <file>]`** does the same, then
writes the signed file, `<identifier>-<version>.orplugin` in the plugin's folder
unless `--out` says otherwise. It never writes over a file: change
`plugin_version`, or remove the old one.

### What is packed

**A script plugin** starts with `main.js`, `main.ts` or `main.lua`, one of them,
beside `plugin.json`. The package holds:

- in JavaScript and TypeScript, the main file and those it imports; in Lua, every
  `.lua` file of the folder, but those that start with `---@meta`, which are
  for editors;
- everything in the folder `assets`, for the script to read with
  `host.readText("assets/names.txt")` (`host.read_text` in Lua).

Nothing else goes in, nor any file or folder whose name starts with a dot. A
`.seed` file in `assets` is refused.

A script imports `openrecord` and the plugin's own files, by a path that starts
with `./` or `../`. The ending may be left out, and a TypeScript file may be
imported as `./text`, `./text.js` or `./text.ts`: `pack` writes the name the
package has. A package from npm cannot be imported: put its code in your folder.

**TypeScript** becomes JavaScript in `pack`, without Node: the types are taken
out, and `enum` and the like are turned into plain code. **The types are not
checked there.** Your editor shows type errors as you write, with the
`tsconfig.json` and the `openrecord.d.ts` of the template; `tsc` in the folder
lists them all. The JavaScript templates have the same help, and those in Lua
have `openrecord.lua` for the Lua language server. A line number in an error of
the running plugin is that of the JavaScript in the package, which may differ
from yours.

**A compiled plugin** is packed with the program your build made:
`target/release/<name>` of `cargo build --release`, or what `go build` leaves in
the folder. Give another with `--program <file>`, and several systems with one
`--program <system>=<file>` each:

```sh
or plugin pack notes --key publisher.seed --program windows-x86_64=win/notes.exe --program linux-x86_64=linux/notes
```

Without them, the plugin runs only on the system it was packed on. A WebAssembly
[component](#a-component-instead-of-a-program) is given the same way:
`--program counter.wasm`.

**An effect** is packed from `effect.json` and the shaders it names
([below](#an-effect-on-the-graphics-card)).

### The templates

`templates/plugins/` holds them: those in Rust in a folder for each kind, the
others in `js`, `ts`, `lua` and `go`, where the same kinds do the same.
[A plugin in Go](#a-plugin-in-go) says how to get its kit.

| Template | Identifier | Capabilities | What it does |
|---|---|---|---|
| [`source`](../../templates/plugins/source) | `org.openrecord.example.source` | `video-source`, `notify` | draws a white bar crossing a 64 x 36 picture at 60 pixels a second, at the time Open Record asks for; notifies "Test pattern ready" |
| [`widget`](../../templates/plugins/widget) | `org.openrecord.example.widget` | `video-source` | shows the text `Ticks: 1`, `Ticks: 2`, ..., which Open Record draws |
| [`audio-effect`](../../templates/plugins/audio-effect) | `org.openrecord.example.gain` | `audio-effect` | halves every sample (-6.02 dB) |
| [`video-filter`](../../templates/plugins/video-filter) | `org.openrecord.example.grayscale` | `video-filter` | gives the picture of a source back in shades of gray |
| [`destination`](../../templates/plugins/destination) | `org.openrecord.example.destination` | `stream-output`, `storage` | writes the encoded video to `stream.bin` in its data folder, then stores how many packets came |

The workspace builds those in Rust, and
`crates/plugins/tests/example_plugins.rs` packages each, has the package host
review, install, enable and run it, asks it for pictures or hands it a picture,
sound or a stream, and checks what comes back. `apps/cli/tests/script_plugins.rs`
does so for each script template, from `or plugin new` on.

```sh
cargo test -p openrecord-plugins --test example_plugins
cargo test -p openrecord-cli --test script_plugins
```

## A script in JavaScript, TypeScript or Lua

A script is one file that gives functions, and Open Record calls them
([ADR-0454](../adr/0454-script-plugins-in-javascript-and-lua.md)). It needs no
compiler and runs on every system. Its user is told that it runs in a sandbox.

```js
// main.js
import { definePlugin } from "openrecord";

export default definePlugin({
  draw(host, ask) {
    return new Date().toLocaleTimeString();
  },
});
```

```lua
-- main.lua
return {
  draw = function(host, ask)
    return os.date("%H:%M:%S")
  end,
}
```

`or plugin new` starts one that works. Its `plugin.json` says `"version": 5`,
`"kind": "script"` and `"host_api": "0.1.3"`, and `or plugin pack` adds
`"entry": {"any": "main.js"}`. Other scripts, pictures and data go in the same
package. TypeScript is turned into JavaScript when the plugin is packed: the
package holds the `.js`.

Everything that is offered, with its types, is in
[`openrecord.d.ts`](../../sdk/js/openrecord.d.ts) for JavaScript and TypeScript
and in [`openrecord.lua`](../../sdk/lua/openrecord.lua) for Lua. Put the one you
need next to your code and your editor completes and checks it. A test holds both
files to what the engines give. Names are written `likeThis` in JavaScript and
`like_this` in Lua.

| Function | Called | Permission |
|---|---|---|
| `start`, `stop` | first and last | |
| `tick` | about once a second | |
| `draw` | for a picture: return a text, `{ width, height, rgba }`, or nothing when it did not change | `video-source` |
| `audio` | with a block of sound, changed in place | `audio-effect` |
| `sound` | for the next milliseconds of the plugin's own sound | `audio-source` |
| `filter` | with a picture of a source, changed in place | `video-filter` |
| `viewers` | when the number of viewers changed | `read-viewers` |
| `spectrum` | with what was heard of a sound asked for with `host.listen` | `audio-analysis` |
| `nowPlaying`, `now_playing` in Lua | when what the computer plays changed | `media-session` |
| `scenes` | at the start and when the scenes or the one on air changed | `read-scenes` |
| `action` | when the user asks for one of the plugin's `actions` | `hotkeys` |
| `streamStart`, `packet`, `streamEnd` | with the encoded stream | `stream-output` |
| `pictureEnd`, `audioEnd`, `filterEnd` | when a picture, a place of the mixer or a source is gone | |

`settings` lists what the user can set on each source. `host` has `notify`,
`store`, `load`, `log`, `holds`, `readText`, `readBytes`, `listen` and
`stopListening` and `offerActions`.

**What a script has, and has not.** Its language and the files of its package.
No network, file, process, environment or timer: no `fetch`, `setTimeout` or
`require("fs")` in JavaScript, no `io`, `package` or `debug` in Lua, and of `os`
only `time`, `clock`, `date` and `difftime`. `import "./colors.js"` and
`require("lib.colors")` read the package and nothing else. A JavaScript function
may be `async`, but there is nothing to wait for.

**Limits.**

- One call lasts 1 second at most, and sound has to be back much sooner: a block
  lasts a few milliseconds.
- The script has the memory of `"limits": {"memory_bytes": 67108864}`, 64 MiB
  when it is left out.
- The samples and pixels a function is given are gone when it returns. Copy what
  you keep.
- A text is the same in every source of the plugin. For one that follows each
  source's settings, draw a picture.
- **Do not loop over the pixels of a moving picture.** One channel of
  1280 x 720 took 112 ms in JavaScript, and Lua is slower. `host.recolor` (a
  table of 256 levels for each channel) did a whole 1920 x 1080 picture in about
  5 ms. `host.colorMatrix` (`color_matrix` in Lua), not measured, also works on
  the whole picture at once. Keep the pixels you draw into, rather than making new ones each time.

**When it goes wrong**, the script stops and the user is shown the error with its
file and line, such as `main.js:12: ReferenceError: x is not defined`. Open
Record starts it again, and turns it off at the fourth error in 10 minutes.
`console.log` and `print` write to the plugin's log, which Open Record does not
show yet.

## A plugin in Rust

`openrecord_plugin_kit::sdk::PluginSession` is the whole kit
([how to depend on it](#depending-on-the-sdk)):

- `PluginSession::connect(stdin, stdout, id, version)` waits for `hello`
  and answers `welcome` with the manifest's identifier and version;
- `session.holds("notify")` says whether a capability was granted;
- `session.host_api()` gives the host API of this Open Record, such as
  `0.1.3`, and `session.host_api_is_at_least(0, 1, 3)` compares it;
- `session.request(call)` sends a request and waits for its reply,
  answering heartbeats meanwhile; a refusal (`not-granted`,
  `over-quota`, `invalid`, `failed`) is an answer, not an error; more
  than 10 notifications in a minute are `over-quota`;
- `session.log(text)` sends a log line (kept in developer mode only);
- `session.show_text(text)` shows a text of at most 1,024 characters as
  the plugin's picture;
- `session.next_event()` waits for what comes next and answers the
  heartbeats itself:

| Event | What to do |
|---|---|
| `Event::Tick(n)` | nothing: a heartbeat, already answered |
| `Event::Draw(draw)` | `session.frame(draw, width, height, &rgba)`, or `session.no_frame(draw)` when nothing changed |
| `Event::Audio(block)` | change `block.samples` in place, then `session.audio(block)`, well within the time the block lasts |
| `Event::Filter(picture)` | change `picture.rgba` in place, then `session.filtered(picture)`, within the time a frame lasts when it can |
| `Event::MakeSound(wanted)` | `session.sound(wanted, sample_rate, channels, &samples)` with the next `wanted.ms` milliseconds of the plugin's sound, or no samples for silence |
| `Event::StreamStart`, `Event::Packet`, `Event::StreamEnd` | take the stream; nothing to answer |
| `Event::Shutdown`, `Event::Closed` | exit |

A later Open Record may bring other events, refusals and errors: end each
`match` on one with a `_` arm, as the compiler asks.

Handle one event before the next: a picture or a block not answered
within 2 seconds stops the plugin, as a missed heartbeat does. A plugin
that needs longer works on a thread of its own and answers with what it
has.

Never print to standard output: it carries the protocol. Standard error
is dropped. The process starts with an empty environment, in its data
folder (`plugins/data/<id>/` in the settings folder).

Write files in that folder only. On Windows the process has fewer rights
than the user: it can read what the user can and use the network, but
Windows refuses it every write to the user's other files, settings and
registry, and administrator rights
([ADR-0269](../adr/0269-plugin-processes-in-a-job-object.md)). So a
plugin cannot save to the user's Videos folder, for example. Linux and
macOS refuse it nothing the user may do, and Linux holds its memory to the
manifest's limit
([ADR-0398](../adr/0398-system-features-on-linux-and-macos.md)): keep to the
folder all the same. Nothing in
Open Record says so when it happens: check the errors your own calls
return.

## A plugin in Go

The package [`sdk/go`](../../sdk/go/README.md) is the kit, with the standard
library only. A plugin is a struct of handlers given to `openrecord.Run`:

```go
err := openrecord.Run(openrecord.Plugin{
	ID:      "org.example.hello",
	Version: "1.0.0",
	Tick: func(host *openrecord.Host) error {
		return host.ShowText(time.Now().Format("15:04"))
	},
})
```

The handlers are `Start`, `Tick`, `Draw`, `Audio`, `Sound`, `Filter`,
`Viewers`, `StreamStart`, `Packet`, `StreamEnd` and `Stop`, and `PictureEnd`,
`AudioEnd` and `FilterEnd` for what is over. The kit answers the heartbeats,
even while a handler works, and keeps standard output for the protocol.

`or plugin new <folder> --language go` starts one, and
`go get github.com/BuuDevOff/OpenRecord/sdk/go@main` in its folder gets the kit.
[`templates/plugins/go`](../../templates/plugins/go) holds a widget, an audio
effect and a video filter, with the command that builds them for the four
systems from any of them. The result is a program like any other: package and
sign it as [below](#the-package).

`crates/plugins/tests/go_plugins.rs` builds these templates, has the package
host run them and checks what comes back. It needs Go 1.24 or later:

```sh
cargo test -p openrecord-plugins --test go_plugins
```

## An effect on the graphics card

An effect changes the picture of a source without a program: Open Record runs your
shaders on the graphics card
([ADR-0455](../adr/0455-effects-of-plugins-on-the-graphics-card.md)). It works on
every source, a display, a window or a game captured on the card included, at its
full size. The user adds it in the source inspector, as any filter.

```sh
or plugin new my-effect --kind effect
or plugin check my-effect
or plugin pack my-effect --key publisher.seed
```

The template gives a source a color. Change `main.wgsl` and `effect.json`, then run
`or plugin check`: it reads both as Open Record does and says where a mistake is,
such as `main.wgsl:12: no definition in scope for identifier: photo`. It draws
nothing. The package holds `effect.json` and the shaders it names, no other file.

`plugin.json` says `"version": 6`, `"kind": "effect"`, `"host_api": "0.1.4"` and
`"capabilities": ["gpu-filter"]`, the only one an effect has.

### `effect.json`

```json
{
  "passes": [
    { "shader": "blur.wgsl", "shrink": 4 },
    { "shader": "glow.wgsl" }
  ],
  "grow": { "setting": "size" },
  "settings": [
    {
      "key": "size",
      "label": { "en": "Size", "fr": "Taille" },
      "control": { "type": "number", "min": 0, "max": 64, "step": 1, "default": 24 }
    },
    {
      "key": "color",
      "label": { "en": "Color", "fr": "Couleur" },
      "control": { "type": "color", "default": "#7c3aedff" }
    }
  ],
  "presets": [
    { "label": { "en": "Wide", "fr": "Large" }, "values": { "size": "64" } }
  ]
}
```

| Field | What it is |
|---|---|
| `passes` | 1 to 12 runs of a shader, in order. The first reads the source, each other the pass before. `shrink`, 1 to 32, draws a picture as many times smaller: blur on a small one. The last has none. `"only_when": ["key", "value"]` leaves a pass out unless a choice or a toggle has that value |
| `settings` | 16 at most, below |
| `presets` | 16 at most: values the user takes at once, as texts. A setting that is not named goes back to its first value |
| `grow` | transparent pixels added on each side of the source, for a glow or a shadow: 0 to 512, or `{"setting": "key"}` for the number of a setting |
| `moves` | `true` when it changes with `time()`, or `{"setting": "key"}` while that number is not 0 or that toggle is on. Without it, the picture of a still source is drawn once |
| `remembers` | `true` to read with `before` what the last pass gave the time before, or the place of another pass, from 0 |
| `actions` | 8 at most, each an `id` and a `label`: the user gives it a shortcut |
| `hides` | `true` for an effect that covers what must not be seen, a blur or a mask, or `{"setting": "key"}` while that toggle is on. Whenever the effect cannot be drawn, its source is then not drawn either. Without it, the source is shown as it is |

An effect that `hides` leaves its source out of every view, the recording and the
stream included, while it is compiled, when it fails, takes too long, or its
plugin is off or gone. The inspector says why, with a button to try again. The
user shows the source by switching the filter off. If your effect hides with the
picture of a `picture` setting, the source is hidden too while that picture
cannot be read.

A setting has a `key`, a `label` and a `control`. With `"only_when": ["key",
"value"]` it is shown only while a setting before it has that value.

| `control` | Fields | In the shader, for setting `n` |
|---|---|---|
| `number` | `min`, `max`, `step`, `default` | `param(n).x` |
| `color` | `default`, `#rrggbbaa` | `param(n)`: red, green, blue, alpha, 0 to 1, not multiplied |
| `toggle` | `default` | `param(n).x`: 1 or 0 |
| `choice` | `options` (`value`, `label`), `default` | `param(n).x`: its place, from 0 |
| `picture` | none; one at most | `image(uv)` |
| `shader` | none | a WGSL file of the user's, run by the passes whose `shader` is `@key` |

### What a shader may call

A shader is WGSL with one function, `fn effect(uv: vec2f) -> vec4f`. It declares no
texture, sampler, buffer nor entry point: it calls these.

| Function | What it gives |
|---|---|
| `picture(uv: vec2f) -> vec4f` | the picture this pass reads, between its pixels. `uv` goes from 0 to 1, right and down |
| `original(uv: vec2f) -> vec4f` | the source, before the first pass |
| `pixel(at: vec2i) -> vec4f`, `original_pixel(at: vec2i) -> vec4f` | one pixel of the picture this pass reads, or of the source |
| `size() -> vec2f` | the size in pixels of the picture this pass draws, the room of `grow` included |
| `picture_size() -> vec2f`, `original_size() -> vec2f` | those of what `picture` and `original` read |
| `time() -> f32` | seconds, for an effect that `moves` |
| `pass_index() -> u32` | which pass runs, from 0 |
| `param(n: u32) -> vec4f` | the setting `n`, above |
| `edge() -> vec2f` | how much of `uv` the room of `grow` takes on each side: the source is from `edge()` to `1 - edge()` |
| `image(uv: vec2f) -> vec4f` | the user's picture |
| `image_size() -> vec2f` | its size in pixels, 0 and 0 when none is chosen |
| `before(uv: vec2f) -> vec4f`, `before_pixel(at: vec2i) -> vec4f` | what the pass of `remembers` gave the time before; transparent at first |
| `action(n: u32) -> vec4f` | the action `n`: `x` is 1 while it is on, and each press turns it; `y` is the seconds since the last press, 1e9 before any; `z` is how many there were |

**Colors are multiplied by their alpha**, both those you are given and the one you
return: a transparent pixel is `vec4f(0.0)`. Multiply the color of a setting
yourself: `vec4f(c.rgb * c.a, c.a)`.

**A pixel has 1,024 turns in a pass.** Each turn of a loop and each call of a
function is one, those of the functions above included: `picture(uv)` takes 6,
`pixel(at)` 2 and `param(n)` 1. Past them loops end and functions give zero. Read
`param` once, outside your loops, and blur in two passes, across then down.

**One that is too slow is turned off**, and the inspector says so.

A glow, with room around the source:

```wgsl
fn effect(uv: vec2f) -> vec4f {
  let color = param(1);
  let glow = picture(uv).a * color.a;
  let above = original(uv);
  return above + vec4f(color.rgb * glow, glow) * (1.0 - above.a);
}
```

The picture of the user, over the source where it is not:

```wgsl
fn effect(uv: vec2f) -> vec4f {
  let seen = picture(uv);
  if (image_size().x < 1.0) { return seen; }
  let above = image(uv);
  return above + seen * (1.0 - above.a);
}
```

A trail, with `"remembers": true`:

```wgsl
fn effect(uv: vec2f) -> vec4f {
  let seen = picture(uv);
  let trail = before(uv) * 0.9;
  return seen + trail * (1.0 - seen.a);
}
```

A freeze, with `"remembers": true` and one action:

```wgsl
fn effect(uv: vec2f) -> vec4f {
  let frozen = action(0u).x > 0.5 && action(0u).y > 0.1;
  return select(picture(uv), before(uv), frozen);
}
```

## Protocol 1 for other languages

Each message is a frame: a 4-byte little-endian length from 1 to
65,536, then that many bytes of one UTF-8 JSON object whose `"type"`
names the message. Unknown fields, a field twice, a byte order mark or
anything after the object is refused, and the plugin is stopped.

| Direction | Message | Fields |
|---|---|---|
| host to plugin | `hello` | `protocol` (1), `host_api` (the host's, `"0.1.3"`), `plugin_id`, `granted` (names) |
| plugin to host | `welcome` | `protocol`, `plugin_id`, `plugin_version` (the manifest's) |
| host to plugin | `ping` | `seq` |
| plugin to host | `pong` | `seq` (within 2 seconds) |
| plugin to host | `request` | `id`, `call`: `{"op":"notify","text"}` or `{"op":"store","key","value"}` |
| host to plugin | `reply` | `id`, `outcome`: `"done"` or `{"refused":"not-granted"}` and the like |
| plugin to host | `log` | `text` |
| plugin to host | `failed` | `reason`, 1 to 256 characters on one line: why the plugin cannot go on. Its last message, shown to the user. Since host API 0.1.3 |
| host to plugin | `shutdown` | none |
| plugin to host | `goodbye` | none, then exit |

### Pictures, sound and streams

For a plugin whose manifest says `"host_api": "0.1.1"`, `"0.1.2"` for
`make-sound` and `"0.1.3"` for the lines that say so: one that says less is
never sent them. A message with a
`bytes` field is followed by that many raw bytes, outside the JSON and
outside the frame's length.

| Direction | Message | Fields | Raw bytes |
|---|---|---|---|
| host to plugin | `draw-frame` | `seq`, `time_us`, `picture` (host API 0.1.3) | none |
| plugin to host | `video-frame` | `seq`, `width`, `height`, `bytes` | `width` x `height` x 4: red, green, blue, straight alpha, rows from the top; at most 3840 x 2160 pixels, either way up |
| plugin to host | `no-frame` | `seq` | none |
| host to plugin | `picture-settings` | `picture`, `settings` (values by key) | none; host API 0.1.3, never answered |
| host to plugin | `end-picture` | `picture` | none; host API 0.1.3, never answered |
| host to plugin | `viewers` | `platforms`: a list of `platform`, `state` (`live`, `offline` or `unknown`), `viewers` (when live) | none; host API 0.1.3 and `read-viewers`, never answered |
| host to plugin | `now-playing` | `playing` (`player`, `title`, `artist`, `album`, `playing`, `position_ms`, `duration_ms`, `at_us`; left out when nothing plays), `art_bytes` | the picture of the album, PNG or JPEG, at most 4 MiB; host API 0.1.4 and `media-session`, never answered |
| host to plugin | `scenes` | `active` (when there is one), `names` | none; host API 0.1.4 and `read-scenes`, never answered |
| host to plugin | `action` | `action`, the `id` of one offered | none; host API 0.1.4 and `hotkeys`, never answered |
| host to plugin | `inputs` | `time_us`, `events`: a list of objects with `what` (`key`, `button`, `move`, `wheel`, `pad-button`, `pad-axis`) and its fields | none; host API 0.1.4 and `input-events`, never answered |
| host to plugin | `inputs-paused` | `paused` | none; host API 0.1.4, never answered |
| host to plugin | `process-audio` | `seq`, `sample_rate`, `channels`, `instance` (host API 0.1.3), `bytes` | 32-bit little-endian floats, channels interleaved; at most 8,192 samples of 8 channels |
| plugin to host | `audio-block` | `seq`, `bytes` | as many as came |
| host to plugin | `end-audio` | `instance` | none; host API 0.1.3, never answered |
| host to plugin | `filter-frame` | `seq`, `instance`, `time_us`, `width`, `height`, `bytes` | the picture, laid out as in `video-frame`; its long side is at most 1920 pixels and its short side 1080; host API 0.1.3 |
| plugin to host | `filtered-frame` | `seq`, `bytes` | as many as came: a picture of the same size |
| host to plugin | `end-filter` | `instance` | none; host API 0.1.3, never answered |
| host to plugin | `spectrum` | `listener`, `time_us`, `peak`, `rms`, `bands`, `wave` | none; host API 0.1.4 and `audio-analysis`, never answered |
| host to plugin | `stream-start` | `video`: `codec`, `width`, `height`, `fps_num`, `fps_den`, `framing` (`annex-b`, `length-prefixed-4` or `obu`), `config` (hex); `audio`: a list of `codec`, `sample_rate`, `channels`, `config` | none |
| host to plugin | `packet` | `audio_track` (left out for the video), `pts_us`, `dts_us`, `keyframe`, `bytes` | the packet, at most 8 MiB |
| host to plugin | `stream-end` | none | none |

**Settings of a source.** `{"op":"offer-settings","settings":[...]}` is a
`request` that lets the user set things on each source that shows the plugin
([ADR-0450](../adr/0450-settings-of-a-plugin-source-and-viewers.md)). Send it
after `welcome`. Each setting has a `key` (`a-z`, `0-9`, `-`, `_`, 32 at most),
a `label` by language with `en` at least, and a `type`:

| `type` | Fields | Value |
|---|---|---|
| `choice` | `options`: 1 to 32 of `value` and `label`; `default` | the `value` chosen |
| `toggle` | `default` | `true` or `false` |
| `picture` | none | a file in the data folder, such as `pictures/1f…c.png`, or empty |

At most 16 settings, offered once a second at most (`over-quota` otherwise). Host
API 0.1.4 has [five more kinds](#numbers-colors-texts-files-and-sounds).
`picture-settings` then gives a number and a value for
each setting, and `draw-frame` asks for the picture of that number: draw it
with those values. Another source with other values has another number. The
[viewer counter](https://github.com/BuuDevOff/openrecord-viewer-counter) is a
whole plugin that does this.

**The viewers.** A plugin that holds `read-viewers` says `"version": 4` in its
manifest. It is told how many people watch on each platform the user has a
channel on: Twitch, YouTube and Kick with a linked account, while the user
streams with Open Record. Everything else is `unknown` or `offline`: show no
number then.

**Listening to a sound.** A plugin that holds `audio-analysis` says
`"version": 6` and `"host_api": "0.1.4"` in its manifest
([ADR-0459](../adr/0459-plugins-that-listen-to-a-sound.md)). The request
`{"op":"listen","listener":0,"sound":"","bands":64,"wave":0,"per_second":60}`
starts listener 0 (there are 8, 0 to 7) or changes it, and
`{"op":"stop-listening","listener":0}` stops it. In Rust, call `listen` and take
`Event::Spectrum`; in a script, call `host.listen` and give a function
`spectrum`.

- `sound` is the value of a setting of the type `sound`, or empty for the whole
  mix. Do not make one up, and do not show it: it is not a name.
- `bands`, 0 to 128 for each side, go from 20 Hz to 20 kHz, each as many times
  wider than the one before. The left comes first. 0 is -90 dBFS or less, 65535
  full scale, and each step is the same in decibels. Smooth the fall yourself.
- `wave`, 0 to 512 points, is the last 43 ms with both sides mixed; 32768 is
  silence.
- `peak` and `rms` are the left and the right, 65535 for full scale.
- `time_us` is on the clock of `draw-frame`.

Nothing is sent while the sound is silent, but one message of zeros as it falls
silent. A muted sound is silent, and so is one that is gone. A plugin that is
behind misses messages and never gets old ones: draw the last you were told. The
same listener asked again gives the new numbers from the reply on. Ask for no
more than you draw.

**What the computer plays.** A plugin that holds `media-session` says
`"version": 6` and `"host_api": "0.1.4"`. It is told once that is known, then
when the piece, its state or its picture changes, or when somebody jumps in it,
not as time goes by: count on from `position_ms`. `at_us` is on the clock of
`draw-frame`, and 0 before the first one; the message comes again with it. The
picture is sent once for a piece: with another title, artist, album or player, 0
bytes say that there is none, or none yet. Windows and Linux tell it. macOS has
no public interface for it: the plugin is told that nothing plays, and the user
that this system does not say. Open Record writes none of it to a log.

**The scenes.** A plugin that holds `read-scenes` and says
`"host_api": "0.1.4"` is told the names of the scenes and the one on air on the
PC canvas, at the start and when they change. Names past 48 KiB are left out.

**Actions.** A plugin that holds `hotkeys` says `"version": 6` and
`"host_api": "0.1.4"`, and asks for `offer-actions` with at most 16 `actions`,
each an `id` (the rule of a setting's key) and a `label` by language. The user
gives each a shortcut in Settings > Hotkeys, none at first, which works in every
program, and finds a button for each in the menu of the plugin's source. The
actions are offered until the process ends, or until it offers others, once a
second at most.

**The inputs.** For an input overlay or a mascot. A media plugin that holds
`input-events` says `"version": 6` and `"host_api": "0.1.4"` in its manifest, and
asks for what it shows:

```rust
session.watch_inputs(true, true, false)?; // keys, mouse, no gamepad
```

`Event::Inputs` then comes at most 60 times a second with at most 64 events in
order: a key by its place (`KeyA`, `ShiftLeft`, `F5`) and not by what it writes, a
button, how far the mouse moved, the wheel, a button or an axis of a gamepad. A
held key comes once. You are told only while a source of the plugin is shown, and
not while the user hides the inputs or types a password. `Event::InputsPaused(true)`
says so: let go of every key you draw. What was held then is not told again until
it is pressed again. Draw nothing new while nothing changed, and keep nothing.

The request is refused (`failed`) on Linux and macOS, `not-granted` without the
permission, and `invalid` below host API 0.1.4. Scripts and components cannot hold
the permission.

**An audio effect.** Say `"host_api": "0.1.3"`: the mixer offers no plugin
that says less. The user puts the plugin on a source, a bus or a track, in
as many places as they like. Each block is 480 samples per channel at
48 kHz, 10 ms, and `instance` numbers the place it is for: keep what the
effect remembers, a filter's state or an echo, apart for each, start a
number not seen before from silence, and forget it at `end-audio`. Answer
in order and within the 10 ms a block lasts. The effect delays the sound by
20 ms, and a block that comes back later is heard as it was; the card of the
effect says how many. Settings are the plugin's own: a file in its data
folder.

**A destination.** `stream-start` comes when the user goes live with the channel
on, then the packets, the first a keyframe whose `dts_us` is 0, then
`stream-end`. A new `stream-start` is a new stream, with times from 0 again: the
user stopped the channel and started it, or the plugin was too slow. Sound that
was made a little before the first picture has a negative time. `config` is the
decoder configuration record of the codec (`avcC`, `hvcC`, `av1C`, or the
`AudioSpecificConfig` of AAC). There is one audio track, 0. Read without
waiting for your network: past 256 packets or 16 MiB not read, the channel is
congested and pictures are left out up to the next keyframe. You are given no
stream key and no channel name; keep your own settings in your data folder. The
app shows the channel as live while you take the packets, so tell the user with
a notification when your server refuses them.

**A video filter.** Say `"host_api": "0.1.3"`: the inspector offers no
plugin that says less. The user puts the filter on a source
([ADR-0451](../adr/0451-video-filters-made-by-plugins.md)). `filter-frame`
hands over its picture, before Open Record's own filters, and
`filtered-frame` gives it back at the same size. `instance` numbers the
source: keep what the filter remembers apart for each, and forget it at
`end-filter`. A source has one picture on its way at a time, and the next is
the newest there is then: a filter that takes 30 ms gives about 30 pictures a
second and the source is shown that far behind. A picture that does not change
comes once, so a filter that moves by itself stands still on it. The size may
change from one picture to the next. Give no picture for half a second and the
source is shown without the filter until you do. Only sources whose picture
arrives in memory are filtered, such as a camera or an image: a display or a
window captured on the graphics card is not, and the inspector says so.
Settings are the plugin's
own, as for an audio effect.

**A sound of its own.** `make-sound` (`seq`, `ms`) is answered in order
with `sound-block` (`seq`, `sample_rate`, `channels`, `bytes`) and the
samples: exactly `ms` milliseconds of 32-bit little-endian floats,
channels interleaved, or `bytes` 0 for silence. The rate, 8,000 to 192,000
samples a second, and the channels, 1 to 8, stay the same while the plugin
runs. Two channels are left then right, four add the back left and right,
six are 5.1 (front left and right, centre, low frequencies, back left and
right) and eight are 7.1 (the sides last): Open Record folds them down to
stereo. Of three, five or seven, only the first two are heard. Up to eight
blocks may be asked before the first is answered, and each has
2 seconds; one that comes over 80 ms after it was asked for is late, and
silence is heard in its place. A plugin that owes a late block is asked for
no more until it gives it, so it catches up.

`{"op":"show-text","text"}` is a `request` like the others. An answer
carries the `seq` of what it answers. A picture or a block that was not
asked for, or not of the size asked, stops the plugin. A plugin that
holds `video-source` and only shows a text still answers `draw-frame`,
with `no-frame`.

The host stops a plugin that is silent for 5 seconds after `hello`,
misses a `pong`, sends more than 200 messages in a second, or breaks a
rule; it starts it again after 1, 5 and 30 seconds, and disables it
after a fourth fault within 10 minutes. Texts are 1 to 256 characters
without control characters; storage keys 1 to 64 bytes of `a-z`, `0-9`,
`-`, `_`, `.`, starting with a letter or a digit, not ending with `.`,
and not a Windows device name, with or without an extension (`con`,
`prn`, `aux`, `nul`, `com1` to `com9`, `lpt1` to `lpt9`): `aux` and
`con.json` are `invalid`.

### A component instead of a program

A plugin that needs only `notify`, `storage` and `audio-source` can be a
WebAssembly component (ADR-0311). It runs inside Open Record in a sandbox:
it gets the interfaces its permissions justify and nothing else, so its
user is asked to trust much less. Its manifest has `"kind": "component"` and
`"entry": {"any": "plugin.wasm"}`, one file for every system, and may set
`"limits": {"memory_bytes": 67108864, "call_budget_ms": 50}`.

The world is
[`wit/openrecord-plugin.wit`](../../crates/plugins/wit/openrecord-plugin.wit):

- `init` is called once, then `tick` about once a second;
- `log.write`, always there; `notify.show` with `notify`;
  `storage.store` and `storage.load` with `storage`;
- with `audio-source` the world is `sound-source`, which adds an export:
  `make-sound(ms)` gives the samples per second, the channels and the
  next `ms` milliseconds of samples, or none for silence. The manifest
  then says `"version": 3` and `"host_api": "0.1.2"`.
  [`components/tone.wat`](../../crates/plugins/components/tone.wat) is an
  example: a tone.

There is no protocol to speak: Open Record answers the heartbeats. There
is no WASI, so no file, socket, clock, random number or standard output;
a component that imports WASI (as one built for `wasm32-wasip2` does) is
refused, as is one that imports an interface its manifest asks no
permission for, or one over 8 MiB. A call that outlives `call_budget_ms`,
memory past `memory_bytes` or a trap stops the plugin, which is started
again as a program would be.

The example is
[`components/run_counter.wat`](../../crates/plugins/components/run_counter.wat),
written by hand in the WebAssembly text format and built, packaged,
signed and run by `crates/plugins/tests/component_plugins.rs`. A
component made by a compiler was not tried. A host generated from the
`.wit` file runs the example too (`tests/component_world.rs`), so the two
agree.

## What host API 0.1.4 adds

Say `"version": 6` and `"host_api": "0.1.4"` in `plugin.json`, with the capability
of each thing you use. A plugin that says less is told none of it, and is refused
what it asks. An older Open Record does not install one that says 0.1.4.

| For | Capability | In a script | In Rust | In Go |
|---|---|---|---|---|
| [settings](#numbers-colors-texts-files-and-sounds) | `video-source` | `settings` | `offer_settings` | `Plugin.Settings` |
| [a sound](#a-sound-of-the-mixer) | `audio-analysis` | `host.listen`, `spectrum` | `listen`, `Event::Spectrum` | `Host.Listen`, `Spectrum` |
| [what plays](#what-the-computer-plays) | `media-session` | `nowPlaying` | `Event::NowPlaying` | `NowPlaying` |
| [actions](#actions-with-a-shortcut) | `hotkeys` | `actions` or `host.offerActions`, `action` | `offer_actions`, `Event::Action` | `Host.OfferActions`, `Action` |
| [scenes](#the-scene-on-air) | `read-scenes` | `scenes` | `Event::Scenes` | `Scenes` |
| [inputs](#the-keyboard-the-mouse-and-the-gamepads) | `input-events` | no | `watch_inputs`, `Event::Inputs`, `Event::InputsPaused` | `Host.WatchInputs`, `Inputs`, `InputsPaused` |

A test loads each JavaScript example below and calls it with one of each event.

### Numbers, colors, texts, files and sounds

Beside `choice`, `toggle` and `picture`
([ADR-0468](../adr/0468-controls-of-plugin-settings.md)):

| `type` | Fields | Value |
|---|---|---|
| `number` | `min`, `max`, `step`, `default` | in decimal, such as `12.5` |
| `color` | `default`: `#rrggbbaa`, or `#rrggbb` | `#rrggbbaa` |
| `text` | `default`, `max_chars` (1 to 1,024) | the text, on one line |
| `file` | `extensions`: 1 to 8 ends of name, in lower case, such as `json` | a file in the data folder, such as `files/1f…c.json`, or empty; 16 MiB at most |
| `sound` | none; needs `audio-analysis` | for `listen` only; empty for the whole mix |

The first four take `"only_when": ["key", "value"]`: they are shown only while a
setting before them has that value. You are given the value of a hidden one all the
same. In JavaScript write `maxChars` and `onlyWhen`. A file is a copy of the user's,
chosen by the end of its name: check what is in it. A script reads no file.

The user sets them in the source inspector: a slider with a field, a color with its
sliders, a text and so on.

**A source keeps its picture number.** For a plugin that says 0.1.4,
`picture-settings` comes again with the same number when the user changes something,
30 times a second at most, and the last values always. Draw the next picture with
them and keep what you count for that picture. Two sources with the same values may
have one number until one of them changes.

```js
import { definePlugin } from "openrecord";

const WIDTH = 320, HEIGHT = 24;
const drawn = new Map();

const pixel = (color) => {
  const [r, g, b, a] = [1, 3, 5, 7].map((at) => parseInt(color.slice(at, at + 2), 16));
  return ((a << 24) | (b << 16) | (g << 8) | r) >>> 0;
};

export default definePlugin({
  settings: [
    { type: "number", key: "level", label: { en: "Level", fr: "Niveau" }, min: 0, max: 100, step: 1, default: 40 },
    { type: "color", key: "color", label: { en: "Color", fr: "Couleur" }, default: "#7c3aedff" },
    { type: "toggle", key: "back", label: { en: "Background", fr: "Fond" }, default: false },
    { type: "color", key: "back-color", label: { en: "Background color", fr: "Couleur du fond" }, default: "#00000080", onlyWhen: ["back", "true"] },
  ],
  draw(host, { picture, settings }) {
    const now = JSON.stringify(settings);
    if (drawn.get(picture) === now) return; // Nothing changed.
    drawn.set(picture, now);
    const row = new Uint32Array(WIDTH);
    if (settings.back === "true") row.fill(pixel(settings["back-color"]));
    row.fill(pixel(settings.color), 0, Math.round((WIDTH * Number(settings.level)) / 100));
    const pixels = new Uint32Array(WIDTH * HEIGHT);
    for (let y = 0; y < HEIGHT; y++) pixels.set(row, y * WIDTH);
    return { width: WIDTH, height: HEIGHT, rgba: new Uint8Array(pixels.buffer) };
  },
  pictureEnd(host, picture) {
    drawn.delete(picture);
  },
});
```

### A sound of the mixer

[Listening to a sound](#pictures-sound-and-streams) says what the numbers are. The
user picks the sound in a setting of the type `sound`.

```js
import { definePlugin } from "openrecord";

let heard, asked;

export default definePlugin({
  settings: [{ type: "sound", key: "sound", label: { en: "Sound", fr: "Son" } }],
  spectrum(host, now) {
    heard = now;
  },
  draw(host, { settings }) {
    if (asked !== settings.sound) {
      asked = settings.sound;
      host.listen(0, { sound: asked, bands: 32, perSecond: 30 });
    }
    if (!heard) return;
    const width = 32 * 4, height = 64;
    const pixels = new Uint32Array(width * height);
    for (let band = 0; band < 32; band++) {
      const top = height - Math.round(((heard.bands[band] ?? 0) / 65535) * height);
      for (let y = top; y < height; y++) pixels.fill(0xffffffff, y * width + band * 4, y * width + band * 4 + 3);
    }
    heard = undefined;
    return { width, height, rgba: new Uint8Array(pixels.buffer) };
  },
});
```

### What the computer plays

Told when it changes, not as time goes by: count from `positionMs`, true at `atUs`
on the clock of `draw`, while it plays. Any text may be empty, and a length of 0 is
not known. The picture of the album, PNG or JPEG, comes once for each piece.
Windows and Linux only ([ADR-0460](../adr/0460-what-the-computer-plays-for-plugins.md)).

```js
import { definePlugin } from "openrecord";

let line = "";

export default definePlugin({
  nowPlaying(host, { playing }) {
    line = playing?.playing ? [playing.title, playing.artist].filter(Boolean).join(" - ") : "";
  },
  draw() {
    return line;
  },
});
```

### Actions with a shortcut

You offer actions, 16 at most; the user gives each a shortcut in Settings > Hotkeys,
or presses its button in the menu of the source. None has a shortcut at first, and
you are told no key ([ADR-0462](../adr/0462-actions-and-scenes-for-plugins.md)).
A script whose actions never change lists them in `actions`, as its `settings`.
`host.offerActions` replaces them, once a second at most.

```js
import { definePlugin } from "openrecord";

let count = 0;

export default definePlugin({
  start(host) {
    host.offerActions([
      { id: "add", label: { en: "Add one", fr: "Ajouter un" } },
      { id: "reset", label: { en: "Start again", fr: "Recommencer" } },
    ]);
  },
  action(host, id) {
    count = id === "add" ? count + 1 : 0;
  },
  draw() {
    return `Deaths: ${count}`;
  },
});
```

### The scene on air

The names of the scenes and the one on air on the PC canvas, first and when they
change.

```js
import { definePlugin } from "openrecord";

let shown = "";

export default definePlugin({
  scenes(host, { active, names }) {
    shown = active ? `${active} (${names.indexOf(active) + 1} of ${names.length})` : "";
  },
  draw() {
    return shown;
  },
});
```

### The keyboard, the mouse and the gamepads

For programs only: scripts and components are refused `input-events`
([ADR-0461](../adr/0461-inputs-shown-by-plugins.md)). You are told what is pressed
while a source of yours is shown, by the place of the key and not by what it writes.
The user sees that you are, and can stop it. After `InputsPaused(true)`, let go of
every key you show. Windows only.

```rust
use openrecord_plugin_kit::protocol::Input;
use openrecord_plugin_kit::sdk::{Event, PluginSession, SdkError};

fn main() -> Result<(), SdkError> {
    let (input, output) = (std::io::stdin().lock(), std::io::stdout().lock());
    let mut session = PluginSession::connect(input, output, "org.example.keys", "1.0.0")?;
    session.watch_inputs(true, false, false)?;
    let mut held = Vec::new();
    loop {
        match session.next_event()? {
            Event::Inputs { events, .. } => {
                for event in events {
                    if let Input::Key { code, down } = event {
                        held.retain(|key| *key != code);
                        if down {
                            held.push(code);
                        }
                    }
                }
            }
            Event::InputsPaused(true) => held.clear(),
            Event::Draw(draw) => {
                session.no_frame(draw)?;
                continue;
            }
            Event::Shutdown | Event::Closed => return Ok(()),
            _ => continue,
        }
        session.show_text(&held.join(" + "))?;
    }
}
```

## The package

A package is a folder, which can also travel as
[one file](#one-file-for-your-users):

```text
notes/
  openrecord-plugin.json   the manifest
  openrecord-plugin.sig    the signature, 96 bytes
  bin/notes.exe            every file the manifest lists, nothing else
```

The manifest, format 1 (`docs/architecture/plugins.md` section 2):

```json
{
  "format": "openrecord.plugin",
  "version": 1,
  "id": "org.example.notes",
  "name": "Notes",
  "plugin_version": "1.0.0",
  "publisher": "Example",
  "license": "MIT",
  "kind": "media-process",
  "host_api": "0.1.0",
  "capabilities": ["notify", {"storage": {"quota_bytes": 65536}}],
  "entry": {"windows-x86_64": "bin/notes.exe"},
  "files": [
    {"path": "bin/notes.exe", "size": 412345, "sha256": "<64 hex digits>"}
  ]
}
```

A manifest that asks for `stream-output` says `"version": 2`, a
component's that asks for `audio-source` `"version": 3`, one that asks for
`read-viewers` `"version": 4`, a script's `"version": 5`, and one that asks for
`audio-analysis` `"version": 6`; every other one
stays in format 1, which older versions of Open Record read too.

The host refuses a package with a file or folder the manifest does not
list, a link, a listed file missing or of another size or SHA-256, more
than 256 MiB in all, a manifest over 64 KiB, or an entry for another
system.

[`or plugin pack`](#start-with-the-or-command) writes it for you, as one file,
from `plugin.json`: the manifest without its `entry` and `files`.
`openrecord-plugin-pack` writes the folder itself, from the same file and one
program per system, for a compiled plugin:

```sh
openrecord-plugin-pack new-key "$HOME/publisher.seed"
openrecord-plugin-pack pack plugin.json "$HOME/publisher.seed" package target/release/notes.exe
openrecord-plugin-pack pack plugin.json "$HOME/publisher.seed" package windows-x86_64=win/notes.exe linux-x86_64=linux/notes
openrecord-plugin-pack pack plugin.json "$HOME/publisher.seed" package counter.wasm
```

`publisher.seed` is your secret key: whoever has it can sign plugins as
you. Keep it outside your plugin's folder, as here, and never commit it;
the templates' `.gitignore` leaves out `*.seed` in case one lands there.

The last line packages a component, whose `plugin.json` has `"kind":
"component"`: one binary file, for every system. The tool works for a
plugin in any language. It hashes the programs, checks the manifest, and a
component's imports and exports, as Open Record will, and signs; it never
writes over a key or a package. It is a binary of `crates/plugins`
(`cargo build --release -p openrecord-plugins --bin openrecord-plugin-pack`);
from Rust, `openrecord_plugins::pack::pack` does the same, and
`openrecord_plugins::pack::pack_script` packages a script from its files.

### One file for your users

`or plugin pack` makes this file. From a folder made by the other tool,

```sh
openrecord-plugin-pack one-file package org.example.notes-1.0.0.orplugin
```

writes the signed folder `package` as one file, which users pick in
Settings > Plugins without extracting it (ADR-0346). Name it
`<id>-<version>.orplugin`. It is an uncompressed tar archive with the
manifest first, the signature second, then the files in the manifest's
order, and `tar -tvf` lists it. Open Record reads only the exact form the
tool writes, so make it with the tool, not with `tar`. The signature is the
folder's: nothing is signed again. A file name over 100 bytes, or a folder
path over 155, does not fit.

A list of version 2 gives the address of this file; one of version 1 serves
the folder ([The registry](#the-registry)).

## Signing and trust

`openrecord-plugin.sig` holds a 64-byte Ed25519 signature (RFC 8032)
then the 32-byte public key. What is signed is the ASCII text
`openrecord-plugin-manifest-v1`, a zero byte, then the exact bytes of
`openrecord-plugin.json`. The manifest hashes every file, so the
signature covers the whole package. Keep the 32-byte secret seed that
`or plugin key` wrote offline, and keep a copy: whoever trusts your key has to
trust another if you lose it. Your users need the public key it printed.

The user decides whom to trust in `plugin-trust.json`, in the
`plugins` folder of the settings folder (**Open plugins folder**, in Settings >
Plugins, opens it):

```json
{
  "format": "openrecord.plugin-trust",
  "version": 1,
  "registry": {"url": "https://plugins.example.org/v1/", "keys": ["<64 hex>"]},
  "publishers": [
    {"name": "Example", "key": "<64 hex>", "id_prefix": "org.example."}
  ]
}
```

A publisher key signs only packages whose identifier starts with its
`id_prefix`; a registry key signs only the index. Without `registry`, Open
Record uses its own, <https://openrecord.studio/plugins/>.

A package nobody vouches for, unsigned or signed with an unknown key, installs
after a warning and a box to tick (ADR-0448). It is refused when its signature
does not match, or when the registry gives its identifier to another key.

To try yours, add its folder to the Marketplace:

```
or plugin add ./my-plugin
```

## The registry

A registry publishes `index.json`, signed like a manifest but with the
text `openrecord-plugin-index-v1`, in `index.sig`:

```json
{
  "format": "openrecord.plugin-index",
  "version": 2,
  "sequence": 12,
  "expires": <a time still to come>,
  "plugins": [
    {
      "id": "org.example.notes",
      "publisher_key": "<64 hex>",
      "name": "Notes",
      "publisher": "Example",
      "summary": "Notes beside the preview.",
      "category": "widget",
      "versions": [
        {
          "version": "1.0.0",
          "manifest_sha256": "<64 hex>",
          "revoked": false,
          "asks": ["notify", "storage"],
          "file": {
            "url": "https://github.com/example/notes/releases/download/v1.0.0/notes.orplugin",
            "size": 48128,
            "sha256": "<64 hex>"
          }
        }
      ]
    }
  ]
}
```

`sequence` only grows and `expires` is in seconds since 1970 (UTC), a
whole number: an older, replayed or expired index is refused, so sign a
new one before that time. A version the index lists with
its manifest's SHA-256, signed by the publisher key it names, installs
as "from the registry"; a revoked version is refused and, at the next
refresh, disabled where installed.

`name`, `publisher`, `summary` and `category` (`source`, `audio-effect`,
`widget`, `destination` or `theme`) are what the Marketplace shows and
searches; each is optional, and they grant nothing. `local_summary` gives the
summary for a language, and `asks` the permissions shown before the download.
A version without `file` is not offered, and stays good where it is installed.
Fields a build does not know are passed over.

A registry is a plain folder served over HTTPS at the address the trust
file gives (ADR-0320): `index.json` and `index.sig` at its root. An index of
version 1 has no `file`: each package folder is then at
`packages/<id>/<version>/`. Only the download of a `file` follows a redirect.
The same folder on a disk is a mirror (`FolderRegistry`).

## List your plugin on the site

<https://openrecord.studio/plugins/> lists plugins whose files stay on GitHub
(ADR-0447). To submit yours, publish a release of your public repository with
two files, then paste the address of the release in the form:

1. the package as [one file](#one-file-for-your-users);
2. `openrecord-listing.json`:

```json
{
  "title": "Notes",
  "author": "Example",
  "description": "Notes beside the preview.",
  "local_description": {
    "fr-FR": "Des notes à côté de l'aperçu.",
    "en-EN": "Notes beside the preview."
  },
  "logo": "https://example.org/logo.png",
  "banner": "https://example.org/banner.png",
  "image": ["https://example.org/image1.png"],
  "contact": "contact@example.org",
  "file": "org.example.notes-1.0.0.orplugin"
}
```

| Field | What it is |
|---|---|
| `title`, `author` | up to 80 characters |
| `description` | the text for everyone, up to 300 characters |
| `local_description` | the same text for a language; optional |
| `logo` | a square picture |
| `banner`, `image` | a wide picture, and up to 6 others; optional |
| `contact` | an email address for the review, never shown |
| `file` | the name of the `.orplugin` file in the release |

Pictures are PNG, JPEG or WebP, 2 MB each at most, at a direct `https`
address. The site copies them.

The site checks the signature and every file, then a person reviews the
listing. The first version accepted ties the identifier to your key and your
repository: a later version needs the same two and a higher number. Do not
replace the file in a release once it is accepted: the site then withdraws
it. Publish a new version instead.

An accepted version is signed into the list the Marketplace reads (ADR-0448):
users install it there, without your key.

## Install, update, roll back, uninstall

`openrecord_plugins::host::PackageHost` implements the application's
`PluginHostPort`, which `PluginCatalog` drives:

- **inspect** runs every check on the package where it is and writes
  nothing: what Settings > Plugins shows before the user allows it
  (ADR-0290). It takes the folder or its `openrecord-plugin.json`;
- **review** checks the package and copies it into staging, hashing as
  it copies; nothing is installed;
- **install** needs every capability granted, installs disabled, and an
  update keeps the version it replaces for a rollback;
- **enable** hashes the installed files and checks the signature again,
  then starts the process; a changed file refuses the start;
- **roll back** returns to the kept version; **uninstall** removes the
  versions and keeps the data folder unless asked;
- **offline**, installed plugins run and folder installs work; registry
  actions fail and change nothing.

## Depending on the SDK

```toml
[dependencies]
openrecord-plugin-kit = { git = "https://github.com/BuuDevOff/OpenRecord" }
```

`openrecord_plugin_kit::sdk` is the session and its events,
`openrecord_plugin_kit::protocol` the messages. The kit builds `serde`,
`serde_json` and `thiserror`, and nothing of the host
([ADR-0456](../adr/0456-a-small-crate-for-plugins.md)). It is not on crates.io.
Your `Cargo.lock` keeps the version you built with until you run `cargo update`.

A plugin that depends on `openrecord-plugins` still builds: the same types are at
the same paths there, with the host and Wasmtime. To leave them, change the
name in `Cargo.toml` and `openrecord_plugins` to `openrecord_plugin_kit` in the
code. Keep `openrecord-plugins` in `[dev-dependencies]` for tests that run the
plugin in the host.

A plugin does not have to use either: the protocol above is all that ties it to
Open Record.
