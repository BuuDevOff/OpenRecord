//! Dependency rules of the hexagonal architecture (ADR-0002, ADR-0004).
//!
//! Every workspace crate belongs to exactly one [`Layer`]. Normal and
//! build dependencies must respect the layer rules below; dev-dependencies
//! are exempt because they never reach a shipped binary. Adding a crate to
//! the workspace requires classifying it here, which forces an explicit
//! architectural decision.

use std::collections::BTreeSet;
use std::fmt;

use crate::metadata::Package;

/// Architectural layer of a workspace crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// Pure domain model.
    Domain,
    /// Shared media primitives used by every media crate.
    MediaCore,
    /// GPU device and texture types shared by adapters (ADR-0017).
    GpuInterop,
    /// What a plugin builds, and the host shares (ADR-0456).
    PluginKit,
    /// Use cases and ports.
    Application,
    /// Infrastructure implementing the ports.
    Adapter,
    /// GPUI views.
    Ui,
    /// The binary that instantiates adapters and wires them to ports.
    CompositionRoot,
    /// Workspace-level integration tests.
    IntegrationTests,
    /// Repository tooling such as this crate.
    Tooling,
}

const CRATE_LAYERS: &[(&str, Layer)] = &[
    ("openrecord-domain", Layer::Domain),
    ("openrecord-media-core", Layer::MediaCore),
    ("openrecord-gpu", Layer::GpuInterop),
    ("openrecord-application", Layer::Application),
    ("openrecord-audio", Layer::Adapter),
    ("openrecord-audio-codecs", Layer::Adapter),
    ("openrecord-audio-devices", Layer::Adapter),
    ("openrecord-capture", Layer::Adapter),
    ("openrecord-compositor", Layer::Adapter),
    ("openrecord-encoding", Layer::Adapter),
    ("openrecord-nvenc", Layer::Adapter),
    ("openrecord-muxing", Layer::Adapter),
    ("openrecord-platform", Layer::Adapter),
    ("openrecord-plugin-kit", Layer::PluginKit),
    ("openrecord-plugins", Layer::Adapter),
    ("openrecord-plugin-scripts", Layer::Adapter),
    ("openrecord-recovery", Layer::Adapter),
    ("openrecord-storage", Layer::Adapter),
    ("openrecord-streaming", Layer::Adapter),
    ("openrecord-telemetry", Layer::Adapter),
    ("openrecord-updates", Layer::Adapter),
    ("openrecord-virtual-camera", Layer::Adapter),
    ("openrecord-virtual-camera-source", Layer::Adapter),
    ("openrecord-ui", Layer::Ui),
    ("openrecord-cli", Layer::CompositionRoot),
    ("openrecord-desktop", Layer::CompositionRoot),
    ("openrecord-setup", Layer::CompositionRoot),
    ("openrecord-tests", Layer::IntegrationTests),
    ("xtask", Layer::Tooling),
];

/// The one adapter that may use another. The script host reads the
/// description and the settings of a plugin as the plugin host does. It runs
/// in a process of its own (ADR-0454).
const SCRIPT_HOST: (&str, &str) = ("openrecord-plugin-scripts", "openrecord-plugins");

/// Layer of the workspace crate `name`, if it is classified.
pub fn layer_of(name: &str) -> Option<Layer> {
    CRATE_LAYERS
        .iter()
        .find(|(crate_name, _)| *crate_name == name)
        .map(|(_, layer)| *layer)
}

impl Layer {
    /// Whether a crate in `self` may depend on a workspace crate in `other`.
    pub fn may_depend_on(self, other: Layer) -> bool {
        match self {
            // Whatever the kit used, every plugin would build.
            Layer::MediaCore | Layer::PluginKit | Layer::Tooling => false,
            // media-core holds pure value types (ADR-0007).
            // GPU interop is shared by adapters, so it may not see any of
            // them (ADR-0017).
            Layer::Domain | Layer::GpuInterop => other == Layer::MediaCore,
            Layer::Application => matches!(other, Layer::Domain | Layer::MediaCore),
            Layer::Adapter => matches!(
                other,
                Layer::Domain
                    | Layer::MediaCore
                    | Layer::Application
                    | Layer::GpuInterop
                    | Layer::PluginKit
            ),
            Layer::Ui => {
                matches!(other, Layer::Domain | Layer::MediaCore | Layer::Application)
            }
            Layer::CompositionRoot | Layer::IntegrationTests => !matches!(
                other,
                Layer::CompositionRoot | Layer::IntegrationTests | Layer::Tooling
            ),
        }
    }

