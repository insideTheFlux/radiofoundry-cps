// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bulkui;
mod channels;
mod cli;
mod comparing;
mod contacts;
mod doc;
mod download;
mod drafts;
mod radioid_api;
mod exchange;
mod files;
mod general;
mod iddbtab;
mod lists;
mod merging;
mod notice;
mod outcome;
mod report;
mod satellites;
mod aprs;
mod backup;
mod dtmf;
mod sound;
mod systems;
mod theme;
mod iddb_cache;
mod widgets;
mod worker;
mod writeflow;
mod zones;

#[cfg(test)]
mod gui_tests;

use doc::Doc;
use eframe::egui;
use rfcps_core::detect;
use rfcps_core::freqs;
use rfcps_core::kv::{self, Secrets};
use rfcps_core::problems::{self, Level, Problem, Table};
use rfcps_core::Image;
use rfcps_link::PortInfo;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;
use worker::Msg;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Channels,
    Zones,
    Contacts,
    IdDb,
    Lists,
    Dtmf,
    Aprs,
    Systems,
    General,
}

struct App {
    ports: Vec<PortInfo>,
    show_all_ports: bool,
    port: String,
    doc: Option<Doc>,
    reading: Option<Receiver<Msg>>,
    /// Set by the Stop button; the read ends at its next block.
    read_stop: Arc<AtomicBool>,
    /// The ID database being read, for the codeplug with this serial.
    reading_iddb: Option<(Receiver<worker::IddbMsg>, u64)>,
    /// The ID database the radio of the open codeplug holds and the codeplug doesn't: for which serial, and whether the
    /// person is being asked about it.
    iddb_on_radio: Option<(rfcps_link::IddbSeen, u64, bool)>,
    progress: (usize, usize),
    status: String,
    tab: Tab,
    zone: usize,
    channel: Option<u16>,
    /// Checked records and the Bulk Edit form of each table.
    tables: bulkui::Tables,
    contact: Option<u16>,
    iddb: iddbtab::IdDbUi,
    satellites: satellites::Satellites,
    report: report::Report,
    /// What the person was told last (the bottom bar, a write's result, a notice, the two tabs' messages), as the problem
    /// report's log has it.
    told: [Option<String>; 5],
    /// What the last read learned about the radio (for the ID database).
    radio_facts: worker::RadioFacts,
    /// What the radio of the running read is, until its codeplug becomes the document.
    pending_version: Option<rfcps_link::Version>,
    /// The radio last read from, for the General tab: its port and its VERSION.
    last_radio: Option<(String, rfcps_link::Version)>,
    list: usize,
    /// The selected system's number (the Systems tab).
    system: Option<u16>,
    dtmf: Option<u8>,
    aprs: Option<u8>,
    flow: writeflow::Flow,
    problems: Vec<Problem>,
    problems_key: (u64, u64),
    doc_serial: u64,
    show_problems: bool,
    notice: Option<(String, notice::Told)>,
    /// What the open codeplug and one in a file have different.
    compared: Option<comparing::Compared>,
    /// A codeplug about to be merged into the open one.
    merging: Option<merging::Merging>,
    /// Asking whether to throw away unsaved edits for a new codeplug.
    /// What was asked for that would replace unsaved edits, while the person is asked about it.
    confirm_replace: Option<Replace>,
    /// Unsaved work kept across a restart; none in the tests and when its folder can't be written.
    drafts: Option<drafts::Drafts>,
    /// Unsaved work of an earlier run, offered at start, and the one whose Delete was pressed once.
    found: Vec<drafts::Found>,
    delete_found: Option<usize>,
    /// Asking whether a saved image may carry the codeplug's secret keys: what it holds, and whether the file is a
    /// `codeplug.bin` for USB network mode.
    confirm_keys: Option<(Secrets, bool)>,
    /// The green or red bar under the toolbar after a write or a failed read; the x closes it.
    banner: Option<outcome::Bar>,
    /// A file chooser that is open (on its own thread, so the window stays alive) and what to do with its answer.
    chooser: Option<(Choose, Receiver<Vec<PathBuf>>)>,
    /// The window's context, for the chooser's thread to repaint it.
    ctx: Option<egui::Context>,
}

/// A read of the ID database that takes this many seconds or more is asked about, as in the web editor.
const IDDB_ASK_SECS: u64 = 20;

/// The room a file's name gets at most in the bottom bar.
const BAR_NAME_WIDTH: f32 = 280.0;

/// What replaces the open codeplug.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Replace {
    New,
    Open,
    Read,
}

/// What a file chooser that is open is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choose {
    Open,
    /// Save image, with or without the codeplug's secret keys.
    Save(bool),
    ImportChirp,
    ImportQdmr,
    ImportCsv,
    ImportStock,
    ImportStockTyt,
    ExportQdmr,
    /// `codeplug.bin` for a radio in USB network mode, with or without the secret keys.
    ExportTftp(bool),
    ExportCsv,
    ExportCsvZip,
    ExportCsvTable(rfcps_core::csv::TableKind),
    ExportChirp,
    ExportSheet,
    Compare,
    Merge,
}

impl App {
    fn new() -> Self {
        Self::with_ports(rfcps_link::ports())
    }

    /// The app with a given port list. The GUI tests pass none, so they never see or open a real radio.
    fn with_ports(ports: Vec<PortInfo>) -> Self {
        let port = ports
            .iter()
            .find(|p| p.usb)
            .map(|p| p.name.clone())
            .unwrap_or_default();
        Self {
            ports,
            show_all_ports: false,
            port,
            doc: None,
            reading: None,
            read_stop: Arc::new(AtomicBool::new(false)),
            reading_iddb: None,
            iddb_on_radio: None,
            progress: (0, 0),
            status: "Open an image file, or read from a radio.".into(),
            tab: Tab::Channels,
            zone: 0,
            channel: None,
            contact: None,
            iddb: iddbtab::IdDbUi::default(),
            satellites: satellites::Satellites::default(),
            report: report::Report::default(),
            told: Default::default(),
            radio_facts: worker::RadioFacts::default(),
            pending_version: None,
            last_radio: None,
            list: 0,
            system: None,
            dtmf: None,
            aprs: None,
            flow: writeflow::Flow::new(),
            problems: Vec::new(),
            problems_key: (u64::MAX, u64::MAX),
            doc_serial: 0,
            show_problems: true,
            notice: None,
            compared: None,
            merging: None,
            confirm_replace: None,
            drafts: None,
            found: Vec::new(),
            delete_found: None,
            tables: bulkui::Tables::default(),
            confirm_keys: None,
            banner: None,
            chooser: None,
            ctx: None,
        }
    }

    /// Shows another codeplug.
    fn show_doc(&mut self, doc: Doc) {
        self.doc = Some(doc);
        self.doc_serial += 1;
        self.zone = 0;
    }

    fn poll_read(&mut self) {
        let Some(rx) = &self.reading else { return };
        let (mut done, mut seen) = (None, None);
        // the thread is done when it lets go of its end, which can be after the codeplug came
        let over = loop {
            let m = match rx.try_recv() {
                Ok(m) => m,
                Err(e) => break e == TryRecvError::Disconnected,
            };
            match m {
                Msg::Facts(f) => self.radio_facts = f,
                Msg::Version(v) => self.pending_version = v,
                Msg::Progress(d, t) => self.progress = (d, t),
                Msg::Done(r) => done = Some(r),
                Msg::Iddb(s) => seen = Some(s),
            }
        };
        if over {
            self.reading = None;
        }
        if let Some(r) = done {
            match r {
                Ok(img) => {
                    let n = img.len();
                    let mut doc = Doc::from_image(img, format!("radio on {}", self.port));
                    let version = self.pending_version.take();
                    doc.radio_features = version.as_ref().map(|v| v.features.clone());
                    self.last_radio = version.map(|v| (self.port.clone(), v));
                    self.doc = Some(doc);
                    self.doc_serial += 1;
                    self.zone = 0;
                    self.status = format!("Read the codeplug from {} ({} bytes).", self.port, n);
                }
                // the worker passes errors on as text: a stopped read arrives as the link's own wording
                Err(e) if e == rfcps_link::LinkError::Stopped.to_string() => {
                    self.status = "Reading stopped. Nothing was read.".to_string();
                }
                Err(e) => {
                    self.status = "Nothing was read.".into();
                    self.banner = Some(outcome::Bar::failed(format!("Reading failed: {e}")));
                }
            }
        }
        if let Some(s) = seen {
            // a short read is made, a long one is asked about
            let ask = s.secs >= IDDB_ASK_SECS;
            self.iddb_on_radio = Some((s, self.doc_serial, ask));
            if !ask {
                self.reading = None;
                self.start_iddb_read();
            }
        }
    }

