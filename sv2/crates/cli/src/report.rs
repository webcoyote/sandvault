//! What `sv2 profile migrate` and `sv2 profile repair` say about a workspace: an overview
//! on the terminal, and everything in a log file.
//!
//! A real workspace holds about a million files, and a list of each one
//! moved, skipped, or copied would bury what needs doing. So the terminal
//! gets one line for each step with its result, then a numbered list of
//! what needs the user's attention; every detail goes into the log. Long
//! steps show a line of progress on a terminal.
//!
//! On a terminal text is wrapped to the terminal's full width, while
//! paths and commands are kept whole so they can be copied; what sv2 says
//! is kept short so that it seldom needs to be. Elsewhere (a pipe, a file, the log) every line is whole. Color
//! follows `color.rs` (on a terminal, unless `--color` or `NO_COLOR` says
//! otherwise), and nothing depends on it: marks, headings and numbers read
//! the same without. The log gets the same text without color.
//!
//! The log is in `~/.local/state/sandvault2/logs`, which is the host
//! user's alone; it is made new for each run and never written through a
//! link.

use std::fs::File;
use std::io::{BufWriter, IsTerminal, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use sv2_common::Error;
use sv2_common::Obelus;

/// Where the logs go, below the home directory.
pub const LOGS: &str = ".local/state/sandvault2/logs";

/// How many names a list on the terminal shows before "and N more".
pub const SHOWN: usize = 3;

/// How many lines of something's own output the terminal shows.
pub const LAST_LINES: usize = 5;

/// How often the line of progress is redrawn.
const TICK: Duration = Duration::from_millis(100);

/// Erase the line the cursor is on, and go to its start.
const ERASE: &str = "\r\x1b[2K";

/// The width taken for a terminal that does not tell its own.
const DEFAULT_WIDTH: usize = 80;
/// The narrowest terminal text is wrapped for: below it, indented lines
/// would hold a word or two, so lines are whole and the terminal wraps them.
const MIN_WIDTH: usize = 40;

/// Where a row's text starts, after `  label:`, as a field's value does in
/// what other commands say (`said.rs`); a step's, after its mark too.
const ROW_INDENT: usize = 15;
const STEP_INDENT: usize = ROW_INDENT + 2;
/// Where the text of a numbered item starts, after `  1. `.
const ITEM_INDENT: usize = 5;

/// How a piece of text looks. Only the 16 standard colors are used, so
/// that the user's terminal theme decides what they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Plain,
    Bold,
    /// What is there for context.
    Dim,
    Path,
    Good,
    /// Something for the user to do.
    Warn,
    WarnBold,
    /// Something that stopped.
    Bad,
    BadBold,
    /// An error's obelus: dim, and on the line of the word before it.
    Obelus,
}

impl Look {
    fn sgr(self) -> &'static str {
        match self {
            Look::Plain => "",
            Look::Bold => "1",
            Look::Dim => "2",
            Look::Path => "36",
            Look::Good => "32",
            Look::Warn => "33",
            Look::WarnBold => "1;33",
            Look::Bad => "31",
            Look::BadBold => "1;31",
            Look::Obelus => "2",
        }
    }
}

/// Text in pieces, each with its look.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text(Vec<(Look, String)>);

impl Text {
    pub fn new() -> Text {
        Text(Vec::new())
    }

    pub fn add(mut self, look: Look, s: impl Into<String>) -> Text {
        self.push(look, s);
        self
    }

    pub fn plain(self, s: impl Into<String>) -> Text {
        self.add(Look::Plain, s)
    }

    pub fn bold(self, s: impl Into<String>) -> Text {
        self.add(Look::Bold, s)
    }

    pub fn dim(self, s: impl Into<String>) -> Text {
        self.add(Look::Dim, s)
    }

    pub fn path(self, s: impl Into<String>) -> Text {
        self.add(Look::Path, s)
    }

    /// The obelus of an error, at the end of it after a space: never on a
    /// line of its own.
    pub fn obelus(self, o: Obelus) -> Text {
        self.plain(" ").add(Look::Obelus, format!("({})", o.0))
    }

    /// An error, in red, and its obelus.
    pub fn failure(self, e: &Error) -> Text {
        self.add(Look::Bad, e.message())
            .plain(" ")
            .add(Look::Obelus, format!("({})", e.obelus()))
    }

    pub fn push(&mut self, look: Look, s: impl Into<String>) {
        let s = s.into();
        if !s.is_empty() {
            self.0.push((look, s));
        }
    }

