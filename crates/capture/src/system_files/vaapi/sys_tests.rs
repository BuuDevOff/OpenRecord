//! The structures and constants against the installed headers of libva.

use std::fmt::Write as _;
use std::process::Command;

use super::*;

/// Every expression in C and what it is here.
fn expressions() -> Vec<(String, i64)> {
    let size = |value: usize| i64::try_from(value).unwrap();
    let mut all = Vec::new();
    for (structure, fields) in layout() {
        for (field, value) in fields {
            // `offsetof` takes the C name; "" stands for the whole.
            let expression = match field.trim_start_matches("r#") {
                "" => format!("sizeof({structure})"),
                field => format!("offsetof({structure}, {field})"),
            };
            all.push((expression, size(value)));
        }
    }
    let constants = constants().into_iter();
    all.extend(constants.map(|(name, value)| (name.to_owned(), value)));
    all
}

/// What a C program that prints `expressions` says, or `None` without a
/// compiler or without the headers.
fn from_the_headers(expressions: &[(String, i64)]) -> Option<Vec<i64>> {
    let mut program = String::from(
        "#include <stddef.h>\n#include <stdio.h>\n#include <va/va.h>\n#include <va/va_drm.h>\n\
         #include <va/va_dec_hevc.h>\nint main(void) {\n",
    );
    for (expression, _) in expressions {
        let _ = writeln!(program, "printf(\"%lld\\n\", (long long)({expression}));");
    }
    program.push_str("return 0; }\n");
    let name = format!("openrecord-va-decode-abi-{}", std::process::id());
    let folder = std::env::temp_dir().join(name);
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
fn every_size_offset_and_constant_is_that_of_the_headers() {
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
