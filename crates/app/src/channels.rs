// SPDX-License-Identifier: MIT
// Copyright (c) 2026 The RadioFoundry Authors
// Copyright (c) 2026 insideTheFlux

//! The Channels tab: a compact table, and a form for the selected channel with the fields that apply to its mode
//! (the layout of the web editor's channel form).

use crate::bulkui::{self, TableState};
use crate::theme;
use crate::widgets::{checked_text, fallback_combo, freq_edit, name_edit, offered_kinds, tx_freq_edit, tx_refusal};
use eframe::egui::{self, RichText, Ui};
use egui_extras::{Column, TableBuilder};
use rfcps_core::bulk::label;
use rfcps_core::fields::parse_tone;
use rfcps_core::freqs::{listen_band, set_rx, set_tx, ListenBand};
use rfcps_core::modes::{self, Fallback, Params};
use rfcps_core::systems::System;
use rfcps_core::records::{Channel, Mode, MAX_CHANNELS};
use rfcps_core::model::ZONE_MAX_CHANNELS;
use rfcps_core::Codeplug;
use std::collections::HashMap;

const POWERS: [(u8, &str); 6] = [
    (0, "Default"),
    (1, "Min"),
    (3, "Low"),
    (6, "Mid"),
    (9, "High"),
    (10, "Max"),
];

fn power_name(p: u8) -> String {
    POWERS
        .iter()
        .find(|(v, _)| *v == p)
        .map_or_else(|| p.to_string(), |(_, n)| (*n).to_string())
}

fn new_channel(cp: &Codeplug) -> Option<Channel> {
    let number = (1..=MAX_CHANNELS as u16).find(|n| !cp.channels.iter().any(|c| c.number == *n))?;
    Some(Channel::new(number, 146_520_000, 146_520_000))
}

struct Choices {
    contacts: Vec<(u16, String)>,
    lists: Vec<(u8, String)>,
    aprs: Vec<(u8, String)>,
    /// What the selected channel's fallback may name, when it runs on a trunked system.
    fallbacks: Vec<(Fallback, String)>,
}

pub fn show(ui: &mut Ui, cp: &mut Codeplug, selected: &mut Option<u16>, st: &mut TableState) {
    st.prune(|n| cp.channels.iter().any(|c| c.number == n));
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(
                cp.channels.len() < MAX_CHANNELS,
                egui::Button::new("Add channel"),
            )
            .clicked()
        {
            if let Some(c) = new_channel(cp) {
                *selected = Some(c.number);
                cp.channels.push(c);
                st.clear_filter();
            }
        }
        bulkui::toolbar(ui, cp, rfcps_core::bulk::Table::Channels, st, selected);
        bulkui::filter_box(ui, st);
        ui.add(egui::Label::new(
            egui::RichText::new(format!(
                "{} of {} channels",
                cp.channels.len(),
                MAX_CHANNELS
            ))
            .color(theme::palette(ui).muted),
        ).extend());
    });
    ui.add_space(4.0);
    if let Some(n) = *selected {
        if !cp.channels.iter().any(|c| c.number == n) {
            *selected = None;
        }
    }
    let choices = Choices {
        contacts: cp
            .contacts
            .iter()
            .map(|c| (c.number, label(c.number, &c.name)))
            .collect(),
        lists: cp
            .rx_lists
            .iter()
            .map(|l| (l.number, label(l.number, &l.name)))
            .collect(),
        aprs: cp.aprs.iter().map(|a| (a.number, label(a.number, &a.name))).collect(),
        fallbacks: selected
            .and_then(|n| cp.channel(n)?.tagged.as_ref())
            .filter(|t| matches!(t.kind, modes::KIND_T3 | modes::KIND_P25_TRUNK))
            .map_or_else(Vec::new, |t| cp.fallback_channels(&t.fallback)),
    };
    // The table keeps its natural width in a panel on the left and the form fills the rest, so a wide window leaves
    // its spare room at the far right instead of a hole in the middle.
    const TABLE_W: f32 = 960.0;
    let table_w = TABLE_W.min((ui.available_width() - 400.0).max(300.0));
    egui::Panel::left("channel_table")
        .resizable(false)
        .exact_size(table_w)
        .show(ui, |ui| table(ui, cp, selected, &choices, st));
    egui::CentralPanel::default().show(ui, |ui| {
        egui::ScrollArea::vertical()
            .id_salt("channel_detail")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                detail(ui, cp, selected, &choices);
                zones_group(ui, cp, *selected);
            });
    });
}

/// The text a channel's row shows, column by column and blank where a field does not apply, then the mode's full name.
fn row_text(c: &Channel, contacts: &HashMap<u16, &str>) -> Vec<String> {
    let mhz = |hz: u64| format!("{:.5}", hz as f64 / 1e6);
    let when = |on: bool, text: String| if on { text } else { String::new() };
    let contact = contacts.get(&c.contact).map_or_else(|| format!("#{}", c.contact), |n| (*n).to_string());
    vec![
        c.number.to_string(),
        c.name.clone(),
        mhz(c.rx_hz),
        when(!tx_freq_locked(c), mhz(c.tx_hz)),
        mode_text(c),
        when(!rx_only_shown(c), power_name(c.power)),
        c.rx_tone.clone(),
        when(!rx_only_shown(c), c.tx_tone.clone()),
        when(c.mode == Mode::Dmr && c.contact != 0, contact),
        when(c.kind() != 0, modes::kind_label(c.kind()).to_string()),
    ]
}

