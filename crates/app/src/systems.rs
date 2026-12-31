// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! The Systems tab: the trunked systems channels share (channel-modes.md 7, p25-codeplug.md 3). A list on the left, and
//! for the selected system its identity, how the radio uses it, and its sites, control channels and channel plan. A
//! new system is listen only until the user turns the transmit side on.

use crate::theme;
use crate::widgets::{checked_text, fallback_combo, name_edit, parse_mhz};
use eframe::egui::{self, RichText, Ui};
use rfcps_core::modes::Fallback;
use rfcps_core::systems::{
    self as sys, AesKey, EntryBody, SysEntry, System, SystemFields, T3Key, T3System, TrafficKey, MAX_ENTRIES,
    MAX_SYSTEMS, SYSTEM_AES, SYSTEM_NXDN, SYSTEM_P25_TRUNK, SYSTEM_T3,
};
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

pub fn show(ui: &mut Ui, cp: &mut Codeplug, selected: &mut Option<u16>) {
    if selected.is_some_and(|n| cp.system(n).is_none()) {
        *selected = None;
    }
    if selected.is_none() {
        *selected = cp.systems.first().map(|s| s.number);
    }
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(230.0);
            let n_entries: usize = cp.systems.iter().map(|s| s.entries.len()).sum();
            let offered = crate::widgets::offered_types(ui);
            for (label, type_id) in [
                ("Add P25 trunked system", SYSTEM_P25_TRUNK),
                ("Add DMR Tier III system", SYSTEM_T3),
                ("Add NXDN conventional system", SYSTEM_NXDN),
                ("Add DMR AES-256 system", SYSTEM_AES),
            ]
            .into_iter()
            .filter(|(_, t)| offered.contains(t))
            {
                if ui.add_enabled(cp.systems.len() < MAX_SYSTEMS, egui::Button::new(label)).clicked() {
                    let mut s = System::new(type_id, &format!("System {}", cp.systems.len() + 1));
                    s.name.truncate(16);
                    cp.systems.push(s);
                    sys::number_systems(&mut cp.systems);
                    *selected = cp.systems.last().map(|s| s.number);
                }
            }
            for (label, type_id) in [("Recommended ham P25 system…", SYSTEM_P25_TRUNK), ("Recommended ham Tier III system…", SYSTEM_T3)]
                .into_iter()
                .filter(|(_, t)| offered.contains(t))
            {
                if ui.add_enabled(cp.systems.len() < MAX_SYSTEMS, egui::Button::new(label)).clicked() {
                    ui.data_mut(|d| d.insert_temp(egui::Id::unique("ham_draft"), HamDraft::new(type_id)));
                }
            }
            ham_dialog(ui, cp, selected);
            if offered.is_empty() {
                ui.label("This radio's firmware runs no mode that uses systems. Install a build with Tier III trunking, P25 trunking, NXDN or DMR AES encryption to add one.");
            }
            ui.label(format!("{} systems, {n_entries} of {MAX_ENTRIES} entries", cp.systems.len()));
            ui.separator();
            egui::ScrollArea::vertical().id_salt("system_list").show(ui, |ui| {
                for s in &cp.systems {
                    let mode = if s.transmits() { "" } else { ", listen only" };
                    ui.selectable_value(
                        selected,
                        Some(s.number),
                        format!("{}  {}  ({}{mode})", s.number, s.name, sys::type_name(s.type_id)),
                    );
                }
            });
        });
        ui.separator();
        ui.vertical(|ui| {
            let Some(number) = *selected else {
                ui.label("No systems. A system is what channels of a trunked mode share.");
                return;
            };
            egui::ScrollArea::vertical().id_salt("system_form").auto_shrink([false, false]).show(ui, |ui| {
                form(ui, cp, number, selected);
            });
        });
    });
}

/// A hex field of `digits` digits that may be empty (any); the value is applied only when the text is one.
fn opt_hex<T: Copy + TryFrom<u32> + Into<u32>>(
    ui: &mut Ui,
    id: egui::Id,
    value: &mut Option<T>,
    digits: usize,
    max: u32,
) -> egui::Response {
    let shown = value.map_or_else(String::new, |v| format!("{:0digits$X}", v.into()));
    let (r, v) = checked_text(ui, id, shown, 90.0, |s| {
        let t = s.trim();
        if t.is_empty() {
            Some(None)
        } else {
            u32::from_str_radix(t, 16).ok().filter(|v| *v <= max).and_then(|v| T::try_from(v).ok()).map(Some)
        }
    });
    if let Some(v) = v {
        *value = v;
    }
    r
}

/// A frequency in MHz; empty or 0 is "none" where `zero_ok`.
/// A box given its width. A grid cell is as wide as the widest thing its column held the frame before, which starts as
/// the column's heading, so a box without a width of its own is cut to the heading's.
fn boxed<R>(ui: &mut Ui, width: f32, f: impl FnOnce(&mut Ui) -> R) -> R {
    ui.allocate_ui_with_layout(egui::vec2(width + 8.0, 24.0), egui::Layout::left_to_right(egui::Align::Center), f).inner
}

/// The width of a box that shows `n` hexadecimal digits whole: the widest digit in the body font, times `n`, plus the
/// box's own padding and a caret's room. A fixed width fell short by a few digits at some font sizes.
fn hex_text_width(ui: &Ui, n: usize) -> f32 {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let widest = "0123456789ABCDEFabcdef"
        .chars()
        .map(|c| ui.painter().layout_no_wrap(c.to_string(), font.clone(), egui::Color32::WHITE).size().x)
        .fold(0.0_f32, f32::max);
    (widest * n as f32 + 2.0 * ui.spacing().button_padding.x + 6.0).ceil()
}

fn mhz_field(ui: &mut Ui, id: egui::Id, hz: &mut u32, zero_ok: bool) -> egui::Response {
    let shown = if *hz == 0 { String::new() } else { format!("{:.5}", f64::from(*hz) / 1e6) };
    let (r, v) = boxed(ui, 96.0, |ui| checked_text(ui, id, shown, 96.0, |s| {
        let t = s.trim();
        if t.is_empty() || t == "0" {
            zero_ok.then_some(0u32)
        } else {
            parse_mhz(t).and_then(|h| u32::try_from(h).ok())
        }
    }));
    if let Some(v) = v {
        *hz = v;
    }
    r
}

