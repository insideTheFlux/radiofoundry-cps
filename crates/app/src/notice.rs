// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! The look of the program's dialogs, and the one that says what became of a file: what it was, how much came in, what was
//! changed on the way, and what to do.

use crate::theme;
use eframe::egui::{self, text::LayoutJob, FontId, RichText, TextFormat, Ui};

/// What an opened file, an import or an export has to tell.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// The file, on a line of its own under the title.
    pub file: String,
    /// What came in: how many, of what.
    pub counts: Vec<(usize, &'static str)>,
    /// What was changed or left out. What follows a line break is more about it.
    pub notes: Vec<String>,
    /// What else to know or to do; all there is in a message without the above.
    pub lines: Vec<String>,
}

impl From<Vec<String>> for Told {
    fn from(lines: Vec<String>) -> Self {
        Self { lines, ..Self::default() }
    }
}

impl From<String> for Told {
    fn from(line: String) -> Self {
        vec![line].into()
    }
}

impl Told {
    /// In one line, for the problem report.
    pub fn short(&self) -> String {
        if self.file.is_empty() {
            return self.lines.first().cloned().unwrap_or_default();
        }
        let counts: Vec<String> = self.counts.iter().map(|(n, what)| format!("{n} {}", what.to_lowercase())).collect();
        format!("{}{}{}", self.file, if counts.is_empty() { "" } else { ": " }, counts.join(", "))
    }
}

/// A dialog, with room at its edges.
pub fn window(ctx: &egui::Context, id: &str) -> egui::Modal {
    egui::Modal::new(egui::Id::unique(id)).frame(egui::Frame::popup(&ctx.global_style()).inner_margin(16.0))
}

/// "1 channel", "12 channels", "12 entries".
pub fn many(n: usize, one: &str) -> String {
    match one.strip_suffix("ry") {
        _ if n == 1 => format!("1 {one}"),
        Some(stem) => format!("{n} {stem}ries"),
        None => format!("{n} {one}s"),
    }
}

/// The title of a part, with a line under it.
pub fn section(ui: &mut Ui, title: &str) {
    ui.label(RichText::new(title).strong().size(16.0).color(theme::palette(ui).accent));
    ui.separator();
}

/// More about what stands above it, in small print.
pub fn small(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).small().color(theme::palette(ui).muted));
}

/// A line of a table: what it is about, the value, and small print under it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fact {
    pub what: &'static str,
    pub value: String,
    pub more: String,
}

pub fn facts(ui: &mut Ui, facts: &[Fact]) {
    let muted = theme::palette(ui).muted;
    let widest = facts.iter().map(|f| crate::widgets::text_width(ui, f.what)).fold(0.0, f32::max);
    for f in facts {
        ui.horizontal_top(|ui| {
            let left = ui.label(RichText::new(f.what).color(muted)).rect.width();
            ui.add_space(widest - left + 12.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(&f.value);
                if !f.more.is_empty() {
                    small(ui, &f.more);
                }
            });
        });
    }
}

/// Shows it; true once it is to be closed.
pub fn show(ctx: &egui::Context, title: &str, told: &Told) -> bool {
    let mut close = false;
    let m = window(ctx, "notice").show(ctx, |ui| {
        ui.set_width(if told.counts.is_empty() { 560.0 } else { 480.0 });
        ui.heading(title);
        if !told.file.is_empty() {
            ui.label(RichText::new(&told.file).color(theme::palette(ui).muted));
        }
        ui.add_space(8.0);
        if !told.counts.is_empty() {
            counts(ui, &told.counts);
        }
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            if !told.notes.is_empty() {
                section(ui, "Changed or left out");
                for n in &told.notes {
                    note(ui, n);
                }
                ui.add_space(8.0);
            }
            for l in &told.lines {
                ui.label(l);
            }
        });
        ui.add_space(12.0);
        close = ui.add(theme::primary(ui, "OK", 15.0)).clicked();
    });
    close || m.should_close()
}

/// The numbers side by side, each over what it counts, in the places of four.
pub fn counts(ui: &mut Ui, counts: &[(usize, &str)]) {
    let p = theme::palette(ui);
    ui.columns(counts.len().max(4), |columns| {
        for (ui, (n, what)) in columns.iter_mut().zip(counts) {
            let format = |size, color| TextFormat { font_id: FontId::proportional(size), color, ..Default::default() };
            // one label, so a screen reader says "12 Channels"
            let mut job = LayoutJob::default();
            job.append(&format!("{n}\n"), 0.0, format(24.0, if *n == 0 { p.muted } else { p.text }));
            job.append(what, 0.0, format(12.5, p.muted));
            ui.label(job);
        }
    });
    ui.add_space(8.0);
}

/// One of a list of notes. What follows a line break is small print.
pub fn note(ui: &mut Ui, text: &str) {
    let (first, more) = text.split_once('\n').unwrap_or((text, ""));
    ui.horizontal_top(|ui| {
        ui.label("•");
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(first);
            if !more.is_empty() {
                small(ui, more);
            }
        });
    });
}
