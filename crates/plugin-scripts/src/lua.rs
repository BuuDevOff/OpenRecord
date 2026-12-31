//! Scripts in Lua 5.4.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::path::Path;
use std::rc::Rc;

use mlua::{
    AnyUserData, Error, Function, HookTriggers, Lua, LuaOptions, LuaString, MetaMethod, StdLib,
    Table, UserData, UserDataMethods, Value, VmState,
};
use openrecord_plugins::protocol::media::{picture_bytes, MAX_BLOCK_SAMPLES, MAX_CHANNELS};
use serde_json::json;

use crate::buffers;
use crate::clock::TOO_LONG;
use crate::event::{Answer, Answering, Engine, Event, Fault, Given, InPlace};
use crate::files::Files;
use crate::host::{listen_call, start_of, stop_listening_call, whole, Host, LONG_PATH, MOST_TEXT};

const PRELUDE: &str = include_str!("prelude.lua");

/// How many instructions run between two looks at the clock.
const LOOK_EVERY: u32 = 10_000;

/// How deep the settings of a script may be nested.
const MAX_DEPTH: u8 = 8;

/// The memory of the pictures and sounds the script made, which the engine
/// does not count.
#[derive(Debug, Clone)]
struct Outside {
    used: Rc<Cell<usize>>,
    most: usize,
}

impl Outside {
    /// Count `bytes`, once what the script let go of is freed if needed.
    fn take(&self, lua: &Lua, bytes: usize) -> mlua::Result<Counted> {
        let fits = |most: usize| self.used.get().saturating_add(bytes) <= most;
        if !fits(self.most / 2) {
            lua.gc_collect()?;
        }
        if !fits(self.most) {
            return Err(Error::runtime("not enough memory"));
        }
        self.used.set(self.used.get() + bytes);
        Ok(Counted {
            outside: self.clone(),
            bytes,
        })
    }

    /// Memory that is Open Record's and goes after the call.
    fn lent(&self) -> Counted {
        Counted {
            outside: self.clone(),
            bytes: 0,
        }
    }
}

/// Bytes counted until dropped.
#[derive(Debug)]
struct Counted {
    outside: Outside,
    bytes: usize,
}

impl Drop for Counted {
    fn drop(&mut self) {
        let used = &self.outside.used;
        used.set(used.get().saturating_sub(self.bytes));
    }
}

/// The pixels of a picture, one value from 0 to 255 at each place from 1.
#[derive(Debug)]
struct Pixels {
    values: Vec<u8>,
    #[expect(dead_code, reason = "counted until it is dropped")]
    counted: Counted,
}

/// Samples of sound, one number at each place from 1.
#[derive(Debug)]
struct Samples {
    values: Vec<f32>,
    #[expect(dead_code, reason = "counted until it is dropped")]
    counted: Counted,
}

/// The place `at` from 1 in `length` values.
fn index(at: i64, length: usize) -> mlua::Result<usize> {
    let index = at.checked_sub(1).and_then(|at| usize::try_from(at).ok());
    index
        .filter(|&index| index < length)
        .ok_or_else(|| Error::runtime(format!("place {at} is outside 1 to {length}")))
}

/// The places `from` to `to`, both counted, all of them when left out.
fn range(
    from: Option<i64>,
    to: Option<i64>,
    length: usize,
) -> mlua::Result<std::ops::Range<usize>> {
    let start = from.map_or(Ok(0), |from| index(from, length))?;
    let end = to.map_or(Ok(length), |to| index(to, length).map(|to| to + 1))?;
    Ok(start..end.max(start))
}