/// An unsigned number in `0..=max`.
fn num_field<T: Copy + TryFrom<u64> + Into<u64>>(ui: &mut Ui, id: egui::Id, value: &mut T, max: u64, w: f32) -> egui::Response {
    let (r, v) = boxed(ui, w, |ui| checked_text(ui, id, Into::<u64>::into(*value).to_string(), w, |s| {
        s.trim().parse::<u64>().ok().filter(|v| *v <= max).and_then(|v| T::try_from(v).ok())
    }));
    if let Some(v) = v {
        *value = v;
    }
    r
}

/// An optional byte: empty is "not known".
fn opt_byte(ui: &mut Ui, id: egui::Id, value: &mut Option<u8>, max: u8) -> egui::Response {
    let shown = value.map_or_else(String::new, |v| v.to_string());
    let (r, v) = checked_text(ui, id, shown, 60.0, |s| {
        let t = s.trim();
        if t.is_empty() {
            Some(None)
        } else {
            t.parse::<u8>().ok().filter(|v| *v <= max).map(Some)
        }
    });
    if let Some(v) = v {
        *value = v;
    }
    r
}

/// The scrambler keys of an NXDN conventional system (nxdn-codeplug.md 3): a key ID 0 to 63 and a seed 1 to 32767. The
/// seeds are shown only when asked, as secrets are.
fn traffic_keys(ui: &mut Ui, s: &mut System, number: u16) {
    let muted = theme::palette(ui).muted;
    group(ui, "Traffic keys");
    let show_id = egui::Id::unique(("sys_show_seeds", number));
    let mut show = ui.data(|d| d.get_temp::<bool>(show_id)).unwrap_or(false);
    ui.checkbox(&mut show, "Show scrambler seeds");
    ui.data_mut(|d| d.insert_temp(show_id, show));
    let mut remove = None;
    if !s.traffic_keys.is_empty() {
        egui::Grid::new(("sys_keys", number)).num_columns(3).spacing([14.0, 9.0]).show(ui, |ui| {
            ui.label("Key ID");
            ui.label("Scrambler seed");
            ui.label("");
            ui.end_row();
            for (i, k) in s.traffic_keys.iter_mut().enumerate() {
                let n = i + 1;
                num_field(ui, egui::Id::unique(("key_id", number, i)), &mut k.id, u64::from(sys::KEY_ID_MAX), 70.0)
                    .accessible_name(format!("Key ID, key {n}"));
                if show {
                    let id = egui::Id::unique(("key_seed", number, i));
                    let (r, v) = checked_text(ui, id, k.seed.to_string(), 90.0, |t| {
                        t.trim().parse::<u16>().ok().filter(|v| (1..=sys::SEED_MAX).contains(v))
                    });
                    r.accessible_name(format!("Scrambler seed, key {n}"));
                    if let Some(v) = v {
                        k.seed = v;
                    }
                } else {
                    ui.label("Set");
                }
                if ui.button("Remove").clicked() {
                    remove = Some(i);
                }
                ui.end_row();
            }
        });
    }
    if let Some(i) = remove {
        s.traffic_keys.remove(i);
    }
    let mut dup: Vec<u16> = Vec::new();
    for (i, k) in s.traffic_keys.iter().enumerate() {
        if s.traffic_keys[..i].iter().any(|o| o.id == k.id) && !dup.contains(&k.id) {
            dup.push(k.id);
        }
    }
    for id in dup {
        ui.label(RichText::new(format!("Key ID {id} is already used in this system.")).color(egui::Color32::from_rgb(200, 60, 60)));
    }
    let free = (0..=sys::KEY_ID_MAX).find(|id| !s.traffic_keys.iter().any(|k| k.id == *id));
    if ui.add_enabled(free.is_some() && s.traffic_keys.len() < 64, egui::Button::new("Add key")).clicked() {
        s.traffic_keys.push(TrafficKey { slot: None, id: free.unwrap_or(0), seed: 1, flags: 0 });
    }
    ui.label(
        RichText::new("A channel picks the key it transmits with from this list. The keys never leave the radio's settings area except in a saved image, which asks first.")
            .size(13.0)
            .color(muted),
    );
}

/// A new random AES-256 key from the operating system, or `None` when its random source fails (never a key made of
/// zeros or of anything predictable).
fn random_key() -> Option<[u8; sys::AES_KEY_BYTES]> {
    let mut k = [0u8; sys::AES_KEY_BYTES];
    getrandom::fill(&mut k).ok().map(|()| k)
}

/// The AES-256 keys of a DMR AES system (channel-modes.md 4): an eight-bit PI key ID and 64 hex digits each. The keys are
/// shown only when asked, as secrets are, and Generate fills one from the system's random source: a typed key tends to
/// be weak.
fn aes_keys(ui: &mut Ui, s: &mut System, number: u16) {
    let muted = theme::palette(ui).muted;
    group(ui, "Traffic keys");
    let show_id = egui::Id::unique(("sys_show_aes", number));
    let mut show = ui.data(|d| d.get_temp::<bool>(show_id)).unwrap_or(false);
    ui.checkbox(&mut show, "Show AES keys");
    ui.data_mut(|d| d.insert_temp(show_id, show));
    let mut remove = None;
    if !s.aes_keys.is_empty() {
        egui::Grid::new(("sys_aes_keys", number)).num_columns(4).spacing([14.0, 9.0]).show(ui, |ui| {
            ui.label("PI key ID");
            ui.label("AES-256 key");
            ui.label("");
            ui.label("");
            ui.end_row();
            for (i, k) in s.aes_keys.iter_mut().enumerate() {
                let n = i + 1;
                let mut id = k.id;
                num_field(ui, egui::Id::unique(("aes_id", number, i)), &mut id, 255, 70.0).accessible_name(format!("PI key ID, key {n}"));
                k.id = id;
                if show {
                    let fid = egui::Id::unique(("aes_key", number, i));
                    // the box is given its width (`boxed`), worked out from the font so the 64 digits show whole
                    let w = hex_text_width(ui, 64);
                    let (r, v) = boxed(ui, w, |ui| checked_text(ui, fid, sys::key_hex_32(&k.key), w, sys::parse_key_hex_32));
                    r.accessible_name(format!("AES-256 key, key {n}"));
                    if let Some(v) = v {
                        k.key = v;
                    }
                } else {
                    ui.label("Set");
                }
                if ui.button("Generate").on_hover_text("Fill the key with 64 random hexadecimal digits").clicked() {
                    if let Some(new) = random_key() {
                        k.key = new;
                    }
                }
                if ui.button("Remove").clicked() {
                    remove = Some(i);
                }
                ui.end_row();
            }
        });
    }
    if let Some(i) = remove {
        s.aes_keys.remove(i);
    }
    let mut dup: Vec<u8> = Vec::new();
    for (i, k) in s.aes_keys.iter().enumerate() {
        if s.aes_keys[..i].iter().any(|o| o.id == k.id) && !dup.contains(&k.id) {
            dup.push(k.id);
        }
    }
    for id in dup {
        ui.label(RichText::new(format!("PI key ID {id} is already used in this system.")).color(egui::Color32::from_rgb(200, 60, 60)));
    }
    let free = (0..=255u8).find(|id| !s.aes_keys.iter().any(|k| k.id == *id));
    if ui.add_enabled(free.is_some() && s.aes_keys.len() < 256, egui::Button::new("Add AES-256 key")).clicked() {
        if let Some(key) = random_key() {
            s.aes_keys.push(AesKey { slot: None, id: free.unwrap_or(0), key, flags: 0 });
        }
    }
    ui.label(
        RichText::new("A channel picks the key it transmits with, by its PI key ID, from this list. A new key starts random. The keys never leave the radio's settings area except in a saved image, which asks first. Zone sharing can include the system record; the AES keys stay local.")
            .size(13.0)
            .color(muted),
    );
}