fn table(ui: &mut Ui, cp: &mut Codeplug, selected: &mut Option<u16>, choices: &Choices, st: &mut TableState) {
    let contacts: HashMap<u16, &str> = choices.contacts.iter().map(|(n, name)| (*n, name.as_str())).collect();
    let view = st.shown(
        cp.channels.len(),
        |i| row_text(&cp.channels[i], &contacts),
        // the power by its level, not by its name
        |i, col| (col == 5 && !rx_only_shown(&cp.channels[i])).then(|| f64::from(cp.channels[i].power)),
    );
    bulkui::no_match(ui, view.len(), cp.channels.len());
    // the rows' height: without the heading, and with room under the last row, which the sideways scroll bar would else
    // run along
    let height = ui.available_height() - bulkui::HEADING_H - 14.0;
    egui::ScrollArea::horizontal()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            bulkui::rows_touch(ui);
            TableBuilder::new(ui)
                .striped(true)
                .resizable(false)
                .sense(egui::Sense::click())
                .max_scroll_height(height)
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .column(Column::exact(28.0))
                .column(Column::exact(40.0))
                .column(Column::exact(180.0))
                .column(Column::exact(100.0))
                .column(Column::exact(100.0))
                .column(Column::exact(78.0))
                .column(Column::exact(88.0))
                .column(Column::exact(80.0))
                .column(Column::exact(80.0))
                .column(Column::exact(130.0))
                .header(bulkui::HEADING_H, |mut h| {
                    h.col(|ui| {
                        let all: Vec<u16> = view.iter().map(|&i| cp.channels[i].number).collect();
                        bulkui::all_check(ui, st, &all);
                    });
                    for (col, t) in [
                        "#",
                        "Name",
                        "RX MHz",
                        "TX MHz",
                        "Mode",
                        "Power",
                        "RX Tone",
                        "TX Tone",
                        "TX Contact",
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        h.col(|ui| bulkui::heading(ui, st, col, t));
                    }
                })
                .body(|body| {
                    body.rows(bulkui::ROW_H, view.len(), |mut row| {
                        let i = view[row.index()];
                        let number = cp.channels[i].number;
                        row.set_selected(*selected == Some(number));
                        let c = &mut cp.channels[i];
                        let mut hit = false;
                        row.col(|ui| bulkui::row_check(ui, st, number, "channel"));
                        row.col(|ui| {
                            ui.label(number.to_string());
                        });
                        row.col(|ui| {
                            let r = name_edit(ui, &mut c.name, 16, 166.0)
                                .accessible_name(format!("Name, channel {number}"));
                            hit |= r.gained_focus();
                        });
                        row.col(|ui| {
                            let id = ui.scope_id().with(("rx_hz", number));
                            let r = rx_edit(ui, id, c).accessible_name(format!("RX MHz, channel {number}"));
                            hit |= r.gained_focus();
                        });
                        row.col(|ui| {
                            if tx_freq_locked(c) {
                                blank_cell(ui, 86.0, format!("TX MHz, channel {number}"));
                                return;
                            }
                            let (r, v) = tx_freq_edit(
                                ui,
                                ui.scope_id().with(("tx_hz", number)),
                                c.tx_hz,
                                c.rx_hz,
                                listen_band(c.rx_hz).is_none() && own_freqs(c),
                            );
                            let id = ui.scope_id().with(("tx_hz", number));
                            let mut r = r.accessible_name(format!("TX MHz, channel {number}"));
                            if let Some(why) = tx_refusal(ui, id, c.tx_hz, c.rx_hz) {
                                r = r.on_hover_text(why);
                            }
                            hit |= r.gained_focus();
                            if let Some(v) = v {
                                set_tx(c, v);
                            }
                        });
                        row.col(|ui| {
                            hit |= mode_combo(ui, c, &cp.systems, ("mode", number))
                                .accessible_name(format!("Mode, channel {number}"))
                                .clicked();
                        });
                        row.col(|ui| {
                            if rx_only_shown(c) {
                                blank_cell(ui, 70.0, format!("Power, channel {number}"));
                                return;
                            }
                            hit |= power_combo(ui, c, ("power", number))
                                .accessible_name(format!("Power, channel {number}"))
                                .clicked();
                        });
                        row.col(|ui| {
                            hit |= tone_field(
                                ui,
                                ui.scope_id().with(("rx_tone", number)),
                                &mut c.rx_tone,
                                70.0,
                                format!("RX tone, channel {number}"),
                                false,
                            );
                        });
                        row.col(|ui| {
                            if rx_only_shown(c) {
                                blank_cell(ui, 70.0, format!("TX tone, channel {number}"));
                                return;
                            }
                            hit |= tone_field(
                                ui,
                                ui.scope_id().with(("tx_tone", number)),
                                &mut c.tx_tone,
                                70.0,
                                format!("TX tone, channel {number}"),
                                false,
                            );
                        });
                        row.col(|ui| {
                            ui.add_enabled_ui(c.mode == Mode::Dmr, |ui| {
                                hit |= contact_combo(ui, c, &choices.contacts, ("contact", number))
                                    .accessible_name(format!("TX contact, channel {number}"))
                                    .clicked();
                            });
                        });
                        if hit || row.response().clicked() {
                            *selected = Some(number);
                        }
                    });
                });
        });
}

/// The receive-only band a plain FM channel is in.
fn am_or_broadcast(c: &Channel) -> Option<ListenBand> {
    (c.mode == Mode::Fm && c.tagged.is_none()).then(|| listen_band(c.rx_hz)).flatten()
}

/// The mode as the table shows it.
fn mode_text(c: &Channel) -> String {
    match (c.kind(), c.mode, am_or_broadcast(c)) {
        (0, Mode::Dmr, _) => "DMR".to_string(),
        (0, _, Some(ListenBand::Air)) => "AM".to_string(),
        (0, _, _) => "FM".to_string(),
        (k, _, _) if modes::kind_name(k) != "?" => modes::kind_name(k).to_string(),
        (k, _, _) => format!("Mode {k}"),
    }
}

/// The mode as the radio shows it: an FM channel in the air band is received in AM (the web editor says the same). A
/// channel of a kind (P25, NXDN, ...) shows the kind; choosing a mode makes the channel that mode.
fn mode_combo(ui: &mut Ui, c: &mut Channel, systems: &[System], salt: (&str, u16)) -> egui::Response {
    let (band, kind, shown) = (am_or_broadcast(c), c.kind(), mode_text(c));
    let r = egui::ComboBox::from_id_salt(salt)
        .selected_text(shown)
        .width(58.0)
        // all the modes at once: the list is longer than the default height
        .height(280.0)
        .show_ui(ui, |ui| {
            if ui.selectable_label(kind == 0 && c.mode == Mode::Fm, "FM").clicked() {
                modes::set_kind(c, 0, Mode::Fm, systems);
            }
            if ui.selectable_label(kind == 0 && c.mode == Mode::Dmr, "DMR").clicked() {
                modes::set_kind(c, 0, Mode::Dmr, systems);
            }
            for k in offered_kinds(ui) {
                if ui.selectable_label(kind == k, modes::kind_label(k)).clicked() {
                    modes::set_kind(c, k, Mode::Dmr, systems);
                }
            }
        })
        .response;
    match band {
        Some(ListenBand::Air) => r.on_hover_text(
            "AM (air band): received in AM, receive only. The channel is set to FM; the radio receives this band in AM.",
        ),
        Some(ListenBand::Broadcast) => {
            r.on_hover_text("FM broadcast band: receive only.")
        }
        None => r,
    }
}

