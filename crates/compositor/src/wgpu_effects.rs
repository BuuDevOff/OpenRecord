//! The effects of plugins on Vulkan and Metal (ADR-0455), as
//! `d3d11_effects` runs them on Direct3D 11: the same passes, sizes and
//! constants, what they remember, and the time they take.
//!
//! The other filters run on the processor here. A chain goes to the card at
//! its first effect and stays there: a filter after an effect has the
//! picture read back, which waits for the card.

use std::sync::{Arc, Weak};

use openrecord_application::ports::compositor::{
    CompositorError, EffectCost, EffectMemory, EffectProgram, EffectRun, LayerFilter,
};
use openrecord_gpu::portable::{
    Effect, EffectEngine, EffectParams, EffectStep, SourceTexture, TextureStore, WgpuDevice,
};
use openrecord_media_core::{PixelFormat, VideoFrame};

use crate::cpu_scene::RgbaImage;
use crate::effect_room::{effect_constants, margin_of, pass_size, steps, within};
use crate::engine_params::gpu_error;
use crate::filters::{apply_layer_filter, mask_image, stamped};
use crate::kept_uploads::FrameKey;
use crate::stills::{Calls, Stills, CALLS_A_FRAME};

/// Bytes of free textures no recent call was lent, at most.
const MAX_IDLE_BYTES: u64 = 64 << 20;

/// The effects drawn on one device, and all they hold there.
#[derive(Debug)]
pub(crate) struct WgpuEffects {
    engine: EffectEngine,
    textures: TextureStore,
    stills: Stills,
    calls: Calls,
    /// The users' pictures, uploaded once.
    pictures: Vec<Picture>,
    programs: Vec<(Weak<EffectProgram>, Vec<Option<Effect>>)>,
    pasts: Vec<Past>,
    /// Who is told the time being taken.
    owed: Option<Arc<EffectCost>>,
    call: u64,
    /// The call that last drew an effect.
    used: u64,
}

struct Picture {
    frame: FrameKey,
    texture: Arc<SourceTexture>,
    used: u64,
}

/// What an effect remembers of one source.
struct Past {
    owner: u64,
    program: Weak<EffectProgram>,
    moment: Option<u64>,
    before: Option<Arc<SourceTexture>>,
    output: Option<VideoFrame>,
    used: u64,
}

impl std::fmt::Debug for Picture {
    // A frame would print its pixels.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Picture")
            .field("texture", &self.texture)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Past {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Past")
            .field("owner", &self.owner)
            .field("moment", &self.moment)
            .finish_non_exhaustive()
    }
}

impl WgpuEffects {
    pub(crate) fn new(device: Arc<WgpuDevice>) -> Result<Self, CompositorError> {
        Ok(Self {
            engine: EffectEngine::new(device).map_err(gpu_error)?,
            textures: TextureStore::default(),
            stills: Stills::default(),
            calls: Calls::default(),
            pictures: Vec::new(),
            programs: Vec::new(),
            pasts: Vec::new(),
            owed: None,
            call: 0,
            used: 0,
        })
    }

    /// Another scene is filtered: what no scene has used for a while goes.
    pub(crate) fn next_call(&mut self) {
        self.call += 1;
        let call = self.call;
        let oldest = self.calls.next(call);
        let lately = |used: u64| used >= oldest;
        self.stills.next_call(call);
        self.pictures.retain(|picture| lately(picture.used));
        self.programs.retain(|(kept, _)| kept.strong_count() > 0);
        self.pasts
            .retain(|past| past.program.strong_count() > 0 && lately(past.used));
        self.textures
            .let_go(oldest, call.saturating_sub(CALLS_A_FRAME), MAX_IDLE_BYTES);
        if !lately(self.used) {
            self.engine.stop_timing();
            self.owed = None;
        }
    }

    /// Textures held, lent or free, and how many were made so far.
    pub(crate) fn textures(&self) -> (usize, u64) {
        let (held, made) = self.textures.count();
        (held + self.pictures.len(), made)
    }

    /// `source` through `chain`, which has an effect.
    pub(crate) fn chain(
        &mut self,
        chain: &[LayerFilter],
        source: &VideoFrame,
        sources: &[VideoFrame],
    ) -> Result<VideoFrame, CompositorError> {
        let mut frame = source.clone();
        for filter in chain {
            let filter = within(filter, source.size(), frame.size());
            frame = match &*filter {
                LayerFilter::Effect(run) => {
                    let input = self.on_the_card(&frame)?;
                    self.effect(run, &input, sources)?
                }
                other => {
                    let input = on_the_cpu(self.engine.device(), &frame)?;
                    apply_layer_filter(other, &input, sources)?
                }
            };
        }
        Ok(frame)
    }