    pub fn append(mut self, other: Text) -> Text {
        self.0.extend(other.0);
        self
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Without looks, as the log has it.
    pub fn to_plain(&self) -> String {
        self.0.iter().map(|(_, s)| s.as_str()).collect()
    }

    pub(crate) fn width(&self) -> usize {
        self.0.iter().map(|(_, s)| s.chars().count()).sum()
    }

    /// With the escapes of each look, or without them.
    pub(crate) fn render(&self, color: bool) -> String {
        let mut out = String::new();
        for (look, s) in &self.0 {
            if color && *look != Look::Plain {
                out.push_str(&format!("\x1b[{}m{s}\x1b[0m", look.sgr()));
            } else {
                out.push_str(s);
            }
        }
        out
    }

    /// Lines of at most `width` columns: the first starts at column
    /// `first`, the others are for column `rest`. A word longer than a line
    /// is not broken.
    pub(crate) fn wrap(&self, width: usize, first: usize, rest: usize) -> Vec<Text> {
        // What fits is kept as it is, spaces and all.
        if first + self.width() <= width {
            return vec![self.clone()];
        }
        let mut words: Vec<Text> = Vec::new();
        let mut word = Text::new();
        for (look, s) in &self.0 {
            if *look == Look::Obelus {
                // With the word before it, which ends the error.
                let mut w = if word.is_empty() {
                    words.pop().unwrap_or_default()
                } else {
                    std::mem::take(&mut word)
                };
                w.push(Look::Plain, " ");
                w.push(Look::Obelus, s.as_str());
                word = w;
                continue;
            }
            for (i, piece) in s.split(' ').enumerate() {
                if i > 0 && !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                word.push(*look, piece);
            }
        }
        if !word.is_empty() {
            words.push(word);
        }
        let mut lines = Vec::new();
        let (mut line, mut used, mut count) = (Text::new(), first, 0);
        for w in words {
            let ww = w.width();
            // A word wider than any line (a long path) starts a line of its
            // own, unless that would leave one word alone on the line
            // before it ("in" before the path): it overflows either way.
            let too_wide = rest + ww > width;
            let alone = count == 1 && used < width;
            if !line.is_empty() && used + 1 + ww > width && !(too_wide && alone) {
                lines.push(std::mem::take(&mut line));
                (used, count) = (rest, 0);
            }
            if !line.is_empty() {
                line.push(Look::Plain, " ");
                used += 1;
            }
            used += ww;
            count += 1;
            line = line.append(w);
        }
        lines.push(line);
        lines
    }
}

impl From<&str> for Text {
    fn from(s: &str) -> Text {
        Text::new().plain(s)
    }
}

impl From<String> for Text {
    fn from(s: String) -> Text {
        Text::new().plain(s)
    }
}

/// The mark at the start of a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Done,
    /// Done, with something for the user to do.
    Warn,
    Failed,
    /// Nothing was done; there is something to know.
    Info,
}

/// Something for the user to do: paragraphs, with paths and commands kept
/// on lines of their own.
#[derive(Clone, Debug, Default)]
pub struct Item(Vec<Block>);

#[derive(Clone, Debug)]
enum Block {
    Text(Text),
    Path(String),
    /// A command, in lines; the lines after the first continue it.
    Command(Vec<String>),
}

impl Item {
    pub fn new(text: impl Into<Text>) -> Item {
        Item(vec![Block::Text(text.into())])
    }

    /// `text` before what the item has.
    pub fn before(mut self, text: impl Into<Text>) -> Item {
        self.0.insert(0, Block::Text(text.into()));
        self
    }

    pub fn text(mut self, text: impl Into<Text>) -> Item {
        self.0.push(Block::Text(text.into()));
        self
    }

    pub fn path(mut self, path: impl Into<String>) -> Item {
        self.0.push(Block::Path(path.into()));
        self
    }

    pub fn command(mut self, lines: &[&str]) -> Item {
        self.0.push(Block::Command(
            lines.iter().map(|l| l.to_string()).collect(),
        ));
        self
    }
}

/// Which stream a line goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    Out,
    Err,
}

/// How a stream is drawn on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Style {
    pub(crate) color: bool,
    pub(crate) unicode: bool,
    /// Where lines are wrapped; `usize::MAX`, not at all.
    pub(crate) width: usize,
}

