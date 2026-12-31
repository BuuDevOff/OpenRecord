//! Shaders that come with a plugin (ADR-0455): read, checked and bounded
//! here, then run by Open Record on the graphics card. The plugin never
//! touches the card or the picture.
//!
//! A plugin gives WGSL with one function, `fn effect(uv: vec2f) -> vec4f`,
//! and reads the picture through the functions of [`PRELUDE`]. It declares
//! no binding and no entry point of its own.

use naga::{
    AddressSpace, Block, Expression, Function, GlobalVariable, Handle, Literal, Module, Range,
    Scalar, Span, Statement, Type, TypeInner,
};

use crate::GpuError;

/// The longest source of an effect.
pub const MAX_SOURCE_BYTES: usize = 64 * 1024;
/// The most numbers the parameters of an effect hold.
pub const MAX_PARAM_VECTORS: usize = 16;
/// The most actions of an effect.
pub const MAX_ACTION_VECTORS: usize = 8;
/// Turns of loops and calls of functions one pixel may take in one pass.
/// Past it, loops end and functions give zero.
pub const MAX_STEPS: u32 = 1024;

/// What an effect may call, before its own source.
///
/// The transparent margin an effect asks for is not in a texture: what reads
/// the source counts it (`or_load`), so it takes no memory and no pass.
pub const PRELUDE: &str = "\
struct OrFrame {
  size: vec2f, time: f32, pass_index: u32,
  edge: vec2f, image_size: vec2f, margins: vec2i,
  params: array<vec4f, 16>, actions: array<vec4f, 8>,
}
@group(0) @binding(0) var or_picture: texture_2d<f32>;
@group(0) @binding(1) var or_original: texture_2d<f32>;
@group(0) @binding(2) var<uniform> or_frame: OrFrame;
@group(0) @binding(3) var or_before: texture_2d<f32>;
@group(0) @binding(4) var or_image: texture_2d<f32>;
fn size() -> vec2f { return or_frame.size; }
fn time() -> f32 { return or_frame.time; }
fn pass_index() -> u32 { return or_frame.pass_index; }
fn edge() -> vec2f { return or_frame.edge; }
fn image_size() -> vec2f { return or_frame.image_size; }
fn or_size(source: texture_2d<f32>, margin: i32) -> vec2f {
  return vec2f(vec2i(textureDimensions(source)) + vec2i(2 * margin));
}
fn picture_size() -> vec2f { return or_size(or_picture, or_frame.margins.x); }
fn original_size() -> vec2f { return or_size(or_original, or_frame.margins.y); }
fn param(index: u32) -> vec4f { return or_frame.params[min(index, 15u)]; }
fn action(index: u32) -> vec4f { return or_frame.actions[min(index, 7u)]; }
fn or_load(source: texture_2d<f32>, at: vec2i, margin: i32) -> vec4f {
  let last = vec2i(textureDimensions(source)) - vec2i(1);
  let inside = at - vec2i(margin);
  if (margin > 0 && (any(inside < vec2i(0)) || any(inside > last))) { return vec4f(0.0); }
  let c = textureLoad(source, clamp(inside, vec2i(0), last), 0);
  return vec4f(c.rgb * c.a, c.a);
}
fn or_smooth(source: texture_2d<f32>, uv: vec2f, margin: i32) -> vec4f {
  let p = uv * vec2f(vec2i(textureDimensions(source)) + vec2i(2 * margin)) - vec2f(0.5);
  let i = vec2i(floor(p));
  let f = fract(p);
  return mix(mix(or_load(source, i, margin), or_load(source, i + vec2i(1, 0), margin), f.x),
             mix(or_load(source, i + vec2i(0, 1), margin),
                 or_load(source, i + vec2i(1, 1), margin), f.x), f.y);
}
fn picture(uv: vec2f) -> vec4f { return or_smooth(or_picture, uv, or_frame.margins.x); }
fn original(uv: vec2f) -> vec4f { return or_smooth(or_original, uv, or_frame.margins.y); }
fn before(uv: vec2f) -> vec4f { return or_smooth(or_before, uv, 0); }
fn image(uv: vec2f) -> vec4f { return or_smooth(or_image, uv, 0); }
fn pixel(at: vec2i) -> vec4f { return or_load(or_picture, at, or_frame.margins.x); }
fn original_pixel(at: vec2i) -> vec4f { return or_load(or_original, at, or_frame.margins.y); }
fn before_pixel(at: vec2i) -> vec4f { return or_load(or_before, at, 0); }
";

