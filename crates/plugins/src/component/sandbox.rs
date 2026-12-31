//! What a component runs in: the engine's configuration, the interfaces
//! it is linked to and the memory it may take (ADR-0064, ADR-0311).
//!
//! A component reaches nothing by itself: no file, socket, clock,
//! environment or other program. The world is
//! `wit/openrecord-plugin.wit`; WASI is not linked at all. Only the
//! interfaces a capability justifies are linked, and a component whose
//! imports or exports are not the world's is refused before any of its
//! code runs.

use std::sync::Arc;

use openrecord_application::ports::plugin_host::PluginHostError;
use openrecord_domain::plugin::Capability;
use thiserror::Error;
use wasmtime::component::types::{ComponentFunc, ComponentItem, Type};
use wasmtime::component::{Component, Instance, Linker, TypedFunc, Val};
use wasmtime::{Config, Engine, ResourceLimiter, Store, UpdateDeadline};

use super::budget::{Shared, TICK};
use crate::gate::{CapabilityGate, GateError, HostInterface};
use crate::protocol::{Outcome, Refusal, MAX_FRAME_BYTES};

/// Largest component Open Record compiles: 8 MiB. Compiling costs time
/// and memory no limit below covers.
pub const MAX_COMPONENT_BYTES: u64 = 8 * 1024 * 1024;

/// The package of the world, before an interface's name.
const PACKAGE: &str = "openrecord:plugin/";

/// The version of the world, after an interface's name.
const VERSION: &str = "@0.1.0";

/// The interface that only holds types: importing it gives nothing.
const TYPES: &str = "types";

/// The functions the world exports, both without parameter or result.
const EXPORTS: [&str; 2] = ["init", "tick"];

/// The function a component that holds `audio-source` exports besides, of
/// the world `sound-source` (ADR-0342).
const MAKE_SOUND: &str = "make-sound";

/// What [`MAKE_SOUND`] returns: samples per second, channels, and the
/// samples interleaved.
pub(super) type MadeSound = (u32, u32, Vec<f32>);

/// The names of `refusal`, in the world's order.
const REFUSALS: [&str; 4] = ["not-granted", "over-quota", "invalid", "failed"];

/// Bytes a component may hand the host in one call: a frame, and room
/// for the key and for JSON's escapes to be refused by the protocol
/// rather than here.
const CALL_BYTES: usize = 4 * MAX_FRAME_BYTES;

/// Core instances, tables and memories one component may have: a real
/// component is made of three or four modules.
const MAX_INSTANCES: usize = 32;

/// Bytes counted for one table element.
const TABLE_ELEMENT_BYTES: usize = 16;

/// Why a component is not one Open Record can run. Never holds a name
/// from the component.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum ComponentError {
    /// The file cannot be read.
    #[error("the component cannot be read")]
    Unreadable,
    /// The file is larger than [`MAX_COMPONENT_BYTES`].
    #[error("the component is larger than allowed")]
    TooLarge,
    /// The file is not a WebAssembly component this runtime compiles.
    #[error("the file is not a WebAssembly component")]
    NotAComponent,
    /// It imports something outside the world `openrecord:plugin`, such
    /// as WASI.
    #[error("the component imports something Open Record does not offer")]
    UnknownImport,
    /// It imports an interface of `openrecord:plugin` this build does not
    /// have.
    #[error("the component needs an interface this build does not have")]
    MissingInterface,
    /// It imports an interface no capability of its manifest justifies.
    #[error(transparent)]
    Gate(#[from] GateError),
    /// A function it imports or exports is not the world's.
    #[error("the component does not follow Open Record's plugin interface")]
    WrongShape,
}

impl ComponentError {
    /// What the plugin host port reports.
    #[must_use]
    pub const fn host_error(self) -> PluginHostError {
        match self {
            Self::MissingInterface => PluginHostError::Incompatible,
            Self::Gate(error) => error.host_error(),
            Self::Unreadable
            | Self::TooLarge
            | Self::NotAComponent
            | Self::UnknownImport
            | Self::WrongShape => PluginHostError::Invalid,
        }
    }
}

/// Does what a component asks. An error ends the component.
pub(super) trait Host: Send + 'static {
    fn log(&mut self, text: &str) -> wasmtime::Result<()>;
    fn notify(&mut self, text: &str) -> wasmtime::Result<Outcome>;
    fn store(&mut self, key: &str, value: &str) -> wasmtime::Result<Outcome>;
    fn load(&mut self, key: &str) -> Result<Option<String>, Refusal>;
}

