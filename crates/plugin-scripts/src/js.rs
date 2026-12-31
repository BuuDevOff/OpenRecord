//! Scripts in JavaScript, in QuickJS.

use std::cell::{Cell, RefCell};
use std::mem::ManuallyDrop;
use std::rc::Rc;

use openrecord_plugins::manifest::ScriptLanguage;
use rquickjs::function::{Args, Func};
use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::module::Declared;
use rquickjs::{
    context::intrinsic, Array, ArrayBuffer, CString, CatchResultExt, CaughtError, Coerced, Context,
    Ctx, Exception, Function, IntoJs, Module, Object, Persistent, Promise, Runtime, TypedArray,
    Value,
};

use crate::buffers;
use crate::clock::TOO_LONG;
use crate::event::{Answer, Answering, Engine, Event, Fault, Given, InPlace};
use crate::files::{beside, Files};
use crate::host::{listen_call, start_of, stop_listening_call, whole, Host, LONG_PATH};

/// The module every script may import, for `definePlugin`.
const KIT: &str = "openrecord";
const KIT_SOURCE: &str = "export function definePlugin(plugin) { return plugin; }\n";

/// Builds `host` and `console` out of the functions below.
const PRELUDE: &str = include_str!("prelude.js");

/// The part of the stack the engine keeps to.
const STACK_BYTES: usize = 2 * 1024 * 1024;

/// What the language is given: all of it but what tells time finely and
/// what only browsers have.
type Offered = (
    intrinsic::Date,
    intrinsic::Eval,
    intrinsic::RegExpCompiler,
    intrinsic::RegExp,
    intrinsic::Json,
    intrinsic::Proxy,
    intrinsic::MapSet,
    intrinsic::TypedArrays,
    intrinsic::Promise,
    intrinsic::WeakRef,
);

/// The rejections of promises nobody handled yet, and the last one's error.
#[derive(Debug, Default)]
struct Rejected {
    count: Cell<u32>,
    last: RefCell<Option<Fault>>,
}

/// One script.
pub(crate) struct Js {
    host: Rc<dyn Host>,
    /// What it exports, and `host` as it sees it.
    plugin: Persistent<Object<'static>>,
    offered: Persistent<Object<'static>>,
    rejected: Rc<Rejected>,
    /// Last: the engine aborts when a value outlives it.
    context: ManuallyDrop<Context>,
}

struct Resolve(Rc<Files>);

impl Resolver for Resolve {
    fn resolve<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<String> {
        if name == KIT {
            return Ok(name.to_owned());
        }
        let found = beside(base, name).and_then(|path| {
            let with_end = format!("{path}.js");
            [path, with_end].into_iter().find(|path| self.0.has(path))
        });
        found.ok_or_else(|| {
            let message = format!("cannot import `{name}`: a script imports \"{KIT}\" and the files of its own package, such as ./other.js");
            Exception::throw_reference(ctx, &message)
        })
    }
}

impl Loader for Resolve {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js, Declared>> {
        if name == KIT {
            return Module::declare(ctx.clone(), name, KIT_SOURCE);
        }
        let source = self.0.text(name).map_err(|why| throw(ctx, &why))?;
        Module::declare(ctx.clone(), name, source)
    }
}

fn throw(ctx: &Ctx<'_>, message: &str) -> rquickjs::Error {
    Exception::throw_message(ctx, message)
}

fn engine(files: &Rc<Files>, memory: usize) -> rquickjs::Result<(Runtime, Context)> {
    let runtime = Runtime::new()?;
    runtime.set_memory_limit(memory);
    runtime.set_max_stack_size(STACK_BYTES);
    runtime.set_loader(Resolve(Rc::clone(files)), Resolve(Rc::clone(files)));
    let context = Context::custom::<Offered>(&runtime)?;
    Ok((runtime, context))
}

fn not_started(error: &rquickjs::Error) -> Fault {
    Fault::new(&format!("the JavaScript engine did not start: {error}"))
}

