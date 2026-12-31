// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! The General tab: the radio's name and DMR ID, the call hang times and the boot text.

use crate::{sound, theme};
use crate::widgets::{checked_text, name_edit};
use eframe::egui::{self, RichText, Ui};
use rfcps_core::kv::{self, SigRecord};
use rfcps_core::Codeplug;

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

/// `area_newer`: the radio's settings area is of a version this editor doesn't know, so the values below are not written.
/// `radio`: the port and the VERSION of the radio last read from.
pub fn show(ui: &mut Ui, cp: &mut Codeplug, area_newer: bool, radio: Option<&(String, rfcps_link::Version)>) {
    let muted = theme::palette(ui).muted;
    let g = &mut cp.general;
    ui.set_max_width(560.0);
    group(ui, "Radio");
    egui::Grid::new("general_radio")
        .num_columns(2)
        .spacing([16.0, 9.0])
        .show(ui, |ui| {
            let l = ui.label("Radio name (callsign)");
            name_edit(ui, &mut g.radio_name, 8, 140.0).labelled_by(l.id);
            ui.end_row();
            let l = ui.label("DMR ID");
            let id = egui::Id::unique("general_dmr_id");
            let shown = if g.dmr_id == 0 {
                String::new()
            } else {
                g.dmr_id.to_string()
            };
            let (r, v) = checked_text(ui, id, shown, 140.0, |s| {
                let t = s.trim();
                if t.is_empty() {
                    Some(0u32)
                } else {
                    t.parse::<u32>().ok().filter(|v| *v <= 16_777_215)
                }
            });
            r.labelled_by(l.id);
            if let Some(v) = v {
                g.dmr_id = v;
            }
            ui.end_row();
        });
    ui.label(RichText::new("The radio's name is sent as the talker alias. A DMR channel needs a DMR ID to transmit.").size(13.0).color(muted));

    if let Some((port, v)) = radio {
        group(ui, "Radio last read");
        let or = |s: &str| if s.is_empty() { "?".to_string() } else { s.to_string() };
        egui::Grid::new("general_last_radio").num_columns(2).spacing([16.0, 9.0]).show(ui, |ui| {
            for (label, value) in [("Model", or(&v.board)), ("Firmware", or(&v.git)), ("Port", port.clone())] {
                ui.label(label);
                ui.add(egui::Label::new(value).selectable(true));
                ui.end_row();
            }
        });
    }

    group(ui, "Call hang time");
    egui::Grid::new("general_hang")
        .num_columns(2)
        .spacing([16.0, 9.0])
        .show(ui, |ui| {
            for (label, value, salt) in [
                ("Group call", &mut g.group_hang, "gh"),
                ("Private call", &mut g.private_hang, "ph"),
            ] {
                let l = ui.label(label);
                let id = egui::Id::unique(("general_hang", salt));
                let (r, v) = checked_text(ui, id, value.to_string(), 80.0, |s| {
                    s.trim().parse::<u8>().ok()
                });
                r.labelled_by(l.id);
                if let Some(v) = v {
                    *value = v;
                }
                ui.end_row();
            }
        });
    ui.label(
        RichText::new("In the radio's own steps (0 to 255).")
            .size(13.0)
            .color(muted),
    );

    group(ui, "Boot text");
    egui::Grid::new("general_boot")
        .num_columns(2)
        .spacing([16.0, 9.0])
        .show(ui, |ui| {
            let l = ui.label("Line 1");
            name_edit(ui, &mut g.boot_line1, 16, 240.0).labelled_by(l.id);
            ui.end_row();
            let l = ui.label("Line 2");
            name_edit(ui, &mut g.boot_line2, 16, 240.0).labelled_by(l.id);
            ui.end_row();
        });
    ui.add_space(10.0);
    ui.label(
        RichText::new("Settings the editor does not show stay as they are.")
            .size(13.0)
            .color(muted),
    );
    keyed(ui, &mut g.keys, area_newer);
    unit_ids(ui, &mut cp.mode_settings);
}

