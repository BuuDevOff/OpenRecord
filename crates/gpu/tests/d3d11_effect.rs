//! A plugin's WGSL on a real Direct3D 11 device, without a window.
#![cfg(windows)]

use std::time::{Duration, Instant};

use openrecord_gpu::d3d11::{
    compile_effect, filter_output_bind_flags, read_texture, upload_image, AdapterPreference,
    D3d11Device, EffectParams, GpuTimer, PooledTexture, SourceFilterEngine, TexturePool,
    TexturePoolConfig,
};
use openrecord_gpu::effect::EffectShader;

/// The software device, then the card when there is one.
fn devices() -> Vec<std::sync::Arc<D3d11Device>> {
    let mut all =
        vec![D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows")];
    all.extend(D3d11Device::create(AdapterPreference::Default).ok());
    all
}

/// A picture where every pixel has its own color, and alpha 255 or 128.
fn picture(width: u32, height: u32) -> Vec<u8> {
    (0..width * height)
        .flat_map(|i| {
            let [a, b, ..] = i.to_le_bytes();
            [a, b, 255 - a, if i % 7 == 0 { 128 } else { 255 }]
        })
        .collect()
}

struct Rig {
    engine: SourceFilterEngine,
    device: std::sync::Arc<D3d11Device>,
    pool: TexturePool,
    source: PooledTexture,
}

impl Rig {
    fn new(device: std::sync::Arc<D3d11Device>, (width, height): (u32, u32)) -> Self {
        let source = upload_image(
            &device.lock_context(),
            width,
            height,
            openrecord_media_core::PixelFormat::Bgra8,
            &picture(width, height),
            width * 4,
        )
        .unwrap();
        let config = TexturePoolConfig {
            bind_flags: filter_output_bind_flags(),
            ..TexturePoolConfig::bgra8(3)
        };
        Self {
            engine: SourceFilterEngine::new(device.clone()).unwrap(),
            pool: TexturePool::new(device.clone(), config).unwrap(),
            device,
            source,
        }
    }

    fn run(&self, wgsl: &str, params: [[f32; 4]; 16]) -> PooledTexture {
        let bytecode = compile_effect(&EffectShader::new(wgsl).unwrap()).unwrap();
        let effect = self.engine.effect(&bytecode).unwrap();
        let (width, height) = self.source.size();
        let output = self.pool.acquire(width, height).unwrap();
        #[allow(clippy::cast_precision_loss)]
        let constants = EffectParams {
            size: [width as f32, height as f32],
            params,
            ..EffectParams::default()
        };
        let guard = self.device.lock_context();
        self.engine
            .run_effect(
                &guard,
                &effect,
                &constants,
                &self.source,
                &self.source,
                &output,
            )
            .unwrap();
        drop(guard);
        output
    }

    fn pixels(&self, texture: &PooledTexture) -> Vec<u8> {
        let image = read_texture(&self.device.lock_context(), texture.texture()).unwrap();
        (0..image.height)
            .flat_map(|y| image.row(y).to_vec())
            .collect()
    }
}

#[test]
fn a_picture_goes_through_and_a_parameter_changes_it() {
    for device in devices() {
        let rig = Rig::new(device, (64, 36));
        let before = picture(64, 36);
        let same = rig.run(
            "fn effect(uv: vec2f) -> vec4f { return picture(uv); }",
            [[0.0; 4]; 16],
        );
        for (a, b) in rig.pixels(&same).iter().zip(&before) {
            assert!(a.abs_diff(*b) <= 1, "{a} for {b}");
        }
        let mut params = [[0.0; 4]; 16];
        params[1][2] = 1.0;
        let red = rig.run(
            "fn effect(uv: vec2f) -> vec4f { return vec4f(param(1u).z, 0.0, 0.0, 1.0); }",
            params,
        );
        assert!(rig.pixels(&red).chunks(4).all(|p| p == [0, 0, 255, 255]));
    }
}

#[test]
fn a_loop_without_end_ends() {
    let endless = "
        fn turn(x: f32) -> f32 {
          var i = x;
          while (i >= 0.0) { i = i + 0.001; if (i > 100.0) { i = 0.0; } }
          return i;
        }
        fn effect(uv: vec2f) -> vec4f {
          return vec4f(turn(uv.x), turn(uv.y), 0.5, 1.0);
        }";
    for device in devices() {
        let rig = Rig::new(device, (640, 360));
        let started = Instant::now();
        let made = rig.run(endless, [[0.0; 4]; 16]);
        assert_eq!(rig.pixels(&made).len(), 640 * 360 * 4);
        rig.device.removed_reason().unwrap();
        assert!(started.elapsed() < Duration::from_secs(20));
    }
}

/// What an effect costs the card: `--ignored --nocapture`.
#[test]
#[ignore = "a measurement, not a check"]
fn how_long_an_effect_takes() {
    let blur = "fn effect(uv: vec2f) -> vec4f {
        var sum = vec4f(0.0);
        for (var i = -8; i <= 8; i++) { sum += pixel(vec2i(uv * size()) + vec2i(i, 0)); }
        return sum / 17.0;
    }";
    let endless = "fn effect(uv: vec2f) -> vec4f {
        var i = uv.x;
        while (i >= 0.0) { i = sin(i) + 1.0; }
        return vec4f(i);
    }";
    let Ok(device) = D3d11Device::create(AdapterPreference::Default) else {
        return;
    };
    println!("{}", device.adapter().description);
    for size in [(1920, 1080), (2560, 1440), (3840, 2160)] {
        for (name, wgsl) in [
            (
                "copy",
                "fn effect(uv: vec2f) -> vec4f { return picture(uv); }",
            ),
            ("blur of 17", blur),
            ("endless", endless),
        ] {
            let rig = Rig::new(device.clone(), size);
            let started = Instant::now();
            let bytecode = compile_effect(&EffectShader::new(wgsl).unwrap()).unwrap();
            let compiled = started.elapsed();
            let effect = rig.engine.effect(&bytecode).unwrap();
            let output = rig.pool.acquire(size.0, size.1).unwrap();
            let mut timer = GpuTimer::new(&device, 4).unwrap();
            #[allow(clippy::cast_precision_loss)]
            let constants = EffectParams {
                size: [size.0 as f32, size.1 as f32],
                ..EffectParams::default()
            };
            let mut all = Vec::new();
            for _ in 0..60 {
                let guard = device.lock_context();
                let span = timer.begin(&guard).unwrap().unwrap();
                rig.engine
                    .run_effect(
                        &guard,
                        &effect,
                        &constants,
                        &rig.source,
                        &rig.source,
                        &output,
                    )
                    .unwrap();
                timer.end(&guard, span).unwrap();
                all.extend(timer.wait_all(&guard).unwrap().into_iter().flatten());
            }
            all.sort();
            println!(
                "{size:?} {name}: {:?} a pass, compiled in {compiled:?}",
                all[all.len() / 2]
            );
        }
    }
}
