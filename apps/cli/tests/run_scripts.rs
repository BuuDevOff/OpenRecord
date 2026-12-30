//! Scripts from their package to what the app shows and hears (ADR-0454).

mod scripts;

use std::time::Duration;

use openrecord_media_core::VideoFrame;
use openrecord_plugins::media::Shown;
use openrecord_plugins::protocol::Call;
use scripts::Script;
use serde_json::json;

const JS: &str = r#"
import { definePlugin } from "openrecord";
import { half } from "./lib/half.js";
let shown = 0;
export default definePlugin({
  start(host) { host.notify(`Hello from ${host.pluginId}`); },
  draw(host, ask) {
    shown += 1;
    if (shown === 1) {
      const rgba = new Uint8Array(4 * 2 * 4);
      for (let i = 0; i < rgba.length; i += 1) rgba[i] = [10, 13, 26, 255][i % 4];
      return { width: 4, height: 2, rgba };
    }
    return "A text";
  },
  audio(host, block) {
    for (let i = 0; i < block.samples.length; i += 1) block.samples[i] = half(block.samples[i]);
  },
});
"#;

const LUA: &str = r#"
local half = require("lib.half")
local shown = 0
return {
  start = function(host) host.notify("Hello from " .. host.plugin_id) end,
  draw = function(host, ask)
    shown = shown + 1
    if shown == 1 then
      return { width = 4, height = 2, rgba = string.rep("\10\13\26\255", 8) }
    end
    return "A text"
  end,
  audio = function(host, block)
    local samples = block.samples
    for i = 1, #samples do samples[i] = half(samples[i]) end
  end,
}
"#;

/// Greets, draws a picture then a text, halves a block of sound and stops.
fn everything(name: &str, files: &[(&str, &[u8])]) {
    let asks = json!(["notify", "video-source", "audio-effect"]);
    let script = Script::start(name, &asks, files);
    script.running();
    script.wait("the greeting", |_, asked| {
        let greeting = Call::Notify {
            text: format!("Hello from org.example.{name}"),
        };
        asked.calls.contains(&greeting).then_some(())
    });
    let picture = script.wait("the picture", |script, _| {
        script.media.want_picture(Duration::ZERO).unwrap();
        match script.media.shown().1 {
            Shown::Picture(picture) => Some(picture),
            _ => None,
        }
    });
    let VideoFrame::Cpu {
        width,
        height,
        data,
        ..
    } = picture
    else {
        panic!("a picture in memory");
    };
    assert_eq!((width, height), (4, 2));
    assert_eq!(&data[..], [10, 13, 26, 255].repeat(8));
    let text = script.wait("the text", |script, _| {
        script.media.want_picture(Duration::ZERO).unwrap();
        match script.media.shown().1 {
            Shown::Text(text) => Some(text),
            _ => None,
        }
    });
    assert_eq!(&*text, "A text");
    let mut block = vec![0.5, -1.0, 0.25, 0.0];
    script
        .media
        .process_audio(0, 48_000, 2, &mut block, Duration::from_secs(10))
        .unwrap();
    assert_eq!(block, [0.25, -0.5, 0.125, 0.0]);
    assert_eq!(script.starts(), 1, "through the launcher, once");
    assert!(script.stop() < Duration::from_millis(450), "said goodbye");
    assert!(!script.media.is_running());
}

#[test]
fn a_script_in_javascript_greets_draws_and_processes_sound() {
    let half = b"export const half = (value) => value / 2;\n";
    everything(
        "javascript",
        &[("main.js", JS.as_bytes()), ("lib/half.js", half)],
    );
}

#[test]
fn a_script_in_lua_greets_draws_and_processes_sound() {
    let half = b"return function(value) return value / 2 end\n";
    everything(
        "lua",
        &[("main.lua", LUA.as_bytes()), ("lib/half.lua", half)],
    );
}

/// Every byte there is, twice: line ends and the end of file of a text
/// among them.
fn every_byte() -> Vec<u8> {
    (0..=255).cycle().take(512).collect()
}

/// Reads its picture from its package, adds 1 to each value of a filtered
/// one, and hands over a second one replaced by another array.
#[test]
fn pixels_cross_byte_for_byte() {
    let js = r#"
export default {
  draw(host) { return { width: 16, height: 8, rgba: host.readBytes("all.bin") }; },
  filter(host, picture) {
    if (picture.instance === 2) { picture.rgba = picture.rgba.map((value) => 255 - value); return; }
    for (let i = 0; i < picture.rgba.length; i += 1) picture.rgba[i] += 1;
  },
};
"#;
    let lua = r#"
return {
  draw = function(host) return { width = 16, height = 8, rgba = host.read_bytes("all.bin") } end,
  filter = function(host, picture)
    local rgba = picture.rgba
    if picture.instance == 2 then
      local other = host.pixels(picture.width, picture.height)
      for i = 1, #rgba do other[i] = 255 - rgba[i] end
      picture.rgba = other
      return
    end
    for i = 1, #rgba do rgba[i] = (rgba[i] + 1) % 256 end
  end,
}
"#;
    let asks = json!(["video-source", "video-filter"]);
    for (name, entry, source) in [("bytes-js", "main.js", js), ("bytes-lua", "main.lua", lua)] {
        let all = every_byte();
        let script = Script::start(
            name,
            &asks,
            &[(entry, source.as_bytes()), ("all.bin", &all)],
        );
        script.running();
        let shown = script.wait("the picture", |script, _| {
            script.media.want_picture(Duration::ZERO).unwrap();
            match script.media.shown().1 {
                Shown::Picture(VideoFrame::Cpu { data, .. }) => Some(data),
                _ => None,
            }
        });
        assert_eq!(shown[..], all[..], "{name}");
        let filter = |instance| {
            let (time, patience) = (Duration::ZERO, Duration::from_secs(10));
            let media = &script.media;
            media.filter_picture(instance, (16, 8), every_byte(), time, patience)
        };
        let more: Vec<u8> = all.iter().map(|value| value.wrapping_add(1)).collect();
        assert_eq!(filter(1).unwrap(), more, "{name}");
        let less: Vec<u8> = all.iter().map(|value| 255 - value).collect();
        assert_eq!(filter(2).unwrap(), less, "{name}");
    }
}

