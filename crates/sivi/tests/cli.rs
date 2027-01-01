//! The command line as a process: the exit statuses, and which stream carries what.

use assert_cmd::Command;
use std::path::Path;

/// The fixtures, relative to the crate, which is the working directory of a test.
const DECKS: &str = "../../fixtures/decks";
const THEMES: &str = "../../fixtures/themes";
const PLAIN_THEME: &str = "../../themes/plain";

const SUCCESS: i32 = 0;
const DIAGNOSTIC: i32 = 1;
const USAGE: i32 = 2;

fn sivi() -> Command {
    let mut command = Command::new(assert_cmd::cargo::cargo_bin("sivi"));
    command.env_remove("SOURCE_DATE_EPOCH").env("NO_COLOR", "1");
    command
}

fn deck(name: &str) -> String {
    format!("{DECKS}/{name}/deck.md")
}

#[test]
fn explain_matches_each_active_entry_and_rejects_every_retired_code() {
    use sivi_core::diagnostic::{Code, Severity};

    let working = tempfile::tempdir().unwrap();
    let catalog = include_str!("../../../docs/diagnostics.md");
    for code in Code::ALL {
        let name = code.as_str();
        let severity = match code.severity() {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        let key = format!(
            "| [{name}](#{}) | {severity} | `{code:?}` | ",
            name.to_ascii_lowercase()
        );
        let meaning = catalog
            .lines()
            .find_map(|line| line.strip_prefix(&key))
            .and_then(|rest| rest.strip_suffix(" |"))
            .unwrap();
        let result = sivi()
            .current_dir(working.path())
            .args(["explain", name])
            .assert();
        let output = result.get_output();
        assert_eq!(output.status.code(), Some(SUCCESS), "{name}");
        assert!(output.stderr.is_empty(), "{name}");
        let expected = format!("{severity} {name}: {meaning}.\n");
        assert_eq!(output.stdout, expected.as_bytes(), "{name}");
    }

    for name in [
        None,
        Some("E0109"),
        Some("E0211"),
        Some("E0405"),
        Some("E0905"),
        Some("W0102"),
        Some("W0501"),
        Some("e0401"),
        Some("E9999"),
        Some("\x1b[2J"),
    ] {
        let result = sivi()
            .current_dir(working.path())
            .arg("explain")
            .args(name)
            .assert()
            .code(USAGE);
        let output = result.get_output();
        assert!(output.stdout.is_empty(), "{name:?}");
        assert!(!output.stderr.is_empty(), "{name:?}");
        assert!(!output.stderr.contains(&b'\x1b'), "{name:?}");
    }
}

#[test]
fn a_passing_check_is_silent_and_a_failing_one_names_its_code_on_standard_error() {
    let passed = sivi()
        .args(["check", &deck("pass-basic")])
        .assert()
        .code(SUCCESS);
    let silent = passed.get_output();
    assert_eq!(silent.stdout, Vec::<u8>::new());
    assert_eq!(silent.stderr, Vec::<u8>::new());
    let failed = sivi()
        .args(["check", &deck("fail-overflow-body")])
        .assert()
        .code(DIAGNOSTIC);
    let refused = failed.get_output();
    assert_eq!(refused.stdout, Vec::<u8>::new());
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(stderr.contains("error[E0401]"), "{stderr}");
    assert!(
        stderr.contains("fail-overflow-body/deck.md:9:1"),
        "{stderr}"
    );
}

#[test]
fn a_failed_pdf_write_reports_an_environment_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("absent/report.pdf");
    for format in ["human", "json"] {
        let checked = sivi()
            .args(["build", &deck("pass-basic"), "--format", format, "-o"])
            .arg(&path)
            .assert();
        let result = checked.get_output();
        assert_eq!(result.status.code(), Some(4));
        assert_eq!(sivi::io::entries(dir.path()).unwrap().len(), 0);
        if format == "json" {
            assert_eq!(result.stderr, Vec::<u8>::new());
            let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
            assert_eq!(report["diagnostics"][0]["code"], "E0701");
            assert_eq!(report["output"], serde_json::Value::Null);
        } else {
            assert_eq!(result.stdout, Vec::<u8>::new());
            assert!(String::from_utf8_lossy(&result.stderr).contains("error[E0701]"));
        }
    }
}

#[test]
fn a_deck_read_failure_names_the_path_and_keeps_the_previous_pdf() {
    let dir = tempfile::tempdir().unwrap();
    let absent = dir.path().join("missing.md");
    let previous = dir.path().join("saved.pdf");
    let large = dir.path().join("large.md");
    let mut disk = sivi::publish::Disk::default();
    sivi::publish::publish(&mut disk, &previous, b"earlier PDF").unwrap();
    let over = usize::try_from(sivi::io::MAX_READ).unwrap() + 1;
    sivi::publish::publish(&mut disk, &large, &vec![b'x'; over]).unwrap();
    for (deck, code, status) in [
        (absent.as_path(), "E0111", USAGE),
        (dir.path(), "E0112", 4),
        (large.as_path(), "E0110", DIAGNOSTIC),
    ] {
        let checked = sivi()
            .args(["build", "--format", "json"])
            .arg(deck)
            .arg("-o")
            .arg(&previous)
            .assert();
        let output = checked.get_output();
        assert_eq!(output.status.code(), Some(status));
        assert_eq!(output.stderr, Vec::<u8>::new());
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let path = sivi::io::path_label(deck);
        assert_eq!(report["deck"], path);
        assert_eq!(report["diagnostics"].as_array().unwrap().len(), 1);
        let problem = &report["diagnostics"][0];
        assert_eq!(problem["code"], code);
        assert!(problem["message"].as_str().unwrap().contains(&path));
        assert_eq!(report["output"], serde_json::Value::Null);
        assert_eq!(sivi::io::read(&previous).unwrap(), b"earlier PDF");
    }
}

