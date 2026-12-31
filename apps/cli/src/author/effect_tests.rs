//! An effect is refused with the file and the line of what is wrong.

use std::fs;
use std::path::PathBuf;

use super::*;

const PLAIN: &str = "fn effect(uv: vec2f) -> vec4f {\n  return picture(uv);\n}\n";

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str, description: &str, shader: &str) -> Self {
        let path = std::env::temp_dir().join(format!("or-effect-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join(ENTRY), description).unwrap();
        fs::write(path.join("a.wgsl"), shader).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn why(name: &str, description: &str, shader: &str) -> String {
    files(&Folder::new(name, description, shader).0).unwrap_err()
}

#[test]
fn only_the_description_and_its_shaders_are_packed() {
    let twice = r#"{"passes": [{"shader": "a.wgsl", "shrink": 2}, {"shader": "a.wgsl"}]}"#;
    let folder = Folder::new("files", twice, PLAIN);
    fs::write(folder.0.join("notes.txt"), "mine").unwrap();
    let files = files(&folder.0).unwrap();
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, [ENTRY, "a.wgsl"]);
}

#[test]
fn a_shader_that_is_wrong_is_said_with_its_line() {
    let one = r#"{"passes": [{"shader": "a.wgsl"}]}"#;
    let said = why(
        "wgsl",
        one,
        "// Mine.\nfn effect(uv: vec2f) -> vec4f {\n  return nope(uv);\n}",
    );
    assert!(
        said.starts_with("a.wgsl:3: ") && said.contains("nope"),
        "{said}"
    );
    let said = why("reach", one, "@group(0) @binding(9) var other: texture_2d<f32>;\nfn effect(uv: vec2f) -> vec4f { return picture(uv); }");
    assert!(said.starts_with("a.wgsl"), "{said}");
}

#[test]
fn a_description_that_is_wrong_is_said_with_its_line() {
    let with = |settings: &str| {
        format!("{{\n  \"passes\": [{{\"shader\": \"a.wgsl\"}}],\n  \"settings\": [\n{settings}\n  ]\n}}")
    };
    let number = |key: &str, max: u8| {
        format!(
            "    {{\"key\": \"{key}\", \"label\": {{\"en\": \"One\"}},\n     \"control\": {{\"type\": \"number\", \"min\": 0, \"max\": {max}, \"step\": 1, \"default\": 0}}}}"
        )
    };
    assert!(files(&Folder::new("good", &with(&number("a", 9)), PLAIN).0).is_ok());
    let said = why(
        "range",
        &with(&format!("{},\n{}", number("a", 9), number("b", 0))),
        PLAIN,
    );
    assert!(
        said.starts_with("effect.json:6: ") && said.contains("`b`"),
        "{said}"
    );
    let said = why("json", "{\n  \"passes\": [,]\n}", PLAIN);
    assert!(said.starts_with("effect.json:2: "), "{said}");
    let said = why("field", "{\n  \"passes\": [],\n  \"colour\": 1\n}", PLAIN);
    assert!(
        said.starts_with("effect.json:3: ") && said.contains("colour"),
        "{said}"
    );
    let said = why("gone", r#"{"passes": [{"shader": "b.wgsl"}]}"#, PLAIN);
    assert!(said.starts_with("b.wgsl could not be read"), "{said}");
    let said = why("away", r#"{"passes": [{"shader": "../a.wgsl"}]}"#, PLAIN);
    assert!(said.contains("is not in the plugin"), "{said}");
}

const GUIDE: &str = include_str!("../../../../docs/guide/plugin-sdk.md");

/// The blocks of the guide in `language`.
fn blocks(language: &str) -> Vec<&'static str> {
    let start = format!("```{language}\n");
    let blocks = GUIDE.split(&start).skip(1);
    blocks.map(|b| b.split("```").next().unwrap()).collect()
}

#[test]
fn the_effects_of_the_guide_are_taken() {
    let shaders = blocks("wgsl");
    assert!(shaders.len() >= 4);
    for (number, shader) in shaders.iter().enumerate() {
        check(&format!("example {number}"), shader).unwrap();
    }
    let all = blocks("json");
    let description = all
        .iter()
        .find(|block| block.contains("\"passes\""))
        .unwrap();
    let folder = Folder::new("guide", description, PLAIN);
    for name in ["blur.wgsl", "glow.wgsl"] {
        fs::write(folder.0.join(name), shaders[0]).unwrap();
    }
    assert_eq!(files(&folder.0).unwrap().len(), 3);
}

#[test]
fn a_shader_may_call_everything_that_is_offered() {
    let all = "fn effect(uv: vec2f) -> vec4f {
  let sizes = size() + picture_size() + original_size() + image_size() + edge();
  let seen = picture(uv) + original(uv) + pixel(vec2i(1, 2)) + original_pixel(vec2i(3)) + image(uv) + before(uv) + before_pixel(vec2i(0));
  return seen + param(1u) + action(0u) + vec4f(sizes, time(), f32(pass_index()));
}";
    check("all", all).unwrap();
}
