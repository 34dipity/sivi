//! The commands of the binary: each turns its arguments into one build or check, renders the result, and decides the exit status.

use crate::args::{Arguments, Command, Environment, Format, Rendering, ThemeCommand};
use crate::build::{self, Outcome, Request, Sink};
use crate::code_themes;
use crate::library;
use crate::palette;
use crate::render::{self, Sources};
use crate::themes;
use crate::ui;
use sivi_core::calendar;
use sivi_core::diagnostic::{Class, Code, Diagnostic, failure_class};
use sivi_typst::UtcTimestamp;
use std::path::{Path, PathBuf};

/// The exit status of a successful run.
pub const SUCCESS_EXIT_CODE: u8 = 0;
/// The exit status for a content error or a warning under `--deny-warnings`.
pub const DIAGNOSTIC_EXIT_CODE: u8 = 1;
/// The exit status for a command error, including a missing deck.
pub const USAGE_EXIT_CODE: u8 = 2;
/// The exit status of a defect of sivi or of its adapters.
pub const INTERNAL_EXIT_CODE: u8 = 3;
/// The exit status for an environment error.
pub const ENVIRONMENT_EXIT_CODE: u8 = 4;

/// The extension of the default output beside the deck.
const PDF_EXTENSION: &str = "pdf";
/// The output path that means standard output.
const STDOUT_PATH: &str = "-";

/// What a run leaves for the streams and the shell.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Run {
    pub stdout: Vec<u8>,
    pub stderr: String,
    pub code: u8,
}

impl Run {
    fn usage(message: &str) -> Self {
        Self {
            stdout: Vec::new(),
            stderr: format!("error: {message}\n"),
            code: USAGE_EXIT_CODE,
        }
    }
}

/// How one command renders and judges its diagnostics.
#[derive(Clone, Copy, Debug)]
struct Setting<'a> {
    rendering: &'a Rendering,
    environment: &'a Environment,
}

/// Whether a code names a defect of sivi.
#[must_use]
pub fn is_internal(code: Code) -> bool {
    code.class() == Class::Defect
}

/// The exit status a list of diagnostics earns.
#[must_use]
pub fn exit_code(diagnostics: &[Diagnostic], deny_warnings: bool) -> u8 {
    match failure_class(diagnostics, deny_warnings) {
        None => SUCCESS_EXIT_CODE,
        Some(Class::Content) => DIAGNOSTIC_EXIT_CODE,
        Some(Class::Command) => USAGE_EXIT_CODE,
        Some(Class::Environment) => ENVIRONMENT_EXIT_CODE,
        Some(Class::Defect) => INTERNAL_EXIT_CODE,
    }
}

/// The PDF creation date `SOURCE_DATE_EPOCH` fixes, or none when it is unset.
///
/// # Errors
///
/// Returns why the variable's value is not a date the PDF can hold.
pub fn timestamp(environment: &Environment) -> Result<Option<UtcTimestamp>, String> {
    let Some(text) = &environment.source_date_epoch else {
        return Ok(None);
    };
    let seconds: i64 = text.trim().parse().map_err(|_invalid| {
        format!("SOURCE_DATE_EPOCH is `{text}`, not a whole number of seconds")
    })?;
    let civil = calendar::civil(seconds).ok_or_else(|| {
        format!("SOURCE_DATE_EPOCH is {seconds}, outside the dates a PDF can hold")
    })?;
    let year = i32::try_from(civil.year)
        .map_err(|_beyond| format!("SOURCE_DATE_EPOCH names the year {}", civil.year))?;
    Ok(Some(UtcTimestamp {
        year,
        month: civil.month,
        day: civil.day,
        hour: civil.hour,
        minute: civil.minute,
        second: civil.second,
    }))
}

/// Where `build` writes: the given output, `-` for standard output, or `deck.pdf` beside the deck.
#[must_use]
pub fn sink(deck: &Path, output: Option<&Path>) -> Sink {
    match output {
        Some(path) if path.as_os_str() == STDOUT_PATH => Sink::Stdout,
        Some(path) => Sink::File(path.to_path_buf()),
        None => Sink::File(default_output(deck)),
    }
}

/// The default output of a deck, beside it.
#[must_use]
pub fn default_output(deck: &Path) -> PathBuf {
    deck.with_extension(PDF_EXTENSION)
}