/// An engine for one component. Its epoch is its own, so stopping one
/// component touches no other.
///
/// # Errors
///
/// When this processor or system cannot run compiled components.
pub(super) fn engine() -> wasmtime::Result<Engine> {
    let mut config = Config::new();
    config
        .wasm_component_model(true)
        .epoch_interruption(true)
        // 64-bit memories and relaxed SIMD are not in the world's
        // contract; without relaxed SIMD a component computes the same
        // everywhere.
        .wasm_memory64(false)
        .wasm_relaxed_simd(false);
    Engine::new(&config)
}

/// Compile `bytes` and check that it follows the world within what `gate`
/// holds: every import is an interface held, with the functions of the
/// world, and `init` and `tick` are exported, with `make-sound` for
/// `audio-source`. Runs none of its code.
pub(super) fn compile(
    engine: &Engine,
    bytes: &[u8],
    gate: &CapabilityGate,
) -> Result<Component, ComponentError> {
    if bytes.len() as u64 > MAX_COMPONENT_BYTES {
        return Err(ComponentError::TooLarge);
    }
    let component =
        Component::from_binary(engine, bytes).map_err(|_| ComponentError::NotAComponent)?;
    let ty = component.component_type();
    for (name, import) in ty.imports(engine) {
        let name = name
            .strip_prefix(PACKAGE)
            .ok_or(ComponentError::UnknownImport)?;
        let ComponentItem::ComponentInstance(instance) = import.ty else {
            return Err(ComponentError::WrongShape);
        };
        let interface = name
            .strip_suffix(VERSION)
            .ok_or(ComponentError::MissingInterface)?;
        let functions = if interface == TYPES {
            &[][..]
        } else {
            let known = HostInterface::ALL
                .into_iter()
                .find(|known| known.wit_name() == interface)
                .ok_or(ComponentError::MissingInterface)?;
            gate.check_imports(&[known])?;
            functions_of(known).ok_or(ComponentError::MissingInterface)?
        };
        for (name, item) in instance.exports(engine) {
            match item.ty {
                ComponentItem::Type(_) => {}
                ComponentItem::ComponentFunc(function)
                    if functions
                        .iter()
                        .any(|known| known.name == name && known.is_shape_of(&function)) => {}
                _ => return Err(ComponentError::WrongShape),
            }
        }
    }
    for name in EXPORTS {
        match ty.get_export(engine, name).map(|export| export.ty) {
            Some(ComponentItem::ComponentFunc(function))
                if !function.async_()
                    && function.params().len() == 0
                    && function.results().len() == 0 => {}
            _ => return Err(ComponentError::WrongShape),
        }
    }
    if gate.permits(Capability::AudioSource) {
        match ty.get_export(engine, MAKE_SOUND).map(|export| export.ty) {
            Some(ComponentItem::ComponentFunc(function)) if makes_sound(&function) => {}
            _ => return Err(ComponentError::WrongShape),
        }
    }
    Ok(component)
}

/// A function of the world.
struct Function {
    name: &'static str,
    /// How many `string` parameters it takes: it takes nothing else.
    strings: usize,
    returns: Returns,
}

#[derive(Clone, Copy)]
enum Returns {
    Nothing,
    /// `result<_, refusal>`
    Done,
    /// `result<option<string>, refusal>`
    Text,
}

/// The functions of `interface` in the world, if this build has it.
const fn functions_of(interface: HostInterface) -> Option<&'static [Function]> {
    const LOG: &[Function] = &[Function {
        name: "write",
        strings: 1,
        returns: Returns::Nothing,
    }];
    const NOTIFY: &[Function] = &[Function {
        name: "show",
        strings: 1,
        returns: Returns::Done,
    }];
    const STORAGE: &[Function] = &[
        Function {
            name: "store",
            strings: 2,
            returns: Returns::Done,
        },
        Function {
            name: "load",
            strings: 1,
            returns: Returns::Text,
        },
    ];
    match interface {
        HostInterface::Log => Some(LOG),
        HostInterface::Notify => Some(NOTIFY),
        HostInterface::Storage => Some(STORAGE),
        // Protocol 1 has no call for them yet, for a process either.
        HostInterface::Scenes | HostInterface::Outputs | HostInterface::Chat => None,
    }
}

impl Function {
    fn is_shape_of(&self, function: &ComponentFunc) -> bool {
        let mut results = function.results();
        let result = results.next();
        let returns = match (self.returns, result) {
            (Returns::Nothing, None) => true,
            (Returns::Done, Some(Type::Result(result))) => {
                result.ok().is_none() && is_refusal(result.err())
            }
            (Returns::Text, Some(Type::Result(result))) => {
                matches!(result.ok(), Some(Type::Option(option)) if option.ty() == Type::String)
                    && is_refusal(result.err())
            }
            _ => false,
        };
        returns
            && results.next().is_none()
            && !function.async_()
            && function.params().len() == self.strings
            && function.params().all(|(_, ty)| ty == Type::String)
    }
}