fn power_combo(ui: &mut Ui, c: &mut Channel, salt: (&str, u16)) -> egui::Response {
    egui::ComboBox::from_id_salt(salt)
        .selected_text(power_name(c.power))
        .width(70.0)
        .show_ui(ui, |ui| {
            for (v, n) in POWERS {
                ui.selectable_value(&mut c.power, v, n);
            }
        })
        .response
}

fn contact_combo(
    ui: &mut Ui,
    c: &mut Channel,
    contacts: &[(u16, String)],
    salt: (&str, u16),
) -> egui::Response {
    let shown = if c.contact == 0 {
        "none".to_string()
    } else {
        contacts
            .iter()
            .find(|(n, _)| *n == c.contact)
            .map_or(format!("#{}", c.contact), |(_, n)| n.clone())
    };
    egui::ComboBox::from_id_salt(salt)
        .selected_text(shown)
        .width(120.0)
        .truncate()
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut c.contact, 0, "none");
            for (n, name) in contacts {
                ui.selectable_value(&mut c.contact, *n, name);
            }
        })
        .response
}

/// A TX timeout as the list shows it: the radio's default, seconds, or minutes and seconds.
fn tot_text(secs: u16) -> String {
    match secs {
        0 => "Radio default".to_string(),
        s if s < 60 => format!("{s} s"),
        s => format!("{}:{:02} ({s} s)", s / 60, s % 60),
    }
}

/// The channel may not transmit: RX Only, which a channel with its RX in the air band or broadcast FM always is (TX
/// follows RX there). The transmit fields are then grayed and locked; their values are kept and show again when RX Only
/// is cleared (RadioFoundry #946).
fn rx_only_shown(c: &Channel) -> bool {
    c.tagged.as_ref().map_or(c.rx_only, |t| !t.tx) || listen_band(c.rx_hz).is_some()
}

/// The TX frequency stays open on an RX Only channel when it is a TX frequency in a receive-only band that made the
/// channel RX Only (an import): it can be corrected.
fn tx_freq_locked(c: &Channel) -> bool {
    rx_only_shown(c) && !(listen_band(c.rx_hz).is_none() && listen_band(c.tx_hz).is_some())
}

/// A blank, locked cell where a transmit field does not apply.
fn blank_cell(ui: &mut Ui, width: f32, name: String) {
    ui.add_enabled(false, egui::TextEdit::singleline(&mut String::new()).desired_width(width)).accessible_name(name);
}

/// A tone field; true when it took focus. `list`: the "…" button beside it, a searchable list of the standard tones. The
/// field and the button are one cell of a grid (a second widget would be taken for the next cell), and the table has
/// no room for the button: a tone is picked from the list in the channel's form.
fn tone_field(ui: &mut Ui, id: egui::Id, value: &mut String, width: f32, name: String, list: bool) -> bool {
    ui.horizontal(|ui| {
        let (r, v) = checked_text(ui, id, value.clone(), width, parse_tone);
        let r = r.accessible_name(name.clone());
        let mut hit = r.gained_focus();
        if let Some(v) = v {
            *value = v;
        }
        if !list {
            return hit;
        }
        let filter_id = id.with("tone_filter");
        let menu = ui.menu_button("…", |ui| {
            let mut filter = ui.data(|d| d.get_temp::<String>(filter_id)).unwrap_or_default();
            let r = ui
                .add(egui::TextEdit::singleline(&mut filter).hint_text("Search").desired_width(110.0))
                .accessible_name("Search tones");
            r.request_focus();
            ui.data_mut(|d| d.insert_temp(filter_id, filter.clone()));
            let f = filter.trim().to_uppercase();
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                if f.is_empty() && ui.selectable_label(value.is_empty(), "None").clicked() {
                    value.clear();
                    ui.close();
                }
                for t in rfcps_core::fields::standard_tones() {
                    if (f.is_empty() || t.contains(&f)) && ui.selectable_label(*value == t, &t).clicked() {
                        *value = t;
                        ui.close();
                    }
                }
            });
        });
        let clicked = menu.response.clicked();
        menu.response
            .on_hover_text("Standard CTCSS and DCS tones")
            .accessible_name(format!("Tones, {}", name.to_lowercase()));
        hit |= clicked;
        hit
    })
    .inner
}

/// Whether the channel has frequencies of its own. One of a kind that runs on a system takes its system's control channel's.
fn own_freqs(c: &Channel) -> bool {
    c.tagged.as_ref().is_none_or(|t| modes::own_freqs(t.kind))
}

/// The RX frequency's field. Every key typed is counted from the channel as it was when the field got the keyboard: 902.5 passes
/// 90, which is broadcast FM and would leave the channel receive only, with its TX frequency gone.
fn rx_edit(ui: &mut Ui, id: egui::Id, c: &mut Channel) -> egui::Response {
    let (r, v) = freq_edit(ui, id, c.rx_hz, own_freqs(c));
    let before = id.with("channel");
    if r.gained_focus() {
        ui.data_mut(|d| d.insert_temp(before, (c.rx_hz, c.tx_hz, c.rx_only)));
    }
    if let Some(v) = v {
        if let Some((rx, tx, only)) = ui.data(|d| d.get_temp(before)) {
            (c.rx_hz, c.tx_hz, c.rx_only) = (rx, tx, only);
        }
        if v != c.rx_hz {
            set_rx(c, v);
        }
    }
    r
}

fn group(ui: &mut Ui, title: &str) {
    ui.add_space(8.0);
    ui.label(
        RichText::new(title)
            .strong()
            .size(16.0)
            .color(theme::palette(ui).accent),
    );
    ui.separator();
}

