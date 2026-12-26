// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! Writing to a radio, step by step: a list of what will change, the go-ahead, a progress bar, and the result.

use crate::doc::Doc;
use crate::outcome::{self, Bar, Outcome};
use crate::worker::{self, Left, WriteMsg};
use crate::{notice, theme};
use eframe::egui;
use rfcps_core::diff::{self, Change, Kind};
use rfcps_core::modes::nxdn_unit_fallback;
use rfcps_core::problems::Table;
use rfcps_core::records::{Edited, Identity};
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
    /// Asking whether these keys may go from the radio, by the name of their system.
    Keys(Vec<(String, usize)>),
    Done(Outcome),
}

pub struct Flow {
    pub state: State,
    /// The names in the ID database this write has to deal with (`Doc::iddb_pending`); 0 erases the radio's.
    iddb: Option<usize>,
    /// The box that sends a file's ID database, as last set. An edit of the database is always sent.
    send_iddb: bool,
    /// What the radio of the last write said of its room for an ID database, for the ID Database tab.
    pub facts: Option<worker::RadioFacts>,
    /// The box that keeps the radio's own name, IDs and boot text, as last set: it stays for the next radio.
    keep_identity: bool,
    /// What of those was edited here since the codeplug was opened or last written: written with the box ticked too.
    edited: Vec<String>,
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
        Self { state: State::Idle, iddb: None, send_iddb: true, facts: None, keep_identity: false, edited: Vec::new() }
    }

    pub fn busy(&self) -> bool {
        !matches!(self.state, State::Idle)
    }

    /// Opens the confirmation for the edits in `doc`.
    pub fn request(&mut self, doc: &Doc) {
        let old = Codeplug::decode(&doc.base);
        let empty = doc.cp.channels.is_empty() && doc.cp.zones.is_empty() && doc.cp.contacts.is_empty();
        self.iddb = doc.iddb_pending().then(|| doc.cp.iddb.as_ref().map_or(0, |h| h.count as usize));
        let (now, g, units) = (Identity::of(&doc.encoded()), &doc.cp.general, &doc.cp.mode_settings);
        self.edited = identity(&now.edited(&doc.opened), true, &g.radio_name, g.dmr_id, Some((units.p25_unit_id, units.nxdn_unit_id)));
        self.state = State::Confirm(diff::changes(&old, &doc.cp), doc.from_file, empty, false);
    }

    /// Draws whatever dialog the flow is at, and moves it on. Returns a status line when the write ends.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        port: &str,
        mut doc: Option<&mut Doc>,
    ) -> Option<Bar> {
        let mut status = None;
        let mut next: Option<State> = None;
        // starts the write; the second time with the person's word on the keys
        let mut start = None;
        let iddb = self.iddb;
        let keep = &mut self.keep_identity;
        let send = &mut self.send_iddb;
        let edited = &self.edited;
        match &mut self.state {
            State::Idle => {}
            State::Confirm(changes, from_file, empty, ack) => {
                let mut go = false;
                let mut cancel = false;
                let m = notice::window(ctx, "write_confirm").show(ctx, |ui| {
                    ui.set_width(480.0);
                    ui.heading("Write to radio");
                    ui.label(egui::RichText::new(format!("Radio on {port}")).color(theme::palette(ui).muted));
                    ui.add_space(8.0);
                    if *from_file {
                        ui.label("This replaces the codeplug on the radio.");
                        notice::small(ui, "Whatever differs there is overwritten.");
                        ui.add_space(4.0);
                        // Only here: a codeplug read from this radio already has its identity, and an edit of it is meant
                        ui.checkbox(keep, "Keep this radio's name, IDs and boot text")
                            .on_hover_text("To program one codeplug into several radios. The IDs are the DMR ID and the radio's P25 and NXDN unit IDs; a radio without a unit ID stays without one. A name or ID you edited since you opened the codeplug or last wrote it to a radio is written as edited. An ID set on a channel or a system comes from this codeplug.");
                        if *keep && !edited.is_empty() {
                            notice::small(ui, &format!("Written as you edited it, not kept: {}.", list(edited)));
                        }
                    } else if changes.is_empty() {
                        ui.label(if iddb.is_some() { "No codeplug records changed." } else { "No records changed." });
                    } else {
                        notice::section(ui, &notice::many(changes.len(), "change"));
                        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                            ui.spacing_mut().interact_size.y = 18.0;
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
                        notice::section(ui, "ID database");
                        // a file's: the radio may hold another one, which no backup has
                        let ask = *from_file && n > 0;
                        let names = notice::many(n, "name");
                        if ask {
                            ui.checkbox(send, format!("Send this codeplug's DMR ID database too ({names})"));
                        } else if n == 0 {
                            ui.label("The radio's DMR ID database is erased.");
                        } else {
                            ui.label(format!("The radio gets this codeplug's DMR ID database ({names})."));
                        }
                        if ask && !*send {
                            notice::small(ui, "The radio keeps its own.");
                        } else {
                            // no backup brings it back
                            let text = egui::RichText::new("The radio's own is replaced, and is not in the backup.");
                            ui.label(text.small().color(theme::palette(ui).warn));
                        }
                    }
                    if *empty {
                        ui.add_space(8.0);
                        ui.colored_label(
                            theme::palette(ui).bad,
                            "This codeplug is empty: no channels, zones or contacts. Writing it erases all of them from the radio.",
                        );
                        ui.checkbox(ack, "I want to erase the radio's channels, zones and contacts");
                    }
                    ui.add_space(8.0);
                    notice::small(ui, "A backup of the radio's codeplug is saved first. The radio is read back afterwards.");
                    ui.add_space(8.0);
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
                    start = Some(false);
                }
            }
            State::Keys(gone) => {
                let (mut go, mut cancel) = (false, false);
                let m = notice::window(ctx, "write_keys").show(ctx, |ui| {
                    ui.set_width(480.0);
                    let n: usize = gone.iter().map(|(_, n)| n).sum();
                    ui.heading("Remove keys from the radio?");
                    ui.add_space(6.0);
                    ui.label(format!("The radio has {} for systems this codeplug doesn't have:", notice::many(n, "encryption key")));
                    ui.add_space(4.0);
                    for (system, n) in gone.iter() {
                        notice::note(ui, &format!("{system}: {}", notice::many(*n, "key")));
                    }
                    ui.add_space(4.0);
                    notice::small(ui, &format!("Nothing is written yet. After the write only the backup has the key{}.", if n == 1 { "" } else { "s" }));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        cancel = ui.add(theme::primary(ui, "Cancel", 15.0)).clicked();
                        go = ui.button("Write anyway").clicked();
                    });
                });
                if go {
                    start = Some(true);
                } else if cancel || m.should_close() {
                    next = Some(State::Idle);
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
                        WriteMsg::Facts(f) => self.facts = Some(f),
                        WriteMsg::Done(r) => done = Some(r),
                    }
                }
                notice::window(ctx, "write_running").show(ctx, |ui| {
                    ui.set_width(420.0);
                    ui.heading("Write to radio");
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
                            if let Some(d) = doc.as_deref_mut() {
                                d.mark_written(w.iddb_blocks.is_some());
                                // so the same codeplug can go to the next radio without closing the editor
                                d.offer_next_radio();
                            }
                            let o = outcome::done(&w);
                            status = Some(o.bar());
                            State::Done(o)
                        }
                        Err(e) if !e.keys.is_empty() => State::Keys(e.keys),
                        Err(e) => {
                            // what the radio holds now is no longer what was read from it: the next write is measured
                            // against what it finds there, else it would be refused and the edits had nowhere to go
                            if let Some(d) = doc.as_deref_mut().filter(|_| e.left != Left::AsItWas) {
                                d.offer_next_radio();
                            }
                            let o = outcome::failed(&e);
                            status = Some(o.bar());
                            State::Done(o)
                        }
                    });
                }
            }
            State::Done(o) => {
                let mut close = false;
                let m = notice::window(ctx, "write_done").show(ctx, |ui| {
                    ui.set_width(480.0);
                    o.show(ui);
                    ui.add_space(12.0);
                    close = ui.button("Close").clicked();
                });
                if close || m.should_close() {
                    next = Some(State::Idle);
                }
            }
        }
        if let (Some(drop_keys), Some(d)) = (start, doc) {
            let write = worker::Write {
                port: port.to_string(),
                base: d.base.clone(),
                from_radio: !d.from_file,
                image: d.encoded(),
                iddb: iddb.is_some_and(|n| *send || !d.from_file || n == 0),
                keep: (d.from_file && *keep).then_some(d.opened),
                drop_keys,
            };
            next = Some(State::Running { rx: worker::write_radio(write, ctx.clone()), phase: "Starting…".into(), progress: (0, 0) });
        }
        if let Some(n) = next {
            self.state = n;
        }
        status
    }
}

