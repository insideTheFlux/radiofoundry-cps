// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! Writing to a radio, step by step: a list of what will change, the go-ahead, a progress bar, and the result.

use crate::doc::Doc;
use crate::theme;
use crate::worker::{self, WriteMsg};
use eframe::egui;
use rfcps_core::diff::{self, Change, Kind};
use rfcps_core::problems::Table;
use rfcps_core::Codeplug;
use std::sync::mpsc::Receiver;

pub enum State {
    Idle,
    /// The changes, whether the codeplug is from a file or new, whether it is empty (no channels, zones or contacts),
    /// and whether the person ticked the box that allows writing an empty one.
    Confirm(Vec<Change>, bool, bool, bool),
    Running {
        rx: Receiver<WriteMsg>,
        phase: String,
        progress: (usize, usize),
    },
    Done {
        ok: bool,
        text: String,
    },
}

pub struct Flow {
    pub state: State,
    /// The records of the ID database this write sends, when the document changed it.
    iddb: Option<usize>,
    /// The box that keeps the radio's own name, IDs and boot text, as last set: it stays for the next radio.
    keep_identity: bool,
}

fn table_name(t: Table) -> &'static str {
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

impl Flow {
    pub fn new() -> Self {
        Self { state: State::Idle, iddb: None, keep_identity: false }
    }

    pub fn busy(&self) -> bool {
        !matches!(self.state, State::Idle)
    }

    /// Opens the confirmation for the edits in `doc`.
    pub fn request(&mut self, doc: &Doc) {
        let old = Codeplug::decode(&doc.base);
        let empty = doc.cp.channels.is_empty() && doc.cp.zones.is_empty() && doc.cp.contacts.is_empty();
        self.iddb = doc.iddb_pending.then(|| doc.cp.iddb.as_ref().map_or(0, |h| h.count as usize));
        self.state = State::Confirm(diff::changes(&old, &doc.cp), doc.from_file, empty, false);
    }