fn detail(ui: &mut Ui, cp: &mut Codeplug, selected: &mut Option<u16>, choices: &Choices) {
    let Some(i) = selected.and_then(|n| cp.channels.iter().position(|c| c.number == n)) else {
        ui.add_space(20.0);
        ui.label(RichText::new("Select a channel to edit it.").color(theme::palette(ui).muted));
        return;
    };
    let c = &mut cp.channels[i];
    let number = c.number;
    let listen = listen_band(c.rx_hz);
    let rx_only = rx_only_shown(c);
    ui.label(RichText::new(format!("Channel {number}")).heading());

    group(ui, "Channel");
    let mut tx_why: Option<String> = None;
    egui::Grid::new(("basic", number))
        .num_columns(2)
        .spacing([14.0, 9.0])
        .show(ui, |ui| {
            let l = ui.label("Name");
            name_edit(ui, &mut c.name, 16, 200.0).labelled_by(l.id);
            ui.end_row();
            let l = ui.label("Mode");
            mode_combo(ui, c, &cp.systems, ("dmode", number)).labelled_by(l.id);
            ui.end_row();
            let l = ui.label("Power");
            ui.add_enabled_ui(!rx_only, |ui| power_combo(ui, c, ("dpower", number))).inner.labelled_by(l.id);
            ui.end_row();
            let l = ui.label("RX MHz");
            rx_edit(ui, egui::Id::unique(("d_rx", number)), c).labelled_by(l.id);
            ui.end_row();
            let l = ui.label("TX MHz");
            let tx_id = egui::Id::unique(("d_tx", number));
            let (r, v) = tx_freq_edit(ui, tx_id, c.tx_hz, c.rx_hz, !tx_freq_locked(c) && own_freqs(c));
            r.labelled_by(l.id);
            tx_why = tx_refusal(ui, tx_id, c.tx_hz, c.rx_hz);
            if let Some(v) = v {
                set_tx(c, v);
            }
            ui.end_row();
        });
    let p = theme::palette(ui);
    if let Some(why) = tx_why {
        ui.colored_label(egui::Color32::from_rgb(200, 60, 60), format!("{why} The channel keeps its TX frequency."));
    }
    if listen.is_some() {
        ui.label(
            RichText::new("Listen-only band: the radio receives here, and TX follows RX.")
                .size(13.0)
                .color(p.muted),
        );
    }
    ui.horizontal_wrapped(|ui| {
        let editable = listen.is_none() && !rx_only && own_freqs(c);
        if ui
            .add_enabled(editable, egui::Button::new("Copy RX to TX"))
            .clicked()
        {
            c.tx_hz = c.rx_hz;
        }
        if ui
            .add_enabled(editable, egui::Button::new("Swap RX and TX"))
            .clicked()
        {
            std::mem::swap(&mut c.rx_hz, &mut c.tx_hz);
        }
        if ui
            .add_enabled(editable, egui::Button::new("Copy TX to RX"))
            .clicked()
        {
            c.rx_hz = c.tx_hz;
        }
    });
    egui::Grid::new(("basic2", number))
        .num_columns(2)
        .spacing([14.0, 9.0])
        .show(ui, |ui| {
            let l = ui.label("TX Timeout (s)");
            // The radio's default, then the 15 s steps the record stores up to 3825 s (the imports round up to them)
            ui.add_enabled_ui(!rx_only, |ui| {
                egui::ComboBox::from_id_salt(("dtot", number))
                    .selected_text(tot_text(c.tot))
                    .width(150.0)
                    .height(300.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut c.tot, 0, tot_text(0));
                        for secs in (15..=3825u16).step_by(15) {
                            ui.selectable_value(&mut c.tot, secs, tot_text(secs));
                        }
                    })
                    .response
            })
            .inner
            .labelled_by(l.id);
            ui.end_row();
            let l = ui.label("RX Only");
            if let Some(t) = &mut c.tagged {
                // A channel of a kind keeps its record receive only; whether it transmits is the tag's flag.
                let mut rx_only = !t.tx;
                if ui.checkbox(&mut rx_only, "").labelled_by(l.id).changed() {
                    t.tx = !rx_only;
                }
            } else {
                let mut rx_only = c.rx_only || listen.is_some();
                if ui
                    .add_enabled(listen.is_none(), egui::Checkbox::new(&mut rx_only, ""))
                    .labelled_by(l.id)
                    .changed()
                {
                    c.rx_only = rx_only;
                }
            }
            ui.end_row();
            let l = ui.label("Zone Scan Skip");
            ui.checkbox(&mut c.zone_skip, "").labelled_by(l.id);
            ui.end_row();
            let l = ui.label("All-Channel Scan Skip");
            ui.checkbox(&mut c.all_skip, "").labelled_by(l.id);
            ui.end_row();
            let l = ui.label("No Power Saving");
            ui.checkbox(&mut c.no_eco, "").labelled_by(l.id);
            ui.end_row();
            // roaming hunts DMR repeaters by their own frequencies: a channel of a kind follows its system instead
            if c.tagged.is_none() {
                let l = ui.label("Roaming Site");
                ui.checkbox(&mut c.roam, "").labelled_by(l.id);
                ui.end_row();
            }
        });

    if c.tagged.is_some() {
        mode_group(ui, c, &cp.systems, choices);
    } else if c.mode == Mode::Fm {
        group(ui, "FM");
        egui::Grid::new(("fm", number))
            .num_columns(2)
            .spacing([14.0, 9.0])
            .show(ui, |ui| {
                let l = ui.label("Bandwidth kHz");
                let cb = egui::ComboBox::from_id_salt(("dbw", number))
                    .selected_text(if c.bw == 25.0 { "25 kHz" } else { "12.5 kHz" })
                    .width(100.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut c.bw, 12.5, "12.5 kHz");
                        ui.selectable_value(&mut c.bw, 25.0, "25 kHz");
                    });
                cb.response.labelled_by(l.id);
                ui.end_row();
                ui.label("RX Tone");
                tone_field(
                    ui,
                    egui::Id::unique(("d_rxt", number)),
                    &mut c.rx_tone,
                    100.0,
                    format!("RX tone, channel {number}"),
                    true,
                );
                ui.end_row();
                ui.label("TX Tone");
                ui.add_enabled_ui(!rx_only, |ui| {
                    tone_field(
                        ui,
                        egui::Id::unique(("d_txt", number)),
                        &mut c.tx_tone,
                        100.0,
                        format!("TX tone, channel {number}"),
                        true,
                    )
                });
                ui.end_row();
                let l = ui.label("Squelch");
                let cb = egui::ComboBox::from_id_salt(("dsq", number))
                    .selected_text(if c.squelch == 0 {
                        "Radio Default".to_string()
                    } else {
                        c.squelch.to_string()
                    })
                    .width(120.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut c.squelch, 0, "Radio Default");
                        for n in 1..=21u8 {
                            ui.selectable_value(&mut c.squelch, n, n.to_string());
                        }
                    });
                cb.response.labelled_by(l.id).on_hover_text("The radio has levels 1 to 9 and uses about half of this number: 10 here is 5 on the radio.");
                ui.end_row();
                let l = ui.label("VOX Allowed");
                ui.add_enabled(!rx_only, egui::Checkbox::new(&mut c.vox, "")).labelled_by(l.id);
                ui.end_row();
                let l = ui.label("1750 Hz Tone Burst");
                ui.add_enabled(!rx_only, egui::Checkbox::new(&mut c.tone_burst, "")).labelled_by(l.id);
                ui.end_row();
            });
        ui.label(
            RichText::new("Tones are CTCSS (88.5) or DCS (D023N, D023I). Leave empty for none.")
                .size(13.0)
                .color(p.muted),
        );
    } else {
        dmr_group(ui, c, choices, false);
        sfr_group(ui, c);
    }
    location_group(ui, c, choices);
}