/// What the recommended ham system dialog holds while it is open.
#[derive(Clone)]
struct HamDraft {
    type_id: u8,
    name: String,
    rx: String,
    tx: String,
    site: String,
}

impl HamDraft {
    fn new(type_id: u8) -> Self {
        Self { type_id, name: String::new(), rx: String::new(), tx: String::new(), site: String::new() }
    }
}

/// The recommended ham system (ham-trunking.md): its name, the control channel of the site the user uses and, for Tier
/// III, the site's number. The system is added with everything else set as recommended, ready to check.
fn ham_dialog(ui: &mut Ui, cp: &mut Codeplug, selected: &mut Option<u16>) {
    let id = egui::Id::unique("ham_draft");
    let Some(mut d) = ui.data(|x| x.get_temp::<HamDraft>(id)) else { return };
    let t3 = d.type_id == SYSTEM_T3;
    let title = if t3 { "Recommended ham Tier III system" } else { "Recommended ham P25 system" };
    let mut open = true;
    let mut done = false;
    egui::Window::new(title).open(&mut open).collapsible(false).resizable(false).show(ui.ctx(), |ui| {
        ui.set_min_width(520.0);
        ui.label("RadioFoundry recommends one identity and set of options for every ham system of this type, so a radio set up once works on any site. Enter the control channel of the site you use; the system is added with every setting shown, to check.");
        if t3 {
            ui.label("The frequencies and the site number come from the site's operator. Nearby sites have different numbers. One system covers every ham site: for more sites, add their control channels to it.");
        }
        egui::Grid::new("ham_form").num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
            let l = ui.label("Name for the new system");
            ui.add(egui::TextEdit::singleline(&mut d.name).hint_text(if t3 { "Ham Tier III" } else { "Ham P25" }).desired_width(200.0))
                .labelled_by(l.id);
            ui.end_row();
            let l = ui.label("Control channel RX (MHz)");
            ui.add(egui::TextEdit::singleline(&mut d.rx).desired_width(120.0)).labelled_by(l.id);
            ui.end_row();
            let l = ui.label("Control channel TX (MHz, blank: as RX)");
            ui.add(egui::TextEdit::singleline(&mut d.tx).desired_width(120.0)).labelled_by(l.id);
            ui.end_row();
            if t3 {
                let l = ui.label("Site number (0 to 1022)");
                ui.add(egui::TextEdit::singleline(&mut d.site).desired_width(80.0)).labelled_by(l.id);
                ui.end_row();
            }
        });
        let rx = parse_mhz(&d.rx).and_then(|h| u32::try_from(h).ok());
        let tx = if d.tx.trim().is_empty() { Some(0) } else { parse_mhz(&d.tx).and_then(|h| u32::try_from(h).ok()) };
        let site = if t3 { d.site.trim().parse::<u16>().ok().filter(|s| *s <= sys::HAM_T3_SITE_MAX) } else { Some(0) };
        let name_ok = d.name.chars().count() <= 16;
        let ok = rx.is_some() && tx.is_some() && site.is_some() && name_ok;
        if !ok {
            ui.label(RichText::new("Enter the control channel's RX frequency in MHz, a TX frequency or none, and for Tier III a site number from 0 to 1022; a name is at most 16 characters.").size(13.0));
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(ok, egui::Button::new("Add system")).clicked() {
                if let (Some(rx), Some(tx), Some(site)) = (rx, tx, site) {
                    if let Some(s) = sys::new_ham_system(d.type_id, d.name.trim(), rx, tx, site) {
                        cp.systems.push(s);
                        sys::number_systems(&mut cp.systems);
                        *selected = cp.systems.last().map(|s| s.number);
                    }
                }
                done = true;
            }
            if ui.button("Cancel").clicked() {
                done = true;
            }
        });
    });
    if done || !open {
        ui.data_mut(|x| x.remove::<HamDraft>(id));
    } else {
        ui.data_mut(|x| x.insert_temp(id, d));
    }
}

