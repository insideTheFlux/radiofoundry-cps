// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! The problem report: what the program did last, what it told the person, what became of the requests to the radio (never
//! their data), and what it runs on. It is text in a window: the person reads it, changes it and copies it. Nothing is sent,
//! and nothing in it says whose computer or radio it is (`scrub`). What the web editor's Report a Problem is for.

use crate::theme;
use eframe::egui;
use rfcps_link::{Exchange, Outcome};
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::Instant;

/// Where a problem is told.
pub const ISSUES: &str = "https://github.com/insideTheFlux/radiofoundry-cps/issues/new";
/// The steps kept: the first ones go.
const STEPS: usize = 150;
/// The person's part of the report.
const QUESTION: &str = "What were you doing, and what happened?";

// --- What the program did ---

struct Log {
    started: Instant,
    steps: VecDeque<String>,
    /// Requests since the last step that all went well: how many of each, and the slowest.
    answered: BTreeMap<(u8, Option<u8>), u32>,
    slowest: u32,
    /// The last radio's VERSION.
    radio: Option<String>,
}

static LOG: LazyLock<Mutex<Log>> = LazyLock::new(|| Mutex::new(Log::new()));

fn with(f: impl FnOnce(&mut Log)) {
    if let Ok(mut l) = LOG.lock() {
        f(&mut l);
    }
}

/// Something the program did or said.
pub fn note(text: &str) {
    with(|l| l.note(text));
}

/// The radio that answers.
pub fn radio(v: &rfcps_link::Version) {
    with(|l| {
        l.note(&format!("the radio says it is {}, firmware {}", or_unknown(&v.board), or_unknown(&v.git)));
        l.radio = Some(v.text.split_whitespace().collect::<Vec<_>>().join(" "));
    });
}

/// Hears what became of the requests to a radio.
pub fn watch() -> rfcps_link::Watch {
    Box::new(|e| with(|l| l.request(e)))
}

fn or_unknown(s: &str) -> &str {
    if s.is_empty() {
        "unknown"
    } else {
        s
    }
}

/// A command of the debug link, or one of its operations, in a word.
fn request_name(cmd: u8, op: Option<u8>) -> String {
    let op = |names: &[&str]| {
        let op = op.unwrap_or(0xFF);
        names.get(usize::from(op)).filter(|n| !n.is_empty()).map_or_else(|| format!("operation {op}"), |n| n.to_string())
    };
    match cmd {
        0x01 => "ping".into(),
        0x02 => "version".into(),
        0x09 => "view".into(),
        0x0F => format!("storage {}", op(&["info"])),
        0x1C => format!("codeplug {}", op(&["info", "sums", "read", "begin", "block", "data", "end", "commit", "status", "abort"])),
        0x1F => "ID lookup".into(),
        0x26 => format!("satellites {}", op(&["info", "list", "", "data", "commit", "abort", "", "", "", "begin", "frequencies", "read back", "frequencies"])),
        c => format!("command {c:#04x}"),
    }
}

impl Log {
    fn new() -> Self {
        Self { started: Instant::now(), steps: VecDeque::new(), answered: BTreeMap::new(), slowest: 0, radio: None }
    }

    fn step(&mut self, text: String) {
        if self.steps.len() >= STEPS {
            self.steps.pop_front();
        }
        self.steps.push_back(format!("{:>8.1} s  {text}", self.started.elapsed().as_secs_f64()));
    }

    /// The requests that went well since the last step, as one line.
    fn flush(&mut self) {
        if self.answered.is_empty() {
            return;
        }
        let each: Vec<String> = self.answered.iter().map(|((cmd, op), n)| format!("{} {n}", request_name(*cmd, *op))).collect();
        let line = format!("  link: {}; all answered, the slowest in {} ms", each.join(", "), self.slowest);
        self.answered.clear();
        self.slowest = 0;
        self.step(line);
    }

    fn note(&mut self, text: &str) {
        self.flush();
        self.step(scrub(text));
    }