impl UserData for Pixels {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Len, |_, this, ()| Ok(this.values.len()));
        methods.add_meta_method(MetaMethod::Index, |_, this, at: i64| {
            Ok(this.values[index(at, this.values.len())?])
        });
        methods.add_meta_method_mut(MetaMethod::NewIndex, |_, this, (at, value): (i64, f64)| {
            let at = index(at, this.values.len())?;
            this.values[at] = buffers::level(value);
            Ok(())
        });
        methods.add_method_mut(
            "fill",
            |_, this, (color, from, to): (LuaString, Option<i64>, Option<i64>)| {
                let color = color.as_bytes();
                if color.is_empty() {
                    return Err(Error::runtime("fill needs the bytes to repeat"));
                }
                let range = range(from, to, this.values.len())?;
                for chunk in this.values[range].chunks_mut(color.len()) {
                    chunk.copy_from_slice(&color[..chunk.len()]);
                }
                Ok(())
            },
        );
        methods.add_method(
            "read",
            |lua, this, (from, to): (Option<i64>, Option<i64>)| {
                lua.create_string(&this.values[range(from, to, this.values.len())?])
            },
        );
        methods.add_method_mut("write", |_, this, (at, bytes): (i64, LuaString)| {
            let bytes = bytes.as_bytes();
            let at = index(at, this.values.len())?;
            let place = this.values.get_mut(at..at + bytes.len());
            let place = place.ok_or_else(|| Error::runtime("write goes past the end"))?;
            place.copy_from_slice(&bytes);
            Ok(())
        });
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a sample is an f32: Lua has no smaller number than an f64"
)]
fn sample(value: f64) -> f32 {
    value as f32
}

impl UserData for Samples {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Len, |_, this, ()| Ok(this.values.len()));
        methods.add_meta_method(MetaMethod::Index, |_, this, at: i64| {
            Ok(this.values[index(at, this.values.len())?])
        });
        methods.add_meta_method_mut(MetaMethod::NewIndex, |_, this, (at, value): (i64, f64)| {
            let at = index(at, this.values.len())?;
            this.values[at] = sample(value);
            Ok(())
        });
        methods.add_method_mut("gain", |_, this, factor: f64| {
            let factor = sample(factor);
            this.values.iter_mut().for_each(|value| *value *= factor);
            Ok(())
        });
    }
}

/// One script.
pub(crate) struct LuaScript {
    lua: Lua,
    host: Rc<dyn Host>,
    plugin: Table,
    offered: Table,
    outside: Outside,
}

/// The name of a file's code in the engine's messages: `main.lua:12:`.
fn chunk_name(path: &str) -> String {
    format!("@{path}")
}

/// Parse every Lua file of the package, and run nothing.
pub(crate) fn check(files: &Files, entry: &str) -> Result<(), Fault> {
    let lua = Lua::new_with(StdLib::NONE, LuaOptions::default()).map_err(|e| not_started(&e))?;
    let others = files.names().filter(|path| *path != entry);
    for path in std::iter::once(entry).chain(others) {
        if Path::new(path).extension().is_none_or(|end| end != "lua") {
            continue;
        }
        let source = files.text(path).map_err(|why| Fault::new(&why))?;
        let chunk = lua.load(source).set_name(chunk_name(path));
        let chunk = chunk.set_mode(mlua::chunk::ChunkMode::Text);
        chunk.into_function().map_err(|error| fault(&error))?;
    }
    Ok(())
}

fn not_started(error: &Error) -> Fault {
    Fault::new(&format!("the Lua engine did not start: {error}"))
}