#[test]
fn a_missing_deck_and_a_bad_epoch_are_usage_errors() {
    let missing = sivi()
        .args(["check", &deck("nowhere")])
        .assert()
        .code(USAGE);
    let stderr = String::from_utf8_lossy(&missing.get_output().stderr);
    assert!(stderr.contains("error[E0111]"), "{stderr}");
    assert!(stderr.contains("nowhere/deck.md"), "{stderr}");
    let epoch = sivi()
        .env("SOURCE_DATE_EPOCH", "soon")
        .args(["check", &deck("pass-basic")])
        .assert()
        .code(USAGE);
    let epoch_stderr = String::from_utf8_lossy(&epoch.get_output().stderr);
    assert!(epoch_stderr.contains("SOURCE_DATE_EPOCH"), "{epoch_stderr}");
}

#[test]
fn each_command_rejects_a_bad_timestamp_before_starting_a_build() {
    for value in ["soon", "-1", "253402300800"] {
        let refusal = |command: &str| {
            let mut process = sivi();
            process
                .env("SOURCE_DATE_EPOCH", value)
                .args([command, &deck("pass-basic")]);
            if command == "build" {
                process.args(["-o", "-"]);
            }
            let run = process.assert().code(USAGE).stdout("");
            String::from_utf8_lossy(&run.get_output().stderr).into_owned()
        };
        let check = refusal("check");
        assert!(check.contains("SOURCE_DATE_EPOCH"), "{check}");
        assert_eq!(refusal("build"), check);
        assert_eq!(refusal("ui"), check);
    }
}

#[test]
fn the_first_invalid_byte_follows_a_multibyte_character() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("deck.md");
    let mut raw = "A\r\n海\r海".as_bytes().to_vec();
    raw.push(0xff);
    sivi::publish::publish(&mut sivi::publish::Disk::default(), &file, &raw).unwrap();
    let run = sivi()
        .args(["check", "--format", "json"])
        .arg(&file)
        .assert()
        .code(DIAGNOSTIC);
    let report: serde_json::Value = serde_json::from_slice(&run.get_output().stdout).unwrap();
    let error = &report["diagnostics"][0];
    assert_eq!(error["code"], "E0101");
    let span = &error["spans"][0];
    assert_eq!(span["start"], serde_json::json!({"line": 3, "column": 4}));
    assert_eq!(span["end"], span["start"]);
    assert!(span["text"].as_str().unwrap().ends_with("offset 10"));
    let terminal = sivi().arg("check").arg(&file).assert().code(DIAGNOSTIC);
    let text = String::from_utf8_lossy(&terminal.get_output().stderr);
    assert!(text.contains("deck.md:3:2"), "{text}");
    assert!(text.contains("3 | 海\u{fffd}"), "{text}");
}

#[test]
fn the_terminal_and_json_both_point_to_the_id_after_a_code_fence() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("deck.md");
    let source = "---\r\nlang: ja\rdefault_master: blank\n---\r~~~\n\t円\r\n---\r~~~\r\n\r---\nid: Upper\r---\n二";
    sivi::publish::publish(
        &mut sivi::publish::Disk::default(),
        &file,
        source.as_bytes(),
    )
    .unwrap();
    let run = sivi()
        .args(["check", "--format", "json"])
        .arg(&file)
        .assert()
        .code(DIAGNOSTIC);
    let report: serde_json::Value = serde_json::from_slice(&run.get_output().stdout).unwrap();
    let error = &report["diagnostics"][0];
    assert_eq!(error["code"], "E0105");
    let span = &error["spans"][0];
    assert_eq!(span["start"], serde_json::json!({"line": 11, "column": 5}));
    assert_eq!(span["end"], serde_json::json!({"line": 11, "column": 9}));
    let terminal = sivi().arg("check").arg(&file).assert().code(DIAGNOSTIC);
    let text = String::from_utf8_lossy(&terminal.get_output().stderr);
    assert!(text.contains("deck.md:11:5"), "{text}");
    assert!(text.contains("11 | id: Upper"), "{text}");
}

#[test]
fn the_json_document_goes_to_standard_output_alone() {
    let run = sivi()
        .args(["check", "--format", "json", &deck("fail-capacity")])
        .assert()
        .code(DIAGNOSTIC);
    let output = run.get_output();
    assert_eq!(output.stderr, Vec::<u8>::new());
    let document: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(document["format"], "sivi.diagnostics");
    assert_eq!(document["diagnostics"][0]["code"], "E0306");
    assert_eq!(document["output"], serde_json::Value::Null);
}

#[test]
fn a_build_publishes_the_pdf_or_streams_it_and_never_both_documents() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out.pdf");
    let built = sivi()
        .args(["build", &deck("pass-basic"), "-o"])
        .arg(&output)
        .assert()
        .code(SUCCESS);
    assert_eq!(built.get_output().stdout, Vec::<u8>::new());
    let bytes = sivi::io::read(&output).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    let streamed = sivi()
        .args(["build", &deck("pass-basic"), "-o", "-"])
        .assert()
        .code(SUCCESS);
    assert!(streamed.get_output().stdout.starts_with(b"%PDF-"));
    let both = sivi()
        .args(["build", &deck("pass-basic"), "-o", "-", "--format", "json"])
        .assert()
        .code(USAGE);
    let stderr = String::from_utf8_lossy(&both.get_output().stderr);
    assert!(stderr.contains("standard output"), "{stderr}");
}

#[test]
fn a_warning_passes_unless_warnings_are_denied() {
    let warned = sivi()
        .args(["check", &deck("warn-head")])
        .assert()
        .code(SUCCESS);
    let stderr = String::from_utf8_lossy(&warned.get_output().stderr);
    assert!(stderr.contains("warning[W0106]"), "{stderr}");
    sivi()
        .args(["check", "--deny-warnings", &deck("warn-head")])
        .assert()
        .code(DIAGNOSTIC);
}

