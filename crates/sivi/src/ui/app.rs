//! The shell of the interface: it feeds keys, build results, and file changes to the machine and carries out what the machine asks, while the view draws the state.

use super::pickers::Pickers;
use super::preview::{self, Protocol};
use super::terminal::{self, Key, Session};
use super::view;
use super::{opener, watch};
use crate::args::{Environment, FontsCommand, Rendering};
use crate::build::{self, Judged, Outcome, Sink};
use crate::cli::{BuildSettings, Run, SUCCESS_EXIT_CODE, USAGE_EXIT_CODE, default_output};
use crate::library;
use sivi_core::diagnostic::{Diagnostic, Severity, has_error};
use sivi_core::ir::{BlockBody, Deck, plain_text};
use sivi_core::mosaic::Raster;
use sivi_core::ui_rules::{Action, Effect, Event, Message, Picker, Screen, State, Verdict, step};
use sivi_typst::render;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

/// The pixels per point a preview renders at: twice the slide's size for a picture, crisp on a dense display, and the slide's own size for a mosaic, which shows far fewer samples.
const PICTURE_PIXELS_PER_POINT: f64 = 2.0;
const MOSAIC_PIXELS_PER_POINT: f64 = 1.0;
/// How many ticks a note stays on screen.
const NOTE_TICKS: u8 = 30;
/// The extension of a deck, which `sivi ui` looks for in the working directory when no deck is named.
const DECK_EXTENSION: &str = "md";

/// One slide as the list shows it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct SlideRow {
    pub number: usize,
    pub master: String,
    pub title: String,
    pub errors: usize,
    pub warnings: usize,
}

/// What a build thread hands back.
pub(super) struct Done {
    pub outcome: Outcome,
    pub judged: Option<Judged>,
    pub slides: Vec<SlideRow>,
}

/// What reaches the shell from its threads and its watcher.
pub(super) enum Signal {
    Changed,
    Done(Box<Done>),
    Installed(String),
}

/// A page rendered for the preview, in the form the terminal's protocol takes.
pub(super) enum Rendered {
    /// A picture file with its size in pixels, for the image protocols.
    Picture {
        png: Vec<u8>,
        width: usize,
        height: usize,
    },
    /// The pixels, for the mosaic.
    Pixels(Raster),
}

/// Which image the terminal shows and where, so it is sent again only on a change, which a new frame size counts as, since the terminal may have cleared it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Shown {
    page: usize,
    frame: ratatui::layout::Rect,
    area: ratatui::layout::Rect,
}

/// The whole shell.
pub(super) struct App {
    pub machine: State,
    pub deck: PathBuf,
    pub protocol: Protocol,
    pub slides: Vec<SlideRow>,
    pub outcome: Option<Outcome>,
    pub judged: Option<Judged>,
    pub pages: BTreeMap<usize, Rendered>,
    pub note: Option<(String, u8)>,
    pub pickers: Pickers,
    pub theme_names: Vec<&'static str>,
    environment: Environment,
    settings: BuildSettings,
    sender: Sender<Signal>,
    receiver: Receiver<Signal>,
    /// The watcher, kept so it runs as long as the shell does.
    _watcher: Option<watch::Watch>,
    shown: Option<Shown>,
    /// The pages a kitty terminal holds as images, and the frame they were sent under, since a new size may have dropped them.
    sent: BTreeSet<usize>,
    kept: Option<ratatui::layout::Rect>,
}

/// The title of a slide: the text of its first heading, or nothing.
fn title_of(slide: &sivi_core::ir::Slide) -> String {
    slide
        .blocks
        .iter()
        .find_map(|block| match &block.body {
            BlockBody::Heading(heading) => {
                Some(String::from(plain_text(&heading.inlines).as_str()))
            }
            BlockBody::Paragraph(_)
            | BlockBody::List(_)
            | BlockBody::Code(_)
            | BlockBody::Quote(_)
            | BlockBody::Image(_)
            | BlockBody::Table(_) => None,
        })
        .unwrap_or_default()
}

/// The slides of the deck text with their masters and their diagnostics counted.
fn slide_rows(deck: Option<&Deck>, diagnostics: &[Diagnostic]) -> Vec<SlideRow> {
    let Some(deck) = deck else {
        return Vec::new();
    };
    deck.slides
        .iter()
        .map(|slide| {
            let master = slide
                .master
                .as_ref()
                .or(deck.head.default_master.as_ref())
                .map_or_else(String::new, |name| String::from(name.as_str()));
            let on_slide = diagnostics.iter().filter(|diagnostic| {
                diagnostic
                    .slide
                    .as_ref()
                    .is_some_and(|at| at.number == slide.number)
            });
            let (mut errors, mut warnings): (usize, usize) = (0, 0);
            for diagnostic in on_slide {
                match diagnostic.severity() {
                    Severity::Error => errors = errors.saturating_add(1),
                    Severity::Warning => warnings = warnings.saturating_add(1),
                }
            }
            SlideRow {
                number: slide.number,
                master,
                title: title_of(slide),
                errors,
                warnings,
            }
        })
        .collect()
}

