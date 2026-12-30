//! The software bill of materials of one release build (`TASK.md` 14.8,
//! ADR-0325).
//!
//! A CycloneDX 1.6 JSON document made from what Cargo already knows: the
//! resolved graph of `cargo metadata --locked` for one target, and the
//! checksums of `Cargo.lock`. It lists every crate reached from the
//! programs shipped on that target. Build and development dependencies
//! are left out, as in `THIRD-PARTY-NOTICES.html`; a procedural macro, and
//! a crate only such a macro needs, runs while compiling and is listed
//! with the scope `excluded`. Nothing in the document depends on the
//! machine or the time: the same commit gives the same bytes.
//!
//! Not listed, because Cargo does not know them: the Rust standard
//! library, and the `AppImage` runtime of the Linux file.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;
use std::process::Command;

use serde::Deserialize;
use serde_json::{json, Value};
use thiserror::Error;

/// The program every platform ships.
const PROGRAM: &str = "openrecord-desktop";

/// The `or` command, beside it on every platform (ADR-0448).
const COMMAND: &str = "openrecord-cli";

/// The component shipped beside it on Windows (ADR-0033).
const CAMERA: &str = "openrecord-virtual-camera-source";

/// The installer, whose code is also the uninstaller it puts beside the
/// program on Windows (ADR-0371).
const SETUP: &str = "openrecord-setup";

/// The registry the workspace takes crates from, as Cargo names it.
const CRATES_IO: &str = "registry+https://github.com/rust-lang/crates.io-index";

/// The parts of `cargo metadata` a bill needs.
#[derive(Debug, Deserialize)]
struct Graph {
    packages: Vec<Package>,
    resolve: Resolve,
}

#[derive(Debug, Deserialize)]
struct Package {
    id: String,
    name: String,
    version: String,
    license: Option<String>,
    source: Option<String>,
    repository: Option<String>,
    targets: Vec<Target>,
}

#[derive(Debug, Deserialize)]
struct Target {
    kind: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct Resolve {
    nodes: Vec<Node>,
}

#[derive(Debug, Deserialize)]
struct Node {
    id: String,
    deps: Vec<Edge>,
}

#[derive(Debug, Deserialize)]
struct Edge {
    pkg: String,
    dep_kinds: Vec<EdgeKind>,
}

#[derive(Debug, Deserialize)]
struct EdgeKind {
    kind: Option<String>,
}

impl Edge {
    /// Whether the crate is a normal dependency, not only a build or a
    /// development one.
    fn is_normal(&self) -> bool {
        self.dep_kinds.iter().any(|edge| edge.kind.is_none())
    }
}

impl Package {
    fn is_proc_macro(&self) -> bool {
        self.targets
            .iter()
            .any(|target| target.kind.iter().any(|kind| kind == "proc-macro"))
    }

    /// Its package URL, for a crate taken from crates.io.
    fn purl(&self) -> Option<String> {
        (self.source.as_deref() == Some(CRATES_IO)).then(|| {
            format!(
                "pkg:cargo/{}@{}",
                self.name,
                self.version.replace('+', "%2B")
            )
        })
    }

