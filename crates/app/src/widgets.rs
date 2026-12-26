// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! Small editing widgets shared by the tables.

use eframe::egui::{self, Color32, Response, Stroke, Ui};
use rfcps_core::modes::Fallback;

/// The channel kinds and system types the connected radio runs, plus those the codeplug already has (the web editor's
/// rule): published once a frame by the app, read by the pickers that offer a mode.
#[derive(Clone)]
struct Offered {
    kinds: Vec<u8>,
    types: Vec<u8>,
}

fn offered_id() -> egui::Id {
    egui::Id::unique("offered-modes")
}

/// Publishes what the pickers offer for this codeplug and the features of the radio it came from (`None`: all).
pub fn publish_offered(ctx: &egui::Context, cp: &rfcps_core::Codeplug, features: Option<&[String]>) {
    let o = Offered {
        kinds: rfcps_core::modes::offered_kinds(cp, features),
        types: rfcps_core::modes::offered_types(cp, features),
    };
    ctx.data_mut(|d| d.insert_temp(offered_id(), o));
}

/// The kinds a channel's mode picker offers besides FM and DMR; every kind until the app publishes.
pub fn offered_kinds(ui: &Ui) -> Vec<u8> {
    ui.data(|d| d.get_temp::<Offered>(offered_id())).map_or_else(|| rfcps_core::modes::EDITABLE_KINDS.to_vec(), |o| o.kinds)
}

/// The system types the Systems tab offers to add; every type until the app publishes.
pub fn offered_types(ui: &Ui) -> Vec<u8> {
    ui.data(|d| d.get_temp::<Offered>(offered_id())).map_or_else(|| vec![3, 1, 4, 5], |o| o.types)
}

/// How wide a text is on one line.
pub fn text_width(ui: &Ui, text: &str) -> f32 {
    let text = egui::WidgetText::from(text);
    text.into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body).size().x
}

/// A text on one line, cut short where it is wider than `room` (the pointer on it then shows all of it).
pub fn cut_label(ui: &mut Ui, text: &str, room: f32) -> Response {
    let width = text_width(ui, text);
    if width <= room {
        return ui.label(text);
    }
    ui.add_sized([room, ui.spacing().interact_size.y], egui::Label::new(text).truncate())
}

/// A frequency in MHz as typed text, so a drag of the mouse can't change it. Returns the new frequency (Hz, on a
/// 10 Hz grid) when the typed text is a frequency below 1000 MHz; other text is outlined in red and not applied.
pub fn freq_edit(ui: &mut Ui, id: egui::Id, hz: u64, enabled: bool) -> (Response, Option<u64>) {
    let shown = format!("{:.5}", hz as f64 / 1e6);
    ui.add_enabled_ui(enabled, |ui| checked_text(ui, id, shown, 86.0, parse_mhz))
        .inner
}

/// A channel's TX frequency field. A TX frequency typed in a receive-only band (air band, broadcast FM) is refused
/// while the RX is outside one, as in the web editor: the radio never transmits there, so the channel keeps its TX
/// frequency. TX on an RX in such a band (TX follows RX there) and a TX left as it is are taken.
pub fn tx_freq_edit(ui: &mut Ui, id: egui::Id, hz: u64, rx_hz: u64, enabled: bool) -> (Response, Option<u64>) {
    use rfcps_core::freqs::listen_band;
    let shown = format!("{:.5}", hz as f64 / 1e6);
    ui.add_enabled_ui(enabled, |ui| {
        checked_text(ui, id, shown, 86.0, |s| {
            parse_mhz(s).filter(|h| !(listen_band(*h).is_some() && listen_band(rx_hz).is_none() && *h != hz))
        })
    })
    .inner
}

/// Why the TX frequency being typed in the field `id` is refused, while it is typed: a frequency in a receive-only band
/// when the RX is outside one (the same rule `tx_freq_edit` applies), worded as the web editor does.
pub fn tx_refusal(ui: &Ui, id: egui::Id, hz: u64, rx_hz: u64) -> Option<String> {
    use rfcps_core::freqs::listen_band;
    if !ui.memory(|m| m.has_focus(id)) {
        return None;
    }
    let typed: String = ui.data(|d| d.get_temp(id))?;
    let h = parse_mhz(&typed)?;
    (listen_band(h).is_some() && listen_band(rx_hz).is_none() && h != hz)
        .then(|| format!("{:.3} MHz is not a supported transmit frequency.", h as f64 / 1e6))
}