    /// Third-party crates the inner layers may use. `None` means the layer
    /// is not restricted by an allow-list.
    pub fn third_party_allow_list(self) -> Option<&'static [&'static str]> {
        match self {
            Layer::Domain => Some(&["serde", "thiserror"]),
            Layer::MediaCore => Some(&["thiserror"]),
            Layer::PluginKit => Some(&["serde", "serde_json", "thiserror"]),
            Layer::GpuInterop => Some(&[
                "naga",
                "pollster",
                "thiserror",
                "tracing",
                "wgpu",
                "windows",
            ]),
            Layer::Application => Some(&[
                "async-trait",
                "bytes",
                "crossbeam-channel",
                "futures",
                "thiserror",
                "tracing",
            ]),
            _ => None,
        }
    }
}

/// GPUI and its sibling crates may only be used by the UI layer (ADR-0004).
fn is_gpui_crate(name: &str) -> bool {
    name == "gpui" || name.starts_with("gpui_") || name.starts_with("gpui-")
}

/// One broken rule.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Violation {
    /// Crate that declares the offending dependency.
    pub krate: String,
    /// Offending dependency, if the violation concerns one.
    pub dependency: Option<String>,
    /// Which rule is broken.
    pub reason: String,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.dependency {
            Some(dependency) => write!(f, "{} -> {}: {}", self.krate, dependency, self.reason),
            None => write!(f, "{}: {}", self.krate, self.reason),
        }
    }
}

