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

fn sample_entries(target: Target) -> anyhow::Result<std::collections::BTreeMap<String, Vec<u8>>> {
    let licenses = [
        ("LICENSE-APACHE", "Apache"),
        ("LICENSE-MIT", "MIT"),
        ("themes/code/LICENSE", "colors"),
        ("fonts/Face-OFL.txt", "font"),
    ]
    .map(|(name, text)| (name.to_owned(), text.to_owned()));
    xtask::dist::archive_files(target, vec![0, 3, 8], licenses.into(), "credit".to_owned())
}

#[test]
fn zip_entries_have_fixed_order_timestamps_and_native_permissions() {
    use std::io::{Cursor, Read};
    use xtask::dist::{encode, member_mode};
    for target in Target::ALL {
        let mut files = sample_entries(target).unwrap();
        let bytes = encode(target, &files).unwrap();
        assert_eq!(encode(target, &files).unwrap(), bytes);
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        archive.validate_header_consistency().unwrap();
        assert_eq!(archive.len(), files.len());
        for (index, (name, data)) in files.iter().enumerate() {
            let mut entry = archive.by_index(index).unwrap();
            let permissions = member_mode(target, name).unwrap();
            assert_eq!(entry.name_raw(), name.as_bytes());
            assert_eq!(entry.unix_mode(), Some(0o100_000 | permissions));
            assert_eq!(entry.last_modified(), Some(zip::DateTime::DEFAULT));
            assert_eq!(entry.compression(), zip::CompressionMethod::Deflated);
            assert_eq!(entry.system(), zip::System::Unix);
            let mut content = Vec::new();
            entry.read_to_end(&mut content).unwrap();
            assert_eq!(&content, data);
        }
        files.insert("fonts/face-OFL.txt".to_owned(), b"duplicate".to_vec());
        encode(target, &files).unwrap_err();
        files.remove("fonts/face-OFL.txt");
        files.remove(target.executable_name());
        encode(target, &files).unwrap_err();
    }
}

#[test]
fn extraction_requires_the_exact_paths_permissions_and_bytes() {
    use std::io::{Cursor, Write};
    use xtask::{
        dist::{encode, member_mode, unpack},
        fs,
    };
    use zip::{ZipWriter, write::SimpleFileOptions};
    let target = Target::MacArm;
    let expected = sample_entries(target).unwrap();
    let bytes = encode(target, &expected).unwrap();
    let extracted = unpack(target, &bytes, &expected).unwrap();
    for (name, data) in &expected {
        let file = extracted.path().join(name);
        assert_eq!(&fs::read(&file).unwrap(), data);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = file.metadata().unwrap().permissions().mode();
            assert_eq!(mode, 0o100_000 | member_mode(target, name).unwrap());
        }
    }

    let mut missing = expected.clone();
    missing.insert("fonts/Other-OFL.txt".to_owned(), vec![b'!']);
    unpack(target, &bytes, &missing).unwrap_err();
    let mut changed = expected.clone();
    changed.insert("sivi".to_owned(), vec![0, 3, 9]);
    unpack(target, &bytes, &changed).unwrap_err();
    for (path, permissions) in [("../escape", 0o755), ("sivi", 0o644)] {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in &expected {
            let (entry, mode) = if name == "sivi" {
                (path, permissions)
            } else {
                (name.as_str(), member_mode(target, name).unwrap())
            };
            let options = SimpleFileOptions::DEFAULT
                .system(zip::System::Unix)
                .unix_permissions(mode);
            writer.start_file(entry, options).unwrap();
            writer.write_all(data).unwrap();
        }
        let bad = writer.finish().unwrap().into_inner();
        let result = unpack(target, &bad, &expected);
        assert!(matches!(result, Err(e) if e.to_string().contains("sivi")));
    }
}

#[test]
fn corrupt_payloads_and_conflicting_local_names_invalidate_the_archive() {
    use std::io::Cursor;
    use xtask::dist::{encode, unpack};
    for target in Target::ALL {
        let expected = sample_entries(target).unwrap();
        let bytes = encode(target, &expected).unwrap();
        let directory = unpack(target, &bytes, &expected).unwrap();
        let name = target.executable_name();
        assert_eq!(
            xtask::fs::read(&directory.path().join(name)).unwrap(),
            expected[name]
        );

        let mut archive = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        let entry = archive.by_name(name).unwrap();
        let start = usize::try_from(entry.data_start().unwrap()).unwrap();
        let header = usize::try_from(entry.header_start()).unwrap();
        let mut corrupt = bytes.clone();
        corrupt[start] ^= 0xff;
        unpack(target, &corrupt, &expected).unwrap_err();
        let mut local_name = bytes.clone();
        let offset = local_name[header..start]
            .windows(name.len())
            .position(|word| word == name.as_bytes())
            .unwrap();
        local_name[header + offset] = b'x';
        unpack(target, &local_name, &expected).unwrap_err();
    }
}

