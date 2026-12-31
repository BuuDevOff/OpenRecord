use openrecord_domain::plugin::limits::{MAX_CALL_BUDGET_MS, MAX_MEMORY_BYTES};
use serde_json::{json, Value};

use super::*;

const HASH: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

/// A valid component manifest, as in ADR-0064.
fn component() -> Value {
    json!({
        "format": "openrecord.plugin",
        "version": 1,
        "id": "org.example.chat-filter",
        "name": "Chat filter",
        "plugin_version": "1.2.0",
        "publisher": "Example",
        "license": "MIT",
        "kind": "component",
        "host_api": "0.1.0",
        "capabilities": ["read-chat", {"storage": {"quota_bytes": 1_048_576}}],
        "limits": {"memory_bytes": 67_108_864, "call_budget_ms": 50},
        "entry": {"any": "plugin.wasm"},
        "files": [
            {"path": "plugin.wasm", "size": 412_345, "sha256": HASH}
        ]
    })
}

/// A valid media plugin manifest with two targets.
fn media() -> Value {
    json!({
        "format": "openrecord.plugin",
        "version": 1,
        "id": "org.example.denoise",
        "name": "Denoise",
        "plugin_version": "0.3.1",
        "publisher": "Example",
        "license": "Apache-2.0",
        "kind": "media-process",
        "host_api": "0.1.0",
        "capabilities": ["audio-effect"],
        "entry": {
            "windows-x86_64": "bin/denoise.exe",
            "linux-x86_64": "bin/denoise"
        },
        "files": [
            {"path": "bin/denoise.exe", "size": 1, "sha256": HASH},
            {"path": "bin/denoise", "size": 2, "sha256": HASH},
            {"path": "LICENSE", "size": 3, "sha256": HASH}
        ]
    })
}

fn read(value: &Value) -> Result<ManifestFile, ManifestFileError> {
    decode(&serde_json::to_vec(value).unwrap())
}

/// `base` changed by `edit`, then read.
fn edited(base: Value, edit: impl FnOnce(&mut Value)) -> Result<ManifestFile, ManifestFileError> {
    let mut value = base;
    edit(&mut value);
    read(&value)
}

fn remove(value: &mut Value, pointer: &str) {
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    let parent = value.pointer_mut(parent).unwrap();
    match parent {
        Value::Object(map) => {
            map.remove(key).unwrap();
        }
        Value::Array(items) => {
            items.remove(key.parse().unwrap());
        }
        _ => panic!("{pointer}"),
    }
}

fn set(value: &mut Value, pointer: &str, new: Value) {
    if let Some(slot) = value.pointer_mut(pointer) {
        *slot = new;
        return;
    }
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    value
        .pointer_mut(parent)
        .unwrap()
        .as_object_mut()
        .unwrap()
        .insert(key.into(), new);
}

const fn top(path: &'static str) -> Field {
    Field::top(path)
}

const fn item(path: &'static str, index: usize) -> Field {
    Field::item(path, index)
}

#[test]
fn the_adr_example_reads() {
    let file = read(&component()).unwrap();
    let manifest = file.manifest();
    assert_eq!(manifest.id.as_str(), "org.example.chat-filter");
    assert_eq!(manifest.name, "Chat filter");
    assert_eq!(manifest.version, PluginVersion::new(1, 2, 0));
    assert_eq!(manifest.publisher, "Example");
    assert_eq!(manifest.license, "MIT");
    assert_eq!(manifest.kind, PluginKind::Component);
    assert_eq!(
        manifest.host_api,
        VersionRange::compatible_with(PluginVersion::new(0, 1, 0))
    );
    assert_eq!(
        manifest.capabilities,
        vec![
            Capability::ReadChat,
            Capability::Storage {
                quota_bytes: 1_048_576
            }
        ]
    );
    assert_eq!(manifest.limits, PluginLimits::DEFAULT);
    assert_eq!(
        file.entry(),
        &Entry::Any(PackagePath::parse("plugin.wasm").unwrap())
    );
    assert_eq!(file.files().len(), 1);
    let listed = &file.files()[0];
    assert_eq!(listed.path.as_str(), "plugin.wasm");
    assert_eq!(listed.size, 412_345);
    assert_eq!(listed.sha256[0], 0x00);
    assert_eq!(listed.sha256[1], 0x11);
    assert_eq!(listed.sha256[15], 0xff);
    assert_eq!(listed.sha256[31], 0xff);
    assert_eq!(file.clone().into_manifest(), *manifest);
}