impl LuaScript {
    /// Load `entry` and run its top level.
    pub(crate) fn load(host: Rc<dyn Host>, entry: &str, memory: usize) -> Result<Self, Fault> {
        let libraries = StdLib::TABLE
            | StdLib::STRING
            | StdLib::MATH
            | StdLib::UTF8
            | StdLib::COROUTINE
            | StdLib::OS;
        let lua = Lua::new_with(libraries, LuaOptions::default()).map_err(|e| not_started(&e))?;
        let outside = Outside {
            used: Rc::default(),
            most: memory,
        };
        let offered = offer(&lua, &host, &outside).map_err(|error| not_started(&error))?;
        lua.set_memory_limit(memory).map_err(|e| not_started(&e))?;
        let clock = host.clock().clone();
        let look = HookTriggers::new().every_nth_instruction(LOOK_EVERY);
        lua.set_global_hook(look, move |_, debug| {
            if !clock.is_over() {
                return Ok(VmState::Continue);
            }
            let source = debug.source().short_src.map(std::borrow::Cow::into_owned);
            let (Some(source), Some(line)) = (source, debug.current_line()) else {
                return Err(Error::runtime(TOO_LONG));
            };
            let place = format!("{source}:{line}");
            // A trace does not follow the error out of a coroutine.
            let error = Error::runtime(format!("{place}: {TOO_LONG}"));
            clock.interrupted_at(place);
            Err(error)
        })
        .map_err(|error| not_started(&error))?;
        let source = host.files().text(entry).map_err(|why| Fault::new(&why))?;
        // Not taken down when the script fails to load, as in `serve`: what it
        // left to run as its memory goes would hide why.
        let lua = ManuallyDrop::new(lua);
        let chunk = lua.load(source).set_name(chunk_name(entry));
        let chunk = chunk.set_mode(mlua::chunk::ChunkMode::Text);
        let plugin: Value = host
            .clock()
            .time(|| chunk.eval())
            .map_err(|error| fault(&error))?;
        let Value::Table(plugin) = plugin else {
            let what = "the script has no plugin: end it with `return { ... }`";
            return Err(Fault::at(Some(entry), what));
        };
        Ok(Self {
            lua: ManuallyDrop::into_inner(lua),
            host,
            plugin,
            offered,
            outside,
        })
    }

    /// `given` as the script gets it. The memory it is given is added to
    /// `lent`.
    fn give(&self, given: Given, lent: &mut Vec<AnyUserData>) -> mlua::Result<Value> {
        Ok(match given {
            Given::Whole(number) => Value::Integer(number),
            Given::Yes(yes) => Value::Boolean(yes),
            Given::Text(text) => Value::String(self.lua.create_string(text)?),
            Given::Named(named) => Value::Table(self.lua.create_table_from(named)?),
            Given::Bytes(values) => {
                let counted = self.outside.lent();
                let pixels = self.lua.create_userdata(Pixels { values, counted })?;
                lent.push(pixels.clone());
                Value::UserData(pixels)
            }
            Given::Samples(values) => {
                let counted = self.outside.lent();
                let samples = self.lua.create_userdata(Samples { values, counted })?;
                lent.push(samples.clone());
                Value::UserData(samples)
            }
            Given::List(list) => {
                let table = self.lua.create_table()?;
                for item in list {
                    table.raw_push(self.give(item, lent)?)?;
                }
                Value::Table(table)
            }
            Given::Fields(fields) => {
                let table = self.lua.create_table()?;
                for (name, value) in fields {
                    table.raw_set(name, self.give(value, lent)?)?;
                }
                Value::Table(table)
            }
        })
    }

    fn ask(&self, event: Event, name: &str, lent: &mut Vec<AnyUserData>) -> mlua::Result<Made> {
        let (in_place, asked) = (event.in_place(), event.is_asked());
        let given = event
            .given()
            .map(|given| self.give(given, lent))
            .transpose()?;
        let function: Function = self.plugin.get(name)?;
        let answered: Value = function.call((self.offered.clone(), given.clone()))?;
        match (in_place, given) {
            (Some(kept), Some(Value::Table(given))) => match kept {
                InPlace::Samples => Ok(Made::Samples(sound(&given.get("samples")?)?)),
                InPlace::Pixels => Ok(Made::Pixels(picture(&given.get("rgba")?)?)),
            },
            _ if asked => made(&answered, name),
            _ => Ok(Made::Nothing),
        }
    }
}

impl Engine for LuaScript {
    fn takes(&self, event: &Event) -> bool {
        // Reading may run code of the script. If it fails it does so again
        // when the function is called, and that is told.
        let read = || self.plugin.get::<Value>(event.names().1);
        let function = self.host.clock().time(read);
        function.map_or(true, |function| !function.is_nil())
    }