    /// Draws whatever dialog the flow is at, and moves it on. Returns a status line when the write ends.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        port: &str,
        doc: Option<&mut Doc>,
    ) -> Option<String> {
        let mut status = None;
        let mut next: Option<State> = None;
        let iddb = self.iddb;
        let keep = &mut self.keep_identity;
        match &mut self.state {
            State::Idle => {}
            State::Confirm(changes, from_file, empty, ack) => {
                let mut go = false;
                let mut cancel = false;
                let m = egui::Modal::new(egui::Id::unique("write_confirm")).show(ctx, |ui| {
                    ui.set_width(520.0);
                    ui.heading("Write to radio");
                    ui.add_space(6.0);
                    ui.label(format!("Radio on {port}."));
                    ui.label("First, the radio's current codeplug is saved as a backup. Then only the changed blocks are written, and the radio is read back to check them.");
                    ui.add_space(8.0);
                    if *from_file {
                        ui.label("This codeplug was not read from the radio (it is from a file, new, or already written to another radio). The radio's codeplug will be replaced by it: whatever differs on the radio is overwritten (only those blocks are written).");
                        ui.add_space(6.0);
                        // Only here: a codeplug read from this radio already has its identity, and an edit of it is meant
                        ui.checkbox(keep, "Keep this radio's name, IDs and boot text")
                            .on_hover_text("To program one codeplug into several radios. The IDs are the DMR ID and the radio's P25 and NXDN unit IDs; a radio without a unit ID stays without one. An ID set on a channel or a system comes from this codeplug.");
                    } else if changes.is_empty() {
                        ui.label(if iddb.is_some() { "No codeplug records changed." } else { "No records changed." });
                    } else {
                        ui.strong(format!("{} change(s):", changes.len()));
                        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                            for c in changes.iter() {
                                let (mark, colour) = match c.kind {
                                    Kind::Added => ("+", theme::palette(ui).ok),
                                    Kind::Changed => ("~", theme::palette(ui).warn),
                                    Kind::Removed => ("-", theme::palette(ui).bad),
                                };
                                ui.horizontal(|ui| {
                                    ui.colored_label(colour, mark);
                                    let who = match c.number {
                                        Some(n) => format!("{} {n} {}", table_name(c.table), c.name),
                                        None => table_name(c.table).to_string(),
                                    };
                                    ui.label(if c.detail.is_empty() { who } else { format!("{who}: {}", c.detail) });
                                });
                            }
                        });
                    }
                    if let Some(n) = iddb {
                        ui.add_space(8.0);
                        ui.strong("ID database");
                        ui.label(if n == 0 {
                            "The radio's DMR ID database will be erased.".to_string()
                        } else {
                            format!("The radio's DMR ID database will be replaced by one of {n} record{}. It is sent after the codeplug and is not part of the backup.", if n == 1 { "" } else { "s" })
                        });
                    }
                    if *empty {
                        ui.add_space(8.0);
                        ui.colored_label(
                            theme::palette(ui).bad,
                            "This codeplug is empty: no channels, zones or contacts. Writing it erases all of them from the radio.",
                        );
                        ui.checkbox(ack, "I want to erase the radio's channels, zones and contacts");
                    }
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        let allowed = !*empty || *ack;
                        if ui
                            .add_enabled(allowed, theme::primary(ui, "Write to radio", 15.0))
                            .clicked()
                        {
                            go = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                });
                if cancel || m.should_close() {
                    next = Some(State::Idle);
                } else if go {
                    if let Some(d) = doc {
                        let rx = worker::write_radio(
                            port.to_string(),
                            if d.from_file { None } else { Some(d.base.clone()) },
                            d.encoded(),
                            iddb.is_some(),
                            d.from_file && *keep,
                            ctx.clone(),
                        );
                        next = Some(State::Running {
                            rx,
                            phase: "Starting…".into(),
                            progress: (0, 0),
                        });
                    } else {
                        next = Some(State::Idle);
                    }
                }
            }
            State::Running {
                rx,
                phase,
                progress,
            } => {
                let mut done = None;
                while let Ok(m) = rx.try_recv() {
                    match m {
                        WriteMsg::Phase(p) => {
                            *phase = p;
                            *progress = (0, 0);
                        }
                        WriteMsg::Progress(d, t) => *progress = (d, t),
                        WriteMsg::Done(r) => done = Some(r),
                    }
                }
                egui::Modal::new(egui::Id::unique("write_running")).show(ctx, |ui| {
                    ui.set_width(420.0);
                    ui.heading("Writing to the radio");
                    ui.add_space(6.0);
                    ui.label(phase.as_str());
                    let (d, t) = *progress;
                    ui.add(
                        egui::ProgressBar::new(if t == 0 { 0.0 } else { d as f32 / t as f32 })
                            .text(if t == 0 {
                                String::new()
                            } else {
                                format!("{d}/{t} blocks")
                            }),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("Don't unplug the radio or turn it off.")
                            .color(theme::palette(ui).warn),
                    );
                });
                if let Some(r) = done {
                    next = Some(match r {
                        Ok(w) => {
                            if let Some(d) = doc {
                                d.mark_saved();
                                // so the same codeplug can go to the next radio without closing the editor
                                d.offer_next_radio();
                            }
                            let text = write_done_text(&w);
                            status = Some(text.clone());
                            State::Done { ok: true, text }
                        }
                        Err(e) => {
                            status = Some(format!("Write failed: {e}"));
                            State::Done { ok: false, text: e }
                        }
                    });
                }
            }
            State::Done { ok, text } => {
                let mut close = false;
                let m = egui::Modal::new(egui::Id::unique("write_done")).show(ctx, |ui| {
                    ui.set_width(520.0);
                    ui.heading(if *ok {
                        "Written"
                    } else {
                        "The write did not complete"
                    });
                    ui.add_space(6.0);
                    ui.label(text.as_str());
                    ui.add_space(12.0);
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                });
                if close || m.should_close() {
                    next = Some(State::Idle);
                }
            }
        }
        if let Some(n) = next {
            self.state = n;
        }
        status
    }
}