/// The channel's APRS configuration and its fixed location, on a channel of any mode as in the web editor. The coordinates
/// show only with the fixed location on, and are kept when it is cleared.
fn location_group(ui: &mut Ui, c: &mut Channel, choices: &Choices) {
    let number = c.number;
    group(ui, "Location");
    egui::Grid::new(("location", number)).num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
        let l = ui.label("APRS Configuration");
        aprs_combo(ui, c, choices, ("aprs", number)).labelled_by(l.id);
        ui.end_row();
        let l = ui.label("Use Fixed Location");
        ui.checkbox(&mut c.use_location, "").labelled_by(l.id);
        ui.end_row();
        if !c.use_location {
            return;
        }
        for (label, salt, value, lim) in [("Latitude", "d_lat", &mut c.lat, 90.0), ("Longitude", "d_lon", &mut c.lon, 180.0)] {
            let l = ui.label(label);
            let (r, v) = checked_text(ui, egui::Id::unique((salt, number)), format!("{value:.4}"), 110.0, |t| {
                t.trim().replace(',', ".").parse::<f64>().ok().filter(|x| x.abs() <= lim)
            });
            r.labelled_by(l.id);
            if let Some(v) = v {
                *value = v;
            }
            ui.end_row();
        }
    });
}

/// The zones the selected channel is in, one check box each: ticking one adds the channel at the zone's end,
/// clearing it takes the channel out. A CPS-only extra (the web Codeplug Editor edits members on its zone page).
fn zones_group(ui: &mut Ui, cp: &mut Codeplug, selected: Option<u16>) {
    let Some(number) = selected.filter(|n| cp.channel(*n).is_some()) else { return };
    group(ui, "Zones");
    if cp.zones.is_empty() {
        ui.label(RichText::new("No zones yet. Add one on the Zones tab.").color(theme::palette(ui).muted));
        return;
    }
    let mut change = None;
    for (i, z) in cp.zones.iter().enumerate() {
        let mut member = z.channels.contains(&number);
        let full = !member && z.channels.len() >= ZONE_MAX_CHANNELS;
        let text = format!("{}  ({} of {ZONE_MAX_CHANNELS})", z.name, z.channels.len());
        let r = ui
            .add_enabled(!full, egui::Checkbox::new(&mut member, text))
            .accessible_name(format!("In zone {}, channel {number}", z.name));
        let r = if full { r.on_disabled_hover_text("This zone is full.") } else { r };
        if r.changed() {
            change = Some((i, member));
        }
    }
    if let Some((i, member)) = change {
        cp.set_in_zone(i, number, member);
    }
}

/// The DMR section of a channel: color code, timeslot, the talk target and the RX group list, the channel's own DMR ID,
/// talkaround. A conventional AES channel keeps these (its record is DMR); it has no invalid-CRC field here.
fn dmr_group(ui: &mut Ui, c: &mut Channel, choices: &Choices, aes: bool) {
    let number = c.number;
    group(ui, "DMR");
    egui::Grid::new(("dmr", number))
        .num_columns(2)
        .spacing([14.0, 9.0])
        .show(ui, |ui| {
            let l = ui.label("Color Code");
            let cb = egui::ComboBox::from_id_salt(("dcc", number))
                .selected_text(c.color_code.to_string())
                .width(70.0)
                .show_ui(ui, |ui| {
                    for n in 0..=15u8 {
                        ui.selectable_value(&mut c.color_code, n, n.to_string());
                    }
                });
            cb.response.labelled_by(l.id);
            ui.end_row();
            let l = ui.label("Timeslot");
            let cb = egui::ComboBox::from_id_salt(("dts", number))
                .selected_text(c.timeslot.to_string())
                .width(70.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut c.timeslot, 1, "1");
                    ui.selectable_value(&mut c.timeslot, 2, "2");
                });
            cb.response.labelled_by(l.id);
            ui.end_row();
            let l = ui.label("TX Contact");
            contact_combo(ui, c, &choices.contacts, ("dcontact", number)).labelled_by(l.id);
            ui.end_row();
            let l = ui.label("RX Group List");
            let shown = if c.rx_list == 0 {
                "none".to_string()
            } else {
                choices
                    .lists
                    .iter()
                    .find(|(n, _)| *n == c.rx_list)
                    .map_or(format!("#{}", c.rx_list), |(_, n)| n.clone())
            };
            let cb = egui::ComboBox::from_id_salt(("dlist", number))
                .selected_text(shown)
                .width(160.0)
                .truncate()
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut c.rx_list, 0, "none");
                    for (n, name) in &choices.lists {
                        ui.selectable_value(&mut c.rx_list, *n, name);
                    }
                });
            cb.response.labelled_by(l.id);
            ui.end_row();
            let l = ui.label("Channel DMR ID");
            let id = egui::Id::unique(("d_id", number));
            let shown = if c.dmr_id == 0 {
                String::new()
            } else {
                c.dmr_id.to_string()
            };
            let (r, v) = checked_text(ui, id, shown, 120.0, |s| {
                let t = s.trim();
                if t.is_empty() {
                    Some(0u32)
                } else {
                    t.parse::<u32>().ok().filter(|v| *v <= 16_777_215)
                }
            });
            r.labelled_by(l.id);
            if let Some(v) = v {
                c.dmr_id = v;
            }
            ui.end_row();
            let l = ui.label("Force Direct Mode");
            ui.checkbox(&mut c.dmo, "").labelled_by(l.id);
            ui.end_row();
            if !aes {
                let l = ui.label("Accept Invalid CRC");
                ui.checkbox(&mut c.accept_bad_crc, "").labelled_by(l.id);
                ui.end_row();
            }
            const ALIAS: [&str; 4] = ["Off", "APRS", "Text", "APRS and Text"];
            bits_combo(ui, "Talker Alias TS1", ("dalias1", number), &mut c.alias_ts1, 0, 3, &ALIAS);
            bits_combo(ui, "Talker Alias TS2", ("dalias2", number), &mut c.alias_ts2, 0, 3, &ALIAS);
            let l = ui.label("No Beeps");
            ui.checkbox(&mut c.no_beep, "").labelled_by(l.id);
            ui.end_row();
        });
}