    fn settings(&self) -> Result<Option<serde_json::Value>, Fault> {
        let read = || match self.plugin.get("settings")? {
            Value::Nil => Ok(None),
            settings => to_json(&settings, MAX_DEPTH, &mut { MOST_TEXT }).map(Some),
        };
        self.host
            .clock()
            .time(read)
            .map_err(|error| Fault::new(&format!("settings: {}", fault(&error))))
    }

    fn call(&self, event: Event, answer: &mut Answering<'_>) -> Result<(), Fault> {
        let (_, name) = event.names();
        let mut lent = Vec::new();
        let made = self
            .host
            .clock()
            .time(|| self.ask(event, name, &mut lent))
            .map_err(|error| fault(&error));
        let done = made.and_then(|made| {
            let handed = made.hand_to(answer);
            handed.map_err(|error| Fault::new(&format!("{name}: {}", message(&error))))
        });
        for buffer in lent {
            // Its memory goes now, whatever the script kept of it.
            let _ = buffer
                .borrow_mut::<Pixels>()
                .map(|mut lent| lent.values = Vec::new());
            let _ = buffer
                .borrow_mut::<Samples>()
                .map(|mut lent| lent.values = Vec::new());
        }
        done
    }
}

/// Pixels of the script: a buffer, or a text of bytes.
enum Picture {
    Buffer(AnyUserData),
    Text(LuaString),
}

/// Samples of the script: a buffer, or a list of numbers.
enum Sound {
    Buffer(AnyUserData),
    List(Vec<f32>),
}

/// What a script made, still in its memory.
enum Made {
    Nothing,
    Text(LuaString),
    Picture(u32, u32, Picture),
    Sound(u32, u8, Sound),
    Samples(Sound),
    Pixels(Picture),
}

impl Made {
    /// Lend it to `answer`, which runs no script.
    fn hand_to(&self, answer: &mut Answering<'_>) -> mlua::Result<()> {
        let pixels = |of: &Picture, then: &mut dyn FnMut(&[u8])| match of {
            Picture::Buffer(buffer) => buffer.borrow::<Pixels>().map(|held| then(&held.values)),
            Picture::Text(text) => {
                then(&text.as_bytes());
                Ok(())
            }
        };
        let samples = |of: &Sound, then: &mut dyn FnMut(&[f32])| match of {
            Sound::Buffer(buffer) => buffer.borrow::<Samples>().map(|held| then(&held.values)),
            Sound::List(list) => {
                then(list);
                Ok(())
            }
        };
        match self {
            Self::Nothing => answer(Answer::Nothing),
            Self::Text(text) => answer(Answer::Text(&start_of(&text.as_bytes()))),
            &Self::Picture(width, height, ref picture) => pixels(picture, &mut |rgba| {
                answer(Answer::Picture {
                    width,
                    height,
                    rgba,
                });
            })?,
            &Self::Sound(sample_rate, channels, ref sound) => samples(sound, &mut |samples| {
                answer(Answer::Sound {
                    sample_rate,
                    channels,
                    samples,
                });
            })?,
            Self::Samples(sound) => samples(sound, &mut |held| answer(Answer::Samples(held)))?,
            Self::Pixels(picture) => pixels(picture, &mut |held| answer(Answer::Pixels(held)))?,
        }
        Ok(())
    }
}

fn picture(value: &Value) -> mlua::Result<Picture> {
    match value {
        Value::UserData(buffer) if buffer.is::<Pixels>() => Ok(Picture::Buffer(buffer.clone())),
        Value::String(text) => Ok(Picture::Text(text.clone())),
        _ => Err(Error::runtime(
            "`rgba` must be pixels, from host.pixels or a string of bytes",
        )),
    }
}

fn sound(value: &Value) -> mlua::Result<Sound> {
    let wrong =
        || Error::runtime("`samples` must be samples, from host.samples or a list of numbers");
    match value {
        Value::UserData(buffer) if buffer.is::<Samples>() => Ok(Sound::Buffer(buffer.clone())),
        Value::Table(list) => {
            // One more than a block holds is refused with the size.
            let most = MAX_BLOCK_SAMPLES * u32::from(MAX_CHANNELS) + 1;
            let most = usize::try_from(most).unwrap_or(usize::MAX);
            let read = list.sequence_values::<f64>().take(most);
            let list = read
                .map(|value| value.map(sample))
                .collect::<Result<_, _>>();
            list.map(Sound::List).map_err(|_| wrong())
        }
        _ => Err(wrong()),
    }
}