    fn on_the_card(&mut self, source: &VideoFrame) -> Result<VideoFrame, CompositorError> {
        let (device, call) = (self.engine.device(), self.call);
        let textures = &mut self.textures;
        self.stills.texture(source, call, || {
            let texture = uploaded(textures, device, call, source)?;
            Ok(frame_of(source, texture))
        })
    }

    /// `source`, a texture, through the passes of an effect.
    fn effect(
        &mut self,
        run: &EffectRun,
        source: &VideoFrame,
        sources: &[VideoFrame],
    ) -> Result<VideoFrame, CompositorError> {
        self.used = self.call;
        let past = self.past(run);
        if let Some((at, memory)) = past {
            let past = &mut self.pasts[at];
            match &past.output {
                // Asked again for the same frame: the past does not move on.
                Some(output) if past.moment == Some(memory.moment) => {
                    return Ok(stamped(output, source))
                }
                _ => past.output = None,
            }
        }
        let shaders = self.ready(&run.program)?;
        if self.engine.timing() {
            let time = self.engine.time();
            if let (Some(cost), Some(time)) = (&self.owed, time) {
                cost.record(time);
            }
        }
        let timed = run.cost.due() && !self.engine.timing();
        let (last, remembered) =
            self.passes(run, source, sources, (shaders, past.map(|p| p.0)), timed)?;
        if timed {
            self.owed = Some(Arc::clone(&run.cost));
        }
        let output = last.map_or_else(|| source.clone(), |last| frame_of(source, last));
        if let Some((at, memory)) = past {
            let past = &mut self.pasts[at];
            past.moment = Some(memory.moment);
            past.output = Some(output.clone());
            // Left out, the pass gave nothing new: the last picture stays.
            if remembered.is_some() {
                past.before = remembered;
            }
        }
        Ok(output)
    }

    /// Run the passes of `run`; what the last and the remembered gave.
    #[allow(clippy::type_complexity)]
    fn passes(
        &mut self,
        run: &EffectRun,
        source: &VideoFrame,
        sources: &[VideoFrame],
        (shaders, past): (usize, Option<usize>),
        timed: bool,
    ) -> Result<(Option<Arc<SourceTexture>>, Option<Arc<SourceTexture>>), CompositorError> {
        let device = Arc::clone(self.engine.device());
        let picture = run.picture.map(|at| mask_image(sources, at)).transpose()?;
        let image = picture
            .map(|picture| self.picture(&device, picture))
            .transpose()?;
        let original = texture_of(source, &device)?;
        let margin = margin_of(run.grow, source.size());
        let before = past.and_then(|at| self.pasts[at].before.clone());
        // Two of a size are enough: a pass reads the one before only.
        let mut drawn: Vec<(usize, EffectParams, usize)> = Vec::new();
        let mut outputs: Vec<Arc<SourceTexture>> = Vec::new();
        let mut remembered = None;
        for (index, pass) in steps(run) {
            let size = pass_size(source.size(), margin, pass.shrink);
            let kept = remembered;
            let reading = drawn.last().map(|(_, _, output)| *output);
            let again = outputs.iter().enumerate().position(|(place, output)| {
                output.size() == size && Some(place) != reading && Some(place) != kept
            });
            let output = if let Some(again) = again {
                again
            } else {
                outputs.push(
                    self.textures
                        .lend(&device, self.call, size, source.format())
                        .map_err(gpu_error)?,
                );
                outputs.len() - 1
            };
            let params = effect_constants(
                run,
                index,
                (source.size(), margin),
                size,
                drawn.is_empty(),
                image.as_ref().map(|image| image.size()),
            );
            if run.program.remembers == Some(index) {
                remembered = Some(output);
            }
            drawn.push((pass.shader, params, output));
        }
        let shaders = &self.programs[shaders].1;
        let mut queued = Vec::with_capacity(drawn.len());
        let mut last: Option<usize> = None;
        for (shader, params, output) in &drawn {
            queued.push(EffectStep {
                shader: shaders
                    .get(*shader)
                    .and_then(Option::as_ref)
                    .ok_or_else(|| {
                        CompositorError::Unsupported(
                            "an effect names a shader it does not have".into(),
                        )
                    })?,
                params,
                picture: last.map_or(original, |last| &*outputs[last]),
                original,
                before: before.as_deref(),
                image: image.as_deref(),
                output: &outputs[*output],
            });
            last = Some(*output);
        }
        self.engine.run(&queued, timed).map_err(gpu_error)?;
        let given = |at: Option<usize>| at.map(|at| Arc::clone(&outputs[at]));
        Ok((given(last), given(remembered)))
    }