#[test]
fn a_media_plugin_reads_with_its_targets_in_order() {
    let file = read(&media()).unwrap();
    assert_eq!(file.manifest().kind, PluginKind::MediaProcess);
    assert_eq!(file.manifest().capabilities, vec![Capability::AudioEffect]);
    let Entry::PerTarget(paths) = file.entry() else {
        panic!("a media plugin has one entry per target");
    };
    let paths: Vec<(String, &str)> = paths
        .iter()
        .map(|(target, path)| (target.to_string(), path.as_str()))
        .collect();
    assert_eq!(
        paths,
        vec![
            ("windows-x86_64".to_owned(), "bin/denoise.exe"),
            ("linux-x86_64".to_owned(), "bin/denoise"),
        ]
    );
    let files: Vec<&str> = file.files().iter().map(|f| f.path.as_str()).collect();
    assert_eq!(files, ["bin/denoise.exe", "bin/denoise", "LICENSE"]);
}

#[test]
fn every_kind_capability_and_target_has_its_written_name() {
    for capability in wire::NAMED_CAPABILITIES {
        let name = wire::capability_name(capability).unwrap();
        let file = edited(media(), |m| {
            set(m, "/version", json!(MANIFEST_VERSION));
            set(m, "/capabilities", json!([name]));
            if capability == Capability::GpuFilter {
                set(m, "/kind", json!("effect"));
                set(m, "/entry", json!({ "any": "LICENSE" }));
            }
        })
        .unwrap();
        assert_eq!(file.manifest().capabilities, vec![capability], "{name}");
    }
    assert_eq!(
        wire::capability_name(Capability::Storage { quota_bytes: 1 }),
        None
    );
    let names: Vec<&str> = wire::NAMED_CAPABILITIES
        .into_iter()
        .filter_map(wire::capability_name)
        .collect();
    assert_eq!(
        names,
        [
            "read-scenes",
            "switch-scenes",
            "read-output-state",
            "control-outputs",
            "read-chat",
            "send-chat",
            "notify",
            "video-source",
            "audio-source",
            "audio-effect",
            "video-filter",
            "stream-output",
            "read-viewers",
            "gpu-filter",
            "audio-analysis",
            "media-session",
            "hotkeys",
            "input-events"
        ]
    );
    for os in wire::OSES {
        for arch in wire::ARCHES {
            let target = Target { os, arch };
            let key = target.to_string();
            assert_eq!(wire::target_from(&key), Some(target), "{key}");
            let file = edited(media(), |m| {
                set(m, "/entry", json!({ key.as_str(): "bin/denoise" }));
            })
            .unwrap();
            assert_eq!(
                file.entry().for_target(target).map(PackagePath::as_str),
                Some("bin/denoise")
            );
        }
    }
    for kind in wire::KINDS {
        assert_ne!(wire::kind_name(kind), "");
    }
}

#[test]
fn limits_may_be_left_out_in_part_or_whole() {
    let file = edited(component(), |m| remove(m, "/limits")).unwrap();
    assert_eq!(file.manifest().limits, PluginLimits::DEFAULT);
    let file = edited(component(), |m| set(m, "/limits", json!({}))).unwrap();
    assert_eq!(file.manifest().limits, PluginLimits::DEFAULT);
    let file = edited(component(), |m| {
        set(m, "/limits", json!({"memory_bytes": 1_048_576}));
    })
    .unwrap();
    assert_eq!(
        file.manifest().limits,
        PluginLimits {
            memory_bytes: 1_048_576,
            call_budget_ms: PluginLimits::DEFAULT.call_budget_ms
        }
    );
    let file = edited(component(), |m| {
        set(m, "/limits", json!({"call_budget_ms": 7}));
    })
    .unwrap();
    assert_eq!(
        file.manifest().limits,
        PluginLimits {
            memory_bytes: PluginLimits::DEFAULT.memory_bytes,
            call_budget_ms: 7
        }
    );
    // The media manifest has no limits.
    assert_eq!(
        read(&media()).unwrap().manifest().limits,
        PluginLimits::DEFAULT
    );
}