    fn start_iddb_read(&mut self) {
        let (Some(d), Some(ctx)) = (&self.doc, self.ctx.clone()) else { return };
        self.progress = (0, 0);
        self.read_stop = Arc::new(AtomicBool::new(false));
        let rx = worker::read_iddb(self.port.clone(), d.base.clone(), ctx, self.read_stop.clone());
        self.reading_iddb = Some((rx, self.doc_serial));
        self.status = format!("Reading the DMR ID database from {}…", self.port);
    }

    fn poll_iddb(&mut self) {
        // another codeplug, or this one written (the next radio may hold anything): the radio's is no longer offered
        let gone = |d: &Doc| d.from_file;
        if self.iddb_on_radio.as_ref().is_some_and(|o| o.1 != self.doc_serial) || self.doc.as_ref().is_none_or(gone) {
            self.iddb_on_radio = None;
        }
        let Some((rx, serial)) = &self.reading_iddb else { return };
        let mut done = None;
        while let Ok(m) = rx.try_recv() {
            match m {
                worker::IddbMsg::Progress(d, t) => self.progress = (d, t),
                worker::IddbMsg::Done(r) => done = Some(r),
            }
        }
        let Some(r) = done else { return };
        let mine = *serial == self.doc_serial;
        self.reading_iddb = None;
        let Some(doc) = self.doc.as_mut().filter(|_| mine) else { return };
        self.status = match r {
            Ok(Some(db)) if doc.take_iddb(&db) => {
                self.iddb_on_radio = None;
                let h = doc.cp.iddb.as_ref();
                // firmware from before the compact format shows no names from one: a write sends it again as it reads it
                if h.is_some_and(|h| h.format == b'C') && self.radio_facts.compact == Some(false) {
                    doc.iddb_changed = true;
                    "This radio's firmware can't read the compact ID database it holds. Write to radio sends it again in the format it reads.".into()
                } else {
                    format!("Read the codeplug and the DMR ID database ({} names).", h.map_or(0, |h| h.count))
                }
            }
            Ok(Some(_)) => "The ID database was changed here meanwhile, so the radio's was not taken.".into(),
            Ok(None) => {
                self.iddb_on_radio = None;
                "The radio has no DMR ID database any more.".into()
            }
            Err(e) if e == rfcps_link::LinkError::Stopped.to_string() => "The codeplug was read; the DMR ID database was not.".into(),
            Err(e) => format!("The DMR ID database was not read: {e}."),
        };
    }

