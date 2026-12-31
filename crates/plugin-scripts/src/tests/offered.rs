//! `sdk/js/openrecord.d.ts` and `sdk/lua/openrecord.lua` against what each
//! engine really gives a script: the same names, no more and no less.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use openrecord_plugins::protocol::media::{StreamAudio, StreamVideo};
use openrecord_plugins::protocol::settings::{Audience, OnAir};
use openrecord_plugins::protocol::{Call, Input, OfferedAction, Playing};
use openrecord_plugins::sdk::{Packet, Spectrum};

use crate::clock::Clock;
use crate::event::{Engine, Event};
use crate::files::Files;
use crate::host::Host;
use crate::{asked, js, lua};

const TYPES: &str = include_str!("../../../../sdk/js/openrecord.d.ts");
const ANNOTATIONS: &str = include_str!("../../../../sdk/lua/openrecord.lua");

/// A host that keeps what is logged.
pub(super) struct Heard {
    pub(super) files: Rc<Files>,
    pub(super) clock: Clock,
    pub(super) logs: RefCell<Vec<String>>,
    /// The requests made with an object.
    pub(super) asked: RefCell<Vec<Call>>,
}

impl Host for Heard {
    fn notify(&self, _: &str) -> Result<bool, String> {
        Ok(true)
    }
    fn store(&self, _: &str, _: &str) -> Result<bool, String> {
        Ok(true)
    }
    fn request(&self, name: &str, asked: serde_json::Value) -> Result<bool, String> {
        let call = asked::read(name, asked).ok();
        let taken = call.is_some();
        self.asked.borrow_mut().extend(call);
        Ok(taken)
    }
    fn listen(&self, call: Option<Call>) -> Result<bool, String> {
        let well_formed = call.is_some_and(|call| call.is_well_formed());
        Ok(well_formed)
    }
    fn load(&self, _: &str) -> Option<String> {
        None
    }
    fn log(&self, text: &str) {
        self.logs.borrow_mut().push(text.to_owned());
    }
    fn holds(&self, _: &str) -> bool {
        true
    }
    fn files(&self) -> &Rc<Files> {
        &self.files
    }
    fn clock(&self) -> &Clock {
        &self.clock
    }
    fn plugin_id(&self) -> &'static str {
        "org.example.offered"
    }
    fn version(&self) -> &'static str {
        "1.0.0"
    }
}

/// One of each event, with every field there is.
fn events() -> Vec<Event> {
    let audio = StreamAudio {
        codec: "aac".into(),
        sample_rate: 48_000,
        channels: 2,
        config: "11".into(),
    };
    let video = StreamVideo {
        codec: "h264".into(),
        width: 1920,
        height: 1080,
        fps_num: 60,
        fps_den: 1,
        framing: "annex-b".into(),
        config: "00".into(),
    };
    vec![
        Event::Start,
        Event::Tick,
        Event::Draw {
            picture: 1,
            time_us: 2,
            settings: [("a".to_owned(), "b".to_owned())].into(),
        },
        Event::PictureEnd(1),
        Event::Audio {
            instance: 1,
            sample_rate: 48_000,
            channels: 2,
            samples: vec![0.0; 4],
        },
        Event::AudioEnd(1),
        Event::Sound { ms: 20 },
        Event::Filter {
            instance: 1,
            time_us: 2,
            width: 1,
            height: 1,
            rgba: vec![0; 4],
        },
        Event::FilterEnd(1),
        Event::Viewers(vec![Audience {
            platform: "twitch".into(),
            state: OnAir::Live,
            viewers: Some(3),
        }]),
        Event::StreamStart {
            video,
            audio: vec![audio],
        },
        Event::Packet(Packet {
            audio_track: Some(0),
            pts_us: -5,
            dts_us: -6,
            keyframe: true,
            data: vec![1],
        }),
        Event::StreamEnd,
        Event::NowPlaying {
            playing: Some(playing()),
            art: vec![7],
        },
        Event::Inputs {
            time_us: 2,
            events: inputs(),
        },
        Event::InputsPaused(true),
        Event::Action("start".into()),
        Event::Scenes {
            active: Some("Game".into()),
            names: vec!["Game".into(), "Break".into()],
        },
        Event::Stop,
        Event::Spectrum(Spectrum {
            listener: 1,
            time_us: 2,
            peak: vec![3, 4],
            rms: vec![5, 6],
            bands: vec![7, 8],
            wave: vec![32_768],
        }),
    ]
}