#[test]
fn the_size_cap_is_64_kib() {
    let mut bytes = serde_json::to_vec(&component()).unwrap();
    bytes.resize(MAX_MANIFEST_BYTES, b' ');
    assert!(decode(&bytes).is_ok(), "trailing white space up to the cap");
    bytes.push(b' ');
    assert_eq!(decode(&bytes), Err(ManifestFileError::TooLarge));
    // Checked before parsing: even garbage over the cap is "too large".
    assert_eq!(
        decode(&vec![0xff; MAX_MANIFEST_BYTES + 1]),
        Err(ManifestFileError::TooLarge)
    );
}

#[test]
fn bytes_that_are_not_one_json_value_are_refused() {
    let good = serde_json::to_vec(&component()).unwrap();
    let mut with_bom = b"\xef\xbb\xbf".to_vec();
    with_bom.extend_from_slice(&good);
    let mut twice = good.clone();
    twice.extend_from_slice(&good);
    let mut trailing = good.clone();
    trailing.extend_from_slice(b",");
    let mut latin1 = serde_json::to_string(&component())
        .unwrap()
        .replace("Chat filter", "Chat filt\u{e9}r")
        .into_bytes();
    // Turn the two UTF-8 bytes of the accent into one Latin-1 byte.
    let at = latin1.windows(2).position(|w| w == [0xc3, 0xa9]).unwrap();
    latin1.splice(at..at + 2, [0xe9]);
    let truncated = &good[..good.len() / 2];
    for bytes in [
        &b""[..],
        b"   ",
        truncated,
        &with_bom,
        &twice,
        &trailing,
        &latin1,
        b"{\"format\": \"openrecord.plugin\", }",
    ] {
        assert!(
            matches!(decode(bytes), Err(ManifestFileError::NotJson { .. })),
            "{:?}",
            String::from_utf8_lossy(bytes)
        );
    }
    assert_eq!(
        decode(b"{\n  \"format\": \"openrecord.plugin\",\n  \"version\": 1,\n  \"version\": 1\n}"),
        Err(ManifestFileError::DuplicateKey {
            line: 4,
            column: 11
        })
    );
    // A duplicate deep inside is found too, before any field is read.
    let text = serde_json::to_string(&component())
        .unwrap()
        .replace("\"size\":412345", "\"size\":412345,\"size\":1");
    assert!(matches!(
        decode(text.as_bytes()),
        Err(ManifestFileError::DuplicateKey { .. })
    ));
}

#[test]
fn the_envelope_is_checked_first() {
    for value in [json!([]), json!("openrecord.plugin"), json!(1), json!(null)] {
        assert_eq!(read(&value), Err(ManifestFileError::NotAnObject));
    }
    for format in [
        None,
        Some(json!("openrecord.plugins")),
        Some(json!("OpenRecord.Plugin")),
        Some(json!(1)),
        Some(json!(null)),
    ] {
        let result = edited(component(), |m| match format {
            Some(format) => set(m, "/format", format),
            None => remove(m, "/format"),
        });
        assert_eq!(result.err(), Some(ManifestFileError::NotAManifest));
    }
    assert_eq!(
        edited(component(), |m| remove(m, "/version")),
        Err(ManifestFileError::Missing(top("version")))
    );
    for version in [json!("1"), json!(1.0), json!(-1), json!(null), json!(true)] {
        assert_eq!(
            edited(component(), |m| set(m, "/version", version)),
            Err(ManifestFileError::WrongType(top("version")))
        );
    }
    assert_eq!(
        edited(component(), |m| set(m, "/version", json!(0))),
        Err(ManifestFileError::UnsupportedVersion { version: 0 })
    );
    // A newer manifest is refused as newer, whatever else it holds.
    for version in [MANIFEST_VERSION + 1, u64::MAX] {
        assert_eq!(
            edited(component(), |m| {
                set(m, "/version", json!(version));
                set(m, "/network", json!(["https://example.org"]));
                remove(m, "/id");
            }),
            Err(ManifestFileError::Newer { version })
        );
    }
}

#[test]
fn every_required_field_is_required() {
    for (pointer, field) in [
        ("/id", top("id")),
        ("/name", top("name")),
        ("/plugin_version", top("plugin_version")),
        ("/publisher", top("publisher")),
        ("/license", top("license")),
        ("/kind", top("kind")),
        ("/host_api", top("host_api")),
        ("/capabilities", top("capabilities")),
        ("/entry", top("entry")),
        ("/files", top("files")),
        ("/files/0/path", item("files[].path", 0)),
        ("/files/0/size", item("files[].size", 0)),
        ("/files/0/sha256", item("files[].sha256", 0)),
        (
            "/capabilities/1/storage/quota_bytes",
            item("capabilities[].storage.quota_bytes", 1),
        ),
    ] {
        assert_eq!(
            edited(component(), |m| remove(m, pointer)),
            Err(ManifestFileError::Missing(field)),
            "{pointer}"
        );
    }
}