/// The bindings of [`PRELUDE`].
const BINDINGS: usize = 5;

/// The entry point, after the plugin's source. Colors are multiplied by
/// their alpha inside an effect and are not in textures.
const EPILOGUE: &str = "
@fragment fn or_main(@builtin(position) at: vec4f) -> @location(0) vec4f {
  let c = clamp(effect(at.xy / or_frame.size), vec4f(0.0), vec4f(1.0));
  return vec4f(select(vec3f(0.0), min(c.rgb / max(c.a, 0.00001), vec3f(1.0)), c.a > 0.0), c.a);
}
";

/// Constants of a pass of an effect: `OrFrame` of [`PRELUDE`].
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EffectParams {
    /// Width and height of the picture made, in pixels.
    pub size: [f32; 2],
    /// Seconds since the effect was put on the source.
    pub time: f32,
    /// Which pass this is, from 0.
    pub pass_index: u32,
    /// The margin added on each side of the source, in parts of the picture
    /// made.
    pub edge: [f32; 2],
    /// Width and height of the user's picture; 0, 0 without one.
    pub image_size: [f32; 2],
    /// Transparent pixels to read around what the pass is given, and around
    /// the original.
    pub margins: [i32; 2],
    /// Padding to 16 bytes.
    pub unused: [u32; 2],
    /// What the user set, in the plugin's order.
    pub params: [[f32; 4]; MAX_PARAM_VECTORS],
    /// The state of each action.
    pub actions: [[f32; 4]; MAX_ACTION_VECTORS],
}

const _: () = assert!(std::mem::size_of::<EffectParams>() == 432);

/// A checked and bounded effect.
#[derive(Debug, Clone)]
pub struct EffectShader {
    module: Module,
    info: naga::valid::ModuleInfo,
}

impl EffectShader {
    /// Read and check the source of a plugin's effect.
    ///
    /// # Errors
    ///
    /// [`GpuError::Invalid`] with the line of the plugin's own source.
    pub fn new(source: &str) -> Result<Self, GpuError> {
        if source.len() > MAX_SOURCE_BYTES {
            return Err(invalid(format!(
                "the shader is {} bytes long, {MAX_SOURCE_BYTES} at most",
                source.len()
            )));
        }
        let whole = format!("{PRELUDE}{source}{EPILOGUE}");
        let before = PRELUDE.lines().count();
        let mut module = naga::front::wgsl::parse_str(&whole)
            .map_err(|error| invalid(told(error.location(&whole), before, error.message())))?;
        only_what_is_offered(&module)?;
        if let Some(span) = discarded(&module) {
            // The pixel would show what the texture held before.
            let why = "an effect gives a color for every pixel: return vec4f(0.0), not `discard`";
            return Err(invalid(told(Some(span.location(&whole)), before, why)));
        }
        bound(&mut module);
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .map_err(|error| {
            // The outer error only names the function.
            let mut why = error.as_inner().to_string();
            let mut cause = std::error::Error::source(error.as_inner());
            while let Some(deeper) = cause {
                why = deeper.to_string();
                cause = deeper.source();
            }
            // The narrowest place it names: the others are what holds it.
            let place = error
                .spans()
                .filter(|(span, _)| span.is_defined())
                .min_by_key(|(span, _)| span.to_range().map_or(usize::MAX, |range| range.len()))
                .map(|(span, _)| span.location(&whole));
            invalid(told(place, before, &why))
        })?;
        Ok(Self { module, info })
    }

    /// The effect in HLSL of shader model 5, entry point `or_main`.
    ///
    /// # Errors
    ///
    /// [`GpuError::Invalid`] when it has no such form.
    #[cfg(windows)]
    pub fn hlsl(&self) -> Result<String, GpuError> {
        use naga::back::hlsl;
        let mut options = hlsl::Options {
            shader_model: hlsl::ShaderModel::V5_0,
            fake_missing_bindings: false,
            ..hlsl::Options::default()
        };
        for (binding, register) in [(0, 0), (1, 1), (2, 0), (3, 2), (4, 3)] {
            options.binding_map.insert(
                naga::ResourceBinding { group: 0, binding },
                hlsl::BindTarget {
                    register,
                    ..hlsl::BindTarget::default()
                },
            );
        }
        let entry = hlsl::PipelineOptions {
            entry_point: Some((naga::ShaderStage::Fragment, "or_main".to_owned())),
            multisampled: false,
        };
        let mut text = String::new();
        hlsl::Writer::new(&mut text, &options, &entry)
            .write(&self.module, &self.info, None)
            .map_err(|error| invalid(error.to_string()))?;
        Ok(text)
    }