/// What `draw` or `sound` returned.
fn made(answered: &Value, name: &str) -> mlua::Result<Made> {
    let whole = |of: &Table, field: &str| -> mlua::Result<u32> {
        let read = of.get(field);
        read.map_err(|_| Error::runtime(format!("`{field}` must be a whole number")))
    };
    match answered {
        Value::Nil => Ok(Made::Nothing),
        Value::String(text) if name == "draw" => Ok(Made::Text(text.clone())),
        Value::Table(of) if name == "draw" => Ok(Made::Picture(
            whole(of, "width")?,
            whole(of, "height")?,
            picture(&of.get("rgba")?)?,
        )),
        Value::Table(of) => Ok(Made::Sound(
            whole(of, "sample_rate")?,
            // Too many to count are refused with the size.
            u8::try_from(whole(of, "channels")?).unwrap_or(u8::MAX),
            sound(&of.get("samples")?)?,
        )),
        other => {
            let what = if name == "draw" {
                "draw returns a string, { width, height, rgba } or nil"
            } else {
                "sound returns { sample_rate, channels, samples } or nil"
            };
            let found = other.type_name();
            Err(Error::runtime(format!(
                "{what}, not a value of type {found}"
            )))
        }
    }
}

/// A table of settings as JSON: a list when it has a first item.
fn to_json(value: &Value, depth: u8, left: &mut usize) -> mlua::Result<serde_json::Value> {
    let wrong = |what: &str| Err(Error::runtime(what.to_owned()));
    let Some(depth) = depth.checked_sub(1) else {
        return wrong("they are nested too deep");
    };
    // The same text may be there many times over: what is made of it counts.
    let mut spend = |bytes: usize| {
        *left = left.checked_sub(bytes).ok_or_else(|| {
            Error::runtime(format!("they hold more than {} KiB", MOST_TEXT / 1024))
        })?;
        mlua::Result::Ok(())
    };
    spend(match value {
        Value::String(text) => text.as_bytes().len() + 1,
        _ => 1,
    })?;
    Ok(match value {
        Value::Boolean(yes) => json!(yes),
        Value::Integer(number) => json!(number),
        Value::Number(number) => json!(number),
        Value::String(text) => json!(text.to_string_lossy()),
        Value::Table(table) if table.raw_len() > 0 || table.is_empty() => {
            let items = table.sequence_values::<Value>();
            let items = items.map(|item| to_json(&item?, depth, left));
            serde_json::Value::Array(items.collect::<Result<_, _>>()?)
        }
        Value::Table(table) => {
            let mut fields = serde_json::Map::new();
            for pair in table.pairs::<LuaString, Value>() {
                let (key, value) = pair?;
                let name = whole(&key.as_bytes()).map(std::borrow::Cow::into_owned);
                let name = name.ok_or_else(|| Error::runtime("a key is too long"))?;
                *left = left.saturating_sub(name.len());
                fields.insert(name, to_json(&value, depth, left)?);
            }
            fields.into()
        }
        _ => return wrong("they hold a value that is no text, number, boolean or table"),
    })
}

