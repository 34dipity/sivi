//! A build keeps the measured pages for preview and exports only accepted pages.

use crate::assets::{self, Dirs};
use crate::digest::sha256_hex;
use crate::io;
use crate::publish::{self, Disk};
use crate::themes::{self, LoadedTheme};
use sivi_core::bind::{SlideLayouts, bind_for_preview};
use sivi_core::diagnostic::{Code, Diagnostic, SlideRef, has_error};
use sivi_core::emit::Emitted;
use sivi_core::front_matter::locate_theme_error;
use sivi_core::ir::{BlockBody, Deck};
use sivi_core::lints;
use sivi_core::measure::Measurement;
use sivi_core::report::Measured;
use sivi_markdown::Draft;
use sivi_typst::compile::compile_with_sources;
use sivi_typst::raw;
use sivi_typst::{Asset, Compiled, PdfSettings, SiviWorld, UtcTimestamp, export, measure};
use std::path::{Path, PathBuf};

/// The most characters of generated source a compile error quotes.
const EXCERPT_CHARS: usize = 80;

/// Where the PDF goes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Sink {
    File(PathBuf),
    Stdout,
    /// Nothing is written, as `check` asks.
    Nothing,
}

/// One build to run.
#[derive(Clone, Debug)]
pub struct Request<'a> {
    pub deck: &'a Path,
    /// The theme named on the command line, which overrides the deck's.
    pub theme: Option<&'a str>,
    pub sink: Sink,
    /// The creation date of the PDF, from `SOURCE_DATE_EPOCH`, or none.
    pub timestamp: Option<UtcTimestamp>,
    /// The library of installed fonts, when the environment names a data directory.
    pub fonts_dir: Option<PathBuf>,
}

/// What a successful build produced.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Product {
    pub pages: u32,
    /// The digest of the PDF bytes, when a PDF was exported.
    pub sha256: Option<String>,
    /// The PDF bytes, when they go to standard output.
    pub bytes: Option<Vec<u8>>,
    pub path: Option<PathBuf>,
}

/// Everything a build leaves: the texts diagnostics quote, the diagnostics, the product, or why nothing could start.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub deck_text: String,
    pub theme_text: String,
    pub theme_label: String,
    pub diagnostics: Vec<Diagnostic>,
    pub product: Option<Product>,
    /// The read error for callers that display it separately from the diagnostics.
    pub failure: Option<String>,
}

/// The deck and theme, bound and emitted.
struct Composed<'a> {
    theme: &'a LoadedTheme,
    bound: SlideLayouts<'a, 'a>,
    emitted: Emitted,
}

fn typst_diagnostic(found: &sivi_typst::Diagnostic, source: &str) -> Diagnostic {
    let mut diagnostic = Diagnostic::new(
        Code::TypstCompile,
        format!(
            "the generated Typst source failed to compile: {}",
            found.message
        ),
    );
    if let Some(range) = &found.range {
        let excerpt: String = source
            .get(range.start..)
            .unwrap_or("")
            .chars()
            .take(EXCERPT_CHARS)
            .collect();
        diagnostic = diagnostic.note(format!(
            "at byte {} of the generated source: `{}`",
            range.start,
            excerpt.replace('\n', " ")
        ));
    }
    for hint in &found.hints {
        diagnostic = diagnostic.note(format!("Typst hints: {hint}"));
    }
    diagnostic.help(String::from(
        "this is a defect of sivi or of the theme; report it with the deck and the theme",
    ))
}

/// The warning each code block whose fence names a language the highlighter does not know earns.
fn language_warnings(deck: &Deck) -> Vec<Diagnostic> {
    let mut found = Vec::new();
    for slide in &deck.slides {
        for block in &slide.blocks {
            let BlockBody::Code(code) = &block.body else {
                continue;
            };
            let Some(language) = &code.language else {
                continue;
            };
            if raw::knows_language(language) {
                continue;
            }
            found.push(
                Diagnostic::new(
                    Code::UnknownLanguage,
                    format!(
                        "the language `{language}` is not one the highlighter knows, so the code shows without highlighting"
                    ),
                )
                .at(block.span, String::from("this fence names the language"))
                .help(String::from(
                    "name a language Typst highlights, or leave the fence bare",
                ))
                .on_slide(SlideRef {
                    number: slide.number,
                    id: slide.id.clone(),
                    master: slide.master.clone(),
                }),
            );
        }
    }
    found
}