impl Style {
    pub(crate) fn of(stream: Stream) -> Style {
        let (tty, fd) = match stream {
            Stream::Out => (
                std::io::stdout().is_terminal(),
                std::io::stdout().as_raw_fd(),
            ),
            Stream::Err => (
                std::io::stderr().is_terminal(),
                std::io::stderr().as_raw_fd(),
            ),
        };
        Style {
            // --color, NO_COLOR, CLICOLOR_FORCE and the terminal: color.rs.
            color: crate::color::enabled(stream),
            unicode: utf8_locale(),
            // Wrapped for a reader only, to the terminal's full width: in a
            // pipe, a file or the log, a line is whole, for grep and the like.
            width: if tty {
                wrap_width(columns(fd))
            } else {
                usize::MAX
            },
        }
    }

    pub(crate) fn mark(self, mark: Mark) -> Text {
        let (u, a, look) = match mark {
            Mark::Done => ("✓", "+", Look::Good),
            Mark::Warn => ("!", "!", Look::Warn),
            Mark::Failed => ("✗", "x", Look::Bad),
            Mark::Info => ("·", "-", Look::Dim),
        };
        Text::new().add(look, if self.unicode { u } else { a })
    }
}

/// Whether the locale's characters are UTF-8, so that `✓` and `→` show.
fn utf8_locale() -> bool {
    ["LC_ALL", "LC_CTYPE", "LANG"]
        .iter()
        .filter_map(std::env::var_os)
        .find(|v| !v.is_empty())
        .is_some_and(|v| {
            let v = v.to_string_lossy().to_ascii_lowercase();
            v.contains("utf-8") || v.contains("utf8")
        })
}

/// Where lines are wrapped on a terminal of `columns`: at its edge.
fn wrap_width(columns: Option<usize>) -> usize {
    match columns.unwrap_or(DEFAULT_WIDTH) {
        c if c < MIN_WIDTH => usize::MAX,
        c => c,
    }
}

/// The width of the terminal on `fd`.
fn columns(fd: i32) -> Option<usize> {
    // SAFETY: winsize is plain integers, for which all zeroes is valid.
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    // SAFETY: TIOCGWINSZ writes a winsize into the one given.
    let ok = unsafe { libc::ioctl(fd, libc::TIOCGWINSZ, &mut ws) } == 0;
    (ok && ws.ws_col > 0).then_some(usize::from(ws.ws_col))
}

/// A line of progress on standard error, when it is a terminal.
pub struct Progress {
    terminal: bool,
    /// Whether a line of progress is on the terminal now.
    drawn: bool,
    last: Option<Instant>,
}

impl Progress {
    /// Drawn only when standard error is a terminal: in a pipe, a file or
    /// a log a line of progress is noise.
    pub fn new() -> Progress {
        Progress::on(std::io::stderr().is_terminal())
    }

    fn on(terminal: bool) -> Progress {
        Progress {
            terminal,
            drawn: false,
            last: None,
        }
    }

    /// Draw `text`, at most every `TICK`; it is only made when it is drawn.
    pub fn show(&mut self, text: impl FnOnce() -> String) {
        if self.last.is_some_and(|t| t.elapsed() < TICK) {
            return;
        }
        self.draw(&text());
    }

    /// Draw `text` now: a new phase, which must not wait for the next tick.
    pub fn now(&mut self, text: &str) {
        self.draw(text);
    }

    fn draw(&mut self, text: &str) {
        if !self.terminal {
            return;
        }
        self.last = Some(Instant::now());
        let style = Style::of(Stream::Err);
        let mut line: String = text.chars().take(style.width.saturating_sub(1)).collect();
        if style.color {
            line = format!("\x1b[2m{line}\x1b[0m");
        }
        eprint!("{ERASE}{line}");
        let _ = std::io::stderr().flush();
        self.drawn = true;
    }

    /// Take the line off the terminal.
    pub fn erase(&mut self) {
        if self.drawn {
            eprint!("{ERASE}");
            let _ = std::io::stderr().flush();
            self.drawn = false;
        }
        self.last = None;
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        self.erase();
    }
}

/// `Repairing  412,880 files  8,900/s`: the progress of a walk
/// that started at `since`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a rate to show: `as` saturates, and the fraction is not wanted"
)]
pub fn walking(what: &str, n: u64, since: Instant) -> String {
    let secs = since.elapsed().as_secs_f64();
    let rate = if secs >= 1.0 {
        format!("  {}/s", grouped((n as f64 / secs) as u64))
    } else {
        String::new()
    };
    format!("{what}  {} files{rate}", grouped(n))
}

/// The log of a run, open.
struct Log {
    file: BufWriter<File>,
    /// As the user is shown it: `~/...`.
    shown: String,
    /// Where it is, for a link to it.
    path: std::path::PathBuf,
    /// The first error writing it; later ones are not looked at.
    error: Option<std::io::Error>,
}

