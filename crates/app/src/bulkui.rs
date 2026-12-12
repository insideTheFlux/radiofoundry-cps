// SPDX-License-Identifier: MIT
// Copyright (c) 2026 The RadioFoundry Authors
// Copyright (c) 2026 insideTheFlux

//! Check boxes, Duplicate and Bulk Edit for every table (the web editor's table actions; the work is in
//! `rfcps_core::bulk`). The check boxes pick the records the two buttons act on; with none checked, Duplicate acts on
//! the selected record. Bulk Edit needs checked records, as on the web.

use crate::widgets::offered_kinds;
use eframe::egui::{self, Ui};
use rfcps_core::bulk::{self, Kind, Table};
use rfcps_core::Codeplug;
use std::collections::{BTreeSet, HashMap};

/// What a table remembers between frames: the checked records and the Bulk Edit form when it is open.
#[derive(Default)]
pub struct TableState {
    pub checked: BTreeSet<u16>,
    form: Option<Form>,
    /// The table's length when last drawn, for tables whose records are named by position.
    len: usize,
}

#[derive(Default)]
struct Form {
    field: usize,
    text: String,
    choice: usize,
    on: bool,
    error: Option<String>,
}

#[derive(Default)]
pub struct Tables(HashMap<Table, TableState>);

impl Tables {
    pub fn of(&mut self, t: Table) -> &mut TableState {
        self.0.entry(t).or_default()
    }
}

impl TableState {
    /// Drops the checks of records that are gone.
    pub fn prune(&mut self, exists: impl Fn(u16) -> bool) {
        self.checked.retain(|id| exists(*id));
    }

    /// For a table whose records are named by position (zones): the checks no longer name the same records once the
    /// length changes, so they are dropped.
    pub fn by_position(&mut self, len: usize) {
        if self.len != len {
            self.checked.clear();
            self.len = len;
        }
    }

    fn targets(&self, selected: Option<u16>) -> Vec<u16> {
        if self.checked.is_empty() {
            selected.into_iter().collect()
        } else {
            self.checked.iter().copied().collect()
        }
    }
}

/// The check box of one row.
pub fn row_check(ui: &mut Ui, st: &mut TableState, id: u16, what: &str) {
    let mut on = st.checked.contains(&id);
    let r = ui.checkbox(&mut on, "").on_hover_text("Pick for Duplicate and Bulk Edit").accessible_name(format!("Pick {what} {id}"));
    if r.changed() {
        if on {
            st.checked.insert(id);
        } else {
            st.checked.remove(&id);
        }
    }
}

/// The check box of the heading: all rows or none.
pub fn all_check(ui: &mut Ui, st: &mut TableState, ids: &[u16]) {
    let mut all = !ids.is_empty() && ids.iter().all(|id| st.checked.contains(id));
    if ui.checkbox(&mut all, "").on_hover_text("Pick all").accessible_name("Pick all").changed() {
        if all {
            st.checked.extend(ids.iter().copied());
        } else {
            st.checked.clear();
        }
    }
}

/// The Duplicate and Bulk Edit buttons, and the Bulk Edit form when it is open. Returns the first new record's id
/// after a Duplicate, for the caller to select.
pub fn toolbar(ui: &mut Ui, cp: &mut Codeplug, table: Table, st: &mut TableState, selected: Option<u16>) -> Option<u16> {
    let mut made = None;
    let targets = st.targets(selected);
    let full = table.len(cp) >= table.max();
    if ui.add_enabled(!full && !targets.is_empty(), egui::Button::new("Duplicate")).clicked() {
        made = bulk::duplicate(cp, table, &targets).first().copied();
    }
    if !table.fields().is_empty() {
        let label = if st.checked.is_empty() { "Bulk Edit".to_string() } else { format!("Bulk Edit ({})", st.checked.len()) };
        if ui.add_enabled(!st.checked.is_empty(), egui::Button::new(label)).clicked() {
            st.form = Some(Form { on: true, ..Form::default() });
        }
    }
    form(ui, cp, table, st);
    made
}

fn form(ui: &mut Ui, cp: &mut Codeplug, table: Table, st: &mut TableState) {
    let Some(f) = st.form.as_mut() else { return };
    let fields = table.fields();
    let offered = offered_kinds(ui);
    let choices = bulk::choices(cp, table, fields[f.field].key, &offered);
    let (mut apply, mut cancel) = (false, false);
    let m = egui::Modal::new(egui::Id::unique("bulk_edit")).show(ui.ctx(), |ui| {
        ui.set_width(340.0);
        ui.heading(format!("Bulk Edit ({})", st.checked.len()));
        ui.add_space(6.0);
        egui::Grid::new("bulk_grid").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
            ui.label("Field");
            let field_box = egui::ComboBox::from_id_salt("bulk_field")
                .selected_text(fields[f.field].label)
                .show_ui(ui, |ui| {
                    for (i, fl) in fields.iter().enumerate() {
                        if ui.selectable_label(f.field == i, fl.label).clicked() && f.field != i {
                            f.field = i;
                            f.choice = 0;
                            f.text.clear();
                            f.error = None;
                        }
                    }
                });
            field_box.response.accessible_name("Bulk edit field");
            ui.end_row();
            ui.label("Value");
            match fields[f.field].kind {
                Kind::Text => {
                    ui.add(egui::TextEdit::singleline(&mut f.text).desired_width(200.0)).accessible_name("Bulk edit value");
                }
                Kind::Bool => {
                    ui.checkbox(&mut f.on, "").accessible_name("Bulk edit value");
                }
                Kind::Choice => {
                    let shown = choices.get(f.choice).map_or("", |c| c.1.as_str());
                    let b = egui::ComboBox::from_id_salt("bulk_choice").selected_text(shown).show_ui(ui, |ui| {
                        for (i, (_, label)) in choices.iter().enumerate() {
                            ui.selectable_value(&mut f.choice, i, label);
                        }
                    });
                    b.response.accessible_name("Bulk edit value");
                }
            }
            ui.end_row();
        });
        if let Some(e) = &f.error {
            ui.add_space(4.0);
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            apply = ui.button("Apply").clicked();
            cancel = ui.button("Cancel").clicked();
        });
    });
    if m.should_close() {
        cancel = true;
    }
    if apply {
        let value = match fields[f.field].kind {
            Kind::Text => f.text.clone(),
            Kind::Bool => if f.on { "1" } else { "0" }.to_string(),
            Kind::Choice => choices.get(f.choice).map(|c| c.0.clone()).unwrap_or_default(),
        };
        let ids: Vec<u16> = st.checked.iter().copied().collect();
        match bulk::apply(cp, table, &ids, fields[f.field].key, &value, &offered) {
            Ok(()) => st.form = None,
            Err(e) => f.error = Some(e),
        }
    } else if cancel {
        st.form = None;
    }
}