#[test]
fn archive_entries_require_the_executable_and_each_kind_of_license() {
    use std::collections::BTreeMap;
    use xtask::dist::archive_files;
    let licenses = BTreeMap::from([
        ("LICENSE-APACHE".to_owned(), "Apache".to_owned()),
        ("LICENSE-MIT".to_owned(), "MIT".to_owned()),
        ("themes/code/LICENSE".to_owned(), "colors".to_owned()),
        ("fonts/Face-OFL.txt".to_owned(), "font".to_owned()),
    ]);
    let target = Target::WindowsX64;
    let check = |documents| archive_files(target, vec![1, 2], documents, "credits".to_owned());
    let entries = check(licenses.clone()).unwrap();
    assert_eq!(entries.len(), 6);
    assert_eq!(entries["sivi.exe"], [1, 2]);
    assert_eq!(entries["THIRD-PARTY-NOTICES.txt"], b"credits");
    for (name, text) in &licenses {
        assert_eq!(entries[name], text.as_bytes());
        let mut missing = licenses.clone();
        missing.remove(name);
        check(missing).unwrap_err();
    }
    for name in [
        "fonts/FACE-OFL.txt",
        "sivi.exe",
        "THIRD-PARTY-NOTICES.txt",
        "../data",
    ] {
        let mut invalid = licenses.clone();
        invalid.insert(name.to_owned(), "text".to_owned());
        check(invalid).unwrap_err();
    }
    archive_files(target, Vec::new(), licenses.clone(), "credits".to_owned()).unwrap_err();
    archive_files(target, vec![1], licenses, " ".to_owned()).unwrap_err();
}