pub struct Report {
    /// `None` when the run keeps none, or it could not be made.
    log: Option<Log>,
    progress: Progress,
    /// Where the overview goes. Standard error for a run whose standard
    /// output may be a session's.
    out: Stream,
    out_style: Style,
    err_style: Style,
    items: Vec<Item>,
    /// Lines for `out` held back while the run works (`hold`), so that
    /// the steps' results come together after its lines of progress.
    held: Option<Vec<Text>>,
    /// Whether a finished line of progress is on the terminal.
    finished: bool,
}

impl Report {
    /// A report with no log.
    pub fn terminal(out: Stream) -> Report {
        Report {
            log: None,
            progress: Progress::new(),
            out,
            out_style: Style::of(out),
            err_style: Style::of(Stream::Err),
            items: Vec::new(),
            held: None,
            finished: false,
        }
    }

    /// A report with a new log, named for what runs (`migrate-PROFILE`,
    /// `repair-PROFILE`) and when.
    pub fn open(home: &Path, what: &str, out: Stream) -> Result<Report, Error> {
        let dir = home.join(LOGS);
        std::fs::create_dir_all(&dir).map_err(|e| {
            Error::new(
                format!("cannot create {}: {e}", dir.display()),
                Obelus("bashful pretzel"),
            )
        })?;
        let stamp = now();
        let mut n = 1;
        loop {
            let name = if n == 1 {
                format!("{what}-{stamp}.log")
            } else {
                format!("{what}-{stamp}-{n}.log")
            };
            let path = dir.join(name);
            let opened = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&path);
            match opened {
                Ok(f) => {
                    let mut report = Report::terminal(out);
                    report.log = Some(Log {
                        file: BufWriter::new(f),
                        shown: tilde(&path, home),
                        path: path.clone(),
                        error: None,
                    });
                    return Ok(report);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 100 => n += 1,
                Err(e) => {
                    return Err(Error::new(
                        format!("cannot create {}: {e}", path.display()),
                        Obelus("raucous kumquat"),
                    ))
                }
            }
        }
    }

    /// `open`, or when the log cannot be made, a report without one, after
    /// saying why.
    pub fn open_or_terminal(home: Option<&Path>, what: &str, out: Stream) -> Report {
        let opened = match home {
            Some(home) => Report::open(home, what, out),
            None => Err(Error::new(
                "cannot find your home directory for the log",
                Obelus("jovial chinchilla"),
            )),
        };
        opened.unwrap_or_else(|e| {
            crate::warn(&e.context(|m| format!("{m}; only an overview is shown")));
            Report::terminal(out)
        })
    }

    /// Whether there is a log to point to.
    pub fn has_log(&self) -> bool {
        self.log.is_some()
    }

    /// Into the log only.
    pub fn log(&mut self, line: &str) {
        if let Some(log) = self.log.as_mut().filter(|l| l.error.is_none()) {
            if let Err(e) = writeln!(log.file, "{line}") {
                log.error = Some(e);
            }
        }
    }

    fn write(&mut self, stream: Stream, line: &Text) {
        if let (true, Some(held)) = (stream == self.out, self.held.as_mut()) {
            held.push(line.clone());
            self.log(&line.to_plain());
            return;
        }
        self.print(stream, line);
        self.log(&line.to_plain());
    }

    /// `line` on `stream`, now.
    fn print(&mut self, stream: Stream, line: &Text) {
        self.progress.erase();
        let style = match stream {
            Stream::Out => self.out_style,
            Stream::Err => self.err_style,
        };
        let text = line.render(style.color);
        match stream {
            Stream::Out => println!("{text}"),
            Stream::Err => eprintln!("{text}"),
        }
    }

    /// Hold back what goes to the overview's stream until `release`.
    pub fn hold(&mut self) {
        self.held.get_or_insert_with(Vec::new);
    }

    /// What `hold` held back, after a blank line when finished lines of
    /// progress are above it.
    pub fn release(&mut self) {
        let Some(lines) = self.held.take() else {
            return;
        };
        if self.finished && !lines.is_empty() {
            self.print(self.out, &Text::new());
        }
        for line in &lines {
            self.print(self.out, line);
        }
    }

    /// A step is done: on a terminal its line of progress, `text`, stays,
    /// with how long it took; in the log, either way.
    pub fn finish(&mut self, text: &str, since: Instant) {
        self.done(&format!("{text}  {}", took(since.elapsed())));
    }