/// Parse the script and what it imports, and run nothing.
pub(crate) fn check(files: &Rc<Files>, entry: &str) -> Result<(), Fault> {
    let (_runtime, context) = engine(files, usize::MAX).map_err(|error| not_started(&error))?;
    let source = files.text(entry).map_err(|why| Fault::new(&why))?;
    context.with(|ctx| {
        Module::declare(ctx.clone(), entry, source)
            .map(drop)
            .catch(&ctx)
            .map_err(|error| fault(&error))
    })
}

impl Js {
    /// Load `entry` and run its top level.
    pub(crate) fn load(host: Rc<dyn Host>, entry: &str, memory: usize) -> Result<Self, Fault> {
        let (runtime, context) =
            engine(host.files(), memory).map_err(|error| not_started(&error))?;
        let clock = host.clock().clone();
        runtime.set_interrupt_handler(Some(Box::new(move || clock.is_over())));
        let rejected = Rc::new(Rejected::default());
        let seen = Rc::clone(&rejected);
        runtime.set_host_promise_rejection_tracker(Some(Box::new(
            move |ctx, _promise, reason, handled| {
                if handled {
                    seen.count.set(seen.count.get().saturating_sub(1));
                } else {
                    seen.count.set(seen.count.get() + 1);
                    *seen.last.borrow_mut() = Some(fault(&caught(&ctx, reason)));
                }
            },
        )));
        let source = host.files().text(entry).map_err(|why| Fault::new(&why))?;
        let clock = host.clock().clone();
        // Never taken down, as in `serve`: a script that fails to load is told
        // of whatever it left behind.
        let context = ManuallyDrop::new(context);
        let (plugin, offered) = context.with(|ctx| {
            let offered = offered(&ctx, &host).catch(&ctx).map_err(|e| fault(&e))?;
            let plugin = clock.time(|| {
                let run = || {
                    let (module, done) = Module::declare(ctx.clone(), entry, source)?.eval()?;
                    done.finish::<()>()?;
                    module.get::<_, Value<'_>>("default")
                };
                run().catch(&ctx).map_err(|error| fault(&error))
            })?;
            let plugin = plugin.into_object().filter(|plugin| !plugin.is_function());
            let plugin = plugin.ok_or_else(|| {
                let what = "the script has no plugin: write `export default definePlugin({ ... })`";
                Fault::at(Some(entry), what)
            })?;
            Ok::<_, Fault>((
                Persistent::save(&ctx, plugin),
                Persistent::save(&ctx, offered),
            ))
        })?;
        let script = Self {
            host,
            plugin,
            offered,
            rejected,
            context,
        };
        script.finish_loading()?;
        Ok(script)
    }

    /// Run what the top level left to do.
    fn finish_loading(&self) -> Result<(), Fault> {
        self.context.with(|ctx| {
            // An error may have getters: it is read against the clock too.
            let drained = || drain(&ctx).catch(&ctx);
            let clock = self.host.clock();
            clock.time(|| drained().map_err(|error| self.said(&error)))
        })?;
        self.check_rejected()
    }

    /// Call `function` of `plugin`, wait for its promise if it gives one,
    /// and run what it left to do.
    fn run<'js>(
        &self,
        ctx: &Ctx<'js>,
        plugin: &Object<'js>,
        function: &Function<'js>,
        given: Option<Value<'js>>,
    ) -> Result<Value<'js>, CaughtError<'js>> {
        let call = || {
            let mut args = Args::new(ctx.clone(), 2);
            args.this(plugin.clone())?;
            args.push_arg(self.offered.clone().restore(ctx)?)?;
            if let Some(given) = given {
                args.push_arg(given)?;
            }
            let value: Value<'js> = args.apply(function)?;
            match value.as_promise() {
                Some(promise) => wait_for(ctx, promise),
                None => Ok(value),
            }
        };
        let value = call().catch(ctx)?;
        drain(ctx).catch(ctx)?;
        Ok(value)
    }

    /// The error of a promise nobody handles, if one was rejected.
    fn check_rejected(&self) -> Result<(), Fault> {
        let last = self.rejected.last.take();
        match (self.rejected.count.replace(0), last) {
            (1.., Some(fault)) => Err(fault),
            _ => Ok(()),
        }
    }
}

