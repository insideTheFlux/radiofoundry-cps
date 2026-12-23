// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

use crate::bulkui::{self, TableState};
use crate::widgets::name_edit;
use eframe::egui::{self, Ui};
use rfcps_core::records::{Zone, MAX_ZONES};
use rfcps_core::Codeplug;
use std::collections::HashMap;

pub fn show(ui: &mut Ui, cp: &mut Codeplug, selected: &mut usize, st: &mut TableState) {
    st.by_position(cp.zones.len());
    if *selected >= cp.zones.len() {
        *selected = cp.zones.len().saturating_sub(1);
    }
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(200.0);
            if ui
                .add_enabled(cp.zones.len() < MAX_ZONES, egui::Button::new("Add zone"))
                .clicked()
            {
                cp.zones.push(Zone {
                    slot: cp.zones.len(),
                    name: format!("Zone {}", cp.zones.len() + 1),
                    channels: Vec::new(),
                });
                *selected = cp.zones.len() - 1;
                st.clear_filter();
            }
            // Zones have no field to set on all of them: Duplicate only
            let sel = (!cp.zones.is_empty()).then_some(*selected as u16);
            if let Some(n) = bulkui::toolbar(ui, cp, rfcps_core::bulk::Table::Zones, st, sel) {
                *selected = usize::from(n);
            }
            ui.label(format!("{} of {} zones", cp.zones.len(), MAX_ZONES));
            bulkui::filter_box(ui, st);
            ui.separator();
            // by its name and its channels' names, as in the web editor: which zones hold this channel?
            let names: HashMap<u16, &str> = cp.channels.iter().map(|c| (c.number, c.name.as_str())).collect();
            let view = st.shown(cp.zones.len(), |i| {
                let members = cp.zones[i].channels.iter().filter_map(|n| names.get(n).map(|s| (*s).to_string()));
                std::iter::once(cp.zones[i].name.clone()).chain(members).collect()
            }, |_, _| None);
            bulkui::no_match(ui, view.len(), cp.zones.len());
            egui::ScrollArea::vertical()
                .id_salt("zone_list")
                .show(ui, |ui| {
                    for (i, z) in view.iter().map(|&i| (i, &cp.zones[i])) {
                        ui.horizontal(|ui| {
                            bulkui::row_check(ui, st, i as u16, "zone");
                            ui.selectable_value(
                                selected,
                                i,
                                format!("{}  ({})", z.name, z.channels.len()),
                            );
                        });
                    }
                });
        });
        ui.separator();
        ui.vertical(|ui| {
            let Some(zone) = cp.zones.get(*selected).cloned() else {
                ui.label("No zones.");
                return;
            };
            let names: Vec<(u16, String)> = cp
                .channels
                .iter()
                .map(|c| (c.number, c.name.clone()))
                .collect();
            let i = *selected;
            ui.horizontal(|ui| {
                let l = ui.label("Name");
                name_edit(ui, &mut cp.zones[i].name, 16, 160.0).labelled_by(l.id);
                if ui.button("Move up").clicked() && i > 0 {
                    cp.zones.swap(i, i - 1);
                    *selected = i - 1;
                    st.moved();
                }
                if ui.button("Move down").clicked() && i + 1 < cp.zones.len() {
                    cp.zones.swap(i, i + 1);
                    *selected = i + 1;
                    st.moved();
                }
                if ui.button("Delete zone").clicked() {
                    cp.zones.remove(i);
                }
            });
            ui.separator();
            if i < cp.zones.len() {
                let full = zone.channels.len() >= 80;
                let in_zone = &zone.channels;
                ui.horizontal(|ui| {
                    let add = egui::ComboBox::from_id_salt("add_member")
                        .selected_text("Add a channel…")
                        .width(220.0)
                        .show_ui(ui, |ui| {
                            for (n, name) in names.iter().filter(|(n, _)| !in_zone.contains(n)) {
                                if ui
                                    .add_enabled(!full, egui::Button::new(format!("{n}  {name}")))
                                    .clicked()
                                {
                                    cp.zones[i].channels.push(*n);
                                }
                            }
                        });
                    add.response.accessible_name("Add a channel to the zone");
                    ui.label(format!("{} of 80 channels", zone.channels.len()));
                });
                ui.add_space(4.0);
                let mut act: Option<(usize, i32)> = None;
                egui::ScrollArea::vertical()
                    .id_salt("zone_members")
                    .show(ui, |ui| {
                        for (k, n) in zone.channels.iter().enumerate() {
                            ui.horizontal(|ui| {
                                let name = names
                                    .iter()
                                    .find(|(m, _)| m == n)
                                    .map_or("(missing channel)", |(_, s)| s.as_str());
                                ui.label(format!("{:>2}.  {:>4}  {}", k + 1, n, name));
                                if ui.small_button("Up").clicked() {
                                    act = Some((k, -1));
                                }
                                if ui.small_button("Down").clicked() {
                                    act = Some((k, 1));
                                }
                                if ui.small_button("Remove").clicked() {
                                    act = Some((k, 0));
                                }
                            });
                        }
                    });
                if let Some((k, d)) = act {
                    let list = &mut cp.zones[i].channels;
                    match d {
                        0 => {
                            list.remove(k);
                        }
                        -1 if k > 0 => list.swap(k, k - 1),
                        1 if k + 1 < list.len() => list.swap(k, k + 1),
                        _ => {}
                    }
                }
            }
        });
    });
}
