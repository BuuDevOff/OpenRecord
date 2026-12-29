//! The compositor's passes on one device: a source fitted, a scene, or two
//! scenes mixed, drawn on a float canvas, converted to the rows the caller
//! asked for and read back.
//!
//! A frame is read back before the call returns: the caller gets the frame
//! it asked for, with no frame of delay. The calling thread waits for the
//! card meanwhile, without holding anything another engine of the device
//! needs.

use std::fmt;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::device::WgpuDevice;
use super::layout::{planes, without_padding, Constants, Plane};
use super::passes::{Passes, CONSTANTS_SLOT, WORKGROUP};
use super::upload::SourceTexture;
use crate::params::{
    check_downscale, FitPlacement, LayerFilter, LayerParams, TransitionMix, YuvMatrix,
};
use crate::GpuError;

/// How long a frame may take before the card is said to be stuck. Long, for
/// a software adapter on a busy computer.
const READ_TIMEOUT: Duration = Duration::from_secs(5);

/// Bytes of a canvas pixel: four 32-bit floats.
const CANVAS_PIXEL: u64 = 16;

/// Slots the constants buffer is first made with.
const FIRST_SLOTS: usize = 16;

/// What the canvas is converted to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    /// NV12 rows, luma then interleaved chroma, for an even canvas.
    Nv12(YuvMatrix),
    /// I420 rows, luma then Cb then Cr, for an even canvas.
    I420(YuvMatrix),
    /// BGRA8 rows, opaque.
    Bgra,
}

/// A layer to draw: its source and its parameters.
#[derive(Debug, Clone, Copy)]
pub struct LayerDraw<'a> {
    /// The source, a texture of the engine's device.
    pub source: &'a SourceTexture,
    /// Where and how it is drawn.
    pub params: LayerParams,
}

/// One scene canvas: a buffer of premultiplied R'G'B' in 0..255 and alpha.
struct Canvas {
    buffer: wgpu::Buffer,
    /// It and the constants, as every pass binds them.
    group: wgpu::BindGroup,
}

/// Everything sized to the canvas.
struct Targets {
    size: (u32, u32),
    canvas: Canvas,
    /// The incoming scene of a transition and how the mix binds it, made on
    /// the first one.
    incoming: Option<(Canvas, wgpu::BindGroup)>,
    constants: wgpu::Buffer,
    rows: wgpu::Buffer,
    rows_group: wgpu::BindGroup,
    planes: Vec<Plane>,
    /// Where the rows are read; away while they are.
    staging: Option<wgpu::Buffer>,
}

/// One dispatch: its pipeline, whether it works on the incoming canvas, its
/// group 1, the offset of its constants and the pixels (or words) it covers.
struct Step<'a> {
    pipeline: &'a wgpu::ComputePipeline,
    on_incoming: bool,
    second: Option<&'a wgpu::BindGroup>,
    constants: u32,
    extent: (u32, u32),
}

/// A background (R'G'B') and the layers over it, back to front.
type SceneDraw<'a> = ([u8; 3], &'a [LayerDraw<'a>]);

/// What a frame is made of.
enum Picture<'a> {
    Fit(&'a SourceTexture, FitPlacement),
    Scene(SceneDraw<'a>),
    Transition(SceneDraw<'a>, SceneDraw<'a>, TransitionMix),
}

/// The passes of a compositor or a preview on one device.
pub struct SceneEngine {
    device: Arc<WgpuDevice>,
    output: OutputFormat,
    targets: Option<Targets>,
}

impl fmt::Debug for SceneEngine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SceneEngine")
            .field("device", &self.device.id())
            .field("output", &self.output)
            .field("size", &self.targets.as_ref().map(|targets| targets.size))
            .finish_non_exhaustive()
    }
}

impl SceneEngine {
    /// An engine on `device` whose frames are `output` rows. Compiles the
    /// shaders if no engine of the device did; nothing is sized until the
    /// first frame.
    pub fn new(device: Arc<WgpuDevice>, output: OutputFormat) -> Result<Self, GpuError> {
        device.passes()?;
        Ok(Self {
            device,
            output,
            targets: None,
        })
    }

