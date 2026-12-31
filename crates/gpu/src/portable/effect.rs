//! The effects of plugins on Vulkan and Metal (ADR-0455): the bounded WGSL
//! of [`crate::effect::EffectShader::wgsl`], one render pass for each pass.
//!
//! An effect is one submission. Its textures come from a [`TextureStore`],
//! which has them back as soon as nothing else holds them.

use std::borrow::Cow;
use std::fmt;
use std::num::NonZeroU64;
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

use openrecord_media_core::PixelFormat;

use super::device::WgpuDevice;
use super::upload::SourceTexture;
use crate::effect::EffectParams;
use crate::GpuError;

/// Bytes from the constants of a pass to those of the next: the alignment
/// every device takes, twice.
const SLOT: u32 = 512;

const _: () = assert!(std::mem::size_of::<EffectParams>() <= SLOT as usize);

/// Passes of one effect at most.
const MAX_PASSES: usize = 12;

/// Draws one triangle over the whole picture.
const FULLSCREEN: &str = "
@vertex fn main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
  let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
  return vec4f(corner * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
}
";

/// A shader of an effect ready on one device, for both orders of colors.
pub struct Effect {
    bgra: wgpu::RenderPipeline,
    rgba: wgpu::RenderPipeline,
}

impl fmt::Debug for Effect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Effect").finish_non_exhaustive()
    }
}

/// One pass to run.
#[derive(Debug, Clone, Copy)]
pub struct EffectStep<'a> {
    /// Its shader.
    pub shader: &'a Effect,
    /// Its constants.
    pub params: &'a EffectParams,
    /// What the pass before gave; the source for the first.
    pub picture: &'a SourceTexture,
    /// The source, as it was before the first pass.
    pub original: &'a SourceTexture,
    /// What the pass remembered gave last. Transparent without one.
    pub before: Option<&'a SourceTexture>,
    /// The user's picture. Transparent without one.
    pub image: Option<&'a SourceTexture>,
    /// Where it draws, a texture of a [`TextureStore`].
    pub output: &'a SourceTexture,
}

/// The passes of effects on one device.
pub struct EffectEngine {
    device: Arc<WgpuDevice>,
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    vertex: wgpu::ShaderModule,
    constants: wgpu::Buffer,
    /// What a pass without a past or a picture reads.
    nothing: SourceTexture,
    /// Made for the first drawing timed, where the card can.
    clock: Option<Clock>,
}

impl fmt::Debug for EffectEngine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EffectEngine")
            .field("device", &self.device.id())
            .finish_non_exhaustive()
    }
}

