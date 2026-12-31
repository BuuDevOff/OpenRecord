---@meta openrecord

-- What Open Record offers to a plugin that is a Lua file, for editors with
-- the Lua language server (LuaLS). Host API 0.1.4. Put this file in your
-- project; it is not needed in the package, and never run.
--
-- A script has Lua 5.4 with `string`, `table`, `math`, `utf8`, `coroutine` and
-- `os.time`, `os.clock`, `os.date` and `os.difftime`. `require("lib.colors")`
-- reads `lib/colors.lua` of the package. `print` writes to the plugin's log.

---A plugin: the table its entry returns. Every function is optional, and
---called one at a time. One call lasts at most 1 second.
---@class openrecord.Plugin
---@field settings? openrecord.Setting[] What the user can set on each source that shows the plugin. Needs `video-source`.
---@field start? fun(host: openrecord.Host) Called once, first.
---@field tick? fun(host: openrecord.Host) Called about once a second.
---@field draw? fun(host: openrecord.Host, ask: openrecord.DrawAsk): (string|openrecord.Picture|nil) Draw a picture. A string is a text of at most 1,024 characters, drawn by Open Record, the same in every source; nil is no change. While a text is shown, called about once a second. Needs `video-source`.
---@field picture_end? fun(host: openrecord.Host, picture: integer) No source shows this picture any more.
---@field audio? fun(host: openrecord.Host, block: openrecord.AudioBlock) Change the samples of `block` in place. Needs `audio-effect`.
---@field audio_end? fun(host: openrecord.Host, instance: integer) This place of the mixer is gone: forget what you kept of it.
---@field sound? fun(host: openrecord.Host, ask: openrecord.SoundAsk): openrecord.Sound? Make the next sound; nil is silence. Needs `audio-source`.
---@field filter? fun(host: openrecord.Host, picture: openrecord.FilterPicture) Change the pixels of `picture` in place. Needs `video-filter`.
---@field filter_end? fun(host: openrecord.Host, instance: integer) This source is not filtered any more: forget what you kept of it.
---@field viewers? fun(host: openrecord.Host, platforms: openrecord.Audience[]) How many people watch, when it changed. Needs `read-viewers`.
---@field spectrum? fun(host: openrecord.Host, heard: openrecord.Spectrum) What was heard of a sound asked for with `host.listen`. Not called while it is silent, but once as it falls silent. Needs `audio-analysis`.
---@field stream_start? fun(host: openrecord.Host, stream: openrecord.Stream) A stream starts. Needs `stream-output`.
---@field packet? fun(host: openrecord.Host, packet: openrecord.Packet) One encoded packet of the stream.
---@field stream_end? fun(host: openrecord.Host) The stream ended.
---@field now_playing? fun(host: openrecord.Host, now: openrecord.NowPlaying) What the computer plays, when it changed. Needs `media-session`.
---@field inputs? fun(host: openrecord.Host, inputs: openrecord.Inputs) What the user did, of what was asked for with `host.watch_inputs`. Needs `input-events`.
---@field inputs_paused? fun(host: openrecord.Host, paused: boolean) Nothing is told until it is called again with false: let go of every key shown.
---@field action? fun(host: openrecord.Host, id: string) The user asked for an action offered with `host.offer_actions`. Needs `hotkeys`.
---@field scenes? fun(host: openrecord.Host, scenes: openrecord.Scenes) The scene on air, first and when it changes. Needs `read-scenes`.
---@field stop? fun(host: openrecord.Host) The last call. `notify` and `store` raise an error here: Open Record no longer answers.

---What a script may ask of Open Record. Called with a dot: `host.notify("Hi")`.
---@class openrecord.Host
---@field plugin_id string The plugin's identifier.
---@field version string The plugin's version.
---@field notify fun(text: string): boolean Show a notification of at most 256 characters, on one line. False when it is refused; the log says why. Needs `notify`.
---@field store fun(key: string, value: string): boolean Keep a text under a key of `a-z`, `0-9`, `-`, `_` and `.`, for the next runs too. False when it is refused. Needs `storage`.
---@field load fun(key: string): string? What was stored under `key`.
---@field listen fun(listener: integer, wanted?: openrecord.Listen): boolean Listen to a sound of the mixer as number `listener`, 0 to 7, or change what is asked of it. False when it is refused; the log says why. Needs `audio-analysis`.
---@field stop_listening fun(listener: integer): boolean Stop listening.
---@field log fun(...: any) Write a log line, as `print` does.
---@field holds fun(capability: openrecord.Capability): boolean Whether the plugin holds a permission.
---@field read_text fun(path: string): string A text file of the plugin's own package. An error when it is not there.
---@field read_bytes fun(path: string): string A file of the plugin's own package. An error when it is not there.
---@field pixels fun(width: integer, height: integer): openrecord.Pixels New pixels, all 0, for `width` x `height`. Keep them to draw again rather than make new ones each time.
---@field samples fun(count: integer): openrecord.Samples New samples, all 0: count those of every channel.
---@field recolor fun(picture: {rgba: openrecord.Pixels}, tables: openrecord.ColorTables) Replace each value of a picture by the one its channel's table gives, much faster than a loop.
---@field color_matrix fun(picture: {rgba: openrecord.Pixels}, matrix: number[]) Mix the colors of a picture, much faster than a loop. 12 numbers: for each of red, green and blue, how much of red, green and blue it takes, and what is added, from 0 to 255.
---@field watch_inputs fun(wanted: {keyboard?: boolean, mouse?: boolean, gamepads?: boolean}): boolean Be told of these kinds of inputs, and of no other. None stops it. Needs `input-events`.
---@field offer_actions fun(actions: openrecord.OfferedAction[]): boolean Let the user give each action a shortcut: at most 16. False when it is refused; the log says why. Needs `hotkeys`.

