//! Distribution tools must resolve to a fixed version on every build host.

use toml::Value;

const ABOUT: &str = "cargo:cargo-about";
const VALIDATOR: &str = "cyclonedx";
const PLATFORMS: [&str; 4] = ["linux-x64", "linux-arm64", "macos-arm64", "windows-x64"];

fn about_version(tool: &Value) -> Option<&str> {
    let [feature] = tool.get("features")?.as_array()?.as_slice() else {
        return None;
    };
    if feature.as_str()? != "cli" {
        return None;
    }
    tool.get("version")?.as_str()
}

fn pins(config: &Value, lock: &Value) -> Option<()> {
    for name in [ABOUT, "cargo:cargo-cyclonedx", VALIDATOR] {
        let tool = config.get("tools")?.get(name)?;
        let pin = if name == ABOUT {
            about_version(tool)?
        } else {
            tool.as_str()?
        };
        let numeric = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        if pin.split('.').count() != 3 || !pin.split('.').all(numeric) {
            return None;
        }
        let [entry] = lock.get("tools")?.get(name)?.as_array()?.as_slice() else {
            return None;
        };
        if name == ABOUT && entry.get("options")?.get("features")?.as_str()? != "cli" {
            return None;
        }
        let backend = if name == VALIDATOR {
            "aqua:CycloneDX/cyclonedx-cli"
        } else {
            name
        };
        if entry.get("version")?.as_str()? != pin || entry.get("backend")?.as_str()? != backend {
            return None;
        }
        if name == VALIDATOR {
            for platform in PLATFORMS {
                let asset = entry.get(format!("platforms.{platform}"))?;
                let hash = asset.get("checksum")?.as_str()?.strip_prefix("sha256:")?;
                if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return None;
                }
            }
        }
    }
    Some(())
}

#[test]
fn distribution_tools_have_matching_pins_and_checksums() {
    let root = xtask::root().unwrap();
    let read = |name: &str| {
        let text = xtask::fs::read_to_string(&root.join(name)).unwrap();
        toml::from_str::<Value>(&text).unwrap()
    };
    let config = read("mise.toml");
    let lock = read("mise.lock");
    assert_eq!(pins(&config, &lock), Some(()));
    let workflow = xtask::fs::read_to_string(&root.join(".github/workflows/package.yml")).unwrap();
    let (setup, _) = workflow
        .split_once("run: mise x -- cargo xtask dist\n")
        .unwrap();
    assert!(
        setup
            .lines()
            .any(|line| line == "      - run: mise x -- cargo about --version")
    );
    let mut unlocked = lock.clone();
    unlocked["tools"][ABOUT][0]
        .as_table_mut()
        .unwrap()
        .remove("options")
        .unwrap();
    assert_eq!(pins(&config, &unlocked), None);
    for features in [
        None,
        Some(Vec::new()),
        Some(vec![Value::String("other".into())]),
    ] {
        let mut changed = config.clone();
        let about = changed["tools"][ABOUT].as_table_mut().unwrap();
        about.remove("features").unwrap();
        if let Some(values) = features {
            assert!(
                about
                    .insert("features".into(), Value::Array(values))
                    .is_none()
            );
        }
        assert_eq!(pins(&changed, &lock), None);
    }
    for name in [ABOUT, "cargo:cargo-cyclonedx", VALIDATOR] {
        let mut changed = config.clone();
        let value = changed.get_mut("tools").unwrap().get_mut(name).unwrap();
        let version = if name == ABOUT {
            value.get_mut("version").unwrap()
        } else {
            value
        };
        *version = Value::String("9.8.7".into());
        assert_eq!(pins(&changed, &lock), None);
        let tools = changed.get_mut("tools").unwrap().as_table_mut().unwrap();
        tools.remove(name).unwrap();
        assert_eq!(pins(&changed, &lock), None);
    }
    for platform in PLATFORMS {
        let mut changed = lock.clone();
        let entry = changed
            .get_mut("tools")
            .unwrap()
            .get_mut(VALIDATOR)
            .unwrap()
            .get_mut(0)
            .unwrap();
        let asset = entry.get_mut(format!("platforms.{platform}")).unwrap();
        asset.as_table_mut().unwrap().remove("checksum").unwrap();
        assert_eq!(pins(&config, &changed), None);
    }
}