fn form(ui: &mut Ui, cp: &mut Codeplug, number: u16, selected: &mut Option<u16>) {
    let muted = theme::palette(ui).muted;
    let on_it = cp
        .channels
        .iter()
        .filter(|c| c.tagged.as_ref().is_some_and(|t| t.system != 0xFF && u16::from(t.system) + 1 == number))
        .count();
    let fallbacks = cp
        .systems
        .iter()
        .find(|s| s.number == number && trunked(s))
        .map_or_else(Vec::new, |s| cp.fallback_channels(&s.fallback));
    let Some(s) = cp.systems.iter_mut().find(|s| s.number == number) else { return };
    ui.label(RichText::new(format!("System {number}")).heading());

    group(ui, "System");
    egui::Grid::new(("sys_basic", number)).num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
        let l = ui.label("Name");
        name_edit(ui, &mut s.name, 16, 200.0).labelled_by(l.id);
        ui.end_row();
        ui.label("Type");
        ui.label(match s.type_id {
            SYSTEM_P25_TRUNK => "P25 trunked".to_string(),
            SYSTEM_T3 => "DMR Tier III".to_string(),
            SYSTEM_NXDN => "NXDN conventional".to_string(),
            SYSTEM_AES => "DMR AES-256".to_string(),
            t => format!("Type {t}"),
        });
        ui.end_row();
        let l = ui.label("Transmit side");
        // A network the radio never transmits on shows as listen only and cannot be changed; the choice made is kept,
        // and comes back if the identity is changed (as in the web editor). What is written has the flag off.
        let blocked = s.no_tx().is_some();
        let text = match (s.transmits(), matches!(&s.fields, SystemFields::P25Trunk(f) if f.no_reg)) {
            (false, _) => "Listen only",
            (true, _) if matches!(s.type_id, SYSTEM_T3 | SYSTEM_NXDN | SYSTEM_AES) => "Transmit",
            (true, false) => "Transmit and register",
            (true, true) => "Transmit without registering",
        };
        let mut choice = 0u8;
        let r = ui.add_enabled_ui(!blocked, |ui| {
            egui::ComboBox::from_id_salt(("sys_tx", number))
            .selected_text(text)
            .width(240.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut choice, 1, "Listen only");
                ui.selectable_value(
                    &mut choice,
                    2,
                    if matches!(s.type_id, SYSTEM_T3 | SYSTEM_NXDN | SYSTEM_AES) { "Transmit" } else { "Transmit and register" },
                );
                if s.type_id == SYSTEM_P25_TRUNK {
                    ui.selectable_value(&mut choice, 3, "Transmit without registering");
                }
            })
            .response
        })
        .inner;
        r.labelled_by(l.id);
        if choice != 0 {
            s.tx = choice != 1;
            if let SystemFields::P25Trunk(f) = &mut s.fields {
                f.no_reg = choice == 3;
            }
        }
        ui.end_row();
        let l = ui.label("This radio's ID on the system");
        let id = egui::Id::unique(("sys_own", number));
        let shown = if s.own_id == 0 { String::new() } else { s.own_id.to_string() };
        let (r, v) = checked_text(ui, id, shown, 140.0, |t| {
            let t = t.trim();
            if t.is_empty() {
                Some(0u32)
            } else {
                let max = if s.type_id == SYSTEM_NXDN { rfcps_core::modes::NXDN_UNIT_MAX } else { 0xFF_FFFE };
                t.parse::<u32>().ok().filter(|v| (1..=max).contains(v))
            }
        });
        r.labelled_by(l.id);
        if let Some(v) = v {
            s.own_id = v;
        }
        ui.end_row();
    });
    ui.label(
        RichText::new("Listen only: the radio never registers or transmits on the system, whatever a channel says. A new P25 trunked system is listen only; a new Tier III, NXDN or AES system can transmit, as in the web editor. An empty ID uses the radio's own.")
            .size(13.0)
            .color(muted),
    );

    if let SystemFields::P25Trunk(f) = &mut s.fields {
        group(ui, "Identity");
        egui::Grid::new(("sys_ident", number)).num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
            let l = ui.label("WACN");
            opt_hex(ui, egui::Id::unique(("sys_wacn", number)), &mut f.wacn, 5, 0xF_FFFF).labelled_by(l.id);
            ui.end_row();
            let l = ui.label("System ID");
            opt_hex(ui, egui::Id::unique(("sys_sysid", number)), &mut f.sysid, 3, 0xFFF).labelled_by(l.id);
            ui.end_row();
            let l = ui.label("Control channel NAC");
            opt_hex(ui, egui::Id::unique(("sys_ccnac", number)), &mut f.cc_nac, 3, 0xFFF).labelled_by(l.id);
            ui.end_row();
        });
        ui.label(RichText::new("Hex. Empty means any.").size(13.0).color(muted));
        // A network the radio never transmits on: the ID that matched, right under the fields that trigger it
        if let Some(n) = f.no_tx() {
            ui.label(RichText::new(n.note()).size(13.0).color(theme::palette(ui).bad));
        }

        group(ui, "Calls and roaming");
        egui::Grid::new(("sys_calls", number)).num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
            let l = ui.label("Skip encrypted calls");
            ui.checkbox(&mut f.skip_enc, "").labelled_by(l.id);
            ui.end_row();
            let l = ui.label("Hold on the voice channel (s)");
            num_field(ui, egui::Id::unique(("sys_hold", number)), &mut f.hold_s, 255, 70.0).labelled_by(l.id);
            ui.end_row();
            let l = ui.label("Use only the programmed channel plan");
            ui.checkbox(&mut f.plan_only, "").labelled_by(l.id);
            ui.end_row();
            let l = ui.label("Change site below (dBm)");
            let id = egui::Id::unique(("sys_roam", number));
            let (r, v) = checked_text(ui, id, f.roam_dbm.to_string(), 70.0, |t| t.trim().parse::<i8>().ok());
            r.labelled_by(l.id);
            if let Some(v) = v {
                f.roam_dbm = v;
            }
            ui.end_row();
        });
        ui.label(RichText::new("0 seconds goes back to the control channel at once. 0 dBm uses the radio's own threshold.").size(13.0).color(muted));

        group(ui, "Fallback");
        egui::Grid::new(("sys_fb", number)).num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
            let l = ui.label("Fallback channel");
            fallback_combo(ui, ("sys_fallback", number), 220.0, &mut s.fallback, "none", &fallbacks).labelled_by(l.id);
            ui.end_row();
        });
        ui.label(RichText::new("Saved for later: the radio doesn't use a fallback channel on P25 yet.").size(13.0).color(muted));
    }

    if let SystemFields::T3(f) = &mut s.fields {
        t3_form(ui, f, &mut s.fallback, &fallbacks, number);
    }
    if s.type_id == SYSTEM_P25_TRUNK {
        entries(ui, s, number);
    } else if s.type_id == SYSTEM_T3 {
        t3_channels(ui, s, number);
    }

    if let SystemFields::Aes { network } = &mut s.fields {
        group(ui, "Identity");
        egui::Grid::new(("sys_aes_net", number)).num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
            let l = ui.label("Network ID");
            num_field(ui, egui::Id::unique(("sys_aes_network", number)), network, 255, 70.0).labelled_by(l.id);
            ui.end_row();
        });
        ui.label(RichText::new("0 to 255. Two AES systems with the same network ID are the same system.").size(13.0).color(muted));
    }
    if s.type_id == SYSTEM_NXDN {
        traffic_keys(ui, s, number);
    } else if s.type_id == SYSTEM_AES {
        aes_keys(ui, s, number);
    }

    group(ui, "Secret");
    if s.type_id == SYSTEM_T3 {
        let l = ui.label("Authenticates (needs its key)");
        ui.checkbox(&mut s.needs_key, "").labelled_by(l.id);
        key_section(ui, s, number);
    } else if s.secret.is_some() || s.needs_key {
        ui.label(if s.secret.is_some() {
            "This system has a secret. It is kept as it is and never shown here."
        } else {
            "This system needs a secret but has none."
        });
        if s.secret.is_some() && ui.button("Remove the secret").clicked() {
            s.secret = None;
        }
    } else {
        ui.label(
            RichText::new(if s.type_id == SYSTEM_NXDN {
                "No secret. The scrambler keys are the traffic keys above."
            } else if s.type_id == SYSTEM_AES {
                "No secret. The AES keys are the traffic keys above."
            } else {
                "No secret. P25 trunked systems don't use one yet."
            })
            .color(muted),
        );
    }

    if trunked(s) || matches!(s.type_id, SYSTEM_NXDN | SYSTEM_AES) {
        sharing_group(ui, s, number);
    }

    group(ui, "Delete");
    let confirm = egui::Id::unique(("sys_delete", number));
    let asking = ui.data(|d| d.get_temp::<bool>(confirm)).unwrap_or(false);
    if asking {
        ui.label(if on_it > 0 {
            if on_it == 1 {
                "Delete this system? 1 channel on it becomes a plain receive-only DMR channel.".to_string()
            } else {
                format!("Delete this system? {on_it} channels on it become plain receive-only DMR channels.")
            }
        } else {
            "Delete this system?".to_string()
        });
        ui.horizontal(|ui| {
            if ui.button("Yes, delete it").clicked() {
                ui.data_mut(|d| d.remove::<bool>(confirm));
                cp.remove_system(number);
                *selected = None;
            } else if ui.button("Cancel").clicked() {
                ui.data_mut(|d| d.remove::<bool>(confirm));
            }
        });
    } else if ui.button("Delete system…").clicked() {
        ui.data_mut(|d| d.insert_temp(confirm, true));
    }
}