    /// What the document calls it: its package URL, or its name and
    /// version for a crate of this workspace.
    fn reference(&self) -> String {
        self.purl()
            .unwrap_or_else(|| format!("{}@{}", self.name, self.version))
    }
}

/// Why a bill could not be written.
#[derive(Debug, Error)]
pub enum SbomError {
    /// `cargo` could not be started, or a file not read.
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// `cargo metadata` exited with an error.
    #[error("cargo metadata failed: {0}")]
    Cargo(String),
    /// The output was not the expected JSON.
    #[error("unexpected cargo metadata output: {0}")]
    Parse(#[from] serde_json::Error),
    /// A shipped program is not in the graph.
    #[error("the workspace has no crate {0}")]
    NoProgram(&'static str),
    /// A crate of the registry has no checksum in `Cargo.lock`.
    #[error("Cargo.lock has no checksum for {0}")]
    NoChecksum(String),
    /// A crate names no licence.
    #[error("{0} names no license")]
    NoLicense(String),
}

/// The bill of the programs shipped for the target triple `target`, from
/// the workspace at `root`, as JSON text.
pub fn bill(root: &Path, target: &str) -> Result<String, SbomError> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--locked"])
        .args(["--filter-platform", target, "--manifest-path"])
        .arg(root.join("Cargo.toml"))
        .output()?;
    if !output.status.success() {
        return Err(SbomError::Cargo(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }
    let graph: Graph = serde_json::from_slice(&output.stdout)?;
    let lock = std::fs::read_to_string(root.join("Cargo.lock"))?;
    let document = document(&graph, &checksums(&lock), target)?;
    let mut text = serde_json::to_string_pretty(&document)?;
    text.push('\n');
    Ok(text)
}

/// The checksum of each registry crate of a `Cargo.lock`, by name and
/// version.
fn checksums(lock: &str) -> BTreeMap<(String, String), String> {
    let value = |line: &str, key: &str| {
        line.strip_prefix(key)
            .and_then(|rest| rest.strip_prefix(" = \""))
            .and_then(|rest| rest.strip_suffix('"'))
            .map(str::to_owned)
    };
    let mut found = BTreeMap::new();
    for entry in lock.split("[[package]]").skip(1) {
        let field = |key| entry.lines().find_map(|line| value(line.trim(), key));
        if let (Some(name), Some(version), Some(checksum)) =
            (field("name"), field("version"), field("checksum"))
        {
            found.insert((name, version), checksum);
        }
    }
    found
}

/// The crates reached from `roots` over normal dependencies, stopping at
/// procedural macros unless `through_macros`.
fn reached<'a>(
    roots: &[&'a str],
    nodes: &BTreeMap<&'a str, &'a Node>,
    packages: &BTreeMap<&'a str, &'a Package>,
    through_macros: bool,
) -> BTreeSet<&'a str> {
    let mut seen: BTreeSet<&str> = roots.iter().copied().collect();
    let mut queue: VecDeque<&str> = roots.iter().copied().collect();
    while let Some(id) = queue.pop_front() {
        let Some(node) = nodes.get(id) else { continue };
        for edge in node.deps.iter().filter(|edge| edge.is_normal()) {
            let Some(package) = packages.get(edge.pkg.as_str()) else {
                continue;
            };
            if (through_macros || !package.is_proc_macro()) && seen.insert(&package.id) {
                queue.push_back(&package.id);
            }
        }
    }
    seen
}

/// The `CycloneDX` document of the programs shipped for `target`.
fn document(
    graph: &Graph,
    checksums: &BTreeMap<(String, String), String>,
    target: &str,
) -> Result<Value, SbomError> {
    let packages: BTreeMap<&str, &Package> =
        graph.packages.iter().map(|p| (p.id.as_str(), p)).collect();
    let nodes: BTreeMap<&str, &Node> = graph
        .resolve
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect();
    let find = |name: &'static str| {
        graph
            .packages
            .iter()
            .find(|package| package.name == name && package.source.is_none())
            .ok_or(SbomError::NoProgram(name))
    };
    let program = find(PROGRAM)?;
    let mut roots = vec![program.id.as_str(), find(COMMAND)?.id.as_str()];
    if target.contains("windows") {
        roots.push(find(CAMERA)?.id.as_str());
        roots.push(find(SETUP)?.id.as_str());
    }
    let linked = reached(&roots, &nodes, &packages, false);
    let all = reached(&roots, &nodes, &packages, true);

    let mut components = BTreeMap::new();
    let mut dependencies = BTreeMap::new();
    for package in all.iter().filter_map(|id| packages.get(id)) {
        let reference = package.reference();
        let needs: BTreeSet<String> = nodes
            .get(package.id.as_str())
            .into_iter()
            .flat_map(|node| node.deps.iter())
            .filter(|edge| edge.is_normal())
            .filter_map(|edge| packages.get(edge.pkg.as_str()))
            .map(|needed| needed.reference())
            .collect();
        dependencies.insert(
            reference.clone(),
            json!({ "ref": reference, "dependsOn": needs }),
        );
        if package.id != program.id {
            let described = component(package, checksums, linked.contains(package.id.as_str()))?;
            components.insert(reference, described);
        }
    }
    Ok(json!({
        "$schema": "http://cyclonedx.org/schema/bom-1.6.schema.json",
        "bomFormat": "CycloneDX",
        "specVersion": "1.6",
        "version": 1,
        "metadata": {
            "component": {
                "type": "application",
                "bom-ref": program.reference(),
                "name": "openrecord",
                "version": program.version,
                "licenses": licenses(program)?,
            },
            "properties": [{ "name": "openrecord:target", "value": target }],
        },
        "components": components.into_values().collect::<Vec<_>>(),
        "dependencies": dependencies.into_values().collect::<Vec<_>>(),
    }))
}

/// The licence of `package` as an SPDX expression. Older crates separate
/// the choices with a slash, which SPDX no longer has.
fn licenses(package: &Package) -> Result<Value, SbomError> {
    let license = package
        .license
        .as_deref()
        .ok_or_else(|| SbomError::NoLicense(package.reference()))?;
    let expression = license
        .split('/')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join(" OR ");
    Ok(json!([{ "expression": expression }]))
}

/// One crate of the document; `linked` says whether its code is in a
/// shipped program rather than only run while compiling.
fn component(
    package: &Package,
    checksums: &BTreeMap<(String, String), String>,
    linked: bool,
) -> Result<Value, SbomError> {
    let mut component = json!({
        "type": "library",
        "bom-ref": package.reference(),
        "name": package.name,
        "version": package.version,
        "scope": if linked { "required" } else { "excluded" },
        "licenses": licenses(package)?,
    });
    if let Some(purl) = package.purl() {
        let checksum = checksums
            .get(&(package.name.clone(), package.version.clone()))
            .ok_or_else(|| SbomError::NoChecksum(package.reference()))?;
        component["purl"] = purl.into();
        component["hashes"] = json!([{ "alg": "SHA-256", "content": checksum }]);
    }
    if let Some(repository) = &package.repository {
        component["externalReferences"] = json!([{ "type": "vcs", "url": repository }]);
    }
    Ok(component)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The program needs a registry crate, which needs a macro, which
    /// needs a parser; a build and a development dependency beside them.
    fn graph() -> Graph {
        let package = |id: &str, name: &str, license: Value, kind: &str, registry: bool| {
            json!({
                "id": id, "name": name, "version": "1.2.3+x", "license": license,
                "source": registry.then_some(CRATES_IO),
                "repository": registry.then(|| format!("https://example.org/{name}")),
                "targets": [{ "kind": [kind] }],
            })
        };
        let edge = |to: &str, kind: Value| json!({ "pkg": to, "dep_kinds": [{ "kind": kind }] });
        serde_json::from_value(json!({
            "packages": [
                package("app", PROGRAM, json!("LicenseRef-Own"), "bin", false),
                package("cli", COMMAND, json!("LicenseRef-Own"), "bin", false),
                package("cam", CAMERA, json!("LicenseRef-Own"), "cdylib", false),
                package("set", SETUP, json!("LicenseRef-Own"), "bin", false),
                package("lib", "linked", json!("MIT/Apache-2.0"), "lib", true),
                package("mac", "derive", json!("MIT"), "proc-macro", true),
                package("par", "parser", json!("MIT"), "lib", true),
                package("bld", "builder", json!("MIT"), "lib", true),
                package("dev", "tester", json!("MIT"), "lib", true),
            ],
            "resolve": { "nodes": [
                { "id": "app", "deps": [
                    edge("lib", Value::Null), edge("bld", json!("build")), edge("dev", json!("dev")),
                ] },
                { "id": "cam", "deps": [] },
                { "id": "lib", "deps": [edge("mac", Value::Null)] },
                { "id": "mac", "deps": [edge("par", Value::Null)] },
            ] },
        }))
        .expect("the graph parses")
    }

    fn sums() -> BTreeMap<(String, String), String> {
        ["linked", "derive", "parser"]
            .map(|name| ((name.to_owned(), "1.2.3+x".to_owned()), format!("{name}00")))
            .into()
    }

    fn scopes(document: &Value) -> Vec<(&str, &str)> {
        document["components"]
            .as_array()
            .expect("components")
            .iter()
            .map(|c| (c["name"].as_str().unwrap(), c["scope"].as_str().unwrap()))
            .collect()
    }

    #[test]
    fn lists_what_is_linked_and_marks_what_only_compiles() {
        let linux = document(&graph(), &sums(), "x86_64-unknown-linux-gnu").unwrap();
        assert_eq!(
            scopes(&linux),
            [
                (COMMAND, "required"),
                ("derive", "excluded"),
                ("linked", "required"),
                ("parser", "excluded")
            ]
        );
        assert_eq!(linux["bomFormat"], "CycloneDX");
        assert_eq!(linux["metadata"]["component"]["name"], "openrecord");
        // The camera component and the installer ship on Windows only.
        let windows = document(&graph(), &sums(), "x86_64-pc-windows-msvc").unwrap();
        assert!(scopes(&windows).contains(&(CAMERA, "required")));
        assert!(scopes(&windows).contains(&(SETUP, "required")));
    }

    #[test]
    fn a_registry_crate_carries_its_url_checksum_and_spdx_license() {
        let bill = document(&graph(), &sums(), "x86_64-unknown-linux-gnu").unwrap();
        let components = bill["components"].as_array().unwrap();
        let linked = components.iter().find(|c| c["name"] == "linked").unwrap();
        assert_eq!(linked["purl"], "pkg:cargo/linked@1.2.3%2Bx");
        assert_eq!(linked["bom-ref"], linked["purl"]);
        assert_eq!(linked["hashes"][0]["content"], "linked00");
        assert_eq!(linked["licenses"][0]["expression"], "MIT OR Apache-2.0");
        assert_eq!(
            bill["dependencies"][1],
            json!({
                "ref": format!("{PROGRAM}@1.2.3+x"),
                "dependsOn": ["pkg:cargo/linked@1.2.3%2Bx"],
            })
        );
    }

    #[test]
    fn a_crate_without_a_checksum_or_a_license_stops_the_bill() {
        let mut missing = sums();
        missing.remove(&("linked".to_owned(), "1.2.3+x".to_owned()));
        let error = document(&graph(), &missing, "x86_64-unknown-linux-gnu").unwrap_err();
        assert!(matches!(error, SbomError::NoChecksum(_)), "{error}");
        let mut unlicensed = graph();
        unlicensed.packages[4].license = None;
        let error = document(&unlicensed, &sums(), "x86_64-unknown-linux-gnu").unwrap_err();
        assert!(matches!(error, SbomError::NoLicense(_)), "{error}");
    }

    #[test]
    fn reads_the_checksums_of_a_lock_file() {
        let lock = "version = 4\n\n[[package]]\nname = \"a\"\nversion = \"1.0.0\"\n\
                    source = \"registry\"\nchecksum = \"ab\"\ndependencies = [\n \"b\",\n]\n\n\
                    [[package]]\r\nname = \"b\"\r\nversion = \"2.0.0\"\r\n";
        let found = checksums(lock);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[&("a".to_owned(), "1.0.0".to_owned())], "ab");
    }