    /// The device the engine draws with.
    #[must_use]
    pub fn device(&self) -> &Arc<WgpuDevice> {
        &self.device
    }

    /// [`GpuError::Invalid`] unless the device can hold a canvas of `size`
    /// and the output takes it.
    pub fn check_size(&self, (width, height): (u32, u32)) -> Result<(), GpuError> {
        let even = width.is_multiple_of(2) && height.is_multiple_of(2);
        if width == 0 || height == 0 || (self.output != OutputFormat::Bgra && !even) {
            return Err(GpuError::Invalid(format!(
                "a {width}x{height} canvas has no {} rows",
                match self.output {
                    OutputFormat::Nv12(_) => "NV12",
                    OutputFormat::I420(_) => "I420",
                    OutputFormat::Bgra => "BGRA",
                }
            )));
        }
        let limits = self.device.device().limits();
        let most = limits
            .max_buffer_size
            .min(limits.max_storage_buffer_binding_size);
        let bytes = u64::from(width)
            .saturating_mul(u64::from(height))
            .saturating_mul(CANVAS_PIXEL);
        if bytes > most {
            return Err(GpuError::Invalid(format!(
                "a {width}x{height} canvas takes {bytes} bytes, more than the {most} of a buffer \
                 on {}",
                self.device.adapter().description
            )));
        }
        Ok(())
    }

    /// Scale `source` into `placement` on a black canvas of `size` and hand
    /// its rows, without padding, to `take`.
    pub fn fit<T>(
        &mut self,
        size: (u32, u32),
        source: &SourceTexture,
        placement: FitPlacement,
        take: impl FnOnce(&[u8]) -> T,
    ) -> Result<T, GpuError> {
        placement.check(size)?;
        let (width, height) = source.size();
        check_downscale(
            [
                f64::from(width) / f64::from(placement.width),
                f64::from(height) / f64::from(placement.height),
            ],
            "the fit",
        )?;
        self.check_source(source)?;
        self.frame(size, &Picture::Fit(source, placement), take)
    }

