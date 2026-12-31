//! What an effect of a plugin can do besides reading its source (ADR-0455):
//! room around it, the user's picture, its own past, the user's actions,
//! passes left out; and what it holds on the card, and the time it takes.
//!
//! The same cases on Direct3D 11 (WARP, then the graphics card) and on
//! Vulkan and Metal (a software adapter, then the card), those there are.

use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::compositor::{
    pressed, CanvasFormat, Crop, EffectCompiler, EffectMemory, EffectProgram, EffectRun,
    LayerFilter,
};
use openrecord_compositor::{Layer, Rect, Scene};
use openrecord_domain::plugin::effect::EffectPass;
use openrecord_domain::scene::ColorCorrection;
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

#[cfg(windows)]
mod card {
    pub use openrecord_compositor::{
        D3d11Compositor as Compositor, D3d11EffectCompiler as Compiler,
    };
    use openrecord_gpu::d3d11::read_texture;
    pub use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device as Device, PooledTexture};
    use openrecord_media_core::VideoFrame;

    pub const DEVICES: [AdapterPreference; 2] =
        [AdapterPreference::Warp, AdapterPreference::Default];

    /// The rows of a texture, and the bytes from one to the next.
    pub fn read(device: &Device, frame: &VideoFrame) -> (Vec<u8>, usize) {
        let VideoFrame::Gpu { handle, .. } = frame else {
            panic!("an effect gives a texture");
        };
        let texture = PooledTexture::from_handle(handle, device).unwrap();
        let image = read_texture(&device.lock_context(), texture.texture()).unwrap();
        (image.data, image.stride as usize)
    }

    /// Textures held, and made so far.
    pub fn held(compositor: &Compositor) -> (usize, u64) {
        let textures = compositor.filter_textures();
        (textures.count, textures.made)
    }
}

#[cfg(not(windows))]
mod card {
    pub use openrecord_compositor::{WgpuCompositor as Compositor, WgpuEffectCompiler as Compiler};
    pub use openrecord_gpu::portable::{AdapterPreference, SourceTexture, WgpuDevice as Device};
    use openrecord_media_core::VideoFrame;

    pub const DEVICES: [AdapterPreference; 2] =
        [AdapterPreference::Software, AdapterPreference::Default];

    pub fn read(device: &Device, frame: &VideoFrame) -> (Vec<u8>, usize) {
        let VideoFrame::Gpu { handle, .. } = frame else {
            panic!("an effect gives a texture");
        };
        let rows = SourceTexture::from_handle(handle, device)
            .unwrap()
            .read(device)
            .unwrap();
        (rows.data, rows.stride as usize)
    }

    pub fn held(compositor: &Compositor) -> (usize, u64) {
        compositor.effect_textures()
    }
}

use card::{held, read, Compiler, Compositor, Device};

