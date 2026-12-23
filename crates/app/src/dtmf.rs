// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! The DTMF tab: a table of DTMF contacts (a name and a code of up to 16 digits).

use crate::bulkui::{self, TableState};
use crate::theme;
use crate::widgets::{checked_text, name_edit};
use eframe::egui::{self, Ui};
use egui_extras::{Column, TableBuilder};
use rfcps_core::records::{valid_dtmf, DtmfContact, MAX_DTMF};
use rfcps_core::Codeplug;

pub fn show(ui: &mut Ui, cp: &mut Codeplug, selected: &mut Option<u8>, st: &mut TableState) {
    st.prune(|n| cp.dtmf_contacts.iter().any(|d| u16::from(d.number) == n));
    ui.horizontal(|ui| {
        if ui
            .add_enabled(cp.dtmf_contacts.len() < MAX_DTMF, egui::Button::new("Add DTMF contact"))
            .clicked()
        {
            if let Some(number) = (1..=MAX_DTMF as u8).find(|n| !cp.dtmf_contacts.iter().any(|d| d.number == *n)) {
                cp.dtmf_contacts.push(DtmfContact { number, name: format!("DTMF {number}"), code: "1".into() });
                *selected = Some(number);
                st.clear_filter();
            }
        }
        if ui.add_enabled(selected.is_some(), egui::Button::new("Delete DTMF contact")).clicked() {
            if let Some(n) = selected.take() {
                cp.dtmf_contacts.retain(|d| d.number != n);
            }
        }
        if let Some(n) = bulkui::toolbar(ui, cp, rfcps_core::bulk::Table::Dtmf, st, selected.map(u16::from)) {
            *selected = Some(n as u8);
        }
        bulkui::filter_box(ui, st);
        ui.label(
            egui::RichText::new(format!("{} of {} DTMF contacts", cp.dtmf_contacts.len(), MAX_DTMF))
                .color(theme::palette(ui).muted),
        );
    });
    ui.add_space(4.0);
    let at = selected.and_then(|n| cp.dtmf_contacts.iter().position(|d| d.number == n));
    let view = st.shown(
        cp.dtmf_contacts.len(),
        |i| {
            let d = &cp.dtmf_contacts[i];
            vec![d.number.to_string(), d.name.clone(), d.code.clone()]
        },
        |_, _| None,
    );
    // Delete and Duplicate must not act on a row that isn't seen
    if at.is_some_and(|i| !view.contains(&i)) {
        *selected = None;
    }
    bulkui::no_match(ui, view.len(), cp.dtmf_contacts.len());
    let height = ui.available_height();
    bulkui::rows_touch(ui);
    TableBuilder::new(ui)
        .striped(true)
        .resizable(false)
        .sense(egui::Sense::click())
        .max_scroll_height(height)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::exact(28.0))
        .column(Column::exact(46.0))
        .column(Column::exact(190.0))
        .column(Column::exact(240.0))
        .header(bulkui::HEADING_H, |mut h| {
            h.col(|ui| {
                let all: Vec<u16> = view.iter().map(|&i| u16::from(cp.dtmf_contacts[i].number)).collect();
                bulkui::all_check(ui, st, &all);
            });
            for (col, t) in ["#", "Name", "Code (0-9, A-D, *, #)"].into_iter().enumerate() {
                h.col(|ui| bulkui::heading(ui, st, col, t));
            }
        })
        .body(|body| {
            body.rows(bulkui::ROW_H, view.len(), |mut row| {
                let i = view[row.index()];
                let n = cp.dtmf_contacts[i].number;
                row.set_selected(*selected == Some(n));
                let d = &mut cp.dtmf_contacts[i];
                let mut hit = false;
                row.col(|ui| bulkui::row_check(ui, st, u16::from(n), "DTMF contact"));
                row.col(|ui| {
                    ui.label(n.to_string());
                });
                row.col(|ui| {
                    hit |= name_edit(ui, &mut d.name, 16, 176.0)
                        .accessible_name(format!("Name, DTMF contact {n}"))
                        .gained_focus();
                });
                row.col(|ui| {
                    let id = ui.scope_id().with(("dtmf_code", n));
                    let (r, v) = checked_text(ui, id, d.code.clone(), 220.0, |s| {
                        let t = s.trim().to_uppercase();
                        valid_dtmf(&t).then_some(t)
                    });
                    let r = r.accessible_name(format!("Code, DTMF contact {n}"));
                    hit |= r.gained_focus();
                    if let Some(v) = v {
                        d.code = v;
                    }
                });
                if hit || row.response().clicked() {
                    *selected = Some(n);
                }
            });
        });
}