impl EffectEngine {
    /// The passes on `device`.
    pub fn new(device: Arc<WgpuDevice>) -> Result<Self, GpuError> {
        let nothing = SourceTexture::drawable(&device, (1, 1), PixelFormat::Bgra8)?;
        nothing.write(&device, &[0; 4], 4)?;
        let (layout, pipeline_layout, vertex, constants) =
            device.checked("making the passes of effects", || {
                let gpu = device.device();
                let layout = gpu.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("effect"),
                    entries: &[texture(0), texture(1), uniform(2), texture(3), texture(4)],
                });
                let pipeline_layout = gpu.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("effect"),
                    bind_group_layouts: &[Some(&layout)],
                    immediate_size: 0,
                });
                let vertex = gpu.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("fullscreen"),
                    source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(FULLSCREEN)),
                });
                let constants = gpu.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("effect constants"),
                    size: u64::from(SLOT) * MAX_PASSES as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                (layout, pipeline_layout, vertex, constants)
            })?;
        Ok(Self {
            device,
            layout,
            pipeline_layout,
            vertex,
            constants,
            nothing,
            clock: None,
        })
    }

    /// The device of the passes.
    #[must_use]
    pub fn device(&self) -> &Arc<WgpuDevice> {
        &self.device
    }

    /// Ready `wgsl`, of [`crate::effect::EffectShader::wgsl`]. The driver
    /// compiles it: some milliseconds, once.
    ///
    /// # Errors
    ///
    /// What the device says against it.
    pub fn effect(&self, wgsl: &str) -> Result<Effect, GpuError> {
        self.device.checked("compiling an effect", || {
            let gpu = self.device.device();
            let module = gpu.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("effect"),
                source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(wgsl)),
            });
            let pipeline = |format: wgpu::TextureFormat| {
                gpu.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("effect"),
                    layout: Some(&self.pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &self.vertex,
                        entry_point: Some("main"),
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                        buffers: &[],
                    },
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some("or_main"),
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                        targets: &[Some(format.into())],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            };
            Effect {
                bgra: pipeline(wgpu::TextureFormat::Bgra8Unorm),
                rgba: pipeline(wgpu::TextureFormat::Rgba8Unorm),
            }
        })
    }

    /// Run `steps` in order, each into its own output. With `timed`, the time
    /// the card takes is given by [`Self::time`] once it is known.
    ///
    /// # Errors
    ///
    /// Too many steps, a texture of another device, an output a step reads,
    /// or the device's.
    pub fn run(&mut self, steps: &[EffectStep<'_>], timed: bool) -> Result<(), GpuError> {
        self.check(steps)?;
        if steps.is_empty() {
            return Ok(());
        }
        if timed && self.clock.is_none() && Clock::can(&self.device) {
            self.clock = Some(Clock::new(&self.device)?);
        }
        let mut constants = vec![0_u8; steps.len() * SLOT as usize];
        for (slot, step) in constants.chunks_mut(SLOT as usize).zip(steps) {
            write_params(slot, step.params);
        }
        let clock = self.clock.as_ref().filter(|clock| timed && clock.free());
        let device = &self.device;
        device.checked("drawing an effect", || {
            device.queue().write_buffer(&self.constants, 0, &constants);
            let mut encoder =
                device
                    .device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("effect"),
                    });
            for (index, step) in steps.iter().enumerate() {
                let writes = clock.and_then(|clock| {
                    let first = index == 0;
                    let last = index + 1 == steps.len();
                    (first || last).then(|| wgpu::RenderPassTimestampWrites {
                        query_set: &clock.queries,
                        beginning_of_pass_write_index: first.then_some(0),
                        end_of_pass_write_index: last.then_some(1),
                    })
                });
                self.pass(&mut encoder, index, step, writes);
            }
            if let Some(clock) = clock {
                clock.resolve(&mut encoder);
            }
            device.queue().submit([encoder.finish()]);
        })?;
        if let Some(clock) = self.clock.as_mut().filter(|clock| timed && clock.free()) {
            clock.read();
        }
        Ok(())
    }

    /// Whether a drawing is still being timed.
    #[must_use]
    pub fn timing(&self) -> bool {
        self.clock.as_ref().is_some_and(|clock| !clock.free())
    }

    /// The time of the drawing timed last, once: `None` while the card has
    /// not finished it. Never waits.
    pub fn time(&mut self) -> Option<Duration> {
        let period = self.device.queue().get_timestamp_period();
        let clock = self.clock.as_mut()?;
        if !clock.free() {
            self.device.trim();
        }
        clock.taken(period)
    }

    /// Let go of what times drawings.
    pub fn stop_timing(&mut self) {
        self.clock = None;
    }

    fn check(&self, steps: &[EffectStep<'_>]) -> Result<(), GpuError> {
        if steps.len() > MAX_PASSES {
            return Err(GpuError::Invalid(format!(
                "an effect of {} passes, {MAX_PASSES} at most",
                steps.len()
            )));
        }
        for step in steps {
            let read = [
                Some(step.picture),
                Some(step.original),
                step.before,
                step.image,
            ];
            for texture in read.into_iter().flatten().chain([step.output]) {
                if texture.device_id() != self.device.id() {
                    return Err(GpuError::WrongDevice(format!(
                        "a texture of {}, expected {}",
                        texture.device_id(),
                        self.device.id()
                    )));
                }
            }
            if read
                .into_iter()
                .flatten()
                .any(|t| std::ptr::eq(t, step.output))
            {
                return Err(GpuError::Invalid(
                    "an effect cannot write a texture it reads".into(),
                ));
            }
        }
        Ok(())
    }

    fn pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        index: usize,
        step: &EffectStep<'_>,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        let read = |binding, texture: &'_ SourceTexture| (binding, texture.view());
        let views = [
            read(0, step.picture),
            read(1, step.original),
            read(3, step.before.unwrap_or(&self.nothing)),
            read(4, step.image.unwrap_or(&self.nothing)),
        ];
        let [picture, original, before, image] =
            views
                .each_ref()
                .map(|(binding, view)| wgpu::BindGroupEntry {
                    binding: *binding,
                    resource: wgpu::BindingResource::TextureView(view),
                });
        let constants = wgpu::BindGroupEntry {
            binding: 2,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &self.constants,
                offset: 0,
                size: NonZeroU64::new(std::mem::size_of::<EffectParams>() as u64),
            }),
        };
        let group = self
            .device
            .device()
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("effect"),
                layout: &self.layout,
                entries: &[picture, original, constants, before, image],
            });
        let target = step.output.view();
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("effect"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let pipeline = match step.output.pixel_format() {
            PixelFormat::Rgba8 => &step.shader.rgba,
            _ => &step.shader.bgra,
        };
        pass.set_pipeline(pipeline);
        // Twelve slots at most.
        let offset = u32::try_from(index).unwrap_or(0) * SLOT;
        pass.set_bind_group(0, &group, &[offset]);
        pass.draw(0..3, 0..1);
    }
}

