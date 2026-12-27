//! Each distribution archive must run on the machine that creates it.

use xtask::dist::Target;

#[test]
fn the_archive_matches_the_native_runner() {
    for (os, architecture, expected) in [
        ("macos", "aarch64", Target::MacArm),
        ("linux", "aarch64", Target::LinuxArm),
        ("linux", "x86_64", Target::LinuxX64),
        ("windows", "x86_64", Target::WindowsX64),
    ] {
        let selected = Target::for_host(os, architecture);
        assert!(matches!(selected, Ok(target) if target == expected));
    }
    for (os, architecture) in [
        ("linux", "arm"),
        ("macos", "x86_64"),
        ("windows", "aarch64"),
        ("freebsd", "x86_64"),
    ] {
        let selected = Target::for_host(os, architecture);
        assert!(matches!(selected, Err(error) if error.to_string().contains("unsupported")));
    }
}