const OUTPUTS: [&str; 5] = [
    "The radio's own sound",
    "Off",
    "Speaker",
    "On air",
    "Speaker and on air",
];

/// A field for a key that may be absent. An empty field is an absent key: the radio keeps its own value.
fn id_field(ui: &mut Ui, label: &str, salt: &str, least: u32, value: &mut Option<u32>) {
    let l = ui.label(label);
    let id = egui::Id::unique(("general_key", salt));
    let shown = value.map_or_else(String::new, |v| v.to_string());
    let (r, v) = checked_text(ui, id, shown, 140.0, |s| {
        let t = s.trim();
        if t.is_empty() {
            Some(None)
        } else {
            t.parse::<u32>().ok().filter(|v| (least..=kv::ID_MAX).contains(v)).map(Some)
        }
    });
    r.labelled_by(l.id);
    if let Some(v) = v {
        *value = v;
    }
    ui.end_row();
}

/// A tone that is on, off or left to the radio (an absent key).
fn tone_field(ui: &mut Ui, label: &str, salt: &str, value: &mut Option<bool>) {
    let l = ui.label(label);
    let text = match value {
        None => "The radio's own setting",
        Some(true) => "On",
        Some(false) => "Off",
    };
    let r = egui::ComboBox::from_id_salt(("general_tone", salt))
        .selected_text(text)
        .width(200.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, "The radio's own setting");
            ui.selectable_value(value, Some(true), "On");
            ui.selectable_value(value, Some(false), "Off");
        })
        .response;
    r.labelled_by(l.id);
    ui.end_row();
}

fn keyed(ui: &mut Ui, k: &mut kv::Keys, area_newer: bool) {
    let muted = theme::palette(ui).muted;
    let warn = theme::palette(ui).warn;
    group(ui, "Data services");
    if area_newer {
        ui.colored_label(
            warn,
            "The radio's settings area is from a newer version. Values set here are not written to it.",
        );
    }
    egui::Grid::new("general_data")
        .num_columns(2)
        .spacing([16.0, 9.0])
        .show(ui, |ui| {
            id_field(ui, "ARS server ID", "ars", 0, &mut k.ars_server);
            id_field(ui, "IP gateway ID", "gw", 0, &mut k.ip_gateway);
            id_field(ui, "APRS destination (DMR)", "aprs", 1, &mut k.aprs_dmr_dst);
        });
    ui.label(
        RichText::new("A DMR ID. Empty leaves the radio's own setting; 0 turns the first two off.\nThe APRS destination takes the radio's position. BrandMeister: your country code (MCC) and 999, such as 310999.")
            .size(13.0)
            .color(muted),
    );

    group(ui, "Tones");
    egui::Grid::new("general_tones")
        .num_columns(2)
        .spacing([16.0, 9.0])
        .show(ui, |ui| {
            tone_field(ui, "Call end tone", "end", &mut k.call_end_tone);
            tone_field(ui, "Transmit time-out warning", "tot", &mut k.tot_warn_tone);
            tone_field(ui, "Low battery tone", "bat", &mut k.battery_tone);
            tone_field(ui, "Transmit denied tone", "deny", &mut k.tx_deny_tone);
        });

    group(ui, "Signaling tones");
    ui.label(
        RichText::new("A tone chain of up to ten steps for the start and end of a transmission and the end of a reception. A frequency is a multiple of 10 Hz up to 3400 (0 is a pause), a length a multiple of 10 ms up to 900; a step of length 0 ends the chain.")
            .size(13.0)
            .color(muted),
    );
    for (i, title) in ["Start of transmission", "End of transmission", "End of reception"]
        .into_iter()
        .enumerate()
    {
        sig_event(ui, i, title, &mut k.sig[i]);
    }
}