/// The single frequency repeater settings of a plain DMR channel (open-firmware-cps.md 7.3.3). The radio reads them only
/// with the flag set, so the rest shows only then; the bytes stay as they are when it is cleared.
fn sfr_group(ui: &mut Ui, c: &mut Channel) {
    let number = c.number;
    group(ui, "Single Frequency Repeater");
    egui::Grid::new(("sfr", number)).num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
        let l = ui.label("Enabled");
        ui.checkbox(&mut c.sfr, "").labelled_by(l.id);
        ui.end_row();
        if !c.sfr {
            return;
        }
        // byte A: role bits 0-2, framing 3-4, inbound slot 5, hang time 6-7
        let a = &mut c.sfr_a;
        let roles = ["Off", "User of a Standard Repeater", "User of an ERDM Repeater", "Standard Repeater", "ERDM-Style Repeater"];
        bits_combo(ui, "Role", ("sfrrole", number), a, 0, 7, &roles);
        bits_combo(ui, "Outbound Framing", ("sfrframing", number), a, 3, 3, &["Automatic", "MS Sync", "TS1/TS2 Sync", "BS Sync"]);
        bits_combo(ui, "Inbound Timeslot", ("sfrinbound", number), a, 5, 1, &["TS1", "TS2"]);
        bits_combo(ui, "Hang Time", ("sfrhang", number), a, 6, 3, &["1 s", "2 s", "4 s", "none"]);
        // byte B: bit 7 the outbound color code is set, bits 0-3 that color code
        let b = &mut c.sfr_b;
        bits_combo(ui, "Outbound Color Code", ("sfrccset", number), b, 7, 1, &["Same as the Channel", "Set Separately"]);
        let codes: Vec<String> = (0..16).map(|n| n.to_string()).collect();
        let codes: Vec<&str> = codes.iter().map(String::as_str).collect();
        bits_combo(ui, "Color Code Value", ("sfrcc", number), b, 0, 15, &codes);
    });
}

/// A row with a drop-down for some bits of a byte: `names[n]` is value n. Only those bits change, and only on a pick, so
/// a value without a name is shown as its number and kept.
fn bits_combo(ui: &mut Ui, label: &str, salt: (&str, u16), byte: &mut u8, shift: u8, mask: u8, names: &[&str]) {
    let l = ui.label(label);
    let mut v = *byte >> shift & mask;
    let was = v;
    egui::ComboBox::from_id_salt(salt)
        .selected_text(names.get(usize::from(v)).map_or(format!("#{v}"), |n| (*n).to_string()))
        .width(220.0)
        .show_ui(ui, |ui| {
            for (n, name) in (0u8..).zip(names) {
                ui.selectable_value(&mut v, n, *name);
            }
        })
        .response
        .labelled_by(l.id);
    if v != was {
        *byte = *byte & !(mask << shift) | v << shift;
    }
    ui.end_row();
}

/// A hex field of up to three digits (a NAC); the value is applied only when the text is one.
fn hex_field(ui: &mut Ui, id: egui::Id, value: &mut u16, max: u16) -> egui::Response {
    let (r, v) = checked_text(ui, id, format!("{:03X}", *value), 70.0, |s| {
        u16::from_str_radix(s.trim(), 16).ok().filter(|v| *v <= max)
    });
    if let Some(v) = v {
        *value = v;
    }
    r
}

/// A number field in `0..=max`.
fn num_field(ui: &mut Ui, id: egui::Id, value: &mut u8, max: u8, width: f32) -> egui::Response {
    let (r, v) = checked_text(ui, id, value.to_string(), width, |s| {
        s.trim().parse::<u8>().ok().filter(|v| *v <= max)
    });
    if let Some(v) = v {
        *value = v;
    }
    r
}

/// The channel's unit ID: its own, or empty for the radio-wide one.
fn unit_field(ui: &mut Ui, c: &mut Channel, number: u16) -> egui::Response {
    let id = egui::Id::unique(("d_unit", number));
    let shown = if c.dmr_id == 0 { String::new() } else { c.dmr_id.to_string() };
    let (r, v) = checked_text(ui, id, shown, 120.0, |s| {
        let t = s.trim();
        if t.is_empty() {
            Some(0u32)
        } else {
            t.parse::<u32>().ok().filter(|v| *v <= 16_777_215)
        }
    });
    if let Some(v) = v {
        c.dmr_id = v;
    }
    r
}