/// Check every workspace member against the layer rules.
///
/// Violations are sorted and de-duplicated: a dependency declared for
/// several targets is reported once.
pub fn check(packages: &[Package]) -> Vec<Violation> {
    let members: BTreeSet<&str> = packages.iter().map(|p| p.name.as_str()).collect();
    let mut violations = BTreeSet::new();

    for package in packages {
        let Some(layer) = layer_of(&package.name) else {
            violations.insert(Violation {
                krate: package.name.clone(),
                dependency: None,
                reason: "workspace crate is not classified in xtask/src/architecture.rs".into(),
            });
            continue;
        };

        for dependency in package.dependencies.iter().filter(|d| !d.is_dev()) {
            let name = dependency.name.as_str();
            let mut violation = |reason: String| {
                violations.insert(Violation {
                    krate: package.name.clone(),
                    dependency: Some(name.to_owned()),
                    reason,
                });
            };

            if members.contains(name) {
                if let Some(target) = layer_of(name) {
                    let allowed = (package.name.as_str(), name) == SCRIPT_HOST;
                    if !allowed && !layer.may_depend_on(target) {
                        violation(format!(
                            "{layer:?} must not depend on {target:?} (ADR-0002)"
                        ));
                    }
                }
                continue;
            }

            if is_gpui_crate(name) && layer != Layer::Ui {
                violation("only openrecord-ui may depend on GPUI (ADR-0004)".into());
            }
            if let Some(allowed) = layer.third_party_allow_list() {
                if !allowed.contains(&name) {
                    violation(format!(
                        "{layer:?} may only use the third-party crates {allowed:?} (ADR-0002)"
                    ));
                }
            }
        }
    }

    violations.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::Dependency;

    fn dep(name: &str) -> Dependency {
        Dependency {
            name: name.into(),
            kind: None,
        }
    }

    fn dev_dep(name: &str) -> Dependency {
        Dependency {
            name: name.into(),
            kind: Some("dev".into()),
        }
    }

    fn package(name: &str, dependencies: Vec<Dependency>) -> Package {
        Package {
            name: name.into(),
            dependencies,
        }
    }

    /// The layering of the current workspace, reduced to what matters.
    fn valid_workspace() -> Vec<Package> {
        vec![
            package(
                "openrecord-domain",
                vec![dep("openrecord-media-core"), dep("thiserror"), dep("serde")],
            ),
            package("openrecord-media-core", vec![dep("thiserror")]),
            package(
                "openrecord-application",
                vec![
                    dep("openrecord-domain"),
                    dep("openrecord-media-core"),
                    dep("crossbeam-channel"),
                ],
            ),
            package(
                "openrecord-capture",
                vec![
                    dep("openrecord-application"),
                    dep("openrecord-media-core"),
                    dep("tracing"),
                    dev_dep("futures"),
                ],
            ),
            package("openrecord-encoding", vec![dep("openrecord-application")]),
            package("openrecord-ui", vec![dep("gpui"), dep("gpui_platform")]),
            package(
                "openrecord-desktop",
                vec![
                    dep("openrecord-ui"),
                    dep("openrecord-capture"),
                    dep("openrecord-encoding"),
                ],
            ),
            package("openrecord-tests", vec![dep("openrecord-capture")]),
            package("xtask", vec![dep("serde_json")]),
            package(
                "openrecord-gpu",
                vec![
                    dep("openrecord-media-core"),
                    dep("thiserror"),
                    dep("tracing"),
                    dep("windows"),
                ],
            ),
        ]
    }

    /// Index of `openrecord-gpu` in [`valid_workspace`].
    const GPU: usize = 9;

    fn reasons(packages: &[Package]) -> Vec<String> {
        check(packages).iter().map(ToString::to_string).collect()
    }

    #[test]
    fn valid_workspace_has_no_violations() {
        assert_eq!(check(&valid_workspace()), Vec::<Violation>::new());
    }

    #[test]
    fn media_core_must_not_depend_on_the_domain() {
        let mut workspace = valid_workspace();
        workspace[1].dependencies.push(dep("openrecord-domain"));
        assert_eq!(
            reasons(&workspace),
            vec!["openrecord-media-core -> openrecord-domain: MediaCore must not depend on Domain (ADR-0002)"]
        );
    }

    #[test]
    fn domain_must_not_depend_on_application() {
        let mut workspace = valid_workspace();
        workspace[0]
            .dependencies
            .push(dep("openrecord-application"));
        assert_eq!(
            reasons(&workspace),
            vec!["openrecord-domain -> openrecord-application: Domain must not depend on Application (ADR-0002)"]
        );
    }

    #[test]
    fn application_must_not_depend_on_an_adapter() {
        let mut workspace = valid_workspace();
        workspace[2].dependencies.push(dep("openrecord-capture"));
        assert_eq!(check(&workspace).len(), 1);
    }

    #[test]
    fn adapters_must_not_depend_on_each_other() {
        let mut workspace = valid_workspace();
        workspace[3].dependencies.push(dep("openrecord-encoding"));
        assert_eq!(
            reasons(&workspace),
            vec!["openrecord-capture -> openrecord-encoding: Adapter must not depend on Adapter (ADR-0002)"]
        );
    }

    #[test]
    fn the_script_host_alone_uses_the_plugin_host() {
        let uses = |krate: &str, other: &str| {
            let packages = [package(krate, vec![dep(other)]), package(other, vec![])];
            reasons(&packages).len()
        };
        assert_eq!(uses("openrecord-plugin-scripts", "openrecord-plugins"), 0);
        assert_eq!(uses("openrecord-plugins", "openrecord-plugin-scripts"), 1);
        assert_eq!(uses("openrecord-plugin-scripts", "openrecord-storage"), 1);
        assert_eq!(uses("openrecord-storage", "openrecord-plugins"), 1);
    }

    #[test]
    fn a_plugin_builds_the_kit_and_three_crates() {
        let kit = |dependencies| vec![package("openrecord-plugin-kit", dependencies)];
        let small = kit(vec![dep("serde"), dep("serde_json"), dep("thiserror")]);
        assert_eq!(check(&small), Vec::<Violation>::new());
        assert_eq!(check(&kit(vec![dep("wasmtime")])).len(), 1);

        let mut workspace = valid_workspace();
        workspace.extend(kit(vec![dep("openrecord-domain")]));
        assert_eq!(
            reasons(&workspace),
            vec!["openrecord-plugin-kit -> openrecord-domain: PluginKit must not depend on Domain (ADR-0002)"]
        );
        let mut workspace = valid_workspace();
        workspace.extend(kit(vec![]));
        workspace[3].dependencies.push(dep("openrecord-plugin-kit"));
        assert_eq!(check(&workspace), Vec::<Violation>::new(), "an adapter may");
        workspace[2].dependencies.push(dep("openrecord-plugin-kit"));
        assert_eq!(check(&workspace).len(), 1, "the application may not");
    }

    #[test]
    fn ui_must_not_depend_on_an_adapter() {
        let mut workspace = valid_workspace();
        workspace[5].dependencies.push(dep("openrecord-capture"));
        assert_eq!(check(&workspace).len(), 1);
    }

    #[test]
    fn gpui_is_reserved_for_the_ui_layer() {
        let mut workspace = valid_workspace();
        workspace[3].dependencies.push(dep("gpui"));
        workspace[6].dependencies.push(dep("gpui-macros"));
        assert_eq!(
            reasons(&workspace),
            vec![
                "openrecord-capture -> gpui: only openrecord-ui may depend on GPUI (ADR-0004)",
                "openrecord-desktop -> gpui-macros: only openrecord-ui may depend on GPUI (ADR-0004)",
            ]
        );
    }

    #[test]
    fn domain_third_party_dependencies_are_allow_listed() {
        let mut workspace = valid_workspace();
        workspace[0].dependencies.push(dep("windows"));
        let found = reasons(&workspace);
        assert_eq!(found.len(), 1);
        assert!(found[0].starts_with("openrecord-domain -> windows: Domain may only use"));
    }

    #[test]
    fn dev_dependencies_are_exempt() {
        let mut workspace = valid_workspace();
        workspace[0]
            .dependencies
            .push(dev_dep("openrecord-capture"));
        workspace[3]
            .dependencies
            .push(dev_dep("openrecord-encoding"));
        assert_eq!(check(&workspace), Vec::<Violation>::new());
    }

    #[test]
    fn unclassified_crates_are_reported() {
        let mut workspace = valid_workspace();
        workspace.push(package("openrecord-new-thing", vec![]));
        assert_eq!(
            reasons(&workspace),
            vec!["openrecord-new-thing: workspace crate is not classified in xtask/src/architecture.rs"]
        );
    }

    #[test]
    fn a_dependency_declared_for_several_targets_is_reported_once() {
        let mut workspace = valid_workspace();
        for _ in 0..3 {
            workspace[3].dependencies.push(dep("gpui"));
        }
        assert_eq!(check(&workspace).len(), 1);
    }

    #[test]
    fn composition_root_may_depend_on_every_product_layer() {
        for layer in [
            Layer::Domain,
            Layer::MediaCore,
            Layer::GpuInterop,
            Layer::Application,
            Layer::Adapter,
            Layer::Ui,
        ] {
            assert!(Layer::CompositionRoot.may_depend_on(layer));
        }
        assert!(!Layer::CompositionRoot.may_depend_on(Layer::Tooling));
    }

    #[test]
    fn adapters_and_the_composition_root_may_use_gpu_interop() {
        let mut workspace = valid_workspace();
        workspace[3].dependencies.push(dep("openrecord-gpu"));
        workspace[4].dependencies.push(dep("openrecord-gpu"));
        workspace[6].dependencies.push(dep("openrecord-gpu"));
        workspace[7].dependencies.push(dep("openrecord-gpu"));
        assert_eq!(check(&workspace), Vec::<Violation>::new());
    }

    #[test]
    fn inner_layers_and_the_ui_must_not_depend_on_gpu_interop() {
        let mut workspace = valid_workspace();
        for index in [0, 1, 2, 5] {
            workspace[index].dependencies.push(dep("openrecord-gpu"));
        }
        assert_eq!(
            reasons(&workspace),
            vec![
                "openrecord-application -> openrecord-gpu: Application must not depend on GpuInterop (ADR-0002)",
                "openrecord-domain -> openrecord-gpu: Domain must not depend on GpuInterop (ADR-0002)",
                "openrecord-media-core -> openrecord-gpu: MediaCore must not depend on GpuInterop (ADR-0002)",
                "openrecord-ui -> openrecord-gpu: Ui must not depend on GpuInterop (ADR-0002)",
            ]
        );
    }

    #[test]
    fn gpu_interop_may_only_depend_on_media_core() {
        let mut workspace = valid_workspace();
        workspace[GPU]
            .dependencies
            .push(dep("openrecord-application"));
        workspace[GPU].dependencies.push(dep("openrecord-capture"));
        assert_eq!(
            reasons(&workspace),
            vec![
                "openrecord-gpu -> openrecord-application: GpuInterop must not depend on Application (ADR-0002)",
                "openrecord-gpu -> openrecord-capture: GpuInterop must not depend on Adapter (ADR-0002)",
            ]
        );
    }

    #[test]
    fn gpu_interop_third_party_dependencies_are_allow_listed() {
        let mut workspace = valid_workspace();
        workspace[GPU].dependencies.push(dep("vulkano"));
        let found = reasons(&workspace);
        assert_eq!(found.len(), 1);
        assert!(found[0].starts_with("openrecord-gpu -> vulkano: GpuInterop may only use"));
    }

    #[test]
    fn the_real_workspace_satisfies_the_policy() {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../Cargo.toml");
        let packages = crate::metadata::load_workspace(&manifest).expect("cargo metadata");
        let violations = check(&packages);
        assert!(violations.is_empty(), "violations: {violations:#?}");
    }
}