fn texture(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn uniform(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: true,
            min_binding_size: NonZeroU64::new(std::mem::size_of::<EffectParams>() as u64),
        },
        count: None,
    }
}

/// `params` as the uniform structure of the prelude.
fn write_params(slot: &mut [u8], params: &EffectParams) {
    let EffectParams {
        size,
        time,
        pass_index,
        edge,
        image_size,
        margins,
        unused,
        params,
        actions,
    } = params;
    let words = [size[0], size[1], *time]
        .map(f32::to_ne_bytes)
        .into_iter()
        .chain([pass_index.to_ne_bytes()])
        .chain([edge[0], edge[1], image_size[0], image_size[1]].map(f32::to_ne_bytes))
        .chain(margins.map(i32::to_ne_bytes))
        .chain(unused.map(u32::to_ne_bytes))
        .chain(
            params
                .iter()
                .chain(actions)
                .flatten()
                .map(|value| value.to_ne_bytes()),
        );
    for (bytes, word) in slot.chunks_exact_mut(4).zip(words) {
        bytes.copy_from_slice(&word);
    }
}

/// Two timestamps around one effect, read without waiting.
struct Clock {
    queries: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    staging: wgpu::Buffer,
    /// Told when the times can be read; `None` when nothing is timed.
    ready: Option<Receiver<bool>>,
}

/// Bytes of two timestamps.
const TIMES: u64 = 16;

