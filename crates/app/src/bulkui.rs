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

/// The height of a table's row: its boxes (30) whole, with the same room above and below them.
pub const ROW_H: f32 = 36.0;
/// The height of a table's heading row.
pub const HEADING_H: f32 = 30.0;

/// Puts a table's rows edge to edge, so the room around a box is all in its row, on the first and the last one too.
pub fn rows_touch(ui: &mut Ui) {
    ui.spacing_mut().item_spacing.y = 0.0;
}

/// What a table remembers between frames: the checked records and the Bulk Edit form when it is open.
#[derive(Default)]
pub struct TableState {
    pub checked: BTreeSet<u16>,
    form: Option<Form>,
    /// The table's length when last drawn, for tables whose records are named by position.
    len: usize,
    /// The filter box's text; empty shows every row.
    filter: String,
    /// The column the rows are sorted by, and whether the other way round; none: in their own order.
    sort: Option<(usize, bool)>,
    /// What the rows were last picked and sorted for, and those rows in order.
    seen: (Picked, Vec<usize>),
}

/// The filter, the table's length and the sorting.
type Picked = (String, usize, Option<(usize, bool)>);

/// What a cell sorts by: a blank one first, then numbers, then text in either case.
#[derive(PartialEq, PartialOrd)]
enum Key {
    Blank,
    Number(f64),
    Text(String),
}

impl Key {
    fn of(cell: &str) -> Key {
        let number = || cell.parse::<f64>().ok().filter(|_| cell.bytes().all(|b| b.is_ascii_digit() || b == b'.'));
        match cell {
            "" => Key::Blank,
            _ => number().map_or_else(|| Key::Text(cell.to_lowercase()), Key::Number),
        }
    }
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
pub struct Tables {
    tables: HashMap<Table, TableState>,
    /// The codeplug the state is about (`App::doc_serial`).
    doc: u64,
}

impl Tables {
    /// The table's state. Another codeplug starts afresh: its records are not those checked or filtered before.
    pub fn of(&mut self, t: Table, doc: u64) -> &mut TableState {
        if self.doc != doc {
            self.tables.clear();
            self.doc = doc;
        }
        self.tables.entry(t).or_default()
    }

    /// Shows every row again, for a jump to a record the filter may hide.
    pub fn clear_filters(&mut self) {
        self.tables.values_mut().for_each(TableState::clear_filter);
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

    pub fn clear_filter(&mut self) {
        self.filter.clear();
    }

    /// The positions of the rows to draw, in order: those with the filter's text in one of their cells, in either case,
    /// sorted by the column picked, as in the web editor. `cells` gives the text a row shows, column by column (more may
    /// follow, for the filter only); `rank` a column's number to sort by where its text does not say it. The rows stay as
    /// they are until the filter, the sorting or the table's length changes: an edit is taken as it is typed, and no row
    /// may go or move under the box that is typed in.
    pub fn shown(&mut self, len: usize, cells: impl Fn(usize) -> Vec<String>, rank: impl Fn(usize, usize) -> Option<f64>) -> Vec<usize> {
        let f = self.filter.trim().to_lowercase();
        if f.is_empty() && self.sort.is_none() {
            self.seen = Default::default();
            return (0..len).collect();
        }
        let matches = |i: usize| f.is_empty() || cells(i).iter().any(|c| c.to_lowercase().contains(&f));
        let now = (f.clone(), len, self.sort);
        if self.seen.0 != now {
            let mut rows: Vec<usize> = (0..len).filter(|&i| matches(i)).collect();
            if let Some((col, down)) = self.sort {
                let key = |i: usize| match rank(i, col) {
                    Some(n) => Key::Number(n),
                    None => Key::of(cells(i).get(col).map_or("", String::as_str)),
                };
                let mut keyed: Vec<(Key, usize)> = rows.iter().map(|&i| (key(i), i)).collect();
                keyed.sort_by(|a, b| {
                    let o = a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal);
                    if down { o.reverse() } else { o }
                });
                rows = keyed.into_iter().map(|(_, i)| i).collect();
            }
            self.seen = (now, rows);
        } else {
            // a row an edit made match joins the others
            let rows = &mut self.seen.1;
            let more: Vec<usize> = (0..len).filter(|i| !rows.contains(i) && matches(*i)).collect();
            if !more.is_empty() {
                rows.extend(more);
                if self.sort.is_none() {
                    rows.sort_unstable();
                }
            }
        }
        self.seen.1.clone()
    }

