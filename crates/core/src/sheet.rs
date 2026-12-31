// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! A sheet to print: the zones with their channels, as an HTML page of its own for a browser. It never holds an encryption key,
//! nor the DMR ID.

use crate::freqs::{listen_band, ListenBand};
use crate::model::Codeplug;
use crate::modes;
use crate::records::{Channel, Mode};
use std::fmt::Write;

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// A frequency in MHz with three decimals, more where it has more: "146.520", "446.00625".
fn mhz(hz: u64) -> String {
    let s = format!("{}.{:05}", hz / 1_000_000, hz % 1_000_000 / 10);
    let cut = s.trim_end_matches('0');
    let least = s.len() - 2;
    s[..cut.len().max(least)].to_string()
}

/// What it sends on: "RX only", "" for its own frequency, a usual offset such as "+0.600", or the frequency.
fn tx(c: &Channel) -> String {
    if !sends(c) {
        return "RX only".into();
    }
    if c.tx_hz == c.rx_hz {
        return String::new();
    }
    let apart = c.tx_hz.abs_diff(c.rx_hz);
    if apart > 10_000_000 {
        return mhz(c.tx_hz);
    }
    format!("{}{}", if c.tx_hz > c.rx_hz { '+' } else { '\u{2212}' }, mhz(apart))
}

fn sends(c: &Channel) -> bool {
    c.tagged.as_ref().map_or(!c.rx_only, |t| t.tx)
}

fn mode(c: &Channel) -> &'static str {
    match &c.tagged {
        Some(t) => modes::kind_name(t.kind),
        None if c.mode == Mode::Dmr => "DMR",
        None if listen_band(c.rx_hz) == Some(ListenBand::Air) => "AM",
        None => "FM",
    }
}

/// What has to match: tones on FM; color code, timeslot and talkgroup on DMR; the talkgroup or the system on the others.
fn access(cp: &Codeplug, c: &Channel) -> String {
    let contact = || cp.contacts.iter().find(|k| k.number == c.contact).map(|k| k.name.trim().replace(' ', "\u{a0}"));
    let mut out: Vec<String> = Vec::new();
    match &c.tagged {
        Some(t) => {
            if let Some(s) = cp.systems.iter().find(|s| t.system != 0xFF && s.number == u16::from(t.system) + 1) {
                out.push(s.name.trim().to_string());
            }
            out.extend(contact());
        }
        None if c.mode == Mode::Dmr => {
            out.push(format!("CC{}\u{a0}TS{}", c.color_code, c.timeslot));
            out.extend(contact());
        }
        None => match (c.tx_tone.as_str(), c.rx_tone.as_str()) {
            ("", "") => {}
            (t, r) if t == r => out.push(t.into()),
            (t, "") => out.push(format!("TX {t}")),
            ("", r) => out.push(format!("RX {r}")),
            (t, r) => out.push(format!("TX {t}, RX {r}")),
        },
    }
    out.join("\u{a0}\u{b7} ")
}

const STYLE: &str = "\
body{font:8.5pt/1.3 system-ui,sans-serif;color:#000;background:#fff;margin:12mm}\
h1{font-size:15pt;margin:0}p{margin:1mm 0 4mm;color:#444}\
.zones{columns:2;column-gap:6mm}\
section{break-inside:avoid;margin:0 0 5mm}section.long{break-inside:auto}\
h2{font-size:11pt;margin:0 0 1mm;border-bottom:1.5px solid #000;break-after:avoid}\
table{border-collapse:collapse;width:100%;table-layout:fixed}\
td{padding:.35mm 1.2mm .35mm 0;vertical-align:top;border-bottom:1px solid #ccc}\
tr{break-inside:avoid}\
.n{color:#666;text-align:right;width:5mm}.c{font-weight:600;white-space:nowrap;width:28.5mm}\
.f{font-variant-numeric:tabular-nums;white-space:nowrap;width:13.5mm}.o{white-space:nowrap;width:11.5mm}.m{white-space:nowrap;width:8.5mm}\
@media print{body{margin:0}@page{margin:10mm}}\
@media (max-width:700px){.zones{columns:1}}";