fn drain(ctx: &Ctx<'_>) -> rquickjs::Result<()> {
    match ctx.drain_jobs() {
        Ok(()) => Ok(()),
        Err(error) => {
            let value = error.into_value(ctx)?;
            Err(ctx.throw(value))
        }
    }
}

fn wait_for<'js>(ctx: &Ctx<'js>, promise: &Promise<'js>) -> rquickjs::Result<Value<'js>> {
    match promise.finish() {
        Err(rquickjs::Error::WouldBlock) => Err(throw(
            ctx,
            "the promise never ends: nothing in a script can be waited for",
        )),
        done => done,
    }
}

impl Engine for Js {
    fn takes(&self, event: &Event) -> bool {
        self.context.with(|ctx| {
            let read = || {
                let plugin = self.plugin.clone().restore(&ctx)?;
                let function: Value<'_> = plugin.get(event.names().0)?;
                rquickjs::Result::Ok(!function.is_undefined() && !function.is_null())
            };
            // A getter is code of the script too. If it fails it does so
            // again when the function is called, and that is told.
            let taken = self.host.clock().time(|| read().catch(&ctx));
            taken.unwrap_or(true)
        })
    }

    fn list(&self, name: &'static str) -> Result<Option<serde_json::Value>, Fault> {
        self.context.with(|ctx| {
            let read = || {
                let plugin = self.plugin.clone().restore(&ctx)?;
                let list: Value<'_> = plugin.get(name)?;
                let Some(text) = ctx.json_stringify(list)? else {
                    return Ok(None);
                };
                let text = text.to_cstring()?;
                let read = whole(text.as_bytes()).map(std::borrow::Cow::into_owned);
                read.map(Some)
                    .ok_or_else(|| throw(&ctx, &format!("{name}: they hold more than 64 KiB")))
            };
            let read = || read().catch(&ctx).map_err(|error| fault(&error));
            let text: Option<String> = self.host.clock().time(read)?;
            text.map(|text| serde_json::from_str(&text))
                .transpose()
                .map_err(|error| Fault::new(&format!("{name}: {error}")))
        })
    }

    fn call(&self, event: Event, answer: &mut Answering<'_>) -> Result<(), Fault> {
        let (name, _) = event.names();
        let (in_place, asked) = (event.in_place(), event.is_asked());
        self.context.with(|ctx| {
            // The memory lent to the script, taken back after the call.
            let mut lent = Vec::new();
            let run = || {
                let start = || {
                    let plugin = self.plugin.clone().restore(&ctx)?;
                    let given = event.given().map(|given| give(&ctx, given, &mut lent));
                    let given = given.transpose()?;
                    let function: Function<'_> = plugin.get(name)?;
                    Ok((plugin, function, given))
                };
                let (plugin, function, given) = start().catch(&ctx)?;
                let answered = self.run(&ctx, &plugin, &function, given.clone())?;
                match in_place {
                    Some(kept) => changed(given.as_ref(), kept),
                    None if asked => made(&answered, name),
                    None => Ok(Made::Nothing),
                }
                .catch(&ctx)
            };
            // An error may have getters: it is read against the clock too.
            let clock = self.host.clock();
            let called = clock.time(|| run().map_err(|error| self.said(&error)));
            let done = called.and_then(|made| {
                self.check_rejected()?;
                made.hand_to(answer)
                    .map_err(|why| Fault::new(&format!("{name}: {why}")))
            });
            for mut buffer in lent {
                buffer.detach();
            }
            done
        })
    }
}

impl Js {
    /// The fault of `error`, which is told alone.
    fn said(&self, error: &CaughtError<'_>) -> Fault {
        self.rejected.last.take();
        self.rejected.count.set(0);
        fault(error)
    }
}