fn picture(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> VideoFrame {
    let pixels = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
    let data: Vec<u8> = pixels.flat_map(|(x, y)| pixel(x, y)).collect();
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        stride: width * 4,
        data: data.into(),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

fn grey(width: u32, height: u32, light: u8) -> VideoFrame {
    picture(width, height, |_, _| [light, light, light, 255])
}

fn program(
    shaders: &[&str],
    passes: &[(usize, u32)],
    remembers: Option<usize>,
) -> Arc<EffectProgram> {
    let pass = |&(shader, shrink)| EffectPass {
        shader,
        shrink,
        only_when: None,
    };
    Arc::new(EffectProgram {
        passes: passes.iter().map(pass).collect(),
        remembers,
        code: shaders
            .iter()
            .map(|shader| Compiler.compile(shader).unwrap())
            .collect(),
    })
}

fn at(owner: u64, moment: u64) -> EffectMemory {
    EffectMemory { owner, moment }
}

struct Rig {
    device: Arc<Device>,
    compositor: Compositor,
}

/// The pixels of a picture.
struct Seen {
    size: (u32, u32),
    data: Vec<u8>,
    stride: usize,
}

impl Seen {
    fn pixel(&self, x: usize, y: usize) -> [u8; 4] {
        let at = y * self.stride + x * 4;
        self.data[at..at + 4].try_into().unwrap()
    }
}

impl Rig {
    fn all() -> Vec<Self> {
        let made = card::DEVICES.into_iter().filter_map(|preference| {
            Device::create(preference)
                .inspect_err(|error| println!("{preference:?}: {error}"))
                .ok()
        });
        let rigs: Vec<Self> = made.map(Self::on).collect();
        assert!(!rigs.is_empty() || cfg!(not(windows)));
        rigs
    }

    fn on(device: Arc<Device>) -> Self {
        let canvas = CanvasFormat {
            width: 160,
            height: 90,
            pixel_format: PixelFormat::Nv12,
            color_space: ColorSpace::BT709_SDR,
        };
        Self {
            compositor: Compositor::new(Arc::clone(&device), canvas).unwrap(),
            device,
        }
    }

    /// `sources` through `chains`, one layer each, the first of the first.
    fn filter(
        &mut self,
        sources: &[VideoFrame],
        chains: &[Vec<LayerFilter>],
    ) -> (Scene, Vec<VideoFrame>) {
        let layers = (0..chains.len()).map(|source| {
            let (width, height) = sources[source].size();
            #[allow(clippy::cast_precision_loss)]
            Layer::new(source, Rect::new(0.0, 0.0, width as f32, height as f32))
        });
        let scene = Scene {
            background: [0; 3],
            layers: layers.collect(),
        };
        self.compositor
            .filter_scene(&scene, chains, sources)
            .unwrap()
    }

    /// What `run` gives of the first of `sources`.
    fn see(&mut self, sources: &[VideoFrame], run: EffectRun) -> Seen {
        let (scene, frames) = self.filter(sources, &[vec![LayerFilter::Effect(Box::new(run))]]);
        let frame = &frames[scene.layers[0].source];
        let (data, stride) = read(&self.device, frame);
        Seen {
            size: frame.size(),
            data,
            stride,
        }
    }
}

const SAME: &str = "fn effect(uv: vec2f) -> vec4f { return picture(uv); }";
const NONE: [[f32; 4]; 16] = [[0.0; 4]; 16];

#[test]
fn an_effect_is_given_room_around_its_source() {
    // Red where the source is, green as wide as the margin says.
    let edges = "fn effect(uv: vec2f) -> vec4f {
        let inside = all(uv > edge()) && all(uv < vec2f(1.0) - edge());
        let sizes = all(original_size() == vec2f(28.0, 20.0)) && all(picture_size() == original_size())
            && all(size() == original_size());
        let same = all(abs(original_pixel(vec2i(uv * size())) - original(uv)) < vec4f(0.01));
        return vec4f(original(uv).r, f32(inside), f32(sizes && same), 1.0);
    }";
    for mut rig in Rig::all() {
        let source = [grey(16, 8, 255)];
        let run = EffectRun {
            grow: 6,
            ..EffectRun::new(program(&[edges], &[(0, 1)], None), NONE)
        };
        let seen = rig.see(&source, run);
        assert_eq!(seen.size, (28, 20));
        for y in 0..20 {
            for x in 0..28 {
                let inside = (6..22).contains(&x) && (6..14).contains(&y);
                let light = if inside { 255 } else { 0 };
                assert_eq!(seen.pixel(x, y), [255, light, light, 255], "{x} {y}");
            }
        }
        // Through a small pass: transparent far from the source, and the
        // second pass reads what the first gave, not a margin more.
        let run = EffectRun {
            grow: 8,
            ..EffectRun::new(program(&[SAME], &[(0, 4), (0, 1)], None), NONE)
        };
        let seen = rig.see(&source, run);
        assert_eq!(seen.size, (32, 24));
        assert_eq!(seen.pixel(0, 0), [0; 4]);
        assert_eq!(seen.pixel(16, 12), [255; 4]);
    }
}

#[test]
fn a_source_given_room_does_not_move_on_the_canvas() {
    // Black at its edges, for the canvas to hide how each is cut.
    let source = picture(48, 32, |x, y| {
        let edge = x < 4 || y < 4 || x >= 44 || y >= 28;
        let light = |on: bool| if on && !edge { 230 } else { 0 };
        [
            light(x > 24),
            light(y > 12),
            light((x / 6 + y / 6) % 2 == 0),
            255,
        ]
    });
    let same = program(&[SAME], &[(0, 1)], None);
    for mut rig in Rig::all() {
        for (turn, mirrored, crop) in [
            (0.0, false, None),
            (30.0, true, None),
            (75.0, false, Some((0, 0, 40, 32))),
            (200.0, true, Some((8, 6, 40, 20))),
        ] {
            let mut layer = Layer::new(0, Rect::new(30.0, 20.0, 90.0, 50.0));
            layer.rotation_degrees = turn;
            layer.mirrored = mirrored;
            layer.crop = crop.map(|(x, y, width, height)| Crop {
                x,
                y,
                width,
                height,
            });
            let scene = Scene {
                background: [0; 3],
                layers: vec![layer],
            };
            let mut drawn = |grow| {
                let run = EffectRun {
                    grow,
                    ..EffectRun::new(Arc::clone(&same), NONE)
                };
                let chain = vec![vec![LayerFilter::Effect(Box::new(run))]];
                let sources = std::slice::from_ref(&source);
                let frame = rig
                    .compositor
                    .compose_filtered(&scene, &chain, sources, Timestamp::from_nanos(0))
                    .unwrap();
                luma(&rig.device, &frame)
            };
            let (before, after) = (drawn(0), drawn(20));
            let far = before
                .iter()
                .zip(&after)
                .filter(|(a, b)| a.abs_diff(**b) > 3);
            // The cut edge of a crop is smoothed otherwise once there is
            // something beyond it.
            let allowed = if crop.is_some() { 160 * 90 / 50 } else { 0 };
            let far = far.count();
            assert!(far <= allowed, "{far} pixels differ at {turn} {crop:?}");
            assert!(before.iter().any(|light| *light > 100));
        }
    }
}

/// The luma of a 160 x 90 canvas.
fn luma(device: &Device, frame: &VideoFrame) -> Vec<u8> {
    let (data, stride) = match frame {
        VideoFrame::Cpu { data, stride, .. } => (data.to_vec(), *stride as usize),
        VideoFrame::Gpu { .. } => read(device, frame),
    };
    (0..90)
        .flat_map(|y| data[y * stride..y * stride + 160].to_vec())
        .collect()
}

#[test]
fn a_picture_of_the_user_is_read_and_uploaded_once() {
    let over = "fn effect(uv: vec2f) -> vec4f {
        if (image_size().x == 0.0) { return vec4f(0.0, 0.0, 0.0, 1.0) + image(uv); }
        return vec4f(image(uv).rgb, 1.0) * f32(all(image_size() == vec2f(2.0, 2.0)));
    }";
    let over = program(&[over], &[(0, 1)], None);
    for mut rig in Rig::all() {
        let logo = picture(2, 2, |x, _| {
            if x == 0 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            }
        });
        let run = EffectRun {
            picture: Some(1),
            ..EffectRun::new(Arc::clone(&over), NONE)
        };
        let seen = rig.see(&[grey(8, 8, 50), logo.clone()], run.clone());
        assert_eq!(
            (seen.pixel(0, 4), seen.pixel(7, 4)),
            ([255, 0, 0, 255], [0, 0, 255, 255])
        );
        let before = rig.device.transfers().uploads;
        for light in 0..10 {
            rig.see(&[grey(8, 8, light), logo.clone()], run.clone());
        }
        // The source each time; the picture no more.
        assert_eq!(rig.device.transfers().uploads - before, 10);
        // Another picture gives another result, and none is transparent.
        let seen = rig.see(&[grey(8, 8, 9), grey(2, 2, 77)], run);
        assert_eq!(seen.pixel(3, 3), [77, 77, 77, 255]);
        let without = EffectRun::new(Arc::clone(&over), NONE);
        assert_eq!(
            rig.see(&[grey(8, 8, 9)], without).pixel(3, 3),
            [0, 0, 0, 255]
        );
    }
}