impl Clock {
    fn can(device: &WgpuDevice) -> bool {
        device
            .device()
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY)
    }

    fn new(device: &WgpuDevice) -> Result<Self, GpuError> {
        device.checked("making a clock", || {
            let gpu = device.device();
            let buffer = |label, usage| {
                gpu.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(label),
                    size: TIMES,
                    usage,
                    mapped_at_creation: false,
                })
            };
            Self {
                queries: gpu.create_query_set(&wgpu::QuerySetDescriptor {
                    label: Some("effect times"),
                    ty: wgpu::QueryType::Timestamp,
                    count: 2,
                }),
                resolved: buffer(
                    "effect times",
                    wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                ),
                staging: buffer(
                    "effect times read",
                    wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                ),
                ready: None,
            }
        })
    }

    const fn free(&self) -> bool {
        self.ready.is_none()
    }

    fn resolve(&self, encoder: &mut wgpu::CommandEncoder) {
        encoder.resolve_query_set(&self.queries, 0..2, &self.resolved, 0);
        encoder.copy_buffer_to_buffer(&self.resolved, 0, &self.staging, 0, TIMES);
    }

    fn read(&mut self) {
        let (done, ready) = sync_channel(1);
        self.staging
            .map_async(wgpu::MapMode::Read, .., move |result| {
                // The receiver is gone with the clock.
                let _ = done.send(result.is_ok());
            });
        self.ready = Some(ready);
    }

    /// The time read, `period` nanoseconds a tick.
    fn taken(&mut self, period: f32) -> Option<Duration> {
        match self.ready.as_ref()?.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Ok(true) => {}
            Ok(false) | Err(TryRecvError::Disconnected) => {
                self.ready = None;
                return None;
            }
        }
        self.ready = None;
        let times = self.staging.get_mapped_range(..).ok().map(|view| {
            let tick = |at: usize| {
                let mut bytes = [0; 8];
                bytes.copy_from_slice(&view[at..at + 8]);
                u64::from_ne_bytes(bytes)
            };
            (tick(0), tick(8))
        });
        self.staging.unmap();
        let (start, end) = times?;
        let ticks = u32::try_from(end.checked_sub(start)?).ok()?;
        Some(Duration::from_secs_f64(
            f64::from(ticks) * f64::from(period) / 1e9,
        ))
    }
}

/// Textures lent to effects, each back once nothing but the store holds it.
#[derive(Debug, Default)]
pub struct TextureStore {
    /// With the call that last lent each.
    kept: Vec<(Arc<SourceTexture>, u64)>,
    made: u64,
}

impl TextureStore {
    /// A texture of `size` and `format` for `call`: a free one, or a new one.
    ///
    /// # Errors
    ///
    /// The device's.
    pub fn lend(
        &mut self,
        device: &WgpuDevice,
        call: u64,
        size: (u32, u32),
        format: PixelFormat,
    ) -> Result<Arc<SourceTexture>, GpuError> {
        let fits = |texture: &Arc<SourceTexture>| {
            texture.device_id() == device.id()
                && texture.size() == size
                && texture.pixel_format() == format
                && Arc::strong_count(texture) == 1
        };
        if let Some((texture, used)) = self.kept.iter_mut().find(|(t, _)| fits(t)) {
            *used = call;
            return Ok(Arc::clone(texture));
        }
        let texture = Arc::new(SourceTexture::drawable(device, size, format)?);
        self.made += 1;
        self.kept.push((Arc::clone(&texture), call));
        Ok(texture)
    }

    /// Let go of the free textures no call since `oldest` was lent, and of
    /// all those before `recent` when they hold more than `idle_bytes`.
    pub fn let_go(&mut self, oldest: u64, recent: u64, idle_bytes: u64) {
        let bytes = |(texture, _): &(Arc<SourceTexture>, u64)| {
            let (width, height) = texture.size();
            u64::from(width) * u64::from(height) * 4
        };
        let free = |(texture, _): &(Arc<SourceTexture>, u64)| Arc::strong_count(texture) == 1;
        let idle: u64 = self
            .kept
            .iter()
            .filter(|kept| free(kept) && kept.1 < recent)
            .map(bytes)
            .sum();
        let since = if idle > idle_bytes { recent } else { oldest };
        self.kept.retain(|kept| !free(kept) || kept.1 >= since);
    }

    /// Textures held, lent or free, and how many were made so far.
    #[must_use]
    pub fn count(&self) -> (usize, u64) {
        (self.kept.len(), self.made)
    }
}