/// Whether `function` is `func(ms: u32) -> tuple<u32, u32, list<f32>>`.
fn makes_sound(function: &ComponentFunc) -> bool {
    let mut results = function.results();
    let returns = match results.next() {
        Some(Type::Tuple(made)) => matches!(
            made.types().collect::<Vec<_>>().as_slice(),
            [Type::U32, Type::U32, Type::List(samples)] if samples.ty() == Type::Float32
        ),
        _ => false,
    };
    returns
        && results.next().is_none()
        && !function.async_()
        && function.params().map(|(_, ty)| ty).eq([Type::U32])
}

fn is_refusal(ty: Option<Type>) -> bool {
    matches!(ty, Some(Type::Enum(cases)) if cases.names().eq(REFUSALS))
}

/// What the store of a component holds.
struct Guest<H> {
    host: H,
    shared: Arc<Shared>,
    /// Bytes of linear memory and tables it may still take.
    memory_left: usize,
    /// Ticks one call may take, and those the current one took.
    budget: u32,
    used: u32,
}

impl<H: Send> ResourceLimiter for Guest<H> {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        self.grow(desired.saturating_sub(current), desired, maximum)
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let bytes = desired
            .saturating_sub(current)
            .saturating_mul(TABLE_ELEMENT_BYTES);
        self.grow(bytes, desired, maximum)
    }

    fn instances(&self) -> usize {
        MAX_INSTANCES
    }

    fn tables(&self) -> usize {
        MAX_INSTANCES
    }

    fn memories(&self) -> usize {
        MAX_INSTANCES
    }
}

impl<H> Guest<H> {
    /// Take `bytes` more, or stop the component, as a plugin process is
    /// stopped once an allocation is refused.
    fn grow(
        &mut self,
        bytes: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        if maximum.is_some_and(|maximum| desired > maximum) {
            // Its own limit, not Open Record's.
            return Ok(false);
        }
        if let Some(left) = self.memory_left.checked_sub(bytes) {
            self.memory_left = left;
            Ok(true)
        } else {
            self.shared.set_over_memory();
            Err(wasmtime::format_err!("over its memory limit"))
        }
    }
}

/// A component ready to be called.
pub(super) struct Sandbox<H: Host> {
    store: Store<Guest<H>>,
    init: TypedFunc<(), ()>,
    tick: TypedFunc<(), ()>,
    /// Only for a component that holds `audio-source`.
    make_sound: Option<TypedFunc<(u32,), (MadeSound,)>>,
}

impl<H: Host> Sandbox<H> {
    /// Instantiate `component`, linked to what `gate` holds and nothing
    /// else, with `memory` bytes and calls of `budget_ms` milliseconds.
    /// Its start functions run within one such call.
    pub(super) fn new(
        component: &Component,
        gate: &CapabilityGate,
        host: H,
        shared: Arc<Shared>,
        memory: u64,
        budget_ms: u32,
    ) -> wasmtime::Result<Self> {
        let engine = component.engine();
        let mut linker = Linker::new(engine);
        for interface in gate.interfaces() {
            link(&mut linker, interface)?;
        }
        let tick_ms = u32::try_from(TICK.as_millis()).unwrap_or(1);
        let mut store = Store::new(
            engine,
            Guest {
                host,
                shared,
                memory_left: usize::try_from(memory).unwrap_or(usize::MAX),
                budget: budget_ms.div_ceil(tick_ms),
                used: 0,
            },
        );
        store.limiter(|guest| guest);
        store.set_hostcall_fuel(CALL_BYTES);
        store.epoch_deadline_callback(|mut context| {
            let guest = context.data_mut();
            if guest.shared.is_ended() {
                return Ok(UpdateDeadline::Interrupt);
            }
            guest.used = guest.used.saturating_add(1);
            if guest.used > guest.budget {
                guest.shared.set_over_time();
                return Ok(UpdateDeadline::Interrupt);
            }
            Ok(UpdateDeadline::Continue(1))
        });
        let instance: Instance = within_budget(&mut store, |store| {
            linker.instantiate(&mut *store, component)
        })?;
        let init = instance.get_typed_func(&mut store, EXPORTS[0])?;
        let tick = instance.get_typed_func(&mut store, EXPORTS[1])?;
        let make_sound = if gate.permits(Capability::AudioSource) {
            Some(instance.get_typed_func(&mut store, MAKE_SOUND)?)
        } else {
            None
        };
        Ok(Self {
            store,
            init,
            tick,
            make_sound,
        })
    }

    pub(super) fn init(&mut self) -> wasmtime::Result<()> {
        let init = self.init;
        within_budget(&mut self.store, |store| init.call(store, ()))
    }

    pub(super) fn tick(&mut self) -> wasmtime::Result<()> {
        let tick = self.tick;
        within_budget(&mut self.store, |store| tick.call(store, ()))
    }