fn playing() -> Playing {
    Playing {
        player: "Player".into(),
        title: "Song".into(),
        artist: "Band".into(),
        album: "Record".into(),
        playing: true,
        position_ms: 1,
        duration_ms: 2,
        at_us: 3,
    }
}

/// One of each kind.
fn inputs() -> Vec<Input> {
    let (code, axis) = ("KeyA".to_owned(), "lx".to_owned());
    vec![
        Input::Key { code, down: true },
        Input::Button {
            button: 1,
            down: false,
        },
        Input::Move { dx: -3, dy: 4 },
        Input::Wheel { dy: 120 },
        Input::PadButton {
            pad: 0,
            button: "south".into(),
            down: true,
        },
        Input::PadAxis {
            pad: 0,
            axis,
            value: -5,
        },
    ]
}

type Names = BTreeSet<String>;

fn names<'a>(of: impl IntoIterator<Item = &'a str>) -> Names {
    of.into_iter().map(str::to_owned).collect()
}

/// The members of `interface name` in the types file.
fn interface(name: &str) -> Names {
    let start = format!("interface {name} {{\n");
    let body = TYPES
        .split_once(&start)
        .unwrap_or_else(|| panic!("{name}"))
        .1;
    let body = body.split_once("\n  }\n").unwrap().0;
    let members = body.lines().filter_map(|line| line.strip_prefix("    "));
    let members = members.filter(|line| !line.starts_with([' ', '/', '*']));
    members
        .map(|line| {
            let line = line.strip_prefix("readonly ").unwrap_or(line);
            let end = line.find(|c: char| !c.is_ascii_alphanumeric()).unwrap();
            line[..end].to_owned()
        })
        .collect()
}

/// The fields of `---@class openrecord.name` in the annotations.
fn class(name: &str) -> Names {
    let start = format!("---@class openrecord.{name}\n");
    let body = ANNOTATIONS
        .split_once(&start)
        .unwrap_or_else(|| panic!("{name}"))
        .1;
    let lines = body.lines().take_while(|line| line.starts_with("---@"));
    let fields = lines.filter_map(|line| line.strip_prefix("---@field "));
    let fields = fields.filter(|field| !field.starts_with('['));
    fields
        .map(|field| field.split([' ', '?']).next().unwrap().to_owned())
        .collect()
}