#[test]
fn only_the_convergence_summary_earns_the_internal_exit_status() {
    use sivi::cli::{INTERNAL_EXIT_CODE, exit_code};
    use sivi_core::diagnostic::{Code, Diagnostic};
    use sivi_typst::{SiviWorld, compile};

    let source = "#context if query(<flip>).len() == 0 [#metadata(1)<flip>]";
    let world = SiviWorld::new(source, Vec::new(), Vec::new()).unwrap();
    let compiled = compile(&world).unwrap();
    let diagnostics: Vec<_> = compiled
        .warnings
        .iter()
        .map(|warning| Diagnostic::typst_warning(&warning.message, &warning.hints))
        .collect();

    let (summary, details) = diagnostics.split_first().unwrap();
    assert!(summary.message.contains("did not converge"));
    assert_eq!(summary.code, Code::TypstCompile);
    assert!(summary.helps.iter().any(|text| text.contains("report")));
    assert_eq!(details.len(), 1);
    assert!(details.iter().all(|d| d.code == Code::TypstWarning));
    for (diagnostic, warning) in diagnostics.iter().zip(&compiled.warnings) {
        assert_eq!(diagnostic.message, warning.message);
        assert_eq!(diagnostic.notes, warning.hints);
    }
    for deny in [false, true] {
        assert_eq!(exit_code(&diagnostics, deny), INTERNAL_EXIT_CODE);
    }
}

#[test]
fn a_typst_warning_keeps_the_page_and_its_compiler_hints() {
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("pier.svg");
    let file = dir.path().join("deck.md");
    let mut disk = sivi::publish::Disk::default();
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="30" height="20"><rect width="15" height="20"/><foreignObject width="20" height="10"/></svg>"#;
    sivi::publish::publish(&mut disk, &image, svg).unwrap();
    let source = b"---\ntheme: plain\ndefault_master: figure\ntitle: Piers\nlang: en\n---\nid: warning\n---\n# Crossing\n\n![Shore](pier.svg)\n";
    sivi::publish::publish(&mut disk, &file, source).unwrap();

    for (deny, status) in [(false, SUCCESS), (true, DIAGNOSTIC)] {
        let mut command = sivi();
        command.args(["check", "--format", "json"]).arg(&file);
        if deny {
            command.arg("--deny-warnings");
        }
        let checked = command.assert();
        assert_eq!(checked.get_output().status.code(), Some(status));
        let report: serde_json::Value =
            serde_json::from_slice(&checked.get_output().stdout).unwrap();
        assert_eq!(report["output"]["pages"], 1);
        let warnings = report["diagnostics"].as_array().unwrap();
        assert_eq!(warnings.len(), 1);
        let warning = warnings.first().unwrap();
        assert_eq!(warning["code"], "W0901");
        assert_eq!(warning["severity"], "warning");
        assert_eq!(warning["message"], "image contains foreign object");
        let notes = warning["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 2);
        assert!(
            notes
                .first()
                .unwrap()
                .as_str()
                .unwrap()
                .contains("objects might render incorrectly")
        );
        assert_eq!(warning["helps"], serde_json::json!([]));
    }
}

#[test]
fn the_theme_listing_names_every_carried_theme_with_its_masters() {
    let listed = sivi().args(["theme", "list"]).assert().code(SUCCESS);
    let stdout = String::from_utf8_lossy(&listed.get_output().stdout);
    for name in ["plain", "blank", "editorial", "studio"] {
        assert!(stdout.contains(&format!("{name} ")), "{stdout}");
    }
    assert!(
        stdout.contains("masters: title, section, bullets,"),
        "{stdout}"
    );
    let json = sivi()
        .args(["theme", "list", "--format", "json"])
        .assert()
        .code(SUCCESS);
    let document = String::from_utf8_lossy(&json.get_output().stdout);
    assert!(
        document.starts_with("{\"format\":\"sivi.themes\","),
        "{document}"
    );
    assert!(document.contains("\"name\":\"studio\""), "{document}");
    assert!(document.contains("\"statement\"]"), "{document}");
}

#[test]
fn the_interface_refuses_a_terminal_it_cannot_take_and_a_directory_without_one_deck() {
    let without_terminal = sivi()
        .args(["ui", &deck("pass-basic")])
        .assert()
        .code(USAGE);
    let stderr = String::from_utf8_lossy(&without_terminal.get_output().stderr);
    assert!(
        stderr.starts_with("error: the terminal cannot be taken"),
        "{stderr}"
    );
    let no_deck = sivi().current_dir(DECKS).arg("ui").assert().code(USAGE);
    let refusal = String::from_utf8_lossy(&no_deck.get_output().stderr);
    assert!(refusal.starts_with("error: name the deck"), "{refusal}");
}

#[test]
fn theme_show_matches_theme_check_and_withholds_rejected_settings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("theme.toml");
    let mut disk = sivi::publish::Disk::default();
    let extra = "red = '#ff0000'\ngreen = '#00ff00'\nblue = '#0000ff'\nyellow = '#ffff00'\nmagenta = '#ff00ff'";
    for (source, deny, code, status) in [
        (extra, false, "W0503", SUCCESS),
        (extra, true, "W0503", DIAGNOSTIC),
        ("accent = 1", false, "E0502", DIAGNOSTIC),
    ] {
        let text = format!("schema = 1\nextends = 'plain'\n[colors]\n{source}\n");
        sivi::publish::publish(&mut disk, &path, text.as_bytes()).unwrap();
        let mut check = sivi();
        let mut show = sivi();
        for (command, action) in [(&mut check, "check"), (&mut show, "show")] {
            command.args(["theme", action]).arg(dir.path());
            if deny {
                command.arg("--deny-warnings");
            }
        }
        let expected = check.assert().code(status);
        let human = show.assert().code(status);
        assert_eq!(expected.get_output().stderr, human.get_output().stderr);
        assert_eq!(human.get_output().stdout.is_empty(), status != SUCCESS);
        let json = |command: &mut Command| -> serde_json::Value {
            let output = command.args(["--format", "json"]).assert().code(status);
            assert_eq!(output.get_output().stderr, Vec::<u8>::new());
            serde_json::from_slice(&output.get_output().stdout).unwrap()
        };
        let report = json(&mut show);
        assert_eq!(report["diagnostics"], json(&mut check)["diagnostics"]);
        assert_eq!(report["diagnostics"][0]["code"], code);
        let rows = report["settings"].as_array().unwrap();
        assert_eq!(rows.is_empty(), status != SUCCESS);
        if status == SUCCESS {
            let child = rows
                .iter()
                .find(|item| item["path"] == "colors.red")
                .unwrap();
            assert_eq!(child["file"], sivi::io::path_label(&path));
            assert_eq!(child["start"], serde_json::json!({"line":4,"column":7}));
            let inherited = rows
                .iter()
                .find(|item| item["path"] == "colors.paper")
                .unwrap();
            assert_eq!(inherited["file"], "plain");
        }
    }
}