/// One more of 255 at each frame, from nothing.
const COUNT: &str = "fn effect(uv: vec2f) -> vec4f {
    return vec4f(before_pixel(vec2i(uv * size())).rgb + vec3f(1.0 / 255.0), 1.0);
}";

#[test]
fn the_past_of_an_effect_moves_on_once_for_each_frame() {
    let count = program(&[COUNT], &[(0, 1)], Some(0));
    for mut rig in Rig::all() {
        let source = [grey(8, 8, 9)];
        let mut see = |owner, moment| {
            let run = EffectRun {
                memory: Some(at(owner, moment)),
                ..EffectRun::new(Arc::clone(&count), NONE)
            };
            rig.see(&source, run).pixel(4, 4)[0]
        };
        assert_eq!([see(1, 10), see(1, 11), see(1, 12)], [1, 2, 3]);
        // Asked again at the same frame, by the other scene of a transition.
        assert_eq!([see(1, 12), see(2, 12), see(1, 12)], [3, 1, 3]);
        assert_eq!([see(1, 13), see(2, 13)], [4, 2]);
        // Another view keeps its own.
        let mut other = Rig::on(Arc::clone(&rig.device));
        let run = EffectRun {
            memory: Some(at(1, 14)),
            ..EffectRun::new(Arc::clone(&count), NONE)
        };
        assert_eq!(other.see(&source, run.clone()).pixel(4, 4)[0], 1);
        assert_eq!(rig.see(&source, run).pixel(4, 4)[0], 5);
    }
}