    /// The user's `picture` on the card, uploaded once.
    fn picture(
        &mut self,
        device: &WgpuDevice,
        picture: &VideoFrame,
    ) -> Result<Arc<SourceTexture>, CompositorError> {
        let key = FrameKey::of(picture)
            .ok_or_else(|| CompositorError::Unsupported("a CPU picture is needed".into()))?;
        let call = self.call;
        if let Some(kept) = self.pictures.iter_mut().find(|kept| kept.frame.same(&key)) {
            kept.used = call;
            return Ok(Arc::clone(&kept.texture));
        }
        let texture = uploaded(&mut self.textures, device, call, picture)?;
        self.pictures.push(Picture {
            frame: key,
            texture: Arc::clone(&texture),
            used: call,
        });
        Ok(texture)
    }

    /// Where the shaders of `program` are, made on the device the first time.
    fn ready(&mut self, program: &Arc<EffectProgram>) -> Result<usize, CompositorError> {
        let held = Arc::downgrade(program);
        if let Some(at) = self
            .programs
            .iter()
            .position(|(kept, _)| kept.ptr_eq(&held))
        {
            return Ok(at);
        }
        // None for one that no pass drawn runs.
        let shader = |code: &Arc<[u8]>| {
            if code.is_empty() {
                return Ok(None);
            }
            let text = std::str::from_utf8(code)
                .map_err(|_| CompositorError::Unsupported("a shader is not text".into()))?;
            self.engine.effect(text).map(Some).map_err(gpu_error)
        };
        let shaders = program.code.iter().map(shader).collect::<Result<_, _>>()?;
        self.programs.push((held, shaders));
        Ok(self.programs.len() - 1)
    }

    /// The past `run` reads, made the first time; `None` when it reads none.
    fn past(&mut self, run: &EffectRun) -> Option<(usize, EffectMemory)> {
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
                used: 0,
            });
            self.pasts.len() - 1
        });
        self.pasts[at].used = self.call;
        Some((at, memory))
    }
}

/// `source`, a CPU frame, in a texture of `textures`.
fn uploaded(
    textures: &mut TextureStore,
    device: &WgpuDevice,
    call: u64,
    source: &VideoFrame,
) -> Result<Arc<SourceTexture>, CompositorError> {
    let image = RgbaImage::of(source)?;
    let texture = textures
        .lend(device, call, (image.width, image.height), image.format)
        .map_err(gpu_error)?;
    texture
        .write(device, image.data, image.stride)
        .map_err(gpu_error)?;
    Ok(texture)
}

/// The texture of a frame an effect of `device` gave.
pub(crate) fn texture_of<'a>(
    frame: &'a VideoFrame,
    device: &WgpuDevice,
) -> Result<&'a SourceTexture, CompositorError> {
    match frame {
        VideoFrame::Gpu { handle, .. } => {
            SourceTexture::from_handle(handle, device).map_err(gpu_error)
        }
        VideoFrame::Cpu { .. } => Err(CompositorError::Unsupported(
            "a GPU frame is needed here".into(),
        )),
    }
}

/// `texture` as a frame of `source`'s moment.
fn frame_of(source: &VideoFrame, texture: Arc<SourceTexture>) -> VideoFrame {
    let (width, height) = texture.size();
    VideoFrame::Gpu {
        format: texture.pixel_format(),
        width,
        height,
        handle: SourceTexture::handle(texture),
        color_space: source.color_space(),
        pts: source.pts(),
    }
}

/// `frame` in CPU memory: read back when it is a texture of `device`.
pub(crate) fn on_the_cpu(
    device: &WgpuDevice,
    frame: &VideoFrame,
) -> Result<VideoFrame, CompositorError> {
    if let VideoFrame::Cpu { .. } = frame {
        return Ok(frame.clone());
    }
    let texture = texture_of(frame, device)?;
    let rows = texture.read(device).map_err(gpu_error)?;
    let (width, height) = texture.size();
    let format: PixelFormat = texture.pixel_format();
    Ok(VideoFrame::Cpu {
        format,
        width,
        height,
        stride: rows.stride,
        data: Arc::from(rows.data),
        color_space: frame.color_space(),
        pts: frame.pts(),
    })
}