    fn request(&mut self, e: Exchange) {
        let what = match e.outcome {
            Outcome::Ok(_) => {
                *self.answered.entry((e.cmd, e.op)).or_default() += 1;
                self.slowest = self.slowest.max(e.ms);
                return;
            }
            Outcome::Status(s, None) => format!("answered with status {s}"),
            Outcome::Status(s, Some(r)) => format!("answered with status {s}, reason {r}"),
            Outcome::Lost => "the answer or the request got lost".into(),
            Outcome::Silent => "the radio did not answer".into(),
            Outcome::Failed => "failed".into(),
        };
        self.flush();
        self.step(format!("  link: {}: {what} ({} ms)", request_name(e.cmd, e.op), e.ms));
    }

    fn lines(&mut self) -> Vec<String> {
        self.flush();
        self.steps.iter().cloned().collect()
    }
}

// --- What stays out of it ---

/// The kinds of files the program reads and writes.
const EXTENSIONS: [&str; 11] = [".bin", ".csv", ".zip", ".yaml", ".yml", ".img", ".rdt", ".txt", ".tle", ".3le", ".json"];

/// Where a path starts in `s`: `/home/…`, `~/…`, `~\…` or `C:\…`, but not a port's `/dev/…`.
fn path_start(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    (0..b.len()).find(|&i| {
        let first = i == 0 || matches!(b[i - 1], b' ' | b'(' | b'"' | b'\'');
        first && ((b[i] == b'/' && b.get(i + 1).is_some_and(u8::is_ascii_alphanumeric) && !s[i..].starts_with("/dev/")) || s[i..].starts_with("~/") || s[i..].starts_with("~\\") || (b[i].is_ascii_alphabetic() && s[i + 1..].starts_with(":\\")))
    })
}

/// A line without the names of its files and folders.
fn without_files(line: &str) -> String {
    let (mut out, mut rest) = (String::new(), line);
    loop {
        // the first file: its kind, not followed by more of a word
        let lower = rest.to_ascii_lowercase();
        let ends = EXTENSIONS.iter().flat_map(|x| lower.match_indices(x).map(|(i, x)| (i, i + x.len())));
        let file = ends.filter(|&(_, e)| !lower[e..].starts_with(|c: char| c.is_alphanumeric())).min();
        let Some((dot, end)) = file else { break };
        // it starts where its path does; without one, everything back to the sentence's start could be its name
        let sentence = [": ", ". ", "; "].iter().filter_map(|x| rest[..dot].rfind(x).map(|i| i + 2)).max().unwrap_or(0);
        let start = path_start(&rest[..dot]).unwrap_or(sentence);
        out += &rest[..start];
        out += "[file]";
        out += &rest[dot..end];
        rest = &rest[end..];
    }
    while let Some(start) = path_start(rest) {
        let end = [": ", ". ", " ("].iter().filter_map(|x| rest[start..].find(x)).min().map_or(rest.len(), |i| start + i);
        out += &rest[..start];
        out += "[folder]";
        rest = &rest[end..];
    }
    out + rest
}

/// `K4ABC`, `VK2XYZ`, `9A1B`: one or two letters or digits with a letter among them, a digit, one to four letters.
fn is_call_sign(w: &str) -> bool {
    let b = w.as_bytes();
    (1..=2).any(|n| {
        let Some((head, tail)) = b.split_at_checked(n) else { return false };
        head.iter().any(u8::is_ascii_uppercase)
            && head.iter().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            && tail.first().is_some_and(u8::is_ascii_digit)
            && (2..=5).contains(&tail.len())
            && tail[1..].iter().all(u8::is_ascii_uppercase)
    })
}

/// A Mac's serial ports carry the cable's serial number: `/dev/cu.usbserial-A50285BI`.
fn port_name(name: &str) -> String {
    for kind in ["/dev/cu.", "/dev/tty."] {
        if let Some(rest) = name.strip_prefix(kind) {
            let n = rest.find(|c: char| !c.is_ascii_alphabetic() && c != '_').unwrap_or(rest.len());
            return format!("{kind}{}{}", &rest[..n], if n < rest.len() { "…" } else { "" });
        }
    }
    name.to_string()
}