/// Every object a script is given, by the name of its type: `Type a,b,c`.
const JS: &str = r#"
import { definePlugin } from "openrecord";
const say = (host, type, object) => host.log(`${type} ${Object.keys(object).join()}`);
export default definePlugin({
  settings: [],
  start(host) { say(host, "Host", host); },
  draw(host, ask) { say(host, "DrawAsk", ask); },
  audio(host, block) { say(host, "AudioBlock", block); },
  sound(host, ask) { say(host, "SoundAsk", ask); },
  filter(host, picture) { say(host, "FilterPicture", picture); },
  viewers(host, [one]) { say(host, "Audience", one); },
  streamStart(host, stream) {
    say(host, "Stream", stream);
    say(host, "VideoTrack", stream.video);
    say(host, "AudioTrack", stream.audio[0]);
  },
  packet(host, packet) {
    say(host, "Packet", packet);
    if (packet.ptsUs !== -5 || packet.dtsUs !== -6) throw new Error("the times");
  },
  spectrum(host, heard) {
    say(host, "Spectrum", heard);
    if (heard.bands.join() !== "7,8" || heard.wave[0] !== 32768) throw new Error("the numbers");
    const most = { sound: "input-3", bands: 128, wave: 512, perSecond: 60 };
    if (!host.listen(1) || !host.listen(7, most) || !host.stopListening(1)) throw new Error("refused");
    for (const wrong of [{ bands: 129 }, { bands: 1.5 }, { wave: -1 }, { perSecond: 0 }, { bands: "x" }]) {
      if (host.listen(1, wrong)) throw new Error(`taken: ${JSON.stringify(wrong)}`);
    }
    if (host.listen(8) || host.stopListening(NaN)) throw new Error("a ninth listener");
  },
  nowPlaying(host, now) {
    say(host, "NowPlaying", now);
    say(host, "Playing", now.playing);
    if (now.art[0] !== 7) throw new Error("the picture");
  },
  inputs(host, inputs) {
    say(host, "Inputs", inputs);
    const names = { key: "KeyInput", button: "ButtonInput", move: "MoveInput", wheel: "WheelInput",
      "pad-button": "PadButtonInput", "pad-axis": "PadAxisInput" };
    for (const input of inputs.events) say(host, names[input.what], input);
  },
  inputsPaused(host, paused) { if (paused !== true) throw new Error("paused"); },
  action(host, id) { if (id !== "start") throw new Error("the action"); },
  scenes(host, scenes) {
    say(host, "Scenes", scenes);
    if (scenes.names[1] !== "Break") throw new Error("the names");
    host.watchInputs({ keyboard: true });
    host.offerActions([{ id: "start", label: { en: "Start", fr: "Lancer" } }]);
    if (host.offerActions([{ id: "A", label: "A" }])) throw new Error("a wrong id");
    if (host.watchInputs({ mouse: 1 })) throw new Error("no boolean");
  },
});
"#;

