//! Give the worker and its image recipes a common set of verification tools.

use anyhow::{Result, ensure};
use std::collections::BTreeMap;

type Tools = BTreeMap<String, BTreeMap<String, String>>;

const REQUIRED: [(&str, &str); 3] = [
    (
        "runner",
        "BUILDKIT_IMAGE LEASE_IMAGE QUINT_VERSION VERUS_COMMIT",
    ),
    (
        "rust",
        "FUZZ_SHA256 FUZZ_VERSION KANI_VERSION MUTANTS_SHA256 MUTANTS_VERSION \
         NEXTEST_SHA256 NEXTEST_VERSION NIGHTLY RUST_IMAGE VERUS_SHA256 \
         VERUS_TOOLCHAIN VERUS_VERSION Z3_SHA256 Z3_VERSION",
    ),
    (
        "quint",
        "APALACHE_SHA256 APALACHE_VERSION JAVA_IMAGE LOCK_SHA256 NODE_IMAGE",
    ),
];

fn hex(value: &str, digits: usize) -> bool {
    value.len() == digits
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn numbers(value: &str, parts: usize) -> bool {
    let mut fields = value.split('.');
    fields.clone().count() == parts
        && fields.all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

const REPOSITORY_LIMIT: usize = 255;
const TAG_LIMIT: usize = 128;

fn repository_component(mut part: &str) -> bool {
    while !part.is_empty() {
        let tail = part.trim_start_matches(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit());
        if tail == part {
            return false;
        }
        if tail.is_empty() {
            return true;
        }
        part = tail
            .strip_prefix("__")
            .or_else(|| tail.strip_prefix(['.', '_']))
            .unwrap_or_else(|| tail.trim_start_matches('-'));
    }
    false
}

fn image_tag(tag: &str) -> bool {
    let mut bytes = tag.bytes();
    tag.len() <= TAG_LIMIT
        && bytes
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
}

fn image(value: &str) -> bool {
    let Some((name, sha)) = value.split_once("@sha256:") else {
        return false;
    };
    hex(sha, 64)
        && name
            .strip_prefix("docker.io/")
            .and_then(|path| path.split_once(':'))
            .is_some_and(|(path, tag)| {
                path.len() <= REPOSITORY_LIMIT
                    && path.split('/').all(repository_component)
                    && image_tag(tag)
            })
}

fn valid_pin(key: &str, value: &str) -> bool {
    match key {
        "NIGHTLY" => value.strip_prefix("nightly-").is_some_and(|text| {
            text.parse::<toml::value::Datetime>().is_ok_and(|date| {
                date.date.is_some_and(|day| day.year != 0)
                    && date.time.is_none()
                    && date.offset.is_none()
            })
        }),
        "VERUS_COMMIT" => hex(value, 40),
        "VERUS_VERSION" => value
            .rsplit_once('.')
            .is_some_and(|(release, hash)| numbers(release, 4) && hex(hash, 7)),
        digest if digest.ends_with("_SHA256") => hex(value, 64),
        container if container.ends_with("_IMAGE") => image(value),
        _ => numbers(value, 3),
    }
}

#[cfg(not(test))]
pub use raw::instruction;

#[cfg(not(test))]
mod raw {
    #[expect(
        clippy::disallowed_macros,
        reason = "Cargo reads build script instructions from standard output"
    )]
    pub fn instruction(message: &str) {
        println!("cargo::{message}");
    }
}

#[cfg(not(test))]
fn main() -> Result<()> {
    instruction("rerun-if-changed=../verification/tools.toml");
    for (key, value) in settings(include_str!("../verification/tools.toml"))? {
        instruction(&format!("rustc-env=SIVI_{key}={value}"));
    }
    Ok(())
}

/// The versions and build arguments shared by the builder and the verifier.
///
/// # Errors
///
/// Rejects malformed entries before writing any Cargo instruction.
pub fn settings(source: &str) -> Result<BTreeMap<String, String>> {
    let mut tools: Tools = toml::from_str(source)?;
    ensure!(tools.len() == REQUIRED.len(), "unexpected tool groups");
    let mut settings = BTreeMap::new();
    for (group, names) in REQUIRED {
        let entries = tools.remove(group).unwrap_or_default();
        ensure!(
            entries
                .keys()
                .map(String::as_str)
                .eq(names.split_ascii_whitespace()),
            "expected tools in {group}: {names}"
        );
        let prefix = group.to_ascii_uppercase();
        let mut arguments = Vec::new();
        for (key, value) in entries {
            ensure!(valid_pin(&key, &value), "invalid pin for {group}.{key}");
            arguments.push(format!("{key}={value}"));
            settings.insert(format!("{prefix}_{key}"), value);
        }
        settings.insert(format!("{prefix}_ARGS"), arguments.join(" "));
    }
    Ok(settings)
}
