//! What the host makes of a script's texts and lists, and what the script
//! keeps of the memory it is lent: neither is counted by the engine, so both
//! are bounded here.

use std::cell::RefCell;
use std::rc::Rc;

use super::offered::Heard;
use crate::clock::Clock;
use crate::event::{Engine, Event};
use crate::files::Files;
use crate::host::{Host, MOST_TEXT};
use crate::{js, lua};

const MEMORY: usize = 16 << 20;

/// Load `source`, have it filter `times` pictures of 4 MiB, and give what it
/// logged and the error it ended with.
fn run(name: &str, source: &str, times: usize) -> (Vec<String>, Option<String>) {
    let folder = std::env::temp_dir().join(format!("or-outside-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("main"), source).unwrap();
    let host = Rc::new(Heard {
        files: Rc::new(Files::of_one(&folder, "main", source.len())),
        clock: Clock::default(),
        logs: RefCell::default(),
        asked: RefCell::default(),
    });
    let shared = Rc::clone(&host) as Rc<dyn Host>;
    let loaded: Result<Box<dyn Engine>, _> = if name.starts_with("js") {
        js::Js::load(shared, "main", MEMORY).map(|script| Box::new(script) as _)
    } else {
        lua::LuaScript::load(shared, "main", MEMORY).map(|script| Box::new(script) as _)
    };
    let engine = loaded.unwrap();
    let filter = || Event::Filter {
        instance: 1,
        time_us: 0,
        width: 1024,
        height: 1024,
        rgba: vec![7; 4 << 20],
    };
    let read = engine.list("settings").map(drop);
    let ended = read.and_then(|()| (0..times).try_for_each(|_| engine.call(filter(), &mut |_| {})));
    drop(engine);
    std::fs::remove_dir_all(&folder).unwrap();
    (host.logs.take(), ended.err().map(|fault| fault.to_string()))
}

#[test]
fn a_script_keeps_none_of_the_memory_it_is_lent() {
    // Every method of a buffer there is, whatever its name.
    let source = r#"
const kept = [];
export default { filter(host, picture) {
  const { buffer } = picture.rgba;
  for (const name of Reflect.ownKeys(ArrayBuffer.prototype)) {
    if (name === "constructor" || name === "slice" || typeof name === "symbol") continue;
    try {
      const other = buffer[name]();
      if (other instanceof ArrayBuffer) kept.push(other);
    } catch {}
  }
  kept.push(buffer);
  host.log(kept.reduce((sum, one) => sum + one.byteLength, 0));
} };
"#;
    let (logs, ended) = run("js-lent", source, 20);
    assert_eq!(ended, None);
    assert_eq!(logs, vec![(4 << 20).to_string(); 20], "the last one alone");
}

#[test]
fn a_log_line_is_cut_before_it_leaves_the_engine() {
    let lua = r#"
return { filter = function(host)
  local long, all = string.rep("x", 1 << 20), {}
  for i = 1, 40 do all[i] = long end
  print(table.unpack(all))
  host.log(table.unpack(all))
  print("one", 2, nil, true)
  print(string.rep("\u{e9}", 40000))
end }
"#;
    let (logs, ended) = run("lua-log", lua, 1);
    assert_eq!(ended, None);
    assert_eq!(logs.len(), 4);
    assert!(
        logs.iter().all(|log| log.len() <= MOST_TEXT + 2),
        "too long"
    );
    assert_eq!(logs[2], "one\t2\tnil\ttrue");
    let js = r#"
export default { filter(host) { console.log("x".repeat(1 << 20), 1); host.log("y".repeat(1 << 20)); } };
"#;
    let (logs, ended) = run("js-log", js, 1);
    assert_eq!((logs.len(), ended), (2, None));
    assert!(logs.iter().all(|log| log.len() <= MOST_TEXT), "too long");
}

#[test]
fn a_text_too_long_for_a_message_is_refused_before_it_is_copied() {
    // This host says yes to whatever reaches it.
    let lua = r#"
return { filter = function(host)
  local long = string.rep("x", 1 << 20)
  assert(host.notify("short") and host.store("key", "short") and host.holds("notify"))
  assert(not host.notify(long) and not host.store("key", long) and not host.store(long, ""))
  assert(not host.holds(long) and host.load(long) == nil)
  for _, read in ipairs({ host.read_text, host.read_bytes, require }) do
    local done, why = pcall(read, long)
    assert(not done and #tostring(why) < 1000)
  end
end }
"#;
    let js = r#"
const check = (yes) => { if (!yes) throw new Error("wrong"); };
export default { filter(host) {
  const long = "x".repeat(1 << 20);
  check(host.notify("short") && host.store("key", "short") && host.holds("notify"));
  check(!host.notify(long) && !host.store("key", long) && !host.store(long, ""));
  check(!host.holds(long) && host.load(long) === null);
  for (const read of [host.readText, host.readBytes]) {
    try { read(long); check(false); } catch (error) { check(error.message.length < 1000 && error.message !== "wrong"); }
  }
} };
"#;
    for (name, source) in [("lua-long", lua), ("js-long", js)] {
        let (logs, ended) = run(name, source, 1);
        assert_eq!(ended, None, "{name}");
        assert_eq!(logs.len(), 3, "each refusal is told: {name}");
    }
}

#[test]
fn settings_that_repeat_a_long_text_are_refused() {
    let lua = r#"
local long, settings = string.rep("x", 20000), {}
for i = 1, 16 do settings[i] = { type = "toggle", key = "k" .. i, label = long, default = true } end
return { settings = settings }
"#;
    let js = r#"
const label = "x".repeat(20000);
export default { settings: Array.from({ length: 16 }, (_, i) => ({ type: "toggle", key: `k${i}`, label, default: true })) };
"#;
    for (name, source) in [("lua-settings", lua), ("js-settings", js)] {
        let ended = run(name, source, 0).1.unwrap();
        assert!(ended.contains("more than 64 KiB"), "{name}: {ended}");
    }
}

#[test]
fn a_list_too_long_for_a_table_of_colors_is_refused() {
    let lua = r"
return { filter = function(host, picture)
  local endless = setmetatable({}, { __index = function() return 1 end })
  assert(not pcall(host.recolor, picture, { red = endless }))
  assert(not pcall(host.color_matrix, picture, endless))
end }
";
    assert_eq!(run("lua-lists", lua, 1).1, None);
    // The outer list is made with a method that a script can replace.
    let js = r#"
export default { filter(host, picture) {
  const level = Array(1 << 16).fill(1);
  const refused = (call) => { try { call(); } catch (error) { return error.message.includes("256") || error.message.includes("12 numbers"); } };
  if (!refused(() => host.recolor(picture, { red: level }))) throw new Error("recolor");
  if (!refused(() => host.colorMatrix(picture, level))) throw new Error("matrix");
} };
"#;
    assert_eq!(run("js-lists", js, 1).1, None);
}