pub use rfcps_core::freqs::parse_mhz;

/// Runs a file chooser on its own thread and sends back the paths picked (none: cancelled). The window stays alive
/// meanwhile: it keeps drawing and answers the desktop, which would otherwise offer "Force Quit" after a few seconds of
/// a chooser that blocks it. The window is repainted when the answer arrives.
pub fn spawn_dialog(
    ctx: egui::Context,
    run: impl FnOnce(rfd::FileDialog) -> Vec<std::path::PathBuf> + Send + 'static,
) -> std::sync::mpsc::Receiver<Vec<std::path::PathBuf>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let paths = run(rfd::FileDialog::new());
        let _ = tx.send(paths);
        ctx.request_repaint();
    });
    rx
}

/// The list of a trunked system's or channel's fallback: `none` first, then the channels it may name
/// (`Codeplug::fallback_channels`).
pub fn fallback_combo(ui: &mut Ui, salt: (&str, u16), width: f32, value: &mut Fallback, none: &str, channels: &[(Fallback, String)]) -> Response {
    let shown = channels.iter().find(|(f, _)| f == value).map_or(none, |(_, name)| name);
    egui::ComboBox::from_id_salt(salt)
        .selected_text(shown)
        .width(width)
        .truncate()
        .show_ui(ui, |ui| {
            ui.selectable_value(value, Fallback::None, none);
            for (f, name) in channels {
                ui.selectable_value(value, f.clone(), name);
            }
        })
        .response
}

/// A text field that applies its text only when `accept` gives a value for it; while it is being typed the text
/// stays as typed, and a rejected text is outlined in red. A text that ends up rejected gives the value back that was there
/// before: of 1296, which no channel holds, the 129 on the way doesn't stay.
pub fn checked_text<T: Clone>(
    ui: &mut Ui,
    id: egui::Id,
    shown: String,
    width: f32,
    accept: impl Fn(&str) -> Option<T>,
) -> (Response, Option<T>) {
    let focused = ui.memory(|m| m.has_focus(id));
    let mut text: String = if focused {
        ui.data_mut(|d| d.get_temp(id)).unwrap_or_else(|| shown.clone())
    } else {
        shown.clone()
    };
    let bad = accept(&text).is_none();
    if bad {
        ui.visuals_mut().widgets.inactive.bg_stroke =
            Stroke::new(1.0, Color32::from_rgb(200, 60, 60));
    }
    let r = ui.add(
        egui::TextEdit::singleline(&mut text)
            .id(id)
            .desired_width(width),
    );
    let mut out = None;
    let before = id.with("before");
    if r.gained_focus() {
        // what was typed here an earlier time is over
        ui.data_mut(|d| {
            d.insert_temp(id, shown.clone());
            d.insert_temp(before, shown);
        });
    }
    if r.changed() {
        ui.data_mut(|d| d.insert_temp(id, text.clone()));
        out = accept(&text).or_else(|| accept(&ui.data(|d| d.get_temp::<String>(before))?));
    }
    (r, out)
}

/// A name field of at most `max` bytes of the field: a character the radio draws is one byte, a Chinese one three
/// (`fields::name_bytes`). Text that is too long is cut at a whole character.
pub fn name_edit(ui: &mut Ui, name: &mut String, max: usize, width: f32) -> Response {
    let r = ui.add(egui::TextEdit::singleline(name).desired_width(width));
    if r.changed() {
        while rfcps_core::fields::name_bytes(name) > max {
            name.pop();
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::parse_mhz;

    #[test]
    fn frequencies_parse_to_a_10_hz_grid() {
        assert_eq!(parse_mhz("146.52"), Some(146_520_000));
        assert_eq!(parse_mhz(" 446,76000 "), Some(446_760_000));
        assert_eq!(parse_mhz("446.7625"), Some(446_762_500));
        assert_eq!(parse_mhz("27.185"), Some(27_185_000));
        // a channel has no room for 1000 MHz and more, nor for what rounds to it
        for t in ["1500", "1000", "999.999996", "0", "0.000001", "-146.52", "NaN", "inf", "1e30"] {
            assert_eq!(parse_mhz(t), None, "{t}");
        }
        assert_eq!(parse_mhz("999.99999"), Some(999_999_990));
        assert_eq!(parse_mhz("abc"), None);
    }
}