/// The requests written as a table (ADR-0468).
fn offer_requests(lua: &Lua, host: &Rc<dyn Host>, to: &Table) -> mlua::Result<()> {
    /// `table` with the values left out taken from `first`.
    fn filled(table: Option<Table>, first: serde_json::Value) -> mlua::Result<serde_json::Value> {
        let mut asked = first;
        let Some(table) = table.filter(|table| !table.is_empty()) else {
            return Ok(asked);
        };
        let given = to_json(&Value::Table(table), MAX_DEPTH, &mut { MOST_TEXT })?;
        let (Some(asked), serde_json::Value::Object(given)) = (asked.as_object_mut(), given) else {
            return Err(Error::runtime("a table of names and values is needed"));
        };
        asked.extend(given);
        Ok(std::mem::take(asked).into())
    }
    let h = Rc::clone(host);
    let watch = move |_: &Lua, wanted: Option<Table>| {
        let first = json!({ "keyboard": false, "mouse": false, "gamepads": false });
        let asked = filled(wanted, first)?;
        h.request("watch-inputs", asked).map_err(Error::runtime)
    };
    to.set("watch_inputs", lua.create_function(watch)?)?;
    let h = Rc::clone(host);
    let actions = move |_: &Lua, actions: Table| {
        let actions = to_json(&Value::Table(actions), MAX_DEPTH, &mut { MOST_TEXT })?;
        let asked = json!({ "actions": actions });
        h.request("offer-actions", asked).map_err(Error::runtime)
    };
    to.set("offer_actions", lua.create_function(actions)?)
}

/// Set up the engine for a script, and give the `host` it is called with.
fn offer(lua: &Lua, host: &Rc<dyn Host>, outside: &Outside) -> mlua::Result<Table> {
    /// A function of the script that runs `$body` with the host.
    macro_rules! function {
        ($host:ident, $lua:ident, |$($arg:ident: $type:ty),*| $body:expr) => {{
            let $host = Rc::clone(host);
            lua.create_function(move |$lua, ($($arg,)*): ($($type,)*)| {
                let _ = $lua;
                $body
            })?
        }};
    }
    let printer: Function = lua.load(PRELUDE).set_name("=openrecord").eval()?;
    let log = function!(h, lua, |text: LuaString| {
        h.log(&start_of(&text.as_bytes()));
        Ok(())
    });
    let print: Function = printer.call(log)?;
    lua.globals().set("print", print.clone())?;
    lua.globals().set("require", require(lua, host)?)?;
    let to = lua.create_table()?;
    to.set("log", print)?;
    to.set("plugin_id", host.plugin_id())?;
    to.set("version", host.version())?;
    let notify = function!(h, lua, |text: LuaString| {
        match whole(&text.as_bytes()) {
            Some(text) => h.notify(&text).map_err(Error::runtime),
            None => Ok(h.too_long("notify")),
        }
    });
    to.set("notify", notify)?;
    let store = function!(h, lua, |key: LuaString, value: LuaString| {
        match (whole(&key.as_bytes()), whole(&value.as_bytes())) {
            (Some(key), Some(value)) => h.store(&key, &value).map_err(Error::runtime),
            _ => Ok(h.too_long("store")),
        }
    });
    to.set("store", store)?;
    offer_requests(lua, host, &to)?;
    let load = function!(h, lua, |key: LuaString| {
        Ok(whole(&key.as_bytes()).and_then(|key| h.load(&key)))
    });
    to.set("load", load)?;
    let holds = function!(h, lua, |name: LuaString| {
        Ok(whole(&name.as_bytes()).is_some_and(|name| h.holds(&name)))
    });
    to.set("holds", holds)?;
    let read_text = function!(h, lua, |path: LuaString| {
        let path = path.as_bytes();
        let path = whole(&path).ok_or_else(|| Error::runtime(LONG_PATH))?;
        h.files().text(&path).map_err(Error::runtime)
    });
    to.set("read_text", read_text)?;
    let read_bytes = function!(h, lua, |path: LuaString| {
        let path = path.as_bytes();
        let path = whole(&path).ok_or_else(|| Error::runtime(LONG_PATH))?;
        let bytes = h.files().read(&path).map_err(Error::runtime)?;
        lua.create_string(bytes)
    });
    to.set("read_bytes", read_bytes)?;
    offer_buffers(lua, &to, outside)?;
    offer_listening(lua, &to, host)?;
    Ok(to)
}