/// What the green bar and the "Written" box say after a write: one line for the result, then the backup's path on its
/// own line (it is long), then the ID database notes, one per line, so the window needs no extra width.
fn write_done_text(w: &crate::worker::WriteDone) -> String {
    let mut lines = vec![if w.blocks == 0 {
        "The radio already holds this codeplug; nothing needed writing, so no backup was made.".to_string()
    } else {
        format!(
            "The radio now holds this codeplug ({} block(s) written and read back to verify).\nBackup of the old codeplug: {}",
            w.blocks,
            w.backup.display()
        )
    }];
    if let Some(k) = &w.kept {
        let name = if k.name.is_empty() { "none" } else { &k.name };
        let id = |n: u32| if n == 0 { "none".to_string() } else { n.to_string() };
        let units = k.units.map_or_else(String::new, |(p25, nxdn)| format!(", P25 unit ID ({}), NXDN unit ID ({})", id(p25), id(nxdn.into())));
        lines.push(format!("The radio kept its own name ({name}), DMR ID ({}){units} and boot text.", id(k.dmr_id)));
    }
    if let Some(note) = &w.iddb_note {
        lines.push(note.clone());
    }
    if let Some(n) = w.iddb_blocks {
        lines.push(if n == 0 {
            "The radio already held this ID database.".to_string()
        } else {
            let patched = if w.iddb_patched > 0 { format!(", {} of them as patches", w.iddb_patched) } else { String::new() };
            format!("The ID database was written ({n} block(s){patched}, read back to verify).")
        });
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use rfcps_core::Image;

    #[test]
    fn an_empty_codeplug_needs_the_box_ticked_before_it_can_be_written() {
        let mut f = Flow::new();
        let mut d = Doc::from_image(Image::blank(), "new".into());
        f.request(&d);
        assert!(matches!(f.state, State::Confirm(_, _, true, false)));
        d.cp.channels.push(rfcps_core::records::Channel::new(1, 146_520_000, 146_520_000));
        f.request(&d);
        assert!(matches!(f.state, State::Confirm(_, _, false, false)));
    }

    const KEEP: &str = "Keep this radio's name, IDs and boot text";

    /// The confirmation for `doc`, drawn; `click` ticks the box first. Returns whether the box shows.
    fn confirm(f: Flow, mut doc: Doc, click: bool) -> (bool, Flow) {
        use egui_kittest::kittest::Queryable;
        let mut f = f;
        f.request(&doc);
        let mut h = egui_kittest::Harness::new_ui_state(
            |ui, (f, doc): &mut (Flow, Doc)| {
                f.show(&ui.ctx().clone(), "test port", Some(doc));
            },
            (f, { doc.generation += 1; doc }),
        );
        h.run();
        let shown = h.query_by_label(KEEP).is_some();
        if click {
            h.get_by_label(KEEP).click();
            h.run();
        }
        let keep = h.state().0.keep_identity;
        (shown, Flow { state: State::Idle, iddb: None, keep_identity: keep })
    }

    #[test]
    fn the_keep_identity_box_shows_only_for_a_codeplug_not_read_from_the_radio_and_stays_set() {
        let doc = |from_file| {
            let mut d = Doc::from_image(Image::blank(), "x".into());
            d.from_file = from_file;
            d
        };
        let (shown, f) = confirm(Flow::new(), doc(true), true);
        assert!(shown && f.keep_identity);
        // read from this radio: its name is an edit like any other, so there is no box
        let (shown, f) = confirm(f, doc(false), false);
        assert!(!shown);
        // the next radio
        let (shown, f) = confirm(f, doc(true), false);
        assert!(shown && f.keep_identity);
    }

    use crate::worker::WriteDone;

    fn done(blocks: usize) -> WriteDone {
        WriteDone {
            blocks,
            iddb_blocks: None,
            iddb_patched: 0,
            iddb_note: None,
            kept: None,
            backup: "/home/u/RadioFoundry-CPS/backups/codeplug-20261212-012848-ttyUSB0.bin".into(),
        }
    }

    #[test]
    fn the_id_database_line_says_how_many_blocks_were_patches() {
        let mut w = done(0);
        w.iddb_blocks = Some(19);
        assert!(write_done_text(&w).ends_with("The ID database was written (19 block(s), read back to verify)."));
        w.iddb_patched = 9;
        assert!(write_done_text(&w).ends_with("The ID database was written (19 block(s), 9 of them as patches, read back to verify)."));
    }

    #[test]
    fn the_backup_path_is_on_its_own_line() {
        let t = write_done_text(&done(1));
        let lines: Vec<&str> = t.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].ends_with("read back to verify)."));
        assert!(!lines[0].contains("backups"));
        assert!(lines[1].starts_with("Backup of the old codeplug: "));
        assert!(lines[1].ends_with("ttyUSB0.bin"));
    }

    #[test]
    fn a_kept_identity_is_named_on_its_own_line() {
        let mut w = done(1);
        let kept = |name: &str, dmr_id, units| Some(crate::worker::Kept { name: name.into(), dmr_id, units });
        w.kept = kept("N0CALL", 3_100_123, None);
        let t = write_done_text(&w);
        assert_eq!(t.lines().count(), 3);
        assert!(t.ends_with("The radio kept its own name (N0CALL), DMR ID (3100123) and boot text."));
        w.kept = kept("", 0, None);
        assert!(write_done_text(&w).ends_with("own name (none), DMR ID (none) and boot text."));
        w.kept = kept("N0CALL", 3_100_123, Some((3_100_124, 0)));
        assert!(write_done_text(&w).ends_with("DMR ID (3100123), P25 unit ID (3100124), NXDN unit ID (none) and boot text."));
    }

    #[test]
    fn nothing_to_write_has_one_line_and_no_backup() {
        let t = write_done_text(&done(0));
        assert_eq!(t.lines().count(), 1);
        assert!(!t.contains("backups"));
    }

    #[test]
    fn id_database_lines_follow_one_per_line() {
        let mut w = done(1);
        w.iddb_blocks = Some(3);
        w.iddb_note = Some("Compact format.".into());
        let t = write_done_text(&w);
        assert_eq!(t.lines().count(), 4);
        assert!(t.lines().nth(2) == Some("Compact format."));
        assert!(t.lines().nth(3).unwrap().starts_with("The ID database was written (3 block(s)"));
    }
}