    /// The next `ms` milliseconds of the component's sound. What it hands
    /// over is bounded by [`CALL_BYTES`], as in its own calls.
    pub(super) fn make_sound(&mut self, ms: u32) -> wasmtime::Result<MadeSound> {
        let make = self
            .make_sound
            .ok_or_else(|| wasmtime::format_err!("it makes no sound"))?;
        within_budget(&mut self.store, |store| make.call(store, (ms,))).map(|(made,)| made)
    }

    pub(super) fn host(&mut self) -> &mut H {
        &mut self.store.data_mut().host
    }
}

/// Run `call` with a whole budget, ticks advancing meanwhile.
fn within_budget<H: Host, T>(
    store: &mut Store<Guest<H>>,
    call: impl FnOnce(&mut Store<Guest<H>>) -> wasmtime::Result<T>,
) -> wasmtime::Result<T> {
    // Before `begin`: an end that comes after it advances the epoch past
    // this deadline.
    store.set_epoch_deadline(1);
    store.data_mut().used = 0;
    let shared = Arc::clone(&store.data().shared);
    if !shared.begin() {
        return Err(wasmtime::format_err!("ended"));
    }
    let result = call(store);
    shared.finish();
    result
}

/// Define the functions of `interface`. One this build does not have is
/// left out: a component that imports it was refused.
fn link<H: Host>(linker: &mut Linker<Guest<H>>, interface: HostInterface) -> wasmtime::Result<()> {
    let name = format!("{PACKAGE}{}{VERSION}", interface.wit_name());
    match interface {
        HostInterface::Log => {
            linker
                .instance(&name)?
                .func_wrap("write", |mut context, (text,): (String,)| {
                    waiting(context.data_mut(), |host| host.log(&text))
                })?;
        }
        HostInterface::Notify => {
            linker
                .instance(&name)?
                .func_new("show", |mut context, _, params, results| {
                    let outcome = match params {
                        [Val::String(text)] => {
                            waiting(context.data_mut(), |host| host.notify(text))?
                        }
                        _ => Outcome::Refused(Refusal::Invalid),
                    };
                    answer(results, done(outcome))
                })?;
        }
        HostInterface::Storage => {
            let mut storage = linker.instance(&name)?;
            storage.func_new("store", |mut context, _, params, results| {
                let outcome = match params {
                    [Val::String(key), Val::String(value)] => {
                        waiting(context.data_mut(), |host| host.store(key, value))?
                    }
                    _ => Outcome::Refused(Refusal::Invalid),
                };
                answer(results, done(outcome))
            })?;
            storage.func_new("load", |mut context, _, params, results| {
                let loaded = match params {
                    [Val::String(key)] => context.data_mut().host.load(key),
                    _ => Err(Refusal::Invalid),
                };
                answer(
                    results,
                    match loaded {
                        Ok(value) => Ok(Some(Box::new(Val::Option(
                            value.map(|value| Box::new(Val::String(value))),
                        )))),
                        Err(refusal) => Err(Some(Box::new(refused(refusal)))),
                    },
                )
            })?;
        }
        HostInterface::Scenes | HostInterface::Outputs | HostInterface::Chat => {}
    }
    Ok(())
}

/// Ask the host something it answers in its own time, which is not
/// counted against the component's.
fn waiting<H: Host, T>(
    guest: &mut Guest<H>,
    ask: impl FnOnce(&mut H) -> wasmtime::Result<T>,
) -> wasmtime::Result<T> {
    guest.shared.pause();
    let answer = ask(&mut guest.host)?;
    if guest.shared.resume() {
        Ok(answer)
    } else {
        Err(wasmtime::format_err!("ended"))
    }
}

fn done(outcome: Outcome) -> Result<Option<Box<Val>>, Option<Box<Val>>> {
    match outcome {
        Outcome::Done => Ok(None),
        Outcome::Refused(refusal) => Err(Some(Box::new(refused(refusal)))),
        _ => Err(Some(Box::new(refused(Refusal::Failed)))),
    }
}

fn refused(refusal: Refusal) -> Val {
    let name = REFUSALS[match refusal {
        Refusal::NotGranted => 0,
        Refusal::OverQuota => 1,
        Refusal::Invalid => 2,
        // `Refusal::Failed`, and one this interface has no name for.
        _ => 3,
    }];
    Val::Enum(name.to_owned())
}

fn answer(
    results: &mut [Val],
    value: Result<Option<Box<Val>>, Option<Box<Val>>>,
) -> wasmtime::Result<()> {
    match results {
        [result] => {
            *result = Val::Result(value);
            Ok(())
        }
        _ => Err(wasmtime::format_err!("one result expected")),
    }
}
