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

#[test]
fn linux_archives_require_native_static_executables() {
    use xtask::dist::verify_elf;
    let programs = "Program Headers:\n  LOAD 0x001000 0x4000\n  DYNAMIC 0x002000";
    let dynamic = "Dynamic section at offset 0x0200 contains 1 entry:\n 0x0 (NULL) 0x0";
    let none = "There is no dynamic section in this file.";
    for (target, machine) in [
        (Target::LinuxX64, "Advanced Micro Devices X86-64"),
        (Target::LinuxArm, "AArch64"),
    ] {
        let header = format!("ELF Header:\n  Class:  ELF64\n  Machine: {machine}");
        for section in [dynamic, none] {
            verify_elf(target, &header, programs, section).unwrap();
        }
        let interpreter = format!("{programs}\n  INTERP  0x100");
        let dependency = format!("{dynamic}\n 0x1 (NEEDED) Shared library: [libc.so.6]");
        for (file, segments, section) in [
            (&header.replace("ELF64", "ELF32"), programs, dynamic),
            (&header.replace(machine, "Intel 80386"), programs, dynamic),
            (&header, "Program Headers:\n  DYNAMIC 0x200", dynamic),
            (&header, &interpreter, dynamic),
            (&header, programs, &dependency),
            (&header, programs, ""),
        ] {
            let result = verify_elf(target, file, segments, section);
            assert!(matches!(result, Err(e) if e.to_string().contains("ELF")));
        }
        for other in [Target::MacArm, Target::WindowsX64] {
            verify_elf(other, &header, programs, none).unwrap_err();
        }
    }
}