#[test]
fn a_decoration_accepts_only_the_fields_for_its_kind() {
    use serde_json::{Value, json};
    let schema: Value =
        serde_json::from_str(include_str!("../../../docs/schema/theme-1.json")).unwrap();
    let item = &schema["definitions"]["decor"];
    let branches = item["oneOf"].as_array();
    assert_eq!(
        branches.map(Vec::len),
        Some(4),
        "one branch per decoration kind"
    );
    let choices = branches.unwrap();
    assert_eq!(item["type"], "object");
    for (kind, required, optional) in [
        ("rect", &["color"][..], &[][..]),
        ("image", &["path"], &[]),
        ("page_number", &["text"], &["align", "format"]),
        ("field", &["text", "field"], &["align"]),
    ] {
        let branch = choices
            .iter()
            .find(|b| b["properties"]["kind"]["const"] == kind)
            .unwrap();
        assert_eq!(branch["additionalProperties"], false);
        let mut keys = vec!["kind", "region"];
        keys.extend_from_slice(required);
        let required_keys = branch["required"].as_array().unwrap();
        assert_eq!(required_keys.len(), keys.len());
        assert!(keys.iter().all(|key| required_keys.contains(&json!(key))));
        keys.extend_from_slice(optional);
        let properties = branch["properties"].as_object().unwrap();
        assert_eq!(properties.len(), keys.len());
        assert!(keys.iter().all(|key| properties.contains_key(*key)));
        assert_eq!(properties["region"]["$ref"], "#/definitions/region");
    }
    let dir = tempfile::tempdir().unwrap();
    let child = "schema=1\nextends='plain'\n[[masters.title.decor]]\nkind='rect'\nregion={x='0pt',y='0pt',width='10pt',height='10pt'}\ncolor='accent'\npath='unused.svg'\n";
    let file = dir.path().join("theme.toml");
    let mut disk = sivi::publish::Disk::default();
    sivi::publish::publish(&mut disk, &file, child.as_bytes()).unwrap();
    let run = sivi()
        .args(["theme", "show"])
        .arg(dir.path())
        .args(["--format", "json"])
        .assert()
        .code(DIAGNOSTIC);
    let report: Value = serde_json::from_slice(&run.get_output().stdout).unwrap();
    assert_eq!(report["settings"], json!([]));
    let errors = report["diagnostics"].as_array().unwrap();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0]["code"], "E0502");
    let span = &errors[0]["spans"][0];
    assert_eq!(span["start"], json!({"line":7,"column":1}));
    assert_eq!(span["end"], json!({"line":7,"column":4}));
}

#[test]
fn a_theme_error_keeps_the_filename_and_the_original_line() {
    let dir = tempfile::tempdir().unwrap();
    let theme = dir.path().join("theme.toml");
    let file = dir.path().join("deck.md");
    let mut disk = sivi::publish::Disk::default();
    let source = "schema = 1\n\n\"海\" = 0\n";
    sivi::publish::publish(&mut disk, &theme, source.as_bytes()).unwrap();
    let deck = b"---\nlang: en\ndefault_master: blank\n---\n<div>Harbor</div>\n";
    sivi::publish::publish(&mut disk, &file, deck).unwrap();

    let mut commands = [sivi(), sivi()];
    commands[0].args(["theme", "check"]).arg(dir.path());
    commands[1]
        .args(["check", "--theme"])
        .arg(dir.path())
        .arg(&file);
    for (index, mut command) in commands.into_iter().enumerate() {
        let human = command.assert().code(DIAGNOSTIC);
        let text = String::from_utf8_lossy(&human.get_output().stderr);
        assert!(text.contains("theme.toml:3:1"));
        assert!(text.contains("3 | \"海\" = 0"));
        assert_eq!(text.contains("5 | <div>Harbor</div>"), index == 1);
        let run = command.args(["--format", "json"]).assert().code(DIAGNOSTIC);
        let report: serde_json::Value = serde_json::from_slice(&run.get_output().stdout).unwrap();
        let error = &report["diagnostics"][index];
        assert_eq!(error["code"], "E0502");
        assert_eq!(error["spans"][0]["file"], sivi::io::path_label(&theme));
        assert_eq!(error["spans"][0]["start"]["line"], 3);
    }
}

#[test]
fn slot_errors_in_the_terminal_and_json_share_the_theme_source() {
    let dir = tempfile::tempdir().unwrap();
    let theme = dir.path().join("theme.toml");
    let output = dir.path().join("refused.pdf");
    let input = include_str!("../../../fuzz/corpus/theme_toml/minimal.toml");
    let (head, _) = input.rsplit_once("text = ").unwrap();
    let source = format!("{head}text = \"海\"\n").replace('\n', "\r\n");
    sivi::publish::publish(
        &mut sivi::publish::Disk::default(),
        &theme,
        source.as_bytes(),
    )
    .unwrap();

    let mut commands = [sivi(), sivi(), sivi()];
    commands[0].args(["theme", "check"]).arg(dir.path());
    commands[1]
        .args(["check", &deck("pass-basic"), "--theme"])
        .arg(dir.path());
    commands[2]
        .args(["build", &deck("pass-basic"), "--theme"])
        .arg(dir.path())
        .arg("-o")
        .arg(&output);
    for mut command in commands {
        let human = command.assert().code(DIAGNOSTIC);
        let text = String::from_utf8_lossy(&human.get_output().stderr);
        assert!(text.contains("theme.toml:63:8"), "{text}");
        assert!(text.contains("63 | text = \"海\""), "{text}");
        let run = command.args(["--format", "json"]).assert().code(DIAGNOSTIC);
        let report: serde_json::Value = serde_json::from_slice(&run.get_output().stdout).unwrap();
        let errors = report["diagnostics"].as_array().unwrap();
        assert_eq!(errors.len(), 1, "{report}");
        assert_eq!(errors[0]["code"], "E0503");
        let span = &errors[0]["spans"][0];
        assert_eq!(span["file"], sivi::io::path_label(&theme));
        assert_eq!(span["start"]["line"], 63);
        assert_eq!(span["start"]["column"], 8);
        assert_eq!(span["end"]["line"], 63);
        assert_eq!(span["end"]["column"], 12);
    }
    assert!(!sivi::io::is_file(&output).unwrap());
}