#[test]
fn every_field_has_its_type() {
    for (pointer, value, field) in [
        ("/id", json!(1), top("id")),
        ("/name", json!(null), top("name")),
        ("/plugin_version", json!(1), top("plugin_version")),
        ("/publisher", json!([]), top("publisher")),
        ("/license", json!({}), top("license")),
        ("/kind", json!(0), top("kind")),
        ("/host_api", json!(0.1), top("host_api")),
        ("/capabilities", json!("read-chat"), top("capabilities")),
        ("/capabilities", json!({}), top("capabilities")),
        ("/capabilities/0", json!(1), item("capabilities[]", 0)),
        ("/capabilities/0", json!(null), item("capabilities[]", 0)),
        (
            "/capabilities/0",
            json!(["read-chat"]),
            item("capabilities[]", 0),
        ),
        (
            "/capabilities/1/storage",
            json!(1_048_576),
            item("capabilities[].storage", 1),
        ),
        (
            "/capabilities/1/storage/quota_bytes",
            json!("1048576"),
            item("capabilities[].storage.quota_bytes", 1),
        ),
        (
            "/capabilities/1/storage/quota_bytes",
            json!(-1),
            item("capabilities[].storage.quota_bytes", 1),
        ),
        ("/limits", json!([]), top("limits")),
        (
            "/limits/memory_bytes",
            json!(-1),
            top("limits.memory_bytes"),
        ),
        (
            "/limits/memory_bytes",
            json!(1.5),
            top("limits.memory_bytes"),
        ),
        (
            "/limits/memory_bytes",
            json!(67_108_864.0),
            top("limits.memory_bytes"),
        ),
        (
            "/limits/call_budget_ms",
            json!("50"),
            top("limits.call_budget_ms"),
        ),
        ("/entry", json!("plugin.wasm"), top("entry")),
        ("/entry", json!(["plugin.wasm"]), top("entry")),
        ("/entry/any", json!(1), top("entry")),
        ("/entry/any", json!(null), top("entry")),
        ("/files", json!({}), top("files")),
        ("/files/0", json!("plugin.wasm"), item("files[]", 0)),
        ("/files/0/path", json!(1), item("files[].path", 0)),
        ("/files/0/size", json!(-1), item("files[].size", 0)),
        ("/files/0/size", json!(1.0), item("files[].size", 0)),
        ("/files/0/size", json!("412345"), item("files[].size", 0)),
        ("/files/0/sha256", json!(0), item("files[].sha256", 0)),
    ] {
        assert_eq!(
            edited(component(), |m| set(m, pointer, value.clone())),
            Err(ManifestFileError::WrongType(field)),
            "{pointer} = {value}"
        );
    }
}

#[test]
fn a_field_this_format_does_not_define_is_refused() {
    for (pointer, within) in [
        ("/network", top("")),
        ("/signature", top("")),
        ("/Name", top("")),
        ("/limits/cpu_percent", top("limits")),
        ("/files/0/mode", item("files[]", 0)),
        ("/capabilities/1/note", item("capabilities[]", 1)),
        (
            "/capabilities/1/storage/quota",
            item("capabilities[].storage", 1),
        ),
    ] {
        assert_eq!(
            edited(component(), |m| set(m, pointer, json!(1))),
            Err(ManifestFileError::UnknownField(within)),
            "{pointer}"
        );
    }
}

#[test]
fn an_unknown_kind_or_capability_is_refused() {
    for kind in ["Component", "media_process", "native", ""] {
        assert_eq!(
            edited(component(), |m| set(m, "/kind", json!(kind))),
            Err(ManifestFileError::UnknownKind),
            "{kind}"
        );
    }
    for capability in [
        json!("network"),
        json!("Read-Chat"),
        json!("read_chat"),
        json!(" read-chat"),
        json!(""),
        json!("storage"),
        json!({}),
        json!({"storge": {"quota_bytes": 1}}),
        json!({"read-chat": {}}),
    ] {
        assert_eq!(
            edited(component(), |m| set(
                m,
                "/capabilities/0",
                capability.clone()
            )),
            Err(ManifestFileError::UnknownCapability(item(
                "capabilities[]",
                0
            ))),
            "{capability}"
        );
    }
}