/// Builds the deck on its own thread and sends the result.
fn build_in_thread(
    deck: PathBuf,
    theme: Option<String>,
    settings: BuildSettings,
    sender: Sender<Signal>,
) {
    std::thread::spawn(move || {
        let request = settings.request(&deck, theme.as_deref(), Sink::File(default_output(&deck)));
        let (outcome, judged, draft) = build::for_preview(&request);
        let slides = slide_rows(
            draft.as_ref().map(sivi_markdown::Draft::deck),
            &outcome.diagnostics,
        );
        match sender.send(Signal::Done(Box::new(Done {
            outcome,
            judged,
            slides,
        }))) {
            Ok(()) | Err(_) => {}
        }
    });
}

/// Installs a family on its own thread and sends the first line the command printed.
fn install_in_thread(family: String, environment: Environment, sender: Sender<Signal>) {
    std::thread::spawn(move || {
        let run = library::run(
            FontsCommand::Install {
                families: vec![family],
                rendering: Rendering::default(),
            },
            &environment,
        );
        let text = if run.stderr.is_empty() {
            String::from_utf8_lossy(&run.stdout).into_owned()
        } else {
            run.stderr
        };
        let first = text.lines().next().unwrap_or("installed").to_owned();
        match sender.send(Signal::Installed(first)) {
            Ok(()) | Err(_) => {}
        }
    });
}

/// The one deck of the working directory, when exactly one `.md` file lies there.
fn only_deck(dir: &Path) -> Option<PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = crate::io::entries(dir) else {
        return None;
    };
    for entry in entries {
        if entry.extension().and_then(|extension| extension.to_str()) == Some(DECK_EXTENSION) {
            found.push(entry);
        }
    }
    match found.as_slice() {
        [one] => Some(one.clone()),
        _ => None,
    }
}

impl App {
    fn new(
        deck: PathBuf,
        environment: &Environment,
        protocol: Protocol,
        settings: BuildSettings,
    ) -> Self {
        let (sender, receiver) = mpsc::channel();
        let dir = deck.parent().unwrap_or_else(|| Path::new("."));
        let notifier = sender.clone();
        let (watcher, unwatched) =
            match watch::start(dir, move || match notifier.send(Signal::Changed) {
                Ok(()) | Err(_) => {}
            }) {
                Ok(watcher) => (Some(watcher), None),
                Err(error) => (
                    None,
                    Some(format!("the directory cannot be watched: {error}")),
                ),
            };
        Self {
            machine: State::default(),
            protocol,
            slides: Vec::new(),
            outcome: None,
            judged: None,
            pages: BTreeMap::new(),
            note: unwatched.map(|text| (text, NOTE_TICKS)),
            pickers: Pickers::read(environment),
            theme_names: sivi_theme::BUILTINS
                .iter()
                .map(|theme| theme.name)
                .collect(),
            environment: environment.clone(),
            settings,
            sender,
            receiver,
            _watcher: watcher,
            shown: None,
            sent: BTreeSet::new(),
            kept: None,
            deck,
        }
    }

    /// Feeds one event to the machine and carries out its effect.
    pub(super) fn event(&mut self, event: Event) {
        let stepped = step(self.machine, event);
        self.machine = stepped.state;
        if let Some(effect) = stepped.effect {
            self.effect(effect);
        }
    }

    fn note(&mut self, text: String) {
        self.note = Some((text, NOTE_TICKS));
    }

    fn effect(&mut self, effect: Effect) {
        match effect {
            Effect::StartBuild { theme } => {
                let name = theme
                    .and_then(|index| self.theme_names.get(index))
                    .map(|name| String::from(*name));
                build_in_thread(
                    self.deck.clone(),
                    name,
                    self.settings.clone(),
                    self.sender.clone(),
                );
            }
            Effect::OpenPdf => {
                if let Err(error) = opener::open(&default_output(&self.deck)) {
                    self.note(format!("the viewer could not start: {error}"));
                }
            }
            Effect::Install { font } => {
                let name = self.pickers.fonts.get(font).map(|entry| entry.name.clone());
                if let Some(family) = name {
                    self.note(format!("installing {family}…"));
                    install_in_thread(family, self.environment.clone(), self.sender.clone());
                }
            }
            Effect::Quit => {}
            Effect::Note(message) => self.note(String::from(match message {
                Message::BuildRunning => "a build is running",
                Message::NothingToOpen => "no PDF to open yet; build first",
                Message::WatchOn => "watching the deck's directory",
                Message::WatchOff => "watching stopped",
            })),
        }
    }

