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