    /// Draw `layers` back to front over `background` (R'G'B') on a canvas
    /// of `size` and hand its rows, without padding, to `take`.
    pub fn compose<T>(
        &mut self,
        size: (u32, u32),
        background: [u8; 3],
        layers: &[LayerDraw<'_>],
        take: impl FnOnce(&[u8]) -> T,
    ) -> Result<T, GpuError> {
        self.check_layers(size, layers)?;
        self.frame(size, &Picture::Scene((background, layers)), take)
    }

    /// Draw `from` and `to`, each a background and its layers, mix them
    /// with `mix` (ADR-0079) and hand the rows, without padding, to `take`.
    pub fn compose_transition<T>(
        &mut self,
        size: (u32, u32),
        from: ([u8; 3], &[LayerDraw<'_>]),
        to: ([u8; 3], &[LayerDraw<'_>]),
        mix: TransitionMix,
        take: impl FnOnce(&[u8]) -> T,
    ) -> Result<T, GpuError> {
        self.check_layers(size, from.1)?;
        self.check_layers(size, to.1)?;
        self.frame(size, &Picture::Transition(from, to, mix), take)
    }

    fn check_source(&self, source: &SourceTexture) -> Result<(), GpuError> {
        if source.device_id() == self.device.id() {
            Ok(())
        } else {
            Err(GpuError::WrongDevice(format!(
                "a source texture of {}, expected {}",
                source.device_id(),
                self.device.id()
            )))
        }
    }

    fn check_layers(
        &self,
        (width, height): (u32, u32),
        layers: &[LayerDraw<'_>],
    ) -> Result<(), GpuError> {
        for layer in layers {
            let [x0, y0, x1, y1] = layer.params.bounds;
            if x0 > x1 || y0 > y1 || x1 > width || y1 > height {
                return Err(GpuError::Invalid(format!(
                    "layer bounds {:?} are not inside the {width}x{height} canvas",
                    layer.params.bounds
                )));
            }
            // The other filters read at most sixteen texels at any scale;
            // only the area filter's loop grows with the footprint.
            if layer.params.filter == LayerFilter::Area {
                let texels = layer.params.to_source.map(|side| f64::from(side).abs());
                check_downscale(texels, "a layer")?;
            }
            self.check_source(layer.source)?;
        }
        Ok(())
    }

    /// Draw `picture`, convert it, read the rows back and hand them to
    /// `take`.
    fn frame<T>(
        &mut self,
        size: (u32, u32),
        picture: &Picture<'_>,
        take: impl FnOnce(&[u8]) -> T,
    ) -> Result<T, GpuError> {
        self.check_size(size)?;
        let device = Arc::clone(&self.device);
        let passes = device.passes()?;
        let mut constants = Constants::default();
        let planes = planes(self.output, size);
        let convert = constants.convert(self.output, size, &planes);
        let drawn = lay_out(picture, size, &mut constants);

        if self.targets.as_ref().is_some_and(|kept| kept.size != size) {
            self.targets = None;
        }
        let mut targets = match self.targets.take() {
            Some(kept) => kept,
            None => device.checked("making the canvas", || {
                Targets::new(&device, passes, size, planes)
            })?,
        };
        let transition = matches!(picture, Picture::Transition(..));
        let staging = device.checked("making the frame's buffers", || {
            targets.prepare(&device, passes, constants.bytes.len(), transition)
        })?;
        let submitted = device.checked("drawing the frame", || {
            device
                .queue()
                .write_buffer(&targets.constants, 0, &constants.bytes);
            let incoming = targets.incoming.as_ref();
            let mut steps = steps(picture, passes, &drawn, size, incoming);
            steps.extend(conversion(passes, self.output, &targets, convert));
            let mut encoder =
                device
                    .device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("frame"),
                    });
            run(&mut encoder, &targets, &steps);
            encoder.copy_buffer_to_buffer(&targets.rows, 0, &staging, 0, targets.rows.size());
            device.queue().submit([encoder.finish()])
        })?;
        let submitted = submitted.ok_or_else(|| GpuError::Backend {
            call: "drawing the frame",
            message: "the card took no work".into(),
        })?;
        let taken = read(&device, &staging, submitted, &targets.planes, take)?;
        targets.staging = Some(staging);
        // Kept only after a frame that went well: the next one after a
        // failure starts from nothing.
        self.targets = Some(targets);
        Ok(taken)
    }
}

/// The offsets of the constants of a picture's passes, in the order
/// [`steps`] runs them.
fn lay_out(picture: &Picture<'_>, size: (u32, u32), constants: &mut Constants) -> Vec<u32> {
    let mut offsets = Vec::new();
    let mut scene = |constants: &mut Constants, (background, layers): SceneDraw<'_>| {
        offsets.push(constants.slot());
        let [red, green, blue] = background.map(f32::from);
        constants.floats(&[red, green, blue, 1.0]);
        constants.words(&[size.0, size.1, 0, 0]);
        for layer in layers {
            offsets.push(constants.layer(&layer.params, size.0));
        }
    };
    match picture {
        Picture::Scene(drawn) => scene(constants, *drawn),
        Picture::Transition(from, to, mix) => {
            scene(constants, *from);
            scene(constants, *to);
            offsets.push(constants.mix(*mix, size));
        }
        Picture::Fit(source, placement) => {
            offsets.push(constants.slot());
            let FitPlacement {
                x,
                y,
                width,
                height,
            } = *placement;
            constants.words(&[x, y, width, height]);
            let (source_width, source_height) = source.size();
            constants.words(&[source_width, source_height, size.0, size.1]);
        }
    }
    offsets
}

/// The dispatches that draw `picture`, with the constants [`lay_out`] put
/// at `offsets`.
fn steps<'a>(
    picture: &Picture<'a>,
    passes: &'a Passes,
    offsets: &[u32],
    size: (u32, u32),
    incoming: Option<&'a (Canvas, wgpu::BindGroup)>,
) -> Vec<Step<'a>> {
    let mut steps = Vec::with_capacity(offsets.len() + 2);
    let mut offsets = offsets.iter().copied();
    let mut scene = |layers: &'a [LayerDraw<'a>], on_incoming: bool| {
        let clear = [(&passes.clear, None, size)];
        let layers = layers.iter().map(|layer| {
            let [x0, y0, x1, y1] = layer.params.bounds;
            let covered = (x1 - x0, y1 - y0);
            (&passes.layer, Some(layer.source.group()), covered)
        });
        for ((pipeline, second, extent), constants) in
            clear.into_iter().chain(layers).zip(&mut offsets)
        {
            steps.push(Step {
                pipeline,
                on_incoming,
                second,
                constants,
                extent,
            });
        }
    };
    let last = match *picture {
        Picture::Scene((_, layers)) => {
            scene(layers, false);
            None
        }
        Picture::Transition((_, from), (_, to), _) => {
            scene(from, false);
            scene(to, true);
            Some((&passes.mix, incoming.map(|(_, group)| group)))
        }
        Picture::Fit(source, _) => Some((&passes.fit, Some(source.group()))),
    };
    if let (Some((pipeline, second)), Some(constants)) = (last, offsets.next()) {
        steps.push(Step {
            pipeline,
            on_incoming: false,
            second,
            constants,
            extent: size,
        });
    }
    steps
}