    fn signal(&mut self, signal: Signal) {
        match signal {
            Signal::Changed => self.event(Event::FileChanged),
            Signal::Done(done) => {
                let verdict = if has_error(&done.outcome.diagnostics) {
                    Verdict::Failed
                } else {
                    Verdict::Passed
                };
                self.slides = done.slides;
                self.machine.slides = self.slides.len();
                self.outcome = Some(done.outcome);
                self.judged = done.judged;
                self.pages.clear();
                self.invalidate_image();
                self.event(Event::BuildDone(verdict));
            }
            Signal::Installed(text) => self.note(text),
        }
    }

    /// The page of the selected slide, rendered on first use in the form the protocol takes, or none when no build holds it or the encoder refused it.
    pub(super) fn page(&mut self, index: usize) -> Option<&Rendered> {
        if !self.pages.contains_key(&index) {
            let judged = self.judged.as_ref()?;
            let (_, page) = judged
                .measurement
                .slide_pages
                .iter()
                .find(|(slide, _)| usize::try_from(slide.0) == Ok(index))?;
            let Ok(physical) = usize::try_from(page.0.checked_sub(1)?) else {
                return None;
            };
            let rendered = match self.protocol {
                Protocol::Mosaic => Rendered::Pixels(render::raster(
                    &judged.compiled,
                    physical,
                    MOSAIC_PIXELS_PER_POINT,
                )?),
                Protocol::Kitty | Protocol::Iterm2 => {
                    match render::picture(&judged.compiled, physical, PICTURE_PIXELS_PER_POINT) {
                        Ok(Some(picture)) => Rendered::Picture {
                            png: picture.png,
                            width: picture.width,
                            height: picture.height,
                        },
                        Ok(None) => return None,
                        Err(error) => {
                            self.note(error.to_string());
                            return None;
                        }
                    }
                }
            };
            self.pages.insert(index, rendered);
        }
        self.pages.get(&index)
    }

    fn key(&mut self, key: Key) {
        let action = match key {
            Key::Char('q') | Key::Ctrl('c') => Some(Action::Quit),
            Key::Char('b') => Some(Action::Build),
            Key::Char('w') => Some(Action::ToggleWatch),
            Key::Char('j') | Key::Down => Some(Action::Next),
            Key::Char('k') | Key::Up => Some(Action::Previous),
            Key::Char('1') => Some(Action::ShowOverview),
            Key::Char('2') => Some(Action::ShowSlides),
            Key::Char('3') => Some(Action::ShowDiagnostics),
            Key::Char('?') => Some(Action::ShowHelp),
            Key::Char('t') => Some(self.pick(Picker::Theme)),
            Key::Char('f') => Some(self.pick(Picker::Font)),
            Key::Char('p') => Some(self.pick(Picker::Palette)),
            Key::Char('c') => Some(self.pick(Picker::CodeTheme)),
            Key::Enter => Some(Action::Select),
            Key::Esc => Some(Action::Back),
            Key::Char('o') => Some(Action::OpenPdf),
            Key::Char(_) | Key::Ctrl(_) | Key::Resize | Key::Other => None,
        };
        if key == Key::Resize {
            self.invalidate_image();
        }
        if let Some(action) = action {
            self.event(Event::Key(action));
        }
    }

    fn pick(&self, kind: Picker) -> Action {
        Action::Pick {
            kind,
            items: self.pickers.count(kind),
        }
    }

    fn tick(&mut self) {
        self.event(Event::Tick);
        if let Some((_, left)) = &mut self.note {
            *left = left.saturating_sub(1);
            if *left == 0 {
                self.note = None;
            }
        }
    }

    fn invalidate_image(&mut self) {
        self.sent.clear();
        if self.protocol != Protocol::Kitty {
            self.shown = None;
        }
    }

    fn hide_image(
        &mut self,
        write: impl FnOnce(&[u8]) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        if let Some(shown) = self.shown
            && self.protocol == Protocol::Kitty
        {
            write(&preview::kitty_clear(preview::kitty_image(shown.page)))?;
        }
        self.shown = None;
        Ok(())
    }