#[test]
fn identifiers_versions_and_domain_rules_are_checked() {
    assert_eq!(
        edited(component(), |m| set(m, "/id", json!("Org.Example"))),
        Err(ManifestFileError::BadId(PluginIdError::BadCharacter))
    );
    assert_eq!(
        edited(component(), |m| set(m, "/id", json!("example"))),
        Err(ManifestFileError::BadId(PluginIdError::BadSegment))
    );
    for (pointer, text, error) in [
        ("/plugin_version", "1.2", PluginVersionError::Malformed),
        (
            "/plugin_version",
            "1.2.0-beta",
            PluginVersionError::PreReleaseOrBuild,
        ),
        ("/host_api", "v0.1.0", PluginVersionError::Malformed),
        ("/host_api", "0.01.0", PluginVersionError::LeadingZero),
        ("/host_api", ">=0.1.0", PluginVersionError::Malformed),
        ("/host_api", "0.1.4294967296", PluginVersionError::TooLarge),
    ] {
        let field = top(&pointer[1..]);
        assert_eq!(
            edited(component(), |m| set(m, pointer, json!(text))),
            Err(ManifestFileError::BadVersion { field, error }),
            "{pointer} {text}"
        );
    }
    for (edit, error) in [
        (
            ("/name", json!("Chat\u{202e}filter")),
            ManifestError::BadName,
        ),
        (("/publisher", json!("")), ManifestError::BadPublisher),
        (("/license", json!("MIT\u{e9}")), ManifestError::BadLicense),
        (
            ("/capabilities", json!(["video-filter"])),
            ManifestError::CapabilityNotForKind,
        ),
        (
            ("/capabilities", json!(["notify", "notify"])),
            ManifestError::DuplicateCapability,
        ),
        (
            ("/capabilities/1/storage/quota_bytes", json!(0)),
            ManifestError::StorageQuotaOutOfRange,
        ),
        (
            ("/limits/memory_bytes", json!(MAX_MEMORY_BYTES + 1)),
            ManifestError::MemoryOutOfRange,
        ),
        (
            ("/limits/call_budget_ms", json!(MAX_CALL_BUDGET_MS + 1)),
            ManifestError::CallBudgetOutOfRange,
        ),
        (
            ("/limits/call_budget_ms", json!(u64::from(u32::MAX) + 1)),
            ManifestError::CallBudgetOutOfRange,
        ),
        (
            ("/limits/call_budget_ms", json!(u64::MAX)),
            ManifestError::CallBudgetOutOfRange,
        ),
    ] {
        let (pointer, value) = edit;
        assert_eq!(
            edited(component(), |m| set(m, pointer, value.clone())),
            Err(ManifestFileError::Invalid(error)),
            "{pointer} = {value}"
        );
    }
}