#[test]
fn a_theme_check_judges_the_built_in_theme_a_directory_and_a_broken_one() {
    for name in ["plain", "blank", "editorial", "studio"] {
        sivi().args(["theme", "check", name]).assert().code(SUCCESS);
    }
    sivi()
        .args(["theme", "check", PLAIN_THEME])
        .assert()
        .code(SUCCESS);
    let overlap = Path::new(THEMES).join("overlap");
    let refused = sivi()
        .args(["theme", "check"])
        .arg(&overlap)
        .assert()
        .code(DIAGNOSTIC);
    let stderr = String::from_utf8_lossy(&refused.get_output().stderr);
    assert!(stderr.contains("error[E0505]"), "{stderr}");
}

#[test]
fn a_ninth_slot_stops_the_theme_before_the_binder_sees_the_deck() {
    use sivi_core::slot_rules::MAX_SLOTS;

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("deck.md");
    let paragraphs = "A paragraph.\n\n".repeat(MAX_SLOTS.saturating_add(1));
    let source = format!("---\nlang: en\ntitle: Rows\ndefault_master: rows\n---\n{paragraphs}");
    let mut disk = sivi::publish::Disk::default();
    sivi::publish::publish(&mut disk, &file, source.as_bytes()).unwrap();
    let theme = Path::new(THEMES).join("ninth-slot");
    let mut commands = [sivi(), sivi()];
    commands[0].args(["theme", "check"]).arg(&theme);
    commands[1]
        .args(["check", "--theme"])
        .arg(&theme)
        .arg(&file);
    for mut command in commands {
        let run = command.args(["--format", "json"]).assert().code(DIAGNOSTIC);
        let report: serde_json::Value = serde_json::from_slice(&run.get_output().stdout).unwrap();
        let errors = report["diagnostics"].as_array().unwrap();
        assert_eq!(errors.len(), 1, "{report}");
        assert_eq!(errors[0]["code"], "E0110");
    }
}

#[test]
fn a_child_can_reset_table_lengths_while_a_complete_theme_needs_points() {
    use serde_json::{Value, json};
    let schema: Value =
        serde_json::from_str(include_str!("../../../docs/schema/theme-1.json")).unwrap();
    let complete = &schema["else"]["properties"]["tables"];
    let props = &schema["properties"]["tables"]["properties"];
    assert_eq!(
        complete["required"],
        json!(["text", "header_weight", "rule", "padding"])
    );
    assert!(schema["properties"]["tables"].get("required").is_none());
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("theme.toml");
    let mut disk = sivi::publish::Disk::default();
    for key in ["gutter", "rule_width"] {
        let length = json!({"$ref":"#/definitions/length"});
        assert_eq!(complete["properties"][key], length);
        assert_eq!(props[key], json!({"anyOf":[{"const":"none"},length]}));
        for (value, ok) in [
            ("0pt", true),
            ("1.125pt", true),
            ("none", true),
            ("1.0001pt", false),
            ("1em", false),
        ] {
            let text =
                format!("schema = 1\r\nextends = 'plain'\r\n[tables]\r\n{key} = '{value}'\r\n");
            sivi::publish::publish(&mut disk, &file, text.as_bytes()).unwrap();
            let run = sivi()
                .args(["theme", "show"])
                .arg(dir.path())
                .args(["--format", "json"])
                .assert()
                .code(if ok { SUCCESS } else { DIAGNOSTIC });
            let report: Value = serde_json::from_slice(&run.get_output().stdout).unwrap();
            if ok {
                let rows = report["settings"].as_array().unwrap();
                let name = format!("tables.{key}");
                let row = rows.iter().find(|item| item["path"] == name);
                if value == "none" {
                    assert!(row.is_none());
                } else {
                    let chosen = row.unwrap();
                    assert_eq!(chosen["value"], value);
                    assert_eq!(chosen["file"], sivi::io::path_label(&file));
                    assert_eq!(
                        chosen["start"],
                        json!({"line":4,"column":key.len().strict_add(4)})
                    );
                }
            } else {
                let error = &report["diagnostics"][0];
                assert_eq!(error["code"], "E0503");
                assert_eq!(
                    error["spans"][0]["start"],
                    json!({"line":4,"column":key.len().strict_add(4)})
                );
            }
        }
    }
}

