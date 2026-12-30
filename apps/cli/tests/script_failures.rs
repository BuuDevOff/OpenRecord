//! What a script cannot do, and what the user is told when it goes wrong
//! (ADR-0454). Each one runs in its own process, under the system's
//! launcher, and ends without touching this one.

mod scripts;

use std::time::{Duration, Instant};

use scripts::Script;
use serde_json::json;

/// Run `source` as `main.js` or `main.lua` and give the reason it failed
/// with.
fn failure(name: &str, source: &str) -> String {
    let entry = if name.starts_with("js") {
        "main.js"
    } else {
        "main.lua"
    };
    let asks = json!(["notify", "video-source", "video-filter", "audio-source"]);
    let script = Script::start(name, &asks, &[(entry, source.as_bytes())]);
    script.failure()
}

/// `source`, whose `draw` is called.
fn failure_to_draw(name: &str, source: &str) -> String {
    let entry = if name.starts_with("js") {
        "main.js"
    } else {
        "main.lua"
    };
    let script = Script::start(
        name,
        &json!(["video-source"]),
        &[(entry, source.as_bytes())],
    );
    script.wait("the script to fail", |script, asked| {
        let _ = script.media.want_picture(Duration::ZERO);
        asked
            .changes
            .iter()
            .find_map(|change| change.reason.clone())
    })
}

#[test]
fn an_endless_loop_is_ended_with_its_place() {
    let start = Instant::now();
    let said = failure(
        "js-loop",
        "export default {\n  start() {\n    let n = 0;\n    while (true) n += 1;\n  },\n};\n",
    );
    // The engine knows the function it was in, not the line of the loop.
    assert_eq!(said, "main.js:2: a call took longer than 1 second");
    let said = failure(
        "lua-loop",
        "return {\n  start = function()\n    while true do end\n  end,\n}\n",
    );
    assert_eq!(said, "main.lua:3: a call took longer than 1 second");
    assert!(start.elapsed() < Duration::from_secs(30));
}

#[test]
fn a_loop_that_catches_everything_is_ended_too() {
    let said = failure(
        "js-stubborn",
        "function again() {\n  try { while (true) {} } finally { again(); }\n}\nagain();\nexport default {};\n",
    );
    assert!(said.ends_with("a call took longer than 1 second"), "{said}");
    let said = failure(
        "lua-stubborn",
        "while true do\n  pcall(function()\n    while true do end\n  end)\nend\n",
    );
    assert_eq!(said, "main.lua:3: a call took longer than 1 second");
    // In a coroutine, and inside one search that no hook interrupts.
    let said = failure(
        "lua-coroutine",
        "local run = coroutine.wrap(function()\n  while true do end\nend)\nrun()\nreturn {}\n",
    );
    assert_eq!(said, "main.lua:2: a call took longer than 1 second");
    let said = failure(
        "lua-search",
        "string.find(string.rep('a', 200), string.rep('a*', 100) .. 'b')\nreturn {}\n",
    );
    assert!(said.ends_with("a call took longer than 1 second"), "{said}");
    // Code that runs as the plugin is only looked at.
    let said = failure(
        "js-getter",
        "export default { get start() { while (true) {} } };\n",
    );
    assert!(said.ends_with("a call took longer than 1 second"), "{said}");
    let said = failure(
        "lua-getter",
        "return setmetatable({}, { __index = function() while true do end end })\n",
    );
    assert!(said.ends_with("a call took longer than 1 second"), "{said}");
    // Code that runs as an error is read.
    let endless = "const e = new Error('no luck'); Object.defineProperty(e, 'name', { get() { while (true) {} } });";
    for (name, source) in [
        (
            "js-error-start",
            format!("export default {{ start() {{ {endless} throw e; }} }};\n"),
        ),
        (
            "js-error-load",
            format!("{endless} Promise.reject(e);\nexport default {{}};\n"),
        ),
        (
            "js-error-job",
            format!(
                "{endless} Promise.resolve().then(() => {{ throw e; }});\nexport default {{}};\n"
            ),
        ),
        (
            "js-error-settings",
            format!("{endless}\nexport default {{ get settings() {{ throw e; }} }};\n"),
        ),
    ] {
        let said = failure(name, &source);
        assert!(said.ends_with("no luck"), "{name}: {said}");
    }
    // Code that runs as the memory of a script that failed goes.
    for (name, end) in [
        ("lua-gc", "error('no luck')"),
        ("lua-gc-nothing", "return 1"),
    ] {
        let source =
            format!("setmetatable({{}}, {{ __gc = function() while true do end end }})\n{end}\n");
        let said = failure(name, &source);
        assert!(
            said.contains("no luck") || said.contains("has no plugin"),
            "{name}: {said}"
        );
    }
    // Promises that make promises.
    let said = failure(
        "js-promises",
        "const again = () => { Promise.resolve().then(again); };\nagain();\nexport default {};\n",
    );
    assert!(said.ends_with("a call took longer than 1 second"), "{said}");
}