/// Whether the radio goes from channel to channel on the system: it then has a fallback and a key of its own.
fn trunked(s: &System) -> bool {
    matches!(s.type_id, SYSTEM_P25_TRUNK | SYSTEM_T3)
}

/// What goes along when a zone or channel on the system is shared over the air (channel-modes.md 7.1). A level this
/// editor doesn't know is shown and kept.
fn sharing_group(ui: &mut Ui, s: &mut System, number: u16) {
    let levels = [
        (sys::SHARE_OFF, "Off".to_string()),
        (sys::SHARE_IDENTITY, "Identity only".to_string()),
        (sys::SHARE_WHOLE, if trunked(s) { "Whole system with key" } else { "Whole system" }.to_string()),
    ];
    group(ui, "Wireless zone/channel sharing");
    egui::Grid::new(("sys_sharing", number)).num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
        let shown = levels.iter().find(|(v, _)| *v == s.sharing).map_or_else(|| format!("Unknown ({})", s.sharing), |(_, n)| n.clone());
        combo(ui, ("sys_share", number), "What to send", &shown, &mut s.sharing, &levels);
    });
    let keys = match s.type_id {
        SYSTEM_NXDN => "The scrambler keys are never sent.",
        SYSTEM_AES => "The AES keys are never sent.",
        _ => "The key is sent only with \"Whole system with key\", and only if keys are turned on for that share.",
    };
    ui.label(
        RichText::new(format!("What goes along when you share a zone or channel that uses this system. With the identity only, the other radio must have the system already. {keys}"))
            .size(13.0)
            .color(theme::palette(ui).muted),
    );
}