    /// The line of a step that is over, done or not, as `finish` keeps it,
    /// without a time: one that did not run says why, so that no step's
    /// number is missing.
    pub fn done(&mut self, line: &str) {
        self.log(line);
        if self.progress.terminal {
            self.progress.erase();
            let line = Text::new().dim(line);
            eprintln!("{}", line.render(self.err_style.color));
            self.finished = true;
        }
    }

    fn width(&self, stream: Stream) -> usize {
        match stream {
            Stream::Out => self.out_style.width,
            Stream::Err => self.err_style.width,
        }
    }

    pub fn blank(&mut self) {
        self.write(self.out, &Text::new());
    }

    /// The first line, as every block of sv2 starts: `sv2: ACTION NAME`.
    /// `note`, if not empty, is dim after the name.
    pub fn header(&mut self, action: &str, name: &str, note: &str) {
        let mut text = Text::new()
            .plain("sv2: ")
            .plain(action)
            .plain(" ")
            .add(Look::Good, name);
        if !note.is_empty() {
            text = text.plain(" ").dim(note);
        }
        self.write(self.out, &text);
    }

    /// `  label:      ✓ text`, then `details`, each on lines of their own
    /// below the text: a key as in what other commands say, then the mark.
    pub fn step(&mut self, mark: Mark, label: &str, text: Text, details: &[Text]) {
        let prefix = Self::key(label)
            .append(self.out_style.mark(mark))
            .plain(" ");
        self.lines(prefix, STEP_INDENT, &text, details);
    }

    /// `  label:      text`: a field, or what a dry run would do.
    pub fn row(&mut self, label: &str, text: Text, details: &[Text]) {
        self.lines(Self::key(label), ROW_INDENT, &text, details);
    }

    /// `  label:` and the spaces up to where values start.
    fn key(label: &str) -> Text {
        let key = format!("{}:", label.to_lowercase());
        Text::new().plain(format!("  {key:<width$} ", width = ROW_INDENT - 3))
    }

    fn lines(&mut self, prefix: Text, indent: usize, text: &Text, details: &[Text]) {
        let width = self.width(self.out);
        let pad = " ".repeat(indent);
        for (i, line) in text.wrap(width, indent, indent).into_iter().enumerate() {
            let start = if i == 0 {
                prefix.clone()
            } else {
                Text::from(pad.as_str())
            };
            self.write(self.out, &start.append(line));
        }
        for detail in details {
            for line in detail.wrap(width, indent, indent) {
                self.write(self.out, &Text::from(pad.as_str()).append(line));
            }
        }
    }

    /// A line, whole: not wrapped.
    pub fn line(&mut self, text: Text) {
        self.write(self.out, &text);
    }

    /// A paragraph, wrapped.
    pub fn para(&mut self, text: Text) {
        let width = self.width(self.out);
        for line in text.wrap(width, 0, 0) {
            self.write(self.out, &line);
        }
    }

    /// Something for the user to do, shown by `items`.
    pub fn attention(&mut self, item: Item) {
        self.items.push(item);
    }

    /// Under `heading`, what `attention` gathered: numbered, or with
    /// bullets. Nothing when there is nothing.
    pub fn items(&mut self, heading: &str, numbered: bool) {
        let indent = if numbered {
            ITEM_INDENT
        } else {
            ITEM_INDENT - 1
        };
        if self.items.is_empty() {
            return;
        }
        let items = std::mem::take(&mut self.items);
        self.blank();
        self.write(self.out, &Text::new().add(Look::WarnBold, heading));
        for (i, item) in items.iter().enumerate() {
            self.blank();
            let bullet = if numbered {
                format!("{}.", i + 1)
            } else if self.out_style.unicode {
                "•".to_string()
            } else {
                "*".to_string()
            };
            let lead = Text::new()
                .plain("  ")
                .add(Look::Warn, format!("{bullet:<width$}", width = indent - 3))
                .plain(" ");
            self.blocks(self.out, lead, indent, item);
        }
    }

