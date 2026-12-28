//! The compute pipelines of the compositor, compiled once per device.
//!
//! Every pass binds the canvas and its constants in group 0, and in group 1
//! what else it reads or writes: a source, the canvas mixed in, or the rows
//! read back.

use std::borrow::Cow;
use std::num::NonZeroU64;

/// Bytes between the constants of two passes in the constants buffer, and
/// the most one pass has: the alignment every device takes.
pub(super) const CONSTANTS_SLOT: u32 = 256;

/// Side of the square of pixels one workgroup of the shaders draws.
pub(super) const WORKGROUP: u32 = 8;

/// The compositor's passes.
pub(super) struct Passes {
    canvas_layout: wgpu::BindGroupLayout,
    source_layout: wgpu::BindGroupLayout,
    incoming_layout: wgpu::BindGroupLayout,
    rows_layout: wgpu::BindGroupLayout,
    /// Fills the canvas with the background.
    pub(super) clear: wgpu::ComputePipeline,
    /// Draws one layer.
    pub(super) layer: wgpu::ComputePipeline,
    /// Scales one source to fit the canvas.
    pub(super) fit: wgpu::ComputePipeline,
    /// Mixes the incoming canvas of a transition into the outgoing one.
    pub(super) mix: wgpu::ComputePipeline,
    /// The luma plane of the canvas.
    pub(super) luma: wgpu::ComputePipeline,
    /// The interleaved chroma plane of NV12.
    pub(super) chroma_nv12: wgpu::ComputePipeline,
    /// The two chroma planes of I420.
    pub(super) chroma_i420: wgpu::ComputePipeline,
    /// The BGRA rows of a preview.
    pub(super) bgra: wgpu::ComputePipeline,
}

/// A binding of a compute shader.
fn entry(binding: u32, ty: wgpu::BindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty,
        count: None,
    }
}

fn storage(read_only: bool) -> wgpu::BindingType {
    wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Storage { read_only },
        has_dynamic_offset: false,
        min_binding_size: None,
    }
}

impl Passes {
    /// Compile the passes on `device`. Errors go to the caller's scope.
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let layout = |label, entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries,
            })
        };
        let canvas_layout = layout(
            "canvas",
            &[
                entry(0, storage(false)),
                entry(
                    1,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: NonZeroU64::new(u64::from(CONSTANTS_SLOT)),
                    },
                ),
            ],
        );
        let source_layout = layout(
            "source",
            &[entry(
                0,
                wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
            )],
        );
        let incoming_layout = layout("incoming canvas", &[entry(0, storage(true))]);
        let rows_layout = layout("rows", &[entry(0, storage(false))]);

        let module = |label, text: &'static str| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(text)),
            })
        };
        let pipeline = |module: &wgpu::ShaderModule, entry: &str, second| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(entry),
                bind_group_layouts: &[Some(&canvas_layout), second],
                immediate_size: 0,
            });
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&layout),
                module,
                entry_point: Some(entry),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            })
        };
        let clear = module("clear", include_str!("shaders/clear.wgsl"));
        let layer = module("layer", include_str!("shaders/layer.wgsl"));
        let fit = module("fit", include_str!("shaders/fit.wgsl"));
        let mix = module("mix", include_str!("shaders/mix.wgsl"));
        let convert = module("convert", include_str!("shaders/convert.wgsl"));
        let (source, incoming) = (Some(&source_layout), Some(&incoming_layout));
        let rows = Some(&rows_layout);
        Self {
            clear: pipeline(&clear, "main", None),
            layer: pipeline(&layer, "main", source),
            fit: pipeline(&fit, "main", source),
            mix: pipeline(&mix, "main", incoming),
            luma: pipeline(&convert, "luma_main", rows),
            chroma_nv12: pipeline(&convert, "chroma_nv12_main", rows),
            chroma_i420: pipeline(&convert, "chroma_i420_main", rows),
            bgra: pipeline(&convert, "bgra_main", rows),
            canvas_layout,
            source_layout,
            incoming_layout,
            rows_layout,
        }
    }

    /// Group 0: `canvas`, and `constants`, one slot at the offset each
    /// dispatch gives.
    pub(super) fn canvas_group(
        &self,
        device: &wgpu::Device,
        canvas: &wgpu::Buffer,
        constants: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("canvas"),
            layout: &self.canvas_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: canvas.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: constants,
                        offset: 0,
                        size: NonZeroU64::new(u64::from(CONSTANTS_SLOT)),
                    }),
                },
            ],
        })
    }

    /// Group 1 of the passes that read a source.
    pub(super) fn source_group(
        &self,
        device: &wgpu::Device,
        texture: &wgpu::Texture,
    ) -> wgpu::BindGroup {
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let resource = wgpu::BindingResource::TextureView(&view);
        one_entry(device, &self.source_layout, resource)
    }

    /// Group 1 of the mix: the incoming canvas.
    pub(super) fn incoming_group(
        &self,
        device: &wgpu::Device,
        canvas: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        one_entry(device, &self.incoming_layout, canvas.as_entire_binding())
    }

    /// Group 1 of the conversions: the rows they write.
    pub(super) fn rows_group(&self, device: &wgpu::Device, rows: &wgpu::Buffer) -> wgpu::BindGroup {
        one_entry(device, &self.rows_layout, rows.as_entire_binding())
    }
}

fn one_entry(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    resource: wgpu::BindingResource<'_>,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource,
        }],
    })
}

#[cfg(test)]
mod tests {
    use crate::params::{LayerBlend, ALPHA_SCALE, MAX_CLIP_LINES};

    #[test]
    fn the_layer_shader_has_the_numbers_of_the_parameters() {
        let shader = include_str!("shaders/layer.wgsl");
        for (name, mode) in [
            ("BLEND_ADDITIVE", LayerBlend::Additive),
            ("BLEND_MULTIPLY", LayerBlend::Multiply),
            ("BLEND_SCREEN", LayerBlend::Screen),
        ] {
            let line = format!("const {name} = {}u;", mode.shader_value());
            assert!(shader.contains(&line), "layer.wgsl lacks `{line}`");
        }
        let scale = shader
            .split("const ALPHA_SCALE: f32 = ")
            .nth(1)
            .and_then(|rest| rest.split(';').next())
            .and_then(|digits| digits.parse::<f32>().ok())
            .expect("the shader's constant");
        assert_eq!(scale.to_bits(), ALPHA_SCALE.to_bits());
        assert!(shader.contains(&format!("clip: array<vec4f, {MAX_CLIP_LINES}>")));
    }
}