#[test]
fn a_pass_is_remembered_at_its_own_size_and_kept_when_left_out() {
    let show = "fn effect(uv: vec2f) -> vec4f { return vec4f(pixel(vec2i(0)).r, before(uv).r, 0.0, 1.0); }";
    let two = program(&[COUNT, show], &[(0, 4), (1, 1)], Some(0));
    for mut rig in Rig::all() {
        let source = [grey(16, 16, 200)];
        let mut see = |moment, left_out| {
            let run = EffectRun {
                memory: Some(at(3, moment)),
                left_out,
                ..EffectRun::new(Arc::clone(&two), NONE)
            };
            let [_, green, red, _] = rig.see(&source, run).pixel(9, 9);
            (red, green)
        };
        assert_eq!([see(1, 0), see(2, 0)], [(1, 0), (2, 1)]);
        // Left out, the last pass reads the source, and the past stays.
        assert_eq!([see(3, 1), see(4, 1)], [(200, 2), (200, 2)]);
        assert_eq!(see(5, 0), (3, 2));
    }
}

#[test]
fn a_shader_that_only_a_pass_left_out_runs_is_not_needed() {
    let own = program(&[SAME], &[(1, 1), (0, 1)], None);
    let program = Arc::new(EffectProgram {
        passes: own.passes.clone(),
        remembers: None,
        code: vec![Arc::clone(&own.code[0]), Arc::from([])],
    });
    for mut rig in Rig::all() {
        let source = [grey(8, 8, 200)];
        let run = EffectRun {
            left_out: 1,
            ..EffectRun::new(Arc::clone(&program), NONE)
        };
        assert_eq!(rig.see(&source, run).pixel(3, 3), [200, 200, 200, 255]);
        // Drawn all the same, it is an error, not a picture.
        let run = EffectRun::new(Arc::clone(&program), NONE);
        let scene = Scene {
            background: [0; 3],
            layers: vec![Layer::new(0, Rect::new(0.0, 0.0, 8.0, 8.0))],
        };
        let chain = vec![vec![LayerFilter::Effect(Box::new(run))]];
        let refused = rig.compositor.filter_scene(&scene, &chain, &source);
        assert!(refused.is_err());
    }
}

#[test]
fn a_picture_kept_for_a_thousand_frames_does_not_change() {
    let hold = "fn effect(uv: vec2f) -> vec4f {
        let kept = before_pixel(vec2i(uv * size()));
        if (action(0u).x == 1.0) { return kept; }
        return picture(uv);
    }";
    let hold = program(&[hold], &[(0, 1)], Some(0));
    let noise = |x: u32, y: u32| {
        let [a, b, c, d] = (x * 7919 + y * 104_729 + 13)
            .wrapping_mul(2_654_435_761)
            .to_le_bytes();
        [a, b, c, if d < 90 { d / 30 } else { d }]
    };
    for mut rig in Rig::all() {
        let source = [picture(32, 32, noise)];
        let mut run = EffectRun {
            memory: Some(at(1, 0)),
            ..EffectRun::new(Arc::clone(&hold), NONE)
        };
        rig.see(&source, run.clone());
        run.actions[0] = pressed(true, Duration::ZERO, 1);
        run.memory = Some(at(1, 1));
        let first = rig.see(&source, run.clone()).data;
        for moment in 2..1000 {
            run.memory = Some(at(1, moment));
            rig.filter(
                &[grey(32, 32, 7)],
                &[vec![LayerFilter::Effect(Box::new(run.clone()))]],
            );
        }
        run.memory = Some(at(1, 1000));
        assert!(first == rig.see(&source, run).data);
    }
}

#[test]
fn an_action_is_given_to_the_shader() {
    let show = "fn effect(uv: vec2f) -> vec4f {
        return vec4f(action(1u).xyz * vec3f(1.0, 0.1, 0.1), 1.0) * f32(action(0u).y == 1e9);
    }";
    let show = program(&[show], &[(0, 1)], None);
    for mut rig in Rig::all() {
        let mut run = EffectRun::new(Arc::clone(&show), NONE);
        run.actions[1] = pressed(true, Duration::from_secs(4), 2);
        let seen = rig.see(&[grey(4, 4, 9)], run);
        assert_eq!(seen.pixel(1, 1), [51, 102, 255, 255]);
    }
}