fn rendered(
    outcome: &Outcome,
    deck: &Path,
    setting: Setting<'_>,
    rows: Option<&[sivi_theme::Setting]>,
) -> Run {
    let deck_path = crate::io::path_label(deck);
    let sources = Sources {
        deck_path: &deck_path,
        deck_text: &outcome.deck_text,
        theme_label: &outcome.theme_label,
        theme_text: &outcome.theme_text,
    };
    let code = exit_code(&outcome.diagnostics, setting.rendering.deny_warnings);
    let rows = rows.map(|items| {
        if code == SUCCESS_EXIT_CODE {
            items
        } else {
            &[]
        }
    });
    match setting.rendering.format {
        Format::Human => Run {
            stdout: rows.map_or_else(
                || {
                    outcome
                        .product
                        .as_ref()
                        .and_then(|product| product.bytes.clone())
                        .unwrap_or_default()
                },
                |items| render::theme_settings(items, &sources).into_bytes(),
            ),
            stderr: render::human(
                &outcome.diagnostics,
                &sources,
                setting.rendering.color.styled(setting.environment),
            ),
            code,
        },
        Format::Json => Run {
            stdout: rows
                .map_or_else(
                    || render::json(&outcome.diagnostics, &sources, outcome.product.as_ref()),
                    |items| render::theme_json(items, &outcome.diagnostics, &sources),
                )
                .into_bytes(),
            stderr: String::new(),
            code,
        },
    }
}

#[derive(Clone)]
pub(crate) struct BuildSettings {
    timestamp: Option<UtcTimestamp>,
    fonts_dir: Option<PathBuf>,
}

impl BuildSettings {
    pub(crate) fn read(environment: &Environment) -> Result<Self, Run> {
        let timestamp = timestamp(environment).map_err(|message| Run::usage(&message))?;
        Ok(Self {
            timestamp,
            fonts_dir: library::fonts_dir(environment),
        })
    }

    pub(crate) fn request<'a>(
        self,
        deck: &'a Path,
        theme: Option<&'a str>,
        sink: Sink,
    ) -> Request<'a> {
        Request {
            deck,
            theme,
            sink,
            timestamp: self.timestamp,
            fonts_dir: self.fonts_dir,
        }
    }
}

fn deck_run(deck: &Path, sink: Sink, theme: Option<&str>, setting: Setting<'_>) -> Run {
    if sink == Sink::Stdout && setting.rendering.format == Format::Json {
        return Run::usage("`-o -` and `--format json` both write to standard output; choose one");
    }
    let request = match BuildSettings::read(setting.environment) {
        Ok(settings) => settings.request(deck, theme, sink),
        Err(run) => return run,
    };
    let outcome = build::run(&request);
    rendered(&outcome, deck, setting, None)
}

fn theme_run(theme: &str, setting: Setting<'_>, show: bool) -> Run {
    let choice = themes::choose(Some(theme), None, Path::new("."));
    let fonts_dir = library::fonts_dir(setting.environment);
    let mut rows = show.then(Vec::new);
    let (label, text, diagnostics) =
        match themes::inspect_with_settings(&choice, fonts_dir.as_deref(), rows.as_mut()) {
            Ok((loaded, warnings)) => (loaded.label, loaded.text, warnings),
            Err(failure) => (failure.label, failure.text, failure.diagnostics),
        };
    let outcome = Outcome {
        deck_text: String::new(),
        theme_text: text,
        theme_label: label,
        diagnostics,
        product: None,
        failure: None,
    };
    rendered(&outcome, Path::new(theme), setting, rows.as_deref())
}

fn explain(name: &str) -> Run {
    use sivi_core::diagnostic::Severity;

    let Some(code) = Code::ALL.into_iter().find(|code| code.as_str() == name) else {
        return Run::usage("choose an active diagnostic code such as E0401");
    };
    let severity = match code.severity() {
        Severity::Error => "error",
        Severity::Warning => "warning",
    };
    Run {
        stdout: format!("{severity} {}\n", code.description()).into_bytes(),
        ..Run::default()
    }
}