    /// Sends the selected page to the terminal through its image protocol, when the frame shows a preview and the page or its place changed.
    ///
    /// A kitty terminal receives each page once per build and per frame size, and then only the placement, so a page shows again at once.
    fn place_image(
        &mut self,
        frame: ratatui::layout::Rect,
        write: impl FnOnce(&[u8]) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        let Some(area) = view::preview_area(self, frame) else {
            return self.hide_image(write);
        };
        let page = self.machine.slide;
        let protocol = self.protocol;
        let fresh = self.kept != Some(frame) || self.sent.is_empty();
        if self.shown == Some(Shown { page, frame, area })
            && (protocol != Protocol::Kitty || !fresh)
        {
            return Ok(());
        }
        let shown = self.shown;
        let sent = !fresh && self.sent.contains(&page);
        let Some(Rendered::Picture { png, width, height }) = self.page(page) else {
            return self.hide_image(write);
        };
        let Some((columns, rows)) = preview::fitted_cells(*width, *height, area) else {
            return self.hide_image(write);
        };
        let mut bytes = Vec::new();
        match protocol {
            Protocol::Kitty => {
                let image = preview::kitty_image(page);
                if fresh {
                    bytes.extend(preview::kitty_forget());
                } else if let Some(shown) = shown {
                    bytes.extend(preview::kitty_clear(preview::kitty_image(shown.page)));
                }
                if !sent {
                    bytes.extend(preview::kitty_transmit(png, image));
                }
                bytes.extend(preview::move_to(area.x, area.y));
                bytes.extend(preview::kitty_place(image, columns, rows));
            }
            Protocol::Iterm2 => {
                bytes.extend(preview::move_to(area.x, area.y));
                bytes.extend(preview::iterm2_show(png, columns, rows));
            }
            Protocol::Mosaic => return Ok(()),
        }
        write(&bytes)?;
        if protocol == Protocol::Kitty {
            if fresh {
                self.sent.clear();
                self.kept = Some(frame);
            }
            self.sent.insert(page);
        }
        self.shown = Some(Shown { page, frame, area });
        Ok(())
    }

    /// Drops the images a kitty terminal keeps, before the shell gives the terminal back.
    fn forget_images(&self, session: &mut Session) -> std::io::Result<()> {
        if self.protocol == Protocol::Kitty && self.kept.is_some() {
            session.write(&preview::kitty_forget())?;
        }
        Ok(())
    }

    fn drain(&mut self) {
        while let Ok(signal) = self.receiver.try_recv() {
            self.signal(signal);
        }
    }

    const fn running(&self) -> bool {
        !self.machine.quitting
    }

    /// The screen the machine shows.
    #[must_use]
    pub(super) const fn screen(&self) -> Screen {
        self.machine.screen
    }
}

fn session_loop(app: &mut App, session: &mut Session) -> std::io::Result<()> {
    app.event(Event::Key(Action::Build));
    while app.running() {
        session.terminal.draw(|frame| view::draw(frame, app))?;
        let frame = session.terminal.get_frame().area();
        app.place_image(frame, |bytes| session.write(bytes))?;
        app.drain();
        match terminal::poll_key()? {
            Some(key) => app.key(key),
            None => app.tick(),
        }
    }
    app.forget_images(session)
}