/// The page. `date` goes under the title. Zones come in the radio's order, each channel with its place in the zone, then the
/// channels that are in no zone, with their numbers.
pub fn html(cp: &Codeplug, date: &str) -> String {
    let name = cp.general.radio_name.trim();
    let title = if name.is_empty() { "Channels".to_string() } else { format!("Channels of {}", esc(name)) };
    let mut out = format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\">\
         <title>{title}</title><style>{STYLE}</style></head>\n<body><h1>{title}</h1>\n<p>{} zones, {} channels. {}. TX: + and \u{2212} are offsets in MHz.</p>\n<div class=\"zones\">\n",
        cp.zones.len(),
        cp.channels.len(),
        esc(date)
    );
    let mut table = |title: &str, rows: &[(usize, &Channel)]| {
        let long = if rows.len() > 40 { " class=\"long\"" } else { "" };
        let _ = write!(out, "<section{long}><h2>{}</h2><table>", esc(title));
        for (n, c) in rows {
            let _ = write!(
                out,
                "<tr><td class=\"n\">{n}</td><td class=\"c\">{}</td><td class=\"f\">{}</td><td class=\"o\">{}</td><td class=\"m\">{}</td><td>{}</td></tr>",
                esc(c.name.trim()),
                mhz(c.rx_hz),
                tx(c),
                mode(c),
                esc(&access(cp, c))
            );
        }
        out.push_str("</table></section>\n");
    };
    for z in &cp.zones {
        let rows: Vec<(usize, &Channel)> =
            z.channels.iter().enumerate().filter_map(|(i, n)| Some((i + 1, cp.channels.iter().find(|c| c.number == *n)?))).collect();
        table(z.name.trim(), &rows);
    }
    let rest: Vec<(usize, &Channel)> =
        cp.channels.iter().filter(|c| !cp.zones.iter().any(|z| z.channels.contains(&c.number))).map(|c| (usize::from(c.number), c)).collect();
    if !rest.is_empty() {
        table(if cp.zones.is_empty() { "All channels" } else { "In no zone (channel number)" }, &rest);
    }
    out.push_str("</div></body></html>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::{CallType, Contact, Zone};
    use crate::Image;

    fn sample() -> Codeplug {
        let mut cp = Codeplug::decode(&Image::blank());
        let mut add = |n, name: &str, rx, tx| {
            let mut c = Channel::new(n, rx, tx);
            (c.name, c.mode, c.rx_only) = (name.into(), Mode::Fm, false);
            cp.channels.push(c);
        };
        add(1, "Hilltop", 146_940_000, 146_340_000);
        add(2, "<b>&Co", 446_006_250, 446_006_250);
        add(3, "County", 440_000_000, 445_000_000);
        add(4, "Weather", 162_550_000, 162_550_000);
        add(5, "Cross", 146_520_000, 446_520_000);
        cp.channels[0].tx_tone = "100.0".into();
        cp.channels[2].mode = Mode::Dmr;
        (cp.channels[2].color_code, cp.channels[2].timeslot, cp.channels[2].contact) = (1, 2, 1);
        cp.channels[3].rx_only = true;
        cp.contacts.push(Contact { number: 1, name: "Statewide".into(), id: 3106, call_type: CallType::Group, timeslot: 0 });
        cp.zones.push(Zone { slot: 0, name: "Home & away".into(), channels: vec![3, 1, 2], last: 0 });
        cp.general.radio_name = "N0CALL".into();
        cp.general.dmr_id = 9_990_123;
        cp
    }

    #[test]
    fn the_sheet_has_each_zone_with_what_a_channel_needs() {
        let h = html(&sample(), "December 30, 2026");
        let row = |name: &str| h.split("<tr>").find(|r| r.contains(&format!(">{name}<"))).unwrap_or_else(|| panic!("{name}: {h}")).to_string();
        assert!(row("Hilltop").contains(">2<") && row("Hilltop").contains(">146.940<") && row("Hilltop").contains(">\u{2212}0.600<") && row("Hilltop").contains(">TX 100.0<"));
        assert!(row("County").contains(">1<") && row("County").contains(">+5.000<") && row("County").contains("CC1\u{a0}TS2\u{a0}\u{b7} Statewide"));
        assert!(row("&lt;b&gt;&amp;Co").contains(">446.00625<"));
        assert!(row("Weather").contains("RX only"));
        assert!(row("Cross").contains(">446.520<"), "far apart: the frequency");
        assert!(h.contains("<h2>Home &amp; away</h2>") && h.find("Home &amp;").unwrap() < h.find("In no zone").unwrap());
        // the DMR ID is personal and not on it
        assert!(h.contains("Channels of N0CALL") && !h.contains("9990123"));
        assert!(!h.contains("<b>") && !h.contains("http"), "nothing of the codeplug is markup, nothing is loaded");
    }

    #[test]
    fn no_key_is_ever_on_it() {
        use crate::systems::{System, SYSTEM_NXDN};
        let mut cp = sample();
        modes::set_kind(&mut cp.channels[0], modes::KIND_P25, Mode::Dmr, &[]);
        cp.systems.push(System::new(SYSTEM_NXDN, "Shop"));
        crate::systems::number_systems(&mut cp.systems);
        let h = html(&cp, "");
        assert!(h.contains(">P25<"));
        assert!(!h.contains("Shop"), "a system no channel uses isn't on it");
    }

    #[test]
    fn frequencies_keep_what_they_need() {
        for (hz, t) in [(146_520_000, "146.520"), (446_006_250, "446.00625"), (9_990, "0.00999"), (600_000, "0.600"), (162_400_000, "162.400"), (146_512_500, "146.5125")] {
            assert_eq!(mhz(hz), t);
        }
        assert!(html(&Codeplug::decode(&Image::blank()), "").contains("0 zones, 0 channels"));
    }
}