/// `text` without what could name a person or their things: names of files and folders, call signs, IDs, mail addresses and
/// a cable's serial number.
pub fn scrub(text: &str) -> String {
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default();
    let text = if home.len() > 1 { text.replace(&home, "~") } else { text.to_string() };
    let words = |line: &str| {
        let mut out = String::new();
        let mut parts = line.split_inclusive(char::is_whitespace).peekable();
        while let Some(w) = parts.next() {
            let bare = w.trim_end();
            // a size is no ID
            let sized = parts.peek().is_some_and(|next| next.starts_with("bytes"));
            if bare.contains('@') {
                out += "[mail]";
                out += &w[bare.len()..];
                continue;
            }
            if bare.starts_with("/dev/") {
                let name = bare.trim_end_matches(['.', ',', ':', ')', '…']);
                out += &port_name(name);
                out += &w[name.len()..];
                continue;
            }
            // the parts of the word between its punctuation
            let mut rest = w;
            while !rest.is_empty() {
                let is_word = |c: char| c.is_alphanumeric() || c == '_';
                let n = rest.find(|c| !is_word(c)).unwrap_or(rest.len());
                let (part, tail) = rest.split_at(n);
                let id = !sized && (6..=8).contains(&n) && part.bytes().all(|c| c.is_ascii_digit());
                out += if is_call_sign(part) {
                    "[call sign]"
                } else if id {
                    "[number]"
                } else {
                    part
                };
                let gap = tail.find(is_word).unwrap_or(tail.len());
                out += &tail[..gap];
                rest = &tail[gap..];
            }
        }
        out
    };
    text.lines().map(|l| words(&without_files(l))).collect::<Vec<_>>().join("\n")
}

// --- What the program runs on ---

/// Set at start, before the program hides Wayland from itself: a browser it opens needs it.
pub static WAYLAND: OnceLock<std::ffi::OsString> = OnceLock::new();

#[cfg(target_os = "linux")]
fn system() -> String {
    let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = release.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).map_or("Linux", |n| n.trim_matches('"')).to_string();
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let session = match (WAYLAND.get().is_some(), std::env::var_os("WAYLAND_DISPLAY").is_some()) {
        (_, true) => "Wayland",
        (true, _) => "X11 on a Wayland desktop",
        _ => "X11",
    };
    [name, desktop, session.to_string()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(", ")
}

#[cfg(target_os = "macos")]
fn system() -> String {
    let plist = std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist").unwrap_or_default();
    let version = plist.split("<key>ProductVersion</key>").nth(1).and_then(|s| s.split("<string>").nth(1)).and_then(|s| s.split('<').next());
    format!("macOS {}", version.unwrap_or("of an unknown version"))
}

#[cfg(windows)]
fn system() -> String {
    #[repr(C)]
    struct Info {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        service_pack: [u16; 128],
    }
    #[link(name = "ntdll")]
    extern "system" {
        fn RtlGetVersion(info: *mut Info) -> i32;
    }
    let mut i = Info { size: std::mem::size_of::<Info>() as u32, major: 0, minor: 0, build: 0, platform: 0, service_pack: [0; 128] };
    // SAFETY: a plain call that fills the structure it is given, whose size it is told.
    unsafe { RtlGetVersion(&mut i) };
    // Windows 11 still calls itself 10: its builds start at 22000
    format!("Windows {} (build {})", if i.major == 10 && i.build >= 22000 { 11 } else { i.major }, i.build)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn system() -> String {
    std::env::consts::OS.into()
}

// --- A crash, for the next start ---

const CRASH: &str = "last-crash.txt";
const CRASH_SEEN: &str = "last-crash-seen.txt";

/// Keeps the details of a crash in `dir`, for a report at the next start.
pub fn catch_crashes(dir: PathBuf) {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        before(info);
        let at = info.location().map_or(String::new(), |l| format!(" at {}:{}", l.file(), l.line()));
        let what = info.payload_as_str().unwrap_or("no message");
        let main = std::thread::current().name() == Some("main");
        let line = format!("the program failed{}{at}: {what}", if main { "" } else { " in the background" });
        // the thread that failed may hold the lock
        let steps = match LOG.try_lock() {
            Ok(mut l) => {
                l.note(&line);
                l.lines()
            }
            Err(_) => vec![scrub(&line)],
        };
        if main {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join(CRASH), format!("{}\n{}\n", program(), steps.join("\n")));
        }
    }));
}