    /// The bill of this workspace for the system the test runs on, whose
    /// crates are already downloaded.
    #[test]
    fn the_workspace_has_a_whole_bill() {
        let target = if cfg!(windows) {
            "x86_64-pc-windows-msvc"
        } else if cfg!(target_os = "macos") {
            "aarch64-apple-darwin"
        } else {
            "x86_64-unknown-linux-gnu"
        };
        let text = bill(&crate::repository_root(), target).expect("a bill");
        let bill: Value = serde_json::from_str(&text).unwrap();
        let components = bill["components"].as_array().unwrap();
        assert!(
            components.iter().any(|c| c["name"] == "gpui"),
            "GPUI is linked"
        );
        // Every reference is described once, and every edge leads to one.
        let described: BTreeSet<&str> = components
            .iter()
            .chain([&bill["metadata"]["component"]])
            .map(|c| c["bom-ref"].as_str().unwrap())
            .collect();
        assert_eq!(described.len(), components.len() + 1);
        for entry in bill["dependencies"].as_array().unwrap() {
            assert!(described.contains(entry["ref"].as_str().unwrap()));
            for needed in entry["dependsOn"].as_array().unwrap() {
                assert!(described.contains(needed.as_str().unwrap()), "{needed}");
            }
        }
        // Nothing of the machine that made it.
        let root = env!("CARGO_MANIFEST_DIR");
        assert!(!text.contains(root) && !text.contains("path+file"));
    }
}