/// Each source is drawn with its own settings.
#[test]
fn two_pictures_are_drawn_with_the_settings_of_each() {
    let js = r#"
export default {
  settings: [{ type: "choice", key: "color", label: { en: "Color", fr: "Couleur" }, default: "1",
    options: [{ value: "1", label: "One" }, { value: "2", label: "Two" }] }],
  draw(host, ask) {
    const level = Number(ask.settings.color ?? 9);
    return { width: 1, height: 1, rgba: Uint8Array.of(level, ask.picture, 0, 255) };
  },
};
"#;
    let lua = r#"
return {
  settings = { { type = "choice", key = "color", label = { en = "Color", fr = "Couleur" }, default = "1",
    options = { { value = "1", label = "One" }, { value = "2", label = "Two" } } } },
  draw = function(host, ask)
    local level = tonumber(ask.settings.color or "9")
    return { width = 1, height = 1, rgba = string.char(level, ask.picture, 0, 255) }
  end,
}
"#;
    for (name, entry, source) in [
        ("settings-js", "main.js", js),
        ("settings-lua", "main.lua", lua),
    ] {
        let files = [(entry, source.as_bytes())];
        let script = Script::start(name, &json!(["video-source"]), &files);
        script.running();
        let offered = script.wait("the settings", |script, _| {
            Some(script.media.offered()).filter(|offered| !offered.is_empty())
        });
        assert_eq!(offered[0].key, "color");
        let of = |value: &str| {
            script
                .media
                .picture(&[("color".into(), value.into())].into())
        };
        let (one, two) = (of("1"), of("2"));
        for (picture, level) in [(one, 1), (two, 2), (0, 9)] {
            let shown = script.wait("a picture", |script, _| {
                script
                    .media
                    .want_picture_in(picture, Duration::ZERO)
                    .unwrap();
                match script.media.shown_in(picture).1 {
                    Shown::Picture(VideoFrame::Cpu { data, .. }) => Some(data),
                    _ => None,
                }
            });
            let number = u8::try_from(picture).unwrap();
            assert_eq!(shown[..], [level, number, 0, 255], "{name}");
        }
    }
}

/// The rest of what a script does: its own sound, its log, its store, the
/// viewers, and a text that changes while nobody asks for a picture.
#[test]
fn a_script_makes_sound_keeps_values_and_counts() {
    let js = r#"
let count = 0;
export default {
  start(host) {
    console.log("one", { two: 2 }, new TypeError("three"));
    host.log(host.holds("notify"), host.holds("video-source"), host.load("none"));
    host.log(host.store("greeting", "hello"), host.notify("not granted"));
  },
  sound(host, ask) {
    const samples = new Float32Array(48 * ask.ms).fill(0.25);
    return { sampleRate: 48000, channels: 1, samples };
  },
  tick() { count += 1; },
  draw() { return `Count ${count > 1 ? "more" : "less"}`; },
};
"#;
    let lua = r#"
local count = 0
return {
  start = function(host)
    print("one", 2, nil)
    host.log(host.holds("notify"), host.holds("video-source"), host.load("none"))
    host.log(host.store("greeting", "hello"), host.notify("not granted"))
  end,
  sound = function(host, ask)
    local samples = host.samples(48 * ask.ms)
    for i = 1, #samples do samples[i] = 0.5 end
    samples:gain(0.5)
    return { sample_rate = 48000, channels = 1, samples = samples }
  end,
  tick = function() count = count + 1 end,
  draw = function() return count > 1 and "Count more" or "Count less" end,
}
"#;
    let asks = json!(["video-source", "audio-source", { "storage": { "quota_bytes": 1000 } }]);
    for (name, entry, source, logs) in [
        (
            "makes-js",
            "main.js",
            js,
            [
                "one {\"two\":2} TypeError: three",
                "false true null",
                "true false",
            ],
        ),
        (
            "makes-lua",
            "main.lua",
            lua,
            ["one 2 nil", "false true nil", "true false"],
        ),
    ] {
        let script = Script::start(name, &asks, &[(entry, source.as_bytes())]);
        script.running();
        script.wait("the logs", |_, asked| {
            let said = |log: &&str| asked.logs.iter().any(|line| line == *log);
            logs.iter().all(said).then_some(())
        });
        script.wait("why it was refused", |_, asked| {
            let why = "notify was refused: the plugin does not hold this permission";
            asked.logs.iter().any(|line| line == why).then_some(())
        });
        let seq = script.media.want_sound(20).unwrap();
        let sound = script.wait("the sound", |script, _| {
            script.media.take_sound(seq).unwrap()
        });
        assert_eq!((sound.sample_rate, sound.channels), (48_000, 1));
        assert_eq!(sound.samples, vec![0.25; 960]);
        for text in ["Count less", "Count more"] {
            script.wait(text, |script, _| {
                let _ = script.media.want_picture(Duration::ZERO);
                matches!(script.media.shown().1, Shown::Text(shown) if *shown == *text)
                    .then_some(())
            });
        }
    }
}