    fn iddb_dialog(&mut self, ui: &mut egui::Ui) {
        let Some((seen, _, true)) = &self.iddb_on_radio else { return };
        let (mut read, mut skip) = (false, false);
        let m = notice::window(ui.ctx(), "read_iddb").show(ui.ctx(), |ui| {
            ui.set_width(480.0);
            ui.heading("Read the DMR ID database too?");
            ui.add_space(6.0);
            ui.label(iddbtab::on_radio_text(seen));
            ui.label("You need it only to edit the database or to keep it in a saved file. Skipped, it stays on the radio as it is, and Write to radio leaves it alone. You can read it later on the ID Database tab.");
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                read = ui.add(theme::primary(ui, "Read ID database", 15.0)).clicked();
                skip = ui.button("Skip").clicked();
            });
        });
        if read || skip || m.should_close() {
            if let Some(o) = &mut self.iddb_on_radio {
                o.2 = false;
            }
        }
        if read {
            self.start_iddb_read();
        }
    }

    fn visible_ports(&self) -> Vec<&PortInfo> {
        self.ports
            .iter()
            .filter(|p| p.usb || self.show_all_ports)
            .collect()
    }

    fn refresh_ports(&mut self) {
        self.ports = rfcps_link::ports();
        let ok = self.visible_ports().iter().any(|p| p.name == self.port);
        if !ok {
            self.port = self
                .visible_ports()
                .first()
                .map(|p| p.name.clone())
                .unwrap_or_default();
        }
    }

    fn port_label(&self) -> String {
        self.ports.iter().find(|p| p.name == self.port).map_or_else(
            || "no port".to_string(),
            |p| format!("{}  {}", p.name, p.description),
        )
    }

    fn start_read(&mut self, ctx: &egui::Context) {
        self.progress = (0, 0);
        self.read_stop = Arc::new(AtomicBool::new(false));
        self.reading = Some(worker::read_radio(
            self.port.clone(),
            ctx.clone(),
            self.read_stop.clone(),
        ));
        self.status = format!("Reading {}…", self.port);
        self.banner = None;
    }

    /// An empty codeplug to fill in. It did not come from the radio, so writing it replaces what the radio holds.
    fn new_codeplug(&mut self) {
        self.show_doc(Doc::from_file(Image::blank(), "new codeplug".to_string()));
        self.channel = None;
        self.contact = None;
        self.list = 0;
        self.banner = None;
        self.status = "A new, empty codeplug.".into();
    }

    /// Starts a new codeplug, opens a file or reads the radio, after a question when that throws away unsaved edits.
    fn ask_replace(&mut self, what: Replace, ctx: &egui::Context) {
        if self.doc.as_mut().is_some_and(|d| d.unsaved()) {
            self.confirm_replace = Some(what);
        } else {
            self.replace(what, ctx);
        }
    }

    fn replace(&mut self, what: Replace, ctx: &egui::Context) {
        match what {
            Replace::New => self.new_codeplug(),
            Replace::Open => self.open_dialog(),
            Replace::Read => self.start_read(ctx),
        }
    }

    /// Finds the unsaved work earlier runs left, and keeps this one's from now on.
    fn use_drafts(&mut self, dir: PathBuf) {
        self.drafts = drafts::Drafts::open(dir);
        self.found = self.drafts.as_ref().map_or_else(Vec::new, drafts::Drafts::found);
    }

    fn restore(&mut self, i: usize) {
        match self.found[i].restore() {
            Ok(mut d) => {
                let found = self.found.remove(i);
                self.status = format!("Restored the unsaved work, kept {}.", found.age());
                self.doc_serial += 1;
                self.zone = 0;
                // the old copy goes only once this run has its own
                let kept = self.drafts.as_mut().is_some_and(|k| k.keep(&mut d, self.doc_serial).is_ok());
                self.doc = Some(d);
                if kept {
                    found.delete();
                }
                self.found.clear();
            }
            Err(e) => self.status = e,
        }
    }

    fn found_dialog(&mut self, ui: &mut egui::Ui) {
        if self.found.is_empty() {
            return;
        }
        let (mut restore, mut delete, mut later) = (None, None, false);
        let m = notice::window(ui.ctx(), "found_drafts").show(ui.ctx(), |ui| {
            ui.set_width(520.0);
            ui.heading("Unsaved work was found");
            ui.add_space(6.0);
            ui.label("The program was closed or stopped before these edits were saved to a file or written to a radio.");
            ui.add_space(8.0);
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                for (i, f) in self.found.iter().enumerate() {
                    ui.strong(std::path::Path::new(&f.source).file_name().map_or(f.source.clone(), |n| n.to_string_lossy().into_owned()));
                    ui.label(format!("{}: {}", f.age(), f.what));
                    ui.horizontal(|ui| {
                        if ui.add(theme::primary(ui, "Restore", 15.0)).clicked() {
                            restore = Some(i);
                        }
                        let sure = self.delete_found == Some(i);
                        if ui.button(if sure { "Yes, delete it for good" } else { "Delete" }).clicked() {
                            if sure {
                                delete = Some(i);
                            } else {
                                self.delete_found = Some(i);
                            }
                        }
                    });
                    ui.add_space(8.0);
                }
            });
            if ui.button("Not now").on_hover_text("Asks again at the next start").clicked() {
                later = true;
            }
        });
        if let Some(i) = restore {
            self.delete_found = None;
            self.restore(i);
        } else if let Some(i) = delete {
            self.delete_found = None;
            self.found.remove(i).delete();
        } else if later || m.should_close() {
            self.found.clear();
        }
    }

    /// Keeps a copy of unsaved edits (`drafts`).
    fn keep_draft(&mut self, ctx: &egui::Context) {
        let Some(k) = &mut self.drafts else { return };
        if let Err(e) = k.follow(self.doc.as_mut(), self.doc_serial, ctx) {
            self.status = e;
        }
    }


    /// Opens a file chooser without blocking the window; `chosen` takes its answer.
    fn pick(&mut self, what: Choose, run: impl FnOnce(rfd::FileDialog) -> Vec<PathBuf> + Send + 'static) {
        if self.chooser.is_some() {
            return;
        }
        let Some(ctx) = self.ctx.clone() else { return };
        self.chooser = Some((what, widgets::spawn_dialog(ctx, run)));
    }

    /// Takes the answer of a file chooser when it has come.
    fn poll_chooser(&mut self) {
        let Some((what, rx)) = &self.chooser else { return };
        let what = *what;
        match rx.try_recv() {
            Ok(paths) => {
                self.chooser = None;
                self.chosen(what, paths);
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => self.chooser = None,
        }
    }

    fn chosen(&mut self, what: Choose, paths: Vec<PathBuf>) {
        let Some(first) = paths.first().cloned() else { return };
        match what {
            Choose::Open => self.open_path(&first),
            Choose::Save(keys) => self.save_to(&first, keys),
            Choose::ExportTftp(keys) => {
                let end = self.radio_facts.end.unwrap_or(usize::MAX);
                let Some(doc) = &mut self.doc else { return };
                let r = exchange::export_tftp_file(&doc.encoded(), keys, end, &first).map(|mut told| {
                    told.lines.splice(1..1, doc.left_out());
                    told
                });
                self.finish_export("Export for USB network", r);
            }
            Choose::ImportChirp => self.run_import("Import CHIRP file", "CHIRP import", |cp| exchange::import_chirp_file(cp, &first)),
            Choose::ImportQdmr => self.run_import("Import qdmr codeplug", "qdmr import", |cp| exchange::import_qdmr_file(cp, &first)),
            Choose::ImportCsv => self.run_import("Import CSV tables", "CSV import", |cp| exchange::import_csv_files(cp, &paths)),
            Choose::ImportStock => self.run_import("Import stock DM-32UV codeplug", "stock DM-32UV import", |cp| {
                exchange::import_stock_file(cp, &first)
            }),
            Choose::ImportStockTyt => self.run_import("Import stock TYT-family codeplug", "stock TYT-family import", |cp| {
                exchange::import_stock_tyt_file(cp, &first)
            }),
            Choose::Merge => {
                let Some(doc) = &self.doc else { return };
                match exchange::codeplug_in(&first) {
                    Ok(theirs) => {
                        let name = first.file_name().unwrap_or(first.as_os_str()).to_string_lossy().into_owned();
                        self.merging = Some(merging::Merging::new(&doc.cp, theirs, name));
                    }
                    Err(e) => self.notice = Some(("Nothing to merge".into(), e.lines().map(String::from).collect::<Vec<_>>().into())),
                }
            }
            Choose::Compare => {
                let Some(doc) = &self.doc else { return };
                match exchange::open_file(&first) {
                    Ok(f) => {
                        let name = first.file_name().unwrap_or(first.as_os_str()).to_string_lossy().into_owned();
                        self.compared = Some(comparing::Compared::new(&doc.cp, &rfcps_core::Codeplug::decode(&f.image), name));
                    }
                    Err(e) => self.notice = Some(("Nothing to compare with".into(), e.lines().map(String::from).collect::<Vec<_>>().into())),
                }
            }
            Choose::ExportSheet => {
                let Some(doc) = &self.doc else { return };
                let s = worker::stamp();
                let r = exchange::export_sheet(&doc.cp, &format!("{}-{}-{}", &s[..4], &s[4..6], &s[6..8]), &first);
                if r.is_ok() && !cfg!(test) {
                    report::open_page(&first.to_string_lossy());
                }
                self.finish_export("Sheet to print", r);
            }
            Choose::ExportQdmr | Choose::ExportCsv | Choose::ExportCsvZip | Choose::ExportCsvTable(_) | Choose::ExportChirp => {
                let Some(doc) = &self.doc else { return };
                let (title, r) = match what {
                    Choose::ExportQdmr => ("Export qdmr codeplug", exchange::export_qdmr_file(&doc.cp, &first)),
                    Choose::ExportCsv => ("Export CSV tables", exchange::export_csv_folder(&doc.cp, &first, &worker::dated_name(&doc.source, &worker::stamp(), "-csv"))),
                    Choose::ExportCsvZip => ("Export CSV tables", exchange::export_csv_zip(&doc.cp, &first)),
                    Choose::ExportCsvTable(t) => ("Export CSV table", exchange::export_csv_table(&doc.cp, t, &first)),
                    _ => ("Export CHIRP CSV", exchange::export_chirp_file(&doc.cp, &first)),
                };
                self.finish_export(title, r);
            }
        }
    }

    fn open_dialog(&mut self) {
        self.pick(Choose::Open, |d| d.add_filter("Codeplug or radio backup", &["bin", "zip", "g77"]).pick_file().into_iter().collect());
    }

    /// Opens a codeplug file. One that isn't a codeplug leaves everything as it was.
    fn open_path(&mut self, path: &std::path::Path) {
        match exchange::open_file(path) {
            Ok(f) => {
                self.show_doc(Doc::from_file(f.image, path.display().to_string()));
                self.status = f.status;
                self.notice = f.notice;
            }
            Err(e) => {
                self.status = format!("Not opened: {}.", path.display());
                self.notice = Some(("Nothing was opened".into(), e.lines().map(String::from).collect::<Vec<_>>().into()));
            }
        }
    }

    /// Save image: asks first when the codeplug holds secret keys (channel-modes.md 8), or a settings area that can't be
    /// read and may hold some. A file leaves them out unless the user says so.
    fn save_clicked(&mut self, tftp: bool) {
        match self.doc.as_ref().map_or(Secrets::None, |d| kv::secrets(d.encoded().bytes())) {
            Secrets::None => self.save_or_tftp(true, tftp),
            secrets => self.confirm_keys = Some((secrets, tftp)),
        }
    }

    fn save_or_tftp(&mut self, include_keys: bool, tftp: bool) {
        if tftp {
            // the radio takes the file by this name only
            self.pick(Choose::ExportTftp(include_keys), |d| {
                d.add_filter("Codeplug for USB network", &["bin"]).set_file_name("codeplug.bin").save_file().into_iter().collect()
            });
        } else {
            self.save_dialog(include_keys);
        }
    }

    /// The file name a save proposes (`worker::dated_name`).
    fn dated_name(&self, end: &str) -> String {
        worker::dated_name(self.doc.as_ref().map_or("", |d| d.source.as_str()), &worker::stamp(), end)
    }

    fn save_dialog(&mut self, include_keys: bool) {
        let name = self.dated_name(".bin");
        self.pick(Choose::Save(include_keys), move |d| {
            d.add_filter("Codeplug image", &["bin"]).set_file_name(name).save_file().into_iter().collect()
        });
    }

    fn save_to(&mut self, path: &std::path::Path, include_keys: bool) {
        if let Some(d) = &mut self.doc {
            let mut img = d.encoded();
            let secrets = kv::secrets(img.bytes());
            kv::for_file(img.bytes_mut(), include_keys);
            match files::save(path, detect::saved(img.bytes())) {
                Ok(()) => {
                    let without = match secrets {
                        Secrets::Keys(1) if !include_keys => " without its secret key".into(),
                        Secrets::Keys(n) if !include_keys => format!(" without its {n} secret keys"),
                        Secrets::Unread if !include_keys => " without its settings area, which this editor can't read".into(),
                        _ => String::new(),
                    };
                    // a file without the keys is not the whole codeplug: it is not marked saved
                    if include_keys || !matches!(secrets, Secrets::Keys(_)) {
                        d.mark_file_saved();
                    }
                    self.status = format!("Saved {}{without}.", path.display());
                    let mut told = d.left_out();
                    // the bar at the bottom names the file that holds the whole codeplug now
                    if told.is_empty() && (include_keys || !matches!(secrets, Secrets::Keys(_))) {
                        d.source = path.display().to_string();
                    }
                    if !told.is_empty() {
                        self.status = format!("Saved {} without some of your changes.", path.display());
                        told.push("The codeplug still counts as unsaved.".into());
                        self.notice = Some(("Saved without some of your changes".into(), told.into()));
                    }
                }
                Err(e) => {
                    self.status = "Nothing was saved.".into();
                    let told = vec![format!("Could not save {}.", path.display()), format!("{e}."), "The edits are still here. Save them somewhere else.".into()];
                    self.notice = Some(("Nothing was saved".into(), told.into()));
                }
            }
        }
    }

    /// Runs an import on the open codeplug (a new empty one if none is open) as one undoable edit, and shows what came
    /// in and what could not.
    fn run_import(
        &mut self,
        title: &str,
        source: &str,
        f: impl FnOnce(&mut rfcps_core::Codeplug) -> Result<notice::Told, String>,
    ) {
        if self.doc.is_none() {
            // it did not come from a radio, so a write replaces what the radio holds (as for a new codeplug)
            self.doc = Some(Doc::from_file(Image::blank(), source.to_string()));
            self.doc_serial += 1;
        }
        let Some(doc) = &mut self.doc else { return };
        let before = doc.cp.clone();
        match f(&mut doc.cp) {
            Ok(told) => {
                doc.note(before, None);
                self.status = format!("{title}: done.");
                self.notice = Some((title.to_string(), told));
            }
            Err(e) => {
                doc.cp = before;
                self.status = format!("{title}: {e}");
                self.notice = Some((format!("{title}: nothing was imported"), e.into()));
            }
        }
    }

    fn import_chirp_dialog(&mut self) {
        self.pick(Choose::ImportChirp, |d| d.add_filter("CHIRP CSV or UV-5R image", &["csv", "img"]).pick_file().into_iter().collect());
    }

    fn import_qdmr_dialog(&mut self) {
        self.pick(Choose::ImportQdmr, |d| d.add_filter("qdmr codeplug", &["yaml", "yml"]).pick_file().into_iter().collect());
    }

    fn export_qdmr_dialog(&mut self) {
        if self.doc.is_none() {
            return;
        }
        let name = self.dated_name(".yaml");
        self.pick(Choose::ExportQdmr, move |d| {
            d.add_filter("qdmr codeplug", &["yaml"]).set_file_name(name).save_file().into_iter().collect()
        });
    }

    fn import_csv_dialog(&mut self) {
        self.pick(Choose::ImportCsv, |d| d.add_filter("CSV tables", &["csv", "zip"]).pick_files().unwrap_or_default());
    }

    fn import_stock_dialog(&mut self) {
        self.pick(Choose::ImportStock, |d| {
            d.add_filter("Stock DM-32UV backup", &["zip", "bin"]).pick_file().into_iter().collect()
        });
    }

    fn import_stock_tyt_dialog(&mut self) {
        self.pick(Choose::ImportStockTyt, |d| {
            d.add_filter("Stock TYT-family codeplug", &["bin", "rdt"]).pick_file().into_iter().collect()
        });
    }

    fn export_csv_dialog(&mut self) {
        if self.doc.is_none() {
            return;
        }
        self.pick(Choose::ExportCsv, |d| {
            d.set_title("Choose where to make the folder of CSV files").pick_folder().into_iter().collect()
        });
    }

    fn export_csv_zip_dialog(&mut self) {
        if self.doc.is_none() {
            return;
        }
        let name = self.dated_name("-csv.zip");
        self.pick(Choose::ExportCsvZip, move |d| {
            d.add_filter("Zip of CSV tables", &["zip"]).set_file_name(name).save_file().into_iter().collect()
        });
    }

    fn export_csv_table_dialog(&mut self, table: rfcps_core::csv::TableKind) {
        if self.doc.is_none() {
            return;
        }
        let name = self.dated_name(&format!("-{}", table.file()));
        self.pick(Choose::ExportCsvTable(table), move |d| {
            d.add_filter("CSV table", &["csv"]).set_file_name(name).save_file().into_iter().collect()
        });
    }

    /// The table on the open tab, for the CSV export of it alone.
    fn open_table(&self) -> Option<rfcps_core::csv::TableKind> {
        use rfcps_core::csv::TableKind;
        match self.tab {
            Tab::Channels => Some(TableKind::Channels),
            Tab::Zones => Some(TableKind::Zones),
            Tab::Contacts => Some(TableKind::Contacts),
            Tab::Lists => Some(TableKind::RxLists),
            Tab::Dtmf => Some(TableKind::Dtmf),
            Tab::Aprs => Some(TableKind::Aprs),
            _ => None,
        }
    }

    fn export_chirp_dialog(&mut self) {
        if self.doc.is_none() {
            return;
        }
        let name = self.dated_name("-chirp.csv");
        self.pick(Choose::ExportChirp, move |d| {
            d.add_filter("CHIRP CSV", &["csv"]).set_file_name(name).save_file().into_iter().collect()
        });
    }

    fn export_sheet_dialog(&mut self) {
        if self.doc.is_none() {
            return;
        }
        let name = self.dated_name("-sheet.html");
        self.pick(Choose::ExportSheet, move |d| d.add_filter("Web page", &["html"]).set_file_name(name).save_file().into_iter().collect());
    }

    fn finish_export(&mut self, title: &str, r: Result<notice::Told, String>) {
        match r {
            Ok(told) => {
                self.status = format!("{title}: done.");
                self.notice = Some((title.to_string(), told));
            }
            Err(e) => {
                self.status = format!("{title}: {e}");
                self.notice = Some((format!("{title}: failed"), e.into()));
            }
        }
    }

    /// Puts what the person was told since the last frame in the problem report's log.
    fn log_told(&mut self) {
        let now = [
            Some(self.status.clone()).filter(|s| !s.is_empty()),
            self.banner.as_ref().map(|b| b.text.clone()),
            self.notice.as_ref().map(|(title, told)| format!("{title}: {}", told.short())),
            self.iddb.told(),
            self.satellites.told(),
        ];
        for (new, old) in now.into_iter().zip(&mut self.told) {
            if new != *old {
                if let Some(t) = &new {
                    report::note(t);
                }
                *old = new;
            }
        }
    }

    /// What a problem report says of this window: counts, no names.
    fn facts(&self) -> Vec<String> {
        let codeplug = self.doc.as_ref().map_or("none open".to_string(), |d| {
            let (cp, errors) = (&d.cp, problems::error_count(&self.problems));
            let from = if d.from_file { "from a file, or new" } else { "read from the radio" };
            format!(
                "{from}; {} channels, {} zones, {} contacts, {} RX group lists, {} DTMF, {} APRS, {} systems, {} names in the ID database; {errors} errors, {} warnings; the {:?} tab is open",
                cp.channels.len(),
                cp.zones.len(),
                cp.contacts.len(),
                cp.rx_lists.len(),
                cp.dtmf_contacts.len(),
                cp.aprs.len(),
                cp.systems.len(),
                cp.iddb.as_ref().map_or(0, |h| h.count),
                self.problems.len() - errors,
                self.tab
            )
        });
        vec![report::ports(&self.ports, &self.port), format!("Codeplug: {codeplug}")]
    }

    fn open_report(&mut self) {
        self.log_told();
        self.report.open(&self.facts(), &worker::data_dir());
    }

    /// A read is running.
    fn busy(&self) -> bool {
        self.reading.is_some() || self.reading_iddb.is_some()
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let busy = self.busy();
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new("RadioFoundry CPS")
                    .strong()
                    .size(17.0)
                    .color(theme::palette(ui).accent),
            );
            ui.separator();
            ui.label("Radio on");
            let label = self.port_label();
            let mut chosen = self.port.clone();
            let mut show_all = self.show_all_ports;
            let list: Vec<(String, String)> = self
                .visible_ports()
                .iter()
                .map(|p| (p.name.clone(), format!("{}  {}", p.name, p.description)))
                .collect();
            egui::ComboBox::from_id_salt("port")
                .selected_text(label)
                .width(300.0)
                .show_ui(ui, |ui| {
                    if list.is_empty() {
                        ui.weak("No USB serial port found. Connect the cable and press Refresh.");
                    }
                    for (name, text) in list {
                        ui.selectable_value(&mut chosen, name, text);
                    }
                    ui.separator();
                    ui.checkbox(&mut show_all, "Show built-in and legacy ports too");
                })
                .response
                .on_hover_text("Serial port of the radio's programming cable");
            self.port = chosen;
            if show_all != self.show_all_ports {
                self.show_all_ports = show_all;
                self.refresh_ports();
            }
            if ui.button("Refresh").clicked() {
                self.refresh_ports();
            }
            let read = theme::primary(ui, "Read from radio", 15.0);
            if ui
                .add_enabled(!busy && !self.port.is_empty(), read)
                .clicked()
            {
                self.ask_replace(Replace::Read, &ui.ctx().clone());
            }
            let errors = problems::error_count(&self.problems);
            let dirty = self.doc.as_mut().is_some_and(|d| d.dirty() || d.from_file || d.iddb_pending());
            let can_write = self.doc.is_some()
                && errors == 0
                && dirty
                && !busy
                && !self.flow.busy()
                && !self.port.is_empty();
            let why = if self.doc.is_none() {
                "Read from a radio or open an image first."
            } else if errors > 0 {
                "Fix the errors in the Problems list first."
            } else if !dirty {
                "Nothing has changed since the codeplug was read."
            } else {
                "Choose the radio's port first."
            };
            let write = ui
                .add_enabled(can_write, egui::Button::new("Write to radio"))
                .on_disabled_hover_text(why);
            if write.clicked() {
                if let Some(d) = &self.doc {
                    self.flow.request(d);
                }
            }
        });
        // File and edit buttons on a row of their own, so a window resize never splits them from each other
        ui.horizontal_wrapped(|ui| {
            if ui.button("New").clicked() {
                self.ask_replace(Replace::New, &ui.ctx().clone());
            }
            if ui.button("Open image…").clicked() {
                self.ask_replace(Replace::Open, &ui.ctx().clone());
            }
            if ui
                .add_enabled(self.doc.is_some(), egui::Button::new("Save image…"))
                .clicked()
            {
                self.save_clicked(false);
            }
            ui.separator();
            ui.menu_button("Import", |ui| {
                if ui.button("CHIRP CSV or UV-5R image…").clicked() {
                    ui.close();
                    self.import_chirp_dialog();
                }
                if ui.button("qdmr codeplug (YAML)…").clicked() {
                    ui.close();
                    self.import_qdmr_dialog();
                }
                if ui.button("CSV tables or a .zip of them…").clicked() {
                    ui.close();
                    self.import_csv_dialog();
                }
                if ui.button("Stock DM-32UV backup…").clicked() {
                    ui.close();
                    self.import_stock_dialog();
                }
                if ui.button("Stock TYT-family codeplug…").clicked() {
                    ui.close();
                    self.import_stock_tyt_dialog();
                }
            });
            ui.add_enabled_ui(self.doc.is_some(), |ui| {
                ui.menu_button("Export", |ui| {
                    if let Some(t) = self.open_table() {
                        if ui.button(format!("{} as CSV…", t.name())).clicked() {
                            ui.close();
                            self.export_csv_table_dialog(t);
                        }
                    }
                    if ui.button("CSV tables (.zip)…").clicked() {
                        ui.close();
                        self.export_csv_zip_dialog();
                    }
                    if ui.button("CSV tables (a folder)…").clicked() {
                        ui.close();
                        self.export_csv_dialog();
                    }
                    if ui.button("qdmr codeplug (YAML)…").clicked() {
                        ui.close();
                        self.export_qdmr_dialog();
                    }
                    if ui.button("CHIRP CSV…").clicked() {
                        ui.close();
                        self.export_chirp_dialog();
                    }
                    if ui.button("Sheet to print…").on_hover_text("The zones and their channels on a page for your browser").clicked() {
                        ui.close();
                        self.export_sheet_dialog();
                    }
                    let errors = problems::error_count(&self.problems) > 0;
                    let r = ui
                        .add_enabled(!errors, egui::Button::new("For USB network (codeplug.bin)…"))
                        .on_hover_text("For a radio in USB network mode, sent to it over TFTP")
                        .on_disabled_hover_text("Fix the errors in the Problems list first.");
                    if r.clicked() {
                        ui.close();
                        self.save_clicked(true);
                    }
                });
            });
            ui.separator();
            let (undo, redo) = self
                .doc
                .as_ref()
                .map_or((false, false), |d| (d.can_undo(), d.can_redo()));
            if ui.add_enabled(undo, egui::Button::new("Undo")).clicked() {
                if let Some(d) = &mut self.doc {
                    d.undo();
                }
            }
            if ui.add_enabled(redo, egui::Button::new("Redo")).clicked() {
                if let Some(d) = &mut self.doc {
                    d.redo();
                }
            }
            ui.separator();
            if ui
                .add_enabled(self.doc.is_some(), egui::Button::new("Compare…"))
                .on_hover_text("What differs between this codeplug and one in a file, such as a backup. Nothing is changed.")
                .clicked()
            {
                self.pick(Choose::Compare, |d| d.add_filter("Codeplug or radio backup", &["bin", "zip", "g77"]).pick_file().into_iter().collect());
            }
            if ui
                .add_enabled(self.doc.is_some(), egui::Button::new("Merge…"))
                .on_hover_text("Adds the channels, zones, contacts and systems of another codeplug to this one. You see what comes first.")
                .clicked()
            {
                self.pick(Choose::Merge, |d| {
                    d.add_filter("Codeplug, radio backup, qdmr or CHIRP file", &["bin", "zip", "g77", "yaml", "yml", "csv", "img"]).pick_file().into_iter().collect()
                });
            }
            ui.separator();
            if ui
                .add_enabled(!busy, egui::Button::new("Satellites…"))
                .on_hover_text("Send orbit data to a radio that tracks satellites. The codeplug is not touched.")
                .clicked()
            {
                self.satellites.open = true;
            }
            ui.separator();
            let r = ui.button("Report a problem…").on_hover_text("A text about what happened, to copy into an issue on GitHub. Nothing is sent.");
            if r.clicked() {
                self.open_report();
            }
        });
        if busy {
            let (d, t) = self.progress;
            let stopping = self.read_stop.load(Ordering::Relaxed);
            ui.horizontal(|ui| {
                ui.add(
                    egui::ProgressBar::new(if t == 0 { 0.0 } else { d as f32 / t as f32 })
                        .desired_width((ui.available_width() - 90.0).max(60.0))
                        .text(format!("{d}/{t} blocks")),
                );
                let label = if stopping { "Stopping…" } else { "Stop" };
                if ui.add_enabled(!stopping, egui::Button::new(label)).clicked() {
                    self.read_stop.store(true, Ordering::Relaxed);
                }
            });
        }
    }

    fn welcome(&mut self, ui: &mut egui::Ui) {
        ui.add_space(ui.available_height() * 0.18);
        ui.vertical_centered(|ui| {
            ui.heading("RadioFoundry CPS");
            ui.label(
                egui::RichText::new("Program your radio's channels, zones and contacts.")
                    .color(ui.visuals().weak_text_color()),
            );
            ui.label(
                egui::RichText::new("Unofficial editor, not made by the RadioFoundry project.")
                    .color(ui.visuals().weak_text_color()),
            );
            ui.add_space(22.0);
            ui.horizontal(|ui| {
                let w = 2.0 * 190.0 + ui.spacing().item_spacing.x;
                ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
                let read =
                    theme::primary(ui, "Read from radio", 17.0).min_size(egui::vec2(190.0, 44.0));
                if ui
                    .add_enabled(!self.busy() && !self.port.is_empty(), read)
                    .clicked()
                {
                    self.start_read(&ui.ctx().clone());
                }
                if ui
                    .add(
                        egui::Button::new(egui::RichText::new("Open image…").size(17.0))
                            .min_size(egui::vec2(190.0, 44.0)),
                    )
                    .clicked()
                {
                    self.open_dialog();
                }
            });
            ui.add_space(10.0);
            if ui.link("Start a new, empty codeplug").clicked() {
                self.new_codeplug();
            }
            ui.add_space(16.0);
            if self.port.is_empty() {
                ui.colored_label(
                    theme::palette(ui).warn,
                    "No USB serial port found. Connect the radio's cable, then press Refresh.",
                );
            } else {
                ui.label(
                    egui::RichText::new(format!("Radio on {}", self.port_label()))
                        .color(ui.visuals().weak_text_color()),
                );
            }
        });
    }
}