    /// For records that changed places: they are shown in their own order again, as in the web editor, and the filter
    /// runs anew.
    pub fn moved(&mut self) {
        self.sort = None;
        self.seen = Default::default();
    }

    fn targets(&self, selected: Option<u16>) -> Vec<u16> {
        if self.checked.is_empty() {
            selected.into_iter().collect()
        } else {
            self.checked.iter().copied().collect()
        }
    }
}

/// A column's heading, with arrows that say it can be clicked: a click sorts the rows by it, a second one the other way round, a third puts them back in their
/// own order.
pub fn heading(ui: &mut Ui, st: &mut TableState, col: usize, title: &str) {
    let sorted = st.sort.filter(|s| s.0 == col).map(|s| s.1);
    let state = match sorted {
        None => "",
        Some(false) => ", ascending",
        Some(true) => ", descending",
    };
    let p = crate::theme::palette(ui);
    let text = egui::WidgetText::from(egui::RichText::new(title).strong()).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Body,
    );
    // the title, a gap and the arrows, which take the same room in every state so the title never moves
    const ARROW: egui::Vec2 = egui::vec2(7.0, 4.0);
    let size = egui::vec2(text.size().x + 5.0 + ARROW.x, text.size().y.max(2.0 * ARROW.y + 2.0));
    let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Sort by {title}{state}")));
    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Click to sort");
    let bright = ui.visuals().strong_text_color();
    let lit = r.hovered() || r.has_focus();
    let at = egui::pos2(rect.left(), rect.center().y - text.size().y / 2.0);
    ui.painter().galley_with_override_text_color(at, text, if lit { p.accent } else { bright });
    // drawn: the program's font has no such arrows. Both, faint, on a column that isn't sorted; the one it is sorted by
    let arrow = |y: f32, down: bool, color: egui::Color32| {
        let (left, right) = (rect.right() - ARROW.x, rect.right());
        let (base, tip) = if down { (y, y + ARROW.y) } else { (y + ARROW.y, y) };
        let points = vec![egui::pos2(left, base), egui::pos2(right, base), egui::pos2((left + right) / 2.0, tip)];
        ui.painter().add(egui::Shape::convex_polygon(points, color, egui::Stroke::NONE));
    };
    let y = rect.center().y;
    match sorted {
        Some(down) => arrow(y - ARROW.y / 2.0, down, if lit { p.accent } else { bright }),
        None => {
            let color = if lit { p.accent } else { p.muted.gamma_multiply(0.6) };
            arrow(y - ARROW.y - 1.0, false, color);
            arrow(y + 1.0, true, color);
        }
    }
    if r.clicked() {
        st.sort = match sorted {
            None => Some((col, false)),
            Some(false) => Some((col, true)),
            Some(true) => None,
        };
    }
}

fn filter_id() -> egui::Id {
    egui::Id::unique("table_filter")
}

/// The filter box, with a button that empties it.
pub fn filter_box(ui: &mut Ui, st: &mut TableState) {
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut st.filter).id(filter_id()).hint_text("Filter").desired_width(130.0))
            .on_hover_text("Shows the rows with this text")
            .accessible_name("Filter");
        if !st.filter.is_empty() && ui.button("Clear").accessible_name("Clear the filter").clicked() {
            st.clear_filter();
        }
    });
}

/// Under a table whose rows the filter all hides.
pub fn no_match(ui: &mut Ui, shown: usize, len: usize) {
    if shown == 0 && len > 0 {
        ui.label(egui::RichText::new("No rows match the filter.").color(crate::theme::palette(ui).muted));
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

/// The check box of the heading: all of the rows shown or none of them. Rows a filter hides keep their checks.
pub fn all_check(ui: &mut Ui, st: &mut TableState, ids: &[u16]) {
    let mut all = !ids.is_empty() && ids.iter().all(|id| st.checked.contains(id));
    if ui.checkbox(&mut all, "").on_hover_text("Pick all").accessible_name("Pick all").changed() {
        if all {
            st.checked.extend(ids.iter().copied());
        } else {
            st.checked.retain(|id| !ids.contains(id));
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
        st.clear_filter(); // the new records are seen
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