const LUA: &str = r#"
local function say(host, kind, object)
  local keys = {}
  for key in pairs(object) do keys[#keys + 1] = key end
  host.log(kind .. " " .. table.concat(keys, ","))
end
return {
  start = function(host)
    say(host, "Host", host)
    local pixels, samples = host.pixels(2, 1), host.samples(4)
    host.log("Pixels " .. (pixels.fill and pixels.read and pixels.write and "fill,read,write" or ""))
    host.log("Samples " .. (samples.gain and "gain" or ""))
    pixels:fill("\1\2\3")
    pixels:write(7, "\9\9")
    pixels[1] = 300.4
    assert(pixels:read() == "\255\2\3\1\2\3\9\9" and pixels:read(2, 3) == "\2\3" and #pixels == 8)
    samples[4] = 0.5
    samples:gain(2)
    assert(samples[4] == 1 and samples[1] == 0 and #samples == 4)
    for _, wrong in ipairs({ 0, 9, -1 }) do assert(not pcall(function() return pixels[wrong] end)) end
    assert(not pcall(pixels.write, pixels, 8, "ab"))
  end,
  draw = function(host, ask) say(host, "DrawAsk", ask) end,
  audio = function(host, block) say(host, "AudioBlock", block) end,
  sound = function(host, ask) say(host, "SoundAsk", ask) end,
  filter = function(host, picture) say(host, "FilterPicture", picture) end,
  viewers = function(host, all) say(host, "Audience", all[1]) end,
  stream_start = function(host, stream)
    say(host, "Stream", stream)
    say(host, "VideoTrack", stream.video)
    say(host, "AudioTrack", stream.audio[1])
  end,
  packet = function(host, packet)
    say(host, "Packet", packet)
    assert(packet.pts_us == -5 and packet.dts_us == -6 and packet.data:read() == "\1")
  end,
  spectrum = function(host, heard)
    say(host, "Spectrum", heard)
    assert(heard.bands[2] == 8 and heard.wave[1] == 32768)
    assert(host.listen(1) and host.listen(7, { sound = "bus-2", bands = 128, wave = 512, per_second = 60 }))
    assert(host.stop_listening(1))
    for _, wrong in ipairs({ { bands = 129 }, { bands = 1.5 }, { wave = -1 }, { per_second = 0 } }) do
      assert(not host.listen(1, wrong))
    end
    assert(not host.listen(8))
  end,
  now_playing = function(host, now)
    say(host, "NowPlaying", now)
    say(host, "Playing", now.playing)
    assert(now.art:read() == "\7")
  end,
  inputs = function(host, inputs)
    say(host, "Inputs", inputs)
    local names = { key = "KeyInput", button = "ButtonInput", move = "MoveInput", wheel = "WheelInput",
      ["pad-button"] = "PadButtonInput", ["pad-axis"] = "PadAxisInput" }
    for _, input in ipairs(inputs.events) do say(host, names[input.what], input) end
  end,
  inputs_paused = function(host, paused) assert(paused == true) end,
  action = function(host, id) assert(id == "start") end,
  scenes = function(host, scenes)
    say(host, "Scenes", scenes)
    assert(scenes.names[2] == "Break")
    host.watch_inputs({ keyboard = true })
    host.offer_actions({ { id = "start", label = { en = "Start", fr = "Lancer" } } })
    assert(not host.offer_actions({ { id = "A", label = "A" } }))
    assert(not host.watch_inputs({ mouse = 1 }))
  end,
}
"#;

/// The requests both scripts make.
fn requests() -> Vec<Call> {
    let label = [("en", "Start"), ("fr", "Lancer")];
    vec![
        Call::WatchInputs {
            keyboard: true,
            mouse: false,
            gamepads: false,
        },
        Call::OfferActions {
            actions: vec![OfferedAction {
                id: "start".into(),
                label: label.map(|(to, text)| (to.into(), text.into())).into(),
            }],
        },
    ]
}

/// Call the script `source` for every event, and give the names it saw by
/// type.
fn given(
    name: &str,
    source: &str,
    load: impl FnOnce(Rc<dyn Host>) -> Result<Box<dyn Engine>, crate::event::Fault>,
) -> Vec<(String, Names)> {
    let folder = format!("or-offered-{name}-{}", std::process::id());
    let folder = std::env::temp_dir().join(folder);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("main"), source).unwrap();
    let host = Rc::new(Heard {
        files: Rc::new(Files::of_one(&folder, "main", source.len())),
        clock: Clock::default(),
        logs: RefCell::default(),
        asked: RefCell::default(),
    });
    let engine = load(Rc::clone(&host) as Rc<dyn Host>).unwrap();
    for event in events() {
        if engine.takes(&event) {
            engine.call(event, &mut |_| {}).unwrap();
        }
    }
    drop(engine);
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(host.asked.take(), requests());
    let logs = host.logs.take();
    logs.iter()
        .map(|line| {
            let (kind, fields) = line.split_once(' ').unwrap();
            (kind.to_owned(), names(fields.split(',')))
        })
        .collect()
}

#[test]
fn the_types_say_what_javascript_is_given() {
    let seen = given("js", JS, |host| {
        Ok(Box::new(js::Js::load(host, "main", 64 << 20)?))
    });
    assert_eq!(seen.len(), 21);
    for (kind, fields) in seen {
        assert_eq!(interface(&kind), fields, "{kind}");
    }
    let mut functions = names(events().iter().map(|event| event.names().0));
    functions.insert("settings".into());
    assert_eq!(interface("Plugin"), functions);
}

#[test]
fn the_annotations_say_what_lua_is_given() {
    let seen = given("lua", LUA, |host| {
        Ok(Box::new(lua::LuaScript::load(host, "main", 64 << 20)?))
    });
    assert_eq!(seen.len(), 23);
    for (kind, fields) in seen {
        assert_eq!(class(&kind), fields, "{kind}");
    }
    let mut functions = names(events().iter().map(|event| event.names().1));
    functions.insert("settings".into());
    assert_eq!(class("Plugin"), functions);
}