fn output_combo(ui: &mut Ui, label: &str, salt: (usize, &str), air: bool, value: &mut u8) {
    let l = ui.label(label);
    let n = if air { OUTPUTS.len() } else { 3 };
    let r = egui::ComboBox::from_id_salt(("general_sig_out", salt))
        .selected_text(OUTPUTS[usize::from(*value).min(OUTPUTS.len() - 1)])
        .width(200.0)
        .show_ui(ui, |ui| {
            for (v, name) in OUTPUTS.iter().enumerate().take(n) {
                ui.selectable_value(value, v as u8, *name);
            }
        })
        .response;
    r.labelled_by(l.id);
}

/// The chain as a picture (pitch against time), its length and a button that plays it on the computer.
fn tone_preview(ui: &mut Ui, title: &str, r: &SigRecord) {
    let p = theme::palette(ui);
    let (steps, total, max) = (sound::steps(r), sound::total_ms(r), u32::from(kv::SIG_MS_MAX));
    ui.horizontal(|ui| {
        let state = sound::state(ui.ctx());
        let b = egui::Button::new("Play");
        let b = ui.add_enabled(!steps.is_empty() && state != sound::State::Playing, b);
        let b = b.accessible_name(format!("Play the {}", title.to_lowercase())).on_hover_text("Plays it on this computer");
        if b.on_disabled_hover_text("There is no step to play.").clicked() {
            sound::play(ui.ctx(), r);
        }
        if total == 0 {
            ui.label(RichText::new("No steps: the standard sound").color(p.muted));
        } else if total > max {
            ui.label(RichText::new(format!("Total {total} ms: the radio cuts it at {max} ms")).color(p.warn));
        } else {
            ui.label(RichText::new(format!("Total {total} ms of {max} ms")).color(p.muted));
        }
        if let sound::State::Failed(e) = state {
            ui.label(RichText::new(e).color(p.warn));
        }
    });
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(360.0, 40.0), egui::Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, format!("The {} as pitch over time, {total} ms", title.to_lowercase())));
    let paint = ui.painter().with_clip_rect(rect);
    paint.rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);
    let mut x = rect.left();
    for (hz, ms) in steps {
        let w = rect.width() * f32::from(ms) / max as f32;
        let h = if hz == 0 { 2.0 } else { (rect.height() * f32::from(hz) / f32::from(kv::SIG_HZ_MAX)).max(3.0) };
        let bar = egui::Rect::from_min_max(egui::pos2(x, rect.bottom() - h), egui::pos2((x + w - 1.0).max(x + 1.0), rect.bottom()));
        paint.rect_filled(bar, 1.0, if hz == 0 { p.muted } else { p.accent });
        x += w;
    }
}

fn sig_event(ui: &mut Ui, event: usize, title: &str, rec: &mut Option<SigRecord>) {
    ui.add_space(6.0);
    let mut set = rec.is_some();
    if ui.checkbox(&mut set, title).changed() {
        *rec = set.then(SigRecord::default);
    }
    let Some(r) = rec else { return };
    // The end of a reception has no on-air output (kv::sig_valid).
    let air = event != 2;
    ui.indent(("general_sig", event), |ui| {
        ui.horizontal(|ui| {
            output_combo(ui, "In DMR", (event, "dmr"), air, &mut r.dmr);
            output_combo(ui, "In FM", (event, "fm"), air, &mut r.fm);
        });
        tone_preview(ui, title, r);
        egui::Grid::new(("general_sig_steps", event))
            .num_columns(3)
            .spacing([12.0, 5.0])
            .show(ui, |ui| {
                ui.label("Step");
                ui.label("Hz");
                ui.label("ms");
                ui.end_row();
                for i in 0..kv::SIG_STEPS {
                    let l = ui.label(format!("{}", i + 1));
                    for (what, w) in [("Hz", 0), ("ms", 1)] {
                        let id = egui::Id::unique(("general_sig_step", event, i, w));
                        let cur = if w == 0 { r.hz[i] } else { r.ms[i] };
                        let (max, unit) = if w == 0 { (kv::SIG_HZ_MAX, kv::SIG_HZ_UNIT) } else { (kv::SIG_MS_MAX, 10) };
                        // given its width: a grid cell is only as wide as its heading at first, which cut "1400" to "14"
                        let (resp, v) = ui
                            .allocate_ui_with_layout(egui::vec2(78.0, 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                checked_text(ui, id, cur.to_string(), 70.0, |s| {
                                    s.trim().parse::<u16>().ok().filter(|v| *v <= max && v % unit == 0)
                                })
                            })
                            .inner;
                        resp.labelled_by(l.id);
                        let _ = what;
                        if let Some(v) = v {
                            if w == 0 {
                                r.hz[i] = v;
                            } else {
                                r.ms[i] = v;
                            }
                        }
                    }
                    ui.end_row();
                }
            });
    });
}


