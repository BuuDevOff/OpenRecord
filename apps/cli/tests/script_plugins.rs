//! The script templates, end to end, with the `or` program itself: `or plugin
//! new` starts one, `or plugin pack` makes its file, and the package host
//! installs it, turns it on and uses it as Open Record does, `or script-host`
//! running the script (ADR-0454).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use openrecord_application::ports::plugin_host::{PluginHostPort, PluginStatus, SignatureState};
use openrecord_domain::plugin::PluginId;
use openrecord_media_core::VideoFrame;
use openrecord_plugins::host::{HostConfig, PackageHost};
use openrecord_plugins::media::{PluginMedia, Shown};
use openrecord_plugins::protocol::{Call, Outcome};
use openrecord_plugins::signature::PublicKey;
use openrecord_plugins::supervisor::CallHandler;
use openrecord_plugins::trust::{Publisher, TrustStore};

const OR: &str = env!("CARGO_BIN_EXE_or");
/// How long a test waits for the script before it fails.
const PATIENCE: Duration = Duration::from_secs(60);
const LANGUAGES: [&str; 3] = ["js", "ts", "lua"];

/// Run `or plugin` with `words` in the folder `at`, and return what it said.
fn or_plugin(at: &Path, words: &[&str]) -> Result<String, String> {
    let output = Command::new(OR)
        .arg("plugin")
        .args(words)
        .current_dir(at)
        .output()
        .unwrap();
    let said = |bytes| String::from_utf8(bytes).unwrap();
    if output.status.success() {
        Ok(said(output.stdout))
    } else {
        Err(said(output.stderr))
    }
}

/// Keeps the messages of the script, for a failure to show.
#[derive(Debug, Default)]
struct Kept(Vec<String>);

impl CallHandler for Kept {
    fn call(&mut self, _: &PluginId, call: &Call) -> Outcome {
        self.0.push(format!("{call:?}"));
        Outcome::Done
    }

    fn log(&mut self, _: &PluginId, text: &str) {
        self.0.push(text.to_owned());
    }
}

