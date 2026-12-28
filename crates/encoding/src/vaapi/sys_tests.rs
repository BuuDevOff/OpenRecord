//! The structures and constants against the installed headers of libva.

use std::fmt::Write as _;
use std::process::Command;

use super::super::mapping::{RATE_CBR, RATE_CQP, RATE_ICQ, RATE_VBR};
use super::*;

/// Enumerations and macros, by name.
macro_rules! named {
    ($($name:ident,)*) => { [$((stringify!($name), i64::from($name)),)*] };
}

fn constants() -> Vec<(&'static str, i64)> {
    named![
        VA_INVALID_ID,
        VA_ATTRIB_NOT_SUPPORTED,
        VAProfileH264Main,
        VAProfileH264High,
        VAProfileH264ConstrainedBaseline,
        VAProfileHEVCMain,
        VAEntrypointEncSlice,
        VAEntrypointEncSliceLP,
        VAConfigAttribRTFormat,
        VAConfigAttribRateControl,
        VAConfigAttribEncPackedHeaders,
        VAConfigAttribEncMaxRefFrames,
        VAConfigAttribMaxPictureWidth,
        VAConfigAttribMaxPictureHeight,
        VAConfigAttribEncQualityRange,
        VAConfigAttribPredictionDirection,
        VAConfigAttribEncHEVCFeatures,
        VAConfigAttribEncHEVCBlockSizes,
        VA_RT_FORMAT_YUV420,
        VA_PREDICTION_DIRECTION_BI_NOT_EMPTY,
        VA_ENC_PACKED_HEADER_SEQUENCE,
        VA_ENC_PACKED_HEADER_PICTURE,
        VA_ENC_PACKED_HEADER_SLICE,
        VA_PROGRESSIVE,
        VA_FOURCC_NV12,
        VASurfaceAttribPixelFormat,
        VA_SURFACE_ATTRIB_SETTABLE,
        VAGenericValueTypeInteger,
        VASurfaceReady,
        VAEncCodedBufferType,
        VAEncSequenceParameterBufferType,
        VAEncPictureParameterBufferType,
        VAEncSliceParameterBufferType,
        VAEncPackedHeaderParameterBufferType,
        VAEncPackedHeaderDataBufferType,
        VAEncMiscParameterBufferType,
        VAEncPackedHeaderSequence,
        VAEncPackedHeaderPicture,
        VAEncPackedHeaderSlice,
        VAEncMiscParameterTypeFrameRate,
        VAEncMiscParameterTypeRateControl,
        VAEncMiscParameterTypeHRD,
        VAEncMiscParameterTypeQualityLevel,
        VA_CODED_BUF_STATUS_SLICE_OVERFLOW_MASK,
        VA_CODED_BUF_STATUS_BAD_BITSTREAM,
        VA_PICTURE_H264_INVALID,
        VA_PICTURE_H264_SHORT_TERM_REFERENCE,
        VA_PICTURE_HEVC_INVALID,
        VA_PICTURE_HEVC_RPS_ST_CURR_BEFORE,
    ]
    .into_iter()
    .chain([
        ("VA_RC_CBR", RATE_CBR.into()),
        ("VA_RC_VBR", RATE_VBR.into()),
        ("VA_RC_CQP", RATE_CQP.into()),
        ("VA_RC_ICQ", RATE_ICQ.into()),
    ])
    .collect()
}

/// Every expression in C and what it is here.
fn expressions() -> Vec<(String, i64)> {
    let size = |value: usize| i64::try_from(value).unwrap();
    let mut all = vec![
        (
            "sizeof(VAGenericValue)".into(),
            size(size_of::<VAGenericValue>()),
        ),
        (
            "offsetof(VAGenericValue, value)".into(),
            size(std::mem::offset_of!(VAGenericValue, value)),
        ),
    ];
    for (structure, fields) in layout() {
        for (field, value) in fields {
            let field = field.trim_start_matches("r#");
            let expression = if field.is_empty() {
                format!("sizeof({structure})")
            } else {
                format!("offsetof({structure}, {field})")
            };
            all.push((expression, size(value)));
        }
    }
    all.extend(
        constants()
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value)),
    );
    all.extend(BITS.iter().map(|(structure, union, field, value)| {
        let expression = format!(
            "({{ {structure} s; memset(&s, 0, sizeof s); s.{union}.bits.{field} = 1; \
             s.{union}.value; }})"
        );
        (expression, i64::from(*value))
    }));
    all
}

/// What a C program that prints `expressions` says, or `None` without a
/// compiler or without the headers.
fn from_the_headers(expressions: &[(String, i64)]) -> Option<Vec<i64>> {
    let mut program = String::from(
        "#include <stddef.h>\n#include <stdio.h>\n#include <string.h>\n#include <va/va.h>\n\
         #include <va/va_drm.h>\nint main(void) {\n",
    );
    for (expression, _) in expressions {
        let _ = writeln!(program, "printf(\"%lld\\n\", (long long)({expression}));");
    }
    program.push_str("return 0; }\n");

    let folder = std::env::temp_dir().join(format!("openrecord-va-abi-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let source = folder.join("abi.c");
    std::fs::write(&source, program).unwrap();
    let compiled = Command::new("cc")
        .arg(&source)
        .arg("-o")
        .arg(folder.join("abi"))
        .output();
    let printed = match compiled {
        Ok(output) if output.status.success() => {
            let run = Command::new(folder.join("abi")).output().unwrap();
            Some(String::from_utf8(run.stdout).unwrap())
        }
        Ok(output) if !String::from_utf8_lossy(&output.stderr).contains("va/va.h: No such") => {
            panic!("cc: {}", String::from_utf8_lossy(&output.stderr));
        }
        _ => None,
    };
    let _ = std::fs::remove_dir_all(&folder);
    Some(printed?.lines().map(|line| line.parse().unwrap()).collect())
}

#[test]
fn every_size_offset_bit_and_constant_is_that_of_the_headers() {
    let expressions = expressions();
    let Some(values) = from_the_headers(&expressions) else {
        println!("SKIPPED: no C compiler, or no headers of libva (libva-dev)");
        return;
    };
    assert_eq!(values.len(), expressions.len());
    for ((expression, ours), theirs) in expressions.iter().zip(values) {
        assert_eq!(*ours, theirs, "{expression}");
    }
    println!("{} values checked against the headers", expressions.len());
}