/// The dispatches that write the rows of `output`.
fn conversion<'a>(
    passes: &'a Passes,
    output: OutputFormat,
    targets: &'a Targets,
    constants: u32,
) -> impl Iterator<Item = Step<'a>> {
    let pipelines = match output {
        OutputFormat::Nv12(_) => [Some(&passes.luma), Some(&passes.chroma_nv12)],
        OutputFormat::I420(_) => [Some(&passes.luma), Some(&passes.chroma_i420)],
        OutputFormat::Bgra => [Some(&passes.bgra), None],
    };
    // One thread writes a word of its plane; both I420 chroma planes are
    // written together.
    pipelines
        .into_iter()
        .flatten()
        .zip(&targets.planes)
        .map(move |(pipeline, plane)| Step {
            pipeline,
            on_incoming: false,
            second: Some(&targets.rows_group),
            constants,
            extent: (plane.stride, plane.rows),
        })
}

/// Record `steps`, in order. Each sees what the ones before it wrote.
fn run(encoder: &mut wgpu::CommandEncoder, targets: &Targets, steps: &[Step<'_>]) {
    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
        label: Some("frame"),
        timestamp_writes: None,
    });
    for step in steps {
        if step.extent.0 == 0 || step.extent.1 == 0 {
            continue;
        }
        let canvas = match &targets.incoming {
            Some((incoming, _)) if step.on_incoming => incoming,
            _ => &targets.canvas,
        };
        pass.set_pipeline(step.pipeline);
        pass.set_bind_group(0, &canvas.group, &[step.constants]);
        if let Some(second) = step.second {
            pass.set_bind_group(1, second, &[]);
        }
        pass.dispatch_workgroups(
            step.extent.0.div_ceil(WORKGROUP),
            step.extent.1.div_ceil(WORKGROUP),
            1,
        );
    }
}