/// The part of `host` for the sounds of the mixer.
fn offer_listening(lua: &Lua, to: &Table, host: &Rc<dyn Host>) -> mlua::Result<()> {
    let h = Rc::clone(host);
    let listen = lua.create_function(move |_, (listener, wanted): (f64, Option<Table>)| {
        let of = |key: &str, otherwise: f64| match &wanted {
            Some(wanted) => Ok(wanted.get::<Option<f64>>(key)?.unwrap_or(otherwise)),
            None => mlua::Result::Ok(otherwise),
        };
        let numbers = [of("bands", 0.0)?, of("wave", 0.0)?, of("per_second", 30.0)?];
        let sound = wanted
            .as_ref()
            .map(|wanted| wanted.get::<Option<LuaString>>("sound"));
        let sound = sound.transpose()?.flatten();
        let call = match &sound {
            Some(sound) => {
                let sound = sound.as_bytes();
                listen_call(listener, whole(&sound).as_deref(), numbers)
            }
            None => listen_call(listener, Some(""), numbers),
        };
        h.listen(call).map_err(Error::runtime)
    })?;
    to.set("listen", listen)?;
    let h = Rc::clone(host);
    let stop = lua.create_function(move |_, listener: f64| {
        h.listen(stop_listening_call(listener))
            .map_err(Error::runtime)
    })?;
    to.set("stop_listening", stop)
}

/// The part of `host` for pictures and sound.
fn offer_buffers(lua: &Lua, to: &Table, outside: &Outside) -> mlua::Result<()> {
    let memory = outside.clone();
    let pixels = lua.create_function(move |lua, (width, height): (u32, u32)| {
        let bytes = picture_bytes(width, height).and_then(|bytes| usize::try_from(bytes).ok());
        let bytes =
            bytes.ok_or_else(|| Error::runtime("a picture has at most 3840 x 2160 pixels"))?;
        let counted = memory.take(lua, bytes)?;
        let values = vec![0; bytes];
        Ok(Pixels { values, counted })
    })?;
    to.set("pixels", pixels)?;
    let memory = outside.clone();
    let samples = lua.create_function(move |lua, count: u32| {
        if count > MAX_BLOCK_SAMPLES * u32::from(MAX_CHANNELS) {
            return Err(Error::runtime(
                "a block has at most 8192 samples of 8 channels",
            ));
        }
        let count = usize::try_from(count).map_err(Error::external)?;
        let counted = memory.take(lua, count * size_of::<f32>())?;
        let values = vec![0.0; count];
        Ok(Samples { values, counted })
    })?;
    to.set("samples", samples)?;
    let recolor = lua.create_function(|_, (picture, tables): (Table, Table)| {
        let mut read = [None; 4];
        for (slot, name) in read.iter_mut().zip(["red", "green", "blue", "alpha"]) {
            let levels: Option<Table> = tables.get(name)?;
            let levels = levels.map(|levels| numbers(&levels, 256)).transpose()?;
            let table = levels.map(|levels| buffers::table(&levels));
            *slot = table.transpose().map_err(Error::runtime)?;
        }
        edit(&picture, |rgba| buffers::recolor(rgba, &read))
    })?;
    to.set("recolor", recolor)?;
    let mix = lua.create_function(|_, (picture, matrix): (Table, Table)| {
        let rows = buffers::rows(&numbers(&matrix, 12)?).map_err(Error::runtime)?;
        edit(&picture, |rgba| buffers::mix(rgba, &rows))
    })?;
    to.set("color_matrix", mix)
}

/// The numbers of `list`, one more than `most` at most: no caller takes that
/// many.
fn numbers(list: &Table, most: usize) -> mlua::Result<Vec<f64>> {
    list.sequence_values().take(most + 1).collect()
}

fn edit(picture: &Table, change: impl FnOnce(&mut [u8])) -> mlua::Result<()> {
    let rgba: Value = picture.get("rgba")?;
    let buffer = rgba.as_userdata().filter(|buffer| buffer.is::<Pixels>());
    let buffer = buffer.ok_or_else(|| Error::runtime("`rgba` must be pixels, from host.pixels"))?;
    change(&mut buffer.borrow_mut::<Pixels>()?.values);
    Ok(())
}