#[test]
fn the_cli_and_schema_accept_named_areas_and_complete_column_spans() {
    use serde_json::{Value, json};
    let schema: Value =
        serde_json::from_str(include_str!("../../../docs/schema/theme-1.json")).unwrap();
    let defs = &schema["definitions"];
    let span = &defs["columnSpan"];
    assert_eq!(span["minItems"], 2);
    assert_eq!(span["maxItems"], 2);
    assert_eq!(
        span["items"],
        json!({"$ref":"#/definitions/positiveColumn"})
    );
    assert_eq!(
        defs["slot"]["properties"]["region"],
        json!({"$ref":"#/definitions/slotRegion"})
    );
    assert_eq!(defs["area"]["required"], json!(["columns", "y", "height"]));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("theme.toml");
    let mut disk = sivi::publish::Disk::default();
    for (region, code) in [
        ("'page'", None),
        ("{ area='page',columns=[1,6] }", None),
        ("{ area='page',columns=[7,6] }", Some("E0503")),
        ("{ area='page',columns=[1,2,3] }", Some("E0502")),
        ("{ area='page',columns=[1,2],x='5pt' }", Some("E0502")),
        ("'missing'", Some("E0507")),
    ] {
        let src = format!(
            "schema = 1\r\nextends = 'plain'\r\n[layout.areas.page]\r\ncolumns = [1,12]\r\ny = '0pt'\r\nheight = '100%'\r\n[masters.blank.slots.body]\r\nregion = {region}\r\n"
        );
        sivi::publish::publish(&mut disk, &path, src.as_bytes()).unwrap();
        let run = sivi()
            .args(["theme", "show"])
            .arg(dir.path())
            .args(["--format", "json"])
            .assert()
            .code(if code.is_some() { DIAGNOSTIC } else { SUCCESS });
        let doc: Value = serde_json::from_slice(&run.get_output().stdout).unwrap();
        if let Some(expected) = code {
            let d = &doc["diagnostics"][0];
            assert_eq!(d["code"], expected, "{region}");
            assert_eq!(d["spans"][0]["start"]["line"], 8);
        } else {
            let row = doc["settings"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["path"] == "layout.areas.page.columns")
                .unwrap();
            assert_eq!(row["value"], json!([1, 12]));
            assert_eq!(row["start"], json!({"line":4,"column":11}));
        }
    }
}

#[test]
fn the_cli_and_schema_keep_a_slot_gap_separate_from_the_list_gap() {
    use serde_json::{Value, json};
    let schema: Value =
        serde_json::from_str(include_str!("../../../docs/schema/theme-1.json")).unwrap();
    let defs = &schema["definitions"];
    let measure = json!({"$ref":"#/definitions/measure"});
    assert_eq!(defs["slot"]["properties"]["gap"], measure);
    assert_eq!(
        defs["slotPatch"]["properties"]["gap"],
        json!({"anyOf":[{"const":"none"},{"$ref":"#/definitions/slot/properties/gap"}]})
    );
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("theme.toml");
    let mut disk = sivi::publish::Disk::default();
    for choice in ["6pt", ".25em", "none"] {
        let text = format!(
            "schema = 1\r\nextends = 'plain'\r\n[masters.comparison.slots.left]\r\ngap = '{choice}'\r\n"
        );
        sivi::publish::publish(&mut disk, &file, text.as_bytes()).unwrap();
        let run = sivi()
            .args(["theme", "show"])
            .arg(dir.path())
            .args(["--format", "json"])
            .assert()
            .code(SUCCESS);
        let report: Value = serde_json::from_slice(&run.get_output().stdout).unwrap();
        let rows = report["settings"].as_array().unwrap();
        let setting = |path: &str| rows.iter().find(|entry| entry["path"] == path);
        let gap = setting("masters.comparison.slots.left.gap");
        if choice == "none" {
            assert!(gap.is_none());
        } else {
            let chosen = gap.unwrap();
            assert_eq!(chosen["value"], choice);
            assert_eq!(chosen["file"], sivi::io::path_label(&file));
            assert_eq!(chosen["start"], json!({"line":4,"column":7}));
        }
        assert!(setting("masters.comparison.slots.right.gap").is_none());
        assert_eq!(setting("lists.gap").unwrap()["file"], "plain");
        assert_eq!(
            setting("typography.paragraph_gap").unwrap()["file"],
            "plain"
        );
    }
}

#[test]
fn the_heading_style_belongs_to_a_section_and_records_its_source() {
    use serde_json::{Value, json};
    let schema: Value =
        serde_json::from_str(include_str!("../../../docs/schema/theme-1.json")).unwrap();
    let defs = &schema["definitions"];
    let slot = &defs["slot"];
    let patch = &defs["slotPatch"];
    assert_eq!(
        slot["properties"]["heading_style"],
        json!({"$ref":"#/definitions/styleName"})
    );
    assert_eq!(slot["if"], json!({"required":["heading_style"]}));
    assert_eq!(
        slot["then"],
        json!({"properties":{"binds":{"const":"section"}}})
    );
    assert_eq!(
        patch["properties"]["heading_style"],
        json!({"$ref":"#/definitions/slot/properties/heading_style"})
    );
    assert_eq!(
        patch["if"],
        json!({"required":["heading_style"],"properties":{"heading_style":{"not":{"const":"none"}}}})
    );
    assert_eq!(patch["then"], slot["then"]);

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("theme.toml");
    let mut disk = sivi::publish::Disk::default();
    let setting = "masters.comparison.slots.left.heading_style";
    for choice in ["caption", "none"] {
        let text = format!(
            "schema = 1\r\nextends = 'plain'\r\n[masters.comparison.slots.left]\r\nheading_style = '{choice}'\r\n"
        );
        sivi::publish::publish(&mut disk, &file, text.as_bytes()).unwrap();
        let run = sivi()
            .args(["theme", "show"])
            .arg(dir.path())
            .args(["--format", "json"])
            .assert()
            .code(SUCCESS);
        let report: Value = serde_json::from_slice(&run.get_output().stdout).unwrap();
        let row = report["settings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["path"] == setting);
        if choice == "none" {
            assert!(row.is_none());
        } else {
            assert_eq!(
                row.unwrap(),
                &json!({"path":setting,"file":sivi::io::path_label(&file),"value":choice,"start":{"line":4,"column":17},"end":{"line":4,"column":25}})
            );
        }
    }
}

#[test]
fn the_theme_schema_and_typst_agree_on_list_numbering() {
    use sivi_typst::{SiviWorld, compile};
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../../docs/schema/theme-1.json")).unwrap();
    let ordered = &schema["properties"]["lists"]["properties"]["ordered"];
    assert_eq!(ordered["type"], "string");
    let pattern = ordered["pattern"].as_str().unwrap_or_default();
    let symbols = pattern
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or_default();
    let distinct: std::collections::BTreeSet<_> = symbols.chars().collect();
    assert_eq!(distinct.len(), 28);
    assert_eq!(symbols.chars().count(), distinct.len());
    let mut world = SiviWorld::new("", Vec::new(), Vec::new()).unwrap();
    for c in symbols.chars().chain("02②１漢\u{3b2}?".chars()) {
        let marker = format!("第{c}章");
        let text =
            sivi_theme::PLAIN.replacen("ordered = \"1.\"", &format!("ordered = \"{marker}\""), 1);
        world.replace_source(&format!("#metadata(numbering(\"{marker}\", 1))"));
        let accepted = symbols.contains(c);
        assert_eq!(compile(&world).is_ok(), accepted, "{marker}");
        assert_eq!(sivi_theme::parse(&text).is_ok(), accepted, "{marker}");
    }
    let dir = tempfile::tempdir().unwrap();
    let bad = sivi_theme::PLAIN.replacen("ordered = \"1.\"", "ordered = \"?\"", 1);
    let file = dir.path().join("theme.toml");
    let deck = dir.path().join("items.md");
    let mut disk = sivi::publish::Disk::default();
    sivi::publish::publish(&mut disk, &file, bad.as_bytes()).unwrap();
    sivi::publish::publish(
        &mut disk,
        &deck,
        b"---\nlang: en\ntitle: Ink\ndefault_master: blank\n---\n1. One\n2. Two\n",
    )
    .unwrap();
    let run = sivi()
        .arg("check")
        .arg(deck)
        .arg("--theme")
        .arg(dir.path())
        .args(["--format", "json"])
        .assert()
        .code(DIAGNOSTIC);
    let report: serde_json::Value = serde_json::from_slice(&run.get_output().stdout).unwrap();
    let errors = report["diagnostics"].as_array().unwrap();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0]["code"], "E0503");
    assert_eq!(errors[0]["spans"][0]["file"], sivi::io::path_label(&file));
}