---Each table has 256 numbers, the first for the value 0. A channel without one stays.
---@class openrecord.ColorTables
---@field red? number[]
---@field green? number[]
---@field blue? number[]
---@field alpha? number[]

---A permission, as in `plugin.json`.
---@alias openrecord.Capability "notify"|"storage"|"video-source"|"audio-source"|"audio-effect"|"video-filter"|"stream-output"|"read-viewers"|"audio-analysis"|"media-session"|"input-events"|"hotkeys"|"read-scenes"

---A text, in English, or one for each language, English at least: `{ en = "Side", fr = "Côté" }`.
---@alias openrecord.Label string|table<string, string>

---Something the user can set. Its value reaches `draw` as a text. The kinds after
---"picture" need `"host_api": "0.1.4"` in `plugin.json`: a source then keeps its
---picture number while its settings change.
---@class openrecord.Setting
---@field type "choice"|"toggle"|"picture"|"number"|"color"|"text"|"file"|"sound"
---@field key string
---@field label openrecord.Label
---@field options? {value: string, label: openrecord.Label}[] For a choice.
---@field default? string|boolean|number The value of an option for a choice, a boolean for a toggle, a number, a color such as "#rrggbbaa", or a text.
---@field min? number For a number, whose value is in decimal: `tonumber` reads it.
---@field max? number
---@field step? number
---@field max_chars? integer For a text, on one line: 1 to 1,024.
---@field extensions? string[] For a file: the ends of name taken, in lower case. A script reads no file: this kind is for programs.
---@field only_when? {[1]: string, [2]: string} Show it only while the setting of this key, before it in the list, has this value: `{ "key", "value" }`. Not for a choice, a toggle, a picture nor a sound.

---Something the user can ask of the plugin, by a shortcut of their choice.
---@class openrecord.OfferedAction
---@field id string What `action` is given: `a-z`, `0-9`, `-` and `_`.
---@field label openrecord.Label

---What the computer plays.
---@class openrecord.NowPlaying
---@field playing? openrecord.Playing Nil when nothing plays.
---@field art openrecord.Pixels The bytes of the picture of the album, PNG or JPEG: `art:read()` gives them as a string. Empty without one, or when it is the one given last.

---A text is empty when it is not known.
---@class openrecord.Playing
---@field player string
---@field title string
---@field artist string
---@field album string
---@field playing boolean Whether it plays, rather than being paused.
---@field position_ms integer Where it was at `at_us`, in milliseconds.
---@field duration_ms integer 0 when it is not known.
---@field at_us integer When `position_ms` was true, on the clock of `DrawAsk`.

---What the user did, in order.
---@class openrecord.Inputs
---@field time_us integer When, on the clock of `DrawAsk`.
---@field events (openrecord.KeyInput|openrecord.ButtonInput|openrecord.MoveInput|openrecord.WheelInput|openrecord.PadButtonInput|openrecord.PadAxisInput)[]

---A key, by its place on the keyboard: `KeyA`, `Digit1`, `ShiftLeft`.
---@class openrecord.KeyInput
---@field what "key"
---@field code string
---@field down boolean

---A button of the mouse: 1 left, 2 right, 3 middle, 4 back, 5 forward.
---@class openrecord.ButtonInput
---@field what "button"
---@field button integer
---@field down boolean

---How far the mouse moved, to the right and down.
---@class openrecord.MoveInput
---@field what "move"
---@field dx integer
---@field dy integer

---The wheel, down, 120 for a step.
---@class openrecord.WheelInput
---@field what "wheel"
---@field dy integer

---`south`, `east`, `west`, `north`, `l1`, `r1`, `l3`, `r3`, `select`, `start`, `guide`, `up`, `down`, `left` or `right`.
---@class openrecord.PadButtonInput
---@field what "pad-button"
---@field pad integer Which gamepad, from 0.
---@field button string
---@field down boolean