/// What a script made, still in its memory.
enum Made<'js> {
    Nothing,
    Text(String),
    Picture(u32, u32, TypedArray<'js, u8>),
    Sound(u32, u8, TypedArray<'js, f32>),
    Samples(TypedArray<'js, f32>),
    Pixels(TypedArray<'js, u8>),
}

impl Made<'_> {
    /// Lend it to `answer`, which runs no script.
    fn hand_to(&self, answer: &mut Answering<'_>) -> Result<(), String> {
        answer(match self {
            Self::Nothing => Answer::Nothing,
            Self::Text(text) => Answer::Text(text),
            Self::Picture(width, height, rgba) => Answer::Picture {
                width: *width,
                height: *height,
                rgba: pixels(rgba)?,
            },
            Self::Sound(sample_rate, channels, samples) => Answer::Sound {
                sample_rate: *sample_rate,
                channels: *channels,
                samples: self::samples(samples)?,
            },
            Self::Samples(samples) => Answer::Samples(self::samples(samples)?),
            Self::Pixels(rgba) => Answer::Pixels(pixels(rgba)?),
        });
        Ok(())
    }
}

const GONE: &str = "the array has no memory any more";

/// The pixels of `array`, where the engine keeps them.
#[expect(
    unsafe_code,
    reason = "reading a picture of the engine without copying it"
)]
fn pixels<'a>(array: &'a TypedArray<'_, u8>) -> Result<&'a [u8], String> {
    // SAFETY: no script runs while the slice is used: `Made::hand_to` alone
    // calls this, and what it gives the slice to writes it to the pipe and
    // returns before the engine is entered again.
    unsafe { array.as_bytes() }.ok_or_else(|| GONE.to_owned())
}

/// The samples of `array`, where the engine keeps them.
#[expect(
    unsafe_code,
    reason = "reading the sound of the engine without copying it"
)]
fn samples<'a>(array: &'a TypedArray<'_, f32>) -> Result<&'a [f32], String> {
    // `as_slice` panics on an array whose memory is gone.
    if array.as_raw().is_none() {
        return Err(GONE.to_owned());
    }
    // SAFETY: as in `pixels`. The language aligns a Float32Array to 4 bytes
    // in its buffer, and the engine's buffers are aligned to more.
    Ok(unsafe { array.as_slice() })
}

/// Change the bytes of `array` with `change`, where the engine keeps them.
#[expect(
    unsafe_code,
    reason = "changing a picture of the engine without copying it"
)]
fn edit(array: &TypedArray<'_, u8>, change: impl FnOnce(&mut [u8])) -> Result<(), String> {
    let mut bytes = array.as_raw().ok_or(GONE)?;
    // SAFETY: the pointer and the length are those of the array now. `change`
    // is Rust alone and cannot enter the engine, which has one thread, so
    // nothing else reads, moves or frees the memory meanwhile.
    change(unsafe { bytes.as_mut() });
    Ok(())
}

/// The samples or pixels of the event, once the script changed them: its
/// own, or others it put in their place.
fn changed<'js>(given: Option<&Value<'js>>, kept: InPlace) -> rquickjs::Result<Made<'js>> {
    let Some(given) = given.and_then(Value::as_object) else {
        return Ok(Made::Nothing);
    };
    Ok(match kept {
        InPlace::Samples => Made::Samples(field(given, "samples", "a Float32Array")?),
        InPlace::Pixels => Made::Pixels(field(given, "rgba", "a Uint8Array")?),
    })
}

/// What `draw` or `sound` returned.
fn made<'js>(answered: &Value<'js>, name: &str) -> rquickjs::Result<Made<'js>> {
    if answered.is_undefined() || answered.is_null() {
        return Ok(Made::Nothing);
    }
    if name == "draw" {
        if let Some(text) = answered.as_string() {
            let text = text.clone().to_cstring()?;
            return Ok(Made::Text(start_of(text.as_bytes()).into_owned()));
        }
    }
    let wrong = || {
        let what = if name == "draw" {
            "draw returns a text, { width, height, rgba } or nothing"
        } else {
            "sound returns { sampleRate, channels, samples } or nothing"
        };
        let found = answered.type_name();
        Exception::throw_type(
            answered.ctx(),
            &format!("{what}, not a value of type {found}"),
        )
    };
    let answered = answered.as_object().ok_or_else(wrong)?;
    if name == "draw" {
        return Ok(Made::Picture(
            field(answered, "width", "a whole number")?,
            field(answered, "height", "a whole number")?,
            field(answered, "rgba", "a Uint8Array")?,
        ));
    }
    let channels: u32 = field(answered, "channels", "a whole number")?;
    Ok(Made::Sound(
        field(answered, "sampleRate", "a whole number")?,
        // Too many to count are refused with the size.
        u8::try_from(channels).unwrap_or(u8::MAX),
        field(answered, "samples", "a Float32Array")?,
    ))
}