#[test]
fn the_entry_suits_the_kind_and_is_listed() {
    for entry in [
        json!({"windows-x86_64": "plugin.wasm"}),
        json!({"any": "plugin.wasm", "linux-x86_64": "plugin.wasm"}),
        json!({"Any": "plugin.wasm"}),
    ] {
        assert_eq!(
            edited(component(), |m| set(m, "/entry", entry.clone())),
            Err(ManifestFileError::EntryNotForKind),
            "{entry}"
        );
    }
    assert_eq!(
        edited(media(), |m| set(m, "/entry", json!({"any": "bin/denoise"}))),
        Err(ManifestFileError::EntryNotForKind)
    );
    assert_eq!(
        edited(media(), |m| {
            set(
                m,
                "/entry",
                json!({"linux-x86_64": "bin/denoise", "any": "bin/denoise"}),
            );
        }),
        Err(ManifestFileError::EntryNotForKind)
    );
    for base in [component(), media()] {
        assert_eq!(
            edited(base, |m| set(m, "/entry", json!({}))),
            Err(ManifestFileError::NoEntry)
        );
    }
    for key in [
        "freebsd-x86_64",
        "windows-x86",
        "windows_x86_64",
        "Windows-x86_64",
        "windows-x86_64-msvc",
        "x86_64-windows",
        "windows",
        "",
    ] {
        assert_eq!(
            edited(media(), |m| set(m, "/entry", json!({ key: "bin/denoise" }))),
            Err(ManifestFileError::UnknownTarget),
            "{key}"
        );
    }
    assert_eq!(
        edited(component(), |m| set(
            m,
            "/entry/any",
            json!("../plugin.wasm")
        )),
        Err(ManifestFileError::BadPath {
            field: top("entry"),
            error: PathError::DotSegment
        })
    );
    assert_eq!(
        edited(media(), |m| set(
            m,
            "/entry/windows-x86_64",
            json!("C:/x.exe")
        )),
        Err(ManifestFileError::BadPath {
            field: top("entry"),
            error: PathError::Colon
        })
    );
    for path in ["other.wasm", "Plugin.wasm", "plugin.WASM"] {
        assert_eq!(
            edited(component(), |m| set(m, "/entry/any", json!(path))),
            Err(ManifestFileError::EntryNotListed),
            "{path}"
        );
    }
    assert_eq!(
        edited(media(), |m| set(
            m,
            "/entry/linux-x86_64",
            json!("LICENSE2")
        )),
        Err(ManifestFileError::EntryNotListed)
    );
    assert_eq!(
        edited(component(), |m| set(m, "/files", json!([]))),
        Err(ManifestFileError::EntryNotListed)
    );
}

#[test]
fn files_are_bounded_portable_and_unique() {
    // The count is checked before any item is read.
    let too_many = vec![json!(0); MAX_FILES + 1];
    assert_eq!(
        edited(component(), |m| set(m, "/files", json!(too_many))),
        Err(ManifestFileError::TooManyFiles)
    );
    let most = vec![json!(0); MAX_FILES];
    assert_eq!(
        edited(component(), |m| set(m, "/files", json!(most))),
        Err(ManifestFileError::WrongType(item("files[]", 0)))
    );

    let file = |path: &str| json!({"path": path, "size": 1, "sha256": HASH});
    let with_files = |paths: &[&str]| {
        let mut listed = vec![file("plugin.wasm")];
        listed.extend(paths.iter().map(|path| file(path)));
        edited(component(), |m| set(m, "/files", json!(listed)))
    };
    assert!(with_files(&["assets/icon.png", "assets/strings/en.json", "README"]).is_ok());
    for (paths, error) in [
        (
            &["plugin.wasm"][..],
            ManifestFileError::DuplicateFile(item("files[].path", 1)),
        ),
        (
            &["PLUGIN.wasm"],
            ManifestFileError::DuplicateFile(item("files[].path", 1)),
        ),
        (
            &["a/b", "A/B"],
            ManifestFileError::DuplicateFile(item("files[].path", 2)),
        ),
        (
            &["bin", "bin/x"],
            ManifestFileError::PathConflict(item("files[].path", 2)),
        ),
        (
            &["Bin/x", "bin"],
            ManifestFileError::PathConflict(item("files[].path", 1)),
        ),
        (
            &["a/b/c", "a/b"],
            ManifestFileError::PathConflict(item("files[].path", 1)),
        ),
        (
            &["plugin.wasm/x"],
            ManifestFileError::PathConflict(item("files[].path", 1)),
        ),
        (
            &["x", "../x"],
            ManifestFileError::BadPath {
                field: item("files[].path", 2),
                error: PathError::DotSegment,
            },
        ),
        (
            &["/etc/passwd"],
            ManifestFileError::BadPath {
                field: item("files[].path", 1),
                error: PathError::EmptySegment,
            },
        ),
        (
            &["bin\\x.exe"],
            ManifestFileError::BadPath {
                field: item("files[].path", 1),
                error: PathError::Backslash,
            },
        ),
        (
            &["nul"],
            ManifestFileError::BadPath {
                field: item("files[].path", 1),
                error: PathError::NotPortable,
            },
        ),
    ] {
        assert_eq!(with_files(paths).err(), Some(error), "{paths:?}");
    }
}