impl eframe::App for App {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let (Some(k), Some(d)) = (&mut self.drafts, &mut self.doc) {
            let _ = k.keep(d, self.doc_serial);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
        self.keep_draft(&ui.ctx().clone());
        self.log_told();
    }
}

impl App {
    fn draw(&mut self, ui: &mut egui::Ui) {
        // egui leaves its root window node unnamed; a screen reader then announces an empty window
        ui.ctx().accesskit_node_builder(egui::accesskit_root_id(), |n| n.set_label("RadioFoundry CPS"));
        self.ctx = Some(ui.ctx().clone());
        self.poll_read();
        self.poll_iddb();
        self.poll_chooser();
        if let Some(d) = &self.doc {
            let key = (self.doc_serial, d.generation);
            if key != self.problems_key {
                self.problems = problems::validate(&d.cp, None);
                self.problems.extend(problems::radio_problems(&d.cp, d.radio_features.as_deref()));
                self.problems.extend(problems::area_problems(&d.cp, &d.base));
                self.problems_key = key;
            }
        } else {
            self.problems.clear();
            self.problems_key = (u64::MAX, u64::MAX);
        }
        if let Some(d) = &self.doc {
            widgets::publish_offered(ui.ctx(), &d.cp, d.radio_features.as_deref());
        }
        if let (Some(m), Some(doc)) = (&mut self.merging, &mut self.doc) {
            match m.show(ui.ctx(), &doc.cp) {
                Some(merging::Done::Merge(cp, said)) => {
                    let before = std::mem::replace(&mut doc.cp, *cp);
                    doc.note(before, None);
                    self.status = said;
                    self.merging = None;
                }
                Some(merging::Done::Cancel) => self.merging = None,
                None => {}
            }
        }
        if self.compared.as_mut().is_some_and(|c| c.show(ui.ctx())) {
            self.compared = None;
        }
        if self.notice.as_ref().is_some_and(|(title, told)| notice::show(ui.ctx(), title, told)) {
            self.notice = None;
        }
        if let Some((secrets, tftp)) = self.confirm_keys {
            let (mut without, mut with, mut cancel) = (false, false, false);
            let (title, text, no, yes) = match secrets {
                Secrets::Unread => (
                    "Save the settings area too?",
                    "This codeplug has a settings area this editor can't read: it is damaged, from a later version or another firmware's. It can hold secret keys, and a saved file can be copied or shared, so by default it leaves the area out.".to_string(),
                    "Save without it",
                    "Include it",
                ),
                s => (
                    "Save the secret keys too?",
                    format!("This codeplug holds {}. A saved file can be copied or shared, so by default it leaves the keys out.", notice::many(if let Secrets::Keys(n) = s { n } else { 0 }, "secret key")),
                    "Save without keys",
                    "Include the keys",
                ),
            };
            let m = notice::window(ui.ctx(), "confirm_keys").show(ui.ctx(), |ui| {
                ui.set_width(480.0);
                ui.heading(title);
                ui.add_space(6.0);
                ui.label(text);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.add(theme::primary(ui, no, 15.0)).clicked() {
                        without = true;
                    }
                    if ui.button(yes).clicked() {
                        with = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
            if without || with || cancel || m.should_close() {
                self.confirm_keys = None;
            }
            if without || with {
                self.save_or_tftp(with, tftp);
            }
        }
        if let Some(what) = self.confirm_replace {
            let (mut go, mut cancel) = (false, false);
            let (title, by, yes) = match what {
                Replace::New => ("Start a new codeplug?", "A new codeplug replaces it.", "Start new"),
                Replace::Open => ("Open another codeplug?", "The file you open replaces it.", "Open another"),
                Replace::Read => ("Read from the radio?", "The radio's codeplug replaces it.", "Read"),
            };
            let m = notice::window(ui.ctx(), "confirm_replace").show(ui.ctx(), |ui| {
                ui.set_width(440.0);
                ui.heading(title);
                ui.add_space(6.0);
                ui.label(format!("The edits in this codeplug have not been saved to a file or written to the radio. {by}"));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.add(theme::primary(ui, yes, 15.0)).clicked() {
                        go = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
            if go || cancel || m.should_close() {
                self.confirm_replace = None;
            }
            if go {
                self.replace(what, &ui.ctx().clone());
            }
        }
        self.found_dialog(ui);
        self.iddb_dialog(ui);
        let ctx = ui.ctx().clone();
        let port = self.port.clone();
        if let Some(bar) = self.flow.show(&ctx, &port, self.doc.as_mut()) {
            // The bar says it; the bottom bar would only repeat it, so it drops what it said before.
            self.banner = Some(bar);
            self.status.clear();
        }
        if let Some(f) = self.flow.facts.take() {
            self.radio_facts = f;
        }
        self.satellites.show(&ctx, &port, &self.port_label());
        self.report.show(&ctx);
        // Ctrl+Z / Ctrl+Y (or Ctrl+Shift+Z) outside a text field
        let (z, y, shift) = ui.input(|i| {
            (
                i.modifiers.command && i.key_pressed(egui::Key::Z),
                i.modifiers.command && i.key_pressed(egui::Key::Y),
                i.modifiers.shift,
            )
        });
        if !ui.ctx().egui_wants_keyboard_input() {
            if let Some(d) = &mut self.doc {
                if z && shift || y {
                    d.redo();
                } else if z {
                    d.undo();
                }
            }
        }

        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(4.0);
            self.top_bar(ui);
            ui.add_space(4.0);
        });
        if let Some(outcome::Bar { ok, text, all, backup }) = self.banner.clone() {
            let p = theme::palette(ui);
            let colour = if ok { p.ok } else { p.bad };
            let (mut close, mut report) = (false, false);
            egui::Panel::top("banner").show(ui, |ui| {
                egui::Frame::new()
                    .fill(colour.gamma_multiply(0.16))
                    .stroke(egui::Stroke::new(1.0, colour))
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        // the button first, so a long text wraps in the width that is left
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                            if ui.small_button("x").on_hover_text("Close").clicked() {
                                close = true;
                            }
                            if !ok && ui.small_button("Report…").clicked() {
                                report = true;
                            }
                            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                let l = ui.label(text.as_str());
                                if !all.is_empty() {
                                    l.on_hover_text(all);
                                }
                                if let Some(b) = &backup {
                                    let name = egui::RichText::new(format!("Backup: {}", outcome::file_name(b))).small().color(p.muted);
                                    ui.label(name).on_hover_text(b.display().to_string());
                                }
                            });
                        });
                    });
            });
            if close {
                self.banner = None;
            }
            if report {
                self.open_report();
            }
        }
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                let name = self.doc.as_ref().map_or_else(String::new, |d| {
                    let name = std::path::Path::new(&d.source).file_name();
                    name.map_or_else(|| d.source.clone(), |n| n.to_string_lossy().into_owned())
                });
                let unsaved = self.doc.as_mut().is_some_and(Doc::unsaved);
                let saved = if unsaved { "Unsaved changes" } else { "No unsaved changes" };
                let (e, w) = (
                    problems::error_count(&self.problems),
                    self.problems
                        .iter()
                        .filter(|p| p.level == Level::Warning)
                        .count(),
                );
                let text = if e + w == 0 {
                    "No problems".to_string()
                } else {
                    format!("{}, {}", notice::many(e, "error"), notice::many(w, "warning"))
                };
                // The message gives way, not what stands after it: a long path is cut short (the pointer on it shows all)
                let width = |t: &str| widgets::text_width(ui, t) + 2.0 * ui.spacing().item_spacing.x;
                let name_width = width(&name).min(BAR_NAME_WIDTH);
                let mut rest = width("Auto") + width("Dark") + width("Light") + 6.0 * ui.spacing().button_padding.x;
                if self.doc.is_some() {
                    rest += name_width + width(saved) + width(&text) + 4.0 * ui.spacing().button_padding.x;
                }
                let room = (ui.available_width() - rest).max(60.0);
                widgets::cut_label(ui, &self.status, room);
                if self.doc.is_some() {
                    ui.separator();
                    widgets::cut_label(ui, &name, name_width);
                    let p = theme::palette(ui);
                    if unsaved {
                        ui.colored_label(p.warn, saved);
                    } else {
                        ui.label(egui::RichText::new(saved).color(p.muted));
                    }
                    let colour = if e > 0 {
                        p.bad
                    } else if w > 0 {
                        p.warn
                    } else {
                        p.ok
                    };
                    if ui
                        .add(egui::Button::new(egui::RichText::new(text).color(colour)).small())
                        .on_hover_text("Show or hide the Problems list")
                        .clicked()
                    {
                        self.show_problems = !self.show_problems;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut pref = ui.ctx().options(|o| o.theme_preference);
                    // Text labels: the symbol glyphs egui uses are not in the bundled font.
                    for (value, label) in [
                        (egui::ThemePreference::System, "Auto"),
                        (egui::ThemePreference::Dark, "Dark"),
                        (egui::ThemePreference::Light, "Light"),
                    ] {
                        ui.selectable_value(&mut pref, value, label);
                    }
                    ui.ctx().set_theme(pref);
                });
            });
        });
        if self.show_problems && !self.problems.is_empty() {
            let mut jump: Option<(Table, Option<u16>)> = None;
            let mut fix_weather = false;
            let weather = self
                .doc
                .as_ref()
                .map_or(0, |d| d.cp.channels.iter().filter(|c| freqs::is_weather(c.rx_hz) && !c.rx_only).count());
            egui::Panel::bottom("problems")
                .resizable(true)
                .default_size(140.0)
                .show(ui, |ui| {
                    let p = theme::palette(ui);
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Problems").strong().color(p.accent));
                        if weather > 0
                            && ui
                                .button(format!("Set RX only on {}", notice::many(weather, "weather channel")))
                                .on_hover_text("North American weather frequencies: the channel keeps its frequencies and can no longer transmit")
                                .clicked()
                        {
                            fix_weather = true;
                        }
                    });
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for pr in &self.problems {
                                let (mark, colour) = if pr.level == Level::Error {
                                    ("error", p.bad)
                                } else {
                                    ("warning", p.warn)
                                };
                                let place = match (pr.table, pr.number) {
                                    (Table::General, _) => "General".to_string(),
                                    (t, Some(n)) => format!(
                                        "{} {n}{}",
                                        problem_table(t),
                                        if pr.item.is_empty() {
                                            String::new()
                                        } else {
                                            format!(" {}", pr.item)
                                        }
                                    ),
                                    (t, None) => problem_table(t).to_string(),
                                };
                                ui.horizontal(|ui| {
                                    ui.colored_label(colour, mark);
                                    if ui.link(format!("{place}: {}", pr.message)).clicked() {
                                        jump = Some((pr.table, pr.number));
                                    }
                                });
                            }
                        });
                });
            if fix_weather {
                if let Some(d) = &mut self.doc {
                    let before = d.cp.clone();
                    let n = freqs::set_weather_rx_only(&mut d.cp);
                    d.note(before, None);
                    self.status = format!("Set RX only on {}.", notice::many(n, "weather channel"));
                    // The toolbar was drawn before this edit: draw again so Write to radio lights up at once.
                    ui.ctx().request_repaint();
                }
            }
            if let Some((t, n)) = jump {
                self.tables.clear_filters();
                match t {
                    Table::Channels => {
                        self.tab = Tab::Channels;
                        self.channel = n;
                    }
                    Table::Zones => {
                        self.tab = Tab::Zones;
                        self.zone = n.map_or(0, |n| usize::from(n).saturating_sub(1));
                    }
                    Table::Contacts => {
                        self.tab = Tab::Contacts;
                        self.contact = n;
                    }
                    Table::General => self.tab = Tab::General,
                    Table::Systems => {
                        self.tab = Tab::Systems;
                        self.system = n;
                    }
                    Table::Dtmf => {
                        self.tab = Tab::Dtmf;
                        self.dtmf = n.map(|n| n as u8);
                    }
                    Table::Aprs => {
                        self.tab = Tab::Aprs;
                        self.aprs = n.map(|n| n as u8);
                    }
                    Table::RxLists => {
                        self.tab = Tab::Lists;
                        self.list = self
                            .doc
                            .as_ref()
                            .and_then(|d| {
                                d.cp.rx_lists
                                    .iter()
                                    .position(|l| Some(u16::from(l.number)) == n)
                            })
                            .unwrap_or(0);
                    }
                }
            }
        }
        let mut read_iddb = false;
        egui::CentralPanel::default().show(ui, |ui| {
            if self.doc.is_none() {
                self.welcome(ui);
                return;
            }
            let Some(doc) = &mut self.doc else { return };
            ui.horizontal(|ui| {
                let cp = &doc.cp;
                ui.selectable_value(
                    &mut self.tab,
                    Tab::Channels,
                    format!("Channels  {}", cp.channels.len()),
                );
                ui.selectable_value(&mut self.tab, Tab::Zones, format!("Zones  {}", cp.zones.len()));
                ui.selectable_value(
                    &mut self.tab,
                    Tab::Contacts,
                    format!("Contacts  {}", cp.contacts.len()),
                );
                ui.selectable_value(
                    &mut self.tab,
                    Tab::IdDb,
                    format!("ID Database{}", cp.iddb.as_ref().map_or(String::new(), |h| format!("  {}", h.count))),
                );
                ui.selectable_value(
                    &mut self.tab,
                    Tab::Lists,
                    format!("RX Group Lists  {}", cp.rx_lists.len()),
                );
                ui.selectable_value(
                    &mut self.tab,
                    Tab::Dtmf,
                    format!("DTMF  {}", cp.dtmf_contacts.len()),
                );
                ui.selectable_value(&mut self.tab, Tab::Aprs, format!("APRS  {}", cp.aprs.len()));
                ui.selectable_value(&mut self.tab, Tab::Systems, format!("Systems  {}", cp.systems.len()));
                ui.selectable_value(&mut self.tab, Tab::General, "General");
            });
            ui.separator();
            let before = doc.cp.clone();
            let gen_before = doc.generation;
            match self.tab {
                Tab::Channels => channels::show(ui, &mut doc.cp, &mut self.channel, self.tables.of(rfcps_core::bulk::Table::Channels, self.doc_serial)),
                Tab::Zones => zones::show(ui, &mut doc.cp, &mut self.zone, self.tables.of(rfcps_core::bulk::Table::Zones, self.doc_serial)),
                Tab::Contacts => {
                    if contacts::show(ui, &mut doc.cp, &mut self.contact, self.tables.of(rfcps_core::bulk::Table::Contacts, self.doc_serial)) {
                        self.tab = Tab::IdDb;
                        self.iddb.show_actions();
                    }
                }
                Tab::IdDb => {
                    // the database left on the radio, and a button that reads it
                    if let Some((seen, _, false)) = self.iddb_on_radio.as_ref().filter(|_| self.reading_iddb.is_none() && !doc.iddb_changed) {
                        ui.label(iddbtab::on_radio_text(seen));
                        ui.horizontal(|ui| {
                            read_iddb = ui.add_enabled(self.reading.is_none() && !self.flow.busy(), egui::Button::new("Read it from the radio")).clicked();
                            if ui.button("Remove it from the radio").clicked() {
                                self.iddb.ask_remove();
                            }
                        });
                        ui.add_space(6.0);
                    }
                    iddbtab::show(ui, doc, &mut self.iddb, self.radio_facts);
                }
                Tab::Lists => lists::show(ui, &mut doc.cp, &mut self.list, self.tables.of(rfcps_core::bulk::Table::RxLists, self.doc_serial)),
                Tab::Dtmf => dtmf::show(ui, &mut doc.cp, &mut self.dtmf, self.tables.of(rfcps_core::bulk::Table::Dtmf, self.doc_serial)),
                Tab::Aprs => aprs::show(ui, &mut doc.cp, &mut self.aprs, self.tables.of(rfcps_core::bulk::Table::Aprs, self.doc_serial)),
                Tab::Systems => systems::show(ui, &mut doc.cp, &mut self.system),
                Tab::General => {
                    let newer = rfcps_core::kv::decode_area(doc.base.bytes()).state
                        == rfcps_core::kv::AreaState::Newer;
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| general::show(ui, &mut doc.cp, newer, self.last_radio.as_ref()));
                }
            }
            let focus = ui.memory(|m| m.focused());
            let generation = gen_before;
            // a change of the ID database made its own history step
            if doc.generation == gen_before {
                doc.note(before, focus);
            }
            if doc.generation != generation {
                // Same reason: the toolbar above shows the state from before this edit.
                ui.ctx().request_repaint();
            }
        });
        if read_iddb {
            self.start_iddb_read();
        }
    }
}

