//! HLSL compiled at run time with the system's `d3dcompiler_47.dll`.
//!
//! The compiler ships with Windows 8.1 and later. It is loaded on first
//! use with `LoadLibraryExW` restricted to System32, rather than imported
//! at load time, so a process that never composes on the GPU never loads
//! it, and a missing DLL is an error the caller can handle (the CPU path)
//! instead of a process that fails to start. Bytecode does not depend on
//! the device, so each shader is compiled once per process.

use std::ffi::{c_void, CStr};
use std::ptr;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::core::{Interface, HRESULT, PCSTR};
use windows::Win32::Graphics::Direct3D::Fxc::{
    D3DCOMPILE_ENABLE_STRICTNESS, D3DCOMPILE_IEEE_STRICTNESS, D3DCOMPILE_OPTIMIZATION_LEVEL3,
    D3DCOMPILE_WARNINGS_ARE_ERRORS,
};
use windows::Win32::Graphics::Direct3D::{ID3DBlob, D3D_SHADER_MACRO};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

use crate::GpuError;

/// `D3DCompile` as exported by `d3dcompiler_47.dll` (d3dcompiler.h).
type D3DCompileFn = unsafe extern "system" fn(
    source: *const c_void,
    source_size: usize,
    source_name: PCSTR,
    defines: *const D3D_SHADER_MACRO,
    include: *mut c_void,
    entry_point: PCSTR,
    target: PCSTR,
    flags1: u32,
    flags2: u32,
    code: *mut *mut c_void,
    errors: *mut *mut c_void,
) -> HRESULT;

/// Flags of every compile. IEEE strictness keeps the driver from fusing a
/// multiply and an add into one rounding, so the scene shader computes
/// what the CPU reference computes (`crates/compositor`, `cpu_scene`).
const FLAGS: u32 = D3DCOMPILE_ENABLE_STRICTNESS
    | D3DCOMPILE_IEEE_STRICTNESS
    | D3DCOMPILE_OPTIMIZATION_LEVEL3
    | D3DCOMPILE_WARNINGS_ARE_ERRORS;

const COMPILER_DLL: &str = "d3dcompiler_47.dll";

/// The compiler's entry point, loaded once per process.
fn compiler() -> Result<D3DCompileFn, GpuError> {
    static COMPILER: OnceLock<Result<D3DCompileFn, GpuError>> = OnceLock::new();
    COMPILER.get_or_init(load_compiler).clone()
}

fn load_compiler() -> Result<D3DCompileFn, GpuError> {
    let name: Vec<u16> = COMPILER_DLL.encode_utf16().chain([0]).collect();
    // SAFETY: `name` is a NUL-terminated UTF-16 string that outlives the
    // call; the search is restricted to System32. The module is never
    // freed, so the entry point below stays valid for the process.
    let module = unsafe {
        LoadLibraryExW(
            windows::core::PCWSTR(name.as_ptr()),
            None,
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    }
    .map_err(|error| {
        GpuError::Invalid(format!(
            "the HLSL compiler {COMPILER_DLL} could not be loaded from System32: {}",
            error.message()
        ))
    })?;
    // SAFETY: `module` is a loaded module and the name is a NUL-terminated
    // ANSI string.
    let entry = unsafe { GetProcAddress(module, windows::core::s!("D3DCompile")) }
        .ok_or_else(|| GpuError::Invalid(format!("{COMPILER_DLL} has no D3DCompile export")))?;
    // SAFETY: D3DCompile is exported by d3dcompiler_47.dll with exactly the
    // `D3DCompileFn` signature (d3dcompiler.h, stdcall/system ABI); casting
    // between function pointer types of the same size is how GetProcAddress
    // results are used.
    Ok(unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, D3DCompileFn>(entry) })
}

/// One shader to compile.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ShaderText<'a> {
    /// Name reported in compiler messages.
    pub name: &'static CStr,
    /// HLSL source.
    pub text: &'a str,
    /// Entry point.
    pub entry: &'static CStr,
    /// Target profile, such as `ps_5_0`.
    pub target: &'static CStr,
    /// `#define name value` pairs.
    pub defines: &'static [(&'static CStr, &'static CStr)],
}

/// A shader of this crate.
pub(crate) type ShaderSource = ShaderText<'static>;

/// Compile `source` to DXBC bytecode.
pub(crate) fn compile(source: &ShaderSource) -> Result<Vec<u8>, GpuError> {
    compile_with(source, FLAGS)
}