    /// The effect in WGSL again, bounded, entry point `or_main`: what runs
    /// on Vulkan and Metal, never the plugin's own text.
    ///
    /// # Errors
    ///
    /// [`GpuError::Invalid`] when it has no such form.
    #[cfg(any(test, not(windows)))]
    pub fn wgsl(&self) -> Result<String, GpuError> {
        use naga::back::wgsl;
        wgsl::write_string(&self.module, &self.info, wgsl::WriterFlags::empty())
            .map_err(|error| invalid(error.to_string()))
    }
}

/// `why`, with the line of the plugin's own source when it is in it.
fn told(at: Option<naga::SourceLocation>, before: usize, why: &str) -> String {
    let line = at.map_or(0, |at| (at.line_number as usize).saturating_sub(before));
    if line == 0 {
        why.to_owned()
    } else {
        format!("line {line}: {why}")
    }
}

fn invalid(message: String) -> GpuError {
    GpuError::Invalid(message)
}

/// No binding, workgroup memory or entry point but those of this file.
fn only_what_is_offered(module: &Module) -> Result<(), GpuError> {
    if module.entry_points.len() != 1 {
        return Err(invalid("an effect has no entry point of its own".into()));
    }
    if !module.overrides.is_empty() {
        return Err(invalid("an effect has no `override`".into()));
    }
    let ours = module
        .global_variables
        .iter()
        .filter(|(_, v)| !matches!(v.space, AddressSpace::Private))
        .count();
    if ours != BINDINGS {
        return Err(invalid(
            "an effect declares no texture, sampler or buffer: `picture(uv)` reads the picture"
                .into(),
        ));
    }
    Ok(())
}

/// Where `module` gives a pixel up with `discard`, if it does.
fn discarded(module: &Module) -> Option<Span> {
    let functions = module.functions.iter().map(|(_, function)| function);
    let entries = module.entry_points.iter().map(|entry| &entry.function);
    functions
        .chain(entries)
        .find_map(|function| kill_in(&function.body))
}

fn kill_in(block: &Block) -> Option<Span> {
    block
        .span_iter()
        .find_map(|(statement, span)| match statement {
            Statement::Kill => Some(*span),
            Statement::Block(inner) => kill_in(inner),
            Statement::If { accept, reject, .. } => kill_in(accept).or_else(|| kill_in(reject)),
            Statement::Switch { cases, .. } => cases.iter().find_map(|case| kill_in(&case.body)),
            Statement::Loop {
                body, continuing, ..
            } => kill_in(body).or_else(|| kill_in(continuing)),
            _ => None,
        })
}

/// Count the turns of every loop and the calls of every function of
/// `module`, and end them past [`MAX_STEPS`], so that no effect holds the
/// card.
fn bound(module: &mut Module) {
    let number = module.types.insert(
        Type {
            name: None,
            inner: TypeInner::Scalar(Scalar::U32),
        },
        Span::UNDEFINED,
    );
    let zero = module
        .global_expressions
        .append(Expression::Literal(Literal::U32(0)), Span::UNDEFINED);
    let steps = module.global_variables.append(
        GlobalVariable {
            name: Some("or_steps".into()),
            space: AddressSpace::Private,
            binding: None,
            ty: number,
            init: Some(zero),
            memory_decorations: naga::MemoryDecorations::empty(),
        },
        Span::UNDEFINED,
    );
    for (_, function) in module.functions.iter_mut() {
        let mut body = std::mem::take(&mut function.body);
        bound_loops(&mut body, function, steps);
        let give = function.result.as_ref().map(|r| r.ty);
        let value = give.map(|ty| {
            function
                .expressions
                .append(Expression::ZeroValue(ty), Span::UNDEFINED)
        });
        let mut whole = counted(function, steps, Statement::Return { value });
        whole.append(&mut body);
        function.body = whole;
    }
    for entry in &mut module.entry_points {
        let mut body = std::mem::take(&mut entry.function.body);
        bound_loops(&mut body, &mut entry.function, steps);
        entry.function.body = body;
    }
}

fn bound_loops(block: &mut Block, function: &mut Function, steps: Handle<GlobalVariable>) {
    for statement in block.iter_mut() {
        match statement {
            Statement::Block(inner) => bound_loops(inner, function, steps),
            Statement::If { accept, reject, .. } => {
                bound_loops(accept, function, steps);
                bound_loops(reject, function, steps);
            }
            Statement::Switch { cases, .. } => {
                for case in cases {
                    bound_loops(&mut case.body, function, steps);
                }
            }
            Statement::Loop {
                body, continuing, ..
            } => {
                bound_loops(body, function, steps);
                bound_loops(continuing, function, steps);
                let mut whole = counted(function, steps, Statement::Break);
                whole.append(body);
                *body = whole;
            }
            _ => {}
        }
    }
}