/// Whether to run on X11 although a Wayland session is there: an X server (`DISPLAY`, XWayland on a Wayland desktop) is
/// reachable, the person did not ask for Wayland (`RFCPS_WAYLAND`), and there is a Wayland session to step around.
#[cfg(any(target_os = "linux", test))]
fn prefer_x11(env: impl Fn(&str) -> Option<std::ffi::OsString>) -> bool {
    let set = |k: &str| env(k).is_some_and(|v| !v.is_empty());
    set("DISPLAY") && !set("RFCPS_WAYLAND") && (set("WAYLAND_DISPLAY") || set("WAYLAND_SOCKET"))
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = cli::run(&args) {
        std::process::exit(code);
    }
    // On Linux, use the X11 window system (through XWayland on a Wayland desktop): the desktop then draws the normal
    // title bar and buttons, where a Wayland window gets a plain fallback frame. winit no longer reads
    // WINIT_UNIX_BACKEND (removed in 0.29): it takes Wayland when WAYLAND_DISPLAY is set, so hide that from this
    // process. RFCPS_WAYLAND=1 keeps Wayland.
    #[cfg(target_os = "linux")]
    if prefer_x11(|k| std::env::var_os(k)) {
        if let Some(w) = std::env::var_os("WAYLAND_DISPLAY") {
            let _ = report::WAYLAND.set(w);
        }
        std::env::remove_var("WAYLAND_DISPLAY");
        std::env::remove_var("WAYLAND_SOCKET");
    }
    report::catch_crashes(worker::data_dir());
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1240.0, 680.0])
            .with_title("RadioFoundry CPS")
            .with_app_id("rfcps")
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../../../packaging/rfcps.png"))
                    .expect("bundled icon"),
            ),
        ..Default::default()
    };
    eframe::run_native(
        "RadioFoundry CPS",
        options,
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            theme::load_cjk_fallback(&cc.egui_ctx);
            let mut app = App::new();
            app.iddb.keep_choices_in(worker::data_dir().join("id-database-settings.json"));
            app.satellites.keep_choice_in(worker::data_dir().join("satellites.json"));
            app.use_drafts(worker::data_dir().join("drafts"));
            if report::crashed(&worker::data_dir()) {
                app.status = "The program stopped by itself last time. Report a problem, at the top, has the details.".into();
            }
            // `rfcps file.bin` opens that image at start.
            if let Some(path) = std::env::args_os().nth(1) {
                app.open_path(std::path::Path::new(&path));
            }
            Ok(Box::new(app))
        }),
    )
}