fn field<'js, T: rquickjs::FromJs<'js>>(
    of: &Object<'js>,
    name: &str,
    what: &str,
) -> rquickjs::Result<T> {
    let value: Value<'js> = of.get(name)?;
    let ctx = of.ctx().clone();
    T::from_js(&ctx, value)
        .map_err(|_| Exception::throw_type(&ctx, &format!("`{name}` must be {what}")))
}

/// `given` as the script gets it. The memory it is given is added to `lent`.
fn give<'js>(
    ctx: &Ctx<'js>,
    given: Given,
    lent: &mut Vec<ArrayBuffer<'js>>,
) -> rquickjs::Result<Value<'js>> {
    match given {
        Given::Whole(number) => number_of(number).into_js(ctx),
        Given::Yes(yes) => yes.into_js(ctx),
        Given::Text(text) => text.into_js(ctx),
        Given::Named(named) => named.into_js(ctx),
        Given::Bytes(bytes) => {
            let array = TypedArray::<u8>::new(ctx.clone(), bytes)?;
            lent.push(array.arraybuffer()?);
            Ok(array.into_value())
        }
        Given::Samples(samples) => {
            let array = TypedArray::<f32>::new(ctx.clone(), samples)?;
            lent.push(array.arraybuffer()?);
            Ok(array.into_value())
        }
        Given::List(list) => {
            let array = rquickjs::Array::new(ctx.clone())?;
            for (at, item) in list.into_iter().enumerate() {
                array.set(at, give(ctx, item, lent)?)?;
            }
            Ok(array.into_value())
        }
        Given::Fields(fields) => {
            let object = Object::new(ctx.clone())?;
            for (name, value) in fields {
                object.set(camel_case(name), give(ctx, value, lent)?)?;
            }
            Ok(object.into_value())
        }
    }
}

/// `sample_rate` as `sampleRate`.
fn camel_case(name: &str) -> String {
    let mut parts = name.split('_');
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let mut letters = part.chars();
        out.extend(letters.next().map(|first| first.to_ascii_uppercase()));
        out.push_str(letters.as_str());
    }
    out
}

/// A whole number as JavaScript holds it, exact up to 2^53: 285 years in
/// microseconds.
fn number_of(value: i64) -> f64 {
    const HALF: f64 = 4_294_967_296.0;
    let high = i32::try_from(value >> 32).unwrap_or(0);
    let low = u32::try_from(value & 0xffff_ffff).unwrap_or(0);
    f64::from(high) * HALF + f64::from(low)
}