struct Build<'a> {
    request: &'a Request<'a>,
    outcome: Outcome,
}

impl Build<'_> {
    fn take<T>(&mut self, result: Result<T, Vec<Diagnostic>>) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(diagnostics) => {
                self.outcome.diagnostics.extend(diagnostics);
                None
            }
        }
    }

    fn deck_dir(&self) -> &Path {
        self.request.deck.parent().unwrap_or_else(|| Path::new("."))
    }

    fn read(&mut self) -> Option<Vec<u8>> {
        match io::read(self.request.deck) {
            Ok(bytes) => Some(bytes),
            Err(error) => {
                let diagnostic = Diagnostic::deck_file(error.failure(), error.to_string());
                self.outcome.failure = Some(diagnostic.message.clone());
                self.outcome.diagnostics.push(diagnostic);
                None
            }
        }
    }

    fn parse(&mut self, bytes: &[u8]) -> Option<Draft> {
        self.outcome.deck_text = String::from_utf8_lossy(bytes).into_owned();
        let parsed = sivi_markdown::inspect(bytes);
        self.outcome.diagnostics.extend(parsed.diagnostics);
        let draft = parsed.draft?;
        if !has_error(&self.outcome.diagnostics) {
            self.outcome
                .diagnostics
                .extend(lints::deck_warnings(draft.deck()));
            self.outcome
                .diagnostics
                .extend(language_warnings(draft.deck()));
        }
        Some(draft)
    }

    fn theme(&mut self, deck: &Deck) -> Option<LoadedTheme> {
        let choice = themes::choose(
            self.request.theme,
            deck.head.theme.as_ref(),
            self.deck_dir(),
        );
        let (loaded, warnings) = match themes::inspect(&choice, self.request.fonts_dir.as_deref()) {
            Ok(checked) => checked,
            Err(failure) => {
                self.outcome.theme_text = failure.text;
                self.outcome.theme_label = failure.label;
                let selected = deck
                    .head
                    .theme_span
                    .filter(|_| self.request.theme.is_none());
                self.outcome.diagnostics.extend(
                    failure
                        .diagnostics
                        .into_iter()
                        .map(|error| locate_theme_error(error, selected)),
                );
                return None;
            }
        };
        self.outcome.diagnostics.extend(warnings);
        self.outcome.theme_text.clone_from(&loaded.text);
        self.outcome.theme_label.clone_from(&loaded.label);
        Some(loaded)
    }

    fn check_stage(&mut self, diagnostics: Vec<Diagnostic>) -> Option<()> {
        let valid = !has_error(&diagnostics);
        self.outcome.diagnostics.extend(diagnostics);
        valid.then_some(())
    }

    /// Compiles the source with its assets, returning the pages and the identity of every input.
    fn compile(&mut self, composed: &mut Composed<'_>) -> Option<(Compiled, String)> {
        let dirs = Dirs {
            deck: self.deck_dir(),
            theme: composed.theme.dir.as_deref(),
        };
        let loaded = assets::load_placed(&composed.emitted.assets, composed.bound.bindings(), dirs);
        let unavailable =
            has_error(&loaded.diagnostics).then(|| loaded.affected(composed.bound.bindings()));
        self.outcome.diagnostics.extend(loaded.diagnostics);
        if let Some(indices) = unavailable {
            if !composed.bound.omit(&indices) {
                return None;
            }
            composed.emitted = self.take(composed.bound.typst_source())?;
        }
        let mut assets = loaded.assets;
        // The files the emitter writes itself, such as the theme of a code scheme, need no disk.
        assets.extend(composed.emitted.files.iter().map(|file| Asset {
            path: file.path.clone(),
            bytes: file.bytes.clone(),
        }));
        let mut parts: Vec<&[u8]> = vec![
            self.outcome.deck_text.as_bytes(),
            composed.theme.text.as_bytes(),
        ];
        parts.extend(assets.iter().map(|asset| asset.bytes.as_slice()));
        parts.extend(composed.theme.fonts.files());
        let ident = sha256_hex(&parts);
        let initial = composed.emitted.source.as_str();
        let mut world = match SiviWorld::with_fonts(initial, assets, composed.theme.fonts.clone()) {
            Ok(world) => world,
            Err(error) => {
                self.outcome.diagnostics.push(Diagnostic::new(
                    Code::Internal,
                    format!("the compiler's world cannot be built: {error}"),
                ));
                return None;
            }
        };
        loop {
            let source = composed.emitted.source.as_str();
            let errors = match compile_with_sources(&world) {
                Ok(compiled) => {
                    self.check_stage(
                        compiled
                            .warnings
                            .iter()
                            .map(|warning| {
                                Diagnostic::typst_warning(&warning.message, &warning.hints)
                            })
                            .collect(),
                    )?;
                    return Some((compiled, ident));
                }
                Err(errors) => errors,
            };
            let mut rejected = assets::Placed::default();
            let mut fatal = false;
            for failure in &errors {
                if !rejected.reject(composed.bound.bindings(), &composed.emitted, failure) {
                    self.outcome
                        .diagnostics
                        .push(typst_diagnostic(&failure.diagnostic, source));
                    fatal = true;
                }
            }
            let indices = rejected.affected(composed.bound.bindings());
            self.outcome.diagnostics.extend(rejected.diagnostics);
            if fatal || !composed.bound.omit(&indices) {
                return None;
            }
            composed.emitted = self.take(composed.bound.typst_source())?;
            world.replace_source(composed.emitted.source.as_str());
        }
    }

    /// Reads the layout back and judges it.
    fn verdict(&mut self, composed: &Composed<'_>, compiled: &Compiled) -> Option<Measurement> {
        let measurement = match measure(&compiled.document, &composed.emitted.expected) {
            Ok(measurement) => measurement,
            Err(error) => {
                self.outcome.diagnostics.push(
                    Diagnostic::new(
                        Code::MarkerMissing,
                        format!("the layout could not be read back: {error}"),
                    )
                    .help(String::from(
                        "this is a defect of sivi; report it with the deck",
                    )),
                );
                return None;
            }
        };
        let measured = Measured {
            expected: &composed.emitted.expected,
            measurement: &measurement,
        };
        self.outcome
            .diagnostics
            .extend(composed.bound.diagnose(measured));
        Some(measurement)
    }

    fn produce(&mut self, accepted: accepted::AcceptedPages<'_>) {
        let judged = accepted.into_pages();
        let pages = judged.measurement.pages.0;
        if self.request.sink == Sink::Nothing {
            self.outcome.product = Some(Product {
                pages,
                sha256: None,
                bytes: None,
                path: None,
            });
            return;
        }
        let settings = PdfSettings {
            ident: judged.ident.clone(),
            timestamp: self.request.timestamp,
        };
        let pdf = match export(&judged.compiled.document, &settings) {
            Ok(pdf) => pdf,
            Err(error) => {
                self.outcome.diagnostics.push(Diagnostic::new(
                    Code::PdfExport,
                    format!("the PDF could not be written: {error}"),
                ));
                return;
            }
        };
        let sha256 = Some(sha256_hex(&[&pdf]));
        match &self.request.sink {
            Sink::File(path) => {
                if let Err(error) = publish::publish(&mut Disk::default(), path, &pdf) {
                    self.outcome.diagnostics.push(
                        Diagnostic::new(
                            Code::Publish,
                            format!("the output could not be published: {error}"),
                        )
                        .help(String::from(
                            "check that the directory of the output exists and is writable",
                        )),
                    );
                    return;
                }
                self.outcome.product = Some(Product {
                    pages,
                    sha256,
                    bytes: None,
                    path: Some(path.clone()),
                });
            }
            Sink::Stdout => {
                self.outcome.product = Some(Product {
                    pages,
                    sha256,
                    bytes: Some(pdf),
                    path: None,
                });
            }
            Sink::Nothing => {}
        }
    }
}

