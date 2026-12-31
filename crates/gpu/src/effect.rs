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
/// Turns of loops and calls of functions one pixel may take in one pass.
/// Past it, loops end and functions give zero.
pub const MAX_STEPS: u32 = 1024;

/// What an effect may call, before its own source.
pub const PRELUDE: &str = "\
struct OrFrame { size: vec2f, time: f32, pass_index: u32, params: array<vec4f, 16> }
@group(0) @binding(0) var or_picture: texture_2d<f32>;
@group(0) @binding(1) var or_original: texture_2d<f32>;
@group(0) @binding(2) var<uniform> or_frame: OrFrame;
fn size() -> vec2f { return or_frame.size; }
fn time() -> f32 { return or_frame.time; }
fn pass_index() -> u32 { return or_frame.pass_index; }
fn param(index: u32) -> vec4f { return or_frame.params[min(index, 15u)]; }
fn or_load(source: texture_2d<f32>, at: vec2i) -> vec4f {
  let last = vec2i(textureDimensions(source)) - vec2i(1);
  let c = textureLoad(source, clamp(at, vec2i(0), last), 0);
  return vec4f(c.rgb * c.a, c.a);
}
fn or_smooth(source: texture_2d<f32>, uv: vec2f) -> vec4f {
  let p = uv * vec2f(textureDimensions(source)) - vec2f(0.5);
  let i = vec2i(floor(p));
  let f = fract(p);
  return mix(mix(or_load(source, i), or_load(source, i + vec2i(1, 0)), f.x),
             mix(or_load(source, i + vec2i(0, 1)), or_load(source, i + vec2i(1, 1)), f.x), f.y);
}
fn picture(uv: vec2f) -> vec4f { return or_smooth(or_picture, uv); }
fn original(uv: vec2f) -> vec4f { return or_smooth(or_original, uv); }
fn pixel(at: vec2i) -> vec4f { return or_load(or_picture, at); }
";

/// The entry point, after the plugin's source. Colors are multiplied by
/// their alpha inside an effect and are not in textures.
const EPILOGUE: &str = "
@fragment fn or_main(@builtin(position) at: vec4f) -> @location(0) vec4f {
  let c = clamp(effect(at.xy / or_frame.size), vec4f(0.0), vec4f(1.0));
  return vec4f(select(vec3f(0.0), min(c.rgb / max(c.a, 0.00001), vec3f(1.0)), c.a > 0.0), c.a);
}
";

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
        let mut module = naga::front::wgsl::parse_str(&whole).map_err(|error| {
            let line = error
                .location(&whole)
                .map_or(0, |at| (at.line_number as usize).saturating_sub(before));
            invalid(format!("line {line}: {}", error.message()))
        })?;
        only_what_is_offered(&module)?;
        bound(&mut module);
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .map_err(|error| invalid(error.into_inner().to_string()))?;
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
        for (binding, register) in [(0, 0), (1, 1), (2, 0)] {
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
    if ours != 3 {
        return Err(invalid(
            "an effect declares no texture, sampler or buffer: `picture(uv)` reads the picture"
                .into(),
        ));
    }
    Ok(())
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
}
