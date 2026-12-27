//! Distribution tools must resolve to a fixed version on every build host.

use toml::Value;

const VALIDATOR: &str = "cyclonedx";
const PLATFORMS: [&str; 4] = ["linux-x64", "linux-arm64", "macos-arm64", "windows-x64"];

fn pins(config: &Value, lock: &Value) -> Option<()> {
    for name in ["cargo:cargo-about", "cargo:cargo-cyclonedx", VALIDATOR] {
        let pin = config.get("tools")?.get(name)?.as_str()?;
        let numeric = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        if pin.split('.').count() != 3 || !pin.split('.').all(numeric) {
            return None;
        }
        let [entry] = lock.get("tools")?.get(name)?.as_array()?.as_slice() else {
            return None;
        };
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
    for name in ["cargo:cargo-about", "cargo:cargo-cyclonedx", VALIDATOR] {
        let mut changed = config.clone();
        let value = changed.get_mut("tools").unwrap().get_mut(name).unwrap();
        *value = Value::String("9.8.7".into());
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