/// Sites, control channels and the channel plan of a P25 trunked system.
fn entries(ui: &mut Ui, s: &mut System, number: u16) {
    let muted = theme::palette(ui).muted;
    let at_limit = s.entries.len() >= MAX_ENTRIES;
    let mut remove: Option<usize> = None;
    let mut swap: Option<(usize, usize)> = None;
    // On a system the radio never transmits on, the columns only a transmitter reads are left out of the tables;
    // their values stay in the rows and are saved as they were
    let hide_tx = s.no_tx().is_some();

    group(ui, "Sites");
    egui::Grid::new(("sys_sites", number)).num_columns(4).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label("Site");
        ui.label("RFSS");
        ui.label("Site ID");
        ui.label("");
        ui.end_row();
        for (i, e) in s.entries.iter_mut().enumerate() {
            let SysEntry { group, body: EntryBody::P25Site { rfss, site }, .. } = e else { continue };
            let site_no = *group;
            num_field(ui, egui::Id::unique(("site_no", number, i)), group, 254, 60.0).accessible_name(format!("Site {site_no}"));
            opt_byte(ui, egui::Id::unique(("site_rfss", number, i)), rfss, 254).accessible_name(format!("RFSS, site {group}"));
            opt_byte(ui, egui::Id::unique(("site_id", number, i)), site, 254).accessible_name(format!("Site ID, site {group}"));
            if ui.small_button("Remove").clicked() {
                remove = Some(i);
            }
            ui.end_row();
        }
    });
    if ui.add_enabled(!at_limit, egui::Button::new("Add site")).clicked() {
        let next = s.entries.iter().filter(|e| e.cls == 1).map(|e| e.group).max().map_or(0, |m| m.saturating_add(1).min(254));
        s.entries.push(SysEntry { cls: 1, group: next, control: false, flags: 0, body: EntryBody::P25Site { rfss: None, site: None }, raw: Vec::new() });
    }
    ui.label(RichText::new("The site number is for the list; RFSS and site ID are for display and roaming. Empty means not known.").size(13.0).color(muted));

    group(ui, "Control channels");
    let ctl_hint = if hide_tx {
        "In the order tried: the first is the primary. The TX frequencies are not shown: the radio never transmits on this system."
    } else {
        "In the order tried: the first is the primary. The TX frequency is empty when it comes from the plan's transmit offset."
    };
    ui.label(RichText::new(ctl_hint).size(13.0).color(muted));
    let ctl: Vec<usize> = s.entries.iter().enumerate().filter(|(_, e)| e.cls == 0 && e.control).map(|(i, _)| i).collect();
    egui::Grid::new(("sys_ctl", number)).num_columns(if hide_tx { 6 } else { 7 }).spacing([12.0, 6.0]).show(ui, |ui| {
        for t in ["#", "Site", "RX MHz", "TX MHz", "Identifier", "Channel", "", ""] {
            if !(hide_tx && t == "TX MHz") {
                ui.label(t);
            }
        }
        ui.end_row();
        for (k, &i) in ctl.iter().enumerate() {
            let e = &mut s.entries[i];
            let SysEntry { group, body: EntryBody::P25Control { iden, chan_no, rx_hz, tx_hz }, .. } = e else { continue };
            let l = ui.label(format!("{}", k + 1));
            num_field(ui, egui::Id::unique(("ctl_site", number, i)), group, 254, 50.0).labelled_by(l.id);
            mhz_field(ui, egui::Id::unique(("ctl_rx", number, i)), rx_hz, false).accessible_name(format!("RX MHz, control channel {}", k + 1));
            if !hide_tx {
                mhz_field(ui, egui::Id::unique(("ctl_tx", number, i)), tx_hz, true).accessible_name(format!("TX MHz, control channel {}", k + 1));
            }
            num_field(ui, egui::Id::unique(("ctl_iden", number, i)), iden, 15, 50.0).accessible_name(format!("Identifier, control channel {}", k + 1));
            num_field(ui, egui::Id::unique(("ctl_chan", number, i)), chan_no, 4095, 60.0).accessible_name(format!("Channel, control channel {}", k + 1));
            ui.horizontal(|ui| {
                if ui.small_button("Up").clicked() && k > 0 {
                    swap = Some((i, ctl[k - 1]));
                }
                if ui.small_button("Down").clicked() && k + 1 < ctl.len() {
                    swap = Some((i, ctl[k + 1]));
                }
            });
            if ui.small_button("Remove").clicked() {
                remove = Some(i);
            }
            ui.end_row();
        }
    });
    if ui.add_enabled(!at_limit, egui::Button::new("Add control channel")).clicked() {
        let site = s.entries.iter().rev().find(|e| e.cls == 0).map_or(0, |e| e.group);
        s.entries.push(SysEntry { cls: 0, group: site, control: true, flags: 0, body: EntryBody::P25Control { iden: 0, chan_no: 0, rx_hz: 0, tx_hz: 0 }, raw: Vec::new() });
    }

    group(ui, "Channel plan");
    ui.label(RichText::new("One row per channel identifier. An identifier not programmed here is learned from the control channel.").size(13.0).color(muted));
    egui::Grid::new(("sys_plan", number)).num_columns(if hide_tx { 7 } else { 8 }).spacing([12.0, 6.0]).show(ui, |ui| {
        for t in ["Identifier", "Base MHz", "Spacing Hz", "TX offset Hz", "Bandwidth Hz", "TDMA", "Slots", ""] {
            if !(hide_tx && t == "TX offset Hz") {
                ui.label(t);
            }
        }
        ui.end_row();
        for (i, e) in s.entries.iter_mut().enumerate() {
            let SysEntry { group, body: EntryBody::P25Plan { base_hz, spacing_hz, tx_offset_hz, bw_hz, tdma, slots }, .. } = e else { continue };
            num_field(ui, egui::Id::unique(("plan_id", number, i)), group, 15, 50.0).accessible_name(format!("Identifier, plan row {}", i + 1));
            mhz_field(ui, egui::Id::unique(("plan_base", number, i)), base_hz, false).accessible_name(format!("Base MHz, identifier {group}"));
            num_field(ui, egui::Id::unique(("plan_sp", number, i)), spacing_hz, 1_000_000, 80.0).accessible_name(format!("Spacing Hz, identifier {group}"));
            if !hide_tx {
                let id = egui::Id::unique(("plan_off", number, i));
                let (r, v) = boxed(ui, 100.0, |ui| checked_text(ui, id, tx_offset_hz.to_string(), 100.0, |t| t.trim().parse::<i32>().ok()));
                let _ = r.accessible_name(format!("TX offset Hz, identifier {group}"));
                if let Some(v) = v {
                    *tx_offset_hz = v;
                }
            }
            num_field(ui, egui::Id::unique(("plan_bw", number, i)), bw_hz, 1_000_000, 80.0).accessible_name(format!("Bandwidth Hz, identifier {group}"));
            ui.checkbox(tdma, "").accessible_name(format!("TDMA, identifier {group}"));
            ui.add_enabled_ui(*tdma, |ui| {
                let mut v = *slots;
                num_field(ui, egui::Id::unique(("plan_slots", number, i)), &mut v, 8, 40.0).accessible_name(format!("Slots, identifier {group}"));
                if (1..=8).contains(&v) {
                    *slots = v;
                }
            });
            if ui.small_button("Remove").clicked() {
                remove = Some(i);
            }
            ui.end_row();
        }
    });
    if ui.add_enabled(!at_limit, egui::Button::new("Add plan row")).clicked() {
        let next = s.entries.iter().filter(|e| e.cls == 2).map(|e| e.group).max().map_or(0, |m| m.saturating_add(1).min(15));
        s.entries.push(SysEntry {
            cls: 2,
            group: next,
            control: false,
            flags: 0,
            body: EntryBody::P25Plan { base_hz: 0, spacing_hz: 12_500, tx_offset_hz: 0, bw_hz: 12_500, tdma: false, slots: 2 },
            raw: Vec::new(),
        });
    }

    if let Some((a, b)) = swap {
        s.entries.swap(a, b);
    }
    if let Some(i) = remove {
        s.entries.remove(i);
    }
}

const MODELS: [&str; 4] = ["Tiny", "Small", "Large", "Huge"];
const SEPARATIONS: [&str; 8] = ["5 kHz", "6.25 kHz", "10 kHz", "12.5 kHz", "15 kHz", "20 kHz", "25 kHz", "30 kHz"];

fn combo<T: PartialEq + Copy>(ui: &mut Ui, salt: (&str, u16), label: &str, shown: &str, value: &mut T, items: &[(T, String)]) {
    let l = ui.label(label);
    egui::ComboBox::from_id_salt(salt)
        .selected_text(shown)
        .width(200.0)
        .show_ui(ui, |ui| {
            for (v, name) in items {
                ui.selectable_value(value, *v, name);
            }
        })
        .response
        .labelled_by(l.id);
    ui.end_row();
}

fn check(ui: &mut Ui, label: &str, value: &mut bool) {
    let l = ui.label(label);
    ui.checkbox(value, "").labelled_by(l.id);
    ui.end_row();
}

