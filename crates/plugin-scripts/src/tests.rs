//! What needs no process: the rest is tested through the plugin host, in
//! `apps/cli/tests`.

use crate::buffers;
use crate::event::Fault;
use crate::files::beside;
use crate::Asked;

mod guide;
mod offered;
mod outside;

#[test]
fn the_command_line_is_read_whole_or_not_at_all() {
    let read = |words: &[&str]| {
        let words: Vec<_> = words.iter().map(Into::into).collect();
        Asked::read(&words)
    };
    let asked = read(&["main.js", "--package", "C:/a folder"]).unwrap();
    assert_eq!(asked.entry, "main.js");
    assert_eq!(asked.package, std::path::Path::new("C:/a folder"));
    for wrong in [
        &["main.js"][..],
        &["main.js", "--package"],
        &["main.js", "--folder", "x"],
        &["main.js", "--package", "x", "y"],
        &[],
    ] {
        assert_eq!(read(wrong), None);
    }
}

#[test]
fn an_import_stays_in_the_package() {
    for (base, name, found) in [
        ("main.js", "./a.js", Some("a.js")),
        ("main.js", "./lib/a.js", Some("lib/a.js")),
        ("lib/b/main.js", "../a.js", Some("lib/a.js")),
        ("lib/main.js", "./../lib/./a.js", Some("lib/a.js")),
        ("main.js", "../a.js", None),
        ("lib/main.js", "../../a.js", None),
        ("main.js", "a.js", None),
        ("main.js", "/etc/passwd", None),
        ("main.js", "C:/a.js", None),
    ] {
        assert_eq!(beside(base, name).as_deref(), found, "{base} {name}");
    }
}

#[test]
fn a_fault_is_one_line_a_notification_can_show() {
    for text in ["", " \n\t", "one\r\ntwo\u{7}", &"é".repeat(1_000)] {
        let fault = Fault::at(Some("main.js:1"), text);
        assert!(openrecord_plugins::protocol::is_text(fault.as_str()));
        let fault = Fault::new(text);
        assert!(openrecord_plugins::protocol::is_text(fault.as_str()));
    }
}

#[test]
fn colors_are_replaced_and_mixed() {
    let mut rgba = [10, 20, 30, 40, 50, 60, 70, 80, 99];
    let mut double = [0; 256];
    for (at, level) in double.iter_mut().enumerate() {
        *level = u8::try_from(at * 2).unwrap_or(255);
    }
    buffers::recolor(&mut rgba, &[Some(double), None, None, Some([7; 256])]);
    assert_eq!(rgba, [20, 20, 30, 7, 100, 60, 70, 7, 99]);

    // Red and blue change places, green is 5 brighter.
    let swap = [0., 0., 1., 0., 0., 1., 0., 5., 1., 0., 0., 0.];
    buffers::mix(&mut rgba, &buffers::rows(&swap).unwrap());
    assert_eq!(rgba, [30, 25, 20, 7, 70, 65, 100, 7, 99]);
    let burn = [f64::NAN, 0., 0., 0., 9., 9., 9., 9., 0., 0., 0., -4.];
    buffers::mix(&mut rgba, &buffers::rows(&burn).unwrap());
    assert_eq!(rgba, [0, 255, 0, 7, 0, 255, 0, 7, 99]);
    assert!(buffers::rows(&[1.; 11]).is_err() && buffers::rows(&[1.; 16]).is_err());
    assert!(buffers::table(&[1.; 255]).is_err());
}

/// A package of a script with these files, the first one its entry.
fn package(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("or-check-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let description = serde_json::json!({
        "format": "openrecord.plugin", "version": 5, "id": "org.example.checked",
        "name": "Checked", "plugin_version": "1.0.0", "publisher": "Example",
        "license": "MIT", "kind": "script", "host_api": "0.1.3", "capabilities": [],
    });
    std::fs::write(root.join("plugin.json"), description.to_string()).unwrap();
    let owned: Vec<(String, Vec<u8>)> = files
        .iter()
        .map(|(path, source)| ((*path).to_owned(), source.as_bytes().to_vec()))
        .collect();
    let key = openrecord_plugins::signature::SigningKey::from_seed(&[3; 32]);
    let description = root.join("plugin.json");
    openrecord_plugins::pack::pack_script(&description, files[0].0, &owned, &root.join("p"), &key)
        .unwrap()
}

#[test]
fn a_script_is_checked_without_being_run() {
    let said = |name: &str, files: &[(&str, &str)]| {
        let folder = package(name, files);
        let said = crate::check(&folder, files[0].0);
        std::fs::remove_dir_all(folder.parent().unwrap()).unwrap();
        said
    };
    let endless = [
        ("main.js", "import './a.js'; while (true) {}"),
        ("a.js", "throw 1;"),
    ];
    assert_eq!(said("js", &endless), Ok(()));
    let endless = [("main.lua", "while true do end"), ("a.lua", "error('no')")];
    assert_eq!(said("lua", &endless), Ok(()));
    let wrong = [("main.js", "import './a.js';"), ("a.js", "\nlet = = 1;")];
    let why = said("js-wrong", &wrong).unwrap_err();
    assert!(why.starts_with("a.js:2: SyntaxError"), "{why}");
    let wrong = [("main.lua", "return {}"), ("lib/a.lua", "\nx = = 1")];
    let why = said("lua-wrong", &wrong).unwrap_err();
    assert!(why.starts_with("lib/a.lua:2: "), "{why}");
    let why = said("js-away", &[("main.js", "import 'node:fs';")]).unwrap_err();
    assert!(why.contains("cannot import `node:fs`"), "{why}");
}