/// An effect of every size: twelve passes, a margin and a past.
fn long() -> Arc<EffectProgram> {
    let passes: Vec<_> = [2, 3, 4, 5, 6, 7, 8, 12, 16, 24, 1, 1]
        .map(|shrink| (0, shrink))
        .into();
    program(&[SAME], &passes, Some(11))
}

#[test]
fn nothing_is_made_once_an_effect_is_drawn_and_nothing_is_held_once_it_is_not() {
    for mut rig in Rig::all() {
        let long = long();
        let frame = |rig: &mut Rig, moment: u64| {
            let light = u8::try_from(moment % 200).unwrap();
            let run = |owner| {
                vec![LayerFilter::Effect(Box::new(EffectRun {
                    grow: 10,
                    memory: Some(at(owner, moment)),
                    ..EffectRun::new(Arc::clone(&long), NONE)
                }))]
            };
            let sources = [grey(320, 180, light), grey(200, 120, light)];
            rig.filter(&sources, &[run(1), run(2)]);
        };
        for moment in 0..4 {
            frame(&mut rig, moment);
        }
        let (_, made) = held(&rig.compositor);
        for moment in 4..60 {
            frame(&mut rig, moment);
        }
        let (count, still) = held(&rig.compositor);
        assert_eq!(made, still, "no texture made at each frame");
        // Of each source: ten small, the source, and three of the whole
        // size: the past, the pass before the last, and the last.
        println!("{count} textures for two sources");
        assert!(count <= 2 * 14, "{count}");
        // Then a scene without an effect, for two seconds.
        let plain = vec![LayerFilter::ColorCorrection(ColorCorrection::default())];
        for _ in 0..125 {
            rig.filter(&[grey(16, 16, 1)], std::slice::from_ref(&plain));
        }
        assert_eq!(held(&rig.compositor).0, 0);
    }
}

#[test]
fn a_scene_filtered_once_in_a_while_does_not_hold_the_past_of_an_effect() {
    for mut rig in Rig::all() {
        let count = program(&[COUNT], &[(0, 1)], Some(0));
        let run = EffectRun {
            memory: Some(at(1, 0)),
            ..EffectRun::new(Arc::clone(&count), NONE)
        };
        rig.see(&[grey(64, 64, 1)], run);
        assert!(held(&rig.compositor).0 > 0);
        let plain = vec![LayerFilter::ColorCorrection(ColorCorrection::default())];
        for _ in 0..3 {
            std::thread::sleep(Duration::from_millis(1050));
            rig.filter(&[grey(16, 16, 1)], std::slice::from_ref(&plain));
        }
        assert_eq!(held(&rig.compositor).0, 0);
    }
}

#[test]
fn a_loop_without_end_ends() {
    let endless = "fn effect(uv: vec2f) -> vec4f {
        var turns = 0.0;
        while (uv.x >= 0.0) { turns += 1.0; }
        return vec4f(vec3f(turns / 2048.0), 1.0);
    }";
    let endless = program(&[endless], &[(0, 1)], None);
    for mut rig in Rig::all() {
        let run = EffectRun::new(Arc::clone(&endless), NONE);
        let light = rig.see(&[grey(64, 36, 1)], run).pixel(9, 9)[0];
        // About 1,024 turns were counted, then it was stopped.
        assert!((126..=128).contains(&light), "{light}");
        rig.device.removed_reason().unwrap();
    }
}

#[test]
fn a_still_source_is_uploaded_once_under_an_effect_that_moves() {
    let clock = "fn effect(uv: vec2f) -> vec4f { return picture(uv) * vec4f(vec3f(time()), 1.0); }";
    let clock = program(&[clock], &[(0, 1)], None);
    for mut rig in Rig::all() {
        let source = [grey(8, 8, 200)];
        let see = |rig: &mut Rig, time: f32, moves| {
            let run = EffectRun {
                moves,
                time,
                ..EffectRun::new(Arc::clone(&clock), NONE)
            };
            rig.see(&source, run).pixel(2, 2)[0]
        };
        for _ in 0..8 {
            see(&mut rig, 0.25, true);
            see(&mut rig, 0.5, true);
        }
        let before = rig.device.transfers().uploads;
        assert_eq!(see(&mut rig, 0.5, true), 100);
        assert_eq!(see(&mut rig, 1.0, true), 200);
        assert_eq!(rig.device.transfers().uploads, before);
    }
}