    /// The blocks of `item`, its text at column `indent`; the first line
    /// starts with `lead`.
    fn blocks(&mut self, stream: Stream, lead: Text, indent: usize, item: &Item) {
        let width = self.width(stream);
        let pad = |n: usize| Text::from(" ".repeat(n));
        let mut lead = Some(lead);
        for block in &item.0 {
            let mut start = |n: usize| lead.take().unwrap_or_else(|| pad(n));
            match block {
                Block::Text(text) => {
                    for line in text.wrap(width, indent, indent) {
                        let s = start(indent);
                        self.write(stream, &s.append(line));
                    }
                }
                Block::Path(p) => {
                    let s = start(indent + 2);
                    self.write(stream, &s.path(p.as_str()));
                }
                Block::Command(lines) => {
                    for (i, line) in lines.iter().enumerate() {
                        let s = if i == 0 {
                            start(indent + 2).dim("$ ")
                        } else {
                            pad(indent + 4)
                        };
                        self.write(stream, &s.bold(line.as_str()));
                    }
                }
            }
        }
    }

    /// An error that ends the run, on standard error: `✗ Error:` and
    /// `text`, which ends with its obelus when it has one (docs/OBELUS.md),
    /// then what to do about it.
    pub fn fatal(&mut self, text: Text, then: Option<Item>) -> ExitCode {
        let text = Text::new()
            .add(Look::BadBold, "Error:")
            .plain(" ")
            .append(text);
        let width = self.width(Stream::Err);
        let mark = self.err_style.mark(Mark::Failed);
        for (i, line) in text.wrap(width, 4, 4).into_iter().enumerate() {
            let start = if i == 0 {
                Text::new().plain("  ").append(mark.clone()).plain(" ")
            } else {
                Text::from("    ")
            };
            self.write(Stream::Err, &start.append(line));
        }
        if let Some(item) = then {
            self.write(Stream::Err, &Text::new());
            self.blocks(Stream::Err, Text::from("    "), 4, &item);
        }
        ExitCode::FAILURE
    }

    /// `fatal` for an error, in red, and its obelus.
    pub fn fail(&mut self, e: &Error) -> ExitCode {
        self.fatal(Text::new().failure(e), None)
    }

    /// A line of progress on the terminal; see `Progress::show`.
    pub fn progress(&mut self, text: impl FnOnce() -> String) {
        self.progress.show(text);
    }

    /// A line of progress for a new phase, drawn at once.
    pub fn progress_now(&mut self, text: &str) {
        self.progress.now(text);
    }

    /// The line of progress, for a repair's `show_pass`.
    pub fn progress_line(&mut self) -> &mut Progress {
        &mut self.progress
    }

    /// Take the line of progress off the terminal.
    pub fn erase(&mut self) {
        self.progress.erase();
    }
}

/// The end of the run, however it ends: where the log is, or what went
/// wrong with it. Writing the log never fails the run: what it records is
/// done.
impl Drop for Report {
    fn drop(&mut self) {
        self.progress.erase();
        // A run that stopped early still shows what it did.
        self.release();
        let Some(log) = self.log.as_mut() else {
            return;
        };
        if log.error.is_none() {
            if let Err(e) = log.file.flush() {
                log.error = Some(e);
            }
        }
        let color = self.out_style.color;
        // On a terminal (where color is), the path is a link to the file:
        // a click opens it where the terminal knows links (OSC 8), and
        // elsewhere the escapes show nothing.
        let mut path = Text::new().path(log.shown.as_str()).render(color);
        if color {
            path = hyperlink(&file_url(&log.path), &path);
        }
        let mut text = Text::new().dim("Log:").plain(" ").render(color) + &path;
        if let Some(e) = &log.error {
            text += &Text::new()
                .add(Look::Warn, format!(" (not all of it was written: {e})"))
                .render(color);
        }
        match self.out {
            Stream::Out => println!("\n{text}"),
            Stream::Err => eprintln!("\n{text}"),
        }
    }
}

/// `text`, as a link to `url` (OSC 8).
fn hyperlink(url: &str, text: &str) -> String {
    format!("\x1b]8;;{url}\x1b\\{text}\x1b]8;;\x1b\\")
}

/// A `file://` URL for `path`, with every byte but the safe ones
/// percent-encoded: no escape, space or control can end the link early.
fn file_url(path: &Path) -> String {
    let mut url = String::from("file://");
    for &b in std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()) {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            url.push(char::from(b));
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    url
}

/// How long a step took: `0.1s`, `42s`, `1m48s`.
pub fn took(d: Duration) -> String {
    let secs = d.as_secs_f64();
    if secs < 10.0 {
        format!("{secs:.1}s")
    } else if secs < 60.0 {
        format!("{}s", d.as_secs())
    } else {
        let s = d.as_secs();
        format!("{}m{:02}s", s / 60, s % 60)
    }
}

/// `path`, with the home directory written `~`.
pub fn tilde(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// `n` and the noun for it: `1 entry`, `2 entries`.
pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", grouped(n as u64), if n == 1 { one } else { many })
}