/// Whether the program crashed since the last time this was asked.
pub fn crashed(dir: &Path) -> bool {
    std::fs::rename(dir.join(CRASH), dir.join(CRASH_SEEN)).is_ok()
}

/// The last crash of this version, if there was one.
fn last_crash(dir: &Path) -> Option<String> {
    let text = [CRASH, CRASH_SEEN].iter().find_map(|f| std::fs::read_to_string(dir.join(f)).ok())?;
    text.starts_with(&format!("{} ", name_and_version())).then_some(text)
}

fn name_and_version() -> String {
    format!("RadioFoundry CPS {} (unofficial),", env!("RFCPS_VERSION"))
}

/// The program's name and version, and the time.
fn program() -> String {
    let t = crate::worker::stamp();
    format!("{} {}-{}-{} {}:{} UTC", name_and_version(), &t[..4], &t[4..6], &t[6..8], &t[9..11], &t[11..13])
}

// --- The text and its window ---

/// The ports of this computer, for the report.
pub fn ports(ports: &[rfcps_link::PortInfo], chosen: &str) -> String {
    if ports.is_empty() {
        return "Ports: none".into();
    }
    let one = |p: &rfcps_link::PortInfo| format!("{} {}{}", port_name(&p.name), p.description, if p.name == chosen { ", chosen" } else { "" });
    format!("Ports: {}", ports.iter().map(one).collect::<Vec<_>>().join("; "))
}

/// The program's part of the report. `facts` is what the window knows now, a line each.
fn text(facts: &[String], dir: &Path) -> String {
    let (mut steps, mut radio, mut minutes) = (Vec::new(), None, 0);
    with(|l| (steps, radio, minutes) = (l.lines(), l.radio.clone(), l.started.elapsed().as_secs() / 60));
    let mut t = format!("{}, running for {minutes} min\n{}, {}\n", program(), system(), std::env::consts::ARCH);
    for f in facts {
        t += &format!("{f}\n");
    }
    t += &format!("Radio: {}\n\nLast steps:\n{}\n", radio.as_deref().unwrap_or("none has answered yet"), steps.join("\n"));
    if let Some(c) = last_crash(dir) {
        t += &format!("\nThe program stopped by itself:\n{}\n", c.trim_end());
    }
    t
}

#[derive(Default)]
pub struct Report {
    /// What the person says happened, and the program's part, as they have it now; `None` while the window is closed.
    parts: Option<(String, String)>,
    copied: bool,
    /// The first box takes the keyboard when the window opens.
    focus: bool,
}

impl Report {
    pub fn open(&mut self, facts: &[String], dir: &Path) {
        *self = Self { parts: Some((String::new(), text(facts, dir))), copied: false, focus: true };
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        let Some((said, text)) = &mut self.parts else { return };
        let (copied, focus) = (&mut self.copied, &mut self.focus);
        let mut close = false;
        let m = egui::Modal::new(egui::Id::unique("report")).show(ctx, |ui| {
            ui.set_width(760.0);
            ui.heading("Report a problem");
            ui.label("Say what happened, copy the report and paste it into a new issue on this program's GitHub page. Nothing is sent from here.");
            ui.add_space(6.0);
            let l = ui.strong(QUESTION);
            let r = ui.add(egui::TextEdit::multiline(said).desired_width(f32::INFINITY).desired_rows(3)).labelled_by(l.id);
            if std::mem::take(focus) {
                r.request_focus();
            }
            let mut changed = r.changed();
            ui.add_space(4.0);
            let l = ui.strong("What the program knows");
            ui.label(egui::RichText::new("You can change this too. File names, call signs and IDs are already taken out, and it never holds your codeplug or its keys.").color(theme::palette(ui).muted));
            let height = (ui.ctx().content_rect().height() - 400.0).clamp(120.0, 460.0);
            egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height).auto_shrink(false).show(ui, |ui| {
                let edit = egui::TextEdit::multiline(text).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).min_size(egui::vec2(0.0, height));
                changed |= ui.add(edit).labelled_by(l.id).changed();
            });
            if changed {
                *copied = false;
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add(theme::primary(ui, "Copy the report", 15.0)).clicked() {
                    ui.ctx().copy_text(whole(said, text));
                    *copied = true;
                }
                if ui.button("Open the GitHub page").on_hover_text(ISSUES).clicked() {
                    open_page(ISSUES);
                }
                if ui.button("Close").clicked() {
                    close = true;
                }
                if *copied {
                    ui.colored_label(theme::palette(ui).ok, "Copied. Paste it on the GitHub page.");
                }
            });
        });
        if close || m.should_close() {
            self.parts = None;
        }
    }
}