#[test]
fn memory_is_limited() {
    let said = failure(
        "js-memory",
        "const kept = [];\nwhile (true) kept.push(new Uint8Array(1 << 20));\nexport default {};\n",
    );
    assert!(said.contains("memory"), "{said}");
    let said = failure(
        "lua-memory",
        "local kept = {}\nwhile true do kept[#kept + 1] = string.rep('x', 1 << 20) end\n",
    );
    assert!(said.contains("memory"), "{said}");
    // Pictures are counted though the engine does not hold them.
    let said = failure(
        "lua-pictures",
        "return { start = function(host)\n  local kept = {}\n  while true do kept[#kept + 1] = host.pixels(1000, 1000) end\nend }\n",
    );
    assert!(
        said.starts_with("main.lua:3: ") && said.contains("memory"),
        "{said}"
    );
    // What is let go of is not.
    let source = "return { start = function(host)\n  for _ = 1, 100 do host.pixels(1000, 1000) end\n  error('went through')\nend }\n";
    assert_eq!(failure("lua-let-go", source), "main.lua:3: went through");
}

#[test]
fn a_deep_recursion_ends_as_an_error() {
    let said = failure(
        "js-deep",
        "const f = () => f() + 1;\nf();\nexport default {};\n",
    );
    assert!(
        said.starts_with("main.js:1: ") && said.contains("stack"),
        "{said}"
    );
    let said = failure(
        "lua-deep",
        "local function f() return f() + 1 end\nf()\nreturn {}\n",
    );
    assert!(
        said.contains("stack overflow") || said.contains("memory"),
        "{said}"
    );
}

#[test]
fn an_error_is_told_with_its_file_and_line() {
    for (name, source, told) in [
        (
            "js-throw",
            "export default { start() {\n  throw new Error('no luck');\n} };\n",
            "main.js:2: no luck",
        ),
        (
            "js-missing",
            "export default { start() {\n  fetch('https://example.org');\n} };\n",
            "main.js:2: ReferenceError: fetch is not defined",
        ),
        ("js-text", "throw 'only a text';\n", "only a text"),
        (
            "js-rejects",
            "export default { async start() {\n  throw new Error('later');\n} };\n",
            "main.js:2: later",
        ),
        (
            "js-floating",
            "export default { start() {\n  Promise.reject(new Error('nobody looks'));\n} };\n",
            "main.js:2: nobody looks",
        ),
        (
            "js-waits",
            "export default { async start() {\n  await new Promise(() => {});\n} };\n",
            "the promise never ends: nothing in a script can be waited for",
        ),
        (
            "js-nothing",
            "const plugin = {};\n",
            "main.js: the script has no plugin: write `export default definePlugin({ ... })`",
        ),
        (
            "js-lines",
            "export default { start() {\n  throw new Error('one\\ntwo\\u0007');\n} };\n",
            "main.js:2: one two",
        ),
        (
            "lua-throw",
            "return { start = function()\n  error('no luck')\nend }\n",
            "main.lua:2: no luck",
        ),
        (
            "lua-index",
            "return { start = function()\n  local a = nil; return a.b\nend }\n",
            "main.lua:2: attempt to index a nil value (local 'a')",
        ),
        (
            "lua-table",
            "error({})\n",
            "main.lua:1: the script raised a table",
        ),
        (
            "lua-host",
            "return { start = function(host)\n  host.read_text('other.txt')\nend }\n",
            "main.lua:2: `other.txt` is not a file of this plugin's package",
        ),
        (
            "lua-nothing",
            "local plugin = {}\n",
            "main.lua: the script has no plugin: end it with `return { ... }`",
        ),
    ] {
        let said = failure(name, source);
        assert!(said.starts_with(told), "{name}: {said}");
    }
    let said = failure("js-syntax", "export default {\n  start( {\n};\n");
    assert!(
        said.starts_with("main.js:") && said.contains("SyntaxError"),
        "{said}"
    );
    let said = failure("lua-syntax", "return {\n  start = = 1\n}\n");
    assert!(said.starts_with("main.lua:2: "), "{said}");
}