/// The parts of a radio's identity that were `edited`, or those that were not, each with its value. A unit ID that isn't set
/// is shown as what the radio transmits then: its DMR ID where that can be one.
pub fn identity(parts: &Edited, edited: bool, name: &str, dmr_id: u32, units: Option<(u32, u16)>) -> Vec<String> {
    let id = |n: u32| if n == 0 { "none".to_string() } else { n.to_string() };
    let unit = |own: u32, sent: u32| if own == 0 && sent != 0 && sent == dmr_id { format!("{sent}, the DMR ID") } else { id(sent) };
    let mut v = Vec::new();
    let mut add = |is: bool, text: String| if is == edited { v.push(text) };
    add(parts.fields[0], format!("name ({})", if name.is_empty() { "none" } else { name }));
    add(parts.fields[1], format!("DMR ID ({})", id(dmr_id)));
    if let Some((p25, nxdn)) = units {
        add(parts.p25_unit_id, format!("P25 unit ID ({})", unit(p25, if p25 == 0 { dmr_id } else { p25 })));
        add(parts.nxdn_unit_id, format!("NXDN unit ID ({})", unit(nxdn.into(), if nxdn == 0 { nxdn_unit_fallback(dmr_id) } else { nxdn.into() })));
    }
    match (parts.fields[2], parts.fields[3]) {
        (a, b) if a == b => add(a, "boot text".into()),
        (first, _) => v.push(format!("{} line of the boot text", if first == edited { "first" } else { "second" })),
    }
    v
}