/// A DMR Tier III system's fields (dmr-trunking-codeplug.md 1).
fn t3_form(ui: &mut Ui, f: &mut T3System, fallback: &mut Fallback, fallbacks: &[(Fallback, String)], number: u16) {
    let muted = theme::palette(ui).muted;
    group(ui, "Network");
    egui::Grid::new(("t3_net", number)).num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
        let items: Vec<(u8, String)> = MODELS.iter().enumerate().map(|(i, n)| (i as u8, (*n).to_string())).collect();
        combo(ui, ("t3_model", number), "Network model", MODELS[usize::from(f.model & 3)], &mut f.model, &items);
        let l = ui.label("NET");
        let max = sys::net_max(f.model);
        num_field(ui, egui::Id::unique(("t3_netno", number)), &mut f.net, u64::from(max), 80.0).labelled_by(l.id);
        ui.end_row();
        let items = [(false, "A".to_string()), (true, "B".to_string())];
        combo(ui, ("t3_cat", number), "Category", if f.category_b { "B" } else { "A" }, &mut f.category_b, &items);
        let items: Vec<(u8, String)> = (0..16u8).map(|n| (n, n.to_string())).collect();
        combo(ui, ("t3_cc", number), "Color code", &f.color_code.to_string(), &mut f.color_code, &items);
        check(ui, "Learn the system from the air", &mut f.learn_system);
    });
    ui.label(RichText::new(format!("NET goes up to {} in this network model.", sys::net_max(f.model))).size(13.0).color(muted));

    group(ui, "Radio");
    egui::Grid::new(("t3_radio", number)).num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
        check(ui, "Register with the talkgroups", &mut f.register_talkgroups);
        check(ui, "IP gateway", &mut f.ip_gateway);
        let items: Vec<(u8, String)> =
            (0..8u8).map(|n| (n, if n == 0 { "Off".to_string() } else { format!("1:{}", 1u32 << n) })).collect();
        let shown = if f.power_save == 0 { "Off".to_string() } else { format!("1:{}", 1u32 << f.power_save) };
        combo(ui, ("t3_ps", number), "Power save", &shown, &mut f.power_save, &items);
    });

    group(ui, "Calls");
    egui::Grid::new(("t3_calls", number)).num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
        check(ui, "Follow all-calls", &mut f.all_calls);
        check(ui, "Follow emergency calls on any talkgroup", &mut f.emergency_any);
        check(ui, "Follow every talkgroup", &mut f.follow_all);
        check(ui, "Follow private calls", &mut f.private_calls);
    });

    group(ui, "Roaming");
    egui::Grid::new(("t3_roam", number)).num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
        check(ui, "No roaming", &mut f.no_roaming);
        let l = ui.label("Change site below (dBm)");
        let id = egui::Id::unique(("t3_leave", number));
        let (r, v) = checked_text(ui, id, f.leave_dbm.to_string(), 70.0, |t| t.trim().parse::<i8>().ok());
        r.labelled_by(l.id);
        if let Some(v) = v {
            f.leave_dbm = v;
        }
        ui.end_row();
    });
    ui.label(RichText::new("Sites the radio may use (empty: any). A site value goes up to the number the network model allows.").size(13.0).color(muted));
    let smax = sys::site_max(f.model);
    let mut remove = None;
    for (i, v) in f.sites.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            let l = ui.label(format!("Site {}", i + 1));
            num_field(ui, egui::Id::unique(("t3_site", number, i)), v, u64::from(smax), 80.0).labelled_by(l.id);
            if ui.small_button("Remove").clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        f.sites.remove(i);
    }
    if ui.add_enabled(f.sites.len() < sys::T3_SITES, egui::Button::new("Add site value")).clicked() {
        f.sites.push(0);
    }

    group(ui, "Fallback");
    egui::Grid::new(("t3_fb", number)).num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
        let l = ui.label("Fallback channel");
        fallback_combo(ui, ("t3_fallback", number), 220.0, fallback, "none", fallbacks).labelled_by(l.id);
        ui.end_row();
        let l = ui.label("Search time before fallback (s)");
        num_field(ui, egui::Id::unique(("t3_hold", number)), &mut f.fallback_hold, 255, 70.0).labelled_by(l.id);
        ui.end_row();
    });
    ui.label(
        RichText::new("When the radio can't find the system for this long (0: 30 seconds), it goes to the fallback channel and works there as usual. It keeps looking for the system and returns when it finds it.")
            .size(13.0)
            .color(muted),
    );

    group(ui, "Commands from the network");
    egui::Grid::new(("t3_cmd", number)).num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
        check(ui, "Accept Ambient Listening", &mut f.accept_als);
        check(ui, "Accept a kill", &mut f.accept_kill);
        check(ui, "Accept a stun", &mut f.accept_stun);
    });

    group(ui, "Fixed channel plan");
    egui::Grid::new(("t3_plan", number)).num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
        let l = ui.label("First channel's transmit MHz");
        mhz_field(ui, egui::Id::unique(("t3_pbase", number)), &mut f.plan_base_hz, true).labelled_by(l.id);
        ui.end_row();
        let l = ui.label("First channel's LCN");
        num_field(ui, egui::Id::unique(("t3_plcn", number)), &mut f.plan_first_lcn, u64::from(sys::T3_LCN), 80.0).labelled_by(l.id);
        ui.end_row();
        let items: Vec<(u8, String)> = SEPARATIONS.iter().enumerate().map(|(i, n)| (i as u8, (*n).to_string())).collect();
        combo(ui, ("t3_psep", number), "Separation", SEPARATIONS[usize::from(f.plan_sep & 7)], &mut f.plan_sep, &items);
        let l = ui.label("Duplex split MHz");
        mhz_field(ui, egui::Id::unique(("t3_psplit", number)), &mut f.plan_split_hz, true).labelled_by(l.id);
        ui.end_row();
        check(ui, "Transmit below receive", &mut f.plan_tx_low);
        check(ui, "Don't learn channels from the control channel", &mut f.plan_no_learn);
    });
    ui.label(RichText::new("A base frequency of 0 means no fixed plan.").size(13.0).color(muted));
}

