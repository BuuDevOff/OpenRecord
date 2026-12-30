//! The JavaScript of a script plugin: TypeScript without its types, and
//! what a file imports, written as Open Record finds it.

use std::ops::Range;
use std::path::Path;

use oxc_allocator::Allocator;
use oxc_codegen::Codegen;
use oxc_diagnostics::Diagnostics;
use oxc_parser::{ParseOptions, Parser};
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;
use oxc_transformer::{TransformOptions, Transformer};

use crate::Failure;

/// The module Open Record gives every script.
const HOST_MODULE: &str = "openrecord";

/// A file of JavaScript and the files it imports.
pub struct Module {
    code: String,
    /// What it imports, as written, and where, quotes included.
    imports: Vec<(String, Range<usize>)>,
}

/// The first of `errors`, with its place in `source`, a file shown as `file`.
fn mistake(errors: &Diagnostics, source: &str, file: &str) -> Option<Failure> {
    let error = errors.errors().next()?;
    let place = error
        .labels
        .first()
        .and_then(|label| source.get(..label.offset() as usize))
        .map(|before| {
            let line = before.matches('\n').count() + 1;
            let start = before.rfind('\n').map_or(0, |at| at + 1);
            format!(":{line}:{}", before[start..].chars().count() + 1)
        });
    let place = place.unwrap_or_default();
    Some(format!("{file}{place}: {}", error.message))
}

/// `source`, the TypeScript file shown as `file`, as JavaScript. Its types
/// are taken out, not checked.
fn without_types(source: &str, file: &str) -> Result<String, Failure> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::ts()).parse();
    let wrong = |errors: &Diagnostics| mistake(errors, source, file).map_or(Ok(()), Err);
    wrong(&parsed.diagnostics)?;
    let mut program = parsed.program;
    let read = SemanticBuilder::new()
        .with_check_syntax_error(true)
        .with_enum_eval(true)
        .build(&program);
    wrong(&read.diagnostics)?;
    let scoping = read.semantic.into_scoping();
    let options = TransformOptions::default();
    let done = Transformer::new(&allocator, Path::new(file), &options)
        .build_with_scoping(scoping, &mut program);
    wrong(&done.diagnostics)?;
    Ok(Codegen::new().build(&program).code)
}

impl Module {
    /// Read `source`, the file shown as `file`.
    pub fn read(source: &str, file: &str) -> Result<Self, Failure> {
        let typescript = Path::new(file).extension().is_some_and(|end| end == "ts");
        let code = if typescript {
            without_types(source, file)?
        } else {
            source.to_owned()
        };
        let imports = imports(&code, file)?;
        Ok(Self { code, imports })
    }

    /// Its code, where each import of a file is what `find` says of it. The
    /// module `openrecord` stays.
    pub fn linked(
        &self,
        mut find: impl FnMut(&str) -> Result<String, Failure>,
    ) -> Result<String, Failure> {
        let mut linked = String::with_capacity(self.code.len());
        let mut done = 0;
        for (import, place) in &self.imports {
            if import == HOST_MODULE {
                continue;
            }
            let found = serde_json::Value::from(find(import)?).to_string();
            linked.push_str(&self.code[done..place.start]);
            linked.push_str(&found);
            done = place.end;
        }
        linked.push_str(&self.code[done..]);
        Ok(linked)
    }
}

/// What `code` imports, in order.
fn imports(code: &str, file: &str) -> Result<Vec<(String, Range<usize>)>, Failure> {
    let allocator = Allocator::default();
    let options = ParseOptions {
        build_module_record: true,
        ..ParseOptions::default()
    };
    let parsed = Parser::new(&allocator, code, SourceType::mjs())
        .with_options(options)
        .parse();
    if let Some(wrong) = mistake(&parsed.diagnostics, code, file) {
        return Err(wrong);
    }
    let mut found: Vec<(String, Range<usize>)> = Vec::new();
    let Some(record) = &parsed.module_record else {
        return Ok(found);
    };
    for (name, requests) in &record.requested_modules {
        for request in requests {
            let place = request.span.start as usize..request.span.end as usize;
            found.push((name.to_string(), place));
        }
    }
    for import in &record.dynamic_imports {
        let place = import.module_request.start as usize..import.module_request.end as usize;
        let written = &code[place.clone()];
        let name = ['"', '\'']
            .iter()
            .find_map(|&quote| written.strip_prefix(quote)?.strip_suffix(quote))
            .filter(|name| !name.contains(['"', '\'', '\\']))
            .ok_or_else(|| {
                format!("{file}: `import({written})` must name its file between quotes.")
            })?;
        found.push((name.to_owned(), place));
    }
    found.sort_by_key(|(_, place)| place.start);
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linked(source: &str, file: &str) -> Result<String, Failure> {
        Module::read(source, file)?.linked(|import| Ok(format!("<{import}>")))
    }

    #[test]
    fn typescript_loses_its_types_and_the_imports_of_types() {
        let source = r#"
import { definePlugin, type Host } from "openrecord";
import { Shape } from "./types";
import { add } from "./add.ts";
export * from './more';
enum Side { Left, Right = 5 }
class Box { constructor(private wide: number) {} }
const shape: Shape = { a: 1 };
export default definePlugin({ draw(host: Host) { return `${add(1, 2)!}${Side.Right}${shape as any}`; } });
"#;
        let code = linked(source, "main.ts").unwrap();
        for gone in ["type Host", "Shape", ": number", "as any", "private"] {
            assert!(!code.contains(gone), "{gone} in {code}");
        }
        for kept in [
            r#"import { definePlugin } from "openrecord""#,
            r#"from "<./add.ts>""#,
            r#"export * from "<./more>""#,
            "this.wide = wide",
        ] {
            assert!(code.contains(kept), "{kept} in {code}");
        }
    }

    #[test]
    fn javascript_changes_only_in_what_it_imports() {
        let source = "// é kept   \nimport a from './a'; let b = await import(\"./b.js\")\n";
        assert_eq!(
            linked(source, "main.js").unwrap(),
            "// é kept   \nimport a from \"<./a>\"; let b = await import(\"<./b.js>\")\n"
        );
    }

    #[test]
    fn a_mistake_is_said_with_its_place() {
        for (file, source, place) in [
            ("main.ts", "let a: number = 1;\nlet b: = 2;\n", "main.ts:2:"),
            ("lib/a.js", "let a = 1;\n\nlet a: number;\n", "lib/a.js:3:"),
            ("main.ts", "let a = 1;\nlet a = 2;\n", "main.ts:"),
        ] {
            let wrong = linked(source, file).unwrap_err();
            assert!(wrong.starts_with(place), "{wrong}");
        }
        let wrong = linked("import(name)", "main.js").unwrap_err();
        assert!(wrong.contains("between quotes"), "{wrong}");
    }
}