/// "a, b and c".
pub fn list(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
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
        (shown, Flow { keep_identity: keep, ..Flow::new() })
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

    /// A write that stopped halfway can be done again. The radio no longer holds what was read from it, so a write that asks
    /// for that would be refused, and reading the radio again would throw the edits away.
    #[test]
    fn a_write_that_stopped_halfway_can_be_done_again() {
        use egui_kittest::kittest::Queryable;
        for left in [Left::Part, Left::NoDatabase, Left::AsItWas] {
            let mut d = Doc::from_image(Image::blank(), "radio on test".into());
            let before = d.cp.clone();
            d.cp.general.radio_name = "Q1BBB".into();
            d.note(before, None);
            let (tx, rx) = std::sync::mpsc::channel();
            let mut f = Flow::new();
            f.state = State::Running { rx, phase: "Writing to the radio…".into(), progress: (3, 9) };
            tx.send(WriteMsg::Done(Err(worker::WriteFailed { left, ..String::from("the radio did not answer").into() }))).unwrap();
            let mut h = egui_kittest::Harness::new_ui_state(|ui, (f, doc): &mut (Flow, Doc)| { f.show(&ui.ctx().clone(), "test port", Some(doc)); }, (f, d));
            h.run();
            h.get_by_label("The write did not complete");
            h.get_by_label("The radio did not answer.");
            h.get_by_label("Close").click();
            h.run();
            let (f, d) = h.state_mut();
            assert!(d.unsaved(), "the edits are still here");
            let replaces = left != Left::AsItWas;
            assert_eq!(d.from_file, replaces, "measured against what the radio holds then, or against what was read");
            f.request(d);
            h.run();
            assert_eq!(h.query_by_label("This replaces the codeplug on the radio.").is_some(), replaces);
            assert_eq!(h.query_by_label("1 change").is_some(), !replaces);
        }
    }

    /// A write that would take keys from the radio stops and names them. Cancel is the button at hand.
    #[test]
    fn keys_go_from_the_radio_only_after_a_question() {
        use egui_kittest::kittest::Queryable;
        let flow = || {
            let (tx, rx) = std::sync::mpsc::channel();
            let mut f = Flow::new();
            f.state = State::Running { rx, phase: String::new(), progress: (0, 0) };
            let keys = vec![("Home".to_string(), 2), ("Club".to_string(), 1)];
            tx.send(WriteMsg::Done(Err(worker::WriteFailed { keys, ..String::from("asks").into() }))).unwrap();
            let mut d = Doc::from_image(Image::blank(), "club.bin".into());
            d.from_file = true;
            let mut h = egui_kittest::Harness::new_ui_state(|ui, (f, doc): &mut (Flow, Doc)| { f.show(&ui.ctx().clone(), "/dev/no-such-port", Some(doc)); }, (f, d));
            h.run();
            h
        };
        let mut h = flow();
        h.get_by_label("Remove keys from the radio?");
        h.get_by_label("The radio has 3 encryption keys for systems this codeplug doesn't have:");
        h.get_by_label("Home: 2 keys");
        h.get_by_label("Club: 1 key");
        h.get_by_label("Cancel").click();
        h.run();
        assert!(matches!(h.state().0.state, State::Idle), "nothing is written");
        // the other button starts the write again, which goes on this time
        let mut h = flow();
        h.get_by_label("Write anyway").click();
        h.step();
        assert!(!matches!(h.state().0.state, State::Idle | State::Keys(_)));
    }

    /// With the box ticked, the dialog says before the write what it won't keep.
    #[test]
    fn the_dialog_names_the_edits_that_are_written_all_the_same() {
        use egui_kittest::kittest::Queryable;
        let mut d = Doc::from_image(Image::blank(), "x".into());
        d.from_file = true;
        let before = d.cp.clone();
        (d.cp.general.radio_name, d.cp.general.dmr_id) = ("Q1BBB".into(), 9_991_235);
        d.note(before, None);
        let mut f = Flow::new();
        f.request(&d);
        let mut h = egui_kittest::Harness::new_ui_state(|ui, (f, doc): &mut (Flow, Doc)| { f.show(&ui.ctx().clone(), "test port", Some(doc)); }, (f, d));
        h.run();
        let line = "Written as you edited it, not kept: name (Q1BBB) and DMR ID (9991235).";
        assert!(h.query_by_label(line).is_none(), "the box is not ticked");
        h.get_by_label(KEEP).click();
        h.run();
        h.get_by_label(line);
    }

    /// A codeplug from a file sends its ID database too, unless its box is cleared; it says so before the write.
    #[test]
    fn a_files_id_database_is_offered_with_the_write() {
        use egui_kittest::kittest::Queryable;
        use rfcps_core::iddb;
        let with = |n: u32| {
            let mut img = Image::blank();
            let recs: Vec<_> = (1..=n).map(|i| iddb::Record { id: 9_990_000 + i, text: format!("N{i}ABC") }).collect();
            if n > 0 {
                iddb::write(&mut img, &recs, iddb::Options { format: b'C', ..Default::default() }).unwrap();
            }
            img
        };
        let open = |doc: Doc| {
            let mut f = Flow::new();
            f.request(&doc);
            let mut h = egui_kittest::Harness::new_ui_state(|ui, (f, doc): &mut (Flow, Doc)| { f.show(&ui.ctx().clone(), "test port", Some(doc)); }, (f, doc));
            h.run();
            h
        };
        const BOX: &str = "Send this codeplug's DMR ID database too (3 names)";
        let mut h = open(Doc::from_file(with(3), "club.bin".into()));
        h.get_by_label("The radio's own is replaced, and is not in the backup.");
        h.get_by_label(BOX).click();
        h.run();
        h.get_by_label("The radio keeps its own.");
        assert!(!h.state().0.send_iddb);
        // a file without one says nothing, and neither does a codeplug that was read from this radio
        for doc in [Doc::from_file(with(0), "club.bin".into()), Doc::from_image(with(3), "radio on x".into())] {
            let h = open(doc);
            assert!(h.query_by_label("ID database").is_none() && h.query_by_label(BOX).is_none());
        }
        // one that was removed here takes the radio's away, and there is no box for that
        let mut d = Doc::from_file(with(3), "club.bin".into());
        d.change_iddb(iddb::erase);
        let h = open(d);
        h.get_by_label("The radio's DMR ID database is erased.");
        assert!(h.query_by_label_contains("Send this codeplug's").is_none());
    }
}