/// A Tier III system's channels: the LCN, the frequencies, a color code and whether it is a control channel. The
/// control channels are tried in the order listed.
fn t3_channels(ui: &mut Ui, s: &mut System, number: u16) {
    let muted = theme::palette(ui).muted;
    let at_limit = s.entries.len() >= MAX_ENTRIES;
    let mut remove: Option<usize> = None;
    let mut swap: Option<(usize, usize)> = None;
    group(ui, "Channels");
    ui.label(RichText::new("The control channels are hunted in the order listed; the system uses the first 4 of its first 8 channels.").size(13.0).color(muted));
    let idx: Vec<usize> = s.entries.iter().enumerate().filter(|(_, e)| matches!(e.body, EntryBody::T3Channel { .. })).map(|(i, _)| i).collect();
    egui::Grid::new(("t3_chans", number)).num_columns(8).spacing([12.0, 6.0]).show(ui, |ui| {
        for t in ["#", "Control", "LCN", "RX MHz", "TX MHz", "Color code", "", ""] {
            ui.label(t);
        }
        ui.end_row();
        for (k, &i) in idx.iter().enumerate() {
            let e = &mut s.entries[i];
            let SysEntry { control, body: EntryBody::T3Channel { lcn, rx_hz, tx_hz, cc }, .. } = e else { continue };
            let l = ui.label(format!("{}", k + 1));
            ui.checkbox(control, "").labelled_by(l.id);
            num_field(ui, egui::Id::unique(("t3c_lcn", number, i)), lcn, u64::from(sys::T3_LCN), 60.0).accessible_name(format!("LCN, channel {}", k + 1));
            mhz_field(ui, egui::Id::unique(("t3c_rx", number, i)), rx_hz, false).accessible_name(format!("RX MHz, channel {}", k + 1));
            mhz_field(ui, egui::Id::unique(("t3c_tx", number, i)), tx_hz, true).accessible_name(format!("TX MHz, channel {}", k + 1));
            let shown = cc.map_or("System's".to_string(), |c| c.to_string());
            let cc_combo = egui::ComboBox::from_id_salt(("t3c_cc", number, i))
                .selected_text(shown)
                .width(90.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(cc, None, "System's");
                    for n in 0..16u8 {
                        ui.selectable_value(cc, Some(n), n.to_string());
                    }
                });
            cc_combo.response.accessible_name(format!("Color code, channel {}", k + 1));
            ui.horizontal(|ui| {
                if ui.small_button("Up").clicked() && k > 0 {
                    swap = Some((i, idx[k - 1]));
                }
                if ui.small_button("Down").clicked() && k + 1 < idx.len() {
                    swap = Some((i, idx[k + 1]));
                }
            });
            if ui.small_button("Remove").clicked() {
                remove = Some(i);
            }
            ui.end_row();
        }
    });
    if ui.add_enabled(!at_limit, egui::Button::new("Add channel")).clicked() {
        s.entries.push(SysEntry {
            cls: 0,
            group: 0xFF,
            control: true,
            flags: 0,
            body: EntryBody::T3Channel { lcn: 1, rx_hz: 0, tx_hz: 0, cc: None },
            raw: Vec::new(),
        });
    }
    if let Some((a, b)) = swap {
        s.entries.swap(a, b);
    }
    if let Some(i) = remove {
        s.entries.remove(i);
    }
}

/// The key: shown only as set or not set until the user asks (channel-modes.md 8). A key typed in is masked.
fn key_section(ui: &mut Ui, s: &mut System, number: u16) {
    let muted = theme::palette(ui).muted;
    let reveal_id = egui::Id::unique(("t3_reveal", number));
    // A key shown for one system is hidden again when another is selected.
    let last_id = egui::Id::unique("t3_reveal_for");
    if ui.data(|d| d.get_temp::<u16>(last_id)) != Some(number) {
        ui.data_mut(|d| {
            d.insert_temp(last_id, number);
            d.insert_temp(reveal_id, false);
        });
    }
    let revealed = ui.data(|d| d.get_temp::<bool>(reveal_id)).unwrap_or(false);
    let key = s.secret.as_deref().and_then(sys::decode_t3_key);
    match (&s.secret, &key) {
        (None, _) => {
            ui.label(RichText::new("No key.").color(muted));
        }
        (Some(_), None) => {
            ui.label("The stored secret is shorter than 16 octets: it is not a key.");
        }
        (Some(_), Some(k)) => {
            ui.label("A key is set. It is not shown unless you ask.");
            ui.horizontal(|ui| {
                if ui.button(if revealed { "Hide key" } else { "Show key" }).clicked() {
                    ui.data_mut(|d| d.insert_temp(reveal_id, !revealed));
                }
                if ui.button("Remove the key").clicked() {
                    s.secret = None;
                }
            });
            if revealed {
                ui.monospace(format!("Key  {}", sys::key_hex(&k.key)));
                ui.monospace(format!("PSN  {}", if k.psn == 0 { "none".to_string() } else { k.psn.to_string() }));
            }
        }
    }
    // Setting a key: 32 hex digits and an optional PSN, applied with the button.
    let hex_id = egui::Id::unique(("t3_key_hex", number));
    let psn_id = egui::Id::unique(("t3_key_psn", number));
    let mut hex: String = ui.data(|d| d.get_temp(hex_id)).unwrap_or_default();
    let mut psn: String = ui.data(|d| d.get_temp(psn_id)).unwrap_or_default();
    egui::Grid::new(("t3_keyset", number)).num_columns(2).spacing([14.0, 9.0]).show(ui, |ui| {
        let l = ui.label("New key (32 hex digits)");
        ui.add(egui::TextEdit::singleline(&mut hex).password(true).desired_width(300.0)).labelled_by(l.id);
        ui.end_row();
        let l = ui.label("PSN (empty for none)");
        ui.add(egui::TextEdit::singleline(&mut psn).desired_width(100.0)).labelled_by(l.id);
        ui.end_row();
    });
    let parsed = sys::parse_key_hex(&hex);
    let psn_v: Option<u32> = if psn.trim().is_empty() { Some(0) } else { psn.trim().parse::<u32>().ok().filter(|v| *v <= 0xFF_FFFF) };
    ui.horizontal(|ui| {
        let ok = parsed.is_some() && psn_v.is_some();
        if ui.add_enabled(ok, egui::Button::new("Set the key")).clicked() {
            if let (Some(k), Some(p)) = (parsed, psn_v) {
                s.secret = Some(sys::encode_t3_key(&T3Key { key: k, psn: p }, s.secret.as_deref()));
                hex.clear();
                psn.clear();
            }
        }
        if !hex.is_empty() && parsed.is_none() {
            ui.label(RichText::new("32 hex digits").color(theme::palette(ui).warn));
        }
        if psn_v.is_none() {
            ui.label(RichText::new("The PSN is a number up to 16777215").color(theme::palette(ui).warn));
        }
    });
    ui.data_mut(|d| {
        d.insert_temp(hex_id, hex);
        d.insert_temp(psn_id, psn);
    });
}