/// `require` for the files of the package: `lib.colors` and `lib/colors`
/// are `lib/colors.lua`.
fn require(lua: &Lua, host: &Rc<dyn Host>) -> mlua::Result<Function> {
    let files = Rc::clone(host.files());
    // None while a file is being read, so that two that need each other are
    // told so.
    let loaded = RefCell::<HashMap<String, Option<Value>>>::default();
    lua.create_function(move |lua, name: LuaString| {
        let name = name.as_bytes();
        let name = whole(&name).ok_or_else(|| Error::runtime(LONG_PATH))?;
        let stem = name.strip_suffix(".lua").unwrap_or(&name);
        let path = format!("{}.lua", stem.trim_start_matches("./").replace('.', "/"));
        let known = loaded.borrow().get(&path).cloned();
        match known {
            Some(Some(value)) => return Ok(value),
            Some(None) => {
                return Err(Error::runtime(format!("`{path}` requires itself")));
            }
            None => {}
        }
        if !files.has(&path) {
            let what =
                format!("cannot require `{name}`: `{path}` is not a file of this plugin's package");
            return Err(Error::runtime(what));
        }
        let source = files.text(&path).map_err(Error::runtime)?;
        loaded.borrow_mut().insert(path.clone(), None);
        let chunk = lua.load(source).set_name(chunk_name(&path));
        let read = chunk.set_mode(mlua::chunk::ChunkMode::Text).eval::<Value>();
        let value = match read {
            Ok(Value::Nil) => Value::Boolean(true),
            Ok(value) => value,
            Err(error) => {
                loaded.borrow_mut().remove(&path);
                return Err(error);
            }
        };
        loaded.borrow_mut().insert(path, Some(value.clone()));
        Ok(value)
    })
}

/// The message of `error` alone, without a trace.
fn message(error: &Error) -> String {
    match error {
        Error::RuntimeError(text) => {
            let text = first_line(text);
            // A value raised in place of a text: its address says nothing.
            let raised = ["table: ", "userdata: ", "function: ", "thread: "];
            match raised.iter().find(|kind| text.starts_with(**kind)) {
                Some(kind) => format!("the script raised a {}", kind.trim_end_matches(": ")),
                None => text,
            }
        }
        Error::MemoryError(text) => first_line(text),
        Error::SyntaxError { message, .. } => first_line(message),
        Error::CallbackError { cause, .. } => message(cause),
        Error::BadArgument { pos, cause, .. } => {
            format!("argument {pos}: {}", message(cause))
        }
        other => first_line(&other.to_string()),
    }
}

fn first_line(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default();
    start_of(line.as_bytes()).into_owned()
}

/// What the user is told of `error`.
fn fault(error: &Error) -> Fault {
    let text = message(error);
    if matches!(error, Error::MemoryError(_)) || text == "not enough memory" {
        return Fault::at(
            place_in(error).as_deref(),
            "the script used all the memory it may have",
        );
    }
    // The engine writes the place itself, but for an error of the host.
    if place_at_start(&text).is_some() {
        return Fault::new(&text);
    }
    Fault::at(place_in(error).as_deref(), &text)
}

/// `main.lua:12` at the start of `line`, followed by `:`.
fn place_at_start(line: &str) -> Option<&str> {
    let end = line.find(".lua:")? + ".lua:".len();
    let digits = line[end..].bytes().take_while(u8::is_ascii_digit).count();
    let is_place = digits > 0 && line[end + digits..].starts_with(':');
    (is_place && !line[..end].contains(' ')).then(|| &line[..end + digits])
}

/// The first place of the script in the trace of `error`.
fn place_in(error: &Error) -> Option<String> {
    let trace = match error {
        Error::CallbackError { traceback, .. } => traceback.clone(),
        other => other.to_string(),
    };
    let mut lines = trace.lines().map(str::trim);
    lines.find_map(place_at_start).map(str::to_owned)
}
