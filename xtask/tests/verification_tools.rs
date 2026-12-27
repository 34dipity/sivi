//! The image builder and the offline worker must use the same versions.

use std::collections::BTreeMap;

#[test]
fn the_builder_and_worker_share_the_tool_manifest() {
    let rust = option_env!("SIVI_RUST_ARGS");
    let quint = option_env!("SIVI_QUINT_ARGS");
    assert!(rust.is_some() && quint.is_some());
    let path = xtask::root().unwrap().join("verification/tools.toml");
    let text = xtask::fs::read_to_string(&path).unwrap();
    let manifest: BTreeMap<String, BTreeMap<String, String>> = toml::from_str(&text).unwrap();
    for (name, args) in [("rust", rust), ("quint", quint)] {
        let expected = manifest.get(name).unwrap();
        assert!(!expected.is_empty());
        let actual: BTreeMap<_, _> = args
            .unwrap()
            .split_ascii_whitespace()
            .map(|arg| arg.split_once('=').unwrap())
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect();
        assert_eq!(actual, *expected);
    }
}

#[path = "../build.rs"]
pub mod builder;

#[test]
fn a_build_needs_complete_and_well_formed_pins() {
    let source = include_str!("../../verification/tools.toml");
    builder::settings(source).unwrap();
    builder::settings(&format!("{source}\nEXTRA_VERSION = \"0.0.1\"\n")).unwrap_err();
    for line in source.lines().filter(|line| line.contains(" = ")) {
        let (name, _) = line.split_once(" = ").unwrap();
        assert!(
            builder::settings(&source.replace(line, "")).is_err(),
            "{name}"
        );
        for invalid in ["", "latest", "1.0\\nrustc-env=OTHER", "../image"] {
            let changed = source.replace(line, &format!("{name} = \"{invalid}\""));
            assert!(builder::settings(&changed).is_err(), "{name} = {invalid}");
        }
    }
}

#[test]
fn base_images_require_valid_repository_names_and_tags() {
    let source = include_str!("../../verification/tools.toml");
    let lease = env!("SIVI_RUNNER_LEASE_IMAGE");
    let (_, digest) = lease.split_once('@').unwrap();
    let valid = |name: &str| {
        let image = format!("docker.io/{name}@{digest}");
        builder::settings(&source.replace(lease, &image)).is_ok()
    };
    assert!(valid("library/busy.box__test--release:RC_1.2-a"));
    assert!(valid(&format!("{}:{}", "a".repeat(255), "B".repeat(128))));
    for name in [
        "library/BusyBox:1.37.0",
        "library/busybox:-broken",
        "library/busybox:.broken",
        "library/..:tag",
        "library/a___b:tag",
        "library/a.:tag",
        "library/-a:tag",
        "library/a.-b:tag",
        "library//busybox:tag",
    ] {
        assert!(!valid(name));
    }
    assert!(!valid(&format!("{}:tag", "a".repeat(256))));
    assert!(!valid(&format!("library/busybox:{}", "B".repeat(129))));
}

#[test]
fn the_nightly_pin_names_a_calendar_date() {
    let source = include_str!("../../verification/tools.toml");
    let nightly = env!("SIVI_RUST_NIGHTLY");
    let valid = |date: &str| {
        builder::settings(&source.replace(nightly, &format!("nightly-{date}"))).is_ok()
    };
    assert!(valid("2000-02-29"));
    assert!(valid("2024-02-29"));
    for date in [
        "2026-99-99",
        "2026-04-31",
        "2026-02-29",
        "2100-02-29",
        "0000-01-01",
        "2026-01-00",
        "2026-1-1",
        "2026-01-01T12:00:00Z",
        "12:00:00",
    ] {
        assert!(!valid(date));
    }
}

#[test]
fn the_rust_recipe_installs_only_active_workers() {
    use xtask::worker::Verifier;
    let shared = ["toolchain", "worker", "boundary", "tools", "nightly"];
    let mut targets: Vec<_> = include_str!("../proofs/rust/Dockerfile")
        .lines()
        .filter_map(|line| line.strip_prefix("FROM "))
        .map(|line| line.split_once(" AS ").unwrap().1)
        .filter(|stage| !shared.contains(stage))
        .collect();
    let mut active: Vec<_> = Verifier::ALL
        .into_iter()
        .filter(|verifier| *verifier != Verifier::Quint)
        .map(Verifier::name)
        .collect();
    targets.sort_unstable();
    active.sort_unstable();
    assert_eq!(targets, active);
}

#[test]
fn shared_stages_keep_verifier_installation_in_the_leaf_targets() {
    let recipe = include_str!("../proofs/rust/Dockerfile");
    for name in ["worker", "boundary", "tools", "nightly"] {
        let (_, tail) = recipe.split_once(&format!(" AS {name}\n")).unwrap();
        let stage = tail.split("\nFROM ").next().unwrap();
        let arguments: Vec<_> = stage
            .lines()
            .filter_map(|line| line.strip_prefix("ARG "))
            .collect();
        if name == "nightly" {
            assert_eq!(arguments, ["NIGHTLY"]);
        } else {
            assert_eq!(arguments, Vec::<&str>::new());
        }
        for install in ["ADD ", "cargo install", "rustup component add"] {
            assert!(!stage.contains(install), "{name} contains {install}");
        }
    }
}

#[test]
fn the_recipes_consume_their_pins_without_defaults() {
    for (recipe, arguments) in [
        (
            include_str!("../proofs/rust/Dockerfile"),
            env!("SIVI_RUST_ARGS"),
        ),
        (
            include_str!("../proofs/quint/Dockerfile"),
            env!("SIVI_QUINT_ARGS"),
        ),
    ] {
        let mut declared = recipe
            .lines()
            .filter_map(|line| line.strip_prefix("ARG "))
            .collect::<Vec<_>>();
        declared.sort_unstable();
        let mut supplied = Vec::new();
        let mut pins = std::collections::BTreeSet::new();
        for pin in arguments.split_ascii_whitespace() {
            let (key, value) = pin.split_once('=').unwrap();
            if key.ends_with("_IMAGE") {
                pins.insert(value);
            } else {
                supplied.push(key);
            }
        }
        let mut stages = std::collections::BTreeSet::new();
        let mut images = std::collections::BTreeSet::new();
        for base in recipe.lines().filter_map(|line| line.strip_prefix("FROM ")) {
            let mut words = base.split_ascii_whitespace();
            let image = words.next().unwrap();
            if !stages.contains(image) {
                assert!(images.insert(image));
            }
            if let Some(keyword) = words.next() {
                assert_eq!(keyword, "AS");
                assert!(stages.insert(words.next().unwrap()));
            }
            assert_eq!(words.next(), None);
        }
        assert_eq!(images, pins);
        assert_eq!(declared, supplied);
        for key in supplied {
            let (_, after) = recipe.split_once(&format!("ARG {key}\n")).unwrap();
            assert!(after.contains(&format!("${{{key}}}")), "{key}");
        }
    }
}