---`lx`, `ly`, `rx`, `ry`, from -32767 to 32767, right and down are more; `l2` and `r2` from 0.
---@class openrecord.PadAxisInput
---@field what "pad-axis"
---@field pad integer Which gamepad, from 0.
---@field axis string
---@field value integer

---The scenes of the user, by name.
---@class openrecord.Scenes
---@field active? string The one on air, when there is one.
---@field names string[]

---Bytes of a picture, from place 1: 4 a pixel, red, green, blue and straight
---alpha, row after row from the top. A value set is rounded and held to 0 to 255.
---@class openrecord.Pixels
---@field [integer] number
---@field fill fun(self: openrecord.Pixels, bytes: string, from?: integer, to?: integer) Repeat `bytes` from one place to another, both counted.
---@field read fun(self: openrecord.Pixels, from?: integer, to?: integer): string The bytes from one place to another, both counted.
---@field write fun(self: openrecord.Pixels, at: integer, bytes: string) Put `bytes` from the place `at` on.
---@operator len: integer

---Samples of sound, from place 1, the channels interleaved: from -1 to 1 at full scale.
---@class openrecord.Samples
---@field [integer] number
---@field gain fun(self: openrecord.Samples, factor: number) Multiply every sample.
---@operator len: integer

---The picture to draw.
---@class openrecord.DrawAsk
---@field picture integer Which picture: each set of settings has its own number. 0 has none.
---@field time_us integer The time the picture is for, in microseconds. It only goes forward.
---@field settings table<string, string> What the user set, by key: `"true"` or `"false"` for a toggle.

---A picture of at most 3,840 by 2,160 pixels.
---@class openrecord.Picture
---@field width integer
---@field height integer
---@field rgba openrecord.Pixels|string From `host.pixels`, or a string of as many bytes.

---A block of sound. Its samples are only there until `audio` returns.
---@class openrecord.AudioBlock
---@field instance integer The place of the mixer: keep what you remember of each apart.
---@field sample_rate integer Samples per second.
---@field channels integer Channels, interleaved in `samples`.
---@field samples openrecord.Samples Change them in place.

---The sound to make.
---@class openrecord.SoundAsk
---@field ms integer Milliseconds of it.

---Exactly the milliseconds asked for.
---@class openrecord.Sound
---@field sample_rate integer 48,000, or another rate from 8,000 to 192,000.
---@field channels integer 1 to 8, interleaved in `samples`.
---@field samples openrecord.Samples|number[]

---A picture to filter. Its pixels are only there until `filter` returns.
---@class openrecord.FilterPicture
---@field instance integer The source: keep what you remember of each apart.
---@field time_us integer When it was taken, in microseconds. It only goes forward.
---@field width integer
---@field height integer
---@field rgba openrecord.Pixels Change them in place, or put as many in their place.

---The viewers of one platform.
---@class openrecord.Audience
---@field platform string `twitch`, `youtube`, `kick` and so on.
---@field state "live"|"offline"|"unknown"
---@field viewers? integer Only when it is `live`.

---What to listen to.
---@class openrecord.Listen
---@field sound? string The value of a setting of the type `sound`; the whole mix without one.
---@field bands? integer Bands for each side, 0 to 128, from 20 Hz to 20 kHz; 0 without it.
---@field wave? integer Points of the wave, 0 to 512; 0 without it.
---@field per_second? integer Times a second at most, 1 to 60; 30 without it.

---What was heard: numbers from 0 to 65535, never the sound itself.
---@class openrecord.Spectrum
---@field listener integer The number given to `host.listen`.
---@field time_us integer When it was heard, on the clock of `draw`.
---@field peak integer[] The highest sample of the left and of the right, 65535 for full scale.
---@field rms integer[] The level (RMS) of the left and of the right.
---@field bands integer[] The bands of the left, low to high, then of the right: 0 for -90 dBFS, 65535 for full scale.
---@field wave integer[] The wave, both sides mixed: 32768 is silence.

---The tracks of a stream.
---@class openrecord.Stream
---@field video openrecord.VideoTrack
---@field audio openrecord.AudioTrack[]

---@class openrecord.VideoTrack
---@field codec string `h264`, `hevc` or `av1`.
---@field width integer
---@field height integer
---@field fps_num integer Pictures a second: `fps_num / fps_den`.
---@field fps_den integer
---@field framing string `annex-b`, `length-prefixed-4` or `obu`.
---@field config string The codec's configuration record, in hexadecimal.

---@class openrecord.AudioTrack
---@field codec string
---@field sample_rate integer
---@field channels integer
---@field config string The codec's configuration, in hexadecimal.

---One encoded packet. Its data is only there until `packet` returns.
---@class openrecord.Packet
---@field audio_track? integer The audio track it belongs to; nil for the video.
---@field pts_us integer When it is shown, in microseconds of the stream.
---@field dts_us integer When it is decoded.
---@field keyframe boolean
---@field data openrecord.Pixels Its bytes: `data:read()` gives them as a string.
