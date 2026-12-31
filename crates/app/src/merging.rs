// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! The window that merges a codeplug from a file into the open one: first what would come of it, then, on Merge, that.

use crate::notice::{counts, note, section, window};
use crate::theme;
use eframe::egui::{self, RichText};
use rfcps_core::merge::{merge, Merged, Options};
use rfcps_core::problems::Table;
use rfcps_core::Codeplug;
use std::collections::HashSet;

pub struct Merging {
    file: String,
    zone_name: String,
    theirs: Codeplug,
    include: HashSet<u16>,
    result: (Codeplug, Merged),
}

pub enum Done {
    Cancel,
    /// The codeplug with the other in it, and what to say of it.
    Merge(Box<Codeplug>, String),
}

impl Merging {
    /// `file` is the name of the file `theirs` came from.
    pub fn new(mine: &Codeplug, theirs: Codeplug, file: String) -> Self {
        let stem = file.rsplit_once('.').map_or(file.as_str(), |x| x.0).trim().to_string();
        let mut m = Self {
            file,
            zone_name: if stem.is_empty() { "Import".into() } else { stem },
            theirs,
            include: HashSet::new(),
            result: (mine.clone(), Merged::default()),
        };
        m.plan(mine);
        m
    }

    fn plan(&mut self, mine: &Codeplug) {
        self.result = merge(mine, &self.theirs, &Options { zone_name: &self.zone_name, include: &self.include, unused: true });
    }

    /// Shows it; what the person decided, once they did.
    pub fn show(&mut self, ctx: &egui::Context, mine: &Codeplug) -> Option<Done> {
        let mut done = None;
        let mut again = false;
        let m = window(ctx, "merging").show(ctx, |ui| {
            ui.set_width(600.0);
            let muted = theme::palette(ui).muted;
            ui.heading("Merge a codeplug into this one");
            ui.label(RichText::new(&self.file).color(muted));
            ui.add_space(8.0);
            let r = &self.result.1;
            let names = ["Channels", "Zones", "Contacts", "RX group lists", "DTMF contacts", "Systems"];
            // the first three always, the others when there are some
            let shown: Vec<(usize, &str)> = r.added.iter().copied().zip(names).enumerate().filter(|(i, (n, _))| *i < 3 || *n > 0).map(|(_, x)| x).collect();
            if r.is_empty() {
                ui.label("Everything in it is here already, or can't be used.");
                ui.add_space(8.0);
            } else {
                ui.label("New:");
                counts(ui, &shown);
            }
            let h = (ui.ctx().content_rect().height() - 380.0).clamp(140.0, 440.0);
            egui::ScrollArea::vertical().max_height(h).auto_shrink([false, true]).show(ui, |ui| {
                if !r.grown.is_empty() {
                    section(ui, "Systems you have that get more");
                    for (name, n) in &r.grown {
                        note(ui, &format!("{name}: {}", crate::notice::many(*n, "site or control channel").replace("site or control channels", "sites and control channels")));
                    }
                    ui.add_space(8.0);
                }
                if !r.duplicates.is_empty() {
                    section(ui, "Channels you have already");
                    ui.label(RichText::new("They are left out. Check one to add it all the same.").size(13.0).color(muted));
                    for d in &r.duplicates {
                        let mut on = self.include.contains(&d.number);
                        // one without a name goes by its number: a checkbox without a text says nothing
                        let name = if d.name.trim().is_empty() { format!("Channel {}", d.number) } else { d.name.clone() };
                        let here = if d.here.trim().is_empty() { "one without a name" } else { &d.here };
                        let text = if d.name == d.here { name } else { format!("{name}  (yours: {here})") };
                        if ui.checkbox(&mut on, text).changed() {
                            again = true;
                            if on {
                                self.include.insert(d.number);
                            } else {
                                self.include.remove(&d.number);
                            }
                        }
                    }
                    ui.add_space(8.0);
                }
                if !r.renamed.is_empty() {
                    section(ui, "Names you have already");
                    for (table, from, to) in &r.renamed {
                        let what = match table {
                            Table::Channels => "channel",
                            Table::Zones => "zone",
                            Table::Contacts => "contact",
                            Table::RxLists => "RX group list",
                            Table::Dtmf => "DTMF contact",
                            _ => "system",
                        };
                        note(ui, &format!("The {what} {from} becomes {to}."));
                    }
                    ui.add_space(8.0);
                }
                if !r.notes.is_empty() {
                    section(ui, "Changed or left out");
                    for (n, k) in &r.notes {
                        note(ui, &n.text(*k));
                    }
                }
            });
            ui.add_space(6.0);
            ui.label(RichText::new("Your name, IDs, settings and keys stay as they are. Undo takes all of it back.\nCheck the new channels before you transmit on them.").size(13.0).color(muted));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!r.is_empty(), theme::primary(ui, "Merge", 15.0)).clicked() {
                    let what: Vec<String> = shown.iter().filter(|(n, _)| *n > 0).map(|(n, w)| {
                        let one = match *w {
                            "RX group lists" => "RX group list",
                            "DTMF contacts" => "DTMF contact",
                            "Channels" => "channel",
                            "Zones" => "zone",
                            "Contacts" => "contact",
                            _ => "system",
                        };
                        crate::notice::many(*n, one)
                    }).collect();
                    let said = if what.is_empty() { "sites and control channels".to_string() } else { what.join(", ") };
                    done = Some(Done::Merge(Box::new(self.result.0.clone()), format!("Merged {}: {said} added.", self.file)));
                }
                if ui.button("Cancel").clicked() {
                    done = Some(Done::Cancel);
                }
            });
        });
        if again {
            self.plan(mine);
        }
        if done.is_none() && m.should_close() {
            done = Some(Done::Cancel);
        }
        done
    }
}
