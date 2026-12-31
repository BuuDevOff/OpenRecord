//! The effects of plugins on the Direct3D 11 device (ADR-0455): their
//! shaders, what they remember of each source, and the time they take.
//!
//! A pass draws into a texture of the pool of its size and gives the one
//! before back, so an effect of any length holds two textures of a size at
//! most while it runs, and one after: what it gave. The margin an effect
//! asks for is read, not drawn: the source is never copied into a larger
//! texture.

use std::collections::VecDeque;
use std::sync::{Arc, Weak};

use openrecord_application::ports::compositor::{
    CompositorError, EffectCost, EffectMemory, EffectProgram, EffectRun,
};
use openrecord_gpu::d3d11::{
    ContextGuard, D3d11Device, Effect, EffectInputs, EffectParams, GpuTimer, PooledTexture,
    SourceFilterEngine, TimerSpan,
};
use openrecord_media_core::VideoFrame;

use crate::d3d11::gpu_source;
use crate::d3d11_filters::{filtered_format, filtered_frame, D3d11SourceFilters};
use crate::effect_room::{effect_constants, margin_of, pass_size, steps};
use crate::engine_params::gpu_error;
use crate::filters::{mask_image, stamped};

/// Drawings timed at once: the card is some frames behind.
const TIMED_AT_ONCE: usize = 4;

/// The effects drawn on one device.
#[derive(Default)]
pub(crate) struct Effects {
    /// The shaders of each program, as long as someone holds it. None for one
    /// that no pass drawn runs.
    programs: Vec<(Weak<EffectProgram>, Vec<Option<Effect>>)>,
    pasts: Vec<Past>,
    /// Made for the first drawing timed.
    clock: Option<Clock>,
    /// The call that last drew one.
    used: u64,
}

/// What an effect remembers of one source.
struct Past {
    owner: u64,
    program: Weak<EffectProgram>,
    /// The frame it was last drawn for.
    moment: Option<u64>,
    /// What the pass remembered gave then.
    before: Option<Arc<PooledTexture>>,
    /// What the effect gave then, for who asks again at the same moment.
    output: Option<VideoFrame>,
    /// The call that last read it.
    used: u64,
}

struct Clock {
    timer: GpuTimer,
    /// Who is told each time under way, the oldest first.
    owed: VecDeque<Arc<EffectCost>>,
}

impl std::fmt::Debug for Effects {
    // Frames would print their pixels: counts only.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Effects")
            .field("programs", &self.programs.len())
            .field("pasts", &self.pasts.len())
            .finish_non_exhaustive()
    }
}

impl Effects {
    /// Let go of the shaders nobody holds, and of the pasts and the clock last
    /// used before the call `oldest`.
    pub(crate) fn next_call(&mut self, oldest: u64) {
        self.programs.retain(|(kept, _)| kept.strong_count() > 0);
        self.pasts
            .retain(|past| past.program.strong_count() > 0 && past.used >= oldest);
        if self.used < oldest {
            self.clock = None;
        }
    }

    /// Where the shaders of `program` are, made on the device the first time.
    fn ready(
        &mut self,
        engine: &SourceFilterEngine,
        program: &Arc<EffectProgram>,
    ) -> Result<usize, CompositorError> {
        let held = Arc::downgrade(program);
        if let Some(at) = self
            .programs
            .iter()
            .position(|(kept, _)| kept.ptr_eq(&held))
        {
            return Ok(at);
        }
        self.programs.retain(|(kept, _)| kept.strong_count() > 0);
        let shaders = program
            .code
            .iter()
            .map(|code| {
                let given = !code.is_empty();
                given
                    .then(|| engine.effect(code).map_err(gpu_error))
                    .transpose()
            })
            .collect::<Result<_, _>>()?;
        self.programs.push((held, shaders));
        Ok(self.programs.len() - 1)
    }

    /// The past `run` reads, made the first time; `None` when it reads none.
    fn past(&mut self, run: &EffectRun, call: u64) -> Option<(usize, EffectMemory)> {
        run.program.remembers?;
        let memory = run.memory?;
        let program = Arc::downgrade(&run.program);
        let known = self
            .pasts
            .iter()
            .position(|past| past.owner == memory.owner && past.program.ptr_eq(&program));
        let at = known.unwrap_or_else(|| {
            // Another program of the same owner is an effect that went.
            self.pasts.retain(|past| past.owner != memory.owner);
            self.pasts.push(Past {
                owner: memory.owner,
                program,
                moment: None,
                before: None,
                output: None,
                used: call,
            });
            self.pasts.len() - 1
        });
        self.pasts[at].used = call;
        Some((at, memory))
    }
}

impl Clock {
    fn new(device: &D3d11Device) -> Result<Self, CompositorError> {
        Ok(Self {
            timer: GpuTimer::new(device, TIMED_AT_ONCE).map_err(gpu_error)?,
            owed: VecDeque::with_capacity(TIMED_AT_ONCE),
        })
    }

    /// Tell the times that are known by now. Never waits for the card.
    fn tell(&mut self, guard: &ContextGuard<'_>) -> Result<(), CompositorError> {
        for time in self.timer.poll(guard).map_err(gpu_error)? {
            if let (Some(cost), Some(time)) = (self.owed.pop_front(), time) {
                cost.record(time);
            }
        }
        Ok(())
    }