/// The section of a channel of a kind: P25 and NXDN conventional (p25-codeplug.md 2, nxdn-codeplug.md 2); any other
/// kind is kept as it is.
fn mode_group(ui: &mut Ui, c: &mut Channel, systems: &[System], choices: &Choices) {
    let number = c.number;
    let muted = theme::palette(ui).muted;
    let Some(kind) = c.tagged.as_ref().map(|t| t.kind) else { return };
    let params = c.tagged.as_ref().map(|t| t.params.clone());
    match params {
        Some(Params::P25(mut p)) => {
            group(ui, "P25");
            egui::Grid::new(("p25", number)).num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
                let l = ui.label("Squelch");
                squelch_combo(ui, ("p25sq", number), &mut p.squelch, "Normal (every call of the NAC)").labelled_by(l.id);
                ui.end_row();
                let l = ui.label("RX NAC");
                hex_field(ui, egui::Id::unique(("p25_rx", number)), &mut p.rx_nac, 0xFFF).labelled_by(l.id);
                ui.end_row();
                let l = ui.label("TX NAC");
                hex_field(ui, egui::Id::unique(("p25_tx", number)), &mut p.tx_nac, 0xFFF).labelled_by(l.id);
                ui.end_row();
                let l = ui.label("TX Contact (talk group)");
                contact_combo(ui, c, &choices.contacts, ("p25contact", number)).labelled_by(l.id);
                ui.end_row();
                let l = ui.label("Channel Unit ID");
                unit_field(ui, c, number).labelled_by(l.id);
                ui.end_row();
                let l = ui.label("Talkaround");
                ui.checkbox(&mut c.dmo, "").labelled_by(l.id);
                ui.end_row();
            });
            ui.label(
                RichText::new("A NAC is three hex digits (293 is the default, F7E any NAC). The TX NAC follows the RX NAC when it is the same. An empty unit ID uses the radio's.")
                    .size(13.0)
                    .color(muted),
            );
            if let Some(t) = &mut c.tagged {
                t.params = Params::P25(p);
            }
        }
        Some(Params::Nxdn(mut p)) => {
            group(ui, "NXDN");
            let mut system = c.tagged.as_ref().map_or(0xFF, |t| t.system);
            egui::Grid::new(("nxdn", number)).num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
                let l = ui.label("Rate");
                egui::ComboBox::from_id_salt(("nxdnrate", number))
                    .selected_text(if p.rate9600 { "9600 bit/s" } else { "4800 bit/s" })
                    .width(120.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut p.rate9600, true, "9600 bit/s");
                        ui.selectable_value(&mut p.rate9600, false, "4800 bit/s");
                    })
                    .response
                    .labelled_by(l.id);
                ui.end_row();
                let l = ui.label("Squelch");
                squelch_combo(ui, ("nxdnsq", number), &mut p.squelch, "RAN (every call of the RAN)").labelled_by(l.id);
                ui.end_row();
                let l = ui.label("RX RAN");
                num_field(ui, egui::Id::unique(("nxdn_rx", number)), &mut p.rx_ran, modes::RAN_MAX, 70.0).labelled_by(l.id);
                ui.end_row();
                let l = ui.label("TX RAN");
                num_field(ui, egui::Id::unique(("nxdn_tx", number)), &mut p.tx_ran, modes::RAN_MAX, 70.0).labelled_by(l.id);
                ui.end_row();
                let l = ui.label("TX Contact (group)");
                contact_combo(ui, c, &choices.contacts, ("nxdncontact", number)).labelled_by(l.id);
                ui.end_row();
                let l = ui.label("Channel Unit ID");
                unit_field(ui, c, number).labelled_by(l.id);
                ui.end_row();
                // The system is optional; it supplies the traffic keys and a radio ID of its own.
                let l = ui.label("System");
                let shown = systems
                    .iter()
                    .find(|s| system != 0xFF && s.number == u16::from(system) + 1)
                    .map_or_else(
                        || if system == 0xFF { "none".to_string() } else { format!("#{} (missing)", u16::from(system) + 1) },
                        |s| format!("{}  {}", s.number, s.name),
                    );
                egui::ComboBox::from_id_salt(("nxdnsys", number))
                    .selected_text(shown)
                    .width(220.0)
                    .truncate()
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut system, 0xFF, "none");
                        for s in systems.iter().filter(|s| s.type_id == rfcps_core::systems::SYSTEM_NXDN) {
                            ui.selectable_value(&mut system, (s.number - 1) as u8, format!("{}  {}", s.number, s.name));
                        }
                    })
                    .response
                    .labelled_by(l.id);
                ui.end_row();
                let l = ui.label("Transmit key");
                let mut ids: Vec<u16> = systems
                    .iter()
                    .find(|s| system != 0xFF && s.number == u16::from(system) + 1)
                    .map(|s| s.traffic_keys.iter().map(|k| k.id).collect())
                    .unwrap_or_default();
                ids.sort_unstable();
                let shown = match p.tx_key_id {
                    None => "Clear".to_string(),
                    Some(id) if ids.contains(&u16::from(id)) => format!("Key {id}"),
                    Some(id) => format!("Key {id} (not in the system)"),
                };
                egui::ComboBox::from_id_salt(("nxdnkey", number))
                    .selected_text(shown)
                    .width(220.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut p.tx_key_id, None, "Clear");
                        for id in &ids {
                            ui.selectable_value(&mut p.tx_key_id, Some(*id as u8), format!("Key {id}"));
                        }
                    })
                    .response
                    .labelled_by(l.id);
                ui.end_row();
            });
            ui.label(
                RichText::new("A RAN is 0 to 63; 0 receives every RAN. The TX RAN follows the RX RAN (RAN 1 when that is 0) when it is the same. An empty unit ID uses the radio's. A transmit key comes from the channel's system; firmware without NXDN system-key support may transmit in the clear.")
                    .size(13.0)
                    .color(muted),
            );
            if let Some(t) = &mut c.tagged {
                t.system = system;
                t.params = Params::Nxdn(p);
            }
        }
        Some(Params::Ysf(mut p)) => {
            group(ui, "YSF");
            egui::Grid::new(("ysf", number)).num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
                let l = ui.label("TX DG-ID");
                num_field(ui, egui::Id::unique(("ysf_tx", number)), &mut p.tx_dgid, modes::DGID_MAX, 70.0).labelled_by(l.id);
                ui.end_row();
                let l = ui.label("RX DG-ID");
                num_field(ui, egui::Id::unique(("ysf_rx", number)), &mut p.rx_dgid, modes::DGID_MAX, 70.0).labelled_by(l.id);
                ui.end_row();
                let l = ui.label("TX voice");
                egui::ComboBox::from_id_salt(("ysfvoice", number))
                    .selected_text(if p.tx_vw { "VW" } else { "DN" })
                    .width(120.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut p.tx_vw, false, "DN");
                        ui.selectable_value(&mut p.tx_vw, true, "VW");
                    })
                    .response
                    .labelled_by(l.id);
                ui.end_row();
            });
            ui.label(
                RichText::new("RX DG-ID 0 hears every DG-ID. PTT sends DN, or VW (full-rate voice); both are received. The callsign is set in General.")
                    .size(13.0)
                    .color(muted),
            );
            if let Some(t) = &mut c.tagged {
                t.params = Params::Ysf(p);
            }
        }
        Some(Params::Aes(mut p)) => {
            // The record is a DMR channel: its DMR fields stay, and the AES section names the system and the key.
            dmr_group(ui, c, choices, true);
            group(ui, "DMR AES-256");
            let mut system = c.tagged.as_ref().map_or(0xFF, |t| t.system);
            egui::Grid::new(("aes", number)).num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
                let l = ui.label("System");
                let shown = systems
                    .iter()
                    .find(|s| system != 0xFF && s.number == u16::from(system) + 1)
                    .map_or_else(
                        || if system == 0xFF { "none".to_string() } else { format!("#{} (missing)", u16::from(system) + 1) },
                        |s| format!("{}  {}", s.number, s.name),
                    );
                egui::ComboBox::from_id_salt(("aessys", number))
                    .selected_text(shown)
                    .width(220.0)
                    .truncate()
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut system, 0xFF, "none");
                        for s in systems.iter().filter(|s| s.type_id == rfcps_core::systems::SYSTEM_AES) {
                            ui.selectable_value(&mut system, (s.number - 1) as u8, format!("{}  {}", s.number, s.name));
                        }
                    })
                    .response
                    .labelled_by(l.id);
                ui.end_row();
                let l = ui.label("PI key ID");
                let mut ids: Vec<u8> = systems
                    .iter()
                    .find(|s| system != 0xFF && s.number == u16::from(system) + 1)
                    .map(|s| s.aes_keys.iter().map(|k| k.id).collect())
                    .unwrap_or_default();
                ids.sort_unstable();
                let shown = match p.key_id {
                    None => "None".to_string(),
                    Some(id) if ids.contains(&id) => format!("Key {id}"),
                    Some(id) => format!("Key {id} (not in the system)"),
                };
                egui::ComboBox::from_id_salt(("aeskey", number))
                    .selected_text(shown)
                    .width(220.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut p.key_id, None, "None");
                        for id in &ids {
                            ui.selectable_value(&mut p.key_id, Some(*id), format!("Key {id}"));
                        }
                    })
                    .response
                    .labelled_by(l.id);
                ui.end_row();
            });
            ui.label(
                RichText::new("The channel transmits encrypted with the picked key; with None it sends no AES. A channel whose key is missing from the radio refuses to transmit and never falls back to clear. AES applies to voice. Most countries do not allow encrypted messages on amateur frequencies.")
                    .size(13.0)
                    .color(muted),
            );
            if let Some(t) = &mut c.tagged {
                t.system = system;
                t.params = Params::Aes(p);
            }
        }
        Some(Params::P25Trunk(mut p)) => {
            trunk_group(ui, c, systems, choices, "P25 trunked", rfcps_core::systems::SYSTEM_P25_TRUNK, Some(&mut p.follow_all));
            if let Some(t) = &mut c.tagged {
                t.params = Params::P25Trunk(p);
            }
        }
        Some(Params::T3) => {
            trunk_group(ui, c, systems, choices, "DMR Tier III", rfcps_core::systems::SYSTEM_T3, None);
        }
        _ => {
            group(ui, modes::kind_label(kind));
            ui.label(
                RichText::new(format!(
                    "This channel is of a mode ({}) this editor does not edit. It is kept as it is.",
                    if modes::kind_label(kind) == "?" { format!("kind {kind}") } else { modes::kind_label(kind).to_string() }
                ))
                .color(muted),
            );
        }
    }
}