fn compile_with(source: &ShaderText<'_>, flags: u32) -> Result<Vec<u8>, GpuError> {
    let compile = compiler()?;
    let mut defines: Vec<D3D_SHADER_MACRO> = source
        .defines
        .iter()
        .map(|(name, value)| D3D_SHADER_MACRO {
            Name: PCSTR(name.as_ptr().cast()),
            Definition: PCSTR(value.as_ptr().cast()),
        })
        .collect();
    defines.push(D3D_SHADER_MACRO {
        Name: PCSTR::null(),
        Definition: PCSTR::null(),
    });
    let mut code: *mut c_void = ptr::null_mut();
    let mut errors: *mut c_void = ptr::null_mut();
    // SAFETY: the source pointer and length describe `source.text`; every
    // string is NUL-terminated and outlives the call; `defines` ends with
    // the NULL entry D3DCompile requires; no include handler is passed (the
    // sources have no #include); both out-parameters point to locals.
    let result = unsafe {
        compile(
            source.text.as_ptr().cast(),
            source.text.len(),
            PCSTR(source.name.as_ptr().cast()),
            defines.as_ptr(),
            ptr::null_mut(),
            PCSTR(source.entry.as_ptr().cast()),
            PCSTR(source.target.as_ptr().cast()),
            flags,
            0,
            &raw mut code,
            &raw mut errors,
        )
    };
    // SAFETY: D3DCompile returns owned ID3DBlob references (or null) in
    // both out-parameters; `from_raw` takes over each reference exactly
    // once.
    let (code, errors) = unsafe {
        (
            (!code.is_null()).then(|| ID3DBlob::from_raw(code)),
            (!errors.is_null()).then(|| ID3DBlob::from_raw(errors)),
        )
    };
    let messages = errors.as_ref().map_or_else(String::new, blob_text);
    match code {
        Some(code) if result.is_ok() => {
            if !messages.trim().is_empty() {
                tracing::debug!(shader = ?source.name, %messages, "HLSL compiler messages");
            }
            Ok(blob_bytes(&code).to_vec())
        }
        _ => Err(GpuError::Api {
            call: "D3DCompile",
            hresult: result.0,
            message: format!(
                "{} ({}): {}",
                source.name.to_string_lossy(),
                source.entry.to_string_lossy(),
                messages.trim()
            ),
        }),
    }
}

/// Compile text made at run time, a plugin's effect. Its warnings are not
/// errors: nobody here wrote it.
pub(crate) fn compile_text(
    text: &str,
    entry: &'static CStr,
    target: &'static CStr,
) -> Result<Vec<u8>, GpuError> {
    compile_with(
        &ShaderText {
            name: c"effect.hlsl",
            text,
            entry,
            target,
            defines: &[],
        },
        FLAGS & !D3DCOMPILE_WARNINGS_ARE_ERRORS,
    )
}

fn blob_bytes(blob: &ID3DBlob) -> &[u8] {
    // SAFETY: a blob owns `GetBufferSize` bytes at `GetBufferPointer` for as
    // long as it lives; the returned slice borrows the blob.
    unsafe {
        let data = blob.GetBufferPointer();
        if data.is_null() {
            return &[];
        }
        std::slice::from_raw_parts(data.cast::<u8>(), blob.GetBufferSize())
    }
}

fn blob_text(blob: &ID3DBlob) -> String {
    String::from_utf8_lossy(blob_bytes(blob))
        .trim_end_matches('\0')
        .to_owned()
}

/// Bytecode of a set of shaders and how long compiling them took.
#[derive(Debug)]
pub(crate) struct Compiled<const N: usize> {
    pub bytecode: [Vec<u8>; N],
    pub took: Duration,
}

/// Compile every shader of `sources`, failing on the first error.
pub(crate) fn compile_all<const N: usize>(
    sources: &[ShaderSource; N],
) -> Result<Compiled<N>, GpuError> {
    let started = Instant::now();
    let mut bytecode: [Vec<u8>; N] = std::array::from_fn(|_| Vec::new());
    for (slot, source) in bytecode.iter_mut().zip(sources) {
        *slot = compile(source)?;
    }
    Ok(Compiled {
        bytecode,
        took: started.elapsed(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_valid_shader_compiles_and_errors_carry_the_compiler_message() {
        let valid = ShaderSource {
            name: c"valid.hlsl",
            text: "float4 main(float4 p : SV_Position) : SV_Target { return VALUE; }",
            entry: c"main",
            target: c"ps_5_0",
            defines: &[(c"VALUE", c"float4(1, 0, 0, 1)")],
        };
        let bytecode = compile(&valid).expect("compiles");
        // DXBC containers start with the "DXBC" magic.
        assert_eq!(&bytecode[..4], b"DXBC");

        let broken = ShaderSource {
            text: "float4 main(float4 p : SV_Position) : SV_Target { return undefined_name; }",
            defines: &[],
            ..valid
        };
        let error = compile(&broken).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("undefined_name"), "{message}");
        assert!(message.contains("valid.hlsl"), "{message}");
    }
}