#[test]
fn nothing_of_the_system_is_there() {
    // Each line is a door that must be shut: the script says those that are
    // open.
    let said = failure(
        "js-doors",
        r#"
const doors = {
  process: () => process, require: () => require, std: () => std, os: () => os,
  fetch: () => fetch, XMLHttpRequest: () => XMLHttpRequest, WebSocket: () => WebSocket,
  Worker: () => Worker, setTimeout: () => setTimeout, performance: () => performance,
  bjson: () => bjson, scriptArgs: () => scriptArgs, print: () => print,
  navigator: () => navigator, WebAssembly: () => WebAssembly,
  transfer: () => new ArrayBuffer(1).transfer(),
  transferToFixedLength: () => new ArrayBuffer(1).transferToFixedLength(),
  transferToImmutable: () => new ArrayBuffer(1).transferToImmutable(),
};
// What an engine may do with memory it is lent, known to be harmless.
const known = ["constructor", "byteLength", "maxByteLength", "resizable", "resize", "detached", "immutable", "slice", Symbol.toStringTag];
for (const key of Reflect.ownKeys(ArrayBuffer.prototype)) {
  if (!known.includes(key)) doors[`ArrayBuffer ${String(key)}`] = () => {};
}
for (const key of Reflect.ownKeys(ArrayBuffer)) {
  if (!["length", "name", "prototype", "isView", Symbol.species].includes(key)) doors[`ArrayBuffer.${String(key)}`] = () => {};
}
const open = Object.keys(doors).filter((name) => { try { doors[name](); return true; } catch { return false; } });
const names = [];
for (const name of ["std", "os", "qjs:std", "qjs:os", "bjson", "node:fs", "fs", "https://example.org/a.js", "/etc/passwd", "C:/Windows/win.ini", "../main.js", "./../../x.js", "./openrecord-plugin.json"]) {
  try { await import(name); names.push(name); } catch {}
}
throw new Error(`open: ${open.join()}; imported: ${names.join()}.`);
"#,
    );
    assert!(said.ends_with("open: ; imported: ."), "{said}");
    let said = failure(
        "lua-doors",
        r#"
local open = {}
for _, name in ipairs({ "io", "debug", "package", "dofile", "loadfile", "ffi", "jit" }) do
  if _G[name] ~= nil then open[#open + 1] = name end
end
for _, name in ipairs({ "execute", "exit", "getenv", "remove", "rename", "tmpname", "setlocale" }) do
  if os[name] ~= nil then open[#open + 1] = "os." .. name end
end
if string.dump then open[#open + 1] = "string.dump" end
if ("").dump then open[#open + 1] = "dump" end
for _, mode in ipairs({ "b", "bt", "t" }) do
  if load("\27Lua", "x", mode) then open[#open + 1] = "bytecode " .. mode end
end
if load("\27Lua") then open[#open + 1] = "bytecode" end
if load(function() return nil end) == nil then open[#open + 1] = "no load" end
for _, name in ipairs({ "io", "os", "../main", "..main", "/etc/passwd", "C:/x", "openrecord-plugin" }) do
  if pcall(require, name) then open[#open + 1] = "require " .. name end
end
assert(type(os.time()) == "number" and type(os.date()) == "string" and os.clock())
assert(load("return 1 + 1")() == 2 and load("return a", "x", "t", { a = 3 })() == 3)
error("open: " .. table.concat(open, ","))
"#,
    );
    assert!(said.ends_with("open:"), "{said}");
}

#[test]
fn an_import_from_outside_the_package_is_refused() {
    let said = failure(
        "js-import",
        "\nimport fs from \"fs\";\nexport default {};\n",
    );
    assert!(said.contains("cannot import `fs`"), "{said}");
    let said = failure(
        "js-outside",
        "import \"../../secret.js\";\nexport default {};\n",
    );
    assert!(said.contains("cannot import `../../secret.js`"), "{said}");
    let said = failure("lua-require", "\nlocal x = require('socket')\n");
    assert!(
        said.starts_with("main.lua:2: cannot require `socket`"),
        "{said}"
    );
}

#[test]
fn a_wrong_answer_says_what_was_expected() {
    for (name, source, told) in [
        ("js-number", "export default { draw() { return 12; } };", "draw returns a text, { width, height, rgba } or nothing, not a value of type int"),
        ("js-size", "export default { draw() { return { width: 2, height: 2, rgba: new Uint8Array(15) }; } };", "draw: a picture of 2 x 2 has 4 bytes for each pixel"),
        ("js-array", "export default { draw() { return { width: 1, height: 1, rgba: [1, 2, 3, 4] }; } };", "`rgba` must be a Uint8Array"),
        ("js-not-a-function", "export default { draw: 'text' };", ""),
        ("lua-boolean", "return { draw = function() return true end }", "draw returns a string, { width, height, rgba } or nil, not a value of type boolean"),
        ("lua-size", "return { draw = function(host) return { width = 2, height = 2, rgba = 'abc' } end }", "draw: a picture of 2 x 2 has 4 bytes for each pixel"),
        ("lua-pixels", "return { draw = function(host) return { width = 2, height = 2 } end }", "`rgba` must be pixels"),
    ] {
        let said = failure_to_draw(name, source);
        assert!(said.contains(told), "{name}: {said}");
    }
    let said = failure(
        "js-settings",
        "export default { settings: [{ type: 'slider', key: 'a', label: 'A' }] };",
    );
    assert!(said.starts_with("settings: "), "{said}");
    let said = failure(
        "lua-settings",
        "return { settings = { { type = 'toggle', key = 'NO', label = 'A', default = true } } }",
    );
    assert!(said.starts_with("settings: "), "{said}");
}

#[test]
fn a_script_that_fails_is_started_again() {
    let source = "export default { start() { throw new Error('again'); } };";
    let script = Script::start("restarts", &json!([]), &[("main.js", source.as_bytes())]);
    script.wait("a second start", |script, _| {
        (script.starts() >= 2).then_some(())
    });
}