#[test]
fn the_theme_schema_and_reader_agree_on_fonts_code_and_units() {
    use serde_json::{Value, json};

    let schema: Value =
        serde_json::from_str(include_str!("../../../docs/schema/theme-1.json")).unwrap();
    let definitions = &schema["definitions"];
    let code = &schema["properties"]["code"];
    let settings = &code["properties"];
    for props in [
        &definitions["textStyle"]["properties"],
        &definitions["mark"]["properties"],
        settings,
    ] {
        assert_eq!(props["font"]["$ref"], "#/definitions/font");
    }
    let name = json!({"type": "string", "minLength": 1});
    let choices = definitions["font"]["oneOf"].as_array().unwrap();
    assert_eq!(choices.len(), 2);
    assert!(choices.contains(&name));
    assert!(choices.contains(&json!({"type": "array", "minItems": 1, "items": name})));
    assert_eq!(settings["theme"], name);
    assert!(
        !code["required"]
            .as_array()
            .unwrap()
            .contains(&json!("theme"))
    );
    assert_eq!(
        settings["tab_width"],
        json!({"type": "integer", "minimum": 1, "maximum": 16})
    );

    let decimal = r"([0-9]+(\.[0-9]{0,3})?|\.[0-9]{1,3})";
    for (key, unit) in [
        ("length", "pt"),
        ("measure", "(pt|em)"),
        ("along", "(pt|%)"),
    ] {
        assert_eq!(definitions[key]["pattern"], format!("^{decimal}{unit}$"));
    }

    let theme_with_bundled_faces = include_str!("../../../fuzz/corpus/theme_toml/minimal.toml")
        .replace("\"JetBrains Mono\"", "[\"JetBrains Mono\"]")
        .replace("\"BIZ UDPGothic\"", "[\"BIZ UDPGothic\"]")
        .replace("style = \"italic\"", "weight = 700")
        .replace("0.5em", ".5em")
        .replace("padding = \"4pt\"", "padding = \"4.pt\"")
        .replace("[code]", "[code]\ntheme = \"dracula\"");
    let check = |theme: &str| {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("theme.toml");
        let mut disk = sivi::publish::Disk::default();
        sivi::publish::publish(&mut disk, &file, theme.as_bytes()).unwrap();
        sivi()
            .args(["theme", "check"])
            .arg(directory.path())
            .assert()
    };
    check(&theme_with_bundled_faces).code(SUCCESS);
    for (field, invalid, expected) in [
        ("[\"BIZ UDPGothic\"]", "[]", "E0503"),
        (
            "[\"JetBrains Mono\"] }",
            "[\"JetBrains Mono\", 0] }",
            "E0502",
        ),
        ("[\"JetBrains Mono\"]\n", "[\"\"]\n", "E0503"),
        ("\"dracula\"", "42", "E0502"),
        ("\"4.pt\"", "\"pt\"", "E0503"),
        (".5em", ".em", "E0503"),
        ("100%", "%", "E0503"),
        ("tab_width = 2", "tab_width = 17", "E0503"),
    ] {
        let error = check(&theme_with_bundled_faces.replacen(field, invalid, 1)).code(DIAGNOSTIC);
        let text = String::from_utf8_lossy(&error.get_output().stderr);
        assert!(
            text.contains(&format!("error[{expected}]")),
            "{invalid}\n{text}"
        );
    }
}

#[test]
fn the_schema_and_theme_check_agree_on_the_range_of_slot_limits() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../../docs/schema/theme-1.json")).unwrap();
    let slots = &schema["definitions"]["master"]["properties"]["slots"];
    assert_eq!(slots["minProperties"], 1);
    assert_eq!(slots["maxProperties"], sivi_core::slot_rules::MAX_SLOTS);
    let slot = &schema["definitions"]["slot"];
    let properties = &slot["properties"];
    assert_eq!(slot["additionalProperties"], false);
    for key in ["max_lines", "max_items", "max_rows", "max_columns"] {
        assert_eq!(properties.get(key), None, "{key}");
    }
    let template = include_str!("../../../themes/plain/theme.toml");
    let header = "[masters.blank.slots.body]";
    let last = i64::from(u32::MAX);
    for key in ["max_depth", "max_blocks"] {
        let limit = &properties[key];
        assert_eq!(limit["type"], "integer", "{key}");
        assert_eq!(limit["minimum"], 0, "{key}");
        assert_eq!(limit["maximum"], last, "{key}");
        for value in [-1, 0, last, last + 1, i64::MAX] {
            let theme = template.replace(header, &format!("{header}\n{key} = {value}"));
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join("theme.toml");
            let mut disk = sivi::publish::Disk::default();
            sivi::publish::publish(&mut disk, &file, theme.as_bytes()).unwrap();
            let mut check = sivi();
            check.args(["theme", "check"]).arg(dir.path());
            if (0..=last).contains(&value) {
                check.assert().code(SUCCESS);
            } else {
                let error = check.assert().code(DIAGNOSTIC);
                let text = String::from_utf8_lossy(&error.get_output().stderr);
                assert!(text.contains("error[E0502]"), "{key} = {value}\n{text}");
            }
        }
    }
}