#[test]
fn file_sizes_and_digests_are_bounded() {
    for (size, expected) in [
        (0, Ok(())),
        (MAX_FILE_BYTES, Ok(())),
        (
            MAX_FILE_BYTES + 1,
            Err(ManifestFileError::FileTooLarge(item("files[].size", 0))),
        ),
        (
            u64::MAX,
            Err(ManifestFileError::FileTooLarge(item("files[].size", 0))),
        ),
    ] {
        assert_eq!(
            edited(component(), |m| set(m, "/files/0/size", json!(size))).map(|_| ()),
            expected,
            "{size}"
        );
    }

    let upper = HASH.to_uppercase();
    let short = &HASH[..63];
    let long = format!("{HASH}0");
    let not_hex = format!("{}g", &HASH[..63]);
    let prefixed = format!("0x{}", &HASH[..62]);
    let spaced = format!(" {}", &HASH[..63]);
    for digest in [
        upper.as_str(),
        short,
        &long,
        &not_hex,
        &prefixed,
        &spaced,
        "",
    ] {
        assert_eq!(
            edited(component(), |m| set(m, "/files/0/sha256", json!(digest))),
            Err(ManifestFileError::BadDigest(item("files[].sha256", 0))),
            "{digest}"
        );
    }
    let all_f = "f".repeat(64);
    let file = edited(component(), |m| set(m, "/files/0/sha256", json!(all_f))).unwrap();
    assert_eq!(file.files()[0].sha256, [0xff; 32]);
}

#[test]
fn errors_never_repeat_what_the_manifest_holds() {
    const MARK: &str = "zzsecretzz";
    let cases: Vec<(&str, Value)> = vec![
        ("/zzsecretzz", json!(1)),
        ("/limits/zzsecretzz", json!(1)),
        ("/files/0/zzsecretzz", json!(1)),
        ("/capabilities/0", json!(MARK)),
        ("/capabilities/0", json!({ MARK: 1 })),
        ("/kind", json!(MARK)),
        ("/id", json!("zzsecretzz")),
        ("/id", json!("Zzsecretzz.x")),
        ("/plugin_version", json!("zzsecretzz")),
        ("/host_api", json!("1.2.zzsecretzz")),
        ("/name", json!("zzsecretzz\n")),
        ("/license", json!("zzsecretzz\u{e9}")),
        ("/entry/any", json!("zzsecretzz/../x")),
        ("/entry/any", json!("zzsecretzz.wasm")),
        ("/files/0/path", json!("zzsecretzz\\x")),
        ("/files/0/sha256", json!(MARK)),
        ("/format", json!(MARK)),
    ];
    for (pointer, value) in cases {
        let error = edited(component(), |m| set(m, pointer, value.clone())).unwrap_err();
        let shown = format!("{error} {error:?}");
        assert!(!shown.contains(MARK), "{pointer}: {shown}");
    }
    let text = format!(r#"{{"{MARK}": 1, "{MARK}": 2}}"#);
    let error = decode(text.as_bytes()).unwrap_err();
    assert!(!format!("{error} {error:?}").contains(MARK));
    let error = decode(format!("{{\"{MARK}\"").as_bytes()).unwrap_err();
    assert!(!format!("{error} {error:?}").contains(MARK));
    let entry = edited(media(), |m| {
        set(m, "/entry", json!({ MARK: "bin/denoise" }));
    })
    .unwrap_err();
    assert!(!format!("{entry} {entry:?}").contains(MARK));
}

#[test]
fn fields_are_named_by_their_place() {
    assert_eq!(top("").to_string(), "the top level");
    assert_eq!(
        top("limits.memory_bytes").to_string(),
        "limits.memory_bytes"
    );
    assert_eq!(item("files[].sha256", 3).to_string(), "files[3].sha256");
    assert_eq!(item("files[]", 0).to_string(), "files[0]");
    assert_eq!(
        item("capabilities[].storage.quota_bytes", 12).to_string(),
        "capabilities[12].storage.quota_bytes"
    );
    assert_eq!(item("files[].path", 2).path(), "files[].path");
    assert_eq!(item("files[].path", 2).index(), Some(2));
    assert_eq!(top("id").index(), None);
    assert_eq!(
        ManifestFileError::Missing(item("files[].size", 1)).to_string(),
        "`files[1].size` is missing"
    );
    assert_eq!(
        ManifestFileError::UnknownField(top("")).to_string(),
        "the top level holds a field this manifest format does not define"
    );
}

#[test]
fn every_error_but_a_newer_format_is_an_invalid_package_for_the_port() {
    for error in [
        ManifestFileError::TooLarge,
        ManifestFileError::NotAManifest,
        ManifestFileError::UnsupportedVersion { version: 0 },
        ManifestFileError::UnknownTarget,
    ] {
        assert_eq!(error.host_error(), PluginHostError::Invalid);
    }
    assert_eq!(
        ManifestFileError::Newer { version: 2 }.host_error(),
        PluginHostError::NewerFormat
    );
}

#[test]
fn a_component_that_provides_sound_needs_a_manifest_of_format_3() {
    let asks = |version: u64| {
        edited(component(), |m| {
            set(m, "/version", json!(version));
            set(m, "/capabilities", json!(["audio-source"]));
        })
    };
    for older in [1, 2] {
        assert_eq!(
            asks(older),
            Err(ManifestFileError::UnknownCapability(item(
                "capabilities[]",
                0
            )))
        );
    }
    let file = asks(3).unwrap();
    assert_eq!(file.manifest().capabilities, [Capability::AudioSource]);
    let bytes = encode(file.manifest(), file.entry(), file.files());
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap()["version"],
        json!(3)
    );
    assert_eq!(decode(&bytes).unwrap(), file);
}