/// Squelch: 0 plays every call of the NAC or RAN, 1 plays only the calls for this radio (selective).
fn squelch_combo(ui: &mut Ui, salt: (&str, u16), value: &mut u8, open: &str) -> egui::Response {
    egui::ComboBox::from_id_salt(salt)
        .selected_text(if *value == 1 { "Selective" } else { open })
        .width(240.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, 0, open);
            ui.selectable_value(value, 1, "Selective (this radio's calls)");
        })
        .response
}

/// As wide as the narrowest form has room for beside "No fallback on this channel".
const TRUNK_LIST_W: f32 = 175.0;

/// The section of a channel that runs on a system (P25 trunked, DMR Tier III): the system, whether it follows every
/// group (P25 trunked), the talk target, the RX group list and the fallback.
fn trunk_group(
    ui: &mut Ui,
    c: &mut Channel,
    systems: &[System],
    choices: &Choices,
    title: &str,
    sys_type: u8,
    follow_all: Option<&mut bool>,
) {
    let number = c.number;
    let muted = theme::palette(ui).muted;
    group(ui, title);
    let mut system = c.tagged.as_ref().map_or(0xFF, |t| t.system);
    let mut no_fallback = c.tagged.as_ref().is_some_and(|t| t.no_fallback);
    let mut fallback = c.tagged.as_ref().map_or(Fallback::None, |t| t.fallback.clone());
    let p25 = follow_all.is_some();
    egui::Grid::new(("trunk", number)).num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
        let l = ui.label("System");
        let shown = systems
            .iter()
            .find(|s| system != 0xFF && s.number == u16::from(system) + 1)
            .map_or_else(
                || if system == 0xFF { "none".to_string() } else { format!("#{} (missing)", u16::from(system) + 1) },
                |s| format!("{}  {}", s.number, s.name),
            );
        egui::ComboBox::from_id_salt(("trunksys", number))
            .selected_text(shown)
            .width(TRUNK_LIST_W)
            .truncate()
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut system, 0xFF, "none");
                for s in systems.iter().filter(|s| s.type_id == sys_type) {
                    ui.selectable_value(&mut system, (s.number - 1) as u8, format!("{}  {}", s.number, s.name));
                }
            })
            .response
            .labelled_by(l.id);
        ui.end_row();
        if let Some(f) = follow_all {
            let l = ui.label("Follow every group");
            ui.checkbox(f, "").labelled_by(l.id);
            ui.end_row();
        }
        let l = ui.label("TX Contact (talk group)");
        contact_combo(ui, c, &choices.contacts, ("trunkcontact", number)).labelled_by(l.id);
        ui.end_row();
        let l = ui.label("RX Group List");
        let shown = if c.rx_list == 0 {
            "none".to_string()
        } else {
            choices.lists.iter().find(|(n, _)| *n == c.rx_list).map_or(format!("#{}", c.rx_list), |(_, n)| n.clone())
        };
        egui::ComboBox::from_id_salt(("trunklist", number))
            .selected_text(shown)
            .width(160.0)
            .truncate()
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut c.rx_list, 0, "none");
                for (n, name) in &choices.lists {
                    ui.selectable_value(&mut c.rx_list, *n, name);
                }
            })
            .response
            .labelled_by(l.id);
        ui.end_row();
        let l = ui.label("No fallback on this channel");
        ui.checkbox(&mut no_fallback, "").labelled_by(l.id);
        ui.end_row();
        if !no_fallback {
            let l = ui.label("Fallback channel");
            fallback_combo(ui, ("trunkfallback", number), TRUNK_LIST_W, &mut fallback, "The system's", &choices.fallbacks).labelled_by(l.id);
            ui.end_row();
        }
        let l = ui.label("Accept Invalid CRC");
        ui.checkbox(&mut c.accept_bad_crc, "").labelled_by(l.id);
        ui.end_row();
    });
    ui.label(
        RichText::new(format!(
            "The channel's frequencies are the system's first control channel's. It transmits only when its RX Only is off and the system allows it. {}",
            if p25 {
                "The radio doesn't use a fallback channel on P25 yet."
            } else {
                "The radio goes to the fallback channel when it can't find the system."
            }
        ))
        .size(13.0)
        .color(muted),
    );
    if let Some(t) = &mut c.tagged {
        t.system = system;
        t.no_fallback = no_fallback;
        t.fallback = fallback;
    }
}

/// The APRS configuration a channel sends its position with: none, or one of the configurations.
fn aprs_combo(ui: &mut Ui, c: &mut Channel, choices: &Choices, salt: (&str, u16)) -> egui::Response {
    let shown = if c.aprs == 0 {
        "none".to_string()
    } else {
        choices.aprs.iter().find(|(n, _)| *n == c.aprs).map_or(format!("#{} (missing)", c.aprs), |(_, n)| n.clone())
    };
    egui::ComboBox::from_id_salt(salt)
        .selected_text(shown)
        .width(160.0)
        .truncate()
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut c.aprs, 0, "none");
            for (n, name) in &choices.aprs {
                ui.selectable_value(&mut c.aprs, *n, name);
            }
        })
        .response
}