/// Runs the command the arguments name.
#[must_use]
pub fn run(arguments: Arguments, environment: &Environment) -> Run {
    match arguments.command {
        Command::Explain { code } => explain(&code),
        Command::Build {
            deck,
            output,
            theme,
            rendering,
        } => {
            let sink = sink(&deck, output.as_deref());
            let setting = Setting {
                rendering: &rendering,
                environment,
            };
            deck_run(&deck, sink, theme.as_deref(), setting)
        }
        Command::Check {
            deck,
            theme,
            rendering,
        } => {
            let setting = Setting {
                rendering: &rendering,
                environment,
            };
            deck_run(&deck, Sink::Nothing, theme.as_deref(), setting)
        }
        Command::Theme {
            command: ThemeCommand::Check { theme, rendering },
        } => theme_run(
            &theme,
            Setting {
                rendering: &rendering,
                environment,
            },
            false,
        ),
        Command::Theme {
            command: ThemeCommand::Show { theme, rendering },
        } => theme_run(
            &theme,
            Setting {
                rendering: &rendering,
                environment,
            },
            true,
        ),
        Command::Theme {
            command: ThemeCommand::List { rendering },
        } => themes::listing(rendering),
        Command::Fonts { command } => library::run(command, environment),
        Command::CodeThemes { variant, rendering } => {
            code_themes::run(variant, rendering, environment)
        }
        Command::Ui { deck } => ui::run(deck.as_deref(), environment),
        Command::Palette {
            seed,
            mode,
            harmony,
            rendering,
        } => {
            let request = seed.map(|seed| palette::Request {
                seed,
                mode,
                harmony,
            });
            palette::run(request.as_ref(), rendering, environment)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DIAGNOSTIC_EXIT_CODE, INTERNAL_EXIT_CODE, SUCCESS_EXIT_CODE, exit_code, sink, timestamp,
    };
    use crate::args::Environment;
    use crate::build::Sink;
    use sivi_core::diagnostic::{Code, Diagnostic};
    use sivi_typst::UtcTimestamp;
    use std::path::{Path, PathBuf};

    fn diagnostic(code: Code) -> Diagnostic {
        Diagnostic::new(code, String::from("x"))
    }

    #[test]
    fn show_prints_the_source_of_each_theme_setting() {
        use clap::Parser as _;
        let args = super::Arguments::try_parse_from(["sivi", "theme", "show", "plain"]);
        assert_eq!(args.as_ref().err().map(clap::Error::kind), None);
        let result = super::run(args.unwrap(), &Environment::default());
        assert_eq!(result.code, SUCCESS_EXIT_CODE);
        let text = String::from_utf8(result.stdout).unwrap();
        assert!(
            text.lines()
                .any(|line| line == "page.width = \"960pt\"  \"plain\":8:9")
        );
        assert!(
            text.lines()
                .any(|line| line == "code.highlight = true  \"plain\":143:13")
        );
    }

    #[test]
    fn the_theme_document_has_typed_values_and_inclusive_byte_ranges() {
        use clap::Parser as _;
        use serde_json::{Value, json};
        let args = super::Arguments::try_parse_from([
            "sivi", "theme", "show", "plain", "--format", "json",
        ])
        .unwrap();
        let output = super::run(args, &Environment::default());
        assert_eq!(output.code, SUCCESS_EXIT_CODE);
        assert_eq!(output.stderr, "");
        let document: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(document["format"], "sivi.theme");
        assert_eq!(document["version"], 1);
        assert_eq!(document["diagnostics"], json!([]));
        let settings = document["settings"].as_array().unwrap();
        let find = |path: &str| settings.iter().find(|row| row["path"] == path).unwrap();
        assert_eq!(
            find("page.width"),
            &json!({"path":"page.width","value":"960pt","file":"plain","start":{"line":8,"column":9},"end":{"line":8,"column":15}})
        );
        assert_eq!(find("code.highlight")["value"], true);
        assert_eq!(find("code.tab_width")["value"], 4);
        assert_eq!(find("lists.bullets")["value"], json!(["•", "–", "·"]));
    }

    #[test]
    fn theme_settings_keep_one_line_per_value_with_control_characters() {
        let source = sivi_theme::PLAIN.replacen(
            "format = \"{n}\"",
            r#"format = "海\u0085\u2028\u2029{n}""#,
            1,
        );
        let mut rows = Vec::new();
        sivi_theme::inspect(&source, Some(&mut rows)).unwrap();
        let files = super::Sources {
            theme_label: "\t森\n\u{0085}",
            ..super::Sources::default()
        };
        let shown = super::render::theme_settings(&rows, &files);
        assert_eq!(shown.lines().count(), rows.len());
        assert!(
            shown
                .lines()
                .all(|line| !line.contains(['\t', '\u{0085}', '\u{2028}', '\u{2029}']))
        );
        assert!(shown.contains(r#""海\u0085\u2028\u2029{n}""#));
        assert!(shown.contains(r#""\t森\n\u0085""#));
    }

    #[test]
    fn the_exit_code_follows_the_worst_diagnostic_and_the_warning_policy() {
        assert_eq!(exit_code(&[], false), SUCCESS_EXIT_CODE);
        assert_eq!(
            exit_code(&[diagnostic(Code::EmptySlide)], false),
            SUCCESS_EXIT_CODE
        );
        assert_eq!(
            exit_code(&[diagnostic(Code::EmptySlide)], true),
            DIAGNOSTIC_EXIT_CODE
        );
        assert_eq!(
            exit_code(&[diagnostic(Code::VerticalOverflow)], false),
            DIAGNOSTIC_EXIT_CODE
        );
        assert_eq!(
            exit_code(
                &[
                    diagnostic(Code::VerticalOverflow),
                    diagnostic(Code::MarkerMissing)
                ],
                false
            ),
            INTERNAL_EXIT_CODE
        );
        assert_eq!(
            exit_code(&[diagnostic(Code::Internal)], false),
            INTERNAL_EXIT_CODE
        );
    }

    #[test]
    fn the_exit_status_covers_every_code_and_both_warning_policies() {
        use sivi_core::diagnostic::Severity;
        use std::collections::BTreeSet;

        let mut seen = BTreeSet::new();
        let mut classes = Vec::new();
        for code in Code::ALL {
            let name = code.as_str();
            assert!(seen.insert(name));
            assert!(name.bytes().skip(1).all(|byte| byte.is_ascii_digit()));
            assert!(!matches!(
                name,
                "E0109" | "E0211" | "E0405" | "W0102" | "E0905"
            ));
            let (severity, status) = match name.as_bytes() {
                b"E0001" | [b'E', b'0', b'9', _, _] => (Severity::Error, 3),
                b"E0111" => (Severity::Error, 2),
                b"E0112" | b"E0701" | b"E0702" | b"E0703" => (Severity::Error, 4),
                [b'E', b'0', b'1'..=b'6', _, _] => (Severity::Error, 1),
                [b'W', b'0', b'1' | b'5' | b'9', _, _] => (Severity::Warning, 0),
                _ => panic!("unclassified code {name}"),
            };
            classes.push((code, status));
            assert_eq!(code.severity(), severity, "{name}");
            assert_eq!(super::is_internal(code), status == 3, "{name}");
            assert_eq!(exit_code(&[diagnostic(code)], false), status, "{name}");
            assert_eq!(
                exit_code(&[diagnostic(code)], true),
                status.max(1),
                "{name}"
            );
        }
        for &(first, a) in &classes {
            for &(second, b) in &classes {
                let expected = [3, 4, 2, 1, 0]
                    .into_iter()
                    .find(|&n| n == a || n == b)
                    .unwrap();
                let pair = [diagnostic(first), diagnostic(second)];
                assert_eq!(exit_code(&pair, false), expected);
                assert_eq!(exit_code(&pair, true), expected.max(1));
            }
        }
    }

    #[test]
    fn the_timestamp_from_the_epoch_variable_alone() {
        assert_eq!(timestamp(&Environment::default()), Ok(None));
        let fixed = Environment {
            source_date_epoch: Some(String::from("951782400")),
            ..Environment::default()
        };
        assert_eq!(
            timestamp(&fixed),
            Ok(Some(UtcTimestamp {
                year: 2000,
                month: 2,
                day: 29,
                hour: 0,
                minute: 0,
                second: 0,
            }))
        );
        let bad = Environment {
            source_date_epoch: Some(String::from("soon")),
            ..Environment::default()
        };
        assert!(timestamp(&bad).unwrap_err().contains("not a whole number"));
        let far = Environment {
            source_date_epoch: Some(String::from("-5")),
            ..Environment::default()
        };
        assert!(timestamp(&far).unwrap_err().contains("outside"));
    }

    #[test]
    fn the_sink_is_the_output_the_standard_stream_or_the_pdf_beside_the_deck() {
        let deck = Path::new("talks/deck.md");
        assert_eq!(
            sink(deck, None),
            Sink::File(PathBuf::from("talks/deck.pdf"))
        );
        assert_eq!(sink(deck, Some(Path::new("-"))), Sink::Stdout);
        assert_eq!(
            sink(deck, Some(Path::new("out/x.pdf"))),
            Sink::File(PathBuf::from("out/x.pdf"))
        );
    }
}