/// Wait for `submitted` and hand the rows in `staging` to `take`.
fn read<T>(
    device: &WgpuDevice,
    staging: &wgpu::Buffer,
    submitted: wgpu::SubmissionIndex,
    planes: &[Plane],
    take: impl FnOnce(&[u8]) -> T,
) -> Result<T, GpuError> {
    const CALL: &str = "reading the frame back";
    let failed = |message: String| {
        // A wait that fails on a lost device is told as the loss.
        device.lost_during(CALL).err().unwrap_or(GpuError::Backend {
            call: CALL,
            message,
        })
    };
    let started = Instant::now();
    let (done, mapped) = mpsc::sync_channel(1);
    device.checked(CALL, || {
        staging.map_async(wgpu::MapMode::Read, .., move |result| {
            // The receiver is gone only when the wait was given up.
            let _ = done.send(result);
        });
    })?;
    device
        .device()
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submitted),
            timeout: Some(READ_TIMEOUT),
        })
        .map_err(|error| failed(error.to_string()))?;
    // Another thread's poll may be the one that runs the callback.
    mapped
        .recv_timeout(READ_TIMEOUT)
        .map_err(|_| failed("the card did not finish the frame".into()))?
        .map_err(|error| failed(error.to_string()))?;
    let taken = {
        let view = staging
            .get_mapped_range(..)
            .map_err(|error| failed(error.to_string()))?;
        match without_padding(&view, planes) {
            Some(packed) => take(&packed),
            None => take(&view),
        }
    };
    staging.unmap();
    device
        .transfer_counters()
        .record_readback(staging.size(), started.elapsed());
    Ok(taken)
}

fn buffer(device: &WgpuDevice, label: &str, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage,
        mapped_at_creation: false,
    })
}

fn constants_buffer(device: &WgpuDevice, slots: usize) -> wgpu::Buffer {
    buffer(
        device,
        "constants",
        slots as u64 * u64::from(CONSTANTS_SLOT),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    )
}

impl Canvas {
    fn new(
        device: &WgpuDevice,
        passes: &Passes,
        (width, height): (u32, u32),
        constants: &wgpu::Buffer,
    ) -> Self {
        let buffer = buffer(
            device,
            "canvas",
            u64::from(width) * u64::from(height) * CANVAS_PIXEL,
            wgpu::BufferUsages::STORAGE,
        );
        let group = passes.canvas_group(device.device(), &buffer, constants);
        Self { buffer, group }
    }
}

impl Targets {
    fn new(device: &WgpuDevice, passes: &Passes, size: (u32, u32), planes: Vec<Plane>) -> Self {
        let constants = constants_buffer(device, FIRST_SLOTS);
        let words = planes.iter().map(|plane| plane.end()).max().unwrap_or(1);
        let rows = buffer(
            device,
            "rows",
            u64::from(words) * 4,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        );
        Self {
            size,
            canvas: Canvas::new(device, passes, size, &constants),
            incoming: None,
            rows_group: passes.rows_group(device.device(), &rows),
            constants,
            rows,
            planes,
            staging: None,
        }
    }

    /// Make what a frame with `constants` bytes of constants, `transition`
    /// or not, still lacks. Returns the buffer its rows are read in.
    fn prepare(
        &mut self,
        device: &WgpuDevice,
        passes: &Passes,
        constants: usize,
        transition: bool,
    ) -> wgpu::Buffer {
        // The last slot is bound whole.
        let slots = constants.div_ceil(CONSTANTS_SLOT as usize);
        if slots as u64 * u64::from(CONSTANTS_SLOT) > self.constants.size() {
            self.constants = constants_buffer(device, slots.next_power_of_two());
            let canvases = [
                Some(&mut self.canvas),
                self.incoming.as_mut().map(|(c, _)| c),
            ];
            for canvas in canvases.into_iter().flatten() {
                canvas.group =
                    passes.canvas_group(device.device(), &canvas.buffer, &self.constants);
            }
        }
        if transition && self.incoming.is_none() {
            let canvas = Canvas::new(device, passes, self.size, &self.constants);
            let group = passes.incoming_group(device.device(), &canvas.buffer);
            self.incoming = Some((canvas, group));
        } else if !transition {
            // Let go by the first frame after a transition (ADR-0429).
            self.incoming = None;
        }
        self.staging.take().unwrap_or_else(|| {
            buffer(
                device,
                "rows read back",
                self.rows.size(),
                wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            )
        })
    }
}
