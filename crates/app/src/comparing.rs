// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! The window that says what differs between the open codeplug and one in a file. It only shows: nothing is changed.

use crate::notice::{counts, section, window};
use crate::theme;
use eframe::egui::{self, RichText, Ui};
use rfcps_core::compare::{compare, Row, What};
use rfcps_core::problems::Table;
use rfcps_core::Codeplug;

/// The name of a table, as its tab has it.
fn title(t: Table) -> &'static str {
    match t {
        Table::General => "General",
        Table::Channels => "Channels",
        Table::Zones => "Zones",
        Table::Contacts => "Contacts",
        Table::RxLists => "RX group lists",
        Table::Dtmf => "DTMF contacts",
        Table::Aprs => "APRS configurations",
        Table::Systems => "Systems",
    }
}

pub struct Compared {
    file: String,
    rows: Vec<Row>,
    copied: bool,
}

impl Compared {
    pub fn new(here: &Codeplug, there: &Codeplug, file: String) -> Self {
        Self { file, rows: compare(here, there), copied: false }
    }

    fn how_many(&self, f: impl Fn(&What) -> bool) -> usize {
        self.rows.iter().filter(|r| f(&r.what)).count()
    }

    /// All of it as text, to copy.
    fn text(&self) -> String {
        let mut out = format!("Compared with {}\n", self.file);
        let mut last = None;
        for r in &self.rows {
            if last != Some(r.table) {
                last = Some(r.table);
                out += &format!("\n{}\n", title(r.table));
            }
            match &r.what {
                What::OnlyHere => out += &format!("  {}: only here\n", r.name),
                What::OnlyThere => out += &format!("  {}: only in the file\n", r.name),
                What::Differs(d) => {
                    out += &format!("  {}\n", r.name);
                    for d in d {
                        out += &format!("    {}: {} here, {} in the file\n", d.field, d.here, d.there);
                    }
                }
            }
        }
        out
    }

    /// Shows it; true once it is to be closed.
    pub fn show(&mut self, ctx: &egui::Context) -> bool {
        let mut close = false;
        let m = window(ctx, "compared").show(ctx, |ui| {
            ui.set_width(680.0);
            let muted = theme::palette(ui).muted;
            ui.heading("Compared with a file");
            ui.label(RichText::new(&self.file).color(muted));
            ui.add_space(8.0);
            if self.rows.is_empty() {
                ui.label("The two codeplugs hold the same.");
            } else {
                counts(ui, &[
                    (self.how_many(|w| matches!(w, What::Differs(_))), "Different"),
                    (self.how_many(|w| *w == What::OnlyHere), "Only here"),
                    (self.how_many(|w| *w == What::OnlyThere), "Only in the file"),
                ]);
                let h = (ui.ctx().content_rect().height() - 320.0).clamp(160.0, 520.0);
                egui::ScrollArea::vertical().max_height(h).auto_shrink([false, true]).show(ui, |ui| self.list(ui));
            }
            ui.add_space(6.0);
            ui.label(RichText::new("Nothing was changed. Another order or numbering doesn't count as a difference.").size(13.0).color(muted));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                close = ui.add(theme::primary(ui, "OK", 15.0)).clicked();
                if !self.rows.is_empty() && ui.button(if self.copied { "Copied" } else { "Copy as text" }).clicked() {
                    ui.ctx().copy_text(self.text());
                    self.copied = true;
                }
            });
        });
        close || m.should_close()
    }

    fn list(&self, ui: &mut Ui) {
        let muted = theme::palette(ui).muted;
        let mut last = None;
        for (i, r) in self.rows.iter().enumerate() {
            if last != Some(r.table) {
                last = Some(r.table);
                section(ui, title(r.table));
            }
            let only = match &r.what {
                What::OnlyHere => "only here",
                What::OnlyThere => "only in the file",
                What::Differs(_) => "",
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(&r.name).strong());
                if !only.is_empty() {
                    ui.label(RichText::new(only).color(muted));
                }
            });
            if let What::Differs(diffs) = &r.what {
                egui::Grid::new(("compared", i)).num_columns(3).spacing([14.0, 3.0]).min_col_width(150.0).max_col_width(215.0).show(ui, |ui| {
                    for d in diffs {
                        ui.label(RichText::new(format!("   {}", d.field)).color(muted));
                        ui.add(egui::Label::new(&d.here).wrap());
                        ui.add(egui::Label::new(RichText::new(format!("in the file: {}", d.there)).color(muted)).wrap());
                        ui.end_row();
                    }
                });
            }
            ui.add_space(4.0);
        }
    }
}