/// A unit ID field for a mode: empty is 0, which uses the radio's DMR ID; otherwise `1..=max`.
fn unit_field(ui: &mut Ui, label: &str, salt: &str, value: &mut u32, max: u32) {
    let l = ui.label(label);
    let id = egui::Id::unique(("general_unit", salt));
    let shown = if *value == 0 { String::new() } else { value.to_string() };
    let (r, v) = checked_text(ui, id, shown, 140.0, |s| {
        let t = s.trim();
        if t.is_empty() {
            Some(0u32)
        } else {
            t.parse::<u32>().ok().filter(|v| (1..=max).contains(v))
        }
    });
    r.labelled_by(l.id);
    if let Some(v) = v {
        *value = v;
    }
    ui.end_row();
}

/// The unit IDs of the P25 and NXDN modes (codeplug-settings.md, p25-codeplug.md 1, nxdn-codeplug.md 1).
fn unit_ids(ui: &mut Ui, s: &mut rfcps_core::modes::ModeSettings) {
    let muted = theme::palette(ui).muted;
    group(ui, "Unit IDs");
    let mut nxdn = u32::from(s.nxdn_unit_id);
    egui::Grid::new("general_units")
        .num_columns(2)
        .spacing([16.0, 9.0])
        .show(ui, |ui| {
            unit_field(ui, "P25 unit ID", "p25", &mut s.p25_unit_id, rfcps_core::modes::P25_UNIT_MAX);
            unit_field(ui, "NXDN unit ID", "nxdn", &mut nxdn, rfcps_core::modes::NXDN_UNIT_MAX);
        });
    s.nxdn_unit_id = nxdn as u16;
    ui.label(
        RichText::new("The radio's identity in that mode. Empty uses the radio's DMR ID (NXDN: 1 when that is above 65519).")
            .size(13.0)
            .color(muted),
    );
    ysf_callsign(ui, s);
}

/// The YSF callsign (ysf-codeplug.md 1): YSF names the radio by it, and without one the radio does not transmit on YSF.
/// The radio ID is not set here: every radio makes its own from its chip.
fn ysf_callsign(ui: &mut Ui, s: &mut rfcps_core::modes::ModeSettings) {
    let muted = theme::palette(ui).muted;
    group(ui, "YSF");
    egui::Grid::new("general_ysf").num_columns(2).spacing([16.0, 9.0]).show(ui, |ui| {
        let l = ui.label("YSF callsign");
        let (r, v) = checked_text(ui, egui::Id::unique(("general_ysf", "call")), s.ysf_callsign.clone(), 140.0, |t| {
            let t = t.trim().to_ascii_uppercase();
            rfcps_core::modes::ysf_callsign_ok(&t).then_some(t)
        });
        r.labelled_by(l.id);
        if let Some(v) = v {
            s.ysf_callsign = v;
        }
        ui.end_row();
    });
    ui.label(
        RichText::new("Up to 10 characters: letters, digits, - and /. Required for YSF transmit: empty, the radio does not transmit on YSF. The radio ID is not set here: every radio makes its own from its chip.")
            .size(13.0)
            .color(muted),
    );
}