#[test]
fn a_child_accepts_a_bundled_parent_and_refuses_a_path() {
    use serde_json::Value;

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("theme.toml");
    let mut disk = sivi::publish::Disk::default();
    let child = include_str!("../../../fuzz/corpus/theme_toml/inherited-accent.toml");
    sivi::publish::publish(&mut disk, &file, child.as_bytes()).unwrap();
    sivi()
        .args(["theme", "check"])
        .arg(dir.path())
        .assert()
        .code(SUCCESS);
    let unknown = child.replace("\"plain\"", "\"../plain\"");
    sivi::publish::publish(&mut disk, &file, unknown.as_bytes()).unwrap();
    let run = sivi()
        .args(["theme", "check"])
        .arg(dir.path())
        .args(["--format", "json"])
        .assert()
        .code(DIAGNOSTIC);
    let report: Value = serde_json::from_slice(&run.get_output().stdout).unwrap();
    let error = &report["diagnostics"][0];
    assert_eq!(error["code"], "E0514");
    assert_eq!(error["spans"][0]["start"]["line"], 2);
}

#[test]
fn a_child_lists_only_bundled_parents_in_the_schema_and_the_reader() {
    use serde_json::{Value, json};

    let schema: Value =
        serde_json::from_str(include_str!("../../../docs/schema/theme-1.json")).unwrap();
    let names = sivi_theme::BUILTINS.map(|b| b.name);
    assert_eq!(schema["properties"]["extends"]["enum"], json!(names));
    assert_eq!(schema["if"]["required"], json!(["extends"]));
    assert_eq!(
        schema["then"]["propertyNames"]["enum"],
        json!([
            "schema",
            "extends",
            "palette",
            "colors",
            "typography",
            "text",
            "tables",
            "layout",
            "masters"
        ])
    );
    let fields = &schema["definitions"]["slot"]["properties"];
    let overrides = &schema["definitions"]["slotPatch"]["properties"];
    let field_names = |object: &Value| {
        object
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>()
    };
    assert_eq!(field_names(overrides), field_names(fields));
    assert_eq!(
        schema["then"]["properties"]["masters"]["additionalProperties"]["anyOf"][1]["$ref"],
        json!("#/definitions/masterPatch")
    );
    assert_eq!(
        schema["else"]["properties"]["masters"]["additionalProperties"]["$ref"],
        json!("#/definitions/master")
    );
    let text = &schema["then"]["properties"]["text"];
    let without_default = &schema["then"]["else"]["properties"]["text"];
    for parent in sivi_theme::BUILTINS {
        let mut styles = json!({});
        for (name, _) in sivi_theme::parse(parent.text).unwrap().text {
            styles[name.as_str()] = json!(true);
        }
        assert_eq!(text["properties"], styles, "{}", parent.name);
        assert_eq!(without_default["properties"], styles, "{}", parent.name);
    }
    assert_eq!(
        text["additionalProperties"]["$ref"],
        "#/definitions/styleFields"
    );
    assert_eq!(
        without_default["additionalProperties"]["required"],
        json!(["font"])
    );
    assert_eq!(
        schema["definitions"]["styleFields"]["required"],
        json!(["size", "weight", "color", "line_height"])
    );
    assert!(schema["definitions"]["textStyle"].get("required").is_none());
    let child = include_str!("../../../fuzz/corpus/theme_toml/inherited-style.toml");
    sivi_theme::parse(child).unwrap();
    assert!(
        schema["else"]["required"]
            .as_array()
            .unwrap()
            .contains(&json!("masters"))
    );
    assert_eq!(
        schema["properties"]["colors"]["propertyNames"]["$ref"],
        "#/definitions/styleName"
    );
}

#[test]
fn the_schema_and_reader_accept_a_child_font_and_locate_a_bad_fallback() {
    use serde_json::{Value, json};
    const CHILD: &str = include_str!("../../../fuzz/corpus/theme_toml/inherited-font.toml");
    let schema: Value =
        serde_json::from_str(include_str!("../../../docs/schema/theme-1.json")).unwrap();
    let font = &schema["properties"]["typography"]["properties"]["font"];
    assert_eq!(font["$ref"], "#/definitions/font");
    assert_eq!(
        schema["then"]["properties"]["typography"]["propertyNames"]["enum"],
        json!(["font"])
    );
    assert_eq!(
        schema["else"]["else"]["properties"]["text"]["additionalProperties"]["required"],
        json!(["font"])
    );
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("theme.toml");
    let mut disk = sivi::publish::Disk::default();
    sivi::publish::publish(&mut disk, &file, CHILD.as_bytes()).unwrap();
    sivi()
        .args(["theme", "check"])
        .arg(dir.path())
        .assert()
        .code(SUCCESS);
    let bad = CHILD.replace("Zen Kaku Gothic New", "");
    assert_ne!(bad, CHILD);
    sivi::publish::publish(&mut disk, &file, bad.as_bytes()).unwrap();
    let run = sivi()
        .args(["theme", "check"])
        .arg(dir.path())
        .args(["--format", "json"])
        .assert()
        .code(DIAGNOSTIC);
    let report: Value = serde_json::from_slice(&run.get_output().stdout).unwrap();
    let error = &report["diagnostics"][0];
    assert_eq!(error["code"], "E0503");
    assert_eq!(error["spans"][0]["start"], json!({"line":5,"column":23}));
}