    /// End `span`: its time is for `cost`, unless the drawing `failed`.
    fn end(
        &mut self,
        guard: &ContextGuard<'_>,
        span: TimerSpan,
        cost: &Arc<EffectCost>,
        failed: bool,
    ) -> Result<(), CompositorError> {
        if failed {
            return self.timer.abandon(guard, span).map_err(gpu_error);
        }
        self.timer.end(guard, span).map_err(gpu_error)?;
        self.owed.push_back(Arc::clone(cost));
        Ok(())
    }
}

/// What the passes of an effect gave.
struct Drawn {
    last: Option<Arc<PooledTexture>>,
    remembered: Option<Arc<PooledTexture>>,
}

impl D3d11SourceFilters {
    /// `source` through the passes of a plugin's effect (ADR-0455): larger
    /// than `source` by the margin the effect adds. The user's picture is
    /// read from `sources`.
    pub(crate) fn effect(
        &mut self,
        run: &EffectRun,
        source: &VideoFrame,
        sources: &[VideoFrame],
    ) -> Result<VideoFrame, CompositorError> {
        let call = self.call();
        self.effects.used = call;
        let past = self.effects.past(run, call);
        if let Some((at, memory)) = past {
            let past = &mut self.effects.pasts[at];
            match &past.output {
                // Asked again for the same frame: the past does not move on.
                Some(output) if past.moment == Some(memory.moment) => {
                    return Ok(stamped(output, source))
                }
                _ => past.output = None,
            }
        }
        let shaders = self.effects.ready(&self.engine, &run.program)?;
        let device = Arc::clone(self.engine.device());
        let guard = device.lock_context();
        let timed = self.start_timing(&guard, run)?;
        let drawn = self.passes(&guard, run, (source, sources), shaders, past.map(|p| p.0));
        if let (Some(span), Some(clock)) = (timed, &mut self.effects.clock) {
            clock.end(&guard, span, &run.cost, drawn.is_err())?;
        }
        guard.flush();
        drop(guard);
        let Drawn { last, remembered } = drawn?;
        let output = match last {
            Some(output) => filtered_frame(source, filtered_format(source)?, output),
            None => source.clone(),
        };
        if let Some((at, memory)) = past {
            let past = &mut self.effects.pasts[at];
            past.moment = Some(memory.moment);
            past.output = Some(output.clone());
            // Left out, the pass gave nothing new: the last picture stays.
            if let Some(remembered) = remembered {
                past.before = Some(remembered);
            }
        }
        Ok(output)
    }

    /// Start timing this drawing of `run`, when it is its turn.
    fn start_timing(
        &mut self,
        guard: &ContextGuard<'_>,
        run: &EffectRun,
    ) -> Result<Option<TimerSpan>, CompositorError> {
        if let Some(clock) = &mut self.effects.clock {
            clock.tell(guard)?;
        }
        if !run.cost.due() {
            return Ok(None);
        }
        let clock = match &mut self.effects.clock {
            Some(clock) => clock,
            empty => empty.insert(Clock::new(guard.device())?),
        };
        clock.timer.begin(guard).map_err(gpu_error)
    }

    /// Queue the passes of `run`, whose shaders are at `shaders` and past at
    /// `past`.
    fn passes(
        &mut self,
        guard: &ContextGuard<'_>,
        run: &EffectRun,
        (source, sources): (&VideoFrame, &[VideoFrame]),
        shaders: usize,
        past: Option<usize>,
    ) -> Result<Drawn, CompositorError> {
        let device = guard.device();
        let original = gpu_source(source, device)?;
        let format = filtered_format(source)?;
        let call = self.call();
        let Self {
            engine,
            pools,
            masks,
            effects,
            ..
        } = self;
        let image = match run.picture.map(|at| mask_image(sources, at)).transpose()? {
            Some(picture @ VideoFrame::Gpu { .. }) => Some(gpu_source(picture, device)?),
            Some(picture) => Some(masks.texture(guard, picture)?),
            None => None,
        };
        let before = past.and_then(|at| effects.pasts[at].before.as_deref());
        let margin = margin_of(run.grow, source.size());
        let mut drawn = Drawn {
            last: None,
            remembered: None,
        };
        for (index, pass) in steps(run) {
            let shader = effects.programs[shaders].1.get(pass.shader);
            let shader = shader.and_then(Option::as_ref);
            let shader = shader.ok_or_else(|| {
                CompositorError::Unsupported("an effect names a shader it does not have".into())
            })?;
            let size = pass_size(source.size(), margin, pass.shrink);
            let output = pools.acquire(engine.device(), call, format, size)?;
            let first = drawn.last.is_none();
            let image_size = image.map(PooledTexture::size);
            let params: EffectParams =
                effect_constants(run, index, (source.size(), margin), size, first, image_size);
            let inputs = EffectInputs {
                picture: drawn.last.as_deref().unwrap_or(original),
                original,
                before,
                image,
            };
            engine
                .effect_pass(guard, shader, &params, inputs, &output)
                .map_err(gpu_error)?;
            let output = Arc::new(output);
            if run.program.remembers == Some(index) {
                drawn.remembered = Some(Arc::clone(&output));
            }
            drawn.last = Some(output);
        }
        Ok(drawn)
    }
}