/// A folder of the test, where `or` made a key.
struct Rig {
    root: PathBuf,
    key: PublicKey,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Rig {
    fn new(test: &str) -> Self {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("script-plugins-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let said = or_plugin(&root, &["key", "mine.seed"]).unwrap();
        let key = said.split_whitespace().last().unwrap();
        let key = PublicKey::from_hex(key).unwrap();
        Self { root, key }
    }

    /// Start the plugin `mine` in `language`.
    fn start(&self, language: &str, kind: &str) -> PathBuf {
        let words = ["new", "mine", "--language", language, "--kind", kind];
        or_plugin(&self.root, &words).unwrap();
        self.root.join("mine")
    }

    /// Pack `mine`, install it and turn it on, then hand `use_it` its media
    /// each time it runs, until it is done.
    fn run(&self, mut use_it: impl FnMut(&PluginMedia) -> bool) {
        let said = or_plugin(&self.root, &["check", "mine"]).unwrap();
        assert!(said.contains("Nothing wrong was found."), "{said}");
        or_plugin(&self.root, &["pack", "mine", "--key", "mine.seed"]).unwrap();
        let publisher = Publisher {
            name: "Example".into(),
            key: self.key,
            id_prefix: Some("org.example.".into()),
        };
        let trust = TrustStore::new(None, vec![publisher]).unwrap();
        let config = HostConfig::new(self.root.join("data"), trust);
        let host = PackageHost::open(config.with_script_host(Some(OR.into()))).unwrap();
        let file = self.root.join("mine/org.example.mine-1.0.0.orplugin");
        let review = host.review(&file).unwrap();
        assert_eq!(review.signature, SignatureState::TrustedKey);
        let id = review.manifest.id.clone();
        let asked = review.manifest.capabilities.clone();
        host.install(review, &asked).unwrap();
        host.set_enabled(&id, true).unwrap();

        let media = host.media(&id);
        let mut kept = Kept::default();
        let deadline = Instant::now() + PATIENCE;
        loop {
            let changes = host.poll(&mut kept);
            kept.0
                .extend(changes.iter().map(|change| format!("{change:?}")));
            let status = host.installed().unwrap()[0].status;
            assert_ne!(status, PluginStatus::Quarantined, "{:?}", kept.0);
            if status == PluginStatus::Running && use_it(&media) {
                break;
            }
            assert!(Instant::now() < deadline, "{:?}", kept.0);
            std::thread::sleep(Duration::from_millis(10));
        }
        host.set_enabled(&id, false).unwrap();
    }

    /// Run `mine` until it shows a text that `ends` the wait.
    fn text(&self, ends: impl Fn(&str) -> bool) -> String {
        let mut shown = String::new();
        self.run(|media| {
            let _ = media.want_picture(Duration::ZERO);
            if let Shown::Text(text) = media.shown().1 {
                shown = text.to_string();
            }
            ends(&shown)
        });
        shown
    }
}

/// Run `test` on each language, each in a folder of its own.
fn in_each_language(kind: &str, test: impl Fn(&Rig)) {
    for language in LANGUAGES {
        println!("{kind} in {language}");
        let rig = Rig::new(&format!("{kind}-{language}"));
        rig.start(language, kind);
        // What the editor reads is there, and is not packed.
        let types = match language {
            "lua" => "openrecord.lua",
            _ => "openrecord.d.ts",
        };
        assert!(rig.root.join("mine").join(types).is_file());
        let said = or_plugin(&rig.root, &["check", "mine"]).unwrap();
        assert!(!said.contains(types), "{said}");
        test(&rig);
    }
}

#[test]
fn the_widgets_show_their_count() {
    in_each_language("widget", |rig| {
        rig.text(|text| text == "Ticks: 2");
    });
}

/// The first column of the white bar in a picture of the source.
fn bar(picture: &VideoFrame) -> usize {
    let VideoFrame::Cpu {
        data,
        width,
        height,
        ..
    } = picture
    else {
        panic!("a picture in memory");
    };
    assert_eq!((*width, *height), (64, 36));
    let (rows, _) = data.as_chunks::<{ 64 * 4 }>();
    assert!(rows.iter().all(|row| *row == rows[0]));
    let (pixels, _) = rows[0].as_chunks::<4>();
    assert!(pixels.iter().all(|pixel| pixel[3] == 255));
    let white = |pixel: &[u8; 4]| *pixel == [255; 4];
    assert_eq!(pixels.iter().filter(|pixel| white(pixel)).count(), 4);
    pixels.iter().position(white).unwrap()
}

#[test]
fn the_sources_draw_the_picture_of_the_time_asked_for() {
    in_each_language("source", |rig| {
        let times = [Duration::ZERO, Duration::from_millis(500)];
        let mut bars = Vec::new();
        let mut asked = None;
        rig.run(|media| {
            if let (revision, Shown::Picture(picture)) = media.shown() {
                if asked.is_some_and(|before| revision > before) {
                    bars.push(bar(&picture));
                    asked = None;
                }
            }
            if asked.is_none() && bars.len() < times.len() {
                let before = media.revision();
                if media.want_picture(times[bars.len()]).is_ok() {
                    asked = Some(before);
                }
            }
            bars.len() == times.len()
        });
        // 60 pixels a second: 30 pixels on after half a second.
        assert_eq!(bars, [0, 30]);
    });
}

#[test]
fn the_audio_effects_halve_the_level() {
    let dry: Vec<f32> = (0..960_u16)
        .map(|n| (std::f32::consts::TAU * 1_000.0 * f32::from(n / 2) / 48_000.0).sin())
        .collect();
    in_each_language("audio-effect", |rig| {
        let mut wet = Vec::new();
        rig.run(|media| {
            wet.clone_from(&dry);
            // The time a loaded machine may take, not the time of a block.
            media
                .process_audio(0, 48_000, 2, &mut wet, Duration::from_secs(1))
                .is_ok()
        });
        assert_eq!(wet.len(), dry.len());
        for (wet, dry) in wet.iter().zip(&dry) {
            assert!((wet - dry * 0.5).abs() < f32::EPSILON, "{wet} of {dry}");
        }
    });
}

#[test]
fn the_video_filters_give_the_picture_back_in_gray() {
    // Red, green, blue and a half transparent white.
    let colours = [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255, 255, 255, 128],
    ];
    let wanted = [
        [54, 54, 54, 255],
        [182, 182, 182, 255],
        [18, 18, 18, 255],
        [255, 255, 255, 128],
    ];
    in_each_language("video-filter", |rig| {
        let mut gray = Vec::new();
        rig.run(|media| {
            let (picture, patience) = (colours.concat(), Duration::from_secs(1));
            let filtered = media.filter_picture(0, (2, 2), picture, Duration::ZERO, patience);
            gray = filtered.unwrap_or_default();
            !gray.is_empty()
        });
        assert_eq!(gray, wanted.concat());
    });
}

/// Write `files` in the folder of the plugin.
fn write(folder: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = folder.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

#[test]
fn a_plugin_of_several_files_works_once_packed() {
    let assets = ("assets/name.txt", "Open Record");
    let typescript = [
        assets,
        (
            "main.ts",
            r#"import { definePlugin } from "openrecord";
import { greet } from "./lib/greet";
import type { Named } from "./lib/named.ts";
export default definePlugin({
  draw(host) {
    const named: Named = { name: host.readText("assets/name.txt") };
    return greet(named);
  },
});
"#,
        ),
        (
            "lib/greet.ts",
            r#"import { Mark } from "../mark.js";
import { Named } from "./named";
export const greet = (who: Named): string => `Hello ${who.name}${Mark.End}`;
"#,
        ),
        ("lib/named.ts", "export interface Named { name: string }\n"),
        ("mark.ts", "export enum Mark { End = \"!\" }\n"),
        // Neither is part of the plugin.
        ("notes.ts", "this is not a script"),
        ("backup.seed", "a secret"),
    ];
    let lua = [
        assets,
        (
            "main.lua",
            r#"local greet = require("lib.greet")
return {
  draw = function(host)
    return greet(host.read_text("assets/name.txt"))
  end,
}
"#,
        ),
        (
            "lib/greet.lua",
            r#"local mark = require("mark")
return function(name) return "Hello " .. name .. mark end
"#,
        ),
        ("mark.lua", "return \"!\"\n"),
        ("backup.seed", "a secret"),
    ];
    for (language, files) in [("ts", &typescript[..]), ("lua", &lua[..])] {
        let rig = Rig::new(&format!("several-{language}"));
        let folder = rig.start(language, "widget");
        write(&folder, files);
        let said = or_plugin(&rig.root, &["check", "mine"]).unwrap();
        for left_out in ["notes", "seed", "named", "openrecord."] {
            assert!(!said.contains(left_out), "{left_out} in {said}");
        }
        assert_eq!(rig.text(|text| !text.is_empty()), "Hello Open Record!");
    }
}

#[test]
fn a_mistake_in_a_script_is_said_before_it_is_packed() {
    for (language, script, place) in [
        (
            "js",
            "export default {\n  draw() { let = 1; },\n};\n",
            "main.js:2",
        ),
        ("ts", "let a: number = 1;\nlet b: = 2;\n", "main.ts:2"),
        ("lua", "return {\n  draw = = 1,\n}\n", "main.lua:2"),
        ("js", "import \"lodash\";\n", "lodash"),
    ] {
        let rig = Rig::new(&format!("mistake-{language}-{}", script.len()));
        let folder = rig.start(language, "widget");
        write(&folder, &[(&format!("main.{language}"), script)]);
        for words in [
            &["check", "mine"][..],
            &["pack", "mine", "--key", "mine.seed"],
        ] {
            let error = or_plugin(&rig.root, words).unwrap_err();
            assert!(error.contains(place), "{error}");
        }
        assert!(!folder.join("org.example.mine-1.0.0.orplugin").exists());
    }
}

#[test]
fn a_secret_key_among_the_assets_is_never_packed() {
    let rig = Rig::new("secret");
    let folder = rig.start("js", "widget");
    std::fs::create_dir_all(folder.join("assets")).unwrap();
    for name in ["assets/mine.seed", "assets/innocent.bin"] {
        let copy = folder.join(name);
        std::fs::copy(rig.root.join("mine.seed"), &copy).unwrap();
        let error = or_plugin(&rig.root, &["pack", "mine", "--key", "mine.seed"]).unwrap_err();
        assert!(error.contains("secret key"), "{error}");
        std::fs::remove_file(copy).unwrap();
    }
}

/// Shows what it is told, in JavaScript.
const TOLD_JS: &str = r#"import { definePlugin } from "openrecord";
let title = "-", art = 0, scenes = "-", asked = 0;
export default definePlugin({
  actions: [{ id: "start", label: { en: "Start", fr: "Lancer" } }],
  nowPlaying(host, now) {
    title = now.playing ? now.playing.title : "nothing";
    art += now.art ? now.art.length : 0;
  },
  scenes(host, now) { scenes = `${now.active} of ${now.names.length}`; },
  action(host, id) { if (id === "start") asked += 1; },
  draw() { return `${title} ${art} | ${scenes} | ${asked}`; },
});
"#;

/// The same in Lua.
const TOLD_LUA: &str = r#"local title, art, scenes, asked = "-", 0, "-", 0
return {
  actions = { { id = "start", label = "Start" } },
  now_playing = function(_, now)
    title = now.playing and now.playing.title or "nothing"
    art = art + (now.art and #now.art or 0)
  end,
  scenes = function(_, now) scenes = now.active .. " of " .. #now.names end,
  action = function(_, id) if id == "start" then asked = asked + 1 end end,
  draw = function() return title .. " " .. art .. " | " .. scenes .. " | " .. asked end,
}
"#;

#[test]
fn a_script_is_told_what_plays_the_scenes_and_its_actions() {
    use openrecord_application::ports::media_sessions::NowPlaying;
    use openrecord_application::ports::scene_names::ScenesNow;
    use openrecord_application::services::plugin_actions::ActionTarget;

    for (language, entry, source) in [("js", "main.js", TOLD_JS), ("lua", "main.lua", TOLD_LUA)] {
        let rig = Rig::new(&format!("told-{language}"));
        let folder = rig.start(language, "widget");
        std::fs::write(folder.join(entry), source).unwrap();
        let description = folder.join("plugin.json");
        let text = std::fs::read_to_string(&description).unwrap();
        let mut json: serde_json::Value = serde_json::from_str(&text).unwrap();
        json["version"] = 6.into();
        json["host_api"] = "0.1.4".into();
        json["capabilities"] =
            serde_json::json!(["video-source", "read-scenes", "media-session", "hotkeys"]);
        std::fs::write(&description, json.to_string()).unwrap();

        let playing = NowPlaying {
            player: "Player".into(),
            title: "Song".into(),
            artist: String::new(),
            album: String::new(),
            playing: true,
            position: Duration::ZERO,
            length: Duration::ZERO,
            at: Instant::now(),
            art: Some(vec![1; 70_000].into()),
        };
        let scenes = std::sync::Arc::new(ScenesNow {
            active: Some("Game".into()),
            names: vec!["Game".into(), "Pause".into()],
        });
        let (mut pressed, mut shown) = (false, String::new());
        rig.run(|media| {
            media.tell_playing(Some(&playing));
            media.tell_scenes(&scenes);
            let _ = media.want_picture(Duration::ZERO);
            if let Shown::Text(text) = media.shown().1 {
                shown = text.to_string();
            }
            if shown.starts_with("Song 70000 | Game of 2") && !pressed {
                pressed = media.press("start");
            }
            shown == "Song 70000 | Game of 2 | 1"
        });
    }
}