/// A deck laid out and judged: its pages, the identity of its inputs, and what the layout measured.
#[derive(Debug)]
pub struct Judged {
    pub compiled: Compiled,
    pub ident: String,
    pub measurement: Measurement,
}

impl Build<'_> {
    /// Keep the original page numbers when a slide cannot reach layout.
    fn judge(&mut self, draft: &Draft) -> Option<Judged> {
        if draft.requires_theme() && self.request.theme.is_none() {
            return None;
        }
        let deck = draft.deck();
        let theme = self.theme(deck)?;
        let (bound, errors) = bind_for_preview(deck, &theme.theme, draft.excluded());
        self.outcome.diagnostics.extend(errors);
        let emitted = self.take(bound.typst_source())?;
        let mut composed = Composed {
            theme: &theme,
            bound,
            emitted,
        };
        let (compiled, ident) = self.compile(&mut composed)?;
        let measurement = self.verdict(&composed, &compiled)?;
        Some(Judged {
            compiled,
            ident,
            measurement,
        })
    }
}

/// Checks every slide with enough information for layout.
#[must_use]
pub fn run(request: &Request<'_>) -> Outcome {
    judge(request).0
}

mod accepted {
    use super::{Judged, Outcome, has_error};

    pub(super) struct AcceptedPages<'a>(&'a Judged);

    pub(super) fn select<'a>(judged: &'a Judged, outcome: &Outcome) -> Option<AcceptedPages<'a>> {
        (outcome.failure.is_none() && !has_error(&outcome.diagnostics))
            .then_some(AcceptedPages(judged))
    }

    impl<'a> AcceptedPages<'a> {
        pub(super) const fn into_pages(self) -> &'a Judged {
            self.0
        }
    }
}