#[test]
fn a_capability_of_format_2_needs_a_manifest_of_format_2() {
    let asks = |version: u64| {
        edited(media(), |m| {
            set(m, "/version", json!(version));
            set(m, "/capabilities", json!(["stream-output"]));
        })
    };
    assert_eq!(
        asks(1),
        Err(ManifestFileError::UnknownCapability(item(
            "capabilities[]",
            0
        )))
    );
    let file = asks(2).unwrap();
    assert_eq!(file.manifest().capabilities, [Capability::StreamOutput]);

    // A manifest is written in the oldest format that can say it.
    let version = |capabilities: Vec<Capability>| {
        let mut manifest = file.manifest().clone();
        manifest.capabilities = capabilities;
        let bytes = encode(&manifest, file.entry(), file.files());
        assert_eq!(decode(&bytes).unwrap().manifest(), &manifest);
        serde_json::from_slice::<Value>(&bytes).unwrap()["version"].clone()
    };
    assert_eq!(version(vec![Capability::StreamOutput]), json!(2));
    assert_eq!(version(vec![Capability::VideoSource]), json!(1));
    assert_eq!(version(vec![Capability::AudioSource]), json!(1));
}

/// A valid script manifest.
fn script() -> Value {
    json!({
        "format": "openrecord.plugin",
        "version": 5,
        "id": "org.example.clock",
        "name": "Clock",
        "plugin_version": "1.0.0",
        "publisher": "Example",
        "license": "MIT",
        "kind": "script",
        "host_api": "0.1.3",
        "capabilities": ["video-source", "audio-effect", "video-filter", "read-viewers"],
        "entry": {"any": "main.js"},
        "files": [
            {"path": "main.js", "size": 1, "sha256": HASH},
            {"path": "lib/time.lua", "size": 1, "sha256": HASH},
            {"path": "logo.png", "size": 1, "sha256": HASH}
        ]
    })
}

#[test]
fn a_script_needs_a_manifest_of_format_5_and_one_entry_that_is_a_script() {
    let file = read(&script()).unwrap();
    assert_eq!(file.manifest().kind, PluginKind::Script);
    assert_eq!(
        edited(script(), |m| set(m, "/version", json!(4))),
        Err(ManifestFileError::UnknownKind)
    );
    let entry = |entry: Value| edited(script(), |m| set(m, "/entry", entry));
    assert!(entry(json!({"any": "lib/time.lua"})).is_ok());
    for path in ["logo.png", "main.ts", "main", "main.JS", ".js", "lib/.lua"] {
        assert_eq!(
            entry(json!({ "any": path })),
            Err(ManifestFileError::NotAScript),
            "{path}"
        );
    }
    assert_eq!(
        entry(json!({"any": "other.js"})),
        Err(ManifestFileError::EntryNotListed)
    );
    assert_eq!(
        entry(json!({"windows-x86_64": "main.js"})),
        Err(ManifestFileError::EntryNotForKind)
    );
}

#[test]
fn a_script_is_written_in_format_5_even_without_a_permission() {
    let file = read(&script()).unwrap();
    let mut manifest = file.manifest().clone();
    manifest.capabilities = Vec::new();
    let bytes = encode(&manifest, file.entry(), file.files());
    assert_eq!(decode(&bytes).unwrap().manifest(), &manifest);
    let written: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(written["version"], json!(5));
}