/// Both parts as one text for GitHub: the program's in a block that is shown as it is.
fn whole(said: &str, text: &str) -> String {
    let said = if said.trim().is_empty() { QUESTION } else { said.trim() };
    format!("{said}\n\n```text\n{}\n```\n", text.trim_end())
}

/// Opens a web page, or a page in a file, in the person's browser.
pub fn open_page(url: &str) {
    use std::process::{Command, Stdio};
    let mut c = if cfg!(windows) {
        let mut c = Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else {
        Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" })
    };
    if let Some(w) = WAYLAND.get() {
        c.env("WAYLAND_DISPLAY", w);
    }
    c.arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    std::thread::spawn(move || {
        if let Err(e) = c.status() {
            note(&format!("the browser did not open: {e}"));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_in_it_says_whose_computer_or_radio_it_is() {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/home/u".into());
        for (text, want) in [
            // files, with a path and without, their names with spaces and dots
            (format!("Saved {home}/Radio stuff/K4ABC v1.2.bin."), "Saved [file].bin."),
            (format!("Could not save {home}/x.bin: Permission denied (os error 13)"), "Could not save [file].bin: Permission denied (os error 13)"),
            ("/media/Ann Example/club.bin was not opened.".into(), "[file].bin was not opened."),
            ("Ann's radio.bin is not a codeplug: it is too short.".into(), "[file].bin is not a codeplug: it is too short."),
            ("Nothing was opened: Ann.CSV holds no table.".into(), "Nothing was opened: [file].CSV holds no table."),
            ("Could not open C:\\Users\\Ann\\my.img: not found".into(), "Could not open [file].img: not found"),
            (format!("the radio did not answer. The radio's codeplug was saved first as {home}/RadioFoundry-CPS/backups/codeplug-20261225-101500-ttyUSB0.bin."), "the radio did not answer. The radio's codeplug was saved first as [file].bin."),
            (format!("Could not make the folder {home}/Ann/tables: File exists"), "Could not make the folder [folder]: File exists"),
            ("a.csv, b.csv and /tmp/c d.csv".into(), "[file].csv[file].csv and [file].csv"),
            // people
            ("name (N0CALL), DMR ID (3100123)".into(), "name ([call sign]), DMR ID ([number])"),
            ("VK2XYZ, 9A1B/P and K4G wrote to ann@example.org about W1AW-7".into(), "[call sign], [call sign]/P and [call sign] wrote to [mail] about [call sign]-7"),
            // a Mac's cable
            ("Reading /dev/cu.usbserial-A50285BI…".into(), "Reading /dev/cu.usbserial……"),
        ] {
            assert_eq!(scrub(&text), want, "{text}");
        }
    }

    #[test]
    fn what_helps_stays() {
        for text in [
            "Reading /dev/ttyUSB0…",
            "Reading failed: the radio did not answer (is it a RadioFoundry radio, switched on, on this port?)",
            "the radio says it is DM-32UV, firmware f95586b0",
            "Write failed: the radio refused (status 7, reason 6)",
            "this radio's image ends at 0x700000, 57 of 57 blocks",
            "Read the codeplug from COM3 (1179648 bytes).",
            "MD-UV380, AT-D578UV, GD-88, P25, NXDN, UV-5R, CH340 (1A86:7523)",
            "the program failed at crates/app/src/main.rs:120: index out of bounds: the len is 3 but the index is 7",
        ] {
            assert_eq!(scrub(text), text);
        }
        assert_eq!(scrub("one\ntwo /a/b.bin\n"), "one\ntwo [file].bin");
        assert_eq!(port_name("/dev/cu.usbmodem14101"), "/dev/cu.usbmodem…");
        assert_eq!(port_name("/dev/cu.SLAB_USBtoUART"), "/dev/cu.SLAB_USBtoUART");
    }

    fn after_time(l: &mut Log) -> Vec<String> {
        l.lines().iter().map(|s| s.split_once(" s  ").unwrap().1.to_string()).collect()
    }

    #[test]
    fn requests_that_went_well_are_counted_and_the_others_told() {
        let mut l = Log::new();
        let e = |cmd, op, outcome, ms| Exchange { cmd, op, outcome, ms };
        l.note("Reading COM3…");
        l.request(e(0x01, None, Outcome::Ok(5), 2));
        for i in 0..57 {
            l.request(e(0x1C, Some(2), Outcome::Ok(1000), i));
        }
        l.request(e(0x1C, Some(0), Outcome::Ok(24), 3));
        l.request(e(0x1C, Some(2), Outcome::Lost, 2004));
        l.request(e(0x1C, Some(2), Outcome::Ok(1000), 4));
        l.request(e(0x1C, Some(6), Outcome::Status(7, Some(6)), 5));
        l.request(e(0x26, Some(9), Outcome::Status(4, None), 5));
        l.request(e(0x02, None, Outcome::Silent, 4000));
        l.request(e(0x44, Some(1), Outcome::Failed, 0));
        l.note("Reading failed: the radio did not answer");
        assert_eq!(
            after_time(&mut l),
            [
                "Reading COM3…",
                "  link: ping 1, codeplug info 1, codeplug read 57; all answered, the slowest in 56 ms",
                "  link: codeplug read: the answer or the request got lost (2004 ms)",
                "  link: codeplug read 1; all answered, the slowest in 4 ms",
                "  link: codeplug end: answered with status 7, reason 6 (5 ms)",
                "  link: satellites begin: answered with status 4 (5 ms)",
                "  link: version: the radio did not answer (4000 ms)",
                "  link: command 0x44: failed (0 ms)",
                "Reading failed: the radio did not answer",
            ]
        );
    }

    #[test]
    fn only_the_last_steps_are_kept() {
        let mut l = Log::new();
        for i in 0..STEPS + 20 {
            l.note(&format!("step {i}"));
        }
        let lines = after_time(&mut l);
        assert_eq!((lines.len(), lines[0].as_str()), (STEPS, "step 20"));
    }

    #[test]
    fn a_crash_is_kept_for_the_next_start_and_told_once() {
        let dir = std::env::temp_dir().join(format!("rfcps-crash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!crashed(&dir) && !text(&[], &dir).contains("stopped by itself"));
        std::fs::write(dir.join(CRASH), format!("{}\n     1.0 s  the program failed\n", program())).unwrap();
        assert!(crashed(&dir) && !crashed(&dir), "told once");
        assert!(text(&[], &dir).contains("The program stopped by itself:\nRadioFoundry CPS "), "but still in a report");
        // another version's is no news
        std::fs::write(dir.join(CRASH_SEEN), "RadioFoundry CPS 0.1.0 (unofficial), 2026-01-01 00:00 UTC\nx\n").unwrap();
        assert!(!text(&[], &dir).contains("stopped by itself"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_report_says_what_it_runs_on() {
        let t = text(&["Ports: none".into()], Path::new("/nonexistent"));
        // one block, so GitHub leaves it as it is
        assert_eq!(whole(" It stopped.\n", "a\nb\n\n"), "It stopped.\n\n```text\na\nb\n```\n");
        assert!(whole(" ", "a").starts_with(&format!("{QUESTION}\n\n```text\na\n")));
        assert!(!t.contains("```"));
        let version = format!("RadioFoundry CPS {} (unofficial), 20", env!("RFCPS_VERSION"));
        for part in [version.as_str(), std::env::consts::ARCH, "\nPorts: none\nRadio: ", "\nLast steps:\n"] {
            assert!(t.contains(part), "{part}: {t}");
        }
        assert!(!system().is_empty());
        let p = |name: &str| rfcps_link::PortInfo { name: name.into(), description: "CH340 (1A86:7523)".into(), usb: true, likely: true };
        assert_eq!(ports(&[p("COM3"), p("/dev/cu.usbserial-A5")], "COM3"), "Ports: COM3 CH340 (1A86:7523), chosen; /dev/cu.usbserial… CH340 (1A86:7523)");
    }
}