/// The `host` of the script, out of plain functions.
fn offered<'js>(ctx: &Ctx<'js>, host: &Rc<dyn Host>) -> rquickjs::Result<Object<'js>> {
    /// A function of the script that runs `$body` with the host.
    macro_rules! function {
        ($host:ident, $ctx:ident, |$($arg:ident: $type:ty),*| $body:expr) => {{
            let $host = Rc::clone(host);
            Func::from(move |$ctx: Ctx<'js>, $($arg: $type),*| {
                let _ = &$ctx;
                $body
            })
        }};
    }
    let raw = Object::new(ctx.clone())?;
    raw.set("pluginId", host.plugin_id())?;
    raw.set("version", host.version())?;
    raw.set(
        "log",
        function!(h, ctx, |text: CString<'js>| h
            .log(&start_of(text.as_bytes()))),
    )?;
    let notify = function!(h, ctx, |text: CString<'js>| {
        let Some(text) = whole(text.as_bytes()) else {
            return Ok(h.too_long("notify"));
        };
        h.notify(&text).map_err(|e| throw(&ctx, &e))
    });
    raw.set("notify", notify)?;
    let store = function!(h, ctx, |key: CString<'js>, value: CString<'js>| {
        let (Some(key), Some(value)) = (whole(key.as_bytes()), whole(value.as_bytes())) else {
            return Ok(h.too_long("store"));
        };
        h.store(&key, &value).map_err(|e| throw(&ctx, &e))
    });
    raw.set("store", store)?;
    let request = function!(h, ctx, |name: CString<'js>, asked: CString<'js>| {
        let (Some(name), Some(asked)) = (whole(name.as_bytes()), whole(asked.as_bytes())) else {
            return Ok(h.too_long("a request"));
        };
        let asked = serde_json::from_str(&asked).map_err(|e| throw(&ctx, &e.to_string()))?;
        h.request(&name, asked).map_err(|e| throw(&ctx, &e))
    });
    raw.set("request", request)?;
    let load = function!(h, ctx, |key: CString<'js>| match whole(key.as_bytes())
        .and_then(|key| h.load(&key))
    {
        Some(value) => value.into_js(&ctx),
        None => Ok(Value::new_null(ctx.clone())),
    });
    raw.set("load", load)?;
    raw.set(
        "holds",
        function!(h, ctx, |name: CString<'js>| whole(name.as_bytes())
            .is_some_and(|name| h.holds(&name))),
    )?;
    let read_text = function!(h, ctx, |path: CString<'js>| {
        let path = whole(path.as_bytes()).ok_or_else(|| throw(&ctx, LONG_PATH))?;
        h.files().text(&path).map_err(|e| throw(&ctx, &e))
    });
    raw.set("readText", read_text)?;
    let read_bytes = function!(h, ctx, |path: CString<'js>| {
        let path = whole(path.as_bytes()).ok_or_else(|| throw(&ctx, LONG_PATH))?;
        let bytes = h.files().read(&path).map_err(|e| throw(&ctx, &e))?;
        TypedArray::<u8>::new_copy(ctx.clone(), bytes)
    });
    raw.set("readBytes", read_bytes)?;
    offer_listening(&raw, host)?;
    raw.set("recolor", Func::from(recolor))?;
    raw.set("colorMatrix", Func::from(color_matrix))?;
    let prelude: Function<'js> = ctx.eval(PRELUDE)?;
    prelude.call((raw,))
}

/// The part of `host` for the sounds of the mixer.
fn offer_listening<'js>(raw: &Object<'js>, host: &Rc<dyn Host>) -> rquickjs::Result<()> {
    let h = Rc::clone(host);
    let listen = move |ctx: Ctx<'js>,
                       listener: f64,
                       sound: CString<'js>,
                       bands: f64,
                       wave: f64,
                       per_second: f64| {
        let sound = whole(sound.as_bytes());
        let call = listen_call(listener, sound.as_deref(), [bands, wave, per_second]);
        h.listen(call).map_err(|e| throw(&ctx, &e))
    };
    raw.set("listen", Func::from(listen))?;
    let h = Rc::clone(host);
    let stop = move |ctx: Ctx<'js>, listener: f64| {
        let call = stop_listening_call(listener);
        h.listen(call).map_err(|e| throw(&ctx, &e))
    };
    raw.set("stopListening", Func::from(stop))
}

/// The numbers of `list`; none when it has more than `most`, which no caller
/// takes.
fn numbers(list: &Array<'_>, most: usize) -> rquickjs::Result<Vec<f64>> {
    if list.len() > most {
        return Ok(Vec::new());
    }
    list.iter().collect()
}

#[expect(clippy::needless_pass_by_value, reason = "as the engine calls it")]
fn recolor<'js>(
    ctx: Ctx<'js>,
    rgba: TypedArray<'js, u8>,
    tables: Array<'js>,
) -> rquickjs::Result<()> {
    let mut read = [None; 4];
    for (at, slot) in read.iter_mut().enumerate() {
        let levels: Option<Array<'js>> = tables.get(at)?;
        let levels = levels.map(|levels| numbers(&levels, 256)).transpose()?;
        let table = levels.map(|levels| buffers::table(&levels));
        *slot = table.transpose().map_err(|e| throw(&ctx, &e))?;
    }
    edit(&rgba, |rgba| buffers::recolor(rgba, &read)).map_err(|e| throw(&ctx, &e))
}