/// Runs the interface over `deck`, or over the one deck of the working directory, until the person quits.
#[must_use]
pub fn run(deck: Option<&Path>, environment: &Environment) -> Run {
    let deck = match deck {
        Some(path) => path.to_path_buf(),
        None => match only_deck(Path::new(".")) {
            Some(found) => found,
            None => {
                return Run {
                    stdout: Vec::new(),
                    stderr: String::from(
                        "error: name the deck, since the working directory does not hold exactly one `.md` file\n",
                    ),
                    code: USAGE_EXIT_CODE,
                };
            }
        },
    };
    let settings = match BuildSettings::read(environment) {
        Ok(settings) => settings,
        Err(run) => return run,
    };
    if !sivi_core::ui_rules::terminal_available(
        environment.terminals.input,
        environment.terminals.output,
    ) {
        return Run {
            stdout: Vec::new(),
            stderr: String::from(
                "error: the terminal cannot be taken: standard input and output must be terminals\n",
            ),
            code: USAGE_EXIT_CODE,
        };
    }
    let mut session = match Session::open(&preview::query(), preview::answered) {
        Ok(session) => session,
        Err(error) => {
            return Run {
                stdout: Vec::new(),
                stderr: format!("error: the terminal cannot be taken: {error}\n"),
                code: USAGE_EXIT_CODE,
            };
        }
    };
    let protocol = preview::protocol(environment, session.answer.as_deref());
    let mut app = App::new(deck, environment, protocol, settings);
    let ended = session_loop(&mut app, &mut session);
    drop(session);
    match ended {
        Ok(()) => Run {
            stdout: Vec::new(),
            stderr: String::new(),
            code: SUCCESS_EXIT_CODE,
        },
        Err(error) => Run {
            stdout: Vec::new(),
            stderr: format!("error: the terminal failed: {error}\n"),
            code: USAGE_EXIT_CODE,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{BuildSettings, Signal, build_in_thread, default_output};
    use crate::args::{Arguments, Command, Environment, Rendering};
    use crate::cli::{SUCCESS_EXIT_CODE, run};
    use crate::publish::{Disk, publish};
    use sivi_core::diagnostic::Code;
    use std::path::PathBuf;
    use std::sync::mpsc;

    #[test]
    fn the_preview_skips_every_use_of_the_failed_image_only() {
        check_preview_images(&[
            (Some(Code::ImageMissing), false, &[1, 3]),
            (Some(Code::ImageKind), false, &[0, 2]),
            (None, false, &[0, 1, 2, 3]),
        ]);
    }

    #[test]
    fn decoding_distinguishes_the_deck_image_from_the_theme_image() {
        check_preview_images(&[
            (Some(Code::ImageUnreadable), true, &[1, 3]),
            (Some(Code::ImageUnreadable), false, &[0, 2]),
        ]);
    }

    fn check_image_diagnostic(
        diagnostics: &[sivi_core::diagnostic::Diagnostic],
        fault: Option<Code>,
        broken_logo: bool,
    ) {
        let codes: Vec<_> = diagnostics.iter().map(|d| d.code).collect();
        assert_eq!(codes, fault.into_iter().collect::<Vec<_>>());
        if fault == Some(Code::ImageUnreadable) {
            let error = &diagnostics[0];
            let first = if broken_logo { 1 } else { 2 };
            assert_eq!(error.slide.as_ref().map(|s| s.number), Some(first));
            assert_eq!(error.primary.is_none(), broken_logo);
        }
    }

    fn check_preview_images(cases: &[(Option<Code>, bool, &[u32])]) {
        let decor = r#"
[[masters.blank.decor]]
kind = "image"
region = { x = "60pt", y = "496pt", width = "36pt", height = "24pt" }
path = "bay.svg"
"#;
        let theme = format!("{}{decor}", sivi_theme::PLAIN);
        let head = "---\ntitle: Coast\nlang: en\n---";
        let text = "master: blank\n---\nWaves at noon.";
        let figure = "master: figure\n---\n# Inlet\n\n![Shore](bay.svg)";
        let pages = [text, figure, text, figure].join("\n\n---\n");
        let source = format!("{head}\n{pages}\n");
        let water = br#"<svg xmlns="http://www.w3.org/2000/svg" width="30" height="20"><rect width="15" height="20"/></svg>"#;
        let sky = br#"<svg xmlns="http://www.w3.org/2000/svg" width="30" height="20"><rect width="30" height="10"/></svg>"#;
        let broken: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg">"#;
        for &(fault, broken_logo, kept) in cases {
            let slides = tempfile::tempdir().unwrap();
            let styles = tempfile::tempdir().unwrap();
            let deck = slides.path().join("deck.md");
            let mut disk = Disk::default();
            let output = default_output(&deck);
            publish(&mut disk, &output, b"earlier PDF").unwrap();
            publish(&mut disk, &deck, source.as_bytes()).unwrap();
            let style = styles.path().join("theme.toml");
            publish(&mut disk, &style, theme.as_bytes()).unwrap();
            let photo = slides.path().join("bay.svg");
            let logo = styles.path().join("bay.svg");
            if fault != Some(Code::ImageMissing) {
                publish(&mut disk, &logo, if broken_logo { broken } else { sky }).unwrap();
            }
            let payload: &[u8] = if fault == Some(Code::ImageKind) {
                b"invalid"
            } else if fault == Some(Code::ImageUnreadable) && !broken_logo {
                broken
            } else {
                water
            };
            publish(&mut disk, &photo, payload).unwrap();
            let (sender, receiver) = mpsc::channel();
            let settings = BuildSettings::read(&Environment::default()).unwrap();
            let choice = styles.path().to_str().unwrap().to_owned();
            build_in_thread(deck.clone(), Some(choice), settings, sender);
            let Signal::Done(done) = receiver.recv().unwrap() else {
                panic!("expected a preview");
            };
            assert_eq!(done.outcome.failure, None);
            assert_eq!(done.slides.len(), 4);
            check_image_diagnostic(&done.outcome.diagnostics, fault, broken_logo);
            let judged = done.judged.unwrap();
            assert_eq!(done.outcome.product.is_some(), fault.is_none());
            let saved = crate::io::read(&output).unwrap();
            if fault.is_some() {
                assert_eq!(saved, b"earlier PDF");
            } else {
                assert!(saved.starts_with(b"%PDF-"));
                let files: &[&[u8]] = &[source.as_bytes(), theme.as_bytes(), sky, water, sky];
                assert_eq!(judged.ident, crate::digest::sha256_hex(files));
            }
            let measurement = judged.measurement;
            assert_eq!(measurement.pages.0, 4);
            assert_eq!(measurement.slide_pages.len(), 4);
            let mut active: Vec<_> = measurement
                .regions
                .iter()
                .map(|item| item.slide.0)
                .collect();
            active.sort_unstable();
            active.dedup();
            assert_eq!(active, kept);
        }
    }

    #[test]
    fn the_preview_keeps_the_rows_and_pages_between_failures() {
        let dir = tempfile::tempdir().unwrap();
        let deck = dir.path().join("deck.md");
        let output = default_output(&deck);
        publish(&mut Disk::default(), &output, b"already saved").unwrap();
        let head = "---\ntitle: Pages\nlang: en\n---";
        let html = "master: bullets\n---\n# Bay\n\n<aside>Salt</aside>";
        let good = "master: blank\n---\nA shore";
        let typo = "master: bullet\n---\n# Boats\n\n- A yacht";
        let code = format!(
            "master: code\n---\n# Wind\n\n~~~\n{}~~~",
            "Breeze\n".repeat(16)
        );
        for (parts, rows, faults) in [
            ([html, good, typo, code.as_str()], [1, 0, 1, 1], [1, 3, 4]),
            ([code.as_str(), typo, good, html], [1, 1, 0, 1], [4, 2, 1]),
        ] {
            let text = format!("{head}\n{}\n", parts.join("\n\n---\n"));
            publish(&mut Disk::default(), &deck, text.as_bytes()).unwrap();
            let (sender, receiver) = mpsc::channel();
            let settings = BuildSettings::read(&Environment::default()).unwrap();
            build_in_thread(deck.clone(), None, settings, sender);
            let Signal::Done(done) = receiver.recv().unwrap() else {
                panic!("the preview needs the build result");
            };
            assert_eq!(done.outcome.failure, None);
            assert!(done.outcome.product.is_none());
            assert_eq!(crate::io::read(&output).unwrap(), b"already saved");
            assert_eq!(done.slides.len(), 4);
            let measurement = done.judged.unwrap().measurement;
            assert_eq!(measurement.pages.0, 4);
            assert_eq!(measurement.slide_pages.len(), 4);
            for (i, row) in done.slides.iter().enumerate() {
                assert_eq!(row.number, i + 1);
                assert_eq!(row.errors, rows[i]);
                let (slide, page) = measurement.slide_pages[i];
                assert_eq!(usize::try_from(slide.0), Ok(i));
                assert_eq!(usize::try_from(page.0), Ok(row.number));
            }
            assert_eq!(done.outcome.diagnostics.len(), 3);
            let codes = [Code::HtmlBlock, Code::UnknownMaster, Code::VerticalOverflow];
            for (expected, number) in codes.into_iter().zip(faults) {
                assert!(
                    done.outcome.diagnostics.iter().any(|d| {
                        d.code == expected && d.slide.as_ref().unwrap().number == number
                    })
                );
            }
        }
    }

    #[test]
    fn an_overflow_keeps_the_page_for_preview_and_the_last_pdf() {
        let dir = tempfile::tempdir().unwrap();
        let deck = dir.path().join("deck.md");
        let source = include_bytes!("../../../../fixtures/decks/fail-overflow-body/deck.md");
        publish(&mut Disk::default(), &deck, source).unwrap();
        let output = default_output(&deck);
        publish(&mut Disk::default(), &output, b"previous PDF").unwrap();
        let (sender, receiver) = mpsc::channel();
        let settings = BuildSettings::read(&Environment::default()).unwrap();
        build_in_thread(deck, None, settings, sender);
        let Signal::Done(done) = receiver.recv().unwrap() else {
            panic!("the preview needs the build result");
        };
        assert_eq!(done.outcome.failure, None);
        assert!(done.outcome.product.is_none());
        assert!(
            done.outcome
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == Code::VerticalOverflow)
        );
        assert_eq!(done.slides.len(), 1);
        assert!(done.slides[0].errors > 0);
        assert_eq!(crate::io::read(&output).unwrap(), b"previous PDF");
        assert!(done.judged.is_some());
        let measurement = done.judged.unwrap().measurement;
        assert_eq!(measurement.pages.0, 1);
        assert_ne!(measurement.leaves.len(), 0);
    }

    #[test]
    fn a_preview_starts_where_the_selected_slide_begins() {
        use super::{App, MOSAIC_PIXELS_PER_POINT, PICTURE_PIXELS_PER_POINT, Protocol, Rendered};
        use crate::build::{Sink, judge};
        use sivi_core::{measure::PageNumber, protocol::SlideIndex};
        use sivi_typst::render;

        let dir = tempfile::tempdir().unwrap();
        let deck = dir.path().join("deck.md");
        let source = b"---\ntheme: plain\nlang: en\ndefault_master: blank\n---\nFirst\n\n---\n\nExtra\n\n---\n\nLast\n";
        publish(&mut Disk::default(), &deck, source).unwrap();
        let env = Environment::default();
        let settings = || BuildSettings::read(&env).unwrap();
        let request = settings().request(&deck, None, Sink::Nothing);
        let mut judged = judge(&request).1.unwrap();
        assert_eq!(judged.measurement.pages.0, 3);
        judged.measurement.slide_pages = vec![
            (SlideIndex(0), PageNumber(1)),
            (SlideIndex(1), PageNumber(3)),
        ];
        let raster = render::raster(&judged.compiled, 2, MOSAIC_PIXELS_PER_POINT).unwrap();
        let image = render::picture(&judged.compiled, 2, PICTURE_PIXELS_PER_POINT)
            .unwrap()
            .unwrap();
        let mut app = App::new(deck, &env, Protocol::Mosaic, settings());
        app.judged = Some(judged);
        assert!(matches!(app.page(1), Some(Rendered::Pixels(pixels)) if *pixels == raster));
        assert!(app.page(2).is_none());
        for protocol in [Protocol::Kitty, Protocol::Iterm2] {
            app.protocol = protocol;
            app.pages.clear();
            assert!(
                matches!(app.page(1), Some(Rendered::Picture { png, .. }) if *png == image.png)
            );
            assert!(app.page(2).is_none());
        }
    }

    #[test]
    fn only_the_preview_sees_a_measured_page_that_failed_layout() {
        use crate::build::{Sink, for_preview, judge};

        let dir = tempfile::tempdir().unwrap();
        let deck = dir.path().join("deck.md");
        let output = default_output(&deck);
        let source = include_bytes!("../../../../fixtures/decks/fail-overflow-body/deck.md");
        publish(&mut Disk::default(), &deck, source).unwrap();
        let settings = || BuildSettings::read(&Environment::default()).unwrap();
        for sink in [Sink::File(output.clone()), Sink::Stdout, Sink::Nothing] {
            let request = settings().request(&deck, None, sink);
            let (outcome, measured, ..) = for_preview(&request);
            let (strict, accepted) = judge(&request);
            assert!(measured.is_some());
            assert!(accepted.is_none());
            assert_eq!(outcome.diagnostics, strict.diagnostics);
            assert!(
                outcome
                    .diagnostics
                    .iter()
                    .any(|diagnostic| diagnostic.code == Code::VerticalOverflow)
            );
            assert!(outcome.product.is_none());
            assert!(strict.product.is_none());
            assert!(!crate::io::is_file(&output).unwrap());
        }
        publish(&mut Disk::default(), &deck, b"\xff").unwrap();
        let request = settings().request(&deck, None, Sink::Nothing);
        let (invalid, measured, ..) = for_preview(&request);
        assert!(measured.is_none());
        assert!(invalid.product.is_none());
        assert!(super::has_error(&invalid.diagnostics));
    }

    #[test]
    fn the_preview_keeps_a_valid_slide_between_unreadable_and_unbound_slides() {
        use crate::build::{Sink, for_preview, judge};

        let dir = tempfile::tempdir().unwrap();
        let deck = dir.path().join("deck.md");
        let settings = BuildSettings::read(&Environment::default()).unwrap();
        let request = settings.request(&deck, None, Sink::Nothing);
        let mixed = b"---\nlang: en\ntitle: Islands\ndefault_master: blank\n---\n<aside>Bay</aside>\n\n---\n\nCoast\n\n---\nmaster: missing\n---\nRock\n";
        publish(&mut Disk::default(), &deck, mixed).unwrap();
        let (result, preview, ..) = for_preview(&request);
        assert!(result.product.is_none());
        assert!(judge(&request).1.is_none());
        assert_eq!(preview.map(|pages| pages.measurement.pages.0), Some(3));
        let codes: Vec<_> = result.diagnostics.iter().map(|d| d.code).collect();
        assert_eq!(codes.len(), 2);
        assert!(codes.contains(&Code::HtmlBlock));
        assert!(codes.contains(&Code::UnknownMaster));
    }

    #[test]
    fn a_failed_rebuild_keeps_the_kitty_placement_until_the_screen_clears() {
        use super::{Action, App, Effect, Event, Key, Message, Protocol, Shown, Verdict, step};
        use ratatui::layout::Rect;

        let dir = tempfile::tempdir().unwrap();
        let deck = dir.path().join("deck.md");
        let env = Environment::default();
        let settings = BuildSettings::read(&env).unwrap();
        let (sender, receiver) = mpsc::channel();
        build_in_thread(deck.clone(), None, settings.clone(), sender);
        let mut app = App::new(deck, &env, Protocol::Kitty, settings);
        let frame = Rect::new(0, 0, 100, 60);
        let shown = Shown {
            page: 2,
            frame,
            area: Rect::new(2, 1, 24, 8),
        };
        app.shown = Some(shown);
        app.kept = Some(frame);
        app.sent.insert(shown.page);
        app.machine.last = Some(Verdict::Passed);
        app.signal(receiver.recv().unwrap());
        assert_eq!(app.machine.last, Some(Verdict::Failed));
        assert!(app.judged.is_none());
        let request = step(app.machine, Event::Key(Action::OpenPdf));
        assert_eq!(request.effect, Some(Effect::Note(Message::NothingToOpen)));
        assert_eq!(app.shown, Some(shown));
        assert_eq!(app.kept, Some(frame));
        assert_eq!(app.sent.len(), 0);
        app.key(Key::Resize);
        assert_eq!(app.shown, Some(shown));
        let expected = super::preview::kitty_clear(super::preview::kitty_image(shown.page));
        let failure = app.place_image(frame, |bytes| {
            assert_eq!(bytes, expected);
            Err(std::io::Error::other("terminal unavailable"))
        });
        assert!(failure.is_err());
        assert_eq!(app.shown, Some(shown));
        let mut sent = Vec::new();
        app.place_image(frame, |bytes| {
            sent.extend_from_slice(bytes);
            Ok(())
        })
        .unwrap();
        assert_eq!(sent, expected);
        assert_eq!(app.shown, None);
        app.place_image(frame, |_| panic!("the image already disappeared"))
            .unwrap();
    }

    #[test]
    fn the_epoch_controls_the_creation_date_in_both_builds() {
        let dir = tempfile::tempdir().unwrap();
        let deck = dir.path().join("deck.md");
        let source = b"---\ntheme: plain\nlang: en\ntitle: Review\ndate: 2026-10-13\n---\nmaster: title\n---\n# Review\n\nAgenda\n";
        publish(&mut Disk::default(), &deck, source).unwrap();
        for epoch in [None, Some("951782400")] {
            let environment = Environment {
                source_date_epoch: epoch.map(String::from),
                ..Environment::default()
            };
            let (sender, receiver) = mpsc::channel();
            let settings = BuildSettings::read(&environment).unwrap();
            build_in_thread(deck.clone(), None, settings, sender);
            let Signal::Done(done) = receiver.recv().unwrap() else {
                panic!("the build must return a result");
            };
            assert_eq!(done.outcome.failure, None);
            assert!(done.outcome.product.is_some());
            let file = crate::io::read(&default_output(&deck)).unwrap();
            let arguments = Arguments {
                command: Command::Build {
                    deck: deck.clone(),
                    output: Some(PathBuf::from("-")),
                    theme: None,
                    rendering: Rendering::default(),
                },
            };
            let command = run(arguments, &environment);
            assert_eq!(command.code, SUCCESS_EXIT_CODE, "{}", command.stderr);
            assert!(file.starts_with(b"%PDF-"));
            assert!(
                command.stdout == file,
                "both builds must write the same PDF"
            );
            let pdf = String::from_utf8_lossy(&file);
            assert_eq!(pdf.contains("/CreationDate"), epoch.is_some());
            assert_eq!(pdf.contains("<xmp:CreateDate>"), epoch.is_some());
            if epoch.is_some() {
                assert!(pdf.contains("/CreationDate(D:20000229000000Z)"));
                assert!(pdf.contains("<xmp:CreateDate>2000-02-29T00:00:00+00:00</xmp:CreateDate>"));
            }
        }
    }
}