/// `1234567` as `1,234,567`.
pub fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The first few of `names`, and how many more: `a, b, c, and 34 more`.
pub fn some_of(names: &[String]) -> String {
    let mut s = names
        .iter()
        .take(SHOWN)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if names.len() > SHOWN {
        s.push_str(&format!(
            ", and {} more",
            grouped((names.len() - SHOWN) as u64)
        ));
    }
    s
}

/// Text the sandbox chose (a name, a line it wrote), safe for the terminal
/// and the log: control characters are written as escapes.
pub fn escaped(text: &[u8]) -> String {
    let mut out = String::new();
    for c in String::from_utf8_lossy(text).chars() {
        if c.is_control() && c != '\t' {
            out.extend(c.escape_default());
        } else {
            out.push(c);
        }
    }
    out
}

/// The local time as `YYYYMMDD-HHMMSS`.
fn now() -> String {
    // SAFETY: a null pointer asks time only for its result.
    let now = unsafe { libc::time(std::ptr::null_mut()) };
    // SAFETY: tm is plain integers (and a pointer that may be null), for
    // which all zeroes is a valid value.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are to live locals of the right types.
    unsafe { libc::localtime_r(&now, &mut tm) };
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

/// Where the log of the run for `home` is, for tests that read it.
#[cfg(test)]
pub fn path_of(report: &Report, home: &Path) -> Option<std::path::PathBuf> {
    report
        .log
        .as_ref()
        .map(|l| home.join(l.shown.trim_start_matches("~/")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With standard error in a pipe or a file, no step draws a line of
    /// progress, the first of a phase (`now`) included.
    #[test]
    fn text_takes_the_terminal_s_full_width() {
        assert_eq!(wrap_width(Some(200)), 200);
        assert_eq!(wrap_width(Some(80)), 80);
        assert_eq!(wrap_width(Some(MIN_WIDTH)), MIN_WIDTH);
        assert_eq!(wrap_width(Some(MIN_WIDTH - 1)), usize::MAX);
        assert_eq!(wrap_width(None), DEFAULT_WIDTH);
    }

    #[test]
    fn no_progress_when_stderr_is_not_a_terminal() {
        let mut p = Progress::on(false);
        p.now("Repairing");
        p.show(|| walking("Repairing", 12, Instant::now()));
        assert!(!p.drawn);
        assert!(p.last.is_none());
        p.erase();
        assert!(!p.drawn);
    }

    #[test]
    fn durations() {
        let d = |ms: u64| took(Duration::from_millis(ms));
        assert_eq!(d(120), "0.1s");
        assert_eq!(d(9_940), "9.9s");
        assert_eq!(d(42_300), "42s");
        assert_eq!(d(108_000), "1m48s");
        assert_eq!(d(3_605_000), "60m05s");
    }

    #[test]
    fn held_lines_come_after_and_are_logged_in_order() {
        let home = std::env::temp_dir().join(format!("sv2-held-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let mut r = Report::open(&home, "migrate-h", Stream::Out).unwrap();
        let log = path_of(&r, &home).unwrap();
        r.hold();
        r.step(Mark::Done, "Move", Text::from("3 entries moved"), &[]);
        assert_eq!(r.held.as_ref().map(Vec::len), Some(1));
        r.finish("[1/4] Moving  3 of 3", Instant::now());
        r.release();
        assert!(r.held.is_none());
        drop(r);
        let text = std::fs::read_to_string(&log).unwrap();
        let _ = std::fs::remove_dir_all(&home);
        let step = text.find("  move:        ").expect(&text);
        let done = text.find("[1/4] Moving  3 of 3  0.0s").expect(&text);
        assert!(
            step < done,
            "the log keeps the order things happened in: {text}"
        );
    }

    #[test]
    fn numbers_nouns_and_lists() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1000), "1,000");
        assert_eq!(grouped(1234567), "1,234,567");
        assert_eq!(count(1, "entry", "entries"), "1 entry");
        assert_eq!(count(0, "entry", "entries"), "0 entries");
        assert_eq!(count(12345, "file", "files"), "12,345 files");
        let names = |n: usize| (0..n).map(|i| format!("n{i}")).collect::<Vec<_>>();
        assert_eq!(some_of(&names(2)), "n0, n1");
        assert_eq!(some_of(&names(3)), "n0, n1, n2");
        assert_eq!(some_of(&names(5)), "n0, n1, n2, and 2 more");
    }

    #[test]
    fn the_log_is_a_link_that_nothing_in_its_name_can_end() {
        assert_eq!(
            file_url(Path::new(
                "/Users/pat/.local/state/sandvault2/logs/repair-a_b-1.log"
            )),
            "file:///Users/pat/.local/state/sandvault2/logs/repair-a_b-1.log"
        );
        assert_eq!(
            file_url(Path::new("/a b/\x1b]8;;x\x07/é")),
            "file:///a%20b/%1B%5D8%3B%3Bx%07/%C3%A9"
        );
        assert_eq!(
            hyperlink("file:///l", "~/l"),
            "\x1b]8;;file:///l\x1b\\~/l\x1b]8;;\x1b\\"
        );
    }

    #[test]
    fn what_the_sandbox_wrote_cannot_steer_the_terminal() {
        assert_eq!(escaped(b"plain\ttext"), "plain\ttext");
        assert_eq!(escaped(b"\x1b[2Jgone\r"), "\\u{1b}[2Jgone\\r");
        assert_eq!(escaped(b"\xffx"), "\u{fffd}x");
    }

    #[test]
    fn text_wraps_at_words_and_keeps_its_looks() {
        let t = Text::new()
            .plain("one two ")
            .path("/a/long/path")
            .plain(", three four five");
        let lines: Vec<String> = t.wrap(25, 4, 6).iter().map(Text::to_plain).collect();
        assert_eq!(t.wrap(24, 4, 6).len(), 3);
        assert_eq!(lines, ["one two /a/long/path,", "three four five"]);
        let first = &t.wrap(25, 4, 6)[0];
        assert!(
            first.0.contains(&(Look::Path, "/a/long/path".to_string())),
            "{first:?}"
        );
        // A word wider than the line stays whole, on a line of its own,
        // unless that leaves one word alone on the line before it.
        let y = "y".repeat(30);
        let long = Text::from(format!("one two three four in {y} z"));
        let lines: Vec<String> = long.wrap(20, 4, 4).iter().map(Text::to_plain).collect();
        assert_eq!(lines, ["one two three", "four in", &y, "z"]);
        let lines: Vec<String> = long.wrap(22, 4, 4).iter().map(Text::to_plain).collect();
        assert_eq!(lines, ["one two three four", &format!("in {y}"), "z"]);
        // Two in a row do not share a line.
        let two = Text::from("y".repeat(30) + " " + &"w".repeat(30));
        assert_eq!(two.wrap(20, 0, 0).len(), 2);
        // An obelus stays with the end of its error.
        let error = Text::new()
            .plain("Stopped before moving anything: 412 directories do not belong to you.")
            .add(Look::Obelus, "(two words)");
        let lines: Vec<String> = error.wrap(76, 4, 4).iter().map(Text::to_plain).collect();
        assert_eq!(
            lines,
            [
                "Stopped before moving anything: 412 directories do not belong to",
                "you. (two words)"
            ]
        );
        // Color only when asked for.
        assert_eq!(Text::new().bold("b").plain("p").render(false), "bp");
        assert_eq!(
            Text::new().bold("b").plain("p").render(true),
            "\x1b[1mb\x1b[0mp"
        );
    }

    #[test]
    fn the_log_has_every_line_and_is_never_reused() {
        let home = std::env::temp_dir().join(format!("sv2-report-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let mut a = Report::open(&home, "migrate-p", Stream::Out).unwrap();
        let b = Report::open(&home, "migrate-p", Stream::Out).unwrap();
        let (pa, pb) = (path_of(&a, &home).unwrap(), path_of(&b, &home).unwrap());
        assert_ne!(pa, pb);
        assert!(
            pa.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("migrate-p-"),
            "{pa:?}"
        );
        a.step(Mark::Done, "Move", Text::from("3 entries moved"), &[]);
        a.log("moved \"x\"");
        a.attention(Item::new("do this").command(&["sv2 profile repair PATH"]));
        a.items("Needs your attention", true);
        drop(a);
        let text = std::fs::read_to_string(&pa).unwrap();
        assert!(text.contains("  move:        "), "{text}");
        assert!(text.contains(" 3 entries moved\n"), "{text}");
        assert!(text.contains("moved \"x\"\n"), "{text}");
        assert!(text.contains("  1. do this\n"), "{text}");
        assert!(
            text.contains("       $ sv2 profile repair PATH\n"),
            "{text}"
        );
        assert!(!text.contains('\x1b'), "{text}");
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&pa).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");
        drop(b);
        let _ = std::fs::remove_dir_all(&home);
    }
}