#[expect(clippy::needless_pass_by_value, reason = "as the engine calls it")]
fn color_matrix<'js>(
    ctx: Ctx<'js>,
    rgba: TypedArray<'js, u8>,
    matrix: Array<'js>,
) -> rquickjs::Result<()> {
    let rows = buffers::rows(&numbers(&matrix, 12)?).map_err(|e| throw(&ctx, &e))?;
    edit(&rgba, |rgba| buffers::mix(rgba, &rows)).map_err(|e| throw(&ctx, &e))
}

/// `reason`, thrown or rejected with.
fn caught<'js>(_ctx: &Ctx<'js>, reason: Value<'js>) -> CaughtError<'js> {
    let exception = reason.as_object().cloned().and_then(Exception::from_object);
    exception.map_or(CaughtError::Value(reason), CaughtError::Exception)
}

/// What `exception` has under `name`, as a text. A getter of the script may
/// run, so the clock has to.
fn text_of(exception: &Exception<'_>, name: &str) -> Option<String> {
    let read = || {
        let value: Option<Coerced<rquickjs::String<'_>>> = exception.get(name)?;
        let text = value.map(|text| text.0.to_cstring()).transpose()?;
        rquickjs::Result::Ok(text.map(|text| start_of(text.as_bytes()).into_owned()))
    };
    read().unwrap_or_else(|_| {
        // Its own error is not the one to tell.
        drop(exception.ctx().catch());
        None
    })
}

/// What the user is told of `error`. Code of the script may run: called
/// against the clock.
fn fault(error: &CaughtError<'_>) -> Fault {
    match error {
        CaughtError::Exception(exception) => {
            let name = text_of(exception, "name");
            let message = text_of(exception, "message").filter(|text| !text.is_empty());
            let message = match (name.filter(|name| name != "Error"), message) {
                // What the engine says once the clock is over.
                (Some(name), Some(message))
                    if name == "InternalError" && message == "interrupted" =>
                {
                    TOO_LONG.to_owned()
                }
                (Some(name), Some(message)) => format!("{name}: {message}"),
                (Some(only), None) | (None, Some(only)) => only,
                (None, None) => "an error without a message".to_owned(),
            };
            Fault::at(place(exception).as_deref(), &message)
        }
        CaughtError::Value(value) if value.is_null() => {
            Fault::new("the script used all the memory it may have")
        }
        CaughtError::Value(value) => {
            let thrown = value.as_string().cloned();
            let thrown = thrown.and_then(|text| text.to_cstring().ok());
            let thrown = thrown.map(|text| start_of(text.as_bytes()).into_owned());
            Fault::new(&thrown.unwrap_or_else(|| {
                format!("the script threw a value of type {}", value.type_name())
            }))
        }
        CaughtError::Error(rquickjs::Error::WouldBlock) => {
            Fault::new("the script waits for a promise that never ends")
        }
        CaughtError::Error(error) => Fault::new(&error.to_string()),
    }
}

/// `main.js:12`, the first place of the script in `exception`'s stack:
/// lines such as `at draw (main.js:12:5)` or `at main.js:12:5`.
fn place(exception: &Exception<'_>) -> Option<String> {
    let stack = text_of(exception, "stack")?;
    stack.lines().find_map(|line| {
        let line = line.trim().strip_prefix("at ")?;
        let inside = line.rsplit_once('(').map_or(line, |(_, inside)| inside);
        let (file_and_line, _column) = inside.trim_end_matches(')').rsplit_once(':')?;
        let (file, number) = file_and_line.rsplit_once(':')?;
        let known = number.parse::<u32>().is_ok() && ScriptLanguage::of(file).is_some();
        known.then(|| format!("{file}:{number}"))
    })
}