#[test]
fn only_the_archive_task_depends_on_the_zip_writer() {
    use serde::Deserialize;
    use xtask::fs;

    #[derive(Deserialize)]
    struct Lock {
        package: Vec<Entry>,
    }

    #[derive(Deserialize)]
    struct Entry {
        name: String,
        #[serde(default)]
        dependencies: Vec<String>,
    }

    let root = xtask::root().unwrap();
    let lock: Lock =
        toml::from_str(&fs::read_to_string(&root.join("Cargo.lock")).unwrap()).unwrap();
    let users = lock
        .package
        .iter()
        .filter(|p| {
            p.dependencies
                .iter()
                .any(|dep| dep.split_whitespace().next() == Some("zip"))
        })
        .map(|package| package.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(users, ["xtask"]);
    let task = lock.package.iter().find(|p| p.name == "xtask").unwrap();
    assert!(
        task.dependencies
            .iter()
            .any(|dep| dep.split_whitespace().next() == Some("memchr"))
    );

    let manifest = fs::read_to_string(&root.join("xtask/Cargo.toml")).unwrap();
    let parsed: toml::Table = toml::from_str(&manifest).unwrap();
    let writer = &parsed["dependencies"]["zip"];
    assert_eq!(writer["default-features"].as_bool(), Some(false));
    let features = writer["features"].as_array().unwrap();
    assert_eq!(features.len(), 1);
    assert_eq!(features[0].as_str(), Some("deflate-flate2-zlib-rs"));
}

#[test]
fn checksums_describe_the_saved_bytes_and_the_destination_must_be_fresh() {
    use xtask::{dist::write_outputs, fonts, fs};
    let workspace = tempfile::tempdir().unwrap();
    let archive = b"archive bytes";
    let inventory = "inventory\n";
    let fixture = fonts::digest(b"fixture");
    for target in Target::ALL {
        let output = workspace.path().join(target.triple());
        let write =
            |bytes: &[u8], digest: &str| write_outputs(&output, target, (bytes, inventory), digest);
        write(archive, "invalid").unwrap_err();
        write(b"", &fixture).unwrap_err();
        assert_eq!(fs::kind(&output).unwrap(), None);
        write(archive, &fixture).unwrap();
        write(b"other", &fixture).unwrap_err();
        let stem = format!("sivi-{}-{target}", env!("CARGO_PKG_VERSION"));
        let zip = format!("{stem}.zip");
        let report = format!("{stem}.cdx.json");
        let checksum = fonts::digest(archive);
        let identity = fonts::digest(inventory.as_bytes());
        let expected = format!("{checksum}  {zip}\n{identity}  {report}\n");
        let read = |file: &str| fs::read_to_string(&output.join(file)).unwrap();
        assert_eq!(read(&zip).as_bytes(), archive);
        assert_eq!(read(&report), inventory);
        assert_eq!(read("SHA256SUMS"), expected);
        assert_eq!(read("fixture.sha256"), format!("{fixture}\n"));
        assert_eq!(fs::entries(&output).unwrap().len(), 4);
    }
}

#[test]
fn an_occupied_or_redirected_destination_stops_packaging_before_the_build() {
    use xtask::{dist::destination, fs};
    let checkout = tempfile::tempdir().unwrap();
    let root = checkout.path();
    let target = Target::LinuxArm;
    let output = destination(root, target).unwrap();
    assert_eq!(output, root.join("target/dist").join(target.triple()));
    assert_eq!(fs::kind(&output).unwrap(), None);
    fs::create_fresh(&output).unwrap();
    let again = destination(root, target);
    assert!(matches!(again, Err(e) if e.to_string().contains("exists")));
    destination(root, Target::LinuxX64).unwrap();
    #[cfg(unix)]
    {
        let other = tempfile::tempdir().unwrap();
        let nested = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(other.path(), nested.path().join("target")).unwrap();
        destination(nested.path(), target).unwrap_err();
        assert_eq!(
            fs::entries(other.path()).unwrap(),
            Vec::<std::path::PathBuf>::new()
        );
    }
}

#[test]
fn only_linux_uses_readelf_and_rejects_the_dynamic_test_executable() {
    use xtask::dist::verify_linkage;
    let directory = tempfile::tempdir().unwrap();
    let absent = directory.path().join("missing executable");
    for target in [Target::MacArm, Target::WindowsX64] {
        verify_linkage(target, &absent).unwrap();
    }
    for target in [Target::LinuxArm, Target::LinuxX64] {
        let failure = verify_linkage(target, &absent);
        assert!(matches!(failure, Err(e) if e.to_string().contains("readelf")));
    }
    if cfg!(all(
        target_os = "linux",
        target_env = "gnu",
        any(target_arch = "aarch64", target_arch = "x86_64"),
        not(target_feature = "crt-static")
    )) {
        let native = Target::for_host("linux", std::env::consts::ARCH).unwrap();
        let result = verify_linkage(native, &std::env::current_exe().unwrap());
        assert!(matches!(result, Err(e) if e.to_string().contains("without an interpreter")));
    }
}

#[test]
fn the_extracted_compiler_must_report_its_version_and_repeat_the_pdf() {
    use xtask::{dist::fixture_digest, fonts};
    let version = format!("sivi {}\n", env!("CARGO_PKG_VERSION"));
    let document = b"%PDF-1.7\n1 0 obj\n<<>>\nendobj\n%%EOF\n";
    let changed = b"%PDF-1.7\n2 0 obj\n<<>>\nendobj\n%%EOF\n";
    let digest = fixture_digest(&version, document, document).unwrap();
    assert_eq!(digest, fonts::digest(document));
    for invalid in ["", "sivi", "sivi 999.0.0", "another 0.0.0"] {
        let result = fixture_digest(invalid, document, document);
        assert!(matches!(result, Err(e) if e.to_string().contains("version")));
    }
    for malformed in [b"".as_slice(), b"%PDF-1.7", b"%%EOF\n"] {
        fixture_digest(&version, malformed, malformed).unwrap_err();
    }
    let result = fixture_digest(&version, document, changed);
    assert!(matches!(result, Err(e) if e.to_string().contains("different")));
}

#[test]
fn the_archive_check_requires_the_fixture_and_a_working_compiler() {
    use std::path::Path;
    use xtask::dist::check_executable;

    let empty = tempfile::tempdir().unwrap();
    let compiler = Path::new(env!("CARGO_BIN_EXE_xtask"));
    let missing = check_executable(empty.path(), compiler);
    assert!(matches!(missing, Err(e) if e.to_string().contains("pass-basic")));
    let root = xtask::root().unwrap();
    let incompatible = check_executable(&root, compiler);
    assert!(matches!(incompatible, Err(e) if e.to_string().contains("--version")));
    let absent = empty.path().join("absent");
    let unavailable = check_executable(&root, &absent);
    assert!(matches!(unavailable, Err(e) if e.to_string().contains("--version")));
}

#[test]
fn only_known_archive_paths_have_file_permissions() {
    use xtask::dist::member_mode;
    for target in Target::ALL {
        assert_eq!(
            member_mode(target, target.executable_name()).unwrap(),
            0o755
        );
        for name in [
            "LICENSE-APACHE",
            "LICENSE-MIT",
            "THIRD-PARTY-NOTICES.txt",
            "themes/code/LICENSE",
            "fonts/JetBrainsMono-OFL.txt",
        ] {
            assert_eq!(member_mode(target, name).unwrap(), 0o644);
        }
        let other = if target == Target::WindowsX64 {
            "sivi"
        } else {
            "sivi.exe"
        };
        for bad in [
            other,
            "",
            "..",
            "../sivi",
            "/sivi",
            "C:/sivi",
            "fonts/../sivi",
            "fonts/",
            "fonts/NUL",
            "fonts/face.txt:extra",
            "fonts/Face-OFL.txt.",
            "fonts/a/b-OFL.txt",
            "fonts/a\\b-OFL.txt",
            "fonts/-OFL.txt",
            "fonts/a\0-OFL.txt",
            "themes/LICENSE",
        ] {
            let result = member_mode(target, bad);
            assert!(matches!(result, Err(e) if e.to_string().contains("archive path")));
        }
    }
}
