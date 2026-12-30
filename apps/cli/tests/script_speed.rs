//! How long a picture, a picture to filter and a block of sound take to
//! cross to a script and back (ADR-0454). Not a check: its numbers belong to
//! the machine it runs on, so it runs by hand only.
//!
//! ```sh
//! cargo test -p openrecord-cli --test script_speed -- --ignored --nocapture
//! ```

mod scripts;

use std::time::{Duration, Instant};

use openrecord_plugins::media::PluginMedia;
use scripts::Script;
use serde_json::json;

const ROUNDS: usize = 200;

const JS: &str = r"
const rgba = new Uint8Array(1920 * 1080 * 4).fill(200);
const table = Array.from({ length: 256 }, (_, level) => 255 - level);
export default {
  draw() { return { width: 1920, height: 1080, rgba }; },
  filter(host, picture) {
    if (picture.instance === 1) host.recolor(picture, { red: table, green: table, blue: table });
    if (picture.instance === 2) {
      const { rgba } = picture;
      for (let i = 0; i < rgba.length; i += 4) rgba[i] = 255 - rgba[i];
    }
  },
  audio(host, { samples }) { for (let i = 0; i < samples.length; i += 1) samples[i] *= 0.5; },
};
";

const LUA: &str = r"
local rgba
local tab = {}
for level = 0, 255 do tab[level + 1] = 255 - level end
return {
  draw = function(host)
    rgba = rgba or host.pixels(1920, 1080)
    return { width = 1920, height = 1080, rgba = rgba }
  end,
  filter = function(host, picture)
    if picture.instance == 1 then host.recolor(picture, { red = tab, green = tab, blue = tab }) end
    if picture.instance == 2 then
      local rgba = picture.rgba
      for i = 1, #rgba, 4 do rgba[i] = 255 - rgba[i] end
    end
  end,
  audio = function(host, block)
    local samples = block.samples
    for i = 1, #samples do samples[i] = samples[i] * 0.5 end
  end,
}
";

fn say(what: &str, mut times: Vec<Duration>) {
    times.sort();
    println!(
        "{what}: median {:?}, 99th percentile {:?}",
        times[times.len() / 2],
        times[times.len() * 99 / 100]
    );
}

fn filter(
    media: &PluginMedia,
    instance: u32,
    (width, height): (u32, u32),
    rounds: usize,
) -> Vec<Duration> {
    let rgba = vec![200; (width * height * 4) as usize];
    let once = |_| {
        let handed = rgba.clone();
        let (start, patience) = (Instant::now(), Duration::from_secs(2));
        media
            .filter_picture(instance, (width, height), handed, Duration::ZERO, patience)
            .unwrap();
        start.elapsed()
    };
    (0..rounds).map(once).collect()
}

#[test]
#[ignore = "measures this machine; run by hand"]
fn how_long_media_takes_to_a_script_and_back() {
    let asks = json!(["video-source", "video-filter", "audio-effect"]);
    // A loop over more pixels in Lua would go past the time of a call.
    for (language, entry, source, loop_over) in [
        ("JavaScript", "main.js", JS, (1280, 720)),
        ("Lua", "main.lua", LUA, (640, 360)),
    ] {
        let script = Script::start("speed", &asks, &[(entry, source.as_bytes())]);
        script.running();
        let media = &script.media;
        let draw = |_| {
            let (before, start) = (media.revision(), Instant::now());
            media.want_picture(Duration::ZERO).unwrap();
            while media.revision() == before {
                std::thread::yield_now();
            }
            start.elapsed()
        };
        say(
            &format!("{language}, a picture of 1920 x 1080"),
            (0..ROUNDS).map(draw).collect(),
        );
        let full = (1920, 1080);
        say(
            &format!("{language}, 1920 x 1080 filtered, untouched"),
            filter(media, 0, full, ROUNDS),
        );
        say(
            &format!("{language}, 1920 x 1080 recolored"),
            filter(media, 1, full, ROUNDS),
        );
        say(
            &format!("{language}, {loop_over:?}, a loop over one channel"),
            filter(media, 2, loop_over, 20),
        );
        let mut block = vec![0.5; 960];
        let sound = |_| {
            let start = Instant::now();
            media
                .process_audio(0, 48_000, 2, &mut block, Duration::from_secs(1))
                .unwrap();
            start.elapsed()
        };
        say(
            &format!("{language}, 480 stereo samples, a loop"),
            (0..ROUNDS).map(sound).collect(),
        );
    }
}