#[test]
fn an_effect_that_does_not_move_is_drawn_once() {
    let same = program(&[SAME], &[(0, 1)], None);
    for mut rig in Rig::all() {
        let source = [grey(8, 8, 200)];
        let chain = || {
            let run = EffectRun::new(Arc::clone(&same), NONE);
            [vec![LayerFilter::Effect(Box::new(run))]]
        };
        rig.filter(&source, &chain());
        let before = (rig.device.transfers().uploads, held(&rig.compositor));
        for _ in 0..5 {
            rig.filter(&source, &chain());
        }
        assert_eq!(
            (rig.device.transfers().uploads, held(&rig.compositor)),
            before
        );
    }
}

#[test]
fn the_time_of_an_effect_is_told_without_waiting() {
    let same = program(&[SAME], &[(0, 1)], None);
    for mut rig in Rig::all() {
        let first = EffectRun::new(Arc::clone(&same), NONE);
        for light in 0..200 {
            // Read back, so that the card has done each before the next.
            rig.see(&[grey(640, 360, light)], first.clone());
        }
        let time = first.cost.time();
        println!("{:?}: {time:?}", rig.device);
        #[cfg(windows)]
        assert!(time.is_some_and(|time| time < Duration::from_secs(1)));
    }
}

/// What effects hold and take on the card: `--ignored --nocapture`.
#[cfg(windows)]
#[test]
#[ignore = "a measurement, not a check"]
fn what_effects_cost() {
    let blur = "fn effect(uv: vec2f) -> vec4f {
        let texel = vec2f(1.0) / picture_size();
        return (picture(uv + texel) + picture(uv - texel)
            + picture(uv + vec2f(texel.x, -texel.y)) + picture(uv - vec2f(texel.x, -texel.y))) * 0.25;
    }";
    let glow = "fn effect(uv: vec2f) -> vec4f {
        let source = original(uv);
        return source + picture(uv) * (1.0 - source.a);
    }";
    let trail = "fn effect(uv: vec2f) -> vec4f { return max(picture(uv), before(uv) * 0.9); }";
    let pyramid = [(0, 2), (0, 4), (0, 8), (0, 4), (0, 2), (1, 1)];
    let cases = [
        ("copy", program(&[SAME], &[(0, 1)], None), 0),
        ("trail", program(&[trail], &[(0, 1)], Some(0)), 0),
        (
            "glow, 6 passes, room of 64",
            program(&[blur, glow], &pyramid, None),
            64,
        ),
        ("12 full passes", program(&[SAME], &[(0, 1); 12], None), 0),
    ];
    let Ok(device) = Device::create(card::AdapterPreference::Default) else {
        return;
    };
    println!("{}", device.adapter().description);
    for (width, height) in [(1920, 1080), (3840, 2160)] {
        let sources = [40, 90].map(|light| {
            let frame = grey(width, height, light);
            let VideoFrame::Cpu { data, stride, .. } = &frame else {
                panic!("a CPU frame");
            };
            let guard = device.lock_context();
            let texture = openrecord_gpu::d3d11::upload_image(
                &guard,
                width,
                height,
                PixelFormat::Bgra8,
                data,
                *stride,
            );
            VideoFrame::Gpu {
                format: PixelFormat::Bgra8,
                width,
                height,
                handle: texture.unwrap().into_handle(),
                color_space: ColorSpace::SRGB,
                pts: Timestamp::from_nanos(0),
            }
        });
        for (name, program, grow) in &cases {
            let mut rig = Rig::on(Arc::clone(&device));
            let first = EffectRun {
                grow: *grow,
                ..EffectRun::new(Arc::clone(program), NONE)
            };
            let mut spent = Duration::ZERO;
            for moment in 0..300_u64 {
                let run = EffectRun {
                    memory: Some(at(1, moment)),
                    ..first.clone()
                };
                let source = &sources[usize::from(moment % 2 == 1)];
                let started = std::time::Instant::now();
                let made = rig.filter(
                    std::slice::from_ref(source),
                    &[vec![LayerFilter::Effect(Box::new(run))]],
                );
                spent += started.elapsed();
                drop(made);
                std::thread::sleep(Duration::from_millis(4));
            }
            let held = rig.compositor.filter_textures();
            println!(
                "{width}x{height} {name}: {:?} on the card, {:?} of the processor, {} textures, {} MiB",
                first.cost.time(),
                spent / 300,
                held.count,
                held.bytes >> 20
            );
        }
    }
}
