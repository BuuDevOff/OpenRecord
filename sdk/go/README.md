# Go kit for Open Record plugins

A plugin is a program that Open Record starts and talks to on its standard
input and output. This package speaks that protocol, so a plugin in Go is a
struct of handlers. It uses the standard library only and needs Go 1.24 or
later.

```go
package main

import (
	"log"

	openrecord "github.com/BuuDevOff/OpenRecord/sdk/go"
)

func main() {
	err := openrecord.Run(openrecord.Plugin{
		ID:      "org.example.half",
		Version: "1.0.0",
		Audio: func(host *openrecord.Host, block *openrecord.Block) error {
			for i := range block.Samples {
				block.Samples[i] *= 0.5
			}
			return nil
		},
	})
	if err != nil {
		log.Fatal(err)
	}
}
```

`ID` and `Version` are the ones of `plugin.json`: Open Record stops a plugin
whose two do not agree.

## Start from a template

[`templates/plugins/go`](../../templates/plugins/go) holds a widget, an audio
effect and a video filter, each with its `plugin.json` and the commands that
build, package and sign it. In a project of its own:

```sh
go get github.com/BuuDevOff/OpenRecord/sdk/go@main
```

## The handlers

Every handler may be left out. Each needs a permission in `plugin.json`, and
some a `host_api`.

| Handler | Called | Permission | `host_api` |
|---|---|---|---|
| `Start(host)` | once, first | none | |
| `Tick(host)` | about once a second | none | |
| `Draw(host, ask)` | for a picture; returns it, or `nil` when it did not change | `video-source` | 0.1.1 |
| `PictureEnd(host, picture)` | when no source shows that picture any more | `video-source` | 0.1.3 |
| `Audio(host, block)` | with a block of sound, to change in place | `audio-effect` | 0.1.3 |
| `AudioEnd(host, instance)` | when that place of the mixer is gone | `audio-effect` | 0.1.3 |
| `Sound(host, ask)` | for the next `ask.Ms` milliseconds of the plugin's sound; no samples is silence | `audio-source` | 0.1.2 |
| `Filter(host, frame)` | with a picture of a source, to change in place | `video-filter` | 0.1.3 |
| `FilterEnd(host, instance)` | when that source is not filtered any more | `video-filter` | 0.1.3 |
| `Viewers(host, platforms)` | with how many people watch, when it changes | `read-viewers` | 0.1.3 |
| `StreamStart(host, stream)`, `Packet(host, packet)`, `StreamEnd(host)` | with the encoded stream | `stream-output` | 0.1.1 |
| `Spectrum(host, heard)` | with what was heard of a sound asked for with `Listen` | `audio-analysis` | 0.1.4 |
| `NowPlaying(host, playing, art)` | with what the computer plays, when it changes | `media-session` | 0.1.4 |
| `Inputs(host, at, inputs)`, `InputsPaused(host, paused)` | with what the user does with the keyboard, the mouse and the gamepads | `input-events` | 0.1.4 |
| `Action(host, id)` | for an action offered with `OfferActions` | `hotkeys` | 0.1.4 |
| `Scenes(host, active, names)` | with the scenes, first and when they change | `read-scenes` | 0.1.4 |
| `Stop(host)` | last; about a tenth of a second to end | none | |

They run one at a time, in order, so what they share needs no lock.
Heartbeats are answered meanwhile. A picture, a block or a filtered picture
not given back within 2 seconds still stops the plugin: longer work belongs in
a goroutine of yours.

A block, a frame and a packet are used again for the next call. Copy what you
keep. `Packet` must not wait for a network: once 256 packets or 16 MiB wait for
it, nothing more is read until it took some, heartbeats included.

A handler that returns an error does not stop the plugin: the error goes to
the log, and Open Record gets the sound or the picture as it stands, no new
picture, or silence. An error from `Start` and a panic do stop it, and Open
Record starts it again.

## What a plugin can ask

`host` is safe to use from any goroutine.

| Method | What it does | Permission |
|---|---|---|
| `Notify(text)` | shows a notification, 10 a minute at most | `notify` |
| `Store(key, value)` | keeps a value in the plugin's storage | `storage` |
| `ShowText(text)` | shows a text that Open Record draws in place of the plugin's pictures; an empty one brings them back | `video-source` |
| `OfferSettings(settings)` | replaces what `Plugin.Settings` offers | `video-source` |
| `Listen(listener, wanted)`, `StopListening(listener)` | listens to a sound of the mixer | `audio-analysis` |
| `WatchInputs(keyboard, mouse, gamepads)` | asks to be told what the user does | `input-events` |
| `OfferActions(actions)` | lets the user give each action a shortcut | `hotkeys` |
| `Log(text)` | writes a line, kept in developer mode only, 60 a minute at most | none |
| `Holds(name)`, `Granted()` | tell the permissions the user gave | none |

A refusal is an error to compare: `errors.Is(err, openrecord.ErrNotGranted)`,
`ErrOverQuota`, `ErrInvalid` or `ErrFailed`. Once the plugin is being stopped,
requests return `ErrStopped`. Protocol 1 stores values and does not read them
back: a plugin that needs its own keeps a file in its working folder.

## Settings of a source

```go
Settings: []openrecord.Setting{
	openrecord.Toggle{
		Key:     "seconds",
		Label:   openrecord.Label{"en": "Show the seconds", "fr": "Afficher les secondes"},
		Default: true,
	},
},
Draw: func(host *openrecord.Host, ask openrecord.Ask) (*openrecord.Picture, error) {
	return clock.Draw(ask.Time, ask.Settings.On("seconds")), nil
},
```

`Choice` and `Image` need host API 0.1.3 too. `Slider`, `Color`, `Text`, `File`
and `SoundPick` need 0.1.4; the first four take an `OnlyWhen`. Read them with
`ask.Settings.Number(key)` and `ask.Settings.Color(key)`, the others as they are.

Sources with other values ask for another `ask.Picture`. For a plugin that says
0.1.4, a source keeps its number while the user changes its settings.

## Printing

Standard output carries the protocol. The kit keeps it for itself and points
`os.Stdout` at standard error, so `fmt.Println` breaks nothing; Open Record
drops standard error, so use `host.Log`.

## Memory

A plugin may use 64 MiB unless its `plugin.json` says more, up to 512 MiB:
`"limits": {"memory_bytes": 134217728}`. On Linux a Go program that filters
pictures of 1920 x 1080 does not fit in 64 MiB, and does in 128.

The protocol, the package and the signature are in
[`docs/guide/plugin-sdk.md`](../../docs/guide/plugin-sdk.md).