/// `steps += 1; if steps > MAX_STEPS { leave }`
fn counted(function: &mut Function, steps: Handle<GlobalVariable>, leave: Statement) -> Block {
    let none = Span::UNDEFINED;
    let all = &mut function.expressions;
    let pointer = all.append(Expression::GlobalVariable(steps), none);
    let one = all.append(Expression::Literal(Literal::U32(1)), none);
    let most = all.append(Expression::Literal(Literal::U32(MAX_STEPS)), none);
    let now = all.append(Expression::Load { pointer }, none);
    let next = all.append(
        Expression::Binary {
            op: naga::BinaryOperator::Add,
            left: now,
            right: one,
        },
        none,
    );
    let past = all.append(
        Expression::Binary {
            op: naga::BinaryOperator::Greater,
            left: next,
            right: most,
        },
        none,
    );
    Block::from_vec(vec![
        Statement::Emit(Range::new_from_bounds(now, past)),
        Statement::Store {
            pointer,
            value: next,
        },
        Statement::If {
            condition: past,
            accept: Block::from_vec(vec![leave]),
            reject: Block::new(),
        },
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_names_the_line_of_the_plugin() {
        let error = EffectShader::new("fn effect(uv: vec2f) -> vec4f {\n  return nothing;\n}")
            .unwrap_err()
            .to_string();
        assert!(error.contains("line 2"), "{error}");
        assert!(error.contains("nothing"), "{error}");
    }

    #[test]
    fn an_effect_reaches_nothing_but_the_picture() {
        EffectShader::new("fn effect(uv: vec2f) -> vec4f { return picture(uv); }").unwrap();
        for source in [
            "@group(0) @binding(9) var<storage, read_write> all: array<u32>;\n\
             fn effect(uv: vec2f) -> vec4f { return picture(uv); }",
            "@group(1) @binding(0) var other: texture_2d<f32>;\n\
             fn effect(uv: vec2f) -> vec4f { return picture(uv); }",
            "@compute @workgroup_size(1) fn more() {}\n\
             fn effect(uv: vec2f) -> vec4f { return picture(uv); }",
            "fn other() {}",
        ] {
            assert!(EffectShader::new(source).is_err(), "{source}");
        }
        assert!(EffectShader::new(&" ".repeat(MAX_SOURCE_BYTES + 1)).is_err());
    }

    #[test]
    fn an_effect_gives_every_pixel_a_color() {
        for inside in [
            "discard;",
            "if (uv.x > 0.5) { discard; }",
            "loop { if (uv.x > 0.5) { break; } else { discard; } }",
            "switch (i32(uv.x)) { case 1: { discard; } default: {} }",
        ] {
            let helper = format!("fn away(uv: vec2f) {{\n  {inside}\n}}\n");
            let source = format!(
                "{helper}fn effect(uv: vec2f) -> vec4f {{ away(uv); return picture(uv); }}"
            );
            let error = EffectShader::new(&source).unwrap_err().to_string();
            assert!(
                error.contains("line 2") && error.contains("discard"),
                "{error}"
            );
        }
    }

    #[test]
    fn a_wrong_type_is_told_with_its_line() {
        let error = EffectShader::new(
            "fn effect(uv: vec2f) -> vec4f {\n  var a = 1.0;\n  a = vec2f(1.0);\n  return picture(uv);\n}",
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("line 3"), "{error}");
    }

    #[test]
    fn what_vulkan_and_metal_run_is_the_bounded_effect() {
        let endless = "fn effect(uv: vec2f) -> vec4f {
            var sum = before(uv) + image(uv) * action(1u).x + before_pixel(vec2i(1));
            while (sum.x >= 0.0) { sum += pixel(vec2i(0)) + vec4f(edge(), image_size()); }
            return sum;
        }";
        let text = EffectShader::new(endless).unwrap().wgsl().unwrap();
        assert!(text.contains("or_steps") && text.contains(&format!("{MAX_STEPS}u")));
        let module = naga::front::wgsl::parse_str(&text).expect("it reads back");
        assert!(module
            .entry_points
            .iter()
            .any(|entry| entry.name == "or_main"));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .expect("and is valid");
    }
}
