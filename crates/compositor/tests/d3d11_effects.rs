//! Effects of plugins on the sources of a scene, on WARP (ADR-0455).

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::compositor::{
    CanvasFormat, EffectCompiler, EffectProgram, EffectRun, LayerFilter,
};
use openrecord_compositor::{D3d11Compositor, D3d11EffectCompiler, Layer, Rect, Scene};
use openrecord_domain::plugin::effect::EffectPass;
use openrecord_domain::scene::ColorCorrection;
use openrecord_gpu::d3d11::{
    read_texture, upload_image, AdapterPreference, D3d11Device, PooledTexture,
};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

const SIZE: (u32, u32) = (64, 32);

/// The left half black, the right half white.
fn halves() -> Vec<u8> {
    (0..SIZE.0 * SIZE.1)
        .flat_map(|i| {
            let light = if i % SIZE.0 < SIZE.0 / 2 { 0 } else { 255 };
            [light, light, light, 255]
        })
        .collect()
}

fn cpu() -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: SIZE.0,
        height: SIZE.1,
        stride: SIZE.0 * 4,
        data: halves().into(),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

fn on_the_card(device: &Arc<D3d11Device>) -> VideoFrame {
    let guard = device.lock_context();
    let (width, height) = SIZE;
    let format = PixelFormat::Bgra8;
    let texture = upload_image(&guard, width, height, format, &halves(), width * 4).unwrap();
    VideoFrame::Gpu {
        format,
        width,
        height,
        handle: texture.into_handle(),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

fn program(shaders: &[&str], passes: &[(usize, u32)]) -> Arc<EffectProgram> {
    Arc::new(EffectProgram {
        passes: passes
            .iter()
            .map(|&(shader, shrink)| EffectPass {
                shader,
                shrink,
                only_when: None,
            })
            .collect(),
        remembers: None,
        code: shaders
            .iter()
            .map(|shader| D3d11EffectCompiler.compile(shader).unwrap())
            .collect(),
    })
}

fn run(program: &Arc<EffectProgram>, first: f32, time: f32) -> LayerFilter {
    let mut params = [[0.0; 4]; 16];
    params[0][0] = first;
    LayerFilter::Effect(Box::new(EffectRun {
        moves: time > 0.0,
        time,
        ..EffectRun::new(Arc::clone(program), params)
    }))
}

struct Rig {
    device: Arc<D3d11Device>,
    compositor: D3d11Compositor,
}

impl Rig {
    fn new() -> Self {
        let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
        let canvas = CanvasFormat {
            width: 64,
            height: 32,
            pixel_format: PixelFormat::Nv12,
            color_space: ColorSpace::BT709_SDR,
        };
        Self {
            compositor: D3d11Compositor::new(Arc::clone(&device), canvas).unwrap(),
            device,
        }
    }

    /// The first row of `source` through `chain`, one value per pixel.
    fn row(&mut self, source: &VideoFrame, chain: Vec<LayerFilter>) -> Vec<u8> {
        let scene = Scene {
            background: [0; 3],
            layers: vec![Layer::new(0, Rect::new(0.0, 0.0, 64.0, 32.0))],
        };
        let (_, frames) = self
            .compositor
            .filter_scene(&scene, &[chain], std::slice::from_ref(source))
            .unwrap();
        let filtered = frames.last().unwrap();
        assert_eq!(filtered.size(), SIZE);
        let VideoFrame::Gpu { handle, .. } = filtered else {
            panic!("an effect gives a texture");
        };
        let texture = PooledTexture::from_handle(handle, &self.device).unwrap();
        let image = read_texture(&self.device.lock_context(), texture.texture()).unwrap();
        image.row(0).chunks(4).map(|pixel| pixel[2]).collect()
    }
}

const LESS: &str = "fn effect(uv: vec2f) -> vec4f {
    return picture(uv) * vec4f(vec3f(param(0u).x), 1.0);
}";

#[test]
fn an_effect_works_on_a_capture_and_on_a_picture_in_memory() {
    let mut rig = Rig::new();
    let half = program(&[LESS], &[(0, 1)]);
    let capture = on_the_card(&rig.device);
    for source in [&cpu(), &capture] {
        let row = rig.row(source, vec![run(&half, 0.5, 0.0)]);
        assert_eq!((row[4], row[60]), (0, 128));
        let row = rig.row(source, vec![run(&half, 1.0, 0.0)]);
        assert_eq!(
            (row[4], row[60]),
            (0, 255),
            "another value, another picture"
        );
    }
}

#[test]
fn passes_follow_one_another_at_their_own_size() {
    let mut rig = Rig::new();
    // Made eight times smaller, then drawn back over the source.
    let back = "fn effect(uv: vec2f) -> vec4f {
        return mix(original(uv), picture(uv), param(0u).x);
    }";
    let blur = program(
        &[
            "fn effect(uv: vec2f) -> vec4f { return picture(uv); }",
            back,
        ],
        &[(0, 8), (1, 1)],
    );
    let row = rig.row(&cpu(), vec![run(&blur, 1.0, 0.0)]);
    assert_eq!((row[2], row[61]), (0, 255));
    assert!((60..=190).contains(&row[31]), "blurred edge, {}", row[31]);
    let row = rig.row(&cpu(), vec![run(&blur, 0.0, 0.0)]);
    assert_eq!((row[31], row[32]), (0, 255), "the source as it was");
}

#[test]
fn an_effect_stands_among_the_other_filters_and_moves_with_time() {
    let mut rig = Rig::new();
    let dark = ColorCorrection {
        brightness: -0.5,
        ..ColorCorrection::default()
    };
    let same = program(&[LESS], &[(0, 1)]);
    let chain = vec![LayerFilter::ColorCorrection(dark), run(&same, 0.5, 0.0)];
    let row = rig.row(&cpu(), chain);
    assert!((62..=66).contains(&row[60]), "{}", row[60]);

    let clock = program(
        &["fn effect(uv: vec2f) -> vec4f { return vec4f(vec3f(time()), 1.0); }"],
        &[(0, 1)],
    );
    let first = rig.row(&cpu(), vec![run(&clock, 0.0, 0.2)]);
    let later = rig.row(&cpu(), vec![run(&clock, 0.0, 0.8)]);
    assert_eq!((first[0], later[0]), (51, 204));
}