#[derive(Clone, Copy)]
enum Retain {
    Accepted,
    Measured,
}

/// Returns the measured pages even when the layout check finds errors.
pub(crate) fn for_preview(request: &Request<'_>) -> (Outcome, Option<Judged>, Option<Draft>) {
    finish(request, Retain::Measured)
}

/// Returns the pages only if the layout passed the checks.
/// An error during PDF export or publication leaves the accepted pages available.
#[must_use]
pub fn judge(request: &Request<'_>) -> (Outcome, Option<Judged>) {
    let (outcome, pages, ..) = finish(request, Retain::Accepted);
    (outcome, pages)
}

fn finish(request: &Request<'_>, retain: Retain) -> (Outcome, Option<Judged>, Option<Draft>) {
    let mut build = Build {
        request,
        outcome: Outcome::default(),
    };
    let mut draft = build.read().and_then(|bytes| build.parse(&bytes));
    let mut judged = draft.as_ref().and_then(|input| build.judge(input));
    if let Some(found) = judged
        .as_ref()
        .and_then(|pages| accepted::select(pages, &build.outcome))
    {
        build.produce(found);
    } else if matches!(retain, Retain::Accepted) {
        judged = None;
        draft = None;
    }
    sivi_core::diagnostic::sort_by_position(&mut build.outcome.diagnostics);
    (build.outcome, judged, draft)
}

#[cfg(test)]
mod tests {
    use super::{Request, Sink, run};
    use sivi_core::diagnostic::Code;

    #[test]
    fn an_unreadable_deck_names_the_file_and_the_remedy() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing.md");
        for (deck, code, advice) in [
            (dir.path(), Code::DeckUnreadable, "read permissions"),
            (missing.as_path(), Code::DeckMissing, "deck path"),
        ] {
            let outcome = run(&Request {
                deck,
                sink: Sink::Nothing,
                theme: None,
                timestamp: None,
                fonts_dir: None,
            });
            assert_eq!(outcome.diagnostics.len(), 1);
            let error = &outcome.diagnostics[0];
            assert_eq!(error.code, code);
            assert_eq!(Some(&error.message), outcome.failure.as_ref());
            assert!(error.message.contains(&crate::io::path_label(deck)));
            assert_eq!(error.helps.len(), 1);
            assert!(error.helps[0].contains(advice));
            assert_eq!(outcome.product, None);
        }
    }
}