fn problem_table(t: Table) -> &'static str {
    match t {
        Table::General => "General",
        Table::Channels => "Channel",
        Table::Zones => "Zone",
        Table::Contacts => "Contact",
        Table::RxLists => "RX group list",
        Table::Systems => "System",
        Table::Dtmf => "DTMF contact",
        Table::Aprs => "APRS configuration",
    }
}

#[cfg(test)]
mod display_tests {
    use super::prefer_x11;
    use std::ffi::OsString;

    fn with(vars: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<OsString> {
        move |k| vars.iter().find(|(n, _)| *n == k).map(|(_, v)| OsString::from(v))
    }

    #[test]
    fn a_wayland_desktop_with_xwayland_runs_on_x11() {
        assert!(prefer_x11(with(&[("DISPLAY", ":0"), ("WAYLAND_DISPLAY", "wayland-0")])));
        assert!(prefer_x11(with(&[("DISPLAY", ":1"), ("WAYLAND_SOCKET", "3")])));
    }

    #[test]
    fn nothing_changes_without_xwayland_without_wayland_or_when_wayland_is_asked_for() {
        assert!(!prefer_x11(with(&[("WAYLAND_DISPLAY", "wayland-0")])), "no X server to fall back on");
        assert!(!prefer_x11(with(&[("DISPLAY", ":0")])), "an X11 session already");
        assert!(!prefer_x11(with(&[("DISPLAY", ":0"), ("WAYLAND_DISPLAY", "wayland-0"), ("RFCPS_WAYLAND", "1")])));
        assert!(!prefer_x11(with(&[("DISPLAY", ""), ("WAYLAND_DISPLAY", "wayland-0")])), "an empty DISPLAY is none");
        assert!(!prefer_x11(with(&[])));
    }
}
